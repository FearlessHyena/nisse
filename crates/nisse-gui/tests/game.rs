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
                &format!(r#""AppState" {{ "appid" "{id}" "name" "{name}" "installdir" "G{id}" }}"#),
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

    // the details
    g.invoke_open("1".into());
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
    // none is chosen
    m.proton("");
    x.invoke_ask(FixKind::Fresh);
    assert!(!x.get_can_run() && x.get_error().contains("which Proton"));
    x.invoke_run_now();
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
    assert!(x.get_error().contains("game seems"));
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
