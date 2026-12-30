//! The Restore Saves screen. What may run is decided here, not by which buttons look enabled:
//! nothing is copied unless a preview of exactly the same selection has run before.

use crate::{
    App, CHOOSER, Data, Page, PreviewItem, Restore, Shared, Tone, filter, job, model, settings,
    steam,
};
use nisse_core::report::{Event, Level};
use nisse_core::restore::{self, GameReport, GameState, Report, Source};
use nisse_core::{msg::Msg, report, util};
use slint::{ComponentHandle, Global, SharedString};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Everything that decides what a run does.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Plan {
    backup: PathBuf,
    /// Never empty for a preview or a restore: for the library, an empty list means all games.
    only: Vec<String>,
    saves_only: bool,
    prepare: bool,
    /// For preparing games without their own setting.
    proton: Option<PathBuf>,
}

#[derive(Default)]
struct State {
    /// The chosen backup.
    backup: Option<PathBuf>,
    games: Vec<GameReport>,
    /// The user's own ticks by game name, kept over a new check.
    ticks: HashMap<String, bool>,
    /// The next list is wanted for these games: the others start unticked.
    wanted: Option<Wanted>,
    /// The user chose to go on without umu-launcher (the games without a Windows folder are left out).
    umu_skipped: bool,
    previewed: Option<Plan>,
    /// What the last preview found for each ticked game, by name (fresher than the scan: shown on the tiles).
    preview: HashMap<String, GameReport>,
    /// When Steam on Linux last started each game (seconds since 1970), by appid; 0 = never or unknown.
    played: HashMap<u64, u64>,
}

struct Wanted {
    games: Vec<(u64, String)>,
    /// Run the preview right away. (It changes nothing.)
    preview: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

mod text {
    pub const SAME: &str = "= same as backup";
    pub const NEW: &str = "new";
    pub const NEWER_BACKUP: &str = "▲ backup is newer";
    pub const NEWER_HERE: &str = "⚠ Local save is newer";
    pub const DIFFERENT: &str = "differs from backup";
    pub const NO_FOLDER: &str = "no Windows folder yet";
    pub const PREPARE: &str = "not started yet";
    pub const PROBLEM: &str = "problem - see preview";
    pub const NOTHING: &str = "nothing to restore";
    pub const LINUX_VERSION: &str = "Linux version";
    pub const ONLY_PICTURES: &str = "Only pictures";
    pub const CHOOSE: &str = "Select your Ludusavi backup first.";
    pub const DIALOG: &str = "Select your Ludusavi backup";
    pub const NOT_A_BACKUP: &str =
        "isn't a Ludusavi backup. Choose the folder Ludusavi saves its backups to.";
    pub const ONE_GAME: &str = "is the folder of one game. Choose the folder above it.";
    pub const GONE: &str = "isn't there. Mount its drive, or select another backup.";
    pub const CHECKING: &str = "Reading…";
    pub const PREVIEWING: &str = "Checking…";
    pub const RESTORING: &str = "Restoring…";
    // the same with the game being worked on
    pub const CHECKING_GAME: &str = "Reading %0";
    pub const PREVIEWING_GAME: &str = "Checking %0";
    pub const RESTORING_GAME: &str = "Restoring %0";
    pub const NEWER_WARNING: &str = "The save on this PC is newer. It's kept as a safety copy, but check first: a newer save isn't always further in the game.";
    pub const CRASHED: &str =
        "Something went wrong. Nothing was deleted; Activity shows what was done.";
    pub const CHANGED: &str = "The selection changed. Run the preview again.";
    pub const NOT_SET_UP: &str = "This game isn't set up on Linux yet, so it was left out. Nisse can set it up once umu-launcher is there (Settings), or start the game once in Steam.";
    pub const NO_PROTON: &str = "This game isn't set up on Linux yet, and no Proton is installed to set it up with. Install one in Steam (Library > Tools), then preview again.";
    pub const NOT_SET_UP_FAILED: &str =
        "Nisse couldn't set this game up on Linux. Start it once in Steam, then preview again.";
    pub const NOT_SET_UP_NO_UMU: &str = "This game isn't set up on Linux yet, so it was left out. Download umu-launcher in Settings so Nisse can set it up, or start the game once in Steam.";
}

fn plan(app: &App, s: &State, only: Vec<String>) -> Option<Plan> {
    let r = app.global::<Restore>();
    Some(Plan {
        backup: s.backup.clone()?,
        only,
        saves_only: r.get_saves_only(),
        // games never started here get their Windows folder first, whenever umu-launcher is there
        prepare: r.get_prepare(),
        proton: crate::proton_choice(),
    })
}

/// "~/x" as the user types it.
fn expand(path: &str) -> PathBuf {
    let path = path.trim();
    match (path.strip_prefix("~/"), util::home()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path),
    }
}

/// A Ludusavi backup: a folder with one folder per game, which has a mapping.yaml.
fn is_backup(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|rd| {
        rd.flatten()
            .any(|e| e.path().join("mapping.yaml").is_file())
    })
}

/// Why this folder can't be used; None = it can.
fn problem(folder: &Path) -> Option<String> {
    let place = util::tilde(folder);
    if is_backup(folder) {
        None
    } else if !folder.is_dir() {
        Some(format!("{place} {}", crate::t(text::GONE)))
    } else if folder.join("mapping.yaml").is_file() {
        Some(format!("{place} {}", crate::t(text::ONE_GAME)))
    } else {
        Some(format!("{place} {}", crate::t(text::NOT_A_BACKUP)))
    }
}

fn set_backup(app: &App, s: &mut State, folder: &Path) {
    forget_preview(app, s);
    s.backup = Some(folder.to_path_buf());
    s.games.clear();
    s.ticks.clear();
    show_games(app, s);
    let r = app.global::<Restore>();
    r.set_backup(util::tilde(folder).into());
    r.set_checked(false);
}

/// Use this backup from now on, and list its games. A folder that isn't a backup changes nothing.
fn use_backup(app: &App, folder: &Path) {
    let r = app.global::<Restore>();
    if busy(app) {
        return;
    }
    if let Some(why) = problem(folder) {
        r.set_error(why.into());
        return;
    }
    let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
    STATE.with_borrow_mut(|s| set_backup(app, s, &folder));
    let remembered = settings::set_path(settings::BACKUP, &folder);
    check(app);
    if let Err(e) = remembered {
        r.set_hint(crate::tf("Couldn't remember this for next time: %0", &[&e]).into());
    }
}

