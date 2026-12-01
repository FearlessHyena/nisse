//! The Restore Saves screen. What may run is decided here, not by which buttons look enabled:
//! nothing is copied unless a preview of exactly the same selection has run before.

use crate::{App, Data, PreviewItem, Restore, RestoreGame, Tone, job, model};
use nisse_core::report::{Event, Level};
use nisse_core::restore::{self, GameReport, GameState, Report, Source};
use nisse_core::{msg::Msg, report, util};
use slint::{ComponentHandle, Global, SharedString};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;

/// Everything that decides what a run does.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Plan {
    backup: PathBuf,
    /// Never empty for a preview or a restore: for the library, an empty list means all games.
    only: Vec<String>,
    saves_only: bool,
    prepare: bool,
}

#[derive(Default)]
struct State {
    games: Vec<GameReport>,
    /// The user's own ticks by game name, kept over a new check.
    ticks: HashMap<String, bool>,
    previewed: Option<Plan>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

mod text {
    pub const SAME: &str = "= same as backup";
    pub const NEW: &str = "new";
    pub const NEWER_BACKUP: &str = "▲ backup is newer";
    pub const NEWER_HERE: &str = "▼ Linux save is newer";
    pub const DIFFERENT: &str = "differs from backup";
    pub const NO_FOLDER: &str = "no Windows folder yet";
    pub const PREPARE: &str = "prepared first";
    pub const PROBLEM: &str = "problem - see preview";
    pub const NOTHING: &str = "nothing to restore";
    pub const CHOOSE: &str = "Give the folder of your Ludusavi backup.";
    pub const CHECKING: &str = "Reading the backup…";
    pub const PREVIEWING: &str = "Checking what would be copied…";
    pub const RESTORING: &str = "Restoring…";
    pub const NEWER_WARNING: &str = "A save on this PC has a newer date. It would be replaced; it is kept as a safety copy. A newer date can also hold less progress, so compare first.";
    pub const CRASHED: &str =
        "Something went wrong inside Nisse. Check Activity for what was done; nothing was deleted.";
    pub const CHANGED: &str = "The selection changed. Run the preview again.";

    pub fn count(n: usize, one: &str, many: &str) -> String {
        match n {
            1 => format!("1 {one}"),
            n => format!("{n} {many}"),
        }
    }
}

fn plan(app: &App, only: Vec<String>) -> Plan {
    let r = app.global::<Restore>();
    Plan {
        backup: expand(&r.get_backup()),
        only,
        saves_only: r.get_saves_only(),
        prepare: r.get_prepare(),
    }
}

/// "~/x" as the user types it.
fn expand(path: &str) -> PathBuf {
    let path = path.trim();
    match (path.strip_prefix("~/"), util::home()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path),
    }
}

fn options(p: &Plan, apply: bool) -> restore::Options {
    restore::Options {
        source: Source::Backup(p.backup.clone()),
        only: p.only.clone(),
        saves_only: p.saves_only,
        apply,
        create_prefix: p.prepare,
        proton: None,
        manifest: None,
        verbose: false,
        json: false,
    }
}

fn selectable(g: &GameReport) -> bool {
    !matches!(
        g.state,
        GameState::NotInstalled | GameState::NoAppId | GameState::Unusable
    )
}

/// Ticked at first: something to copy, and nothing here with a newer date.
fn ticked_at_first(g: &GameReport) -> bool {
    selectable(g) && g.copied > 0 && g.newer_here == 0 && g.failed == 0
}

fn is_ticked(s: &State, g: &GameReport) -> bool {
    selectable(g)
        && s.ticks
            .get(&g.name)
            .copied()
            .unwrap_or_else(|| ticked_at_first(g))
}

fn ticked_names(s: &State) -> Vec<String> {
    let ticked = s.games.iter().filter(|g| is_ticked(s, g));
    ticked.map(|g| g.name.clone()).collect()
}

fn status(g: &GameReport) -> (&'static str, Tone) {
    if g.failed > 0 {
        return (text::PROBLEM, Tone::Warning);
    }
    match g.state {
        GameState::NoPrefix if g.copied == 0 => (text::NO_FOLDER, Tone::Warning),
        GameState::Prepare => (text::PREPARE, Tone::Warning),
        _ if g.newer_here > 0 => (text::NEWER_HERE, Tone::Warning),
        _ if g.newer_in_backup > 0 => (text::NEWER_BACKUP, Tone::Good),
        _ if g.replaced > 0 => (text::DIFFERENT, Tone::Neutral),
        _ if g.copied > 0 => (text::NEW, Tone::Good),
        _ if g.same > 0 => (text::SAME, Tone::Neutral),
        _ => (text::NOTHING, Tone::Neutral),
    }
}

