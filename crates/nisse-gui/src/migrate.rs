//! The Migrate Games screen. As in `restore`: nothing is copied unless a preview of exactly the same
//! choice has run before, and that is decided here.

use crate::{
    App, CHOOSER, Data, DriveChoice, Migrate, MigrateResult, Page, Shared, TargetChoice, Tone,
    filter, job, model, restore, settings, steam,
};
use nisse_core::migrate::{
    self, DriveGame, DriveState, GameOutcome, GameResult, LinuxWhy, Options, Report, Runs,
};
use nisse_core::msg::Msg;
use nisse_core::report::{self, Event};
use nisse_core::{util, windrive};
use slint::{ComponentHandle, SharedString};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Plan {
    drive: PathBuf,
    to: PathBuf,
    /// Never empty: for the library, an empty list only lists the games.
    appids: Vec<u64>,
    /// Games to run as their Linux version.
    linux: Vec<u64>,
}

#[derive(Default)]
struct State {
    drive: Option<PathBuf>,
    targets: Vec<(PathBuf, u64)>,
    to: Option<PathBuf>,
    games: Vec<DriveGame>,
    ticked: BTreeSet<u64>,
    /// Games switched to their Linux version in the preview.
    linux: BTreeSet<u64>,
    previewed: Option<Plan>,
    /// What the last preview found per game (by appid), shown on its tile: ribbon, its tone, faded, hover text.
    preview: HashMap<u64, (String, Tone, bool, String)>,
    /// Copied in the last run, for "Verify in Steam".
    copied: Vec<u64>,
    /// The games that the last run copied.
    new_games: Vec<(u64, String)>,
    /// Compatibility of the listed games, once looked up.
    compat: std::collections::HashMap<u64, crate::compat::Known>,
}

/// Opens a link; Err = why not.
pub type LinkOpener = fn(&str) -> Result<(), String>;

fn list_disks() -> Result<Vec<(String, String, u64)>, String> {
    let disks = crate::udisks::list()?;
    Ok(disks
        .into_iter()
        .map(|d| (d.object, d.name, d.size))
        .collect())
}

thread_local! {
    pub(crate) static DISKS: Cell<(crate::DiskLister, crate::DiskMounter, crate::DiskUnmounter)> =
        const { Cell::new((list_disks, crate::udisks::mount, crate::udisks::unmount)) };
    /// The drives Nisse mounted: what UDisks calls them, and where they are.
    static OURS: RefCell<Vec<(String, PathBuf)>> = const { RefCell::new(Vec::new()) };
    /// The unmounted drives that were found: what UDisks calls them, and what to show.
    static FOUND: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    static STATE: RefCell<State> = RefCell::default();
    pub(crate) static OPENER: Cell<LinkOpener> = const { Cell::new(open_link) };
}

mod text {
    pub const DIALOG: &str = "Select your Windows drive";
    pub const CAN_COPY: &str = "can be copied";
    pub const UNFINISHED: &str = "unfinished copy, will continue";
    pub const FOLDER_HERE: &str = "already here, not in Steam yet";
    // Windows Steam had not finished an update; Steam on Linux finishes it (the same words as in Library)
    pub const UPDATE: &str = "Needs attention";
    pub const READING: &str = "Reading the Windows drive…";
    pub const PREVIEWING: &str = "Checking sizes and free space…";
    // %0 a game, %1 and %2 sizes
    pub const COPYING: &str = "Copying %0 · %1 of %2";
    pub const CHECKING: &str = "Comparing every byte of %0 · %1 of %2";
    pub const CRASHED: &str =
        "Something went wrong. The Windows drive wasn't changed; Activity shows what was done.";
    pub const CHANGED: &str = "The choice changed. Run the preview again.";
    pub const WRITABLE: &str =
        "This drive is writable. Nisse only reads it, but read-only is safer.";
    pub const NO_DRIVE: &str = "Choose a Windows drive above.";
    pub const NO_LIBRARY: &str =
        "No Steam library found on Linux. Start Steam once, then read again.";
}

/// Remember which drives Nisse mounted (a crash must not make them anyone's).
fn save_ours() {
    let list: Vec<PathBuf> = OURS.with_borrow(|o| {
        o.iter()
            .map(|(object, place)| format!("{object}\n{}", place.display()).into())
            .collect()
    });
    let _ = settings::set_paths(settings::MOUNTED, &list);
}

/// The drives Nisse mounted before (it closed with them still mounted, or crashed): still Nisse's if they
/// are still mounted there read-only, as Nisse mounts them. Others are forgotten, never unmounted.
fn recover_ours() {
    let read_only = windrive::mounted_read_only();
    let stored = settings::paths(settings::MOUNTED);
    let kept: Vec<(String, PathBuf)> = stored
        .iter()
        .filter_map(|p| {
            let (object, place) = p.to_str()?.split_once('\n')?;
            Some((object.to_string(), PathBuf::from(place)))
        })
        .filter(|(_, place)| read_only.contains(place))
        .collect();
    let changed = kept.len() != stored.len();
    OURS.set(kept);
    // (no settings file just for an empty list)
    if changed {
        save_ours();
    }
}

/// Drives that Nisse mounted are still mounted.
pub(crate) fn ours_left() -> bool {
    OURS.with_borrow(|o| !o.is_empty())
}

/// Closing: unmount the drives Nisse mounted, never by force. All done: the window closes. One in use (a
/// file manager window there): the window asks to try again or to leave it mounted.
pub(crate) fn unmount_on_exit(app: &App) {
    let m = app.global::<Migrate>();
    if m.get_exiting() {
        return;
    }
    m.set_exiting(true);
    m.set_exit_busy(SharedString::new());
    let ours = OURS.with_borrow(Clone::clone);
    let unmount = DISKS.get().2;
    job(
        app,
        move || {
            let tried = ours.into_iter().map(|(object, place)| {
                let result = unmount(&object);
                (object, place, result)
            });
            tried.collect::<Vec<_>>()
        },
        |app, tried| {
            let mut left = Vec::new();
            for (object, place, result) in tried {
                match result {
                    Ok(()) => OURS.with_borrow_mut(|o| o.retain(|(ob, _)| *ob != object)),
                    Err(_) => left.push(util::tilde(&place)),
                }
            }
            save_ours();
            let m = app.global::<Migrate>();
            if left.is_empty() {
                m.set_exiting(false);
                crate::close_now(app);
            } else {
                m.set_exit_busy(left.join(", ").into());
            }
        },
    );
}