/// The desktop's folder dialog.
fn select(app: &App) {
    let r = app.global::<Restore>();
    if busy(app) || r.get_choosing() {
        return;
    }
    r.set_choosing(true);
    let start = STATE.with_borrow(|s| s.backup.clone()).or_else(util::home);
    let choose = CHOOSER.get();
    let title = crate::t(text::DIALOG);
    job(
        app,
        move || choose(&title, start.as_deref()),
        |app, result| {
            let r = app.global::<Restore>();
            r.set_choosing(false);
            match result {
                Ok(Some(folder)) => use_backup(app, &folder),
                Ok(None) => {}
                Err(e) => {
                    r.set_no_dialog(true);
                    r.set_error(
                        crate::tf("No folder dialog (%0). Type the folder instead.", &[&e]).into(),
                    );
                }
            }
        },
    );
}

/// The screen is shown: list the games of the remembered backup.
fn opened(app: &App) {
    let r = app.global::<Restore>();
    let chosen = STATE.with_borrow(|s| s.backup.clone());
    // the list again, in the language chosen now, ticked games first
    STATE.with_borrow_mut(|s| {
        reorder(app, s);
        show_games(app, s);
    });
    // umu-launcher was installed or downloaded since: the games without a Windows folder can be prepared
    let umu = nisse_core::umu::find().is_some();
    if r.get_prepare() != umu && !busy(app) {
        r.set_prepare(umu);
        r.set_checked(false);
    }
    if busy(app) || r.get_checked() || r.get_done() {
        return;
    }
    if let Some(folder) = chosen {
        match problem(&folder) {
            Some(why) => r.set_error(why.into()),
            None => check(app),
        }
    }
}

fn options(p: &Plan, apply: bool) -> restore::Options {
    restore::Options {
        source: Source::Backup(p.backup.clone()),
        only: p.only.clone(),
        saves_only: p.saves_only,
        apply,
        create_prefix: p.prepare,
        proton: p.proton.clone(),
        manifest: None,
        verbose: false,
        json: false,
    }
}

/// Steam's own default Proton can be read (so the library finds a Proton without Nisse's pick).
fn steam_default_known() -> bool {
    nisse_core::steam::Steam::locate().is_ok_and(|s| s.proton_for(0, None).is_ok())
}

fn selectable(g: &GameReport) -> bool {
    !matches!(
        g.state,
        GameState::NotInstalled | GameState::NoAppId | GameState::Unusable
    )
}

/// All there is to copy are pictures (often the previews of saves).
fn only_pictures(g: &GameReport) -> bool {
    g.copied > 0 && g.pictures == g.copied
}

/// Steam runs the game's Linux version, and the backup has nothing else for it than files for the Windows
/// version.
fn only_for_windows(g: &GameReport) -> bool {
    g.for_windows > 0 && g.copied == 0
}

/// Safe to restore: something to copy (not just pictures), and nothing here with a newer date. After a scan nothing is ticked
/// (the user ticks what to restore); games whose restore was asked for (game page, after migrating) are ticked if this holds.
fn worth_restoring(g: &GameReport) -> bool {
    selectable(g) && g.copied > g.pictures && g.newer_here == 0 && g.failed == 0
}

fn is_ticked(s: &State, g: &GameReport) -> bool {
    selectable(g) && s.ticks.get(&g.name).copied().unwrap_or(false)
}

fn ticked_names(s: &State) -> Vec<String> {
    let ticked = s.games.iter().filter(|g| is_ticked(s, g));
    ticked.map(|g| g.name.clone()).collect()
}

/// How many files of the backup a restore leaves out, other than settings, logs, files for the Windows
/// version of a game that runs as a Linux game, and what failed.
fn left_out(g: &GameReport) -> usize {
    g.skipped.saturating_sub(g.failed + g.for_windows)
}

/// The files left out on purpose that aren't settings: log files, and files for the Windows version.
fn others_left_out(g: &GameReport) -> Vec<String> {
    let mut texts = Vec::new();
    if g.for_windows > 0 {
        texts.push(crate::plural(
            g.for_windows as u64,
            "%0 file for the Windows version left out",
            "%0 files for the Windows version left out",
        ));
    }
    if g.logs_skipped > 0 {
        texts.push(crate::plural(
            g.logs_skipped as u64,
            "%0 log file left out",
            "%0 log files left out",
        ));
    }
    texts
}

fn left_out_text(g: &GameReport) -> String {
    crate::plural(left_out(g) as u64, "%0 file left out", "%0 files left out")
}

fn status(g: &GameReport) -> (String, Tone) {
    if g.failed > 0 {
        return (crate::t(text::PROBLEM), Tone::Warning);
    }
    match g.state {
        GameState::NoPrefix if g.copied == 0 => (crate::t(text::NO_FOLDER), Tone::Warning),
        _ if g.newer_here > 0 => (crate::t(text::NEWER_HERE), Tone::Warning),
        _ if left_out(g) > 0 => (format!("⚠ {}", left_out_text(g)), Tone::Warning),
        _ if only_for_windows(g) => (crate::t(text::LINUX_VERSION), Tone::Neutral),
        _ if only_pictures(g) => (crate::t(text::ONLY_PICTURES), Tone::Neutral),
        GameState::Prepare => (crate::t(text::PREPARE), Tone::Neutral),
        _ if g.newer_in_backup > 0 => (crate::t(text::NEWER_BACKUP), Tone::Good),
        _ if g.replaced > 0 => (crate::t(text::DIFFERENT), Tone::Neutral),
        _ if g.copied > 0 => (crate::t(text::NEW), Tone::Good),
        _ if g.same > 0 => (crate::t(text::SAME), Tone::Neutral),
        _ => (crate::t(text::NOTHING), Tone::Neutral),
    }
}

/// The save on this PC is newer than the backup's (and restoring had no other problem).
fn newer_here(g: &GameReport) -> bool {
    g.newer_here > 0 && g.failed == 0
}

