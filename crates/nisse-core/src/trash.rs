//! Move a file or folder to the desktop's Trash (<https://specifications.freedesktop.org/trash/1.0>).
//!
//! Only by renaming on the same drive: nothing is copied, deleted or overwritten. If that isn't possible,
//! nothing happens.

use crate::msg::Msg;
use crate::util;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

/// A Trash folder, and what paths noted in it are relative to (None: they are absolute).
struct Trash {
    dir: PathBuf,
    top: Option<PathBuf>,
}

fn failed(e: impl ToString) -> Msg {
    Msg::TrashFailed {
        error: e.to_string(),
    }
}

fn device(p: &Path) -> Result<u64, Msg> {
    p.symlink_metadata().map(|m| m.dev()).map_err(failed)
}

/// $XDG_DATA_HOME/Trash; a relative XDG_DATA_HOME is ignored, as the XDG spec says.
fn home_trash() -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
        Some(p) if p.is_absolute() => p,
        _ => util::home()?.join(".local/share"),
    };
    Some(base.join("Trash"))
}

fn user() -> u32 {
    // SAFETY: getuid has no preconditions and cannot fail.
    unsafe { libc::getuid() }
}

/// A real folder of this user; made if it isn't there.
fn own_folder(p: &Path, parents: bool) -> Result<(), Msg> {
    if p.symlink_metadata().is_err() {
        let mut b = fs::DirBuilder::new();
        b.recursive(parents).mode(0o700).create(p).map_err(failed)?;
    }
    let m = p.symlink_metadata().map_err(failed)?;
    if m.is_dir() && m.uid() == user() {
        Ok(())
    } else {
        Err(Msg::TrashNotUsable { folder: p.into() })
    }
}

/// The top folder of the drive (mount) that has `dir` on it.
fn top_of(dir: &Path) -> Result<PathBuf, Msg> {
    let here = device(dir)?;
    let mut top = dir;
    while let Some(up) = top.parent() {
        if device(up)? != here {
            break;
        }
        top = up;
    }
    Ok(top.to_path_buf())
}

/// The Trash for things in `parent`, on the same drive.
fn trash_for(parent: &Path) -> Result<Trash, Msg> {
    let here = device(parent)?;
    if let Some(home) = home_trash() {
        // It may not be there yet: then its nearest folder that is counts.
        let there = home.ancestors().find_map(|p| fs::metadata(p).ok());
        if there.is_some_and(|m| m.dev() == here) {
            // The home Trash itself may be a link.
            if fs::metadata(&home).is_err() {
                own_folder(&home, true)?;
            }
            let dir = fs::canonicalize(&home).map_err(failed)?;
            own_folder(&dir, false)?;
            if device(&dir)? == here {
                return Ok(Trash { dir, top: None });
            }
        }
    }
    on_drive(top_of(parent)?)
}

/// `.Trash/<user>` at the top of a drive if an administrator made a proper .Trash, else `.Trash-<user>`.
fn on_drive(top: PathBuf) -> Result<Trash, Msg> {
    let shared = top.join(".Trash");
    let proper = shared
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && m.permissions().mode() & 0o1000 != 0);
    if proper {
        let dir = shared.join(user().to_string());
        if own_folder(&dir, false).is_ok() {
            return Ok(Trash {
                dir,
                top: Some(top),
            });
        }
    }
    let dir = top.join(format!(".Trash-{}", user()));
    own_folder(&dir, false)?;
    Ok(Trash {
        dir,
        top: Some(top),
    })
}

