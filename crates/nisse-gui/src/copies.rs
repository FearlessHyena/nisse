//! Safety copies: look at them, keep some for good, move others to the Trash. Only what the question
//! listed is moved, and nothing that is pinned or may be the only copy.

use crate::{App, Copies, CopyItem, Data, Shared, Tone, job, migrate, model, settings};
use nisse_core::copies::{self, Copy, Reason, Report};
use nisse_core::{report, util};
use slint::{ComponentHandle, SharedString};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Default)]
struct State {
    all: Vec<Copy>,
    ticked: BTreeSet<PathBuf>,
    /// Never cleaned up.
    kept: BTreeSet<PathBuf>,
    /// What the question is about.
    asked: Option<Vec<PathBuf>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

mod text {
    pub const CRASHED: &str =
        "Something went wrong. Nothing was deleted; Activity shows what was done.";
    pub const KEPT: &str = "Kept by you. Never cleaned up.";
    pub const ONLY: &str = "Might be the only copy. Never cleaned up.";
    pub const UNDO: &str = "needed by Undo";
    pub const UNNEEDED: &str = "The original is still in place";
    pub const PLAYED: &str = "Game started since then";
    pub const NOT_PLAYED: &str = "Game not started since then";
    pub const UNKNOWN: &str = "Unknown whether the game was started since then";
    pub const CHANGED: &str = "The selection changed. Nothing was moved.";
    pub const CANT_REMEMBER: &str = "Couldn't save your choice to keep this copy.";

    pub fn reason(r: nisse_core::copies::Reason) -> &'static str {
        use nisse_core::copies::Reason;
        match r {
            Reason::OldFolder => "Old Windows folder, replaced when you started fresh",
            Reason::OldFileNames => {
                "Old Windows folder, from before switching to Windows-style file names"
            }
            Reason::UndoneFolder => "Windows folder replaced by an undo",
            Reason::Unneeded => "Leftover from a failed or stopped attempt",
            Reason::OldSave => "Older save, replaced by a restore",
            Reason::UndoneSave => "Restored save, removed by an undo",
            _ => "Safety copy",
        }
    }
}

fn can_tick(s: &State, c: &Copy) -> bool {
    // a path that isn't text can't be remembered as kept, so it is left alone
    !c.only_copy && !s.kept.contains(&c.path) && c.path.to_str().is_some()
}

fn is_ticked(s: &State, c: &Copy) -> bool {
    can_tick(s, c) && s.ticked.contains(&c.path)
}

fn is_shown(app: &App, c: &Copy) -> bool {
    c.installed || app.global::<Copies>().get_show_all()
}

/// Ticked and visible, so that nothing hidden is ever moved.
fn chosen<'a>(app: &'a App, s: &'a State) -> impl Iterator<Item = &'a Copy> {
    let ticked = s.all.iter().filter(|c| is_ticked(s, c));
    ticked.filter(|c| is_shown(app, c))
}

fn note(s: &State, c: &Copy) -> (String, Tone) {
    if c.only_copy {
        return (crate::t(text::ONLY), Tone::Warning);
    }
    if s.kept.contains(&c.path) {
        return (crate::t(text::KEPT), Tone::Warning);
    }
    let (played, tone) = match c.played_since {
        _ if c.reason == Reason::Unneeded => (crate::t(text::UNNEEDED), Tone::Neutral),
        Some(true) => (crate::t(text::PLAYED), Tone::Good),
        Some(false) => (crate::t(text::NOT_PLAYED), Tone::Neutral),
        None => (crate::t(text::UNKNOWN), Tone::Neutral),
    };
    if c.for_undo {
        return (
            format!("{played} · {}", crate::t(text::UNDO)),
            Tone::Neutral,
        );
    }
    (played, tone)
}

fn date(c: &Copy) -> String {
    let date = c.time.map(|t| t.format("%Y-%m-%d %H:%M").to_string());
    date.unwrap_or_default()
}