/// Something else to look at before restoring (shown with a warning).
fn needs_attention(g: &GameReport) -> bool {
    status(g).1 == Tone::Warning && !newer_here(g)
}

/// Whether a game is of the kind the filter shows: "all", "restore" (safe to restore), "newer", "attention" or
/// "selected".
fn of_kind(s: &State, g: &GameReport, kind: &str) -> bool {
    match kind {
        "restore" => worth_restoring(g),
        "newer" => newer_here(g),
        "attention" => needs_attention(g),
        "selected" => is_ticked(s, g),
        _ => true,
    }
}

/// The games listed: those that can be restored, of the filter's kind, matching the search.
fn shown<'a>(app: &App, s: &'a State) -> Vec<&'a GameReport> {
    let r = app.global::<Restore>();
    let (kind, search) = (r.get_show(), r.get_search());
    let fits = |g: &&GameReport| {
        selectable(g) && of_kind(s, g, &kind) && filter::name_matches(&g.name, &search)
    };
    s.games.iter().filter(fits).collect()
}

/// The Sort by menu, in its order (restore.slint).
mod by {
    pub const NAME_DOWN: i32 = 1;
    pub const PLAYED: i32 = 2;
    pub const PLAYED_UP: i32 = 3;
}

fn played(s: &State, g: &GameReport) -> u64 {
    g.appid
        .and_then(|id| s.played.get(&id).copied())
        .unwrap_or(0)
}

/// Sort the games as the Sort by menu says (equal ones stay in name order).
fn sort(app: &App, s: &mut State) {
    let how = app.global::<Restore>().get_sort();
    let mut games = std::mem::take(&mut s.games);
    filter::sort_by_name(&mut games, |g| g.name.clone(), how == by::NAME_DOWN);
    if matches!(how, by::PLAYED | by::PLAYED_UP) {
        filter::sort_by_played(&mut games, |g| played(s, g), how == by::PLAYED);
    }
    s.games = games;
}

fn show_games(app: &App, s: &State) {
    let r = app.global::<Restore>();
    let listed = shown(app, s);
    let prepare = r.get_prepare();
    let rows = listed.iter().map(|g| {
        let (status, tone) = status(g);
        // after a preview, what it found for the ticked games
        let now = s.preview.get(&g.name).unwrap_or(g);
        let (ribbon, ribbon_tone, dim) = ribbon(now);
        crate::ChoiceGame {
            status: status.into(),
            tone,
            ribbon: ribbon.into(),
            ribbon_tone,
            dim,
            tip: tip(s, now, prepare).into(),
            ticked: is_ticked(s, g),
            // always, like the size on Migrate's games
            right: filter::played(played(s, g)).into(),
            ..crate::choice_game(g.appid, &g.name)
        }
    });
    r.set_games(model(rows.collect()));
    r.set_hidden((s.games.iter().filter(|g| !selectable(g)).count()) as i32);
    let ticked = ticked_names(s);
    r.set_selected(ticked.len() as i32);
    let restorable = || s.games.iter().filter(|g| selectable(g));
    r.set_total(restorable().count() as i32);
    r.set_to_restore(restorable().filter(|g| worth_restoring(g)).count() as i32);
    r.set_newer(restorable().filter(|g| newer_here(g)).count() as i32);
    r.set_attention(restorable().filter(|g| needs_attention(g)).count() as i32);
    let shown_selected = listed.iter().filter(|g| is_ticked(s, g)).count();
    r.set_shown_selected(shown_selected as i32);
    r.set_hidden_selected((ticked.len() - shown_selected) as i32);
}

/// A game's result in a few words, on its tile's picture: the text, its tone, and whether the game is shown
/// faded (nothing new for it).
fn ribbon(g: &GameReport) -> (String, Tone, bool) {
    let files = |n: usize| crate::plural(n as u64, "✓ %0 file to restore", "✓ %0 files to restore");
    if g.failed > 0 {
        return (crate::t("⚠ Problem"), Tone::Warning, false);
    }
    match g.state {
        GameState::NoPrefix if g.copied == 0 => {
            (crate::t("⚠ Not set up yet"), Tone::Warning, false)
        }
        _ if g.newer_here > 0 => (crate::t(text::NEWER_HERE), Tone::Warning, false),
        _ if left_out(g) > 0 => {
            // a text of its own: some languages need a shorter one here
            let n = left_out(g) as u64;
            let text = crate::plural(n, "⚠ %0 file left out", "⚠ %0 files left out");
            (text, Tone::Warning, false)
        }
        _ if only_for_windows(g) => (crate::t(text::LINUX_VERSION), Tone::Neutral, true),
        _ if only_pictures(g) => (crate::t(text::ONLY_PICTURES), Tone::Neutral, true),
        GameState::Prepare => (crate::t("Set up first"), Tone::Neutral, false),
        _ if g.copied > 0 => (files(g.copied), Tone::Good, false),
        _ if g.same > 0 => (crate::t("= Already the same"), Tone::Neutral, true),
        _ => (crate::t("Nothing to restore"), Tone::Neutral, true),
    }
}

/// A file date as a day ("2026-10-16").
fn day(t: Option<std::time::SystemTime>) -> String {
    let secs = t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    secs.and_then(|d| util::day(d.as_secs()))
        .unwrap_or_else(|| "?".into())
}