fn exit_try_again(app: &App) {
    app.global::<Migrate>().set_exiting(false);
    unmount_on_exit(app);
}

/// The user leaves them mounted: they aren't Nisse's to unmount any more.
fn exit_leave(app: &App) {
    OURS.with_borrow_mut(Vec::clear);
    save_ours();
    let m = app.global::<Migrate>();
    m.set_exiting(false);
    m.set_exit_busy(SharedString::new());
    crate::close_now(app);
}

fn open_link(link: &str) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(link)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|mut child| {
            // don't leave a finished process behind
            std::thread::spawn(move || child.wait());
        })
        .map_err(|e| e.to_string())
}

fn busy(app: &App) -> bool {
    app.global::<Shared>().get_busy()
}

fn selectable(g: &DriveGame) -> bool {
    matches!(
        g.state,
        DriveState::CanCopy | DriveState::Unfinished | DriveState::FolderHere
    )
}

/// Copying it needs a look first (shown with a warning).
fn needs_attention(g: &DriveGame) -> bool {
    matches!(g.state, DriveState::Unfinished | DriveState::FolderHere) || g.update_pending
}

/// The name shown (and searched): the Steam number when the drive doesn't say.
fn name(g: &DriveGame) -> String {
    if g.name.is_empty() {
        g.appid.to_string()
    } else {
        g.name.clone()
    }
}

/// Whether a game is of the kind the filter shows: "all", "attention", "linux" (runs well, see
/// `compat::badge`) or "selected".
fn of_kind(s: &State, g: &DriveGame, kind: &str) -> bool {
    match kind {
        "attention" => needs_attention(g),
        "linux" => linux_ok(s, g),
        "selected" => s.ticked.contains(&g.appid),
        _ => true,
    }
}

fn linux_ok(s: &State, g: &DriveGame) -> bool {
    let known = s.compat.get(&g.appid).cloned().unwrap_or_default();
    crate::compat::badge(&known).1 == Tone::Good
}

/// The games listed: those that can be copied, of the filter's kind, matching the search.
fn shown<'a>(s: &'a State, kind: &str, search: &str) -> Vec<&'a DriveGame> {
    s.games
        .iter()
        .filter(|g| selectable(g) && of_kind(s, g, kind) && filter::name_matches(&name(g), search))
        .collect()
}

/// The Steam numbers of the games listed now, in their order on screen.
fn shown_ids(app: &App, s: &State) -> Vec<u64> {
    let m = app.global::<Migrate>();
    shown(s, &m.get_show(), &m.get_search())
        .iter()
        .map(|g| g.appid)
        .collect()
}

/// The Sort by menu, in its order (migrate.slint).
mod by {
    pub const NAME_DOWN: i32 = 1;
    pub const SIZE: i32 = 2;
    pub const SIZE_UP: i32 = 3;
    pub const PLAYED: i32 = 4;
    pub const PLAYED_UP: i32 = 5;
}

/// Sort the games as the Sort by menu says (equal ones stay in name order).
fn sort(games: &mut [DriveGame], how: i32) {
    use std::cmp::Reverse;
    filter::sort_by_name(games, name, how == by::NAME_DOWN);
    match how {
        by::SIZE => games.sort_by_key(|g| Reverse(g.size)),
        by::SIZE_UP => games.sort_by_key(|g| g.size),
        by::PLAYED | by::PLAYED_UP => {
            filter::sort_by_played(games, |g| g.last_played, how == by::PLAYED)
        }
        _ => {}
    }
}

/// What a row says on its right: the size, after the day it was last played when sorted by that.
fn right(g: &DriveGame, how: i32) -> String {
    let size = util::human(g.size);
    if matches!(how, by::PLAYED | by::PLAYED_UP) {
        format!("{} · {size}", filter::played(g.last_played))
    } else {
        size
    }
}

fn status(g: &DriveGame) -> (String, Tone) {
    match g.state {
        DriveState::Unfinished => (crate::t(text::UNFINISHED), Tone::Warning),
        DriveState::FolderHere => (crate::t(text::FOLDER_HERE), Tone::Warning),
        _ if g.update_pending => (crate::t(text::UPDATE), Tone::Warning),
        _ => (crate::t(text::CAN_COPY), Tone::Good),
    }
}

/// The ticked games that can be copied, in a fixed order.
fn chosen(s: &State) -> Vec<u64> {
    let mut ids: Vec<u64> = s
        .games
        .iter()
        .filter(|g| selectable(g))
        .map(|g| g.appid)
        .collect();
    ids.retain(|id| s.ticked.contains(id));
    ids
}

fn plan(s: &State) -> Option<Plan> {
    Some(Plan {
        drive: s.drive.clone()?,
        to: s.to.clone()?,
        appids: chosen(s),
        linux: s.linux.iter().copied().collect(),
    })
    .filter(|p| !p.appids.is_empty())
}

fn options(p: &Plan, apply: bool) -> Options {
    Options {
        drive: p.drive.clone(),
        appids: p.appids.clone(),
        all: false,
        to: Some(p.to.clone()),
        apply,
        linux_version: p.linux.clone(),
    }
}

