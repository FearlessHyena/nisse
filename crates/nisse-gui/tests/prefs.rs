//! The Settings screen, without a window, on mock data. One test only: it sets environment variables, which
//! count for the whole process.

use nisse_gui::{App, ArtStyle, Game, Migrate, Page, Prefs, Restore, Shared, Theme};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, Model};
use std::fs;
use std::path::Path;
use std::rc::Rc;

struct Headless(Rc<MinimalSoftwareWindow>);

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

fn put(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap()
}

fn chosen(app: &App) -> Vec<bool> {
    let t = app.global::<Prefs>().get_targets();
    t.iter().map(|t| t.chosen).collect()
}

#[test]
fn whole_flow() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    let lib2 = root.join("lib2");
    put(
        &root.join("steam/steamapps/libraryfolders.vdf"),
        &format!(
            r#""libraryfolders" {{ "1" {{ "path" "{}" }} }}"#,
            lib2.display()
        ),
    );
    fs::create_dir_all(lib2.join("steamapps")).unwrap();
    put(
        &root.join("steam/steamapps/appmanifest_1.acf"),
        r#""AppState" { "appid" "1" "name" "Alpha" "installdir" "A" }"#,
    );
    // SAFETY: the only test of this process, and no other thread is running yet that reads them.
    unsafe {
        std::env::set_var("HOME", root.join("home"));
        std::env::set_var("STEAM_ROOT", root.join("steam"));
        for v in ["XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME"] {
            std::env::remove_var(v);
        }
    }
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window))).unwrap();
    // the desktop asks for less motion: used until Reduce motion is set in Settings
    nisse_gui::set_desktop_reduced_motion(|| true);
    let app = nisse_gui::create().unwrap();
    nisse_gui::load_now(&app);
    let (p, r, m) = (
        app.global::<Prefs>(),
        app.global::<Restore>(),
        app.global::<Migrate>(),
    );
    app.set_page(Page::Settings);
    p.invoke_opened();
    assert!(p.get_saves_only() && r.get_saves_only() && !p.get_technical());
    assert_eq!(chosen(&app), [false, false]);
    assert!(
        p.get_database().contains("Not downloaded yet"),
        "{}",
        p.get_database()
    );

    // where migrated games go: remembered, and the Migrate screen follows
    p.invoke_select_target(1);
    assert_eq!(chosen(&app), [false, true]);
    m.invoke_opened();
    let targets = m.get_targets();
    assert!(targets.row_data(1).unwrap().chosen);
    p.invoke_select_target(7);
    assert_eq!(chosen(&app), [false, true]);
    // not while something runs
    app.global::<Shared>().set_busy(true);
    p.invoke_select_target(0);
    assert_eq!(chosen(&app), [false, true]);
    app.global::<Shared>().set_busy(false);

    // Proton: Steam's default, or one that is installed
    let tool = root.join("steam/compatibilitytools.d/GE-Proton10-1");
    put(&tool.join("proton"), "");
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(tool.join("proton"), fs::Permissions::from_mode(0o755)).unwrap();
    p.invoke_opened();
    let protons = || {
        let all = p.get_protons();
        all.iter()
            .map(|t| (t.place.to_string(), t.chosen))
            .collect::<Vec<_>>()
    };
    assert_eq!(protons()[0], ("Steam's default".into(), true));
    // (Protons installed system-wide on this PC are listed, too.)
    let ge = || protons().iter().position(|p| p.0 == "GE-Proton10-1");
    assert!(!protons()[ge().unwrap()].1);
    // Steam's default can't be read here: the game page shows the one Nisse picks
    let picked = nisse_core::steam::Steam::locate()
        .unwrap()
        .likely_default()
        .unwrap()
        .1;
    let g = app.global::<Game>();
    g.invoke_open("1".into());
    assert!(
        g.get_technical().iter().any(|r| r
            .value
            .contains(&*picked.file_name().unwrap().to_string_lossy())),
        "{:?}",
        g.get_technical().iter().collect::<Vec<_>>()
    );
    p.invoke_select_proton(ge().unwrap() as i32);
    assert!(protons()[ge().unwrap()].1 && !protons()[0].1);
    g.invoke_open("1".into());
    assert!(
        g.get_summary()
            .contains("GE-Proton10-1 (chosen in Settings)"),
        "{}",
        g.get_summary()
    );
    // gone: as Steam's default again
    fs::remove_file(tool.join("proton")).unwrap();
    p.invoke_opened();
    assert!(ge().is_none() && protons()[0].1);
    put(&tool.join("proton"), "");
    fs::set_permissions(tool.join("proton"), fs::Permissions::from_mode(0o755)).unwrap();
    p.invoke_opened();
    assert!(protons()[ge().unwrap()].1, "remembered");
    p.invoke_select_proton(0);
    assert!(protons()[0].1);

    // "only saves" and technical terms are remembered and used
    p.invoke_set_saves_only(false);
    assert!(!r.get_saves_only());
    p.invoke_set_technical(true);
    assert!(app.global::<Shared>().get_technical());
    app.global::<Game>().invoke_open("1".into());
    assert!(app.global::<Game>().get_show_technical());
    let theme = app.global::<Theme>();
    assert!(
        theme.get_reduce_motion() && p.get_reduce_motion(),
        "the desktop's wish"
    );
    assert!(!theme.get_motion_on());
    p.invoke_set_reduce_motion(false);
    assert!(!theme.get_reduce_motion() && theme.get_motion_on());
    p.invoke_set_reduce_motion(true);
    assert!(theme.get_reduce_motion());
    // the picture style: Classic first, Storybook at once and remembered
    assert_eq!(theme.get_art_style(), ArtStyle::Classic);
    assert!(!theme.get_storybook());
    p.invoke_set_art_style(ArtStyle::Storybook);
    assert!(theme.get_storybook());
    // what Reduce motion was set to wins over the desktop from now on
    nisse_gui::set_desktop_reduced_motion(|| false);
    let again = nisse_gui::create().unwrap();
    nisse_gui::load_now(&again);
    assert!(!again.global::<Restore>().get_saves_only());
    assert!(again.global::<Prefs>().get_technical() && again.global::<Shared>().get_technical());
    assert!(again.global::<Theme>().get_reduce_motion());
    assert_eq!(again.global::<Theme>().get_art_style(), ArtStyle::Storybook);
    drop(again);
    p.invoke_set_art_style(ArtStyle::Classic);
    assert!(!theme.get_storybook());
    // Activity's filters
    let data = app.global::<nisse_gui::Data>();
    let shown = |filter: &str| {
        data.set_run_filter(filter.into());
        data.invoke_refilter_runs();
        data.get_runs().row_count()
    };
    let log = root.join("home/.local/state/nisse/runs");
    for (n, command) in [(1, "migrate"), (2, "restore"), (3, "undo"), (4, "clean up")] {
        put(
            &log.join(format!("2026010{n}-000000-x.jsonl")),
            &format!(
                "{{\"version\":1,\"nisse\":\"0\",\"command\":\"{command}\",\"started\":\"2026-01-0{n}T00:00:00+00:00\"}}\n{{\"change\":\"unknown_kind\"}}\n"
            ),
        );
    }
    data.invoke_reload();
    assert_eq!(
        (
            shown("all"),
            shown("migrate"),
            shown("restore"),
            shown("fix")
        ),
        (4, 1, 1, 2)
    );
    data.invoke_reload();
    assert_eq!(data.get_runs().row_count(), 2, "the filter stays");
    assert!(data.get_last_run().starts_with("2026-01-04"));
    shown("all");
    // and its search: titles, details and game names
    let found = |search: &str| {
        data.set_run_search(search.into());
        data.invoke_refilter_runs();
        data.get_runs().row_count()
    };
    let migrated = data
        .get_runs()
        .iter()
        .find(|r| r.kind == "migrate")
        .unwrap()
        .title;
    assert_eq!(found(&migrated.to_uppercase()), 1, "{migrated}");
    assert_eq!(found("no such game"), 0);
    assert_eq!(found(""), 4);
    // the grid: the same entries by day, newest day first; a day opens in full and folds again
    let days: Vec<_> = data.get_run_days().iter().collect();
    let in_days: usize = days.iter().map(|d| d.runs.row_count()).sum();
    assert_eq!(in_days, 4);
    assert!(days.windows(2).all(|w| w[0].key > w[1].key), "newest first");
    assert!(days.iter().all(|d| !d.expanded && !d.counts.is_empty()));
    let key = days[0].key.clone();
    data.invoke_expand_day(key.clone());
    assert!(data.get_run_days().row_data(0).unwrap().expanded);
    data.invoke_expand_day(key);
    assert!(!data.get_run_days().row_data(0).unwrap().expanded);
    // updating it: never without the button; a failure keeps the old one
    assert!(p.get_can_update());
    nisse_gui::set_database_updater(|| Err("offline".into()));
    p.invoke_update_database();
    assert!(p.get_error().contains("offline") && !p.get_updating());
    nisse_gui::set_database_updater(|| {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap())
            .join(".cache/nisse/ludusavi-manifest.yaml");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, "{}").unwrap();
        Ok(())
    });
    p.invoke_update_database();
    assert!(p.get_error().is_empty() && p.get_database().contains("updated today"));
    // a database Nisse downloaded
    put(&root.join("home/.cache/nisse/ludusavi-manifest.yaml"), "{}");
    p.invoke_opened();
    assert!(
        p.get_database().contains("updated today") && p.get_database().contains("Nisse's own copy")
    );
    put(&root.join("home/.config/ludusavi/manifest.yaml"), "{}");
    p.invoke_opened();
    assert!(p.get_database().contains("Ludusavi's copy") && !p.get_can_update());
    // themes: dark at first, light, the desktop's (asked only then)
    let theme = app.global::<nisse_gui::Theme>();
    assert!(!theme.get_light());
    p.invoke_select_theme(1);
    assert!(theme.get_light());
    nisse_gui::set_desktop_light(|| Some(false));
    p.invoke_select_theme(2);
    assert!(!theme.get_light());
    nisse_gui::set_desktop_light(|| Some(true));
    p.invoke_opened();
    assert!(theme.get_light(), "asked again when Settings opens");
    nisse_gui::set_desktop_light(|| None);
    p.invoke_opened();
    assert!(!theme.get_light(), "not known: dark");
    p.invoke_select_theme(7);
    assert!(read(&root.join("home/.config/nisse/settings.json")).contains("\"system\""));
    p.invoke_select_theme(0);

    // languages: used right away and remembered; texts from Rust (the Proton list) change too
    let langs = || {
        let l = p.get_languages();
        l.iter().map(|l| l.chosen).collect::<Vec<_>>()
    };
    let first = || protons()[0].0.clone();
    // where a language is in the list, and the list with only that one chosen
    let names: Vec<String> = p
        .get_languages()
        .iter()
        .map(|l| l.place.to_string())
        .collect();
    let at = |name: &str| names.iter().position(|n| n.contains(name)).unwrap() as i32;
    let only = |i: i32| (0..names.len() as i32).map(|j| j == i).collect::<Vec<_>>();
    assert_eq!(langs(), only(0));
    p.invoke_select_language(at("Japanese"));
    assert_eq!(first(), "Steamのデフォルト");
    // "System language" follows; the languages' own names don't
    let places = p.get_languages();
    assert_eq!(places.row_data(0).unwrap().place, "システムの言語");
    assert!(places.iter().any(|l| l.place == "English"));
    assert!(p.get_error().is_empty(), "{}", p.get_error());
    // back to English: nothing stays in Japanese
    p.invoke_select_language(at("English"));
    assert_eq!(langs(), only(at("English")));
    assert_eq!(first(), "Steam's default");
    for (name, default) in [
        ("Spanish", "Predeterminado de Steam"),
        ("Korean", "Steam 기본값"),
        ("Simplified Chinese", "Steam 默认"),
        ("Traditional Chinese", "Steam 預設"),
        ("Danish", "Steams standard"),
        ("German", "Steams Standard"),
        ("French", "Choix de Steam"),
        ("Norwegian", "Steams standard"),
        ("Finnish", "Steamin oletus"),
        ("Swedish", "Steams standard"),
    ] {
        p.invoke_select_language(at(name));
        assert_eq!(first(), default, "{name}");
        assert!(p.get_error().is_empty(), "{name}: {}", p.get_error());
    }
    let test = at("Test language");
    p.invoke_select_language(test);
    assert_eq!(langs(), only(test));
    assert!(first().starts_with("[Štéåm"), "{}", first());
    assert!(read(&root.join("home/.config/nisse/settings.json")).contains("qps-ploc"));
    p.invoke_select_language(99);
    assert_eq!(langs(), only(test));
    // the system's language right away (never the test language: no system has it)
    p.invoke_select_language(0);
    assert!(langs()[0] && p.get_error().is_empty(), "{}", p.get_error());
    assert!(!first().starts_with('['), "{}", first());
    p.invoke_select_language(at("English"));

    // a settings file that can't be written: says so
    let config = root.join("home/.config/nisse");
    fs::set_permissions(&config, fs::Permissions::from_mode(0o555)).unwrap();
    p.invoke_set_technical(false);
    fs::set_permissions(&config, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        p.get_error().contains("could not be saved"),
        "{}",
        p.get_error()
    );
}