/// More about a game, shown while the pointer is over it: the files, both saves side by side when the
/// backup would replace files here, when it was last played, and what needs doing.
fn tip(s: &State, g: &GameReport, prepare: bool) -> String {
    let mut lines = Vec::new();
    let mut counts = Vec::new();
    if g.copied > 0 {
        counts.push(crate::plural(
            g.copied as u64,
            "%0 file to restore",
            "%0 files to restore",
        ));
    }
    if g.same > 0 {
        counts.push(crate::plural(
            g.same as u64,
            "%0 already the same",
            "%0 already the same",
        ));
    }
    if g.settings_skipped > 0 {
        let n = g.settings_skipped as u64;
        counts.push(crate::plural(
            n,
            "%0 Windows setting left out",
            "%0 Windows settings left out",
        ));
    }
    counts.extend(others_left_out(g));
    if left_out(g) > 0 {
        counts.push(left_out_text(g));
    }
    if g.failed > 0 {
        counts.push(crate::plural(g.failed as u64, "%0 failed", "%0 failed"));
    }
    if !counts.is_empty() {
        lines.push(counts.join(" · "));
    }
    if g.replaced > 0 {
        lines.push(crate::tf(
            "Backup: saved %0 · %1",
            &[&day(g.backup_date), &util::human(g.backup_bytes)],
        ));
        lines.push(crate::tf(
            "This PC: saved %0 · %1",
            &[&day(g.here_date), &util::human(g.here_bytes)],
        ));
    }
    if let Some(when) = util::day(played(s, g)) {
        // maybe on another PC: Steam's account keeps the date (Steam::play_dates)
        lines.push(crate::tf("Last played: %0", &[&when]));
    }
    if g.newer_here > 0 {
        // a new game started here makes a small save; a guess, so it says "may"
        lines.push(if g.here_bytes.saturating_mul(2) < g.backup_bytes {
            crate::t("This PC's save is much smaller: it may be a new game started here. Then the backup has your progress.")
        } else {
            crate::t("A newer save isn't always further in the game. Not sure? Start the game and look.")
        });
        lines.push(crate::t(
            "Ticked, the backup replaces it and this PC's save is kept as a safety copy. Unticked, this PC's save stays.",
        ));
    }
    let newer = crate::t(text::NEWER_WARNING);
    let notes = item(g, false, prepare).note;
    lines.extend(notes.lines().filter(|n| *n != newer).map(str::to_string));
    lines.join("\n")
}

/// A preview counts only for exactly what was previewed.
fn forget_preview(app: &App, s: &mut State) {
    s.previewed = None;
    s.preview.clear();
    let r = app.global::<Restore>();
    r.set_previewed(false);
    r.set_preview(model(Vec::new()));
    r.set_hint(SharedString::new());
}

/// One game of a preview or a result. `prepare`: games without a Windows folder were to get one.
fn item(g: &GameReport, done: bool, prepare: bool) -> PreviewItem {
    let mut lines = Vec::new();
    let n = |count: usize| count as u64;
    if g.state == GameState::Prepare {
        lines.push(if done {
            format!("✓ {}", crate::t("Windows folder set up"))
        } else {
            crate::t("Windows folder set up first (a few minutes)")
        });
    }
    if g.copied > 0 {
        let copied = if done {
            crate::plural(n(g.copied), "%0 file restored", "%0 files restored")
        } else {
            crate::plural(n(g.copied), "%0 file to restore", "%0 files to restore")
        };
        lines.push(format!("✓ {copied}"));
    }
    if g.replaced > 0 {
        lines.push(crate::plural(
            n(g.replaced),
            "%0 file replaced, the old one is kept",
            "%0 files replaced, the old ones are kept",
        ));
    }
    if g.same > 0 {
        let same = crate::plural(
            n(g.same),
            "%0 file already the same",
            "%0 files already the same",
        );
        lines.push(format!("= {same}"));
    }
    if g.settings_skipped > 0 {
        let left_out = crate::plural(
            n(g.settings_skipped),
            "%0 file left out (Windows settings)",
            "%0 files left out (Windows settings)",
        );
        lines.push(format!("– {left_out}"));
    }
    lines.extend(others_left_out(g).iter().map(|text| format!("– {text}")));
    if left_out(g) > 0 {
        lines.push(format!("– {}", left_out_text(g)));
    }
    if g.failed > 0 {
        let failed = crate::plural(n(g.failed), "%0 file failed", "%0 files failed");
        lines.push(format!("✗ {failed}"));
    }
    let mut notes: Vec<String> = g.todo.iter().map(|t| t.to_string()).collect();
    if g.no_place > 0 {
        // the library's line points at the command line's output
        let (game, files) = (g.name.clone(), n(g.no_place));
        let theirs = Msg::TodoNoPlace { game, files }.to_string();
        notes.retain(|note| *note != theirs);
        notes.push(crate::plural(
            files,
            "%0 file was left out: on Windows it wasn't in one of this game's usual folders, so Nisse can't tell where it belongs on Linux. It's still in your backup.",
            "%0 files were left out: on Windows they weren't in one of this game's usual folders, so Nisse can't tell where they belong on Linux. They're still in your backup.",
        ));
    }
    if g.for_windows > 0 {
        let (game, files) = (g.name.clone(), n(g.for_windows));
        let theirs = Msg::TodoLinuxVersion { game, files }.to_string();
        notes.retain(|note| *note != theirs);
        notes.push(crate::t("Steam runs this game's Linux version, which keeps its saves somewhere else, so the files for the Windows version were left out. They're still in your backup. Want to use them? Choose Proton in the game's Properties > Compatibility in Steam, then press Read again."));
    }
    if only_pictures(g) && !done {
        notes.push(crate::t("Only pictures are left to restore for this game, no save files. Tick it if you want them anyway."));
    }
    // The library's hints are for the command line ("--create-prefix", "--proton DIR"); here the tick
    // box and Settings do that.
    if g.state == GameState::NoPrefix {
        let game = g.name.clone();
        let start_once = Msg::TodoStartOnce { game: game.clone() }.to_string();
        let not_created = Msg::TodoPrefixNotCreated { game }.to_string();
        notes.retain(|n| *n != start_once && !n.starts_with(&not_created));
        let umu = nisse_core::umu::find().is_some();
        notes.push(crate::t(if !umu {
            text::NOT_SET_UP_NO_UMU
        } else if !prepare {
            text::NOT_SET_UP
        } else if crate::proton_choice().is_none() && !steam_default_known() {
            text::NO_PROTON
        } else {
            text::NOT_SET_UP_FAILED
        }));
    }
    if g.newer_here > 0 && !done {
        notes.insert(0, crate::t(text::NEWER_WARNING));
    }
    PreviewItem {
        name: g.name.as_str().into(),
        lines: lines.join("\n").into(),
        note: notes.join("\n").into(),
        tone: if g.failed > 0 || !notes.is_empty() {
            Tone::Warning
        } else {
            Tone::Good
        },
    }
}

