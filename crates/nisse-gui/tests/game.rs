//! One game's screen, without a window, on mock data and with mock tools (umu-run, chattr, lsattr). One
//! test only: it sets environment variables, which count for the whole process.

use nisse_gui::{
    App, FileNamesState, Fix, FixKind, FixOutcome, Game, Page, Restore, Shared, Steam, Tone, Undo,
};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, Model};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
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

fn script(p: &Path, text: &str) {
    put(p, text);
    fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap()
}

/// Every file below with its contents.
fn everything(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() && !p.is_symlink() {
            out.insert(p.clone(), Vec::new());
            out.extend(everything(&p));
        } else {
            let text = fs::read(&p).unwrap_or_default();
            out.insert(p, text);
        }
    }
    out
}

/// A picture of 2 x 3 pixels, made for this test (JPEG, as Steam keeps them).
const PICTURE: &[u8] = &[
    255, 216, 255, 224, 0, 16, 74, 70, 73, 70, 0, 1, 1, 0, 0, 1, 0, 1, 0, 0, 255, 219, 0, 67, 0,
    16, 11, 12, 14, 12, 10, 16, 14, 13, 14, 18, 17, 16, 19, 24, 40, 26, 24, 22, 22, 24, 49, 35, 37,
    29, 40, 58, 51, 61, 60, 57, 51, 56, 55, 64, 72, 92, 78, 64, 68, 87, 69, 55, 56, 80, 109, 81,
    87, 95, 98, 103, 104, 103, 62, 77, 113, 121, 112, 100, 120, 92, 101, 103, 99, 255, 219, 0, 67,
    1, 17, 18, 18, 24, 21, 24, 47, 26, 26, 47, 99, 66, 56, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 255, 192, 0, 17, 8, 0, 3,
    0, 2, 3, 1, 34, 0, 2, 17, 1, 3, 17, 1, 255, 196, 0, 31, 0, 0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0,
    0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 255, 196, 0, 181, 16, 0, 2, 1, 3, 3, 2, 4, 3,
    5, 5, 4, 4, 0, 0, 1, 125, 1, 2, 3, 0, 4, 17, 5, 18, 33, 49, 65, 6, 19, 81, 97, 7, 34, 113, 20,
    50, 129, 145, 161, 8, 35, 66, 177, 193, 21, 82, 209, 240, 36, 51, 98, 114, 130, 9, 10, 22, 23,
    24, 25, 26, 37, 38, 39, 40, 41, 42, 52, 53, 54, 55, 56, 57, 58, 67, 68, 69, 70, 71, 72, 73, 74,
    83, 84, 85, 86, 87, 88, 89, 90, 99, 100, 101, 102, 103, 104, 105, 106, 115, 116, 117, 118, 119,
    120, 121, 122, 131, 132, 133, 134, 135, 136, 137, 138, 146, 147, 148, 149, 150, 151, 152, 153,
    154, 162, 163, 164, 165, 166, 167, 168, 169, 170, 178, 179, 180, 181, 182, 183, 184, 185, 186,
    194, 195, 196, 197, 198, 199, 200, 201, 202, 210, 211, 212, 213, 214, 215, 216, 217, 218, 225,
    226, 227, 228, 229, 230, 231, 232, 233, 234, 241, 242, 243, 244, 245, 246, 247, 248, 249, 250,
    255, 196, 0, 31, 1, 0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8,
    9, 10, 11, 255, 196, 0, 181, 17, 0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119, 0, 1, 2, 3,
    17, 4, 5, 33, 49, 6, 18, 65, 81, 7, 97, 113, 19, 34, 50, 129, 8, 20, 66, 145, 161, 177, 193, 9,
    35, 51, 82, 240, 21, 98, 114, 209, 10, 22, 36, 52, 225, 37, 241, 23, 24, 25, 26, 38, 39, 40,
    41, 42, 53, 54, 55, 56, 57, 58, 67, 68, 69, 70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90,
    99, 100, 101, 102, 103, 104, 105, 106, 115, 116, 117, 118, 119, 120, 121, 122, 130, 131, 132,
    133, 134, 135, 136, 137, 138, 146, 147, 148, 149, 150, 151, 152, 153, 154, 162, 163, 164, 165,
    166, 167, 168, 169, 170, 178, 179, 180, 181, 182, 183, 184, 185, 186, 194, 195, 196, 197, 198,
    199, 200, 201, 202, 210, 211, 212, 213, 214, 215, 216, 217, 218, 226, 227, 228, 229, 230, 231,
    232, 233, 234, 242, 243, 244, 245, 246, 247, 248, 249, 250, 255, 218, 0, 12, 3, 1, 0, 2, 17, 3,
    17, 0, 63, 0, 146, 138, 40, 175, 24, 245, 143, 255, 217,
];