fn show(app: &App, s: &State) {
    let m = app.global::<Migrate>();
    m.set_drive(
        s.drive
            .as_deref()
            .map(util::tilde)
            .unwrap_or_default()
            .into(),
    );
    let listed = shown(s, &m.get_show(), &m.get_search());
    let rows = listed.iter().map(|g| {
        let (status, tone) = status(g);
        let known = s.compat.get(&g.appid).cloned().unwrap_or_default();
        let (badge, badge_tone) = crate::compat::badge(&known);
        let (ribbon, ribbon_tone, dim, tip) = s.preview.get(&g.appid).cloned().unwrap_or_default();
        crate::ChoiceGame {
            right: right(g, m.get_sort()).into(),
            status: status.into(),
            tone,
            ribbon: ribbon.into(),
            ribbon_tone,
            dim,
            tip: tip.into(),
            ticked: s.ticked.contains(&g.appid),
            badge: badge.into(),
            badge_tone,
            badge_tip: crate::compat::details(&known).into(),
            ..crate::choice_game(Some(g.appid), &name(g))
        }
    });
    m.set_games(model(rows.collect()));
    m.set_on_linux(
        s.games
            .iter()
            .filter(|g| g.state == DriveState::OnLinux)
            .count() as i32,
    );
    m.set_missing(
        s.games
            .iter()
            .filter(|g| g.state == DriveState::FolderMissing)
            .count() as i32,
    );
    let ids = chosen(s);
    m.set_selected(ids.len() as i32);
    let copyable = || s.games.iter().filter(|g| selectable(g));
    m.set_total(copyable().count() as i32);
    m.set_attention(copyable().filter(|g| needs_attention(g)).count() as i32);
    m.set_linux(copyable().filter(|g| linux_ok(s, g)).count() as i32);
    let shown_selected = listed.iter().filter(|g| ids.contains(&g.appid)).count();
    m.set_shown_selected(shown_selected as i32);
    m.set_hidden_selected((ids.len() - shown_selected) as i32);
    let size: u64 = s
        .games
        .iter()
        .filter(|g| ids.contains(&g.appid))
        .map(|g| g.size)
        .sum();
    m.set_selected_size(util::human(size).into());
    let targets = s.targets.iter().map(|(lib, free)| TargetChoice {
        place: util::tilde(lib).into(),
        free: util::human(*free).into(),
        chosen: s.to.as_ref() == Some(lib),
    });
    m.set_targets(model(targets.collect()));
    let to = s.targets.iter().find(|(lib, _)| s.to.as_ref() == Some(lib));
    m.set_target_line(
        to.map(|(lib, free)| crate::tf("%0 · %1 free", &[&util::tilde(lib), &util::human(*free)]))
            .unwrap_or_default()
            .into(),
    );
}

fn forget_preview(app: &App, s: &mut State) {
    s.previewed = None;
    s.preview.clear();
    let m = app.global::<Migrate>();
    m.set_previewed(false);
    m.set_no_space(SharedString::new());
    m.set_preview(model(Vec::new()));
    m.set_hint(SharedString::new());
}

/// The choice changed: an earlier preview no longer counts, and the user is told.
fn changed(app: &App, s: &mut State) {
    let had = s.previewed.is_some();
    forget_preview(app, s);
    if had {
        app.global::<Migrate>()
            .set_hint(crate::t(text::CHANGED).into());
    }
    show(app, s);
}

/// Which Windows drives are mounted, which libraries there are; list the remembered drive.
fn opened(app: &App) {
    let m = app.global::<Migrate>();
    if busy(app) || m.get_done() {
        return;
    }
    refresh_drives(app);
    // only listed; mounting is the user's choice, on its own button
    if !m.get_looking() {
        find_disks(app);
    }
    let found = migrate::targets();
    STATE.with_borrow_mut(|s| {
        match found {
            Ok(t) => s.targets = t,
            Err(e) => m.set_error(format!("{e:#}").into()),
        }
        s.to = default_target(s);
        if s.drive.is_none() {
            s.drive = settings::path(settings::DRIVE).filter(|d| d.is_dir());
        }
        reorder(app, s);
        show(app, s);
    });
    if !m.get_listed() && STATE.with_borrow(|s| s.drive.is_some()) {
        read(app);
    } else if STATE.with_borrow(|s| s.drive.is_none()) {
        m.set_need(crate::t(text::NO_DRIVE).into());
    }
}

/// Always a library to copy to, so that the games can be listed: the one chosen before, else the one in
/// Settings, else the one with the most free space.
fn default_target(s: &State) -> Option<PathBuf> {
    let there = |p: &PathBuf| s.targets.iter().any(|(l, _)| l == p);
    let roomiest = || {
        let most = s.targets.iter().map(|(_, free)| *free).max()?;
        let first = s.targets.iter().find(|(_, free)| *free == most)?;
        Some(first.0.clone())
    };
    s.to.clone()
        .filter(there)
        .or_else(|| settings::path(settings::MIGRATE_TO).filter(there))
        .or_else(roomiest)
}

/// The drives to choose from: mounted ones (Nisse's own can be unmounted), then the ones that aren't
/// mounted yet (they can be mounted read-only).
fn refresh_drives(app: &App) {
    let current = STATE.with_borrow(|s| s.drive.clone());
    let ours = OURS.with_borrow(Clone::clone);
    let mut places = windrive::mounted();
    // Nisse's own, and a folder chosen with "Another folder…": shown, so that it's clear what is used
    let extra = ours.iter().map(|(_, p)| p.clone()).chain(current.clone());
    for place in extra {
        if !places.contains(&place) {
            places.push(place);
        }
    }
    let mounted = places.into_iter().map(|d| DriveChoice {
        place: util::tilde(&d).into(),
        path: d.to_string_lossy().as_ref().into(),
        chosen: current.as_ref() == Some(&d),
        mounted: true,
        ours: ours.iter().any(|(_, p)| *p == d),
        index: -1,
    });
    let m = app.global::<Migrate>();
    let mounted: Vec<DriveChoice> = mounted.collect();
    let found = FOUND.with_borrow(Clone::clone);
    // index: the place in FOUND, to mount it
    let unmounted = found
        .into_iter()
        .enumerate()
        .map(|(i, (_, label))| DriveChoice {
            place: label.into(),
            path: SharedString::new(),
            chosen: false,
            mounted: false,
            ours: false,
            index: i as i32,
        });
    m.set_drive_ours(mounted.iter().any(|d| d.chosen && d.ours));
    let rows: Vec<DriveChoice> = mounted.into_iter().chain(unmounted).collect();
    // the dropdown: the chosen drive, else the one picked before (if still there), else the first
    let before = (m.get_picked().max(0) as usize).min(rows.len().saturating_sub(1));
    let picked = rows.iter().position(|d| d.chosen).unwrap_or(before);
    let labels = rows.iter().map(|d| -> SharedString {
        if d.mounted {
            d.place.clone()
        } else {
            crate::tf("%0 (not mounted)", &[&d.place]).into()
        }
    });
    m.set_drive_labels(model(labels.collect()));
    m.set_picked(picked as i32);
    m.set_drives(model(rows));
}

