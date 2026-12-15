//! One game: its details, its history, and the two repairs. A repair runs only after its preview, and
//! only for what that preview was about.

use crate::{
    App, Data, DetailRow, FileNamesState, Fix, FixKind, FixLine, FixOutcome, Game, GameRun, Page,
    Shared, Tone, initials, job, migrate, model, restore, settings, steam,
};
use nisse_core::copies;
use nisse_core::msg::Msg;
use nisse_core::overview::{self, Details};
use nisse_core::prefix::{self, FileNames};
use nisse_core::report::{self, Event, Level};
use nisse_core::runlog::{self, Change, Run};
use nisse_core::util;
use slint::{ComponentHandle, SharedString};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq)]
struct Plan {
    appid: u64,
    kind: FixKind,
    /// What the new Windows folder is made with.
    proton: Option<PathBuf>,
}

#[derive(Default)]
struct State {
    appid: Option<u64>,
    name: String,
    /// What "Open ... folder" opens.
    folder: Option<PathBuf>,
    previewed: Option<Plan>,
    /// Loads started for this game: only the newest one is shown.
    loads: u64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

mod text {
    pub const CRASHED: &str =
        "Something went wrong. Nothing was deleted; Activity shows what was done.";
    pub const CHANGED: &str = "Something changed since the preview. Nothing was done; try again.";
    pub const UMU: &str = "Needs umu-launcher; see Settings.";
    pub const TOOLS: &str = "Needs the file-name tools (e2fsprogs); see Settings.";
    pub const NO_PROTON: &str = "No Proton chosen. Pick one in Settings, or for the game in Steam (Properties > Compatibility).";
    pub const GAME_RUNNING: &str = "A game is running. Quit it, then try again.";
}

struct Loaded {
    details: Result<Details, String>,
    safety_copies: usize,
    runs: Result<Vec<Run>, String>,
}

/// Steam and the run history are each read once.
fn load(appid: u64) -> Loaded {
    let steam = nisse_core::steam::Steam::locate().map_err(|e| format!("{e:#}"));
    let runs = runlog::runs().map_err(|e| format!("{e:#}"));
    let proton = crate::proton_choice();
    Loaded {
        details: steam.as_ref().map_err(Clone::clone).and_then(|steam| {
            overview::details_of(steam, appid, proton.as_deref()).map_err(|e| format!("{e:#}"))
        }),
        safety_copies: match (&steam, &runs) {
            (Ok(steam), Ok(runs)) => copies::copies_of(steam, runs)
                .iter()
                .filter(|c| c.appid == Some(appid))
                .count(),
            _ => 0,
        },
        runs,
    }
}

/// Where the newest restore put this game's saves, if that is still there.
fn save_folder(runs: &[Run], appid: u64) -> Option<PathBuf> {
    let saves = runs
        .iter()
        .flat_map(|r| &r.changes)
        .filter_map(|c| match c {
            Change::SaveCopied { appid: a, file, .. } if *a == appid => file.parent(),
            _ => None,
        });
    let mut folders = saves.filter(|p| p.is_absolute() && p.is_dir());
    folders.next().map(PathBuf::from)
}

fn history(runs: &[Run], appid: u64) -> Vec<GameRun> {
    let mut out = Vec::new();
    let undone = nisse_core::undo::Undone::new(runs);
    for r in runs {
        let mine = r.changes.iter().filter(|c| c.appid() == Some(appid));
        let mine: Vec<Change> = mine.cloned().collect();
        if mine.is_empty() {
            continue;
        }
        let done = r.end.as_ref().is_some_and(|e| e.exit_code == 0);
        out.push(GameRun {
            when: runlog::short_time(&r.header.started).into(),
            // in the same words as Activity
            what: format!(
                "{} · {}",
                crate::activity::command(&r.header.command),
                crate::activity::run_detail(&runlog::counts(&mine))
            )
            .into(),
            result: crate::activity::run_result(r).into(),
            tone: if done { Tone::Good } else { Tone::Warning },
            id: r.id.as_str().into(),
            can_undo: crate::activity::can_undo(&undone, r, Some(appid)),
        });
    }
    out
}

/// "Restored saves · 2 saves restored": the first part is a text of `activity::command`.
fn translated_what(what: &str) -> SharedString {
    match what.split_once(" · ") {
        Some((command, rest)) => format!("{} · {rest}", crate::t(command)).into(),
        None => crate::t(what).into(),
    }
}

/// Technical details: technical names are fine here, in the window's language where they have one.
fn technical(d: &Details) -> Vec<DetailRow> {
    let mut rows = vec![(crate::t("Steam App ID"), d.info.appid.to_string())];
    rows.push((crate::t("Game folder"), util::tilde(&d.game_folder)));
    rows.push((crate::t("Prefix folder"), util::tilde(&d.windows_folder)));
    if let Some(v) = &d.version {
        rows.push((crate::t("Prefix version"), v.clone()));
    }
    rows.push((
        "Proton".into(),
        match &d.proton {
            Ok((dir, from)) => format!("{} {from}", util::tilde(dir)),
            // Steam doesn't note its default anywhere Nisse can read (only games with their own choice)
            Err(Msg::ProtonUnknown) => crate::t("Steam's default"),
            Err(why) => why.to_string(),
        },
    ));
    if let Some(n) = d.file_names {
        let state = match n {
            FileNames::WindowsStyle => crate::t("on (ext4 +F)"),
            FileNames::LinuxStyle => crate::t("off"),
            FileNames::NotHere => crate::t("off, not seen on this drive"),
        };
        rows.push(("Casefold".into(), state));
    }
    let row = |(label, value): (String, String)| DetailRow {
        label: label.into(),
        value: value.into(),
    };
    rows.into_iter().map(row).collect()
}

fn summary(d: &Details, safety_copies: usize, history: &[GameRun]) -> String {
    let mut parts = Vec::new();
    if let Ok((dir, _)) = &d.proton
        && let Some(name) = dir.file_name()
    {
        let how = if settings::proton().as_deref() == Some(dir.as_path()) {
            crate::t("chosen in Settings")
        } else if crate::proton_choice().as_deref() == Some(dir.as_path()) {
            // Steam's default can't be read: the newest installed one
            crate::t("picked by Nisse")
        } else {
            crate::t("same as Steam")
        };
        parts.push(format!("{} ({how})", name.to_string_lossy()));
    }
    match safety_copies {
        0 => {}
        1 => parts.push(crate::t("1 safety copy")),
        n => parts.push(crate::tf("%0 safety copies", &[&n])),
    }
    if let Some(r) = history.first() {
        parts.push(crate::tf("last changed %0", &[&r.when]));
    }
    parts.join(" · ")
}

fn clear(app: &App) {
    let g = app.global::<Game>();
    for set in [
        Game::set_name,
        Game::set_initials,
        Game::set_status,
        Game::set_summary,
        Game::set_note,
        Game::set_error,
    ] {
        set(&g, SharedString::new());
    }
    g.set_cover(slint::Image::default());
    g.set_has_folder(false);
    g.set_knows_saves(false);
    g.set_file_names(FileNamesState::Unknown);
    g.set_technical(model(Vec::new()));
    g.set_history(model(Vec::new()));
    g.set_badge(SharedString::new());
    g.set_compat(SharedString::new());
}

fn show(app: &App, appid: u64, n: u64, loaded: Loaded) {
    // another game was opened meanwhile, or a newer load started
    if STATE.with_borrow(|s| s.appid != Some(appid) || s.loads != n) {
        return;
    }
    clear(app);
    let g = app.global::<Game>();
    let runs = match loaded.runs {
        Ok(r) => r,
        Err(e) => {
            g.set_error(e.into());
            Vec::new()
        }
    };
    let past = history(&runs, appid);
    match loaded.details {
        Ok(d) => {
            let item = crate::library::game_item(&d.info);
            g.set_name(item.name);
            g.set_initials(initials(&d.info.name));
            let picture = d.info.cover.as_deref();
            g.set_cover(picture.map_or_else(slint::Image::default, |p| {
                crate::covers::load(p, crate::covers::PAGE)
            }));
            g.set_status(crate::t(&item.status).into());
            g.set_tone(item.tone);
            g.set_note(item.detail);
            g.set_summary(summary(&d, loaded.safety_copies, &past).into());
            g.set_technical(model(technical(&d)));
            g.set_has_folder(d.has_windows_folder);
            g.set_file_names(match d.file_names {
                None => FileNamesState::Unknown,
                Some(FileNames::WindowsStyle) => FileNamesState::On,
                Some(FileNames::LinuxStyle) => FileNamesState::Off,
                Some(FileNames::NotHere) => FileNamesState::NotHere,
            });
            let saves = save_folder(&runs, appid);
            g.set_knows_saves(saves.is_some());
            let user = d.windows_folder.join("pfx/drive_c/users/steamuser");
            STATE.with_borrow_mut(|s| {
                s.name = d.info.name;
                s.folder = saves
                    .or_else(|| user.is_dir().then_some(user))
                    .or(Some(d.windows_folder));
            });
        }
        Err(e) => {
            STATE.with_borrow_mut(|s| s.folder = None);
            g.set_error(e.into());
        }
    }
    let past = past.into_iter().map(|r| GameRun {
        what: translated_what(&r.what),
        ..r
    });
    g.set_history(model(past.collect()));
    look_up(app, appid);
}

/// The game's compatibility, looked up away from the window, if allowed.
fn look_up(app: &App, appid: u64) {
    // only while the page is shown: a refresh of the page in the background asks nobody
    if !crate::compat::online() || app.get_page() != Page::Game {
        return;
    }
    let download = crate::compat::DOWNLOAD.get();
    job(
        app,
        move || crate::compat::looked_up(&[appid], download),
        move |app, mut found| {
            // another game was opened meanwhile
            if STATE.with_borrow(|s| s.appid) != Some(appid) {
                return;
            }
            let known = found.remove(&appid).unwrap_or_default();
            crate::library::compat_found(app, [(appid, known.clone())].into());
            let (badge, tone) = crate::compat::badge(&known);
            let g = app.global::<Game>();
            g.set_badge(badge.into());
            g.set_badge_tone(tone);
            g.set_compat(crate::compat::details(&known).into());
        },
    );
}

/// What is shown may have changed.
pub(crate) fn reload(app: &App) {
    let started = STATE.with_borrow_mut(|s| {
        s.loads += 1;
        s.appid.map(|appid| (appid, s.loads))
    });
    if let Some((appid, n)) = started {
        job(
            app,
            move || load(appid),
            move |app, l| show(app, appid, n, l),
        );
    }
}

fn open(app: &App, appid: &str) {
    let Ok(appid) = appid.parse() else { return };
    STATE.with_borrow_mut(|s| {
        *s = State {
            appid: Some(appid),
            // still counting: a load from an earlier visit of the same game mustn't count as the newest
            loads: s.loads,
            ..State::default()
        }
    });
    clear(app);
    let g = app.global::<Game>();
    g.set_appid(appid.to_string().into());
    g.set_show_technical(app.global::<Shared>().get_technical());
    app.set_page(Page::Game);
    reload(app);
}

fn open_folder(app: &App) {
    let Some(folder) = STATE.with_borrow(|s| s.folder.clone()) else {
        return;
    };
    let problem = match folder.to_str() {
        Some(path) => migrate::OPENER.get()(path).err(),
        None => Some(crate::t("its path isn't plain text")),
    };
    if let Some(e) = problem {
        let line = crate::tf("%0 could not be opened: %1", &[&util::tilde(&folder), &e]);
        app.global::<Game>().set_error(line.into());
    }
}

fn restore_saves(app: &App) {
    let game = STATE.with_borrow(|s| s.appid.map(|a| (a, s.name.clone())));
    if let Some((appid, name)) = game {
        restore::for_game(app, appid, &name);
    }
}

/// An error from away from the window, in the window's language where it is one of ours.
fn shown(e: &str) -> String {
    // "<NO_PROTON> (<why>)": the reason comes from the library, the rest is ours
    match e.strip_prefix(text::NO_PROTON) {
        Some(rest) => format!("{}{rest}", crate::t(text::NO_PROTON)),
        None => crate::t(e),
    }
}

fn no_proton(why: &Msg) -> String {
    match why {
        // talks about an option of the command line
        Msg::ProtonUnknown => text::NO_PROTON.to_string(),
        why => format!("{} ({why})", text::NO_PROTON),
    }
}

/// What would be done now, or why it can't be (in English: `shown` translates it on the window's thread).
fn plan(appid: u64, kind: FixKind) -> Result<Plan, String> {
    let d = overview::details(appid, crate::proton_choice().as_deref())
        .map_err(|e| format!("{e:#}"))?;
    if util::which("chattr").is_none() || util::which("lsattr").is_none() {
        return Err(text::TOOLS.to_string());
    }
    if !d.has_windows_folder {
        return Err(text::CHANGED.to_string());
    }
    let proton = match kind {
        FixKind::FileNames => None,
        FixKind::Fresh => {
            if nisse_core::umu::find().is_none() {
                return Err(text::UMU.to_string());
            }
            let found = d.proton.map_err(|e| no_proton(&e))?;
            Some(found.0)
        }
    };
    Ok(Plan {
        appid,
        kind,
        proton,
    })
}

struct Done {
    code: i32,
    lines: Vec<FixLine>,
    /// The preview found something to do.
    to_do: bool,
}

/// Run it in the library and collect what it says.
fn carry_out(p: &Plan, apply: bool) -> Result<Done, String> {
    let seen: Rc<RefCell<(Vec<FixLine>, bool)>> = Rc::default();
    let add = seen.clone();
    let reporter = move |e: Event| {
        let mut seen = add.borrow_mut();
        let (text, tone) = match e {
            Event::Message { level, text } => {
                if level == Level::Step {
                    // "would fix": the dialog's own text says what
                    seen.1 = true;
                    return;
                }
                let bad = matches!(level, Level::Failed | Level::Warning | Level::Skip);
                let tone = if bad { Tone::Warning } else { Tone::Neutral };
                (text.to_string(), tone)
            }
            Event::Detail(text) => (text.to_string(), Tone::Neutral),
            _ => return,
        };
        let text = text.into();
        seen.0.push(FixLine { text, tone });
    };
    let code = report::with_reporter(reporter, || match (&p.kind, &p.proton) {
        (FixKind::Fresh, Some(proton)) => Ok(prefix::create(&prefix::CreateOptions {
            appid: p.appid,
            proton: proton.clone(),
            move_existing: true,
            nested: false,
        })),
        (FixKind::Fresh, None) => Err(text::NO_PROTON.to_string()),
        (FixKind::FileNames, _) => prefix::casefold(&prefix::CasefoldOptions {
            appids: vec![p.appid],
            all: false,
            apply,
        })
        .map_err(|e| format!("{e:#}")),
    })?;
    let (lines, to_do) = seen.take();
    Ok(Done { code, lines, to_do })
}

fn busy(app: &App) -> bool {
    app.global::<Shared>().get_busy()
}

fn start<T: Send + 'static>(
    app: &App,
    changing: bool,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
    done: impl FnOnce(&App, Result<T, String>) + Send + 'static,
) {
    let x = app.global::<Fix>();
    x.set_busy(true);
    x.set_error(SharedString::new());
    x.set_lines(model(Vec::new()));
    let shared = app.global::<Shared>();
    shared.set_busy(true);
    shared.set_changing(changing);
    job(
        app,
        move || match std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
            Ok(result) => result,
            // English here: translated when shown, on the window's thread
            Err(_) => Err(text::CRASHED.to_string()),
        },
        move |app, result| {
            util::reset_interrupted();
            let shared = app.global::<Shared>();
            shared.set_busy(false);
            shared.set_changing(false);
            let x = app.global::<Fix>();
            x.set_busy(false);
            if let Err(e) = &result {
                x.set_error(shown(e).into());
            }
            done(app, result);
        },
    );
}

