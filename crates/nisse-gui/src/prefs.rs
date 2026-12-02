//! The Settings screen: helpers with how to install them, defaults, and how things look.

use crate::{App, Data, Prefs, Restore, Shared, TargetChoice, job, migrate, model, settings};
use nisse_core::{manifest, util};
use slint::{ComponentHandle, SharedString};
use std::cell::RefCell;
use std::path::PathBuf;

thread_local! {
    static TARGETS: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    /// None first: as Steam's default.
    static PROTONS: RefCell<Vec<Option<PathBuf>>> = const { RefCell::new(Vec::new()) };
}

/// The command that installs a package, where it is known for sure: Arch and the systems based on it
/// (umu-launcher is in multilib and CachyOS' own repository, e2fsprogs in core).
pub(crate) fn install_command(package: &str) -> Option<String> {
    let release = std::fs::read_to_string("/etc/os-release").ok()?;
    let arch_like = release.lines().any(|l| {
        let (key, value) = l.split_once('=').unwrap_or_default();
        let value = value.trim_matches('"');
        (key == "ID" && value == "arch")
            || (key == "ID_LIKE" && value.split_whitespace().any(|v| v == "arch"))
    });
    arch_like.then(|| format!("sudo pacman -S {package}"))
}

fn database_line() -> String {
    match manifest::which() {
        None => "Not on this PC yet. Nisse downloads it the first time it needs it.".into(),
        Some((place, age, own)) => {
            let days = age.as_secs() / 86_400;
            let age = match days {
                0 => "updated today".to_string(),
                1 => "1 day old".into(),
                n => format!("{n} days old"),
            };
            let whose = if own {
                "Nisse's copy; downloaded again when it is older than a week"
            } else {
                "Ludusavi's copy; Ludusavi keeps it up to date"
            };
            format!("{age} · {whose} · {}", util::tilde(&place))
        }
    }
}

/// Read what the screen shows.
pub(crate) fn load(app: &App) {
    let p = app.global::<Prefs>();
    p.set_technical(settings::flag(settings::TECHNICAL).unwrap_or(false));
    app.global::<Shared>().set_technical(p.get_technical());
    p.set_reduce_motion(settings::flag(settings::REDUCE_MOTION).unwrap_or(false));
    app.global::<Shared>()
        .set_reduce_motion(p.get_reduce_motion());
    p.set_saves_only(settings::flag(settings::SAVES_ONLY).unwrap_or(true));
    job(
        app,
        || (migrate_targets(), database_line(), protons()),
        |app, ((targets, chosen), database, protons)| {
            let p = app.global::<Prefs>();
            let now = settings::proton();
            let rows = protons.iter().map(|(name, dir)| TargetChoice {
                place: name.into(),
                free: SharedString::new(),
                chosen: *dir == now,
            });
            p.set_protons(model(rows.collect()));
            PROTONS.set(protons.into_iter().map(|p| p.1).collect());
            p.set_database(database.into());
            let rows = targets.iter().map(|(lib, free)| TargetChoice {
                place: util::tilde(lib).into(),
                free: util::human(*free).into(),
                chosen: chosen.as_ref() == Some(lib),
            });
            p.set_targets(model(rows.collect()));
            TARGETS.set(targets.into_iter().map(|t| t.0).collect());
        },
    );
}

/// "Same as Steam" first, then every Proton that is installed.
fn protons() -> Vec<(String, Option<PathBuf>)> {
    let Ok(steam) = nisse_core::steam::Steam::locate() else {
        return Vec::new();
    };
    let default = match steam.proton_for(0, None) {
        Ok((dir, _)) => {
            let name = dir.file_name().unwrap_or_default().to_string_lossy();
            format!("Same as Steam ({name})")
        }
        Err(_) => "Same as Steam (none chosen there yet)".into(),
    };
    let all = steam
        .protons()
        .into_iter()
        .map(|(name, dir)| (name, Some(dir)));
    std::iter::once((default, None)).chain(all).collect()
}

fn migrate_targets() -> (Vec<(PathBuf, u64)>, Option<PathBuf>) {
    let targets = nisse_core::migrate::targets().unwrap_or_default();
    let chosen = settings::path(settings::MIGRATE_TO);
    (targets, chosen)
}

fn said(app: &App, result: Result<(), String>) {
    let line = match result {
        Ok(()) => SharedString::new(),
        Err(e) => format!("The setting could not be saved: {e}").into(),
    };
    app.global::<Prefs>().set_error(line);
}

fn set_target(app: &App, index: i32) {
    if app.global::<Shared>().get_busy() {
        return;
    }
    let lib = TARGETS.with_borrow(|t| usize::try_from(index).ok().and_then(|i| t.get(i).cloned()));
    let Some(lib) = lib else { return };
    said(app, settings::set_path(settings::MIGRATE_TO, &lib));
    migrate::use_target(app, &lib);
    load(app);
}

fn set_proton(app: &App, index: i32) {
    if app.global::<Shared>().get_busy() {
        return;
    }
    let found =
        PROTONS.with_borrow(|p| usize::try_from(index).ok().and_then(|i| p.get(i).cloned()));
    let Some(dir) = found else { return };
    said(app, settings::set_proton(dir.as_deref()));
    // what was previewed was with another one
    let r = app.global::<Restore>();
    if r.get_checked() && !r.get_done() {
        r.invoke_options_changed();
    }
    load(app);
}

pub(crate) fn connect(app: &App) {
    let p = app.global::<Prefs>();
    let weak = app.as_weak();
    p.on_opened(move || {
        if let Some(app) = weak.upgrade() {
            load(&app);
            app.global::<Data>().invoke_reload();
        }
    });
    let weak = app.as_weak();
    p.on_select_target(move |i| {
        if let Some(app) = weak.upgrade() {
            set_target(&app, i);
        }
    });
    let weak = app.as_weak();
    p.on_select_proton(move |i| {
        if let Some(app) = weak.upgrade() {
            set_proton(&app, i);
        }
    });
    let weak = app.as_weak();
    p.on_set_technical(move |on| {
        if let Some(app) = weak.upgrade() {
            said(&app, settings::set_flag(settings::TECHNICAL, on));
            app.global::<Prefs>().set_technical(on);
            app.global::<Shared>().set_technical(on);
        }
    });
    let weak = app.as_weak();
    p.on_set_reduce_motion(move |on| {
        if let Some(app) = weak.upgrade() {
            said(&app, settings::set_flag(settings::REDUCE_MOTION, on));
            app.global::<Prefs>().set_reduce_motion(on);
            app.global::<Shared>().set_reduce_motion(on);
        }
    });
    let weak = app.as_weak();
    p.on_set_saves_only(move |on| {
        if let Some(app) = weak.upgrade() {
            said(&app, settings::set_flag(settings::SAVES_ONLY, on));
            app.global::<Prefs>().set_saves_only(on);
            // the screen itself follows, unless it is in the middle of something
            let r = app.global::<Restore>();
            if !app.global::<Shared>().get_busy() && !r.get_previewed() && !r.get_done() {
                r.set_saves_only(on);
                r.invoke_options_changed();
            }
        }
    });
    load(app);
}