/// Read the games on the chosen drive.
fn read(app: &App) {
    let m = app.global::<Migrate>();
    if busy(app) {
        return;
    }
    let chosen = STATE.with_borrow_mut(|s| {
        forget_preview(app, s);
        s.games.clear();
        show(app, s);
        s.drive.clone().zip(s.to.clone())
    });
    m.set_listed(false);
    m.set_error(SharedString::new());
    let missing = STATE.with_borrow(|s| {
        if s.drive.is_none() {
            text::NO_DRIVE
        } else if s.to.is_none() {
            text::NO_LIBRARY
        } else {
            ""
        }
    });
    m.set_need(if missing.is_empty() {
        SharedString::new()
    } else {
        crate::t(missing).into()
    });
    let Some((drive, to)) = chosen else { return };
    set_busy(app, &crate::t(text::READING), false);
    job(
        app,
        move || migrate::list(&drive, &to).map_err(|e| format!("{e:#}")),
        |app, result| {
            let m = app.global::<Migrate>();
            end_busy(app);
            match result {
                Ok(list) => STATE.with_borrow_mut(|s| {
                    s.games = list.games;
                    let covers = s
                        .games
                        .iter()
                        .filter_map(|g| Some((g.appid, g.cover.clone()?)));
                    crate::covers::set_other_paths(covers.collect());
                    reorder(app, s);
                    m.set_warning(
                        if list.writable {
                            crate::t(text::WRITABLE)
                        } else {
                            "".to_string()
                        }
                        .into(),
                    );
                    m.set_listed(true);
                    // listed: drive and library fold into one line each
                    m.set_editing(false);
                    show(app, s);
                    look_up(app, s.games.iter().map(|g| g.appid).collect());
                }),
                Err(e) => m.set_error(e.into()),
            }
        },
    );
}

/// Look up the listed games' compatibility, if allowed; the list shows it when it is there.
fn look_up(app: &App, appids: Vec<u64>) {
    if !crate::compat::online() || appids.is_empty() {
        return;
    }
    let download = crate::compat::DOWNLOAD.get();
    job(
        app,
        move || crate::compat::looked_up(&appids, download),
        |app, found| {
            crate::library::compat_found(app, found.clone());
            STATE.with_borrow_mut(|s| {
                s.compat = found;
                show(app, s);
            });
        },
    );
}

/// Use this drive from now on. One without a Steam library changes nothing.
fn use_drive(app: &App, folder: &Path) {
    let m = app.global::<Migrate>();
    if busy(app) {
        return;
    }
    let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
    let to = STATE.with_borrow(default_target);
    let Some(to) = to else {
        m.set_need(crate::t(text::NO_LIBRARY).into());
        return;
    };
    set_busy(app, &crate::t(text::READING), false);
    let place = folder.clone();
    job(
        app,
        move || migrate::list(&place, &to).map_err(|e| format!("{e:#}")),
        move |app, result| {
            end_busy(app);
            if let Err(e) = result {
                app.global::<Migrate>().set_error(e.into());
                return;
            }
            STATE.with_borrow_mut(|s| {
                forget_preview(app, s);
                s.drive = Some(folder.clone());
                s.ticked.clear();
                s.games.clear();
                show(app, s);
            });
            refresh_drives(app);
            read(app);
            remember(app, settings::DRIVE, &folder);
        },
    );
    m.set_done(false);
}

fn remember(app: &App, key: &str, value: &Path) {
    if let Err(e) = settings::set_path(key, value) {
        let hint = crate::tf("Couldn't remember this for next time: %0", &[&e]);
        app.global::<Migrate>().set_hint(hint.into());
    }
}

/// The desktop's folder dialog.
fn select_drive(app: &App) {
    let m = app.global::<Migrate>();
    if busy(app) || m.get_choosing() {
        return;
    }
    m.set_choosing(true);
    let start = STATE.with_borrow(|s| s.drive.clone());
    let start = start.or_else(|| windrive::mounted().into_iter().next());
    let choose = CHOOSER.get();
    let title = crate::t(text::DIALOG);
    job(
        app,
        move || choose(&title, start.as_deref()),
        |app, result| {
            let m = app.global::<Migrate>();
            m.set_choosing(false);
            match result {
                Ok(Some(folder)) => use_drive(app, &folder),
                Ok(None) => {}
                Err(e) => m.set_error(
                    crate::tf("No folder dialog (%0). Pick a mounted drive above.", &[&e]).into(),
                ),
            }
        },
    );
}

fn select_target(app: &App, index: i32) {
    if busy(app) {
        return;
    }
    let chosen = STATE.with_borrow_mut(|s| {
        let i = usize::try_from(index).ok()?;
        let lib = s.targets.get(i)?.0.clone();
        s.to = Some(lib.clone());
        changed(app, s);
        Some(lib)
    });
    if let Some(lib) = chosen {
        // What is already there depends on the library.
        read(app);
        remember(app, settings::MIGRATE_TO, &lib);
    }
}

/// Look for Windows drives that aren't mounted.
fn find_disks(app: &App) {
    if busy(app) {
        return;
    }
    let m = app.global::<Migrate>();
    m.set_looking(true);
    m.set_disks_note(SharedString::new());
    let list = DISKS.get().0;
    job(app, list, |app, found| {
        let m = app.global::<Migrate>();
        m.set_looking(false);
        match found {
            Ok(disks) => {
                let rows = disks.into_iter().map(|(object, name, size)| {
                    (object, format!("{name} · {}", util::human(size)))
                });
                FOUND.set(rows.collect());
            }
            Err(e) => {
                FOUND.set(Vec::new());
                let line = crate::tf(
                    "Couldn't look for other drives (%0). Mount the drive in your file manager.",
                    &[&e],
                );
                m.set_disks_note(line.into());
            }
        }
        refresh_drives(app);
    });
}