/// As in URLs; "/" stays.
fn escaped(p: &Path) -> String {
    let mut out = String::new();
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Names to try in the Trash.
fn name(p: &Path, n: u32) -> Option<OsString> {
    const ROOM: &str = ".9999.trashinfo";
    // shortened if it is very long
    let short = util::with_suffix_short(Path::new(p.file_name()?), ROOM);
    let bytes = short.as_os_str().as_bytes();
    let base = &bytes[..bytes.len() - ROOM.len()];
    let mut out = std::ffi::OsStr::from_bytes(base).to_os_string();
    if n > 1 {
        out.push(format!(".{n}"));
    }
    Some(out)
}

/// Returns where it is now.
pub(crate) fn put(path: &Path) -> Result<PathBuf, Msg> {
    let plain = path.is_absolute() && path.components().all(|c| c != Component::ParentDir);
    let (Some(parent), true) = (path.parent(), plain) else {
        return Err(Msg::TrashNotUsable {
            folder: path.into(),
        });
    };
    // The place it is really in; links on the way would make the noted path wrong.
    let parent = fs::canonicalize(parent).map_err(failed)?;
    let path = parent.join(path.file_name().ok_or(Msg::TrashNotUsable {
        folder: path.into(),
    })?);
    if device(&path)? != device(&parent)? {
        return Err(Msg::TrashOtherDrive);
    }
    let trash = trash_for(&parent)?;
    // not the Trash itself, or something with it inside
    if trash.dir.starts_with(&path) || path.starts_with(&trash.dir) {
        return Err(Msg::TrashNotUsable {
            folder: path.as_path().into(),
        });
    }
    let (info, files) = (trash.dir.join("info"), trash.dir.join("files"));
    own_folder(&info, false)?;
    own_folder(&files, false)?;
    let noted = match &trash.top {
        None => path.as_path(),
        Some(top) => path.strip_prefix(top).map_err(failed)?,
    };
    let text = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        escaped(noted),
        chrono::Local::now().format("%Y-%m-%dT%H:%M:%S")
    );
    for n in 1..9999 {
        let Some(name) = name(&path, n) else { break };
        let to = files.join(&name);
        if to.symlink_metadata().is_ok() {
            continue;
        }
        let mut info_name = name.clone();
        info_name.push(".trashinfo");
        let info_file = info.join(info_name);
        let mut f = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&info_file)
        {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(failed(e)),
        };
        let moved = f
            .write_all(text.as_bytes())
            .and_then(|()| f.sync_all())
            .and_then(|()| util::rename(&path, &to));
        match moved {
            Ok(()) => return Ok(to),
            Err(e) => {
                // only the note just made; the thing itself is where it was
                let _ = fs::remove_file(&info_file);
                if e.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(failed(e));
                }
            }
        }
    }
    Err(Msg::TrashNotUsable {
        folder: files.as_path().into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaping_and_names() {
        assert_eq!(escaped(Path::new("/a b/ü%(1).x")), "/a%20b/%C3%BC%25(1).x");
        assert_eq!(name(Path::new("/a/b.x"), 1).unwrap(), "b.x");
        assert_eq!(name(Path::new("/a/b.x"), 3).unwrap(), "b.x.3");
        let long = name(&Path::new("/a").join("東".repeat(85)), 9998).unwrap();
        assert!(long.len() + ".trashinfo".len() <= 255 && long.to_str().is_some());
    }

    #[test]
    fn top_folder_trash() {
        let t = tempfile::tempdir().unwrap();
        let top = t.path().canonicalize().unwrap();
        let own = top.join(format!(".Trash-{}", user()));
        // no .Trash
        assert_eq!(on_drive(top.clone()).unwrap().dir, own);
        let mode = own.metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        // a .Trash that isn't proper: not sticky, then a link
        let shared = top.join(".Trash");
        fs::create_dir(&shared).unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o777)).unwrap();
        assert_eq!(on_drive(top.clone()).unwrap().dir, own);
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o1777)).unwrap();
        let inside = shared.join(user().to_string());
        assert_eq!(on_drive(top.clone()).unwrap().dir, inside);
        fs::rename(&shared, top.join("real")).unwrap();
        std::os::unix::fs::symlink(top.join("real"), &shared).unwrap();
        assert_eq!(on_drive(top.clone()).unwrap().dir, own);
        // .Trash-<user> is a link: nothing is used
        fs::rename(&own, top.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(top.join("elsewhere"), &own).unwrap();
        assert!(on_drive(top.clone()).is_err());
    }
}
