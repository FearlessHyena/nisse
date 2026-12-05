//! umu-launcher: the tool that makes a game's Windows folder (prefix) without starting the game (see
//! `prefix`). The one installed on the system is used; without it, Nisse's own copy, downloaded from
//! umu-launcher's GitHub releases into ~/.local/share/nisse/umu: the official "zipapp" (one file of
//! Python code, so Python 3 must be installed), checked against the SHA-256 checksum GitHub lists for it.
//! Heroic Games Launcher does the same. umu-launcher is GPL-3.0.

use crate::msg::Msg;
use crate::util;
use anyhow::{Result, bail};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// umu-launcher's newest release, as GitHub's API describes it (JSON).
pub const LATEST: &str =
    "https://api.github.com/repos/Open-Wine-Components/umu-launcher/releases/latest";

/// Where Nisse keeps its own copy: $XDG_DATA_HOME/nisse/umu (a relative XDG_DATA_HOME is ignored, as the
/// XDG spec says).
pub fn own_dir() -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
        Some(p) if p.is_absolute() => p,
        _ => util::home()?.join(".local/share"),
    };
    Some(base.join("nisse/umu"))
}

/// Nisse's own umu-run, if it was downloaded.
pub fn own() -> Option<PathBuf> {
    own_dir()
        .map(|d| d.join("umu-run"))
        .filter(|p| util::is_executable(p))
}

/// The version of Nisse's own copy (its release name, e.g. "1.4.4").
pub fn own_version() -> Option<String> {
    let v = fs::read_to_string(own_dir()?.join("version")).ok()?;
    Some(v.trim().to_string()).filter(|v| !v.is_empty())
}

/// The umu-run to use: the system's (in PATH), else Nisse's own copy.
pub fn find() -> Option<PathBuf> {
    util::which("umu-run").or_else(own)
}

/// Whether the umu-run used is Nisse's own copy (none in PATH).
pub fn is_own() -> bool {
    util::which("umu-run").is_none() && own().is_some()
}

/// One release: its name and the zipapp's address and SHA-256 checksum (hex).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub sha256: String,
}

/// Reads GitHub's description of a release: the asset named `umu-launcher-*-zipapp.tar`, with a
/// "sha256:" digest. None if anything is missing.
pub fn release_from_json(text: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let version = v.get("tag_name")?.as_str()?.to_string();
    let asset = v.get("assets")?.as_array()?.iter().find(|a| {
        a.get("name")
            .and_then(|n| n.as_str())
            .is_some_and(|n| n.starts_with("umu-launcher-") && n.ends_with("-zipapp.tar"))
    })?;
    let url = asset.get("browser_download_url")?.as_str()?.to_string();
    let sha256 = asset
        .get("digest")?
        .as_str()?
        .strip_prefix("sha256:")?
        .to_ascii_lowercase();
    let hex = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    let safe = url.starts_with("https://github.com/");
    (hex && safe && !version.is_empty()).then_some(Release {
        version,
        url,
        sha256,
    })
}

/// Downloads `url` to `dst` with the real curl, over https only, for at most two minutes.
pub fn curl(url: &str, dst: &Path) -> bool {
    Command::new("curl")
        .args(["-fsSL", "--proto", "=https", "--max-time", "120", "-o"])
        .arg(dst)
        .arg(url)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// The newest release, asked of GitHub with `get` (normally `curl`).
pub fn latest(get: impl Fn(&str, &Path) -> bool) -> Result<Release> {
    let dir = own_dir().ok_or_else(|| anyhow::anyhow!(Msg::HomeNotSet))?;
    let parent = dir.parent().unwrap_or(&dir);
    if let Err(e) = fs::create_dir_all(parent) {
        bail!(Msg::UmuNotSaved {
            error: e.to_string()
        });
    }
    let file = parent.join(format!(".umu-release-{}.json", std::process::id()));
    let ok = get(LATEST, &file);
    let text = fs::read_to_string(&file).unwrap_or_default();
    let _ = fs::remove_file(&file);
    match release_from_json(&text) {
        Some(r) if ok => Ok(r),
        _ => bail!(Msg::UmuNotDownloaded),
    }
}

/// The SHA-256 checksum of a file (hex), with the system's sha256sum (coreutils).
fn sha256(p: &Path) -> Option<String> {
    let out = Command::new("sha256sum")
        .arg(p)
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let text = String::from_utf8(out.stdout).ok()?;
    Some(text.split_whitespace().next()?.to_ascii_lowercase())
}

/// The first file named umu-run in `dir` or below it (the tar's layout isn't documented).
fn find_in(dir: &Path) -> Option<PathBuf> {
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(&d).ok()?.flatten() {
            let p = e.path();
            let kind = e.file_type().ok()?;
            if kind.is_dir() {
                todo.push(p);
            } else if kind.is_file() && e.file_name() == "umu-run" {
                return Some(p);
            }
        }
    }
    None
}