/// Mount one read-only and use it.
fn mount_disk(app: &App, index: i32) {
    let m = app.global::<Migrate>();
    if busy(app) || m.get_looking() {
        return;
    }
    let object = FOUND.with_borrow(|f| {
        let i = usize::try_from(index).ok()?;
        f.get(i).map(|(object, _)| object.clone())
    });
    let Some(object) = object else { return };
    m.set_looking(true);
    m.set_error(SharedString::new());
    let mount = DISKS.get().1;
    job(
        app,
        move || mount(&object).map(|place| (object, place)),
        |app, result| {
            let m = app.global::<Migrate>();
            m.set_looking(false);
            match result {
                Ok((object, place)) => {
                    FOUND.with_borrow_mut(|f| f.retain(|(ob, _)| *ob != object));
                    OURS.with_borrow_mut(|o| o.push((object, place.clone())));
                    save_ours();
                    refresh_drives(app);
                    use_drive(app, &place);
                }
                Err(e) => {
                    let line = crate::tf("Couldn't mount (%0).", &[&e]);
                    m.set_error(line.into());
                }
            }
        },
    );
}

/// Unmount a drive Nisse mounted, when nothing uses it.
fn unmount_disk(app: &App, place: &Path) {
    let m = app.global::<Migrate>();
    if busy(app) || m.get_looking() {
        return;
    }
    let ours: Vec<(String, PathBuf)> =
        OURS.with_borrow(|o| o.iter().filter(|(_, p)| p == place).cloned().collect());
    if ours.is_empty() {
        return;
    }
    m.set_looking(true);
    m.set_error(SharedString::new());
    let unmount = DISKS.get().2;
    job(
        app,
        move || {
            let tried = ours.into_iter().map(|(object, place)| {
                let result = unmount(&object);
                (object, place, result)
            });
            tried.collect::<Vec<_>>()
        },
        |app, tried| {
            let m = app.global::<Migrate>();
            m.set_looking(false);
            let mut problems = Vec::new();
            for (object, place, result) in tried {
                match result {
                    Ok(()) => {
                        OURS.with_borrow_mut(|o| o.retain(|(ob, _)| *ob != object));
                        gone(app, &place);
                    }
                    Err(e) => problems.push(e),
                }
            }
            save_ours();
            refresh_drives(app);
            // it is one to mount again now
            find_disks(app);
            if !problems.is_empty() {
                let line = crate::tf(
                    "Couldn't unmount (%0). Close what uses the drive, then try again.",
                    &[&problems.join("; ")],
                );
                m.set_error(line.into());
            }
        },
    );
}

/// A drive was unmounted: its games aren't there any more, and it isn't the one to start with.
fn gone(app: &App, place: &Path) {
    let m = app.global::<Migrate>();
    let chosen = STATE.with_borrow(|s| s.drive.as_deref() == Some(place));
    if chosen {
        STATE.with_borrow_mut(|s| {
            s.drive = None;
            s.games.clear();
            forget_preview(app, s);
            show(app, s);
        });
        m.set_drive(SharedString::new());
        m.set_listed(false);
    }
    if settings::path(settings::DRIVE).as_deref() == Some(place) {
        let _ = settings::forget(settings::DRIVE);
    }
}

/// The Settings screen chose where games go.
pub(crate) fn use_target(app: &App, lib: &Path) {
    if busy(app) {
        return;
    }
    let listed = app.global::<Migrate>().get_listed();
    STATE.with_borrow_mut(|s| {
        s.to = Some(lib.to_path_buf());
        changed(app, s);
    });
    if listed {
        read(app);
    }
}

fn toggle(app: &App, index: i32) {
    if busy(app) {
        return;
    }
    STATE.with_borrow_mut(|s| {
        let shown = shown_ids(app, s);
        let Some(&id) = usize::try_from(index).ok().and_then(|i| shown.get(i)) else {
            return;
        };
        if !s.ticked.remove(&id) {
            s.ticked.insert(id);
        }
        changed(app, s);
    });
}

/// Sorted as chosen, ticked games first (see `crate::ticked_first`).
fn reorder(app: &App, s: &mut State) {
    sort(&mut s.games, app.global::<Migrate>().get_sort());
    let ticked = s.ticked.clone();
    crate::ticked_first(&mut s.games, |g| ticked.contains(&g.appid));
}

/// Tick (or untick) every game listed: all that can be copied, or those the filter shows. Ticked games the
/// filter hides stay as they are.
fn tick_all(app: &App, on: bool) {
    if busy(app) {
        return;
    }
    STATE.with_borrow_mut(|s| {
        let ids = shown_ids(app, s);
        let mut now = s.ticked.clone();
        for id in ids {
            if on {
                now.insert(id);
            } else {
                now.remove(&id);
            }
        }
        if now != s.ticked {
            s.ticked = now;
            changed(app, s);
        }
    });
}

fn set_busy(app: &App, what: &str, changing: bool) {
    let shared = app.global::<Shared>();
    shared.set_busy(true);
    shared.set_changing(changing);
    let m = app.global::<Migrate>();
    m.set_busy(true);
    m.set_changing(changing);
    m.set_busy_text(what.into());
    m.set_progress(-1.0);
    m.set_error(SharedString::new());
}

fn end_busy(app: &App) {
    // a cancel belongs to this run only
    util::reset_interrupted();
    let shared = app.global::<Shared>();
    shared.set_busy(false);
    shared.set_changing(false);
    let m = app.global::<Migrate>();
    m.set_busy(false);
    m.set_changing(false);
}

/// Why a run didn't happen.
enum Trouble {
    NoSpace { needed: u64, free: u64 },
    Other(String),
}