fn item(s: &State, c: &Copy) -> CopyItem {
    let (note, tone) = note(s, c);
    CopyItem {
        game: copies::title(c).into(),
        what: crate::t(text::reason(c.reason)).into(),
        note: note.into(),
        tone,
        date: date(c).into(),
        size: util::human(c.bytes).into(),
        ticked: is_ticked(s, c),
        can_tick: can_tick(s, c),
        kept: s.kept.contains(&c.path),
        can_keep: !c.only_copy && c.path.to_str().is_some(),
    }
}

fn bytes<'a>(c: impl Iterator<Item = &'a Copy>) -> String {
    util::human(c.map(|c| c.bytes).sum())
}

fn show(app: &App, s: &State) {
    let g = app.global::<Copies>();
    let shown = s.all.iter().filter(|c| is_shown(app, c));
    g.set_items(model(shown.map(|c| item(s, c)).collect()));
    g.set_total(s.all.len() as i32);
    g.set_total_size(bytes(s.all.iter()).into());
    g.set_hidden(s.all.iter().filter(|c| !c.installed).count() as i32);
    g.set_selected(chosen(app, s).count() as i32);
    g.set_selected_size(bytes(chosen(app, s)).into());
}

fn busy(app: &App) -> bool {
    app.global::<Shared>().get_busy()
}

/// The question no longer fits.
fn forget(app: &App, s: &mut State) {
    s.asked = None;
    app.global::<Copies>().set_asking(false);
}

fn load(app: &App) {
    let g = app.global::<Copies>();
    if busy(app) || g.get_loading() {
        return;
    }
    g.set_loading(true);
    g.set_error(SharedString::new());
    STATE.with_borrow_mut(|s| forget(app, s));
    job(
        app,
        || {
            let kept = settings::paths(settings::KEPT);
            (copies::list(true).map_err(|e| format!("{e:#}")), kept)
        },
        |app, (found, kept)| {
            let g = app.global::<Copies>();
            g.set_loading(false);
            STATE.with_borrow_mut(|s| {
                forget(app, s);
                s.kept = kept.into_iter().collect();
                match found {
                    Ok(all) => s.all = all,
                    Err(e) => {
                        s.all.clear();
                        g.set_error(e.into());
                    }
                }
                let there: BTreeSet<&PathBuf> = s.all.iter().map(|c| &c.path).collect();
                s.ticked.retain(|p| there.contains(p));
                show(app, s);
            });
        },
    );
}

/// The copy in this line of the list.
fn at(app: &App, s: &State, index: i32) -> Option<Copy> {
    let index = usize::try_from(index).ok()?;
    let mut shown = s.all.iter().filter(|c| is_shown(app, c));
    shown.nth(index).cloned()
}

fn change(app: &App, index: i32, f: impl FnOnce(&mut State, &Copy)) {
    if busy(app) || app.global::<Copies>().get_loading() {
        return;
    }
    STATE.with_borrow_mut(|s| {
        if let Some(c) = at(app, s, index) {
            forget(app, s);
            f(s, &c);
            show(app, s);
        }
    });
}

fn toggle(app: &App, index: i32) {
    change(app, index, |s, c| {
        if !s.ticked.remove(&c.path) && can_tick(s, c) {
            s.ticked.insert(c.path.clone());
        }
    });
}

fn keep(app: &App, index: i32) {
    change(app, index, |s, c| {
        if c.only_copy || c.path.to_str().is_none() {
            return;
        }
        let mut kept = s.kept.clone();
        if !kept.remove(&c.path) {
            kept.insert(c.path.clone());
        }
        match settings::set_paths(settings::KEPT, &kept) {
            Ok(()) => {
                s.kept = kept;
                s.ticked.remove(&c.path);
            }
            Err(e) => {
                let line = format!("{}: {e}", crate::t(text::CANT_REMEMBER));
                app.global::<Copies>().set_error(line.into());
            }
        }
    });
}

fn open_folder(app: &App, index: i32) {
    let found = STATE.with_borrow(|s| at(app, s, index));
    let Some(folder) = found.as_ref().and_then(|c| c.path.parent()) else {
        return;
    };
    let problem = match folder.to_str() {
        Some(path) => migrate::OPENER.get()(path).err(),
        None => Some(crate::t("its path isn't plain text")),
    };
    if let Some(e) = problem {
        let line = crate::tf("%0 could not be opened: %1", &[&util::tilde(folder), &e]);
        app.global::<Copies>().set_error(line.into());
    }
}