fn show_games(app: &App, s: &State) {
    let r = app.global::<Restore>();
    let shown = s.games.iter().filter(|g| selectable(g));
    let rows = shown.map(|g| {
        let (status, tone) = status(g);
        RestoreGame {
            name: g.name.as_str().into(),
            status: status.into(),
            tone,
            ticked: is_ticked(s, g),
        }
    });
    r.set_games(model(rows.collect()));
    r.set_hidden((s.games.iter().filter(|g| !selectable(g)).count()) as i32);
    r.set_selected(ticked_names(s).len() as i32);
}

/// A preview counts only for exactly what was previewed.
fn forget_preview(app: &App, s: &mut State) {
    s.previewed = None;
    let r = app.global::<Restore>();
    r.set_previewed(false);
    r.set_preview(model(Vec::new()));
    r.set_hint(SharedString::new());
}

fn item(g: &GameReport, done: bool) -> PreviewItem {
    let mut lines = Vec::new();
    let files = |n| text::count(n, "file", "files");
    if g.state == GameState::Prepare {
        lines.push(
            if done {
                "✓ prepared"
            } else {
                "prepared first"
            }
            .to_string(),
        );
    }
    if g.copied > 0 {
        let what = if done { "restored" } else { "to restore" };
        lines.push(format!("✓ {} {what}", files(g.copied)));
    }
    if g.replaced > 0 {
        lines.push(format!(
            "{} replaced, old files are kept",
            files(g.replaced)
        ));
    }
    if g.same > 0 {
        lines.push(format!("= {} already the same", files(g.same)));
    }
    if g.settings_skipped > 0 {
        lines.push(format!(
            "– {} skipped (settings)",
            files(g.settings_skipped)
        ));
    }
    if g.skipped > g.failed {
        lines.push(format!("– {} skipped", files(g.skipped - g.failed)));
    }
    if g.failed > 0 {
        lines.push(format!("✗ {} failed", files(g.failed)));
    }
    let mut notes: Vec<String> = g.todo.iter().map(|t| t.to_string()).collect();
    if g.newer_here > 0 && !done {
        notes.insert(0, text::NEWER_WARNING.into());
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

/// Run something in the library away from the window, with its file count shown.
fn start(
    app: &App,
    what: &str,
    p: Plan,
    apply: bool,
    done: impl FnOnce(&App, Result<Report, String>) + Send + 'static,
) {
    let r = app.global::<Restore>();
    r.set_busy(true);
    r.set_changing(apply);
    r.set_busy_text(what.into());
    r.set_error(SharedString::new());
    let weak = app.as_weak();
    let what = what.to_string();
    job(
        app,
        move || {
            let copied = Cell::new(0);
            let reporter = move |e: Event| {
                if let Event::Message {
                    level: Level::Copy, ..
                } = e
                {
                    copied.set(copied.get() + 1);
                    let line = format!("{what} {}", text::count(copied.get(), "file", "files"));
                    let _ = weak.upgrade_in_event_loop(move |app| {
                        app.global::<Restore>().set_busy_text(line.into());
                    });
                }
            };
            // A crash in there must not leave the screen busy forever.
            let run =
                || report::with_reporter(reporter, || restore::run_report(options(&p, apply)));
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
                Ok(result) => result.map_err(|e| format!("{e:#}")),
                Err(_) => Err(text::CRASHED.to_string()),
            }
        },
        move |app, result| {
            // a cancel belongs to this run only
            util::reset_interrupted();
            let r = app.global::<Restore>();
            r.set_busy(false);
            r.set_changing(false);
            if let Err(e) = &result {
                r.set_error(e.as_str().into());
            }
            done(app, result);
        },
    );
}

fn busy(app: &App) -> bool {
    app.global::<Restore>().get_busy()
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
    if r.get_backup().trim().is_empty() {
        r.set_error(text::CHOOSE.into());
        return;
    }
    // Looking at everything is a dry run over all games.
    start(
        app,
        text::CHECKING,
        plan(app, Vec::new()),
        false,
        |app, result| {
            let Ok(report) = result else { return };
            if report.interrupted {
                return;
            }
            app.global::<Restore>().set_checked(true);
            STATE.with_borrow_mut(|s| {
                s.games = report.games;
                s.games.sort_by_key(|g| g.name.to_lowercase());
                show_games(app, s);
            });
        },
    );
}

fn toggle(app: &App, index: i32) {
    if busy(app) {
        return;
    }
    STATE.with_borrow_mut(|s| {
        let shown: Vec<&GameReport> = s.games.iter().filter(|g| selectable(g)).collect();
        let Some(g) = usize::try_from(index).ok().and_then(|i| shown.get(i)) else {
            return;
        };
        let (name, now) = (g.name.clone(), is_ticked(s, g));
        s.ticks.insert(name, !now);
        let had = s.previewed.is_some();
        forget_preview(app, s);
        if had {
            app.global::<Restore>().set_hint(text::CHANGED.into());
        }
        show_games(app, s);
    });
}

fn preview(app: &App) {
    if busy(app) {
        return;
    }
    let names = STATE.with_borrow_mut(|s| {
        forget_preview(app, s);
        ticked_names(s)
    });
    if names.is_empty() {
        return;
    }
    let p = plan(app, names);
    start(
        app,
        text::PREVIEWING,
        p.clone(),
        false,
        move |app, result| {
            let Ok(report) = result else { return };
            if report.interrupted {
                return;
            }
            let r = app.global::<Restore>();
            r.set_preview(model(report.games.iter().map(|g| item(g, false)).collect()));
            let files: usize = report.games.iter().map(|g| g.copied).sum();
            r.set_preview_files(files as i32);
            r.set_previewed(true);
            STATE.with_borrow_mut(|s| s.previewed = Some(p));
        },
    );
}

/// The plan to carry out: what was previewed, if that is still exactly what is chosen.
fn allowed(app: &App) -> Option<Plan> {
    STATE.with_borrow(|s| {
        let now = plan(app, ticked_names(s));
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
        r.set_hint(text::CHANGED.into());
        return;
    };
    r.set_steam_ask(util::steam_running());
    if r.get_steam_ask() {
        return;
    }
    start(app, text::RESTORING, p, true, |app, result| {
        STATE.with_borrow_mut(|s| forget_preview(app, s));
        let r = app.global::<Restore>();
        if let Ok(report) = result {
            let sum =
                |f: fn(&GameReport) -> usize| report.games.iter().map(f).sum::<usize>() as i32;
            r.set_result(model(report.games.iter().map(|g| item(g, true)).collect()));
            r.set_result_copied(sum(|g| g.copied));
            r.set_result_kept(sum(|g| g.replaced));
            r.set_result_failed(sum(|g| g.failed));
            r.set_result_stopped(report.interrupted);
            r.set_cloud_hint(Msg::CloudLocalHint.to_string().into());
            r.set_done(true);
        }
        // the lists are from before the run
        STATE.with_borrow_mut(|s| {
            s.games.clear();
            s.ticks.clear();
            show_games(app, s);
        });
        r.set_checked(false);
        Data::get(app).invoke_reload();
    });
}

pub(crate) fn connect(app: &App) {
    let r = app.global::<Restore>();
    if let Some(home) = util::home()
        && home.join("ludusavi-backup").is_dir()
    {
        r.set_backup("~/ludusavi-backup".into()); // Ludusavi's own default
    }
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
    on!(on_backup_edited, |app: &App| {
        STATE.with_borrow_mut(|s| {
            forget_preview(app, s);
            s.games.clear();
            s.ticks.clear();
            show_games(app, s);
        });
        app.global::<Restore>().set_checked(false);
    });
    on!(on_again, |app: &App| app
        .global::<Restore>()
        .set_done(false));
    r.on_cancel(util::cancel);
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
            replaced: 0,
            newer_here: 0,
            newer_in_backup: 0,
            same: 0,
            skipped: 0,
            settings_skipped: 0,
            failed: 0,
            todo: Vec::new(),
        }
    }

    #[test]
    fn what_is_ticked_at_first() {
        assert!(ticked_at_first(&g(GameState::Ready)));
        assert!(!ticked_at_first(&g(GameState::NotInstalled)));
        let newer = GameReport {
            newer_here: 1,
            ..g(GameState::Ready)
        };
        assert!(!ticked_at_first(&newer));
        assert_eq!(status(&newer).0, text::NEWER_HERE);
        let same = GameReport {
            copied: 0,
            same: 2,
            ..g(GameState::Ready)
        };
        assert!(!ticked_at_first(&same));
        let failing = GameReport {
            failed: 1,
            ..g(GameState::Ready)
        };
        assert!(!ticked_at_first(&failing));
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