fn start(
    app: &App,
    p: Plan,
    apply: bool,
    done: impl FnOnce(&App, Result<Report, Trouble>) + Send + 'static,
) {
    set_busy(app, &crate::t(text::PREVIEWING), apply);
    let weak = app.as_weak();
    job(
        app,
        move || {
            let game = RefCell::new(String::new());
            let last = Cell::new(None::<Instant>);
            let reporter = move |e: Event| match e {
                Event::Section { name, .. } => *game.borrow_mut() = name.to_string(),
                Event::Progress { what, done, total } => {
                    let end = done >= total;
                    let recent = last
                        .get()
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(100));
                    if recent && !end {
                        return;
                    }
                    last.set(Some(Instant::now()));
                    let what = if what == Msg::BusyChecking.into() {
                        text::CHECKING
                    } else {
                        text::COPYING
                    };
                    let game = game.borrow().clone();
                    let part = if total == 0 {
                        1.0
                    } else {
                        done as f32 / total as f32
                    };
                    let _ = weak.upgrade_in_event_loop(move |app| {
                        // made here: texts are translated only on the window's thread
                        let line =
                            crate::tf(what, &[&game, &util::human(done), &util::human(total)]);
                        let m = app.global::<Migrate>();
                        m.set_busy_text(line.into());
                        m.set_progress(part.clamp(0.0, 1.0));
                    });
                }
                _ => {}
            };
            let run =
                || report::with_reporter(reporter, || migrate::run_report(&options(&p, apply)));
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
                Ok(result) => result.map_err(|e| match e.downcast_ref::<Msg>() {
                    Some(Msg::NotEnoughSpace { needed, free }) => Trouble::NoSpace {
                        needed: needed.0,
                        free: free.0,
                    },
                    _ => Trouble::Other(format!("{e:#}")),
                }),
                // English here: translated when shown, on the window's thread
                Err(_) => Err(Trouble::Other(text::CRASHED.into())),
            }
        },
        move |app, result| {
            end_busy(app);
            if let Err(t) = &result {
                let m = app.global::<Migrate>();
                match t {
                    Trouble::NoSpace { needed, free } => {
                        let line = crate::tf(
                            "Needs %0 plus 1G to spare, but only %1 is free. Untick a game or choose another library.",
                            &[&util::human(*needed), &util::human(*free)],
                        );
                        m.set_no_space(line.into());
                    }
                    Trouble::Other(e) => m.set_error(crate::t(e).into()),
                }
            }
            done(app, result);
        },
    );
}

fn row(g: &GameResult) -> MigrateResult {
    let size = util::human(g.bytes);
    let files = crate::plural(g.files, "%0 file", "%0 files");
    let (line, tone) = match g.outcome {
        GameOutcome::WouldCopy => (
            crate::tf("will be copied · %0, %1", &[&files, &size]),
            Tone::Good,
        ),
        GameOutcome::WouldContinue => (
            crate::tf("the unfinished copy continues · %0, %1", &[&files, &size]),
            Tone::Good,
        ),
        GameOutcome::WouldAdd => (crate::t("only compared and added to Steam"), Tone::Good),
        GameOutcome::Copied => (
            format!(
                "✓ {}",
                crate::tf("%0 compared, all the same · %1", &[&files, &size])
            ),
            Tone::Good,
        ),
        GameOutcome::AlreadyOnLinux => (crate::t("already on Linux"), Tone::Neutral),
        GameOutcome::Stopped => (
            crate::t("not finished - migrate it again to continue"),
            Tone::Warning,
        ),
        _ => (crate::t("not copied"), Tone::Warning),
    };
    let mut note = g
        .problem
        .as_ref()
        .map(|p| p.to_string())
        .unwrap_or_default();
    if g.update_pending && g.outcome != GameOutcome::AlreadyOnLinux {
        note = format!("{note}\n{}", Msg::WindowsUpdatePending)
            .trim()
            .to_string();
    }
    let (linux, can_switch, linux_on) = runs(g);
    if let Some(Runs::Linux {
        why: why @ (LinuxWhy::NoProton | LinuxWhy::NotChosen),
        ..
    }) = &g.runs
    {
        let warning = if *why == LinuxWhy::NoProton {
            crate::t(
                "It has a Linux version, but no Proton is installed, so Steam will download and run the Linux version. To keep the Windows version, install Proton Experimental in Steam first.",
            )
        } else {
            crate::t(
                "Proton could not be chosen for it, so Steam would switch it to the Linux version. Before starting it, choose Proton in its Properties > Compatibility in Steam.",
            )
        };
        note = format!("{note}\n{warning}").trim().to_string();
    } else if g.runs == Some(Runs::Unknown) {
        let warning = crate::t(
            "Nisse couldn't read Steam's data on this game. If it has a Linux version, Steam will switch to that one. To keep the Windows version, choose Proton in its Properties > Compatibility in Steam before updating or starting it.",
        );
        note = format!("{note}\n{warning}").trim().to_string();
    }
    MigrateResult {
        appid: g.appid as i32,
        linux: linux.into(),
        can_switch,
        linux_on,
        name: if g.name.is_empty() {
            g.appid.to_string()
        } else {
            g.name.clone()
        }
        .into(),
        line: line.into(),
        note: note.into(),
        tone,
        can_verify: g.outcome == GameOutcome::Copied,
    }
}

/// A preview's result for a game's tile: a few words on its picture, their tone, whether it is faded (nothing
/// to do), and the whole result for the hover box.
fn on_tile(g: &GameResult, r: &MigrateResult) -> (String, Tone, bool, String) {
    let size = util::human(g.bytes);
    let (ribbon, tone, dim) = match g.outcome {
        GameOutcome::WouldCopy => (
            crate::tf("✓ Will be copied · %0", &[&size]),
            Tone::Good,
            false,
        ),
        GameOutcome::WouldContinue => (
            crate::tf("✓ Copy continues · %0", &[&size]),
            Tone::Good,
            false,
        ),
        GameOutcome::WouldAdd => (crate::t("✓ Only added to Steam"), Tone::Good, false),
        GameOutcome::AlreadyOnLinux => (crate::t("Already on Linux"), Tone::Neutral, true),
        _ => (crate::t("⚠ Not copied"), Tone::Warning, false),
    };
    // a warning (or a choice about its Linux version) is in the sheet above too
    let (ribbon, tone) = if !r.note.is_empty() && tone != Tone::Warning {
        (
            format!("⚠ {}", ribbon.trim_start_matches("✓ ")),
            Tone::Warning,
        )
    } else {
        (ribbon, tone)
    };
    let tip = [r.line.as_str(), r.linux.as_str(), r.note.as_str()];
    let tip: Vec<&str> = tip.into_iter().filter(|l| !l.is_empty()).collect();
    (ribbon, tone, dim, tip.join("\n"))
}

