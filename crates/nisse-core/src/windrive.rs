//! Find saves on a mounted Windows drive, where the Ludusavi manifest says games keep them.
//! Only reads.

use crate::manifest::{Manifest, PLACEHOLDER_HEAD, rest_regex};
use crate::msg::Msg;
use crate::restore::ci_path;
use crate::steam::Steam;
use crate::util;
use anyhow::{Result, bail};
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub struct Drive {
    /// The mounted drive (the folder that has `Users` in it).
    pub root: PathBuf,
    /// Windows user folder; None = the only one there is.
    pub user: Option<String>,
    /// More places to look in: game name (as in the manifest) and path on the drive.
    pub paths: Vec<(String, String)>,
}

/// Windows' own folders in `Users`.
const NOT_USERS: &[&str] = &[
    "public",
    "default",
    "default user",
    "all users",
    "defaultuser0",
    "wdagutilityaccount",
];

/// Where Steam (or a library) usually is on a Windows drive.
const STEAM_DIRS: &[&str] = &[
    "Program Files (x86)/Steam",
    "Program Files/Steam",
    "Steam",
    "SteamLibrary",
    "Games/Steam",
];

/// Where Windows drives are mounted now.
pub fn mounted() -> Vec<PathBuf> {
    parse_mounts(
        &fs::read_to_string("/proc/self/mounts").unwrap_or_default(),
        false,
    )
}

/// Where Windows drives are mounted read-only now.
pub fn mounted_read_only() -> Vec<PathBuf> {
    parse_mounts(
        &fs::read_to_string("/proc/self/mounts").unwrap_or_default(),
        true,
    )
}

/// Lines like "/dev/sda1 /run/media/alex/My\\040Games ntfs3 ro 0 0" (spaces etc. as octal numbers).
fn parse_mounts(text: &str, only_read_only: bool) -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut out: Vec<PathBuf> = text
        .lines()
        .filter_map(|line| {
            let mut parts = line.split(' ');
            let (device, place, kind) = (parts.next()?, parts.next()?, parts.next()?);
            // ntfs-3g and others that run as a program show up as fuseblk
            if !["ntfs", "ntfs3", "fuseblk"].contains(&kind) || !device.starts_with("/dev/") {
                return None;
            }
            let options = parts.next().unwrap_or_default();
            if only_read_only && !options.split(',').any(|o| o == "ro") {
                return None;
            }
            let mut bytes = Vec::new();
            let mut rest = place.as_bytes();
            while let Some((&b, after)) = rest.split_first() {
                let octal = (b == b'\\' && after.len() >= 3)
                    .then(|| std::str::from_utf8(&after[..3]).ok())
                    .flatten()
                    .and_then(|o| u8::from_str_radix(o, 8).ok());
                match octal {
                    Some(o) => {
                        bytes.push(o);
                        rest = &after[3..];
                    }
                    None => {
                        bytes.push(b);
                        rest = after;
                    }
                }
            }
            Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The user folder to look in.
pub fn user(d: &Drive) -> Result<String> {
    let users = ci_path(&d.root.join("Users"));
    let Ok(rd) = fs::read_dir(&users) else {
        bail!(Msg::WindowsNoUsersFolder {
            folder: d.root.as_path().into()
        });
    };
    let mut names: Vec<String> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !NOT_USERS.contains(&n.to_lowercase().as_str()))
        .collect();
    names.sort();
    match &d.user {
        Some(u) => match names.iter().find(|n| n.to_lowercase() == u.to_lowercase()) {
            Some(n) => Ok(n.clone()),
            None => bail!(Msg::WindowsNoSuchUser {
                user: u.clone(),
                found: names.join(", ")
            }),
        },
        None if names.len() == 1 => Ok(names.remove(0)),
        None if names.is_empty() => bail!(Msg::WindowsNoUser {
            folder: users.as_path().into()
        }),
        None => bail!(Msg::WindowsSeveralUsers {
            users: names.join(", ")
        }),
    }
}

/// Folders on the drive that a manifest placeholder can mean.
fn bases(placeholder: &str, user: &str, installdir: &str) -> Vec<String> {
    let home = |sub: &str| vec![format!("Users/{user}{sub}")];
    match placeholder {
        "<home>" => home(""),
        "<winDocuments>" => [home("/Documents"), home("/OneDrive/Documents")].concat(),
        "<winAppData>" => home("/AppData/Roaming"),
        "<winLocalAppData>" => home("/AppData/Local"),
        "<winLocalAppDataLow>" => home("/AppData/LocalLow"),
        "<winPublic>" => vec!["Users/Public".into()],
        "<winProgramData>" => vec!["ProgramData".into()],
        "<root>" => STEAM_DIRS.iter().map(|s| s.to_string()).collect(),
        "<base>" if !installdir.is_empty() => STEAM_DIRS
            .iter()
            .map(|s| format!("{s}/steamapps/common/{installdir}"))
            .collect(),
        _ => Vec::new(),
    }
}

fn has_dotdot(p: &str) -> bool {
    p.split(['/', '\\']).any(|part| part == "..")
}

/// Is `p` really on the drive, also when links on the way are followed?
fn on_drive(root: &Path, p: &Path) -> bool {
    match (fs::canonicalize(root), fs::canonicalize(p)) {
        (Ok(r), Ok(p)) => p.starts_with(r),
        _ => false,
    }
}

/// Files below `dir` (or `dir` itself), with paths relative to the drive. Links and Windows
/// junctions are not followed. `wanted` decides about a path by its parts below `dir`:
/// Some(true) = take it and everything below, Some(false) = look further down, None = leave it.
fn walk(
    root: &Path,
    path: &Path,
    below: &str,
    wanted: &dyn Fn(&str) -> Option<bool>,
    out: &mut BTreeSet<String>,
) {
    if util::interrupted() {
        return;
    }
    let Ok(meta) = path.symlink_metadata() else {
        return;
    };
    let Some(take) = wanted(below) else { return };
    if meta.is_file() {
        if take && let Ok(rel) = path.strip_prefix(root) {
            // a name that isn't valid text couldn't be found again
            if let Some(rel) = rel.to_str() {
                out.insert(rel.to_string());
            }
        }
    } else if meta.is_dir() {
        for e in fs::read_dir(path).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let sub = if below.is_empty() {
                name
            } else {
                format!("{below}/{name}")
            };
            let everything = |_: &str| Some(true);
            if take {
                walk(root, &e.path(), &sub, &everything, out);
            } else {
                walk(root, &e.path(), &sub, wanted, out);
            }
        }
    }
}

