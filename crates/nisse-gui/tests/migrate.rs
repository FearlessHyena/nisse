//! The Migrate Games screen from start to end, without a window, on mock data. One test only: it sets
//! environment variables, which count for the whole process.

use nisse_gui::{App, Migrate, Shared};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, Model};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};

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

fn app_file(steamapps: &Path, id: u64, name: &str) {
    put(
        &steamapps.join(format!("appmanifest_{id}.acf")),
        &format!(
            r#""AppState" {{ "appid" "{id}" "name" "{name}" "installdir" "{name}" "StateFlags" "4" "SizeOnDisk" "100" }}"#
        ),
    );
}

/// Every file below with its contents.
fn everything(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.insert(p.clone(), Vec::new());
            out.extend(everything(&p));
        } else {
            // the huge one is empty space; its size is enough
            let len = p.metadata().unwrap().len();
            let text = if len < 1_000_000 {
                fs::read(&p).unwrap()
            } else {
                len.to_string().into()
            };
            out.insert(p, text);
        }
    }
    out
}

fn ticked(app: &App) -> Vec<String> {
    let g = app.global::<Migrate>().get_games();
    g.iter()
        .filter(|g| g.ticked)
        .map(|g| g.name.to_string())
        .collect()
}

fn names(app: &App) -> Vec<String> {
    let g = app.global::<Migrate>().get_games();
    g.iter().map(|g| g.name.to_string()).collect()
}

fn toggle(app: &App, name: &str) {
    let i = names(app).iter().position(|n| n == name).unwrap();
    app.global::<Migrate>().invoke_toggle(i as i32);
}