/// What a run does, for the line above its progress bar.
#[derive(Clone, Copy)]
enum Busy {
    Reading,
    Checking,
    Restoring,
}

impl Busy {
    /// Before the first game, and with a game's name in it (%0).
    fn texts(self) -> (&'static str, &'static str) {
        match self {
            Busy::Reading => (text::CHECKING, text::CHECKING_GAME),
            Busy::Checking => (text::PREVIEWING, text::PREVIEWING_GAME),
            Busy::Restoring => (text::RESTORING, text::RESTORING_GAME),
        }
    }
}

/// Where a run is: which game, and how many files so far.
#[derive(Clone)]
struct Progress {
    /// Lower case; empty = all games, how many isn't known.
    chosen: Vec<String>,
    started: usize,
    game: String,
    files: usize,
}

impl Progress {
    fn new(only: &[String]) -> Progress {
        Progress {
            chosen: only.iter().map(|n| n.to_lowercase()).collect(),
            started: 0,
            game: String::new(),
            files: 0,
        }
    }

    /// True = something to show changed.
    fn event(&mut self, e: &Event) -> bool {
        match e {
            Event::Section { name, .. } => {
                let name = name.to_string();
                // preparing a game has sections of its own
                if !self.chosen.is_empty() && !self.chosen.contains(&name.to_lowercase()) {
                    return false;
                }
                self.started += 1;
                self.game = name;
                true
            }
            Event::Message {
                level: Level::Copy, ..
            } => {
                self.files += 1;
                true
            }
            _ => false,
        }
    }

    /// On the window's thread: texts are translated only there.
    fn line(&self, busy: Busy) -> String {
        let (plain, with_game) = busy.texts();
        let mut parts = vec![if self.game.is_empty() {
            crate::t(plain)
        } else {
            crate::tf(with_game, &[&self.game])
        }];
        if !self.chosen.is_empty() && self.started > 0 {
            parts.push(crate::tf(
                "game %0 of %1",
                &[&self.started, &self.chosen.len()],
            ));
        }
        if self.files > 0 {
            parts.push(crate::plural(self.files as u64, "%0 file", "%0 files"));
        }
        parts.join(" · ")
    }

    /// Finished games; below 0 = not known.
    fn part(&self) -> f32 {
        match self.chosen.len() {
            0 => -1.0,
            n => (self.started.saturating_sub(1) as f32 / n as f32).min(1.0),
        }
    }
}

/// Run something in the library away from the window, with its file count shown.
fn start(
    app: &App,
    busy: Busy,
    p: Plan,
    apply: bool,
    done: impl FnOnce(&App, Result<Report, String>) + Send + 'static,
) {
    let r = app.global::<Restore>();
    r.set_busy(true);
    let shared = app.global::<Shared>();
    shared.set_busy(true);
    shared.set_changing(apply);
    r.set_busy_text(crate::t(busy.texts().0).into());
    r.set_progress(-1.0);
    r.set_error(SharedString::new());
    let weak = app.as_weak();
    job(
        app,
        move || {
            let now = RefCell::new(Progress::new(&p.only));
            let shown = Cell::new(None::<Instant>);
            let reporter = move |e: Event| {
                let mut now = now.borrow_mut();
                let game = now.started;
                if !now.event(&e) {
                    return;
                }
                // a new game is shown at once, the file count at most ten times a second
                let soon = Duration::from_millis(100);
                if now.started == game && shown.get().is_some_and(|t| t.elapsed() < soon) {
                    return;
                }
                shown.set(Some(Instant::now()));
                let now = now.clone();
                let _ = weak.upgrade_in_event_loop(move |app| {
                    let r = app.global::<Restore>();
                    r.set_busy_text(now.line(busy).into());
                    r.set_progress(now.part());
                });
            };
            // A crash in there must not leave the screen busy forever.
            let run =
                || report::with_reporter(reporter, || restore::run_report(options(&p, apply)));
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
                Ok(result) => result.map_err(|e| format!("{e:#}")),
                // English here: translated with the other errors below, on the window's thread
                Err(_) => Err(text::CRASHED.to_string()),
            }
        },
        move |app, result| {
            // a cancel belongs to this run only
            util::reset_interrupted();
            let r = app.global::<Restore>();
            r.set_busy(false);
            let shared = app.global::<Shared>();
            shared.set_busy(false);
            shared.set_changing(false);
            if let Err(e) = &result {
                r.set_error(crate::t(e).into());
            }
            done(app, result);
        },
    );
}

fn busy(app: &App) -> bool {
    app.global::<Shared>().get_busy()
}

fn check(app: &App) {
    if busy(app) {
        return;
    }
    let r = app.global::<Restore>();
    r.set_done(false);
    STATE.with_borrow_mut(|s| {
        forget_preview(app, s);
        s.games.clear();
        show_games(app, s);
    });
    r.set_checked(false);
    let Some(p) = STATE.with_borrow(|s| plan(app, s, Vec::new())) else {
        r.set_error(crate::t(text::CHOOSE).into());
        return;
    };
    if let Some(why) = problem(&p.backup) {
        r.set_error(why.into());
        return;
    }
    // Looking at everything is a dry run over all games.
    start(app, Busy::Reading, p, false, |app, result| {
        let Ok(report) = result else { return };
        if report.interrupted {
            return;
        }
        let r = app.global::<Restore>();
        r.set_checked(true);
        // read: the backup folds into one line
        r.set_editing(false);
        STATE
            .with_borrow_mut(|s| {
                s.games = report.games;
                s.played = last_played(&s.games);
                let then = only_wanted(app, s);
                reorder(app, s);
                show_games(app, s);
                then && !ticked_names(s).is_empty()
            })
            .then(|| preview(app));
    });
}

/// When Steam on Linux last started the games (by appid; games it doesn't know are left out).
fn last_played(games: &[GameReport]) -> HashMap<u64, u64> {
    let Ok(steam) = nisse_core::steam::Steam::locate() else {
        return HashMap::new();
    };
    let mut dates = steam.play_dates();
    dates.retain(|id, _| games.iter().any(|g| g.appid == Some(*id)));
    dates
}

