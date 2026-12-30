//! The Migrate Games screen from start to end, without a window, on mock data. One test only: it sets
//! environment variables, which count for the whole process.

use nisse_gui::{App, Migrate, Page, Restore, Shared};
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

/// Bigger games have bigger numbers; games 1 and 2 were played (2 more lately), the others never.
fn app_file(steamapps: &Path, id: u64, name: &str) {
    let size = 100 * id;
    let played = if id <= 2 {
        1_500_000_000 + id * 100_000_000
    } else {
        0
    };
    put(
        &steamapps.join(format!("appmanifest_{id}.acf")),
        &format!(
            r#""AppState" {{ "appid" "{id}" "name" "{name}" "installdir" "{name}" "StateFlags" "4" "SizeOnDisk" "{size}" "LastPlayed" "{played}" }}"#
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

/// The drives that aren't mounted yet, as shown.
fn unmounted(m: &Migrate) -> Vec<String> {
    let d = m.get_drives();
    d.iter()
        .filter(|d| !d.mounted)
        .map(|d| d.place.to_string())
        .collect()
}

/// Nisse's own mounted drives, as shown.
fn ours(m: &Migrate) -> Vec<String> {
    let d = m.get_drives();
    d.iter()
        .filter(|d| d.ours)
        .map(|d| d.path.to_string())
        .collect()
}

fn toggle(app: &App, name: &str) {
    let i = names(app).iter().position(|n| n == name).unwrap();
    app.global::<Migrate>().invoke_toggle(i as i32);
}

static CHOICE: OnceLock<PathBuf> = OnceLock::new();
static MOUNTED: Mutex<Vec<String>> = Mutex::new(Vec::new());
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
    // pictures: Beta's in Windows Steam's cache on the drive, Huge's only in Linux Steam's
    let picture = |p: PathBuf| {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        image::RgbImage::new(4, 6)
            .save_with_format(&p, image::ImageFormat::Png)
            .unwrap();
    };
    picture(win.join("Games/Steam/appcache/librarycache/2/library_600x900.jpg"));
    picture(steam.join("appcache/librarycache/5/header.jpg"));
    let huge = fs::File::create(wsa.join("common/Huge/huge.bin")).unwrap();
    // 15 TB, just under ext4's largest file; takes no real space
    huge.set_len(15 << 40).unwrap();
    // a backup, Proton and the tools to prepare games, for what comes after the migration
    let mut manifest = String::new();
    for (id, name) in [(1, "Alpha"), (3, "Here Already")] {
        manifest += &format!(
            "\"{name}\": {{files: {{\"<winAppData>/G{id}\": {{tags: [save]}}}}, steam: {{id: {id}}}}}\n"
        );
        put(
            &root.join(format!("bk/g{id}/mapping.yaml")),
            &format!(
                "name: \"{name}\"\ndrives: {{drive-C: \"C:\"}}\nbackups:\n  - name: \".\"\n    files: {{\"C:/Users/alex/AppData/Roaming/G{id}/s.sav\": {{}}}}\n"
            ),
        );
        let save = format!("bk/g{id}/drive-C/Users/alex/AppData/Roaming/G{id}/s.sav");
        put(&root.join(save), &format!("backup {id}"));
    }
    put(&root.join("home/.config/ludusavi/manifest.yaml"), &manifest);
    put(
        &steam.join("config/config.vdf"),
        r#""InstallConfigStore" { "Software" { "Valve" { "Steam" { "CompatToolMapping" { "0" { "name" "GE" } } } } } }"#,
    );
    // made-up app data: Alpha has a Linux version
    let appinfo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/appinfo_00.vdf");
    fs::create_dir_all(steam.join("appcache/appinfo")).unwrap();
    fs::copy(appinfo, steam.join("appcache/appinfo/appinfo_00.vdf")).unwrap();
    let tool = steam.join("compatibilitytools.d/GE");
    put(
        &tool.join("compatibilitytool.vdf"),
        r#""compatibilitytools" { "compat_tools" { "GE" { "install_path" "." } } }"#,
    );
    let script = |p: PathBuf, text: &str| {
        put(&p, text);
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    };
    script(tool.join("proton"), "#!/bin/sh\n");
    script(
        root.join("bin/umu-run"),
        "#!/bin/bash\nmkdir -p \"$WINEPREFIX/pfx/drive_c/users/steamuser\"; echo 11.0 > \"$WINEPREFIX/version\"\n",
    );
    script(root.join("bin/chattr"), "#!/bin/sh\nexit 1\n");
    script(
        root.join("bin/lsattr"),
        "#!/bin/sh\necho \"--------------e------- $2\"\n",
    );
    let path = format!(
        "{}:{}",
        root.join("bin").display(),
        std::env::var("PATH").unwrap()
    );
    // SAFETY: the only test of this process, and no other thread is running yet that reads them.
    unsafe {
        std::env::set_var("HOME", root.join("home"));
        std::env::set_var("STEAM_ROOT", &steam);
        std::env::set_var("PATH", path);
        std::env::remove_var("STEAM_EXTRA_COMPAT_TOOLS_PATHS");
        std::env::remove_var("XDG_CACHE_HOME");
        std::env::remove_var("XDG_STATE_HOME");
        std::env::remove_var("XDG_CONFIG_HOME");
    }
    fs::create_dir_all(root.join("home")).unwrap();
    // never the real system's drives
    nisse_gui::set_disks(
        || Ok(Vec::new()),
        |_| Err("nothing to mount".into()),
        |_| panic!("nothing was mounted"),
    );
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window))).unwrap();
    // never the real desktop
    nisse_gui::set_desktop_reduced_motion(|| false);
    let app = nisse_gui::create().unwrap();
    nisse_gui::load_now(&app);
    let m = app.global::<Migrate>();
    let r = app.global::<Restore>();
    r.invoke_use_path(root.join("bk").to_str().unwrap().into());
    assert!(r.get_checked(), "{}", r.get_error());
    assert!(
        r.get_games().iter().all(|g| g.name != "Alpha"),
        "not here yet"
    );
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
    assert!(!m.get_listed() && m.get_need().contains("Windows drive"));
    assert!(
        m.get_targets().iter().filter(|t| t.chosen).count() == 1,
        "a library is always chosen"
    );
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
    assert!(m.get_drive().is_empty() && !settings().unwrap().contains("windows_drive"));

    // drives that aren't mounted: listed with the others, mounted read-only on their own button
    CHOICE.set(win.clone()).unwrap();
    nisse_gui::set_disks(
        || Ok(vec![("/disk/a".into(), "Games".into(), 2_000_000_000)]),
        |object| {
            MOUNTED.lock().unwrap().push(object.into());
            Err("not authorized".into())
        },
        |_| panic!("nothing was mounted"),
    );
    assert!(unmounted(&m).is_empty());
    m.invoke_mount_disk(0);
    assert!(MOUNTED.lock().unwrap().is_empty(), "nothing found yet");
    m.invoke_find_disks();
    assert_eq!(unmounted(&m).len(), 1);
    assert!(unmounted(&m)[0].starts_with("Games"));
    m.invoke_mount_disk(5);
    assert!(MOUNTED.lock().unwrap().is_empty());
    m.invoke_mount_disk(0);
    assert_eq!(*MOUNTED.lock().unwrap(), ["/disk/a"]);
    assert!(m.get_error().contains("not authorized") && m.get_drive().is_empty());
    assert!(ours(&m).is_empty());
    untouched();
    nisse_gui::set_disks(
        || Err("no system bus".into()),
        |_| Err("x".into()),
        |_| panic!("nothing was mounted"),
    );
    m.invoke_find_disks();
    assert!(m.get_disks_note().contains("no system bus") && unmounted(&m).is_empty());
    nisse_gui::set_disks(
        || Ok(vec![("/disk/a".into(), "Games".into(), 1)]),
        |_| Ok(CHOICE.get().unwrap().clone()),
        |object| {
            MOUNTED.lock().unwrap().push(format!("off {object}"));
            Err("target is busy".into())
        },
    );
    m.invoke_find_disks();
    m.invoke_mount_disk(0);
    assert!(
        m.get_drive().ends_with("win") && m.get_error().is_empty(),
        "{}",
        m.get_error()
    );
    assert!(m.get_listed(), "read right away: {}", m.get_need());
    assert!(unmounted(&m).is_empty());
    assert_eq!(ours(&m), [win.to_str().unwrap()]);
    assert!(
        settings().unwrap().contains("mounted_by_nisse"),
        "remembered as Nisse's"
    );
    untouched();
    // the same one again: unmounted together, as they are one place
    m.invoke_find_disks();
    m.invoke_mount_disk(0);
    assert!(settings().unwrap().contains("windows_drive"));
    // unmounting: busy, then it works, and the drive is neither chosen nor remembered
    let place = win.to_str().unwrap();
    m.invoke_unmount_disk(place.into());
    assert!(m.get_error().contains("target is busy") && m.get_drive().ends_with("win"));
    nisse_gui::set_disks(
        || Ok(Vec::new()),
        |_| Err("x".into()),
        |object| {
            MOUNTED.lock().unwrap().push(format!("off {object}"));
            Ok(())
        },
    );
    assert_eq!(ours(&m).len(), 1, "still mounted");
    m.invoke_unmount_disk(place.into());
    assert!(m.get_drive().is_empty() && !m.get_listed() && ours(&m).is_empty());
    assert_eq!(MOUNTED.lock().unwrap().len(), 5, "both, twice");
    assert!(!settings().unwrap().contains("win\""), "not remembered");
    m.invoke_unmount_disk(place.into());
    assert_eq!(MOUNTED.lock().unwrap().len(), 5, "only once");

    // the drive: what can be copied, what is hidden
    nisse_gui::set_folder_chooser(|_, _| Ok(CHOICE.get().cloned()));
    m.invoke_select_drive();
    assert!(m.get_drive().ends_with("win"), "{}", m.get_error());
    assert!(m.get_listed(), "a library was chosen by itself");
    m.invoke_select_target(1);
    assert!(m.get_listed(), "{}", m.get_error());
    assert_eq!(names(&app), ["Alpha", "Beta", "Huge"]);
    assert_eq!((m.get_on_linux(), m.get_missing()), (1, 1));
    assert!(
        ticked(&app).is_empty(),
        "games are big: nothing is ticked at first"
    );
    assert!(settings().unwrap().contains("lib 2"));
    // listed: drive and library fold into one line each; Change shows them again
    assert!(!m.get_editing() && m.get_target_line().contains("lib 2"));
    m.set_editing(true);
    m.invoke_read_again();
    assert!(m.get_listed() && !m.get_editing());
    // select all and none: only games that can be copied
    m.invoke_select_all();
    assert_eq!(ticked(&app), ["Alpha", "Beta", "Huge"]);
    m.invoke_select_none();
    assert!(ticked(&app).is_empty());
    // the filter: only the games it shows are listed; select all/none act on those, hidden ticks stay
    let filter = |show: &str, search: &str| {
        m.set_show(show.into());
        m.set_search(search.into());
        m.invoke_refilter();
    };
    filter("all", " ALP ");
    assert_eq!(names(&app), ["Alpha"]);
    assert_eq!(m.get_total(), 3);
    m.invoke_select_all();
    filter("all", "u");
    assert_eq!(names(&app), ["Huge"]);
    assert_eq!((m.get_selected(), m.get_hidden_selected()), (1, 1));
    toggle(&app, "Huge");
    assert_eq!(
        ticked(&app),
        ["Huge"],
        "the row under the filter, not the first game"
    );
    m.invoke_select_none();
    assert!(ticked(&app).is_empty());
    assert_eq!(m.get_selected(), 1, "Alpha is still selected");
    filter("selected", "");
    assert_eq!(names(&app), ["Alpha"]);
    assert_eq!(m.get_hidden_selected(), 0);
    filter("attention", "");
    assert!(names(&app).is_empty() && m.get_attention() == 0);
    filter("all", "");
    assert_eq!(names(&app), ["Alpha", "Beta", "Huge"]);
    m.invoke_select_none();
    assert!(ticked(&app).is_empty());
    // Steam's pictures: from the drive, else from Linux Steam; grid tiles get them
    let covers: Vec<bool> = m.get_games().iter().map(|g| g.has_cover).collect();
    assert_eq!(covers, [false, true, true]);
    let shared = app.global::<nisse_gui::Shared>();
    assert_eq!(shared.invoke_tile_picture("2".into()).size().height, 6);
    assert_eq!(shared.invoke_tile_picture("1".into()).size().height, 0);
    // the grid ticks the same games as the list
    m.set_grid(true);
    toggle(&app, "Beta");
    assert_eq!(ticked(&app), ["Beta"]);
    toggle(&app, "Beta");
    m.set_grid(false);
    // sorting: by name either way, by size, by last played (never played last both ways)
    let sort = |how: i32| {
        m.set_sort(how);
        m.invoke_resort();
        names(&app)
    };
    assert_eq!(sort(1), ["Huge", "Beta", "Alpha"]);
    assert_eq!(sort(2), ["Huge", "Beta", "Alpha"]);
    assert_eq!(sort(3), ["Alpha", "Beta", "Huge"]);
    assert_eq!(sort(4), ["Beta", "Alpha", "Huge"]);
    let right: Vec<String> = m.get_games().iter().map(|g| g.right.to_string()).collect();
    assert!(
        right[0].starts_with("played 20") && right[2].starts_with("never played"),
        "{right:?}"
    );
    assert_eq!(sort(5), ["Alpha", "Beta", "Huge"]);
    toggle(&app, "Alpha");
    assert_eq!(
        sort(2),
        ["Huge", "Beta", "Alpha"],
        "ticked games aren't moved by a sort"
    );
    filter("all", "a");
    assert_eq!(names(&app), ["Beta", "Alpha"], "the filter keeps the order");
    filter("all", "");
    toggle(&app, "Alpha");
    assert_eq!(sort(0), ["Alpha", "Beta", "Huge"]);
    assert_eq!(m.get_games().iter().next().unwrap().right, "100B");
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

    // ticked games move to the top at Preview, not on the click itself
    toggle(&app, "Alpha");
    toggle(&app, "Huge");
    assert_eq!(names(&app), ["Alpha", "Beta", "Huge"]);
    m.invoke_preview_now();
    assert_eq!(names(&app), ["Beta", "Huge", "Alpha"]);
    toggle(&app, "Huge");
    toggle(&app, "Alpha");

    // Alpha has a Linux version: Proton (Steam's default, GE) is chosen for it, unless its switch says
    // Linux version; then the preview says what Steam downloads. Beta has none: no switch.
    m.invoke_preview_now();
    let preview = |name: &str| m.get_preview().iter().find(|r| r.name == name).unwrap();
    let alpha = preview("Alpha");
    assert!(alpha.can_switch && !alpha.linux_on, "{}", alpha.linux);
    assert!(alpha.linux.contains("with GE, so nothing is downloaded"));
    // Beta has nothing to choose: not in the sheet, its result is on its tile (and in its hover box)
    assert!(m.get_preview().iter().all(|r| r.name != "Beta"));
    let beta = m.get_games().iter().find(|g| g.name == "Beta").unwrap();
    assert!(
        beta.ribbon.contains("Will be copied") && beta.tip.contains("will be copied"),
        "{}",
        beta.ribbon
    );
    m.invoke_toggle_linux(1);
    let alpha = preview("Alpha");
    assert!(m.get_previewed() && alpha.can_switch && alpha.linux_on);
    assert!(alpha.linux.contains("at most 1.0M"), "{}", alpha.linux);
    m.invoke_toggle_linux(1);
    assert!(!preview("Alpha").linux_on);
    untouched();

    // Steam's app data can't be read: Alpha's Linux version isn't known, so there is a warning, no switch
    let (data, away) = (steam.join("appcache"), steam.join("appcache-away"));
    fs::rename(&data, &away).unwrap();
    m.invoke_preview_now();
    let alpha = preview("Alpha");
    assert!(!alpha.can_switch && alpha.linux.is_empty());
    assert!(
        alpha.note.contains("If it has a Linux version"),
        "{}",
        alpha.note
    );
    let tile = m.get_games().iter().find(|g| g.name == "Alpha").unwrap();
    assert!(tile.ribbon.starts_with('⚠'), "{}", tile.ribbon);
    fs::rename(&away, &data).unwrap();
    m.invoke_preview_now();
    assert!(preview("Alpha").can_switch);
    untouched();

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
    let config = fs::read_to_string(steam.join("config/config.vdf")).unwrap();
    assert!(
        config.contains("\"1\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"name\"\t\t\"GE\""),
        "{config}"
    );
    let kept = fs::read_dir(steam.join("config")).unwrap().flatten();
    assert_eq!(
        kept.filter(|e| e.file_name().to_string_lossy().contains(".before-nisse-"))
            .count(),
        1
    );
    assert_eq!(fs::read_to_string(&beta).unwrap(), "mine");
    assert!(!lib2.join("steamapps/appmanifest_2.acf").exists());
    assert_eq!(logs(), 1);
    let rows = m.get_result();
    let row = |name: &str| rows.iter().position(|r| r.name == name).unwrap();
    assert!(!rows.row_data(row("Beta")).unwrap().note.is_empty());
    let alpha = rows.row_data(row("Alpha")).unwrap();
    assert!(!alpha.can_switch && alpha.linux.contains("Steam runs it with GE"));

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

    // to the saves: a preview of the copied games only, prepared first; nothing is changed by it
    assert!(!r.get_checked(), "that list was from before");
    // umu-run is there: games without a Windows folder are prepared, always
    assert!(r.get_prepare(), "on by itself with umu-run");
    let now = here();
    app.global::<Shared>().set_busy(true);
    m.invoke_restore_saves();
    assert!(app.get_page() != Page::Restore);
    app.global::<Shared>().set_busy(false);
    m.invoke_restore_saves();
    assert!(app.get_page() == Page::Restore);
    assert!(r.get_previewed() && r.get_prepare(), "{}", r.get_error());
    let listed = r.get_games();
    let chosen = listed
        .iter()
        .filter(|g| g.ticked)
        .map(|g| g.name.to_string());
    assert_eq!(chosen.collect::<Vec<_>>(), ["Alpha"]);
    assert_eq!((r.get_preview().row_count(), r.get_preview_files()), (1, 1));
    assert!(here() == now && logs() == 1 && !r.get_done());
    assert!(r.get_notice().is_empty(), "{}", r.get_notice());
    // leaving the screen ends the visit
    r.invoke_left();
    m.invoke_restore_saves();
    assert!(r.get_prepare() && r.get_previewed());
    // another way there: nothing is previewed
    app.global::<nisse_gui::Game>().invoke_open("3".into());
    app.global::<nisse_gui::Game>().invoke_restore_saves();
    assert!(r.get_prepare() && !r.get_previewed());
    // pressing Restore is what does it
    m.invoke_restore_saves();
    r.invoke_restore_now();
    assert!(
        r.get_done() && r.get_result_failed() == 0,
        "{}",
        r.get_error()
    );
    let save = "steamapps/compatdata/1/pfx/drive_c/users/steamuser/AppData/Roaming/G1/s.sav";
    assert_eq!(fs::read_to_string(lib2.join(save)).unwrap(), "backup 1");
    assert!(!steam.join("steamapps/compatdata/3").exists());
    assert_eq!(logs(), 2);
    // a game that the backup doesn't have is named, also after the preview; and the user's own choice stays
    fs::rename(root.join("bk/g1"), root.join("away")).unwrap();
    m.invoke_restore_saves();
    assert!(r.get_notice().contains("no saves for Alpha") && !r.get_previewed());
    r.invoke_options_changed();
    assert!(r.get_prepare() && r.get_notice().is_empty());
    app.global::<nisse_gui::Game>().invoke_restore_saves();
    assert!(r.get_prepare());
    // not without a result
    m.invoke_again();
    app.set_page(Page::Home);
    m.invoke_restore_saves();
    assert!(app.get_page() == Page::Home);
    r.set_prepare(false);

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

    // closing: Nisse's drives are unmounted first; one in use keeps the window open and asks
    nisse_gui::set_disks(
        || Ok(vec![("/disk/b".into(), "Games".into(), 1)]),
        |_| Ok(CHOICE.get().unwrap().clone()),
        |_| Err("target is busy".into()),
    );
    m2.invoke_find_disks();
    m2.invoke_mount_disk(0);
    assert_eq!(ours(&m2).len(), 1);
    // (the test's two windows share one window adapter: the newer one gets the event)
    next.window()
        .dispatch_event_with_result(slint::platform::WindowEvent::CloseRequested)
        .unwrap();
    assert!(!nisse_gui::closed() && m2.get_exit_busy().ends_with("win"));
    m2.invoke_exit_try_again();
    assert!(
        !nisse_gui::closed() && !m2.get_exit_busy().is_empty(),
        "still in use"
    );
    // left mounted: no longer Nisse's, also not after the next start
    m2.invoke_exit_leave();
    assert!(nisse_gui::closed() && m2.get_exit_busy().is_empty());
    assert!(settings().unwrap().contains("\"mounted_by_nisse\": []"));
}
