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
    pub const CANT: &str = "Nisse could not close Steam (%0). Quit it yourself (Steam menu > Exit), then press Try again.";
}

/// A running Steam inside a Flatpak sandbox: one of its processes sees /.flatpak-info.
fn flatpak_steam(proc: &std::path::Path) -> bool {
    let Ok(rd) = std::fs::read_dir(proc) else {
        return false;
    };
    rd.flatten().any(|e| {
        let p = e.path();
        let comm = std::fs::read_to_string(p.join("comm")).unwrap_or_default();
        comm.trim_end() == "steam" && p.join("root/.flatpak-info").exists()
    })
}

fn quit() -> Result<(), String> {
    // `steam -shutdown` would start another Steam outside the sandbox instead of closing this one
    if flatpak_steam(std::path::Path::new("/proc")) {
        return Err("Steam runs as a Flatpak".into());
    }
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

/// None = Steam is closed, else what to tell the user (a text of `text`, and a reason for CANT).
fn close_and_wait(steam: Steam) -> Option<(&'static str, String)> {
    if !(steam.running)() {
        return None;
    }
    // Closing Steam would take the game down with it.
    if (steam.game_running)() {
        return Some((text::GAME, String::new()));
    }
    if let Err(e) = (steam.quit)() {
        return Some((text::CANT, e));
    }
    let start = Instant::now();
    while (steam.running)() {
        if start.elapsed() >= steam.patience {
            return Some((text::STILL, String::new()));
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
            if let Some((why, reason)) = problem {
                shared.set_steam_note(crate::tf(why, &[&reason]).into());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_in_a_flatpak() {
        let t = tempfile::tempdir().unwrap();
        let process = |pid: &str, name: &str, sandboxed: bool| {
            let p = t.path().join(pid);
            std::fs::create_dir_all(p.join("root")).unwrap();
            std::fs::write(p.join("comm"), format!("{name}\n")).unwrap();
            if sandboxed {
                std::fs::write(p.join("root/.flatpak-info"), "").unwrap();
            }
        };
        process("10", "steam", false);
        process("11", "bash", true);
        assert!(!flatpak_steam(t.path()));
        process("12", "steam", true);
        assert!(flatpak_steam(t.path()));
        assert!(!flatpak_steam(&t.path().join("none")));
    }
}