/// Tick only the wanted games, those worth restoring (a newer save here stays unticked).
/// True = their preview is wanted, too.
fn only_wanted(app: &App, s: &mut State) -> bool {
    let r = app.global::<Restore>();
    r.set_notice(SharedString::new());
    let Some(wanted) = s.wanted.take() else {
        return false;
    };
    let is = |g: &GameReport, appid: u64| g.appid == Some(appid) && selectable(g);
    let missing: Vec<&str> = wanted
        .games
        .iter()
        .filter(|(id, _)| !s.games.iter().any(|g| is(g, *id)))
        .map(|(_, name)| name.as_str())
        .collect();
    if !missing.is_empty() {
        let line = crate::tf("This backup has no saves for %0.", &[&missing.join(", ")]);
        r.set_notice(line.into());
    }
    let mine = |g: &GameReport| wanted.games.iter().any(|(id, _)| is(g, *id));
    let tick = |g: &GameReport| mine(g) && worth_restoring(g);
    s.ticks = s.games.iter().map(|g| (g.name.clone(), tick(g))).collect();
    wanted.preview
}

/// No games are wanted any more; going on without umu-launcher is asked again next time.
fn end_visit(s: &mut State) {
    s.wanted = None;
    s.umu_skipped = false;
}

/// The user goes on without umu-launcher: the preview, with the games that have no Windows folder left out.
pub(crate) fn skip_umu(app: &App) {
    app.global::<Shared>().set_umu_ask(0);
    STATE.with_borrow_mut(|s| s.umu_skipped = true);
    preview(app);
}

/// umu-launcher is here now: the list is read again, so the games without a Windows folder get one.
pub(crate) fn umu_ready(app: &App) {
    let r = app.global::<Restore>();
    r.set_prepare(nisse_core::umu::find().is_some());
    if r.get_checked() && !busy(app) {
        check(app);
    }
}

/// Show the screen for one game.
pub(crate) fn for_game(app: &App, appid: u64, name: &str) {
    let wanted = Wanted {
        games: vec![(appid, name.to_string())],
        preview: false,
    };
    visit(app, wanted);
}

/// Show the screen with the preview for games that were just migrated. They have no Windows folder yet, so
/// they are prepared (with umu-launcher).
pub(crate) fn for_new_games(app: &App, games: Vec<(u64, String)>) {
    let wanted = Wanted {
        games,
        preview: true,
    };
    visit(app, wanted);
}

fn visit(app: &App, wanted: Wanted) {
    if busy(app) || wanted.games.is_empty() {
        return;
    }
    let r = app.global::<Restore>();
    r.set_done(false);
    STATE.with_borrow_mut(|s| {
        end_visit(s);
        s.wanted = Some(wanted);
        forget_preview(app, s);
    });
    // a list from before doesn't have these games or this option
    r.set_checked(false);
    app.set_page(Page::Restore);
    opened(app);
}

fn toggle(app: &App, index: i32) {
    if busy(app) {
        return;
    }
    STATE.with_borrow_mut(|s| {
        let shown = shown(app, s);
        let Some(g) = usize::try_from(index).ok().and_then(|i| shown.get(i)) else {
            return;
        };
        let (name, now) = (g.name.clone(), is_ticked(s, g));
        s.ticks.insert(name, !now);
        let had = s.previewed.is_some();
        forget_preview(app, s);
        if had {
            app.global::<Restore>()
                .set_hint(crate::t(text::CHANGED).into());
        }
        show_games(app, s);
    });
}

/// Sorted as chosen, ticked games first (see `crate::ticked_first`).
fn reorder(app: &App, s: &mut State) {
    sort(app, s);
    let ticked: std::collections::HashSet<String> = ticked_names(s).into_iter().collect();
    crate::ticked_first(&mut s.games, |g| ticked.contains(&g.name));
}

/// Tick (or untick) every game listed: all, or those the filter shows (ticks the filter hides stay). "Linux
/// save is newer" ones too: the preview says so first, and a replaced save is kept as a safety copy.
fn tick_all(app: &App, on: bool) {
    if busy(app) {
        return;
    }
    STATE.with_borrow_mut(|s| {
        let names: Vec<String> = shown(app, s).iter().map(|g| g.name.clone()).collect();
        let before = ticked_names(s);
        for name in names {
            s.ticks.insert(name, on);
        }
        if ticked_names(s) == before {
            return;
        }
        let had = s.previewed.is_some();
        forget_preview(app, s);
        if had {
            app.global::<Restore>()
                .set_hint(crate::t(text::CHANGED).into());
        }
        show_games(app, s);
    });
}

fn preview(app: &App) {
    if busy(app) {
        return;
    }
    // ticked games that need umu-launcher to get their Windows folder: ask to download it first
    let need = STATE.with_borrow(|s| {
        let umu = s.umu_skipped || nisse_core::umu::find().is_some();
        let needs = |g: &&GameReport| g.state == GameState::NoPrefix && is_ticked(s, g);
        if umu {
            0
        } else {
            s.games.iter().filter(needs).count()
        }
    });
    if need > 0 {
        app.global::<Shared>().set_umu_ask(need as i32);
        return;
    }
    let chosen = STATE.with_borrow_mut(|s| {
        forget_preview(app, s);
        reorder(app, s);
        show_games(app, s);
        plan(app, s, ticked_names(s))
    });
    let Some(p) = chosen.filter(|p| !p.only.is_empty()) else {
        return;
    };
    start(app, Busy::Checking, p.clone(), false, move |app, result| {
        let Ok(report) = result else { return };
        if report.interrupted {
            return;
        }
        let r = app.global::<Restore>();
        let prepare = r.get_prepare();
        let items = report.games.iter().map(|g| item(g, false, prepare));
        r.set_preview(model(items.collect()));
        let files: usize = report.games.iter().map(|g| g.copied).sum();
        r.set_preview_files(files as i32);
        // the result is on each game's tile; the bar above says it in one line
        let look = report.games.iter().filter(|g| ribbon(g).1 == Tone::Warning);
        let mut line = vec![if files == 0 {
            crate::t("Preview: nothing new to restore")
        } else {
            crate::plural(
                files as u64,
                "Preview: %0 file to restore",
                "Preview: %0 files to restore",
            )
        }];
        if report.games.iter().any(|g| g.replaced > 0) {
            line.push(crate::t("replaced files are kept"));
        }
        match look.count() {
            0 => {}
            n => line.push(crate::plural(
                n as u64,
                "%0 game needs a look",
                "%0 games need a look",
            )),
        }
        r.set_summary(line.join(" · ").into());
        r.set_previewed(true);
        STATE.with_borrow_mut(|s| {
            s.previewed = Some(p);
            s.preview = report
                .games
                .iter()
                .map(|g| (g.name.clone(), g.clone()))
                .collect();
            show_games(app, s);
        });
    });
}

