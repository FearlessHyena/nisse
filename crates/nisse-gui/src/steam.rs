//! Closing Steam for the user, only when they press the button for it.

use crate::{App, Fix, Migrate, Restore, Shared, Undo, job};
use nisse_core::util;
use slint::ComponentHandle;
use std::cell::Cell;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The outside world, replaced in tests.
#[derive(Clone, Copy)]
pub struct Steam {
    pub running: fn() -> bool,
    pub game_running: fn() -> bool,
    /// Ask Steam to quit; returns right away.
    pub quit: fn() -> Result<(), String>,
    pub patience: Duration,
}

thread_local! {
    pub(crate) static STEAM: Cell<Steam> = const { Cell::new(Steam {
        running: util::steam_running,
        game_running: util::steam_game_running,
        quit,
        patience: Duration::from_secs(30),
    }) };
}

mod text {
    pub const GAME: &str = "A game seems to be running. Save, quit it, and then try again.";
    pub const STILL: &str = "Steam is still running. It may be finishing a download or asking something: check its window, then try again.";
    pub const CANT: &str =
        "Nisse could not close Steam. Quit it yourself (Steam menu > Exit), then press Try again.";
}

fn quit() -> Result<(), String> {
    let steam = util::which("steam").ok_or("no steam command found")?;
    let mut child = Command::new(steam)
        .arg("-shutdown")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    // don't leave a finished process behind
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// None = Steam is closed, else what to tell the user.
fn close_and_wait(steam: Steam) -> Option<String> {
    if !(steam.running)() {
        return None;
    }
    // Closing Steam would take the game down with it.
    if (steam.game_running)() {
        return Some(crate::t(text::GAME));
    }
    if let Err(e) = (steam.quit)() {
        return Some(format!("{} ({e})", crate::t(text::CANT)));
    }
    let start = Instant::now();
    while (steam.running)() {
        if start.elapsed() >= steam.patience {
            return Some(crate::t(text::STILL));
        }
        std::thread::sleep(Duration::from_millis(300).min(steam.patience));
    }
    None
}

/// The question whether Steam may be closed is gone.
pub(crate) fn forget(app: &App) {
    app.global::<Restore>().set_steam_ask(false);
    app.global::<Migrate>().set_steam_ask(false);
    app.global::<Undo>().set_steam_ask(false);
    app.global::<Fix>().set_steam_ask(false);
    app.global::<Shared>().set_steam_note("".into());
}

fn close(app: &App) {
    let shared = app.global::<Shared>();
    if shared.get_steam_closing() {
        return;
    }
    shared.set_steam_closing(true);
    shared.set_steam_note("".into());
    let steam = STEAM.get();
    job(
        app,
        move || close_and_wait(steam),
        |app, problem| {
            let shared = app.global::<Shared>();
            shared.set_steam_closing(false);
            if let Some(why) = problem {
                shared.set_steam_note(why.into());
                return;
            }
            // Go on with what was asked for, unless it was canceled meanwhile. Each of these checks
            // again whether it may run.
            let (r, m, u, x) = (
                app.global::<Restore>(),
                app.global::<Migrate>(),
                app.global::<Undo>(),
                app.global::<Fix>(),
            );
            if x.get_steam_ask() {
                x.invoke_run_now();
            } else if u.get_steam_ask() {
                u.invoke_undo_now();
            } else if r.get_steam_ask() {
                r.invoke_restore_now();
            } else if m.get_steam_ask() {
                m.invoke_start_now();
            }
        },
    );
}

pub(crate) fn connect(app: &App) {
    let shared = app.global::<Shared>();
    let weak = app.as_weak();
    shared.on_close_steam(move || {
        if let Some(app) = weak.upgrade() {
            close(&app);
        }
    });
    let weak = app.as_weak();
    shared.on_keep_steam(move || {
        if let Some(app) = weak.upgrade() {
            forget(&app);
        }
    });
}
