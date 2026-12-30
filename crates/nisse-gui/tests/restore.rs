//! The Restore Saves screen from start to end, without a window, on mock data. One test only: it sets
//! environment variables, which count for the whole process.

use nisse_gui::{App, Restore, Shared, Steam, Tone, Undo};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, Model};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, SystemTime};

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

fn set_age(p: &Path, days: u64) {
    let t = SystemTime::now() - Duration::from_secs(days * 86400);
    let f = fs::File::options().write(true).open(p).unwrap();
    f.set_modified(t).unwrap();
}

const GAMES: [(u64, &str); 5] = [
    (1, "Newer Backup"),
    (2, "Newer Here"),
    (3, "Same"),
    (4, "Fresh"),
    (5, "Elsewhere"), // not installed
];

struct Mock {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Mock {
    fn save(&self, id: u64) -> PathBuf {
        self.root.join(format!(
            "steam/steamapps/compatdata/{id}/pfx/drive_c/users/steamuser/AppData/Roaming/G{id}/s.sav"
        ))
    }
    fn backup(&self, id: u64) -> PathBuf {
        self.root.join(format!(
            "bk/g{id}/drive-C/Users/alex/AppData/Roaming/G{id}/s.sav"
        ))
    }
    fn new() -> Mock {
        let dir = tempfile::tempdir().unwrap();
        let m = Mock {
            root: dir.path().to_path_buf(),
            _dir: dir,
        };
        let sa = m.root.join("steam/steamapps");
        put(&sa.join("libraryfolders.vdf"), "");
        let mut manifest = String::new();
        for (id, name) in GAMES {
            manifest += &format!(
                "\"{name}\": {{files: {{\"<winAppData>/G{id}\": {{tags: [save]}}}}, steam: {{id: {id}}}}}\n"
            );
            put(&m.backup(id), &format!("backup {id}"));
            put(
                &m.root.join(format!("bk/g{id}/mapping.yaml")),
                &format!(
                    "name: \"{name}\"\ndrives: {{drive-C: \"C:\"}}\nbackups:\n  - name: \".\"\n    files: {{\"C:/Users/alex/AppData/Roaming/G{id}/s.sav\": {{}}}}\n"
                ),
            );
            set_age(&m.backup(id), 10);
            if id != 5 {
                put(
                    &sa.join(format!("appmanifest_{id}.acf")),
                    &format!(
                        r#""AppState" {{ "appid" "{id}" "name" "{name}" "installdir" "G{id}" "LastPlayed" "{}" }}"#,
                        // Same was played last, Newer Here before it, the others never
                        [0, 0, 1_600_000_000, 1_700_000_000, 0][id as usize]
                    ),
                );
                fs::create_dir_all(m.save(id).parent().unwrap()).unwrap();
            }
        }
        put(
            &m.root.join("home/.config/ludusavi/manifest.yaml"),
            &manifest,
        );
        put(&m.save(1), "old");
        set_age(&m.save(1), 20);
        put(&m.save(2), "played");
        set_age(&m.save(2), 1);
        put(&m.save(3), "backup 3");
        m
    }
}

fn games(app: &App) -> Vec<(String, bool, Tone)> {
    let g = app.global::<Restore>().get_games();
    g.iter()
        .map(|g| (g.name.to_string(), g.ticked, g.tone))
        .collect()
}

fn ticked(app: &App) -> Vec<String> {
    let g = games(app).into_iter().filter(|g| g.1);
    g.map(|g| g.0).collect()
}

fn toggle(app: &App, name: &str) {
    let i = games(app).iter().position(|g| g.0 == name).unwrap();
    app.global::<Restore>().invoke_toggle(i as i32);
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap()
}

static STEAM_ON: AtomicBool = AtomicBool::new(false);
static QUITS: AtomicUsize = AtomicUsize::new(0);
static CHOICE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn logs(m: &Mock) -> usize {
    fs::read_dir(m.root.join("home/.local/state/nisse/runs")).map_or(0, |d| d.count())
}

#[test]
fn whole_flow() {
    let m = Mock::new();
    // SAFETY: the only test of this process, and no other thread is running yet that reads them.
    unsafe {
        std::env::set_var("HOME", m.root.join("home"));
        std::env::set_var("STEAM_ROOT", m.root.join("steam"));
        std::env::remove_var("XDG_STATE_HOME");
        std::env::remove_var("XDG_CACHE_HOME");
        std::env::remove_var("XDG_CONFIG_HOME");
    }
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window))).unwrap();
    // never the real desktop
    nisse_gui::set_desktop_reduced_motion(|| false);
    let app = nisse_gui::create().unwrap();
    nisse_gui::load_now(&app);
    let r = app.global::<Restore>();
    let untouched = || {
        assert_eq!(read(&m.save(1)), "old");
        assert_eq!(read(&m.save(2)), "played");
        assert!(!m.save(4).exists());
        assert_eq!(logs(&m), 0);
    };

    // nothing chosen yet, canceled, no dialog
    let settings = || fs::read_to_string(m.root.join("home/.config/nisse/settings.json"));
    r.invoke_opened();
    assert!(!r.get_checked() && r.get_error().is_empty());
    r.invoke_check();
    assert!(!r.get_error().is_empty() && !r.get_checked());
    nisse_gui::set_folder_chooser(|_, _| Ok(None));
    r.invoke_select_backup();
    assert!(!r.get_choosing() && r.get_backup().is_empty() && !r.get_no_dialog());
    nisse_gui::set_folder_chooser(|_, _| Err("no portal".into()));
    r.invoke_select_backup();
    assert!(r.get_no_dialog() && r.get_error().contains("no portal") && !r.get_choosing());

    // folders that aren't backups are refused and not remembered
    for (bad, why) in [
        ("nothing", "isn't there"),
        ("home", "isn't a Ludusavi backup"),
        ("bk/g1", "one game"),
    ] {
        r.invoke_use_path(m.root.join(bad).to_str().unwrap().into());
        assert!(r.get_error().contains(why), "{}", r.get_error());
        assert!(r.get_backup().is_empty() && !r.get_checked() && settings().is_err());
    }

    // reading the backup: markers, what is ticked, what is hidden
    let path = m.root.join("bk");
    CHOICE.set(path.clone()).unwrap();
    nisse_gui::set_folder_chooser(|_, start| {
        assert!(
            start.is_some_and(|s| s.ends_with("home")),
            "starts in the home folder"
        );
        Ok(CHOICE.get().cloned())
    });
    r.invoke_select_backup();
    assert!(settings().unwrap().contains(path.to_str().unwrap()));
    assert!(
        r.get_checked() && r.get_error().is_empty(),
        "{}",
        r.get_error()
    );
    assert!(ticked(&app).is_empty(), "nothing is ticked after a scan");
    toggle(&app, "Fresh");
    toggle(&app, "Newer Backup");
    assert_eq!(ticked(&app), ["Fresh", "Newer Backup"]);
    assert_eq!(r.get_hidden(), 1);
    let status = |name: &str| {
        let g = r.get_games().iter().find(|g| g.name == name).unwrap();
        g.status.to_string()
    };
    assert!(status("Newer Here").contains("Local save is newer"));
    assert!(status("Newer Backup").contains("backup is newer"));
    assert!(status("Same").contains("same"));
    // another language: the list follows when the screen is shown again, and back
    let prefs = app.global::<nisse_gui::Prefs>();
    let at = |name: &str| {
        let langs = prefs.get_languages();
        langs.iter().position(|l| l.place.contains(name)).unwrap() as i32
    };
    prefs.invoke_select_language(at("Japanese"));
    r.invoke_opened();
    assert_eq!(status("Same"), "= バックアップと同じ");
    prefs.invoke_select_language(at("English"));
    r.invoke_opened();
    assert_eq!(status("Same"), "= same as backup");
    // read: the backup folds into one line
    assert!(!r.get_editing());
    // select all (the newer one too: the preview warns) and none; then as before
    let before = ticked(&app);
    r.invoke_select_all();
    assert_eq!(ticked(&app).len(), games(&app).len());
    r.invoke_select_none();
    assert!(ticked(&app).is_empty());
    for name in &before {
        toggle(&app, name);
    }
    assert_eq!(ticked(&app), before);
    // filter, search and sort: select all/none act on the games shown, ticks the filter hides stay
    let names = || -> Vec<String> { games(&app).into_iter().map(|g| g.0).collect() };
    let filter = |show: &str, search: &str| {
        r.set_show(show.into());
        r.set_search(search.into());
        r.invoke_refilter();
        names()
    };
    let sort = |how: i32| {
        r.set_sort(how);
        r.invoke_resort();
        names()
    };
    assert_eq!(r.get_total(), 4);
    assert_eq!(sort(2), ["Same", "Newer Here", "Fresh", "Newer Backup"]);
    let right: Vec<String> = r.get_games().iter().map(|g| g.right.to_string()).collect();
    assert!(
        right[0].starts_with("played 20") && right[2] == "never played",
        "{right:?}"
    );
    assert_eq!(sort(3), ["Newer Here", "Same", "Fresh", "Newer Backup"]);
    assert_eq!(sort(1), ["Same", "Newer Here", "Newer Backup", "Fresh"]);
    // to restore: only what is safe, the newer one has its own list
    assert_eq!(filter("restore", ""), ["Newer Backup", "Fresh"]);
    assert_eq!(
        (r.get_to_restore(), r.get_newer(), r.get_attention()),
        (2, 1, 0)
    );
    assert_eq!(filter("all", " newer "), ["Newer Here", "Newer Backup"]);
    assert!(filter("attention", "").is_empty());
    assert_eq!(filter("newer", ""), ["Newer Here"]);
    r.invoke_select_all();
    assert_eq!(r.get_selected(), 3);
    assert_eq!(r.get_hidden_selected(), 2);
    r.invoke_select_none();
    assert_eq!(filter("selected", ""), ["Newer Backup", "Fresh"]);
    assert_eq!(
        filter("all", ""),
        ["Same", "Newer Here", "Newer Backup", "Fresh"]
    );
    assert_eq!(sort(0), ["Fresh", "Newer Backup", "Newer Here", "Same"]);
    assert!(r.get_games().iter().all(|g| g.right.contains("played")));
    assert_eq!(ticked(&app), before);
    untouched();

    // another backup: its games are listed instead, and it is the one remembered
    let other = m.root.join("bk2");
    fs::create_dir_all(&other).unwrap();
    let copy = |id: u64| {
        let from = m.root.join(format!("bk/g{id}/mapping.yaml"));
        put(&other.join(format!("g{id}/mapping.yaml")), &read(&from));
        put(
            &other.join(format!(
                "g{id}/drive-C/Users/alex/AppData/Roaming/G{id}/s.sav"
            )),
            "other",
        );
    };
    copy(4);
    r.invoke_preview_now();
    assert!(r.get_previewed());
    r.invoke_use_path(other.to_str().unwrap().into());
    assert!(!r.get_previewed(), "the preview was of the other backup");
    assert_eq!(games(&app).len(), 1);
    assert!(settings().unwrap().contains("bk2"));
    r.invoke_restore_now();
    untouched();
    // a wrong choice keeps the current one
    r.invoke_use_path(m.root.join("home").to_str().unwrap().into());
    assert!(r.get_error().contains("isn't a Ludusavi backup"));
    assert!(r.get_backup().ends_with("bk2") && games(&app).len() == 1);
    assert!(settings().unwrap().contains("bk2"));
    r.invoke_use_path(path.to_str().unwrap().into());
    assert!(ticked(&app).is_empty(), "another backup: nothing ticked");

    // a new window remembers it and lists the games when the screen is opened
    let again = nisse_gui::create().unwrap();
    nisse_gui::load_now(&again);
    let r2 = again.global::<Restore>();
    assert!(r2.get_backup().ends_with("bk") && !r2.get_checked());
    r2.invoke_opened();
    assert!(r2.get_checked() && games(&again).len() == 4);
    // and says so if it is gone, without forgetting it
    fs::rename(&path, m.root.join("away")).unwrap();
    r2.invoke_check();
    assert!(r2.get_error().contains("isn't there") && r2.get_backup().ends_with("bk"));
    fs::rename(m.root.join("away"), &path).unwrap();
    assert!(settings().unwrap().contains(path.to_str().unwrap()));
    drop(again);
    r.invoke_check();
    toggle(&app, "Fresh");
    toggle(&app, "Newer Backup");

    // Restore without a preview does nothing
    r.invoke_restore_now();
    assert!(!r.get_done());
    untouched();

    // a preview changes nothing, and is forgotten when anything changes
    r.invoke_preview_now();
    assert!(r.get_previewed());
    assert_eq!(r.get_preview_files(), 2);
    untouched();
    toggle(&app, "Newer Here");
    assert!(!r.get_previewed());
    r.invoke_restore_now();
    assert!(!r.get_done());
    untouched();
    r.invoke_preview_now();
    let p = r.get_preview().iter().find(|p| p.name == "Newer Here");
    assert!(p.unwrap().note.contains("is newer"));
    // the result is on the tiles: a ribbon, and both saves side by side while the pointer is over it
    let tile = r
        .get_games()
        .iter()
        .find(|g| g.name == "Newer Here")
        .unwrap();
    assert_eq!(tile.ribbon_tone, Tone::Warning, "{}", tile.ribbon);
    assert!(tile.ribbon.contains("newer") && !tile.dim);
    assert!(
        tile.tip.contains("Backup: saved") && tile.tip.contains("This PC: saved"),
        "{}",
        tile.tip
    );
    assert!(
        r.get_summary().contains("1 game needs a look"),
        "{}",
        r.get_summary()
    );
    let same = r.get_games().iter().find(|g| g.name == "Same");
    assert!(same.is_none_or(|g| g.dim), "nothing new: faded");
    r.set_saves_only(false); // changed behind the screen's back
    r.invoke_restore_now();
    assert!(!r.get_done() && !r.get_previewed());
    untouched();
    r.set_saves_only(true);

    // nothing ticked must never mean everything
    for g in ticked(&app) {
        toggle(&app, &g);
    }
    assert_eq!(r.get_selected(), 0);
    r.invoke_preview_now();
    assert!(!r.get_previewed());
    r.invoke_restore_now();
    assert!(!r.get_done());
    untouched();

    // own ticks stay after another check
    toggle(&app, "Newer Backup");
    r.invoke_options_changed();
    assert_eq!(ticked(&app), ["Newer Backup"]);
    assert_eq!(games(&app)[0].0, "Newer Backup", "ticked games come first");

    // the real thing, for one game only
    r.invoke_preview_now();
    r.invoke_restore_now();
    assert!(r.get_done(), "{}", r.get_error());
    assert_eq!(read(&m.save(1)), "backup 1");
    assert_eq!(
        read(&m.save(1).with_file_name("s.sav.before-ludusavi")),
        "old"
    );
    assert_eq!(read(&m.save(2)), "played");
    assert!(!m.save(4).exists());
    assert_eq!(
        (
            r.get_result_copied(),
            r.get_result_kept(),
            r.get_result_failed()
        ),
        (1, 1, 0)
    );
    assert_eq!(logs(&m), 1);
    let runs = app.global::<nisse_gui::Data>().get_runs();
    assert_eq!(runs.row_count(), 1);
    // opening the entry shows each game and what was done to it
    let games = runs.row_data(0).unwrap().games;
    assert_eq!(
        games, "Newer Backup · 1 save restored · 1 older save kept",
        "{games}"
    );

    // pressing Restore again repeats nothing
    r.invoke_restore_now();
    assert_eq!(logs(&m), 1);

    // undo: nothing without a preview, and not while Steam runs
    let u = app.global::<Undo>();
    let run = r.get_result_run();
    let restored = || assert_eq!(read(&m.save(1)), "backup 1");
    u.invoke_undo_now();
    assert!(!run.is_empty() && !u.get_open());
    restored();
    u.invoke_ask("no-such-run".into());
    assert!(u.get_open() && !u.get_error().is_empty());
    u.invoke_undo_now();
    restored();
    u.invoke_close();
    u.invoke_ask(run.clone());
    assert!(u.get_open() && u.get_undone() == 1 && u.get_left() == 0);
    assert!(u.get_items().iter().next().unwrap().line.contains("1 file"));
    restored();
    u.invoke_close();
    u.invoke_undo_now();
    restored();
    assert_eq!(logs(&m), 1);
    let data = app.global::<nisse_gui::Data>();
    let undoable = || data.get_runs().iter().filter(|r| r.can_undo).count();
    assert_eq!(undoable(), 1);

    // Steam is asked to close only on the button, never with a game running
    let shared = app.global::<Shared>();
    let steam = |game_running, quit, patience| {
        nisse_gui::set_steam(Steam {
            running: || STEAM_ON.load(Relaxed),
            game_running,
            quit,
            patience: Duration::from_millis(patience),
        })
    };
    let works: fn() -> Result<(), String> = || {
        QUITS.fetch_add(1, Relaxed);
        STEAM_ON.store(false, Relaxed);
        Ok(())
    };
    STEAM_ON.store(true, Relaxed);
    steam(|| true, works, 30);
    u.invoke_ask(run.clone());
    u.invoke_undo_now();
    assert!(u.get_steam_ask() && QUITS.load(Relaxed) == 0);
    shared.invoke_close_steam();
    assert!(shared.get_steam_note().contains("game is running") && QUITS.load(Relaxed) == 0);
    steam(|| false, || Err("no steam command found".into()), 30);
    shared.invoke_close_steam();
    assert!(shared.get_steam_note().contains("no steam command"));
    steam(|| false, || Ok(()), 30); // doesn't close
    shared.invoke_close_steam();
    assert!(shared.get_steam_note().contains("still running") && !shared.get_steam_closing());
    restored();
    // Cancel, then nothing goes on by itself
    shared.invoke_keep_steam();
    assert!(!u.get_steam_ask() && shared.get_steam_note().is_empty());
    steam(|| false, works, 30);
    shared.invoke_close_steam();
    restored();
    STEAM_ON.store(true, Relaxed);
    u.invoke_undo_now();
    assert!(u.get_steam_ask());
    shared.invoke_close_steam();
    assert_eq!(QUITS.load(Relaxed), 2);
    assert!(u.get_done() && !u.get_steam_ask(), "{}", u.get_error());
    assert_eq!((read(&m.save(1)).as_str(), logs(&m)), ("old", 2));
    assert!(!r.get_done() && !r.get_checked());
    assert_eq!(undoable(), 0);
    // again: nothing left
    u.invoke_undo_now();
    u.invoke_close();
    u.invoke_ask(run);
    assert_eq!(u.get_undone(), 0);
    u.invoke_undo_now();
    u.invoke_close();
    assert_eq!(logs(&m), 2);

    // restoring waits for Steam too, and then goes on
    r.invoke_check();
    toggle(&app, "Newer Backup");
    assert_eq!(ticked(&app), ["Newer Backup"]);
    r.invoke_preview_now();
    STEAM_ON.store(true, Relaxed);
    r.invoke_restore_now();
    assert!(r.get_steam_ask() && !r.get_done());
    assert_eq!(read(&m.save(1)), "old");
    shared.invoke_close_steam();
    assert!(r.get_done() && !r.get_steam_ask());
    restored();

    // after that, the list is read anew
    r.invoke_again();
    assert!(!r.get_checked() && !r.get_done());
    r.invoke_check();
    assert!(status("Newer Backup").contains("same"));

    // a problem while copying is shown as one
    assert!(ticked(&app).is_empty());
    toggle(&app, "Fresh");
    assert_eq!(ticked(&app), ["Fresh"]);
    let dir = m.save(4).parent().unwrap().to_path_buf();
    use std::os::unix::fs::PermissionsExt;
    r.invoke_preview_now();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
    r.invoke_restore_now();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(r.get_done() && r.get_result_failed() == 1 && r.get_result_copied() == 0);
    assert!(!m.save(4).exists());
}