/// The plan to carry out: what was previewed, if that is still exactly what is chosen.
fn allowed(app: &App) -> Option<Plan> {
    STATE.with_borrow(|s| {
        let now = plan(app, s, ticked_names(s))?;
        let previewed = s.previewed.clone()?;
        (previewed == now && !now.only.is_empty()).then_some(previewed)
    })
}

fn apply(app: &App) {
    let r = app.global::<Restore>();
    if busy(app) {
        return;
    }
    let Some(p) = allowed(app) else {
        STATE.with_borrow_mut(|s| forget_preview(app, s));
        r.set_hint(crate::t(text::CHANGED).into());
        return;
    };
    r.set_steam_ask((steam::STEAM.get().running)());
    if r.get_steam_ask() {
        return;
    }
    steam::forget(app);
    start(app, Busy::Restoring, p, true, |app, result| {
        STATE.with_borrow_mut(|s| forget_preview(app, s));
        let r = app.global::<Restore>();
        if let Ok(report) = result {
            let sum =
                |f: fn(&GameReport) -> usize| report.games.iter().map(f).sum::<usize>() as i32;
            let prepare = r.get_prepare();
            let items = report.games.iter().map(|g| item(g, true, prepare));
            r.set_result(model(items.collect()));
            r.set_result_copied(sum(|g| g.copied));
            r.set_result_kept(sum(|g| g.replaced));
            r.set_result_failed(sum(|g| g.failed));
            r.set_result_run(report.run.unwrap_or_default().into());
            r.set_result_stopped(report.interrupted);
            r.set_cloud_hint(Msg::CloudLocalHint.to_string().into());
            r.set_done(true);
        }
        forget_games(app);
        STATE.with_borrow_mut(end_visit);
        Data::get(app).invoke_reload();
    });
}

/// The lists are from before a change.
pub(crate) fn forget_games(app: &App) {
    STATE.with_borrow_mut(|s| {
        forget_preview(app, s);
        s.games.clear();
        s.ticks.clear();
        show_games(app, s);
    });
    app.global::<Restore>().set_checked(false);
}

/// Something else changed saves: nothing this screen shows is true any more.
pub(crate) fn outdated(app: &App) {
    forget_games(app);
    let r = app.global::<Restore>();
    r.set_done(false);
    r.set_result_run("".into());
    if app.get_page() == Page::Restore {
        opened(app);
    }
}

