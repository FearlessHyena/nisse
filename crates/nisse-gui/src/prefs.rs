//! The Settings screen: helpers with how to install them, defaults, and how things look.

use crate::{
    App, ArtStyle, Data, Prefs, Restore, Shared, TargetChoice, Theme, job, migrate, model, settings,
};
use nisse_core::{manifest, util};
use slint::{ComponentHandle, SharedString};
use std::cell::RefCell;
use std::path::PathBuf;

fn update_database() -> Result<(), String> {
    nisse_core::manifest::update()
        .map(|_| ())
        .map_err(|e| format!("{e:#}"))
}

thread_local! {
    /// Asks the desktop for light or dark (tests: not the real desktop).
    pub(crate) static DESKTOP_LIGHT: std::cell::Cell<fn() -> Option<bool>> =
        const { std::cell::Cell::new(crate::folder_dialog::prefers_light) };
    /// Asks the desktop whether it wants less motion (tests: not the real desktop).
    pub(crate) static DESKTOP_MOTION: std::cell::Cell<fn() -> bool> =
        const { std::cell::Cell::new(crate::reduced_motion::system_prefers_reduced_motion) };
    /// Downloads the game save database (tests: no network).
    pub(crate) static UPDATER: std::cell::Cell<fn() -> Result<(), String>> =
        const { std::cell::Cell::new(update_database) };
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

fn compat_age() -> String {
    match nisse_core::compat::anticheat_age().map(|a| a.as_secs() / 86_400) {
        None => crate::t("Anti-cheat list: not downloaded yet."),
        Some(0) => crate::t("Anti-cheat list: updated today."),
        Some(n) => crate::tf("Anti-cheat list: %0 days old.", &[&n]),
    }
}

fn set_compat(app: &App, on: bool) {
    said(app, settings::set_flag(settings::COMPAT, on));
    app.global::<Prefs>().set_compat_online(on);
    // the library shows badges (from what is there, the list fetched if old) or none
    app.global::<Data>().invoke_reload();
    app.global::<Prefs>().set_compat_age(compat_age().into());
}

fn look_up_all(app: &App) {
    let shared = app.global::<Shared>();
    let p = app.global::<Prefs>();
    if shared.get_busy() || p.get_updating() || !crate::compat::online() {
        return;
    }
    let appids = crate::library_appids();
    if appids.is_empty() {
        return;
    }
    p.set_updating(true);
    p.set_compat_progress(crate::t("Looking up…").into());
    shared.set_busy(true);
    let download = crate::compat::DOWNLOAD.get();
    let pause = crate::compat::PAUSE.get();
    let weak = app.as_weak();
    job(
        app,
        move || {
            crate::compat::PAUSE.set(pause);
            crate::compat::look_up_all(&appids, download, |done, all| {
                let _ = weak.upgrade_in_event_loop(move |app| {
                    let line = crate::tf("Looked up %0 of %1 games…", &[&done, &all]);
                    app.global::<Prefs>().set_compat_progress(line.into());
                });
            })
        },
        |app, found| {
            nisse_core::util::reset_interrupted();
            let p = app.global::<Prefs>();
            p.set_updating(false);
            app.global::<Shared>().set_busy(false);
            let line = crate::tf("%0 games looked up.", &[&found.len()]);
            p.set_compat_progress(line.into());
            p.set_compat_age(compat_age().into());
            crate::library::compat_found(app, found);
        },
    );
}

fn update_compat(app: &App) {
    let p = app.global::<Prefs>();
    if p.get_updating() || !crate::compat::online() {
        return;
    }
    p.set_updating(true);
    let download = crate::compat::DOWNLOAD.get();
    job(
        app,
        move || nisse_core::compat::update_anticheat(download),
        |app, worked| {
            let p = app.global::<Prefs>();
            p.set_updating(false);
            p.set_compat_age(compat_age().into());
            if !worked {
                p.set_error(
                    crate::t(
                        "Couldn't download the anti-cheat list. Check your internet connection. Nisse keeps using the list it already has.",
                    )
                    .into(),
                );
            }
            app.global::<Data>().invoke_reload();
        },
    );
}

fn database_line(which: Option<(PathBuf, std::time::Duration, bool)>) -> String {
    match which {
        None => crate::t("Not downloaded yet; Nisse gets it when needed."),
        Some((place, age, own)) => {
            let days = age.as_secs() / 86_400;
            let age = match days {
                0 => crate::t("updated today"),
                1 => crate::t("1 day old"),
                n => crate::tf("%0 days old", &[&n]),
            };
            let whose = if own {
                crate::t("Nisse's own copy, updated weekly")
            } else {
                crate::t("Ludusavi's copy")
            };
            format!("{age} · {whose} · {}", util::tilde(&place))
        }
    }
}

/// The languages there are: what Slint calls them, and their names. ("en" is the texts as written.)
/// The others are folders in lang/. The test language has a code that is no real language: Slint picks
/// a bundled language for the system's by its first part, so "en-…" would be chosen for every English
/// system.
pub(crate) const LANGUAGES: &[(&str, &str)] = &[
    ("", "System language"),
    ("en", "English"),
    // machine-made, not checked by native speakers yet
    ("da", "Dansk (Danish)"),
    ("de", "Deutsch (German)"),
    ("es", "Español (Spanish)"),
    ("fr", "Français (French)"),
    ("nb", "Norsk bokmål (Norwegian)"),
    ("fi", "Suomi (Finnish)"),
    ("sv", "Svenska (Swedish)"),
    ("ja", "日本語 (Japanese)"),
    ("ko", "한국어 (Korean)"),
    ("zh_CN", "简体中文 (Simplified Chinese)"),
    ("zh_TW", "繁體中文 (Traditional Chinese)"),
    ("qps-ploc", "Test language (accented English)"),
];

/// The themes: setting, name.
pub(crate) const THEMES: &[(&str, &str)] = &[
    ("night", "Hearth at night - dark"),
    ("cottage", "Cozy cottage - light"),
    ("system", "Follow system"),
];

/// Use the remembered Reduce motion; until it is set in Settings, what the desktop asks for (asked away
/// from the window: a slow answer must not freeze it).
pub(crate) fn use_reduce_motion(app: &App) {
    let saved = settings::flag(settings::REDUCE_MOTION);
    show_reduce_motion(app, saved.unwrap_or(false));
    if saved.is_none() {
        let ask = DESKTOP_MOTION.get();
        job(app, ask, |app, on| {
            if settings::flag(settings::REDUCE_MOTION).is_none() {
                show_reduce_motion(app, on);
            }
        });
    }
}

fn show_reduce_motion(app: &App, on: bool) {
    app.global::<Prefs>().set_reduce_motion(on);
    app.global::<Theme>().set_reduce_motion(on);
}

/// Use the remembered picture style (Classic unless Storybook was chosen).
pub(crate) fn use_art_style(app: &App) {
    let style = match settings::text(settings::ART_STYLE).as_deref() {
        Some("storybook") => ArtStyle::Storybook,
        _ => ArtStyle::Classic,
    };
    app.global::<Theme>().set_art_style(style);
}

fn set_art_style(app: &App, style: ArtStyle) {
    let code = match style {
        ArtStyle::Storybook => "storybook",
        _ => "classic",
    };
    said(app, settings::set_text(settings::ART_STYLE, code));
    use_art_style(app);
}

/// Use the remembered theme.
pub(crate) fn use_theme(app: &App) {
    let theme = settings::text(settings::THEME).unwrap_or_else(|| "night".into());
    match theme.as_str() {
        // The desktop is asked away from the window: a slow answer must not freeze it.
        "system" => {
            let ask = DESKTOP_LIGHT.get();
            job(app, ask, |app, light| {
                let still = settings::text(settings::THEME).as_deref() == Some("system");
                if still {
                    app.global::<Theme>().set_light(light.unwrap_or(false));
                }
            });
        }
        theme => app.global::<Theme>().set_light(theme == "cottage"),
    }
    let rows = THEMES.iter().map(|(code, name)| TargetChoice {
        place: (*name).into(),
        free: SharedString::new(),
        chosen: *code == theme,
    });
    app.global::<Prefs>().set_themes(model(rows.collect()));
}

fn set_theme(app: &App, index: i32) {
    let Some(&(code, _)) = usize::try_from(index).ok().and_then(|i| THEMES.get(i)) else {
        return;
    };
    said(app, settings::set_text(settings::THEME, code));
    use_theme(app);
}

/// Use the remembered language (after the window was made).
pub(crate) fn use_language() {
    let wanted = settings::text(settings::LANGUAGE).unwrap_or_default();
    // the system's: chosen here, not by Slint, which only looks at "zh" and can't tell the two Chinese
    // apart
    let wanted = match wanted.as_str() {
        "" => system_language(|v| std::env::var(v).ok()).to_string(),
        _ => wanted,
    };
    let _ = slint::select_bundled_translation(&wanted);
}

/// The bundled language for the system's, as Slint picks it when Nisse starts: the first of
/// LANGUAGE, LC_ALL, LC_MESSAGES and LANG that is set, matched by its first part ("ja_JP.UTF-8"
/// is "ja"); English when none matches.
pub(crate) fn system_language(var: impl Fn(&str) -> Option<String>) -> &'static str {
    let locale = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|v| var(v))
        .find_map(|v| v.split(':').map(str::to_string).find(|l| !l.is_empty()))
        .unwrap_or_default();
    let base = locale
        .split(['_', '-', '.', '@'])
        .next()
        .unwrap_or_default();
    // Chinese by its script: Traditional in Taiwan, Hong Kong and Macau (or when the locale says Hant)
    if base == "zh" {
        let rest = locale.to_ascii_lowercase();
        let traditional = ["tw", "hk", "mo", "hant"]
            .iter()
            .any(|r| rest.split(['_', '-', '.', '@']).any(|p| p == *r));
        return if traditional { "zh_TW" } else { "zh_CN" };
    }
    // Norwegian: "no" is the old name of Bokmål; Nynorsk readers read Bokmål too
    if matches!(base, "no" | "nn") {
        return "nb";
    }
    LANGUAGES
        .iter()
        .map(|(code, _)| *code)
        .filter(|code| !code.is_empty() && *code != "qps-ploc")
        .find(|code| *code == base)
        .unwrap_or("en")
}

