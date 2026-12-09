//! Undoing a restore or a repair: a preview in a dialog, then the same run for real.

use crate::{App, Data, Shared, Tone, Undo, UndoItem, job, model, restore, steam};
use nisse_core::undo::{self, FileReport, Options, Outcome, Report};
use nisse_core::{report, util};
use slint::{ComponentHandle, SharedString};
use std::cell::RefCell;

thread_local! {
    /// The run (and game, None = all) whose preview is shown. Only this may be undone.
    static PREVIEWED: RefCell<Option<(String, Option<u64>)>> = const { RefCell::new(None) };
}

const CRASHED: &str = "Something went wrong. Nothing was deleted; Activity shows what was done.";

/// One entry per game and kind of outcome, in the order of the files.
fn items(files: &[FileReport]) -> Vec<UndoItem> {
    let mut groups: Vec<(&FileReport, String, usize)> = Vec::new();
    for f in files {
        let what = f.what.to_string();
        let same = |g: &&mut (&FileReport, String, usize)| {
            g.0.game == f.game && g.0.outcome == f.outcome && g.1 == what
        };
        match groups.iter_mut().find(same) {
            Some(g) => g.2 += 1,
            None => groups.push((f, what, 1)),
        }
    }
    let item = |(f, what, n): (&FileReport, String, usize)| UndoItem {
        name: f.game.as_str().into(),
        line: match n {
            _ if f.folder => what,
            1 => crate::tf("1 file: %0", &[&what]),
            n => crate::tf("%0 files: %1", &[&n, &what]),
        }
        .into(),
        tone: match f.outcome {
            Outcome::Undone => Tone::Good,
            Outcome::Already => Tone::Neutral,
            _ => Tone::Warning,
        },
    };
    groups.into_iter().map(item).collect()
}

fn busy(app: &App) -> bool {
    app.global::<Shared>().get_busy()
}

fn start(
    app: &App,
    (run, only): (String, Option<u64>),
    apply: bool,
    done: impl FnOnce(&App, Result<Report, String>) + Send + 'static,
) {
    let u = app.global::<Undo>();
    u.set_busy(true);
    u.set_error(SharedString::new());
    let shared = app.global::<Shared>();
    shared.set_busy(true);
    shared.set_changing(apply);
    job(
        app,
        move || {
            let folders = nisse_core::runlog::runs().is_ok_and(|runs| {
                runs.iter()
                    .any(|r| r.id == run && crate::activity::undoes_folders(r))
            });
            let o = Options {
                run,
                only,
                folders,
                apply,
            };
            let run = || report::with_reporter(|_| {}, || undo::run_report(&o));
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
                Ok(result) => result.map_err(|e| format!("{e:#}")),
                Err(_) => Err(CRASHED.to_string()),
            }
        },
        move |app, result| {
            util::reset_interrupted();
            let shared = app.global::<Shared>();
            shared.set_busy(false);
            shared.set_changing(false);
            let u = app.global::<Undo>();
            u.set_busy(false);
            match &result {
                Ok(report) => {
                    let count = |o| report.files.iter().filter(|f| f.outcome == o).count() as i32;
                    u.set_items(model(items(&report.files)));
                    u.set_undone(count(Outcome::Undone));
                    u.set_left(count(Outcome::Left) + count(Outcome::Failed));
                    u.set_folders(report.files.iter().any(|f| f.folder));
                    u.set_others(report.others as i32);
                    u.set_stopped(report.interrupted);
                }
                Err(e) => u.set_error(e.as_str().into()),
            }
            done(app, result);
        },
    );
}

/// Show what undoing this run would do.
fn ask(app: &App, run: &str, only: Option<u64>) {
    if busy(app) || run.is_empty() {
        return;
    }
    PREVIEWED.set(None);
    let u = app.global::<Undo>();
    u.set_items(model(Vec::new()));
    u.set_undone(0);
    u.set_left(0);
    u.set_others(0);
    u.set_folders(false);
    u.set_done(false);
    u.set_open(true);
    let run = (run.to_string(), only);
    start(app, run.clone(), false, move |app, result| {
        // closed while it was reading
        if app.global::<Undo>().get_open() && result.is_ok_and(|r| !r.interrupted) {
            PREVIEWED.set(Some(run));
        }
    });
}

fn apply(app: &App) {
    let u = app.global::<Undo>();
    if busy(app) || !u.get_open() || u.get_done() || u.get_undone() == 0 {
        return;
    }
    let Some(run) = PREVIEWED.with_borrow(Clone::clone) else {
        return;
    };
    u.set_steam_ask((steam::STEAM.get().running)());
    if u.get_steam_ask() {
        return;
    }
    steam::forget(app);
    PREVIEWED.set(None);
    start(app, run, true, |app, result| {
        app.global::<Undo>().set_done(result.is_ok());
        // what the Restore screen lists is from before
        restore::outdated(app);
        app.global::<Data>().invoke_reload();
    });
}

fn close(app: &App) {
    let u = app.global::<Undo>();
    if app.global::<Shared>().get_changing() {
        return;
    }
    PREVIEWED.set(None);
    u.set_open(false);
    u.set_steam_ask(false);
}

pub(crate) fn connect(app: &App) {
    let u = app.global::<Undo>();
    let weak = app.as_weak();
    u.on_ask(move |run| {
        if let Some(app) = weak.upgrade() {
            ask(&app, &run, None);
        }
    });
    let weak = app.as_weak();
    u.on_ask_game(move |run, appid| {
        // without a usable number it must not mean all games
        if let (Some(app), Ok(appid)) = (weak.upgrade(), appid.parse()) {
            ask(&app, &run, Some(appid));
        }
    });
    let weak = app.as_weak();
    u.on_undo_now(move || {
        if let Some(app) = weak.upgrade() {
            apply(&app);
        }
    });
    let weak = app.as_weak();
    u.on_close(move || {
        if let Some(app) = weak.upgrade() {
            close(&app);
        }
    });
    u.on_cancel(util::cancel);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_grouped() {
        let f = |game: &str, outcome, what: &str| FileReport {
            game: game.into(),
            folder: what == "folder",
            file: "/x".into(),
            outcome,
            what: what.into(),
        };
        let got = items(&[
            f("A", Outcome::Undone, "back"),
            f("B", Outcome::Left, "played"),
            f("A", Outcome::Undone, "back"),
            f("A", Outcome::Undone, "folder"),
        ]);
        let lines: Vec<_> = got
            .iter()
            .map(|i| (i.name.as_str(), i.line.as_str()))
            .collect();
        assert_eq!(
            lines,
            [
                ("A", "2 files: back"),
                ("B", "1 file: played"),
                ("A", "folder")
            ]
        );
        assert_eq!(got[1].tone, Tone::Warning);
    }
}