pub(crate) fn connect(app: &App) {
    let r = app.global::<Restore>();
    // The remembered backup, else Ludusavi's own default folder.
    let default = || util::home().map(|h| h.join("ludusavi-backup"));
    let start = settings::path(settings::BACKUP).or_else(|| default().filter(|p| is_backup(p)));
    if let Some(folder) = start {
        STATE.with_borrow_mut(|s| set_backup(app, s, &folder));
    }
    r.set_saves_only(settings::flag(settings::SAVES_ONLY).unwrap_or(true));
    // Games that were never started get their Windows folder made first, when umu-launcher is there.
    r.set_prepare(nisse_core::umu::find().is_some());
    macro_rules! on {
        ($on:ident, $f:expr) => {{
            let weak = app.as_weak();
            r.$on(move || {
                if let Some(app) = weak.upgrade() {
                    $f(&app);
                }
            });
        }};
    }
    on!(on_check, check);
    on!(on_preview_now, preview);
    on!(on_restore_now, apply);
    on!(on_options_changed, |app: &App| {
        if app.global::<Restore>().get_checked() {
            check(app);
        }
    });
    on!(on_select_backup, select);
    on!(on_opened, opened);
    on!(on_refilter, |app: &App| STATE
        .with_borrow(|s| show_games(app, s)));
    // a new order on the user's choice: only sorted, ticked games stay where the order puts them
    on!(on_resort, |app: &App| STATE.with_borrow_mut(|s| {
        sort(app, s);
        show_games(app, s);
    }));
    on!(on_left, |app: &App| {
        // a visit for some games ends when the screen is left
        if !busy(app) {
            STATE.with_borrow_mut(end_visit);
        }
    });
    on!(on_again, |app: &App| app
        .global::<Restore>()
        .set_done(false));
    on!(on_select_all, |app: &App| tick_all(app, true));
    on!(on_select_none, |app: &App| tick_all(app, false));
    r.on_cancel(util::cancel);
    let weak = app.as_weak();
    r.on_use_path(move |path| {
        if let Some(app) = weak.upgrade() {
            use_backup(&app, &expand(&path));
        }
    });
    let weak = app.as_weak();
    r.on_toggle(move |i| {
        if let Some(app) = weak.upgrade() {
            toggle(&app, i);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(state: GameState) -> GameReport {
        GameReport {
            name: "G".into(),
            appid: Some(1),
            state,
            files: 2,
            copied: 2,
            pictures: 0,
            replaced: 0,
            newer_here: 0,
            newer_in_backup: 0,
            backup_date: None,
            here_date: None,
            backup_bytes: 0,
            here_bytes: 0,
            same: 0,
            skipped: 0,
            no_place: 0,
            for_windows: 0,
            settings_skipped: 0,
            logs_skipped: 0,
            failed: 0,
            todo: Vec::new(),
        }
    }

    #[test]
    fn progress() {
        let section = |name: &str| Event::Section {
            name: name.into(),
            meta: "".into(),
        };
        let copy = Event::Message {
            level: Level::Copy,
            text: "x".into(),
        };
        let mut p = Progress::new(&["Hades".into(), "Foo".into()]);
        assert_eq!(
            (p.line(Busy::Restoring).as_str(), p.part()),
            ("Restoring…", 0.0)
        );
        assert!(p.event(&section("hades")) && p.event(&copy));
        assert!(!p.event(&section("101")), "not one of the games");
        assert_eq!(
            p.line(Busy::Restoring),
            "Restoring hades · game 1 of 2 · 1 file"
        );
        assert!(p.event(&section("Foo")));
        assert_eq!(p.part(), 0.5);
        let mut all = Progress::new(&[]);
        assert!(all.event(&section("Any")));
        assert_eq!(
            (all.line(Busy::Reading).as_str(), all.part()),
            ("Reading Any", -1.0)
        );
    }

    #[test]
    fn what_is_worth_restoring() {
        assert!(worth_restoring(&g(GameState::Ready)));
        assert!(!worth_restoring(&g(GameState::NotInstalled)));
        let newer = GameReport {
            newer_here: 1,
            ..g(GameState::Ready)
        };
        assert!(!worth_restoring(&newer));
        assert_eq!(status(&newer).0, crate::t(text::NEWER_HERE));
        let same = GameReport {
            copied: 0,
            same: 2,
            ..g(GameState::Ready)
        };
        assert!(!worth_restoring(&same));
        let failing = GameReport {
            failed: 1,
            ..g(GameState::Ready)
        };
        assert!(!worth_restoring(&failing));
    }

    #[test]
    fn files_left_out_are_said() {
        // what is there is the same, but not everything was restored
        let some = GameReport {
            copied: 0,
            same: 2,
            skipped: 3,
            no_place: 3,
            ..g(GameState::Ready)
        };
        assert_eq!(
            ribbon(&some),
            ("⚠ 3 files left out".into(), Tone::Warning, false)
        );
        assert_eq!(status(&some).0, "⚠ 3 files left out");
        assert!(needs_attention(&some) && !worth_restoring(&some));
        let tip = tip(&State::default(), &some, false);
        assert!(
            tip.contains("2 already the same · 3 files left out"),
            "{tip}"
        );
        assert!(tip.contains("still in your backup"), "{tip}");
        let shown = item(&some, true, false);
        assert!(shown.lines.contains("– 3 files left out"));
        assert!(shown.note.contains("3 files were left out"));
        assert_eq!(shown.tone, Tone::Warning);
        // the rest of a game can still be restored
        let rest = GameReport {
            copied: 1,
            ..some.clone()
        };
        assert!(worth_restoring(&rest) && needs_attention(&rest));
        // a failed file is a problem, not one left out
        let failed = GameReport {
            skipped: 1,
            failed: 1,
            no_place: 0,
            ..some
        };
        assert_eq!(ribbon(&failed).0, "⚠ Problem");
        assert!(!item(&failed, true, false).lines.contains("left out"));
    }

    #[test]
    fn a_linux_game_doesnt_get_windows_saves() {
        let (game, files) = ("G".to_string(), 2);
        let linux = GameReport {
            copied: 0,
            skipped: 2,
            for_windows: 2,
            todo: vec![Msg::TodoLinuxVersion { game, files }.into()],
            ..g(GameState::Ready)
        };
        assert_eq!(
            ribbon(&linux),
            ("Linux version".into(), Tone::Neutral, true)
        );
        assert!(!worth_restoring(&linux) && !needs_attention(&linux));
        let tip = tip(&State::default(), &linux, true);
        assert!(
            tip.starts_with("2 files for the Windows version left out\n"),
            "{tip}"
        );
        // in the window's words, once
        assert!(tip.contains("Choose Proton") && !tip.contains("run this again"));
        // what both versions share can still be restored, and a newer save here still counts
        let shared = GameReport {
            copied: 1,
            ..linux.clone()
        };
        assert!(worth_restoring(&shared));
        assert_eq!(ribbon(&shared).0, "✓ 1 file to restore");
        let newer = GameReport {
            newer_here: 1,
            ..shared
        };
        assert!(newer_here(&newer));
    }

    #[test]
    fn logs_and_pictures_alone_arent_worth_restoring() {
        let log = GameReport {
            copied: 0,
            same: 3,
            logs_skipped: 1,
            ..g(GameState::Ready)
        };
        assert_eq!(ribbon(&log).0, "= Already the same");
        assert!(!worth_restoring(&log) && !needs_attention(&log));
        let mut s = State::default();
        let text = tip(&s, &log, true);
        assert_eq!(text, "3 already the same · 1 log file left out");
        // the date can be from another PC, so it doesn't say where
        s.played.insert(1, 1_500_000_000);
        let text = tip(&s, &log, true);
        assert!(text.contains("\nLast played: 2017-07-14"), "{text}");
        let pictures = GameReport {
            pictures: 2,
            ..g(GameState::Prepare)
        };
        assert_eq!(ribbon(&pictures).0, "Only pictures");
        assert!(!worth_restoring(&pictures) && !needs_attention(&pictures));
        assert!(item(&pictures, false, true).note.contains("no save files"));
        assert!(!item(&pictures, true, true).note.contains("no save files"));
        // a picture that comes with a save
        let both = GameReport {
            pictures: 1,
            ..pictures
        };
        assert!(worth_restoring(&both));
    }

    #[test]
    fn every_game_with_something_to_copy_is_in_a_list() {
        // a newer save in Steam's folder, and no Windows folder yet
        let newer = GameReport {
            newer_here: 1,
            ..g(GameState::Prepare)
        };
        assert!(newer_here(&newer) && !worth_restoring(&newer));
        assert!(!needs_attention(&newer), "in one of the two lists");
        let failing = GameReport { failed: 1, ..newer };
        assert!(needs_attention(&failing) && !newer_here(&failing));
        assert!(worth_restoring(&g(GameState::Prepare)));
    }

    #[test]
    fn unselectable_games_stay_unticked() {
        let mut s = State {
            games: vec![g(GameState::NotInstalled)],
            ..State::default()
        };
        s.ticks.insert("G".into(), true);
        assert!(ticked_names(&s).is_empty());
    }

    #[test]
    fn paths() {
        assert_eq!(expand(" /a b "), PathBuf::from("/a b"));
        if let Some(h) = util::home() {
            assert_eq!(expand("~/x"), h.join("x"));
        }
    }
}
