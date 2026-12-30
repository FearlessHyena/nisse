//! Restoring saves of a game never started here, without umu-launcher installed: Nisse asks, and can go on
//! without the game or download its own copy (a mock download). One test only: it sets environment
//! variables, which count for the whole process.

use nisse_gui::{App, Data, Restore, Shared};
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

fn status(app: &App) -> String {
    let g = app.global::<Restore>().get_games();
    g.iter()
        .find(|g| g.name == "Never Started")
        .unwrap()
        .status
        .to_string()
}

fn program(p: &Path) {
    put(p, "#!/bin/sh\nexit 0\n");
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A "download" that puts a umu-run where Nisse keeps its own copy.
fn mock_download() -> Result<String, String> {
    let dir = nisse_core::umu::own_dir().unwrap();
    program(&dir.join("umu-run"));
    put(&dir.join("version"), "9.9\n");
    Ok("9.9".into())
}

#[test]
fn asked_skipped_and_downloaded() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let sa = root.join("steam/steamapps");
    put(&sa.join("libraryfolders.vdf"), "");
    put(
        &sa.join("appmanifest_7.acf"),
        r#""AppState" { "appid" "7" "name" "Never Started" "installdir" "G7" }"#,
    );
    put(
        &root.join("home/.config/ludusavi/manifest.yaml"),
        "\"Never Started\": {files: {\"<winAppData>/G7\": {tags: [save]}}, steam: {id: 7}}\n",
    );
    put(
        &root.join("bk/g7/mapping.yaml"),
        "name: \"Never Started\"\ndrives: {drive-C: \"C:\"}\nbackups:\n  - name: \".\"\n    files: {\"C:/Users/alex/AppData/Roaming/G7/s.sav\": {}}\n",
    );
    put(
        &root.join("bk/g7/drive-C/Users/alex/AppData/Roaming/G7/s.sav"),
        "backup",
    );
    // a Proton to prepare the game with (not every PC has one installed system-wide)
    program(&root.join("steam/compatibilitytools.d/GE-Proton10-1/proton"));
    // the system's PATH without any umu-run in it (this PC may have one)
    let path = std::env::var_os("PATH").unwrap();
    let path = std::env::split_paths(&path).filter(|d| !d.join("umu-run").exists());
    let path = std::env::join_paths(path).unwrap();
    // SAFETY: the only test of this process, and no other thread is running yet that reads them.
    unsafe {
        std::env::set_var("HOME", root.join("home"));
        std::env::set_var("STEAM_ROOT", root.join("steam"));
        std::env::set_var("PATH", path);
        for v in [
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
        ] {
            std::env::remove_var(v);
        }
    }
    assert!(nisse_core::umu::find().is_none());
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window))).unwrap();
    nisse_gui::set_desktop_reduced_motion(|| false);
    nisse_gui::set_umu_downloader(|| Err("offline".into()));
    let app = nisse_gui::create().unwrap();
    nisse_gui::load_now(&app);
    let (r, shared) = (app.global::<Restore>(), app.global::<Shared>());
    let umu_row = || {
        let h = app.global::<Data>().get_helpers();
        h.iter().find(|h| h.name == "umu-launcher").unwrap()
    };
    assert_eq!(umu_row().action, "Download");
    assert!(umu_row().install.contains("Nisse can download it"));

    r.invoke_use_path(root.join("bk").to_str().unwrap().into());
    assert!(r.get_checked(), "{}", r.get_error());
    assert!(!r.get_prepare());
    assert_eq!(status(&app), "no Windows folder yet");
    r.invoke_toggle(0);
    // Preview asks first
    r.invoke_preview_now();
    assert_eq!(shared.get_umu_ask(), 1);
    assert!(!r.get_previewed());
    // leave it out: the preview, with the game left out and why
    shared.invoke_skip_umu();
    assert_eq!(shared.get_umu_ask(), 0);
    assert!(r.get_previewed(), "{}", r.get_error());
    let p = r.get_preview();
    assert!(
        p.iter().any(|i| i.note.contains("left out")),
        "{:?}",
        p.iter().collect::<Vec<_>>()
    );
    // asked again on the next visit; a download that fails says so and keeps the question
    r.invoke_left();
    r.invoke_preview_now();
    assert_eq!(shared.get_umu_ask(), 1);
    shared.invoke_get_umu();
    assert!(shared.get_umu_error().contains("offline") && shared.get_umu_ask() == 1);
    assert!(!shared.get_busy() && !shared.get_umu_getting());
    // one that works: the question is answered, the game will be prepared
    nisse_gui::set_umu_downloader(mock_download);
    shared.invoke_get_umu();
    assert_eq!(shared.get_umu_ask(), 0);
    assert!(shared.get_umu_error().is_empty());
    assert!(r.get_prepare() && nisse_core::umu::is_own());
    assert_eq!(status(&app), "not started yet");
    r.invoke_preview_now();
    assert!(
        r.get_previewed() && shared.get_umu_ask() == 0,
        "{}",
        r.get_error()
    );
    // Settings shows Nisse's own copy, to be updated
    assert_eq!(umu_row().status, "Nisse's copy 9.9");
    assert_eq!(umu_row().action, "Update");
    // nothing was changed by any of it
    assert!(!root.join("steam/steamapps/compatdata/7").exists());
}
