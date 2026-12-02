//! `cloud-check`: compare a Ludusavi backup with Steam's own list of cloud files. Only reads.
//!
//! Steam keeps that list per account and game in `userdata/<account>/<appid>/remotecache.vdf`. The
//! format isn't documented by Valve; `sha` is the file's SHA-1 according to community posts. The
//! list shows Steam's last sync on this PC, not what is in the cloud right now.

use crate::manifest::Manifest;
use crate::msg::Msg;
use crate::restore::{self, Mapping};
use crate::steam::{Steam, Vdf, vdf_load};
use crate::{ui, util};
use anyhow::{Context, Result, bail};
use sha1::{Digest, Sha1};
use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub struct Options {
    pub backup: PathBuf,
    pub only: Vec<String>,
    pub manifest: Option<PathBuf>,
    pub verbose: bool,
}

/// One file in Steam's list: lower-case path without the folder placeholder, and SHA-1 if known.
#[derive(Debug, PartialEq)]
struct CloudFile {
    path: String,
    sha: Option<String>,
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Compared {
    Same,
    Different,
    NotListed,
    Unknown,
}

fn cloud_files(v: &Vdf, appid: u64) -> Vec<CloudFile> {
    let Some(Vdf::Map(entries)) = v.get(&appid.to_string()) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|(_, e)| matches!(e, Vdf::Map(_)))
        .map(|(key, e)| {
            let path = key.replace('\\', "/");
            // "%WinAppDataLocal%Game/save.dat" -> "Game/save.dat"
            let path = path.rsplit('%').next().unwrap_or_default();
            let sha = e
                .get("sha")
                .and_then(Vdf::as_str)
                .map(str::to_lowercase)
                .filter(|s| {
                    s.len() == 40
                        && s.bytes().all(|b| b.is_ascii_hexdigit())
                        && s.bytes().any(|b| b != b'0')
                });
            CloudFile {
                path: path.trim_start_matches('/').to_lowercase(),
                sha,
            }
        })
        .filter(|f| !f.path.is_empty())
        .collect()
}