/// A picture of 4 x 6 pixels as PNG, which Steam sometimes keeps under a ".jpg" name.
const PNG_AS_JPG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 6, 8, 2, 0,
    0, 0, 107, 91, 168, 34, 0, 0, 0, 19, 73, 68, 65, 84, 120, 156, 99, 212, 168, 56, 193, 0, 3, 76,
    112, 22, 153, 28, 0, 108, 98, 1, 116, 123, 161, 125, 40, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66,
    96, 130,
];

struct Mock {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Mock {
    fn compat(&self, id: u64) -> PathBuf {
        self.root.join(format!("steam/steamapps/compatdata/{id}"))
    }
    fn save(&self, id: u64) -> PathBuf {
        self.compat(id).join(format!(
            "pfx/drive_c/users/steamuser/AppData/Roaming/G{id}/s.sav"
        ))
    }
    /// Names in compatdata that start like this.
    fn kept(&self, start: &str) -> Vec<PathBuf> {
        let dir = fs::read_dir(self.root.join("steam/steamapps/compatdata")).unwrap();
        dir.flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(start))
            .map(|e| e.path())
            .collect()
    }
    fn proton(&self, name: &str) {
        put(
            &self.root.join("steam/config/config.vdf"),
            &format!(
                r#""InstallConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "CompatToolMapping" {{ "0" {{ "name" "{name}" }} }} }} }} }} }}"#
            ),
        );
    }
    fn new() -> Mock {
        let dir = tempfile::tempdir().unwrap();
        let m = Mock {
            root: dir.path().canonicalize().unwrap(),
            _dir: dir,
        };
        let sa = m.root.join("steam/steamapps");
        put(&sa.join("libraryfolders.vdf"), "");
        let mut manifest = String::new();
        for (id, name) in [(1, "Alpha"), (2, "Beta"), (3, "Gamma")] {
            put(
                &sa.join(format!("appmanifest_{id}.acf")),
                // Beta was played last, Gamma before it, Alpha never
                &format!(
                    r#""AppState" {{ "appid" "{id}" "name" "{name}" "installdir" "G{id}" "LastPlayed" "{}" }}"#,
                    [0, 0, 1_700_000_000, 1_600_000_000][id as usize]
                ),
            );
            manifest += &format!(
                "\"{name}\": {{files: {{\"<winAppData>/G{id}\": {{tags: [save]}}}}, steam: {{id: {id}}}}}\n"
            );
            put(
                &m.root.join(format!("bk/g{id}/mapping.yaml")),
                &format!(
                    "name: \"{name}\"\ndrives: {{drive-C: \"C:\"}}\nbackups:\n  - name: \".\"\n    files: {{\"C:/Users/alex/AppData/Roaming/G{id}/s.sav\": {{}}}}\n"
                ),
            );
            put(
                &m.root.join(format!(
                    "bk/g{id}/drive-C/Users/alex/AppData/Roaming/G{id}/s.sav"
                )),
                &format!("backup {id}"),
            );
        }
        put(
            &m.root.join("home/.config/ludusavi/manifest.yaml"),
            &manifest,
        );
        for id in [1, 2] {
            put(&m.save(id), &format!("old {id}"));
            let f = fs::File::options().write(true).open(m.save(id)).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(9999))
                .unwrap();
            put(&m.compat(id).join("version"), "9.0-200\n");
        }
        for tool in ["GE-A", "GE-B"] {
            let d = m.root.join("steam/compatibilitytools.d").join(tool);
            script(&d.join("proton"), "#!/bin/sh\n");
            put(
                &d.join("compatibilitytool.vdf"),
                &format!(
                    r#""compatibilitytools" {{ "compat_tools" {{ "{tool}" {{ "install_path" "." }} }} }}"#
                ),
            );
        }
        m.proton("GE-A");
        let bin = m.root.join("bin");
        script(
            &bin.join("chattr"),
            "#!/bin/bash\nd=$(realpath \"$2\")\n[[ -z \"$(ls -A \"$d\")\" ]] || { echo 'chattr: Directory not empty' >&2; exit 1; }\nstat -c %i \"$d\" >> \"$CF_STATE\"\n",
        );
        script(
            &bin.join("lsattr"),
            "#!/bin/bash\nd=\"${@: -1}\"; f=-\nx=$(realpath -e \"$d\" 2>/dev/null) || exit 1\nwhile [[ \"$x\" != / ]]; do grep -qx \"$(stat -c %i \"$x\")\" \"$CF_STATE\" 2>/dev/null && f=F; x=$(dirname \"$x\"); done\necho \"--------------e--$f---- $d\"\n",
        );
        m.umu(true);
        m
    }
    /// Works, and does something else at the end.
    fn umu_and(&self, more: &str) {
        self.umu(true);
        let p = self.root.join("bin/umu-run");
        let text = read(&p) + more;
        script(&p, &text);
    }
    fn umu(&self, works: bool) {
        let make = "mkdir -p \"$WINEPREFIX/pfx/drive_c/users/steamuser\"\n";
        let text = if works {
            format!("#!/bin/bash\n{make}echo \"11.0 $PROTONPATH\" > \"$WINEPREFIX/version\"\n")
        } else {
            format!("#!/bin/bash\n{make}exit 1\n")
        };
        script(&self.root.join("bin/umu-run"), &text);
    }
}