/// Files that one manifest rule (`rest` is the part after the placeholder) means below `base`.
fn expand(root: &Path, base: &str, rest: &str, installdir: &str, out: &mut BTreeSet<String>) {
    if has_dotdot(rest) || has_dotdot(base) {
        return;
    }
    let Some(re) =
        rest_regex(rest, installdir).and_then(|rx| Regex::new(&format!("(?i)^(?:{rx})$")).ok())
    else {
        return;
    };
    let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
    let fixed = parts
        .iter()
        .take_while(|p| !p.contains(['*', '?', '<']))
        .count();
    let start = parts[..fixed].join("/");
    let dir = ci_path(&root.join(base).join(&start));
    if !on_drive(root, &dir) {
        return;
    }
    let any_depth = rest.contains("**");
    let depth = parts.len();
    let wanted = move |below: &str| {
        let full = match (start.is_empty(), below.is_empty()) {
            (true, _) => below.to_string(),
            (_, true) => start.clone(),
            _ => format!("{start}/{below}"),
        };
        let n = full.split('/').filter(|p| !p.is_empty()).count();
        if n > 0 && re.is_match(&full) {
            Some(true)
        } else if any_depth || n < depth {
            Some(false)
        } else {
            None
        }
    };
    walk(root, &dir, "", &wanted, out);
}