static CHOICE: OnceLock<PathBuf> = OnceLock::new();
static LINKS: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[test]
fn whole_flow() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (steam, lib2, win) = (root.join("steam"), root.join("lib 2"), root.join("win"));
    put(
        &steam.join("steamapps/libraryfolders.vdf"),
        &format!(
            r#""libraryfolders" {{ "1" {{ "path" "{}" }} }}"#,
            lib2.display()
        ),
    );
    fs::create_dir_all(lib2.join("steamapps")).unwrap();
    app_file(&steam.join("steamapps"), 3, "Here Already");
    let wsa = win.join("Games/Steam/steamapps");
    for (id, name) in [
        (1, "Alpha"),
        (2, "Beta"),
        (3, "Here Already"),
        (4, "Gone"),
        (5, "Huge"),
    ] {
        app_file(&wsa, id, name);
        if id != 4 {
            put(&wsa.join(format!("common/{name}/data/{name}.bin")), name);
        }
    }
    let huge = fs::File::create(wsa.join("common/Huge/huge.bin")).unwrap();
    huge.set_len(1 << 45).unwrap(); // takes no real space
    // SAFETY: the only test of this process, and no other thread is running yet that reads them.
    unsafe {
        std::env::set_var("HOME", root.join("home"));
        std::env::set_var("STEAM_ROOT", &steam);
        std::env::remove_var("XDG_STATE_HOME");
        std::env::remove_var("XDG_CONFIG_HOME");
    }
    fs::create_dir_all(root.join("home")).unwrap();
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window))).unwrap();
    let app = nisse_gui::create().unwrap();
    nisse_gui::load_now(&app);
    let m = app.global::<Migrate>();
    let drive_before = everything(&win);
    let here = || (everything(&steam), everything(&lib2));
    let before = here();
    let logs = || fs::read_dir(root.join("home/.local/state/nisse/runs")).map_or(0, |d| d.count());
    let untouched = || {
        assert!(here() == before, "something was changed here");
        assert_eq!(logs(), 0);
    };
    let settings = || fs::read_to_string(root.join("home/.config/nisse/settings.json"));

    // nothing chosen, canceled, no dialog, wrong folder
    m.invoke_opened();
    assert_eq!(m.get_targets().row_count(), 2);
    assert!(!m.get_listed());
    m.invoke_preview_now();
    m.invoke_start_now();
    assert!(!m.get_previewed() && !m.get_done());
    nisse_gui::set_folder_chooser(|_, _| Ok(None));
    m.invoke_select_drive();
    assert!(m.get_drive().is_empty() && !m.get_choosing());
    nisse_gui::set_folder_chooser(|_, _| Err("no portal".into()));
    m.invoke_select_drive();
    assert!(m.get_error().contains("no portal"));
    m.invoke_use_drive(root.join("home").to_str().unwrap().into());
    assert!(
        m.get_error().contains("no Steam library"),
        "{}",
        m.get_error()
    );
    m.invoke_use_drive(steam.to_str().unwrap().into());
    assert!(m.get_error().contains("same place"));
    assert!(m.get_drive().is_empty() && settings().is_err());

    // the drive: what can be copied, what is hidden
    CHOICE.set(win.clone()).unwrap();
    nisse_gui::set_folder_chooser(|_, _| Ok(CHOICE.get().cloned()));
    m.invoke_select_drive();
    assert!(m.get_drive().ends_with("win"), "{}", m.get_error());
    assert!(!m.get_listed(), "where to is not chosen yet");
    m.invoke_select_target(1);
    assert!(m.get_listed(), "{}", m.get_error());
    assert_eq!(names(&app), ["Alpha", "Beta", "Huge"]);
    assert_eq!((m.get_on_linux(), m.get_missing()), (1, 1));
    assert!(
        ticked(&app).is_empty(),
        "games are big: nothing is ticked at first"
    );
    assert!(settings().unwrap().contains("lib 2"));
    untouched();

    // nothing ticked must never mean everything
    m.invoke_preview_now();
    m.invoke_start_now();
    assert!(!m.get_previewed() && !m.get_done());
    untouched();

    // not enough space
    toggle(&app, "Huge");
    m.invoke_preview_now();
    assert!(!m.get_previewed() && m.get_no_space().contains("free"));
    m.invoke_start_now();
    assert!(!m.get_done());
    untouched();
    toggle(&app, "Huge");
    assert!(m.get_no_space().is_empty());

    // start without a preview, and with one that no longer fits
    toggle(&app, "Alpha");
    m.invoke_start_now();
    assert!(!m.get_done());
    untouched();
    m.invoke_preview_now();
    assert!(m.get_previewed() && m.get_can_start());
    untouched();
    toggle(&app, "Beta");
    assert!(!m.get_previewed() && !m.get_hint().is_empty());
    m.invoke_start_now();
    assert!(!m.get_done());
    untouched();
    m.invoke_preview_now();
    m.invoke_select_target(0);
    assert!(!m.get_previewed(), "another library needs another preview");
    m.invoke_start_now();
    assert!(!m.get_done());
    untouched();
    m.invoke_select_target(1);
    assert_eq!(ticked(&app), ["Alpha", "Beta"], "ticks stay");

    // only one task at a time
    m.invoke_preview_now();
    app.global::<Shared>().set_busy(true);
    m.invoke_start_now();
    assert!(!m.get_done());
    untouched();
    app.global::<Shared>().set_busy(false);

    // a folder of that name is here with other contents: that game fails, the other is copied
    let beta = lib2.join("steamapps/common/Beta/mine.txt");
    put(&beta, "mine");
    m.invoke_start_now();
    assert!(m.get_done(), "{}", m.get_error());
    assert_eq!((m.get_result_copied(), m.get_result_failed()), (1, 1));
    let common = lib2.join("steamapps/common");
    assert_eq!(
        fs::read_to_string(common.join("Alpha/data/Alpha.bin")).unwrap(),
        "Alpha"
    );
    assert!(lib2.join("steamapps/appmanifest_1.acf").is_file());
    assert_eq!(fs::read_to_string(&beta).unwrap(), "mine");
    assert!(!lib2.join("steamapps/appmanifest_2.acf").exists());
    assert_eq!(logs(), 1);
    let rows = m.get_result();
    let row = |name: &str| rows.iter().position(|r| r.name == name).unwrap();
    assert!(!rows.row_data(row("Beta")).unwrap().note.is_empty());

    // Verify opens the right game, and only copied ones
    nisse_gui::set_link_opener(|l| {
        LINKS.lock().unwrap().push(l.to_string());
        Ok(())
    });
    m.invoke_verify(row("Beta") as i32);
    m.invoke_verify(99);
    m.invoke_verify(-1);
    assert!(LINKS.lock().unwrap().is_empty());
    m.invoke_verify(row("Alpha") as i32);
    assert_eq!(*LINKS.lock().unwrap(), ["steam://validate/1"]);
    nisse_gui::set_link_opener(|_| Err("no xdg-open".into()));
    m.invoke_verify(row("Alpha") as i32);
    assert!(m.get_error().contains("Verify integrity"));

    // pressing Start again repeats nothing
    m.invoke_start_now();
    assert_eq!(logs(), 1);

    // afterwards the drive is read anew; the failed game is still ticked
    m.invoke_again();
    assert!(m.get_listed() && !m.get_done());
    assert_eq!(
        (names(&app), m.get_on_linux()),
        (vec!["Beta".to_string(), "Huge".into()], 2)
    );
    assert_eq!(ticked(&app), ["Beta"]);

    // a new window remembers drive and library
    let next = nisse_gui::create().unwrap();
    nisse_gui::load_now(&next);
    let m2 = next.global::<Migrate>();
    m2.invoke_opened();
    assert!(m2.get_listed() && m2.get_drive().ends_with("win"));
    assert!(m2.get_targets().row_data(1).unwrap().chosen);
    assert!(ticked(&next).is_empty());

    assert!(
        everything(&win) == drive_before,
        "the Windows drive was changed"
    );
}