static STEAM_ON: AtomicBool = AtomicBool::new(false);
static GAME_ON: AtomicBool = AtomicBool::new(false);
static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn technical(app: &App, label: &str) -> String {
    let rows = app.global::<Game>().get_technical();
    let row = rows.iter().find(|r| r.label == label);
    row.map(|r| r.value.to_string()).unwrap_or_default()
}

#[test]
fn whole_flow() {
    let m = Mock::new();
    let path = format!(
        "{}:{}",
        m.root.join("bin").display(),
        std::env::var("PATH").unwrap()
    );
    // SAFETY: the only test of this process, and no other thread is running yet that reads them.
    unsafe {
        std::env::set_var("HOME", m.root.join("home"));
        std::env::set_var("STEAM_ROOT", m.root.join("steam"));
        std::env::set_var("CF_STATE", m.root.join("cfstate"));
        std::env::set_var("PATH", path);
        for v in [
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
            "XDG_CONFIG_HOME",
            "STEAM_EXTRA_COMPAT_TOOLS_PATHS",
        ] {
            std::env::remove_var(v);
        }
    }
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window))).unwrap();
    // never the real desktop
    nisse_gui::set_desktop_reduced_motion(|| false);
    let app = nisse_gui::create().unwrap();
    nisse_gui::set_steam(Steam {
        running: || STEAM_ON.load(Relaxed),
        game_running: || GAME_ON.load(Relaxed),
        quit: || {
            STEAM_ON.store(false, Relaxed);
            Ok(())
        },
        patience: Duration::from_millis(30),
    });
    nisse_gui::set_link_opener(|l| {
        OPENED.lock().unwrap().push(l.into());
        Ok(())
    });
    nisse_gui::load_now(&app);
    let (g, x, shared) = (
        app.global::<Game>(),
        app.global::<Fix>(),
        app.global::<Shared>(),
    );
    let steam = m.root.join("steam");
    let state = || everything(&steam);
    let cache = m.root.join("steam/appcache/librarycache");
    fs::create_dir_all(cache.join("1")).unwrap();
    fs::write(cache.join("1/library_600x900.jpg"), PICTURE).unwrap();
    fs::create_dir_all(cache.join("2")).unwrap();
    fs::write(cache.join("2/library_600x900.jpg"), "not a picture").unwrap();
    fs::create_dir_all(cache.join("3")).unwrap();
    fs::write(cache.join("3/library_600x900.jpg"), PNG_AS_JPG).unwrap();
    let before = state();
    let same = |what: &str| assert!(state() == before, "{what}: something changed");

    // nothing open: nothing can be asked for
    x.invoke_ask(FixKind::Fresh);
    x.invoke_run_now();
    g.invoke_open_folder();
    g.invoke_restore_saves();
    g.invoke_open("nonsense".into());
    assert!(!x.get_open() && app.get_page() == Page::Home);
    same("nothing open");

    // a game without a Windows folder, and one that isn't there
    g.invoke_open("3".into());
    assert!(app.get_page() == Page::Game && g.get_name() == "Gamma");
    assert!(!g.get_has_folder() && g.get_file_names() == FileNamesState::Unknown);
    x.invoke_ask(FixKind::Fresh);
    assert!(x.get_open() && !x.get_can_run() && !x.get_error().is_empty());
    x.invoke_run_now();
    x.invoke_close();
    g.invoke_open("99".into());
    assert!(!g.get_error().is_empty() && g.get_name().is_empty() && !g.get_has_folder());
    same("no folder");

    // the details, with Steam's picture if there is one
    app.global::<nisse_gui::Data>().invoke_reload();
    let data = app.global::<nisse_gui::Data>();
    let covers = data.get_games();
    let has: Vec<_> = covers.iter().map(|g| g.has_cover).collect();
    assert_eq!(has, [true, true, true], "Steam has a file for each");
    // only made when a card asks; the unreadable one gives no picture, the PNG one does
    assert_eq!(nisse_gui::pictures_kept(), 0);
    let sizes: Vec<_> = ["1", "2", "3"]
        .iter()
        .map(|id| data.invoke_cover((*id).into()).size())
        .map(|s| (s.width, s.height))
        .collect();
    assert_eq!(
        sizes,
        [(2, 3), (0, 0), (4, 6)],
        "small ones aren't made larger"
    );
    assert_eq!(nisse_gui::pictures_kept(), 3);
    // a grid tile's picture is made apart from the card's
    let tile = shared.invoke_tile_picture("3".into()).size();
    assert_eq!((tile.width, tile.height), (4, 6));
    assert_eq!(nisse_gui::pictures_kept(), 4);
    // sorted by name either way or by last played (never played last), with the day on the card
    let names = || -> Vec<String> {
        data.get_games()
            .iter()
            .map(|g| g.name.to_string())
            .collect()
    };
    let sort = |how: i32| {
        data.set_sort(how);
        data.invoke_resort();
        names()
    };
    assert_eq!(sort(2), ["Beta", "Gamma", "Alpha"]);
    let right: Vec<String> = data
        .get_games()
        .iter()
        .map(|g| g.right.to_string())
        .collect();
    assert!(
        right[0].starts_with("played 20") && right[2] == "never played",
        "{right:?}"
    );
    assert_eq!(sort(3), ["Gamma", "Beta", "Alpha"]);
    assert_eq!(sort(1), ["Gamma", "Beta", "Alpha"]);
    assert_eq!(sort(0), ["Alpha", "Beta", "Gamma"]);
    assert!(data.get_games().iter().all(|g| g.right.is_empty()));
    // list or grid is remembered per page
    let settings =
        || fs::read_to_string(m.root.join("home/.config/nisse/settings.json")).unwrap_or_default();
    shared.invoke_view_switched("library".into(), true);
    assert!(
        settings().contains(r#""library_grid": true"#),
        "{}",
        settings()
    );
    shared.invoke_view_switched("library".into(), false);
    assert!(settings().contains(r#""library_grid": false"#));
    g.invoke_open("2".into());
    assert_eq!(g.get_cover().size().width, 0);
    g.invoke_open("1".into());
    assert_eq!(g.get_cover().size().height, 3);
    assert!(g.get_error().is_empty() && g.get_name() == "Alpha" && g.get_initials() == "AL");
    assert!(g.get_has_folder() && g.get_tone() == Tone::Good);
    assert!(g.get_summary().contains("GE-A"), "{}", g.get_summary());
    assert_eq!(technical(&app, "Steam App ID"), "1");
    assert_eq!(technical(&app, "Prefix version"), "9.0-200");
    assert_eq!(g.get_history().row_count(), 0);
    assert!(g.get_file_names() == FileNamesState::NotHere);
    assert!(!g.get_knows_saves());
    g.invoke_open_folder();
    assert!(OPENED.lock().unwrap()[0].ends_with("compatdata/1/pfx/drive_c/users/steamuser"));
    same("looking");

    // start fresh: the preview changes nothing, and closing it forgets it
    x.invoke_ask(FixKind::Fresh);
    assert!(
        x.get_can_run() && x.get_error().is_empty(),
        "{}",
        x.get_error()
    );
    x.invoke_close();
    x.invoke_run_now();
    same("closed");
    // another game is shown now
    x.invoke_ask(FixKind::Fresh);
    g.invoke_open("2".into());
    x.invoke_run_now();
    same("other game");
    x.invoke_close();
    g.invoke_open("1".into());
    // another Proton was chosen in Steam meanwhile
    x.invoke_ask(FixKind::Fresh);
    m.proton("GE-B");
    x.invoke_run_now();
    assert!(x.get_outcome() == FixOutcome::Failed && x.get_error().contains("changed"));
    m.proton("GE-A");
    x.invoke_run_now();
    same("Proton changed");
    x.invoke_close();
    // none is chosen in Steam (or none Nisse can read): Nisse picks an installed one
    m.proton("");
    x.invoke_ask(FixKind::Fresh);
    assert!(x.get_can_run(), "{}", x.get_error());
    x.invoke_close();
    m.proton("GE-A");
    // Steam and games
    x.invoke_ask(FixKind::Fresh);
    STEAM_ON.store(true, Relaxed);
    x.invoke_run_now();
    assert!(x.get_steam_ask());
    GAME_ON.store(true, Relaxed);
    shared.invoke_close_steam();
    assert!(STEAM_ON.load(Relaxed));
    same("game and Steam running");
    shared.invoke_keep_steam();
    STEAM_ON.store(false, Relaxed);
    x.invoke_run_now();
    assert!(x.get_error().contains("game is running"));
    same("game running");
    GAME_ON.store(false, Relaxed);
    x.invoke_close();

    // it fails: the old folder is back in place
    m.umu(false);
    x.invoke_ask(FixKind::Fresh);
    x.invoke_run_now();
    assert!(x.get_outcome() == FixOutcome::Failed);
    assert!(x.get_lines().iter().any(|l| l.tone == Tone::Warning));
    assert_eq!(read(&m.save(1)), "old 1");
    assert_eq!(m.kept("1.before-umu").len(), 0);
    x.invoke_run_now();
    x.invoke_close();
    m.umu(true);

    // it works, but the file names don't: a warning, and how to put the old folder back
    g.invoke_open("2".into());
    m.umu_and("echo > \"$CF_STATE\"\n");
    put(&m.compat(77).join("pfx/drive_c/x"), "");
    let reference = || {
        let dc = m.compat(77).join("pfx/drive_c");
        let inode = std::os::unix::fs::MetadataExt::ino(&dc.metadata().unwrap());
        put(&m.root.join("cfstate"), &format!("{inode}\n"));
    };
    reference();
    x.invoke_ask(FixKind::Fresh);
    x.invoke_run_now();
    assert!(x.get_outcome() == FixOutcome::Warning, "{}", x.get_error());
    x.invoke_close();
    let u = app.global::<Undo>();
    let newest = || g.get_history().iter().next().unwrap();
    assert!(newest().can_undo && newest().tone == Tone::Warning);
    u.invoke_ask_game(newest().id, "2".into());
    assert!(u.get_folders() && u.get_undone() == 1, "{}", u.get_error());
    u.invoke_undo_now();
    assert!(u.get_done() && u.get_left() == 0);
    u.invoke_close();
    assert_eq!(read(&m.save(2)), "old 2");
    fs::remove_dir_all(m.compat(77)).unwrap();
    fs::remove_file(m.root.join("cfstate")).unwrap();
    m.umu(true);
    g.invoke_open("1".into());

    // it works, after closing Steam
    let runs = g.get_history().row_count();
    x.invoke_ask(FixKind::Fresh);
    STEAM_ON.store(true, Relaxed);
    x.invoke_run_now();
    shared.invoke_close_steam();
    assert!(x.get_outcome() == FixOutcome::Done && !x.get_steam_ask());
    assert!(read(&m.compat(1).join("version")).contains("GE-A"));
    assert!(!m.save(1).exists());
    let kept = m.kept("1.before-umu");
    assert_eq!(kept.len(), 1);
    let saved = "pfx/drive_c/users/steamuser/AppData/Roaming/G1/s.sav";
    assert_eq!(read(&kept[0].join(saved)), "old 1");
    assert_eq!(g.get_history().row_count(), runs + 1);
    assert!(g.get_file_names() == FileNamesState::On);
    // pressing again repeats nothing
    x.invoke_run_now();
    assert_eq!(m.kept("1.before-umu").len(), 1);

    // undone: a preview first, never while Steam runs, then the old folder is back
    x.invoke_close();
    assert!(newest().can_undo);
    let fresh = state();
    u.invoke_ask_game(newest().id, "2".into());
    assert!(u.get_undone() == 0, "not this game's");
    u.invoke_undo_now();
    u.invoke_close();
    u.invoke_ask_game(newest().id, "1".into());
    assert!(u.get_folders() && u.get_undone() == 1 && u.get_left() == 0);
    STEAM_ON.store(true, Relaxed);
    u.invoke_undo_now();
    assert!(u.get_steam_ask());
    shared.invoke_keep_steam();
    STEAM_ON.store(false, Relaxed);
    assert!(state() == fresh);
    u.invoke_undo_now();
    assert!(u.get_done(), "{}", u.get_error());
    u.invoke_close();
    assert_eq!(read(&m.save(1)), "old 1");
    assert_eq!(
        (m.kept("1.before-umu").len(), m.kept("1.undone").len()),
        (0, 1)
    );
    assert!(g.get_history().iter().all(|r| !r.can_undo));
    // that one and the failed attempt
    assert!(
        g.get_summary().contains("2 safety copies"),
        "{}",
        g.get_summary()
    );
    // and fresh again for what follows
    x.invoke_ask(FixKind::Fresh);
    x.invoke_run_now();
    assert!(x.get_outcome() == FixOutcome::Done && !m.save(1).exists());

    // to the saves of this game only
    let r = app.global::<Restore>();
    r.invoke_use_path(m.root.join("bk").to_str().unwrap().into());
    let beta_ticked = r.get_games().iter().any(|g| g.name == "Beta" && g.ticked);
    assert!(beta_ticked, "ticked unless another game is asked for");
    x.invoke_restore_saves();
    assert!(app.get_page() == Page::Restore && !x.get_open());
    let ticked = || {
        let games = r.get_games();
        let names = games
            .iter()
            .filter(|g| g.ticked)
            .map(|g| g.name.to_string());
        names.collect::<Vec<_>>()
    };
    assert_eq!(ticked(), ["Alpha"]);

    // a run with two games, undone for one of them
    let beta = r.get_games().iter().position(|g| g.name == "Beta").unwrap();
    r.invoke_toggle(beta as i32);
    r.invoke_preview_now();
    r.invoke_restore_now();
    assert!(r.get_done(), "{}", r.get_error());
    assert_eq!(read(&m.save(1)), "backup 1");
    assert_eq!(read(&m.save(2)), "backup 2");
    g.invoke_open("2".into());
    assert!(g.get_knows_saves());
    g.invoke_open_folder();
    assert!(OPENED.lock().unwrap()[1].ends_with("Roaming/G2"));
    let run = g.get_history().iter().next().unwrap();
    assert!(run.can_undo && run.what.contains("1 save"), "{}", run.what);
    u.invoke_ask_game(run.id.clone(), "".into());
    assert!(!u.get_open());
    u.invoke_ask_game(run.id.clone(), "2".into());
    assert_eq!((u.get_undone(), u.get_items().row_count()), (1, 1));
    u.invoke_undo_now();
    assert!(u.get_done() && !u.get_folders());
    assert_eq!(read(&m.save(2)), "old 2");
    assert_eq!(read(&m.save(1)), "backup 1", "the other game stays");
    u.invoke_close();
    assert!(g.get_history().iter().all(|r| !r.can_undo));
    g.invoke_open("1".into());
    assert!(g.get_history().iter().next().unwrap().can_undo);

    // Windows-style file names: on already here, off for the other game
    x.invoke_ask(FixKind::FileNames);
    assert!(!x.get_can_run());
    x.invoke_run_now();
    assert!(x.get_outcome() == FixOutcome::None);
    x.invoke_close();
    g.invoke_open("2".into());
    assert!(g.get_file_names() == FileNamesState::Off);
    r.invoke_check();
    assert!(r.get_checked());
    let before = state();
    x.invoke_ask(FixKind::FileNames);
    assert!(x.get_can_run(), "{}", x.get_error());
    assert!(state() == before, "a preview changes nothing");
    x.invoke_run_now();
    assert!(x.get_outcome() == FixOutcome::Done, "{}", x.get_error());
    assert_eq!(read(&m.save(2)), "old 2");
    let pfx = fs::read_dir(m.compat(2).join("pfx")).unwrap().flatten();
    let kept = pfx.filter(|e| e.file_name().to_string_lossy().contains("no-casefold"));
    assert_eq!(kept.count(), 1);
    assert!(g.get_file_names() == FileNamesState::On);
    // the list of the Restore screen is from before
    assert!(!r.get_checked() && !r.get_done());
    // a newer save here stays unticked for its own game, too
    put(&m.save(1), "played");
    let f = fs::File::options().write(true).open(m.save(1)).unwrap();
    f.set_modified(SystemTime::now() + Duration::from_secs(9999))
        .unwrap();
    g.invoke_open("1".into());
    g.invoke_restore_saves();
    assert!(r.get_checked() && ticked().is_empty());
    // not in this backup
    fs::rename(m.root.join("bk/g2"), m.root.join("away")).unwrap();
    r.invoke_check();
    g.invoke_open("2".into());
    g.invoke_restore_saves();
    assert!(r.get_notice().contains("no saves for Beta") && ticked().is_empty());
}
