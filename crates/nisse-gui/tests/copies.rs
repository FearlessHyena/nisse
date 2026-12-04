//! The Safety copies screen, without a window, on mock data and with a Trash in a temporary home. One
//! test only: it sets environment variables, which count for the whole process.

use nisse_gui::{App, Copies, CopyItem, Data, Game, Page};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, Model};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;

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

/// Every file below with its contents.
fn everything(dir: &Path) -> BTreeMap<PathBuf, String> {
    let mut out = BTreeMap::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.insert(p.clone(), String::new());
            out.extend(everything(&p));
        } else {
            let text = read(&p);
            out.insert(p, text);
        }
    }
    out
}

const T: &str = "20260101-120000";
static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn items(app: &App) -> Vec<CopyItem> {
    app.global::<Copies>().get_items().iter().collect()
}

/// Line of the copy whose game and reason contain this.
fn line(app: &App, game: &str, what: &str) -> i32 {
    let all = items(app);
    let i = all
        .iter()
        .position(|c| c.game.contains(game) && c.what.contains(what));
    i.unwrap_or_else(|| panic!("no {game} / {what} in {all:?}")) as i32
}

#[test]
fn whole_flow() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    // SAFETY: the only test of this process, and no other thread is running yet that reads them.
    unsafe {
        std::env::set_var("HOME", root.join("home"));
        std::env::set_var("STEAM_ROOT", root.join("steam"));
        for v in [
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
        ] {
            std::env::remove_var(v);
        }
    }
    let sa = root.join("steam/steamapps");
    let cd = sa.join("compatdata");
    put(&sa.join("libraryfolders.vdf"), "");
    for (id, name, played) in [
        (1, "Alpha", "4000000000"),
        (2, "Beta", "1000000000"),
        (3, "Gamma", "0"),
    ] {
        put(
            &sa.join(format!("appmanifest_{id}.acf")),
            &format!(
                r#""AppState" {{ "appid" "{id}" "name" "{name}" "installdir" "G{id}" "LastPlayed" "{played}" }}"#
            ),
        );
    }
    let alpha = cd.join(format!("1.before-umu-{T}"));
    let beta = cd.join(format!("2/pfx/drive_c.no-casefold-{T}"));
    let gamma = cd.join(format!("3.before-umu-{T}")); // nothing in its place
    let removed = cd.join(format!("99.failed-umu-{T}"));
    put(&cd.join("1/pfx/drive_c/now"), "now");
    put(&cd.join("2/pfx/drive_c/now"), "now");
    for (p, text) in [
        (&alpha, "alpha"),
        (&beta, "beta"),
        (&gamma, "gamma"),
        (&removed, "removed"),
    ] {
        put(&p.join("pfx/drive_c/x ü%"), text);
    }
    let save = cd.join("1/pfx/drive_c/s.sav");
    let old = cd.join("1/pfx/drive_c/s.sav.before-ludusavi");
    put(&save, "new");
    put(&old, "old");
    let log = root.join("home/.local/state/nisse/runs/20260102-120000-restore.jsonl");
    put(
        &log,
        &format!(
            "{{\"version\":1,\"nisse\":\"0\",\"command\":\"restore\",\"started\":\"2026-01-02T12:00:00+00:00\"}}\n{{\"change\":\"save_copied\",\"game\":\"Alpha\",\"appid\":1,\"file\":{file:?},\"kept\":{old:?},\"sha1\":null}}\n{{\"change\":\"save_copied\",\"game\":\"Alpha\",\"appid\":1,\"file\":{file:?},\"kept\":{file:?},\"sha1\":null}}\n",
            file = save.to_str().unwrap(),
            old = old.to_str().unwrap(),
        ),
    );
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window))).unwrap();
    // never the real desktop
    nisse_gui::set_desktop_reduced_motion(|| false);
    let app = nisse_gui::create().unwrap();
    nisse_gui::set_link_opener(|l| {
        OPENED.lock().unwrap().push(l.into());
        Ok(())
    });
    nisse_gui::load_now(&app);
    let g = app.global::<Copies>();
    assert_eq!(app.global::<Data>().get_safety_copies(), 5);
    let before = everything(&root);
    let same = |what: &str| assert!(everything(&root) == before, "{what}: something changed");

    // nothing loaded yet
    g.invoke_toggle(0);
    g.invoke_ask();
    g.invoke_clean_up();
    assert!(!g.get_asking());
    // the list: nothing is ticked, copies of removed games are hidden
    app.set_page(Page::Copies);
    g.invoke_opened();
    assert_eq!(g.get_total(), 5);
    assert_eq!((g.get_hidden(), g.get_selected()), (1, 0));
    assert_eq!(items(&app).len(), 4);
    let note = |game: &str, what: &str| items(&app)[line(&app, game, what) as usize].note.clone();
    assert!(note("Alpha", "started fresh").contains("started since then"));
    assert!(note("Beta", "Windows-style").contains("not started since"));
    assert!(
        note("Alpha", "Older save, replaced by a restore")
            .contains("started since then · needed by Undo")
    );
    assert!(note("Gamma", "started fresh").contains("only copy"));
    g.invoke_open_folder(line(&app, "Alpha", "Older save, replaced by a restore"));
    assert!(OPENED.lock().unwrap()[0].ends_with("compatdata/1/pfx/drive_c"));
    g.invoke_ask();
    assert!(!g.get_asking());
    same("looking");

    // the only copy can't be ticked or pinned
    g.invoke_toggle(line(&app, "Gamma", "fresh"));
    g.invoke_keep(line(&app, "Gamma", "fresh"));
    assert_eq!(g.get_selected(), 0);
    same("only copy");
    // ticked, asked, never mind
    let toggle = |game: &str, what: &str| g.invoke_toggle(line(&app, game, what));
    toggle("Alpha", "fresh");
    toggle("Beta", "Windows-style");
    toggle("Alpha", "Older save, replaced by a restore");
    assert_eq!(g.get_selected(), 3);
    g.invoke_clean_up();
    g.invoke_ask();
    assert!(g.get_asking() && g.get_asked_for_undo() == 1);
    assert_eq!(g.get_asked_lines().row_count(), 3);
    g.invoke_never_mind();
    g.invoke_clean_up();
    same("never mind");
    // the question is forgotten when the selection changes
    g.invoke_ask();
    toggle("Alpha", "Older save, replaced by a restore");
    assert!(!g.get_asking());
    g.set_asking(true); // behind the screen's back
    g.invoke_clean_up();
    assert!(g.get_error().contains("changed"));
    same("changed");
    // hidden ones are never moved, even if ticked before
    g.set_show_all(true);
    g.invoke_show_all_changed();
    toggle("99", "failed or stopped");
    assert_eq!(g.get_selected(), 3);
    g.set_show_all(false);
    g.invoke_show_all_changed();
    assert_eq!(g.get_selected(), 2);

    g.invoke_ask();
    g.set_show_all(true); // behind the screen's back, with a hidden one ticked
    g.invoke_clean_up();
    assert!(g.get_error().contains("changed"));
    g.set_show_all(false);
    same("hidden");

    // pinned: unticked, remembered, and can't be ticked
    g.invoke_keep(line(&app, "Beta", "Windows-style"));
    assert_eq!(g.get_selected(), 1);
    toggle("Beta", "Windows-style");
    assert_eq!(g.get_selected(), 1);
    assert!(note("Beta", "Windows-style").contains("Never cleaned up"));
    let settings = read(&root.join("home/.config/nisse/settings.json"));
    assert!(settings.contains("drive_c.no-casefold"));
    // what counts is what was saved
    let file = root.join("home/.config/nisse/settings.json");
    let is_kept = || {
        g.invoke_opened();
        items(&app)[line(&app, "Beta", "Windows-style") as usize].kept
    };
    fs::rename(&file, root.join("aside")).unwrap();
    assert!(!is_kept());
    fs::rename(root.join("aside"), &file).unwrap();
    assert!(is_kept());
    g.invoke_opened();

    // to the Trash, with a note of where it was; one with that name is there already
    let trash = root.join("home/.local/share/Trash");
    put(
        &trash.join("files").join(format!("1.before-umu-{T}")),
        "other",
    );
    toggle("Alpha", "Older save, replaced by a restore");
    toggle("Alpha", "fresh"); // ticked again below
    for (game, what) in [
        ("Alpha", "fresh"),
        ("Alpha", "Older save, replaced by a restore"),
    ] {
        let i = line(&app, game, what);
        if !items(&app)[i as usize].ticked {
            g.invoke_toggle(i);
        }
    }
    assert_eq!(g.get_selected(), 2);
    g.invoke_ask();
    g.invoke_clean_up();
    assert!(g.get_error().is_empty(), "{}", g.get_error());
    assert!(g.get_done().contains("2 copies"), "{}", g.get_done());
    assert!(!alpha.exists() && !old.exists());
    assert_eq!(read(&save), "new");
    assert_eq!(read(&cd.join("1/pfx/drive_c/now")), "now");
    assert_eq!(
        read(&trash.join("files").join(format!("1.before-umu-{T}"))),
        "other"
    );
    let moved = trash.join("files").join(format!("1.before-umu-{T}.2"));
    assert_eq!(read(&moved.join("pfx/drive_c/x ü%")), "alpha");
    let info = read(
        &trash
            .join("info")
            .join(format!("1.before-umu-{T}.2.trashinfo")),
    );
    let lines: Vec<&str> = info.lines().collect();
    assert_eq!(lines[0], "[Trash Info]");
    assert_eq!(lines[1], format!("Path={}", alpha.display()));
    assert!(lines[2].starts_with("DeletionDate=2") && lines[2].len() == "DeletionDate=".len() + 19);
    assert_eq!(read(&trash.join("files/s.sav.before-ludusavi")), "old");
    for p in [&beta, &gamma, &removed] {
        assert!(p.exists(), "{}", p.display());
    }
    assert_eq!((g.get_total(), g.get_selected()), (3, 0));
    assert_eq!(app.global::<Data>().get_safety_copies(), 3);
    app.global::<Game>().invoke_open("1".into());
    let newest = app.global::<Game>().get_history().iter().next().unwrap();
    assert!(
        newest.what.contains("2 safety") && !newest.can_undo,
        "{}",
        newest.what
    );

    // one that is gone meanwhile, and one that became the only copy
    g.invoke_keep(line(&app, "Beta", "Windows-style"));
    toggle("Beta", "Windows-style");
    g.invoke_ask();
    fs::rename(cd.join("2/pfx/drive_c"), root.join("gone")).unwrap();
    g.invoke_clean_up();
    assert!(g.get_error().contains("only copy"), "{}", g.get_error());
    assert!(beta.exists());
    fs::rename(root.join("gone"), cd.join("2/pfx/drive_c")).unwrap();
    g.invoke_opened();
    let i = line(&app, "Beta", "Windows-style");
    if !items(&app)[i as usize].ticked {
        g.invoke_toggle(i);
    }
    g.invoke_ask();
    fs::rename(&beta, root.join("gone")).unwrap();
    g.invoke_clean_up();
    assert!(g.get_error().contains("safety copy"), "{}", g.get_error());
    fs::rename(root.join("gone"), &beta).unwrap();

    // the Trash can't be used: it stays where it is, and no note is left behind
    let notes = || fs::read_dir(trash.join("info")).unwrap().count();
    let had = notes();
    fs::rename(trash.join("files"), trash.join("real")).unwrap();
    std::os::unix::fs::symlink(trash.join("real"), trash.join("files")).unwrap();
    g.invoke_opened();
    let i = line(&app, "Beta", "Windows-style");
    if !items(&app)[i as usize].ticked {
        g.invoke_toggle(i);
    }
    g.invoke_ask();
    g.invoke_clean_up();
    assert!(
        g.get_error().contains("Trash can't be used"),
        "{}",
        g.get_error()
    );
    assert!(beta.exists() && notes() == had);
    fs::remove_file(trash.join("files")).unwrap();
    fs::rename(trash.join("real"), trash.join("files")).unwrap();
    // the folder can't be changed: the same
    use std::os::unix::fs::PermissionsExt;
    let pfx = cd.join("2/pfx");
    fs::set_permissions(&pfx, fs::Permissions::from_mode(0o555)).unwrap();
    g.invoke_ask();
    g.invoke_clean_up();
    fs::set_permissions(&pfx, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        g.get_error().contains("it is where it was"),
        "{}",
        g.get_error()
    );
    assert!(beta.exists() && notes() == had);
}