/// What Steam runs for a game that has a Linux version: a line, whether the preview can switch it, and
/// whether its Linux version is chosen.
fn runs(g: &GameResult) -> (String, bool, bool) {
    let saves = crate::t("Its saves may be in another place there.");
    match &g.runs {
        None => (String::new(), false, false),
        Some(Runs::Proton { tool, ours, chosen }) => {
            let tool = nisse_core::steam::tool_label(tool);
            let line = match (ours, chosen) {
                (true, false) => crate::tf(
                    "It has a Linux version. Nisse sets Steam to run this Windows version with %0, so nothing is downloaded.",
                    &[&tool],
                ),
                (true, true) => crate::tf("Steam runs it with %0, like on Windows.", &[&tool]),
                (false, _) => crate::tf("Steam is already set to run it with %0.", &[&tool]),
            };
            (line, *ours && !*chosen, false)
        }
        Some(Runs::Linux {
            why: LinuxWhy::Chosen,
            own_package,
            download,
        }) => {
            let line = match (own_package, download) {
                (false, _) => crate::t("One package for all systems: nothing to download."),
                (true, Some(size)) => crate::tf(
                    "Steam downloads the Linux version when the game first starts (at most %0; files that are the same are reused).",
                    &[&util::human(*size)],
                ),
                (true, None) => {
                    crate::t("Steam downloads the Linux version when the game first starts.")
                }
            };
            (
                format!("{line} {saves}"),
                g.outcome != GameOutcome::Copied,
                true,
            )
        }
        // no Proton, or not known: the warning in the note says it
        _ => (String::new(), false, false),
    }
}

/// The preview's "Linux version" switch for a game: preview again with the other choice.
fn toggle_linux(app: &App, appid: u64) {
    if busy(app) {
        return;
    }
    STATE.with_borrow_mut(|s| {
        if !s.linux.remove(&appid) {
            s.linux.insert(appid);
        }
    });
    preview(app);
}

fn preview(app: &App) {
    if busy(app) {
        return;
    }
    let p = STATE.with_borrow_mut(|s| {
        forget_preview(app, s);
        reorder(app, s);
        show(app, s);
        plan(s)
    });
    let Some(p) = p else { return };
    start(app, p.clone(), false, move |app, result| {
        let Ok(report) = result else { return };
        if report.interrupted {
            return;
        }
        let m = app.global::<Migrate>();
        // each game's result is on its tile; the sheet keeps only the games with a choice or a warning
        let rows: Vec<MigrateResult> = report.games.iter().map(row).collect();
        let asks = rows.iter().filter(|r| r.can_switch || !r.note.is_empty());
        m.set_preview(model(asks.cloned().collect()));
        let found = report
            .games
            .iter()
            .zip(&rows)
            .map(|(g, r)| (g.appid, on_tile(g, r)));
        let found: HashMap<u64, (String, Tone, bool, String)> = found.collect();
        m.set_preview_need(util::human(report.need).into());
        m.set_preview_left(util::human(report.free.saturating_sub(report.need)).into());
        m.set_can_start(report.games.iter().any(|g| {
            matches!(
                g.outcome,
                GameOutcome::WouldCopy | GameOutcome::WouldContinue | GameOutcome::WouldAdd
            )
        }));
        m.set_previewed(true);
        STATE.with_borrow_mut(|s| {
            s.previewed = Some(p);
            s.preview = found;
            show(app, s);
        });
    });
}

/// The plan to carry out: what was previewed, if that is still exactly what is chosen.
fn allowed() -> Option<Plan> {
    STATE.with_borrow(|s| {
        let previewed = s.previewed.clone()?;
        (plan(s)? == previewed).then_some(previewed)
    })
}

fn apply(app: &App) {
    let m = app.global::<Migrate>();
    if busy(app) {
        return;
    }
    let Some(p) = allowed() else {
        STATE.with_borrow_mut(|s| forget_preview(app, s));
        m.set_hint(crate::t(text::CHANGED).into());
        return;
    };
    m.set_steam_ask((steam::STEAM.get().running)());
    if m.get_steam_ask() {
        return;
    }
    steam::forget(app);
    start(app, p, true, |app, result| {
        let m = app.global::<Migrate>();
        STATE.with_borrow_mut(|s| {
            forget_preview_but_space(app, s);
            if let Ok(report) = &result {
                let copied: Vec<&GameResult> = report
                    .games
                    .iter()
                    .filter(|g| g.outcome == GameOutcome::Copied)
                    .collect();
                let count = |o: GameOutcome| report.games.iter().filter(|g| g.outcome == o).count();
                m.set_result(model(report.games.iter().map(row).collect()));
                m.set_result_copied(copied.len() as i32);
                let bytes: u64 = copied.iter().map(|g| g.bytes).sum();
                m.set_result_size(util::human(bytes).into());
                // copied, but Steam would switch it to its Linux version: a problem too
                let not_chosen = report.games.iter().filter(|g| {
                    matches!(
                        g.runs,
                        Some(Runs::Linux {
                            why: LinuxWhy::NotChosen,
                            ..
                        })
                    )
                });
                m.set_result_failed((count(GameOutcome::Failed) + not_chosen.count()) as i32);
                m.set_result_stopped(report.interrupted);
                s.copied = report
                    .games
                    .iter()
                    .map(|g| {
                        if g.outcome == GameOutcome::Copied {
                            g.appid
                        } else {
                            0
                        }
                    })
                    .collect();
                let new = copied.iter().map(|g| (g.appid, g.name.clone()));
                s.new_games = new.collect();
                for g in &copied {
                    s.ticked.remove(&g.appid);
                }
                m.set_done(true);
            }
            s.games.clear();
            show(app, s);
        });
        m.set_listed(false);
        // its list of installed games is from before
        restore::forget_games(app);
        app.global::<Data>().invoke_reload();
    });
}