pub(crate) fn sha1(p: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(p)?;
    let mut hash = Sha1::new();
    let mut buf = vec![0; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Entries belong to a backed-up file if its Windows path ends with the entry's path.
fn compare(cloud: &[CloudFile], win_path: &str, sha: &str) -> Compared {
    let win = win_path.replace('\\', "/").to_lowercase();
    let mine: Vec<&CloudFile> = cloud
        .iter()
        .filter(|f| win.strip_suffix(&f.path).is_some_and(|r| r.ends_with('/')))
        .collect();
    if mine.is_empty() {
        Compared::NotListed
    } else if mine.iter().any(|f| f.sha.as_deref() == Some(sha)) {
        Compared::Same
    } else if mine.iter().any(|f| f.sha.is_none()) {
        Compared::Unknown
    } else {
        Compared::Different
    }
}

pub fn run(o: &Options) -> Result<i32> {
    if !o.backup.is_dir() {
        bail!(Msg::BackupFolderNotFound {
            folder: o.backup.as_path().into()
        });
    }
    util::reset_interrupted();
    // absolute, so that upper/lower case can be matched (see ci_path)
    let backup = std::path::absolute(&o.backup).unwrap_or_else(|_| o.backup.clone());
    let steam = Steam::locate()?;
    let man = Manifest::load(&Manifest::locate(o.manifest.as_deref())?)?;
    ui::title("cloud-check");
    ui::kv(Msg::LabelBackup, util::tilde(&backup));
    ui::kv(Msg::LabelComparedWith, Msg::CloudListFromLastSync);
    let accounts: Vec<PathBuf> = fs::read_dir(steam.root.join("userdata"))
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
                })
                .collect()
        })
        .unwrap_or_default();
    if accounts.len() > 1 {
        ui::warn(Msg::CloudSeveralAccounts {
            accounts: accounts.len() as u64,
        });
    }
    let only: BTreeSet<String> = o.only.iter().map(|s| s.to_lowercase()).collect();
    let mut seen = BTreeSet::new();
    let mut failed = false;
    let mut entries: Vec<PathBuf> = fs::read_dir(&backup)
        .with_context(|| Msg::Reading {
            file: o.backup.as_path().into(),
        })?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("mapping.yaml").is_file())
        .collect();
    entries.sort();
    for gdir in entries {
        if util::interrupted() {
            return Ok(130);
        }
        let folder = gdir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mapping = match Mapping::read(&gdir) {
            Ok(m) => m,
            Err(e) => {
                ui::section(&folder, "");
                ui::fail(Msg::CannotReadMapping {
                    error: e.to_string(),
                });
                failed = true;
                continue;
            }
        };
        let name = mapping.name.clone().unwrap_or(folder);
        if !only.is_empty() && !only.contains(&name.to_lowercase()) {
            continue;
        }
        seen.insert(name.to_lowercase());
        let ids = man.steam_ids(&name);
        let Some(&appid) = ids.iter().find(|a| steam.games.contains_key(a)) else {
            continue; // not installed here: restore says so
        };
        let cloud: Vec<CloudFile> = accounts
            .iter()
            .map(|a| a.join(appid.to_string()).join("remotecache.vdf"))
            .flat_map(|p| cloud_files(&vdf_load(&p), appid))
            .collect();
        ui::section(&name, appid.to_string());
        // Its files would all look missing.
        if let Some(why) = restore::unusable(&restore::backup_name(&mapping)) {
            ui::fail(why);
            failed = true;
            continue;
        }
        if cloud.is_empty() {
            ui::info(Msg::CloudNoList);
            continue;
        }
        let mut count = [0u64; 4];
        for (wp, src) in restore::backed_up_files(&gdir, &mapping) {
            if util::interrupted() {
                return Ok(130);
            }
            if wp.to_lowercase().ends_with("/remotecache.vdf") {
                continue;
            }
            let Some(src) = src.filter(|s| s.is_file()) else {
                ui::fail(Msg::CloudSourceMissing { file: wp });
                failed = true;
                continue;
            };
            let sha = match sha1(&src) {
                Ok(s) => s,
                Err(e) => {
                    ui::fail(Msg::FileError {
                        file: wp,
                        error: e.to_string(),
                    });
                    failed = true;
                    continue;
                }
            };
            let r = compare(&cloud, &wp, &sha);
            count[r as usize] += 1;
            match r {
                Compared::Same if o.verbose => ui::same(&wp),
                Compared::Same => {}
                Compared::Different => ui::warn(Msg::CloudDiffers { file: wp }),
                Compared::NotListed => ui::info(Msg::CloudNotListed { file: wp }),
                Compared::Unknown => ui::info(Msg::CloudNotComparable { file: wp }),
            }
        }
        let [same, different, not_listed, unknown] = count;
        if different + not_listed + unknown == 0 && same > 0 {
            ui::ok(Msg::CloudAllSame { files: same });
        } else {
            ui::step(Msg::CloudSummary {
                same,
                different,
                not_listed,
                unknown,
            });
            if different > 0 {
                ui::detail(Msg::CloudSyncFirst);
                ui::command(format!("xdg-open steam://nav/games/details/{appid}"));
            }
        }
    }
    for o in only.difference(&seen) {
        ui::warn(Msg::NotInBackup { game: o.clone() });
    }
    ui::gap();
    Ok(i32::from(failed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steam::vdf_parse;

    #[test]
    fn reads_steams_list() {
        let v = vdf_parse(
            r#""10" { "ChangeNumber" "5" "ostype" "16"
              "Saves/A.sav" { "size" "3" "sha" "A9993E364706816ABA3E25717850C26C9CD0D89D" }
              "%WinAppDataLocal%Game\\b.sav" { "sha" "0000000000000000000000000000000000000000" } }"#,
        );
        let f = cloud_files(&v, 10);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].path, "saves/a.sav");
        assert_eq!(
            f[0].sha.as_deref(),
            Some("a9993e364706816aba3e25717850c26c9cd0d89d")
        );
        assert_eq!(
            f[1],
            CloudFile {
                path: "game/b.sav".into(),
                sha: None
            }
        );
        assert!(cloud_files(&v, 11).is_empty());
    }

    #[test]
    fn sha1_of_a_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("f");
        fs::write(&p, "abc").unwrap();
        // FIPS 180 test value
        assert_eq!(
            sha1(&p).unwrap(),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }

    #[test]
    fn compares_by_path_and_hash() {
        let f = |path: &str, sha: Option<&str>| CloudFile {
            path: path.into(),
            sha: sha.map(Into::into),
        };
        let list = [f("a.sav", Some("1")), f("x/b.sav", None)];
        let c = |p: &str, sha: &str| compare(&list, p, sha);
        assert_eq!(
            c("C:/Steam/userdata/1/10/remote/A.sav", "1"),
            Compared::Same
        );
        assert_eq!(c(r"C:\g\a.sav", "2"), Compared::Different);
        assert_eq!(c("C:/g/aa.sav", "1"), Compared::NotListed);
        assert_eq!(c("C:/x/b.sav", "1"), Compared::Unknown);
    }
}