/// Games (manifest names) with the files found, as Windows paths ("C:/Users/..."). Only games
/// installed on Linux, or named in `only` (lower case).
pub fn find(
    man: &Manifest,
    steam: &Steam,
    d: &Drive,
    only: &BTreeSet<String>,
) -> Result<Vec<(String, Vec<String>)>> {
    let user = user(d)?;
    let root = ci_path(&d.root);
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for name in man.names() {
        // named games: no need to read the others
        if !only.is_empty() && !only.contains(&name.to_lowercase()) {
            continue;
        }
        let Some(g) = man.game(name) else { continue };
        let installed = g.steam_ids.iter().find_map(|id| steam.games.get(id));
        if only.is_empty() && installed.is_none() {
            continue;
        }
        let installdir = installed.map(|g| g.installdir.as_str()).unwrap_or_default();
        let mut files = BTreeSet::new();
        for (pattern, _) in man.windows_rules(name) {
            let Some(c) = PLACEHOLDER_HEAD.captures(pattern) else {
                continue;
            };
            for base in bases(&c[1], &user, installdir) {
                expand(&root, &base, &c[2], installdir, &mut files);
            }
        }
        if !files.is_empty() {
            found.insert(name.to_string(), files);
        }
    }
    for (game, path) in &d.paths {
        let Some(name) = man
            .names()
            .find(|n| n.to_lowercase() == game.to_lowercase())
        else {
            bail!(Msg::PathUnknownGame { game: game.clone() });
        };
        if !only.is_empty() && !only.contains(&name.to_lowercase()) {
            continue;
        }
        let p = path.replace('\\', "/");
        let p = p
            .strip_prefix("C:/")
            .or(p.strip_prefix("c:/"))
            .unwrap_or(&p);
        if has_dotdot(p) || p.is_empty() || p.starts_with('/') {
            bail!(Msg::PathNotOnDrive { path: path.clone() });
        }
        let place = ci_path(&root.join(p));
        if place.symlink_metadata().is_err() {
            bail!(Msg::PathNothingThere {
                path: place.as_path().into()
            });
        }
        if !on_drive(&root, &place) {
            bail!(Msg::PathLeadsOff {
                path: place.as_path().into()
            });
        }
        walk(
            &root,
            &place,
            "",
            &|_| Some(true),
            found.entry(name.to_string()).or_default(),
        );
    }
    Ok(found
        .into_iter()
        .filter(|(_, files)| !files.is_empty())
        .map(|(n, files)| {
            let files = files.into_iter().map(|f| format!("C:/{f}")).collect();
            (n, files)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, p: &str) {
        let p = root.join(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "x").unwrap();
    }

    fn expanded(root: &Path, base: &str, rest: &str) -> Vec<String> {
        let mut out = BTreeSet::new();
        expand(root, base, rest, "", &mut out);
        out.into_iter().collect()
    }

    #[test]
    fn expands_rules() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        for p in [
            "b/Game/s1.sav",
            "b/Game/s2.SAV",
            "b/Game/x.ini",
            "b/Game/sub/deep/s3.sav",
            "b/Other/s.sav",
        ] {
            put(r, p);
        }
        std::os::unix::fs::symlink(r.join("b/Other"), r.join("b/Game/link")).unwrap();
        assert_eq!(expanded(r, "b", "game/s1.sav"), ["b/Game/s1.sav"]);
        assert_eq!(
            expanded(r, "b", "Game/*.sav"),
            ["b/Game/s1.sav", "b/Game/s2.SAV"]
        );
        assert_eq!(expanded(r, "b", "Game/sub"), ["b/Game/sub/deep/s3.sav"]);
        assert_eq!(expanded(r, "b", "*/sub"), ["b/Game/sub/deep/s3.sav"]);
        assert_eq!(
            expanded(r, "b", "Game").len(),
            4,
            "the link is not followed"
        );
        assert_eq!(expanded(r, "b", "Game/**/*.sav").len(), 3);
        assert!(expanded(r, "b", "../b/Game").is_empty());
        assert!(expanded(r, "b", "Missing").is_empty());
        // a link in the middle of the path that leads off the drive
        let other = tempfile::tempdir().unwrap();
        put(other.path(), "Game/s.sav");
        std::os::unix::fs::symlink(other.path(), r.join("out")).unwrap();
        assert!(expanded(r, "out", "Game/s.sav").is_empty());
    }

    #[test]
    fn mounted_windows_drives() {
        let text = "/dev/nvme0n1p2 / btrfs rw 0 0\n\
            /dev/sdb2 /run/media/alex/My\\040Games ntfs3 ro,nosuid 0 0\n\
            /dev/sda1 /mnt/win fuseblk rw 0 0\n\
            /dev/sda1 /mnt/win fuseblk rw 0 0\n\
            portal /run/user/1000/doc fuse.portal rw 0 0\n\
            broken\n";
        let want = ["/mnt/win", "/run/media/alex/My Games"].map(PathBuf::from);
        assert_eq!(parse_mounts(text, false), want);
        assert!(parse_mounts("", false).is_empty());
        // read-only ones only: "ro" as an option of its own, not part of another
        let want = ["/run/media/alex/My Games"].map(PathBuf::from);
        assert_eq!(parse_mounts(text, true), want);
        assert!(parse_mounts("/dev/sdc1 /media/x ntfs3 rw,errors=ro 0 0", true).is_empty());
    }

    #[test]
    fn picks_the_user() {
        let t = tempfile::tempdir().unwrap();
        let d = |user: Option<&str>| Drive {
            root: t.path().into(),
            user: user.map(Into::into),
            paths: Vec::new(),
        };
        assert!(user(&d(None)).is_err(), "no Users folder");
        for u in ["Public", "Default", "alex"] {
            fs::create_dir_all(t.path().join("Users").join(u)).unwrap();
        }
        assert_eq!(user(&d(None)).unwrap(), "alex");
        fs::create_dir_all(t.path().join("Users/Robin")).unwrap();
        assert!(user(&d(None)).is_err(), "must choose");
        assert_eq!(user(&d(Some("robin"))).unwrap(), "Robin");
        assert!(user(&d(Some("public"))).is_err());
    }
}