/// To the saves of the games that were just copied.
fn restore_saves(app: &App) {
    let m = app.global::<Migrate>();
    if busy(app) || !m.get_done() {
        return;
    }
    let games = STATE.with_borrow(|s| s.new_games.clone());
    restore::for_new_games(app, games);
}

/// After a run: keep the message if it was refused for lack of space.
fn forget_preview_but_space(app: &App, s: &mut State) {
    let m = app.global::<Migrate>();
    let space = m.get_no_space();
    forget_preview(app, s);
    m.set_no_space(space);
}

fn verify(app: &App, index: i32) {
    let id = STATE.with_borrow(|s| {
        let i = usize::try_from(index).ok()?;
        s.copied.get(i).copied().filter(|id| *id != 0)
    });
    let Some(id) = id else { return };
    if let Err(e) = OPENER.get()(&format!("steam://validate/{id}")) {
        let line = crate::tf(
            "Couldn't open Steam (%0). In Steam: Properties > Installed Files > Verify integrity.",
            &[&e],
        );
        app.global::<Migrate>().set_error(line.into());
    }
}

fn again(app: &App) {
    app.global::<Migrate>().set_done(false);
    opened(app);
}

pub(crate) fn connect(app: &App) {
    STATE.set(State::default());
    FOUND.set(Vec::new());
    recover_ours();
    let m = app.global::<Migrate>();
    macro_rules! on {
        ($on:ident, $f:expr) => {{
            let weak = app.as_weak();
            m.$on(move || {
                if let Some(app) = weak.upgrade() {
                    $f(&app);
                }
            });
        }};
        ($on:ident, $f:expr, $value:ident) => {{
            let weak = app.as_weak();
            m.$on(move |$value| {
                if let Some(app) = weak.upgrade() {
                    $f(&app, $value);
                }
            });
        }};
    }
    on!(on_opened, opened);
    on!(on_select_drive, select_drive);
    on!(on_read_again, |app: &App| {
        refresh_drives(app);
        read(app);
    });
    on!(on_exit_try_again, exit_try_again);
    on!(on_exit_leave, exit_leave);
    on!(on_preview_now, preview);
    on!(on_start_now, apply);
    on!(on_again, again);
    on!(on_go_library, |app: &App| app.set_page(Page::Library));
    on!(on_toggle, toggle, index);
    on!(
        on_toggle_linux,
        |app: &App, appid: i32| toggle_linux(app, appid as u64),
        appid
    );
    on!(on_select_all, |app: &App| tick_all(app, true));
    on!(on_select_none, |app: &App| tick_all(app, false));
    on!(on_refilter, |app: &App| STATE.with_borrow(|s| show(app, s)));
    // a new order on the user's choice: only sorted, ticked games stay where the order puts them
    on!(on_resort, |app: &App| STATE.with_borrow_mut(|s| {
        sort(&mut s.games, app.global::<Migrate>().get_sort());
        show(app, s);
    }));
    on!(on_select_target, select_target, index);
    on!(on_verify, verify, index);
    on!(
        on_use_drive,
        |app: &App, path: SharedString| use_drive(app, Path::new(path.as_str())),
        path
    );
    on!(on_restore_saves, restore_saves);
    on!(on_find_disks, find_disks);
    on!(
        on_unmount_disk,
        |app: &App, path: SharedString| unmount_disk(app, Path::new(path.as_str())),
        path
    );
    let weak = app.as_weak();
    m.on_mount_disk(move |i| {
        if let Some(app) = weak.upgrade() {
            mount_disk(&app, i);
        }
    });
    m.on_cancel(util::cancel);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(appid: u64, state: DriveState) -> DriveGame {
        DriveGame {
            appid,
            name: format!("G{appid}"),
            size: 1,
            state,
            update_pending: false,
            last_played: 0,
            cover: None,
        }
    }

    #[test]
    fn only_games_that_can_be_copied_are_chosen() {
        let mut s = State {
            drive: Some("/d".into()),
            to: Some("/l".into()),
            games: vec![
                g(1, DriveState::CanCopy),
                g(2, DriveState::OnLinux),
                g(3, DriveState::FolderMissing),
                g(4, DriveState::Unfinished),
            ],
            ..State::default()
        };
        assert_eq!(plan(&s), None, "nothing ticked is no plan");
        s.ticked = [1, 2, 3, 4, 99].into();
        assert_eq!(plan(&s).unwrap().appids, [1, 4]);
        s.to = None;
        assert_eq!(plan(&s), None);
    }

    #[test]
    fn only_what_was_previewed_may_run() {
        let mut s = State {
            drive: Some("/d".into()),
            to: Some("/l".into()),
            games: vec![g(1, DriveState::CanCopy), g(2, DriveState::CanCopy)],
            ticked: [1].into(),
            ..State::default()
        };
        s.previewed = plan(&s);
        let with = |change: fn(&mut State)| {
            STATE.with_borrow_mut(change);
            allowed()
        };
        STATE.set(s);
        assert!(allowed().is_some());
        assert_eq!(with(|s| s.ticked = [1, 2].into()), None);
        assert_eq!(with(|s| s.ticked.clear()), None);
        assert!(with(|s| s.ticked = [1].into()).is_some());
        assert_eq!(with(|s| s.to = Some("/other".into())), None);
        assert_eq!(
            with(|s| {
                s.to = Some("/l".into());
                s.drive = Some("/other".into());
            }),
            None
        );
        assert_eq!(
            with(|s| {
                s.drive = Some("/d".into());
                s.previewed = None;
            }),
            None
        );
    }

    #[test]
    fn results_in_words() {
        let r = |outcome| GameResult {
            appid: 7,
            name: String::new(),
            outcome,
            files: 2,
            bytes: 10,
            update_pending: true,
            problem: None,
            runs: None,
        };
        let copied = row(&r(GameOutcome::Copied));
        assert!(
            copied.can_verify && copied.name == "7" && copied.line.contains("2 files compared")
        );
        assert!(copied.note.contains("had not finished"));
        assert!(!row(&r(GameOutcome::Stopped)).can_verify);
        assert!(row(&r(GameOutcome::AlreadyOnLinux)).note.is_empty());
    }
}