/// Show what the repair would do.
fn ask(app: &App, kind: FixKind) {
    let Some(appid) = STATE.with_borrow(|s| s.appid).filter(|_| !busy(app)) else {
        return;
    };
    STATE.with_borrow_mut(|s| s.previewed = None);
    let x = app.global::<Fix>();
    x.set_kind(kind);
    x.set_outcome(FixOutcome::None);
    x.set_can_run(false);
    x.set_open(true);
    start(
        app,
        false,
        move || {
            let p = plan(appid, kind)?;
            let done = match kind {
                // what it does is always the same
                FixKind::Fresh => Done {
                    code: 0,
                    lines: Vec::new(),
                    to_do: true,
                },
                FixKind::FileNames => carry_out(&p, false)?,
            };
            Ok((p, done))
        },
        move |app, result| {
            let Ok((p, done)) = result else { return };
            let x = app.global::<Fix>();
            x.set_lines(model(done.lines));
            // closed while it was checking
            if x.get_open() && done.code == 0 && done.to_do {
                x.set_can_run(true);
                STATE.with_borrow_mut(|s| s.previewed = Some(p));
            }
        },
    );
}

fn run(app: &App) {
    let x = app.global::<Fix>();
    if busy(app) || !x.get_open() || x.get_outcome() != FixOutcome::None {
        return;
    }
    // Only for the game that is shown.
    let previewed = STATE.with_borrow(|s| s.previewed.clone().filter(|p| s.appid == Some(p.appid)));
    let Some(p) = previewed else { return };
    let outside = steam::STEAM.get();
    x.set_steam_ask((outside.running)());
    if x.get_steam_ask() {
        return;
    }
    steam::forget(app);
    if (outside.game_running)() {
        x.set_error(crate::t(text::GAME_RUNNING).into());
        return;
    }
    STATE.with_borrow_mut(|s| s.previewed = None);
    x.set_can_run(false);
    start(
        app,
        true,
        move || match plan(p.appid, p.kind)? {
            now if now == p => carry_out(&p, true),
            _ => Err(text::CHANGED.to_string()),
        },
        |app, result| {
            let x = app.global::<Fix>();
            x.set_outcome(match &result {
                Ok(d) => match d.code {
                    0 => FixOutcome::Done,
                    2 => FixOutcome::Warning,
                    130 => FixOutcome::Stopped,
                    _ => FixOutcome::Failed,
                },
                Err(_) => FixOutcome::Failed,
            });
            if let Ok(d) = result {
                x.set_lines(model(d.lines));
            }
            restore::outdated(app);
            app.global::<Data>().invoke_reload();
        },
    );
}

fn close(app: &App) {
    if app.global::<Shared>().get_changing() {
        return;
    }
    STATE.with_borrow_mut(|s| s.previewed = None);
    let x = app.global::<Fix>();
    x.set_open(false);
    x.set_steam_ask(false);
}

pub(crate) fn connect(app: &App) {
    let g = app.global::<Game>();
    let x = app.global::<Fix>();
    macro_rules! on {
        ($global:ident, $on:ident, $f:expr) => {{
            let weak = app.as_weak();
            $global.$on(move || {
                if let Some(app) = weak.upgrade() {
                    $f(&app);
                }
            });
        }};
    }
    let weak = app.as_weak();
    g.on_open(move |appid| {
        if let Some(app) = weak.upgrade() {
            open(&app, &appid);
        }
    });
    on!(g, on_open_folder, open_folder);
    on!(g, on_restore_saves, restore_saves);
    let weak = app.as_weak();
    x.on_ask(move |kind| {
        if let Some(app) = weak.upgrade() {
            ask(&app, kind);
        }
    });
    on!(x, on_run_now, run);
    on!(x, on_close, close);
    on!(x, on_restore_saves, |app: &App| {
        close(app);
        restore_saves(app);
    });
    x.on_cancel(util::cancel);
}