/// Download `release` with `get` and make it Nisse's own copy. The old copy is replaced only once the new
/// one is complete and its checksum matches; nothing outside Nisse's own folder is touched.
pub fn download(release: &Release, get: impl Fn(&str, &Path) -> bool) -> Result<PathBuf> {
    if util::which("python3").is_none() {
        bail!(Msg::UmuNeedsPython);
    }
    let dir = own_dir().ok_or_else(|| anyhow::anyhow!(Msg::HomeNotSet))?;
    let part = util::with_suffix(&dir, &format!(".part-{}", std::process::id()));
    let result = unpack(release, &get, &part).and_then(|()| {
        let old = util::with_suffix(&dir, &format!(".old-{}", std::process::id()));
        let had = dir.exists();
        if had && let Err(e) = fs::rename(&dir, &old) {
            bail!(Msg::UmuNotSaved {
                error: e.to_string()
            });
        }
        if let Err(e) = fs::rename(&part, &dir) {
            if had {
                let _ = fs::rename(&old, &dir);
            }
            bail!(Msg::UmuNotSaved {
                error: e.to_string()
            });
        }
        // the replaced copy is Nisse's own download, not the user's data
        let _ = fs::remove_dir_all(&old);
        Ok(dir.join("umu-run"))
    });
    let _ = fs::remove_dir_all(&part);
    result
}

/// Download, check and unpack into `part`: umu-run and a file with the version.
fn unpack(release: &Release, get: &impl Fn(&str, &Path) -> bool, part: &Path) -> Result<()> {
    let _ = fs::remove_dir_all(part);
    let saved = |e: std::io::Error| Msg::UmuNotSaved {
        error: e.to_string(),
    };
    fs::create_dir_all(part.join("unpacked")).map_err(saved)?;
    let tar = part.join("umu.tar");
    if !get(&release.url, &tar) || fs::metadata(&tar).map_or(0, |m| m.len()) == 0 {
        bail!(Msg::UmuNotDownloaded);
    }
    if sha256(&tar).as_deref() != Some(release.sha256.as_str()) {
        bail!(Msg::UmuChecksumWrong);
    }
    let unpacked = Command::new("tar")
        .arg("-xf")
        .arg(&tar)
        .arg("-C")
        .arg(part.join("unpacked"))
        .arg("--no-same-owner")
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let run = unpacked.then(|| find_in(&part.join("unpacked"))).flatten();
    let Some(run) = run.filter(|p| fs::read(p).is_ok_and(|b| b.starts_with(b"#!"))) else {
        bail!(Msg::UmuNotInDownload);
    };
    let dst = part.join("umu-run");
    fs::rename(&run, &dst).map_err(saved)?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&dst, fs::Permissions::from_mode(0o755)).map_err(saved)?;
    fs::write(part.join("version"), format!("{}\n", release.version)).map_err(saved)?;
    let _ = fs::remove_file(&tar);
    let _ = fs::remove_dir_all(part.join("unpacked"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{"tag_name": "1.4.4", "assets": [
        {"name": "umu-launcher-1.4.4.fc44.x86_64.rpm", "browser_download_url": "https://github.com/x/a.rpm", "digest": "sha256:00"},
        {"name": "umu-launcher-1.4.4-zipapp.tar", "browser_download_url": "https://github.com/Open-Wine-Components/umu-launcher/releases/download/1.4.4/umu-launcher-1.4.4-zipapp.tar",
         "digest": "sha256:EB590691841F7FAD3FC3AD8FD5DB4CCB87849FE7948E62B28ECE7A4EE48CC851"}]}"#;

    #[test]
    fn release_is_read_from_githubs_answer() {
        let r = release_from_json(JSON).unwrap();
        assert_eq!(r.version, "1.4.4");
        assert!(r.url.ends_with("/1.4.4/umu-launcher-1.4.4-zipapp.tar"));
        assert_eq!(
            r.sha256,
            "eb590691841f7fad3fc3ad8fd5db4ccb87849fe7948e62b28ece7a4ee48cc851"
        );
        // no checksum, a short one, another host, or not JSON: not used
        assert!(release_from_json(&JSON.replace("sha256:EB", "md5:EB")).is_none());
        assert!(release_from_json(&JSON.replace("sha256:EB59", "sha256:")).is_none());
        assert!(
            release_from_json(
                &JSON.replace("https://github.com/Open", "https://evil.example/Open")
            )
            .is_none()
        );
        assert!(release_from_json("<html>").is_none());
    }
}