fn set_language(app: &App, index: i32) {
    let Some(&(code, _)) = usize::try_from(index).ok().and_then(|i| LANGUAGES.get(i)) else {
        return;
    };
    said(app, settings::set_text(settings::LANGUAGE, code));
    let code = match code {
        "" => system_language(|v| std::env::var(v).ok()),
        code => code,
    };
    if let Err(e) = slint::select_bundled_translation(code) {
        let p = app.global::<Prefs>();
        p.set_error(crate::tf("This language can't be shown (%0).", &[&format!("{e:?}")]).into());
    }
    show_languages(app);
    // texts that come from Rust are translated when they are made: make them again
    load(app);
    app.global::<Data>().invoke_reload();
}

fn show_languages(app: &App) {
    let now = settings::text(settings::LANGUAGE).unwrap_or_default();
    let rows = LANGUAGES.iter().map(|(code, name)| TargetChoice {
        // the languages' own names stay as they are, so anyone finds theirs
        place: match *code {
            "" => crate::t("System language").into(),
            _ => (*name).into(),
        },
        free: SharedString::new(),
        chosen: *code == now,
    });
    app.global::<Prefs>().set_languages(model(rows.collect()));
}

/// Read what the screen shows.
pub(crate) fn load(app: &App) {
    let p = app.global::<Prefs>();
    p.set_technical(settings::flag(settings::TECHNICAL).unwrap_or(false));
    app.global::<Shared>().set_technical(p.get_technical());
    use_reduce_motion(app);
    use_art_style(app);
    p.set_saves_only(settings::flag(settings::SAVES_ONLY).unwrap_or(true));
    p.set_compat_online(crate::compat::online());
    p.set_compat_age(compat_age().into());
    show_languages(app);
    use_theme(app);
    job(
        app,
        || {
            // Ludusavi keeps its own copy up to date; Nisse updates only its own
            let which = manifest::which();
            let own = which.as_ref().is_none_or(|(_, _, own)| *own);
            (migrate_targets(), which, protons(), own)
        },
        |app, ((targets, chosen), which, protons, own)| {
            let p = app.global::<Prefs>();
            let database = database_line(which);
            let protons = proton_rows(protons);
            p.set_can_update(own);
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

/// Every Proton that is installed, and the name of Steam's default if Nisse can see it. (Read away
/// from the window; the texts are made on the window's thread, where they are translated.)
type Protons = Option<(Option<String>, Vec<(String, PathBuf)>)>;

fn protons() -> Protons {
    let steam = nisse_core::steam::Steam::locate().ok()?;
    let default = steam.proton_for(0, None).ok().map(|(dir, _)| {
        dir.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    });
    Some((default, steam.protons()))
}

/// "Same as Steam" first, then every Proton that is installed.
fn proton_rows(found: Protons) -> Vec<(String, Option<PathBuf>)> {
    let Some((default, all)) = found else {
        return Vec::new();
    };
    let default = match default {
        Some(name) => crate::tf("Same as Steam (%0)", &[&name]),
        // Steam keeps its default where Nisse can't read it, unless it was changed in Steam's settings
        None => crate::t("Steam's default"),
    };
    let all = all.into_iter().map(|(name, dir)| (name, Some(dir)));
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
        Err(e) => crate::tf("The setting could not be saved: %0", &[&e]).into(),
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

fn update(app: &App) {
    let shared = app.global::<Shared>();
    let p = app.global::<Prefs>();
    if shared.get_busy() || p.get_updating() {
        return;
    }
    p.set_updating(true);
    p.set_error(SharedString::new());
    let download = UPDATER.get();
    job(app, download, |app, result| {
        let p = app.global::<Prefs>();
        p.set_updating(false);
        if let Err(e) = result {
            p.set_error(e.into());
        }
        load(app);
    });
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
    p.on_update_database(move || {
        if let Some(app) = weak.upgrade() {
            update(&app);
        }
    });
    let weak = app.as_weak();
    p.on_select_proton(move |i| {
        if let Some(app) = weak.upgrade() {
            set_proton(&app, i);
        }
    });
    let weak = app.as_weak();
    p.on_select_theme(move |i| {
        if let Some(app) = weak.upgrade() {
            set_theme(&app, i);
        }
    });
    let weak = app.as_weak();
    p.on_select_language(move |i| {
        if let Some(app) = weak.upgrade() {
            set_language(&app, i);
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
    p.on_set_compat(move |on| {
        if let Some(app) = weak.upgrade() {
            set_compat(&app, on);
        }
    });
    let weak = app.as_weak();
    p.on_look_up_all(move || {
        if let Some(app) = weak.upgrade() {
            look_up_all(&app);
        }
    });
    p.on_stop(nisse_core::util::cancel);
    let weak = app.as_weak();
    p.on_update_compat(move || {
        if let Some(app) = weak.upgrade() {
            update_compat(&app);
        }
    });
    let weak = app.as_weak();
    p.on_set_reduce_motion(move |on| {
        if let Some(app) = weak.upgrade() {
            said(&app, settings::set_flag(settings::REDUCE_MOTION, on));
            show_reduce_motion(&app, on);
        }
    });
    let weak = app.as_weak();
    p.on_set_art_style(move |style| {
        if let Some(app) = weak.upgrade() {
            set_art_style(&app, style);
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

#[cfg(test)]
mod tests {
    use super::system_language;

    fn with(vars: &[(&str, &str)]) -> &'static str {
        system_language(|v| {
            vars.iter()
                .find(|(k, _)| *k == v)
                .map(|(_, x)| x.to_string())
        })
    }

    #[test]
    fn system_language_like_slint() {
        assert_eq!(with(&[]), "en");
        assert_eq!(with(&[("LANG", "ja_JP.UTF-8")]), "ja");
        assert_eq!(with(&[("LANG", "pt_BR.UTF-8")]), "en");
        assert_eq!(with(&[("LANG", "fr_CA.UTF-8")]), "fr");
        assert_eq!(with(&[("LANG", "de_AT.UTF-8")]), "de");
        assert_eq!(with(&[("LANG", "sv_FI.UTF-8")]), "sv");
        assert_eq!(with(&[("LANG", "fi_FI.UTF-8")]), "fi");
        assert_eq!(with(&[("LANG", "da_DK.UTF-8")]), "da");
        assert_eq!(with(&[("LANG", "nb_NO.UTF-8")]), "nb");
        assert_eq!(with(&[("LANG", "no_NO.UTF-8")]), "nb");
        assert_eq!(with(&[("LANG", "nn_NO.UTF-8")]), "nb");
        // LANGUAGE first, then LC_ALL, LC_MESSAGES, LANG; empty ones don't count
        assert_eq!(
            with(&[("LANGUAGE", "ja:en"), ("LANG", "en_US.UTF-8")]),
            "ja"
        );
        assert_eq!(
            with(&[("LANGUAGE", ""), ("LC_ALL", "ja_JP"), ("LANG", "en_US")]),
            "ja"
        );
        assert_eq!(with(&[("LC_MESSAGES", "en_GB"), ("LANG", "ja_JP")]), "en");
        assert_eq!(with(&[("LANG", "es_MX.UTF-8")]), "es");
        assert_eq!(with(&[("LANG", "ko_KR.UTF-8")]), "ko");
        assert_eq!(with(&[("LANG", "zh_CN.UTF-8")]), "zh_CN");
        assert_eq!(with(&[("LANG", "zh_SG")]), "zh_CN");
        assert_eq!(with(&[("LANG", "zh")]), "zh_CN");
        assert_eq!(with(&[("LANG", "zh_TW.UTF-8")]), "zh_TW");
        assert_eq!(with(&[("LANG", "zh_HK.UTF-8")]), "zh_TW");
        assert_eq!(with(&[("LANGUAGE", "zh-Hant")]), "zh_TW");
        assert_eq!(
            with(&[("LANG", "qps-ploc")]),
            "en",
            "never the test language"
        );
    }
}
