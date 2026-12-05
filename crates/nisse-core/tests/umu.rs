//! Nisse's own copy of umu-launcher: downloaded, checked and replaced only when complete. Its own process,
//! as it changes the environment (XDG_DATA_HOME).

use nisse_core::msg::Msg;
use nisse_core::umu::*;
use nisse_core::util;
use std::fs;
use std::path::Path;
use std::process::Command;

const JSON: &str = r#"{"tag_name": "1.4.4", "assets": [{"name": "umu-launcher-1.4.4-zipapp.tar",
    "browser_download_url": "https://github.com/Open-Wine-Components/umu-launcher/releases/download/1.4.4/umu-launcher-1.4.4-zipapp.tar",
    "digest": "sha256:eb590691841f7fad3fc3ad8fd5db4ccb87849fe7948e62b28ece7a4ee48cc851"}]}"#;

fn sha256(p: &Path) -> String {
    let out = Command::new("sha256sum").arg(p).output().unwrap();
    String::from_utf8(out.stdout)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .into()
}

#[test]
fn download_checks_and_replaces_only_when_complete() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src/umu");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("umu-run"), "#!/usr/bin/env python3\nprint('hi')\n").unwrap();
    let tar = tmp.path().join("umu.tar");
    let made = Command::new("tar")
        .arg("-cf")
        .arg(&tar)
        .arg("-C")
        .arg(tmp.path().join("src"))
        .arg("umu")
        .status()
        .unwrap();
    assert!(made.success());
    let good = Release {
        version: "1.4.4".into(),
        url: "https://github.com/u.tar".into(),
        sha256: sha256(&tar),
    };
    // SAFETY: the only test of this process, and no other thread is running yet.
    unsafe { std::env::set_var("XDG_DATA_HOME", tmp.path().join("data")) };
    let dir = own_dir().unwrap();
    assert_eq!(dir, tmp.path().join("data/nisse/umu"));
    let copy = |url: &str, dst: &Path| url == good.url && fs::copy(&tar, dst).is_ok();
    if util::which("python3").is_none() {
        assert!(download(&good, copy).is_err());
        return;
    }
    // a wrong checksum, a failed download: nothing there
    let bad = Release {
        sha256: "0".repeat(64),
        ..good.clone()
    };
    let e = download(&bad, copy).unwrap_err();
    assert_eq!(e.downcast_ref::<Msg>(), Some(&Msg::UmuChecksumWrong));
    let offline = |_: &str, _: &Path| false;
    let e = download(&good, offline).unwrap_err();
    assert_eq!(e.downcast_ref::<Msg>(), Some(&Msg::UmuNotDownloaded));
    assert!(!dir.exists() && own().is_none());
    // the real thing
    let run = download(&good, copy).unwrap();
    assert_eq!(run, dir.join("umu-run"));
    assert!(util::is_executable(&run) && own() == Some(run.clone()));
    assert_eq!(own_version().as_deref(), Some("1.4.4"));
    // an update that fails keeps the copy there; one that works replaces it
    assert!(download(&bad, copy).is_err());
    assert_eq!(own_version().as_deref(), Some("1.4.4"));
    let newer = Release {
        version: "1.5.0".into(),
        ..good.clone()
    };
    download(&newer, copy).unwrap();
    assert_eq!(own_version().as_deref(), Some("1.5.0"));
    let left: Vec<_> = fs::read_dir(dir.parent().unwrap())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left, ["umu"], "no .part or .old folders left");
    // GitHub's answer: read, and the temporary file is gone
    let answer = |_: &str, dst: &Path| fs::write(dst, JSON).is_ok();
    assert_eq!(latest(answer).unwrap().version, "1.4.4");
    assert!(latest(offline).is_err());
    let left: Vec<_> = fs::read_dir(dir.parent().unwrap())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left, ["umu"]);
}