/// Ask before anything is moved.
fn ask(app: &App) {
    let g = app.global::<Copies>();
    if busy(app) || g.get_loading() {
        return;
    }
    STATE.with_borrow_mut(|s| {
        forget(app, s);
        let list: Vec<&Copy> = chosen(app, s).collect();
        if list.is_empty() {
            return;
        }
        let undo = list.iter().filter(|c| c.for_undo).count();
        let line = |c: &&Copy| {
            let what = crate::t(text::reason(c.reason));
            SharedString::from(format!("{} · {what} · {}", copies::title(c), date(c)))
        };
        g.set_asked_lines(model(list.iter().map(line).collect()));
        g.set_asked_for_undo(undo as i32);
        s.asked = Some(list.into_iter().map(|c| c.path.clone()).collect());
        g.set_asking(true);
    });
}

fn clean_up(app: &App) {
    let g = app.global::<Copies>();
    if busy(app) || !g.get_asking() {
        return;
    }
    let (asked, now) = STATE.with_borrow_mut(|s| {
        let now: Vec<PathBuf> = chosen(app, s).map(|c| c.path.clone()).collect();
        let asked = s.asked.take();
        forget(app, s);
        (asked, now)
    });
    let Some(asked) = asked.filter(|a| *a == now && !a.is_empty()) else {
        g.set_error(crate::t(text::CHANGED).into());
        return;
    };
    let shared = app.global::<Shared>();
    shared.set_busy(true);
    shared.set_changing(true);
    g.set_error(SharedString::new());
    g.set_done(SharedString::new());
    job(
        app,
        move || {
            let run = || report::with_reporter(|_| {}, || copies::clean_up(&asked));
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
                Ok(result) => result.map_err(|e| format!("{e:#}")),
                // English here: translated when shown, on the window's thread
                Err(_) => Err(text::CRASHED.to_string()),
            }
        },
        |app, result| {
            util::reset_interrupted();
            let shared = app.global::<Shared>();
            shared.set_busy(false);
            shared.set_changing(false);
            // reads the list again first: that clears the old texts
            load(app);
            app.global::<Data>().invoke_reload();
            let g = app.global::<Copies>();
            match result {
                Ok(r) => {
                    g.set_done(done(&r).into());
                    let left = r
                        .left
                        .iter()
                        .map(|(p, why)| format!("{}: {why}", util::tilde(p)));
                    g.set_error(left.collect::<Vec<_>>().join("\n").into());
                }
                Err(e) => g.set_error(crate::t(&e).into()),
            }
        },
    );
}

fn done(r: &Report) -> String {
    let mut line = match r.moved.len() {
        0 => crate::t("Nothing was moved."),
        1 => crate::t("1 copy is in the Trash now."),
        n => crate::tf("%0 copies are in the Trash now.", &[&n]),
    };
    if r.interrupted {
        line.push_str(&format!(" {}", crate::t("Stopped before the rest.")));
    }
    line
}

pub(crate) fn connect(app: &App) {
    let g = app.global::<Copies>();
    macro_rules! on {
        ($on:ident, $f:expr) => {{
            let weak = app.as_weak();
            g.$on(move || {
                if let Some(app) = weak.upgrade() {
                    $f(&app);
                }
            });
        }};
        ($on:ident, $f:expr, index) => {{
            let weak = app.as_weak();
            g.$on(move |i| {
                if let Some(app) = weak.upgrade() {
                    $f(&app, i);
                }
            });
        }};
    }
    on!(on_opened, |app: &App| {
        app.global::<Copies>().set_done(SharedString::new());
        load(app);
    });
    on!(on_toggle, toggle, index);
    on!(on_keep, keep, index);
    on!(on_open_folder, open_folder, index);
    on!(on_ask, ask);
    on!(on_clean_up, clean_up);
    on!(on_never_mind, |app: &App| STATE
        .with_borrow_mut(|s| forget(app, s)));
    on!(on_show_all_changed, |app: &App| STATE.with_borrow_mut(
        |s| {
            forget(app, s);
            show(app, s);
        }
    ));
}
