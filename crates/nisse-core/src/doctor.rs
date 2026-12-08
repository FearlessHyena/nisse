//! `doctor`: overview of every prefix - Proton version, casefold, leftovers from earlier fixes.
//! Only reads; changes nothing.

use crate::msg::Msg;
use crate::report::{Text, Tone};
use crate::steam::Steam;
use crate::{ui, util};
use std::fs;
use std::path::{Path, PathBuf};

/// Steam gives non-Steam games App IDs with the highest of the 32 bits set (community knowledge,
/// not documented by Valve - so it is only shown with a question mark).
const NON_STEAM: u64 = 0x8000_0000;

#[derive(Debug, PartialEq, Clone, Copy)]
enum Casefold {
    Yes,
    /// drive_c has it, but users/steamuser (where saves go) doesn't.
    Partly,
    No,
    NoPrefix,
    /// pfx is a symlink, or lsattr is missing.
    Unknown,
}

#[derive(Debug)]
struct Row {
    id: u64,
    name: Result<String, Msg>,
    proton: Option<String>,
    casefold: Casefold,
    notes: Vec<Msg>,
}

/// What may happen to a folder left over from an earlier fix.
#[derive(Debug, PartialEq)]
pub(crate) enum Advice {
    /// The folder it was set aside from is gone, so this may be the only copy. The path is where
    /// it can be put back; None if something else is in the way or it isn't known to be complete.
    OnlyCopy(Option<PathBuf>),
    /// Kept in case the game has problems.
    SafetyCopy,
    /// Failed attempt or unfinished copy; the original is in place.
    Unneeded,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Leftover {
    pub(crate) path: PathBuf,
    pub(crate) advice: Advice,
}

pub fn run() -> anyhow::Result<i32> {
    let steam = Steam::locate()?;
    ui::title("doctor");
    ui::kv("Steam", util::tilde(&steam.root));
    ui::kv(
        Msg::LabelSteamRunning,
        if util::steam_running() {
            Text::from(Msg::Yes).tone(Tone::Caution)
        } else {
            Text::from(Msg::No).tone(Tone::Good)
        },
    );
    ui::kv(
        "umu-run",
        match crate::umu::find() {
            Some(p) => util::tilde(&p).into(),
            None => Text::from(Msg::UmuNotFound).tone(Tone::Caution),
        },
    );
    let have_lsattr = util::which("lsattr").is_some();
    let no_tools: Vec<&str> = ["chattr", "lsattr"]
        .into_iter()
        .filter(|t| util::which(t).is_none())
        .collect();
    ui::kv(
        "chattr/lsattr",
        match no_tools[..] {
            [] => Text::from(Msg::ToolsFound).tone(Tone::Good),
            [tool] => {
                Text::from(Msg::CasefoldToolMissing { tool: tool.into() }).tone(Tone::Caution)
            }
            _ => Text::from(Msg::CasefoldToolsMissing).tone(Tone::Caution),
        },
    );
    let casefold = |p: &Path| have_lsattr.then(|| util::has_casefold(p));

    let mut leftovers = Vec::new();
    for lib in &steam.libs {
        let dirs = match compat_dirs(lib) {
            Ok(d) => d,
            Err(e) => {
                ui::section(util::tilde(lib), "");
                ui::warn(Msg::CompatdataUnreadable {
                    error: e.to_string(),
                });
                continue;
            }
        };
        let lib_cf = dirs.iter().any(|c| {
            let pfx = c.join("pfx");
            let d = pfx.join("drive_c");
            !pfx.is_symlink() && d.is_dir() && casefold(&d) == Some(true)
        });
        let rows: Vec<Row> = dirs
            .iter()
            .filter_map(|c| row(&steam, lib, c, &casefold))
            .collect();
        for c in &dirs {
            leftovers.extend(leftovers_of(c));
        }
        ui::section(
            util::tilde(lib),
            if rows.is_empty() {
                Text::from("")
            } else if !have_lsattr {
                Msg::LibraryCasefoldUnknown.into()
            } else if lib_cf {
                Msg::LibraryCasefoldSupported.into()
            } else {
                Msg::LibraryNoCasefold.into()
            },
        );
        if rows.is_empty() {
            ui::info(Msg::NoPrefixes);
        } else {
            print_rows(&rows, lib_cf);
        }
    }
    for lib in &steam.missing_libs {
        ui::section(util::tilde(lib), "");
        ui::warn(Msg::LibraryMissing);
    }
    print_leftovers(&leftovers);
    ui::gap();
    Ok(0)
}

/// Everything in a library's compatdata folder, sorted. No compatdata folder = empty.
pub(crate) fn compat_dirs(lib: &Path) -> std::io::Result<Vec<PathBuf>> {
    let rd = match fs::read_dir(lib.join("steamapps/compatdata")) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    dirs.sort();
    Ok(dirs)
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Table row for `compatdata/<appid>`; None for anything else. `casefold` returns None if unknown.
fn row(
    steam: &Steam,
    lib: &Path,
    c: &Path,
    casefold: &dyn Fn(&Path) -> Option<bool>,
) -> Option<Row> {
    let fname = file_name(c);
    if !fname.bytes().all(|b| b.is_ascii_digit()) || !c.is_dir() {
        return None;
    }
    let id: u64 = fname.parse().ok()?;
    let pfx = c.join("pfx");
    let drive_c = pfx.join("drive_c");
    let game = steam.games.get(&id);
    let mut notes = Vec::new();
    if let Some(g) = game
        && g.lib != lib
    {
        notes.push(Msg::NotUsedGameElsewhere {
            library: g.lib.as_path().into(),
        });
    }
    let cf = if pfx.is_symlink() {
        let own = match (fs::canonicalize(&pfx), fs::canonicalize(c)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        };
        notes.push(if own {
            Msg::PfxSymlinkUmu
        } else {
            Msg::PfxSymlinkElsewhere
        });
        Casefold::Unknown
    } else if !drive_c.is_dir() {
        Casefold::NoPrefix
    } else {
        let user = drive_c.join("users/steamuser");
        match casefold(&drive_c) {
            None => Casefold::Unknown,
            Some(false) => Casefold::No,
            Some(true) if user.is_dir() && casefold(&user) == Some(false) => {
                notes.push(Msg::SavesWithoutCasefold);
                Casefold::Partly
            }
            Some(true) => Casefold::Yes,
        }
    };
    let left = leftovers_of(c);
    if left.iter().any(|l| matches!(l.advice, Advice::OnlyCopy(_))) {
        notes.push(Msg::DriveCMissingCopyLeft);
    } else if !left.is_empty() {
        notes.push(Msg::OldCopyLeft);
    }
    Some(Row {
        id,
        name: match game {
            Some(g) if g.name.is_empty() => Err(Msg::NoName),
            Some(g) => Ok(g.name.clone()),
            None if id == 0 => Err(Msg::NoAppId),
            None if id >= NON_STEAM => Err(Msg::MaybeNonSteam),
            None => Err(Msg::NotInstalled),
        },
        proton: fs::read(c.join("version"))
            .ok()
            .map(|v| String::from_utf8_lossy(&v).trim().to_string())
            .filter(|v| !v.is_empty()),
        casefold: cf,
        notes,
    })
}

/// Leftover folders that one entry of compatdata is (`<appid>.before-umu-*`, `.failed-umu-*`, `.undone-*`) or
/// has inside (`<appid>/pfx/drive_c.*`).
pub(crate) fn leftovers_of(c: &Path) -> Vec<Leftover> {
    let fname = file_name(c);
    let one = |advice| {
        vec![Leftover {
            path: c.to_path_buf(),
            advice,
        }]
    };
    if let Some((id, _)) = fname.split_once(".before-umu-") {
        let place = c.with_file_name(id);
        return one(if place.join("pfx/drive_c").is_dir() {
            Advice::SafetyCopy
        } else {
            let free = place.symlink_metadata().is_err();
            Advice::OnlyCopy(free.then_some(place))
        });
    }
    // Set aside by an undo: can hold newer saves than the one in its place.
    if let Some((id, _)) = fname.split_once(".undone-") {
        let there = c.with_file_name(id).join("pfx/drive_c").is_dir();
        return one(if there {
            Advice::SafetyCopy
        } else {
            Advice::OnlyCopy(None)
        });
    }
    if fname.contains(".failed-umu-") {
        return one(Advice::Unneeded);
    }
    if !fname.bytes().all(|b| b.is_ascii_digit()) {
        return Vec::new();
    }
    let pfx = c.join("pfx");
    let drive_c = pfx.join("drive_c");
    let has_drive_c = drive_c.is_dir();
    let free = drive_c.symlink_metadata().is_err();
    let mut found: Vec<Leftover> = fs::read_dir(&pfx)
        .map(|rd| rd.flatten().map(|e| e.path()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|path| {
            let n = file_name(&path);
            let old = n.starts_with("drive_c.no-casefold-");
            let new = n.starts_with("drive_c.casefold-new-");
            let undone = n.starts_with("drive_c.undone-");
            let advice = match (old, new) {
                _ if undone && has_drive_c => Advice::SafetyCopy,
                _ if undone => Advice::OnlyCopy(None),
                (true, _) if has_drive_c => Advice::SafetyCopy,
                (true, _) => Advice::OnlyCopy(free.then(|| drive_c.clone())),
                (_, true) if has_drive_c => Advice::Unneeded,
                // may be unfinished, so no advice to use it
                (_, true) => Advice::OnlyCopy(None),
                _ => return None,
            };
            Some(Leftover { path, advice })
        })
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

fn print_rows(rows: &[Row], lib_cf: bool) {
    let mut t = ui::table();
    t.set_header(vec![
        Msg::ColumnAppId,
        Msg::ColumnGame,
        Msg::ColumnProton,
        Msg::ColumnCasefold,
        Msg::ColumnNotes,
    ]);
    for r in rows {
        t.add_row(vec![
            r.id.to_string().into(),
            match &r.name {
                Ok(n) => n.into(),
                Err(why) => ui::dim_cell(why.clone()),
            },
            match &r.proton {
                Some(v) => v.into(),
                None => ui::dim_cell(Msg::VersionNotRecorded),
            },
            match r.casefold {
                Casefold::Yes => ui::green_cell(Msg::CasefoldYes),
                Casefold::Partly => ui::yellow_cell(Msg::CasefoldPartly),
                Casefold::No if lib_cf => ui::yellow_cell(Msg::CasefoldNo),
                Casefold::No => ui::dim_cell(Msg::CasefoldNo),
                Casefold::NoPrefix => ui::dim_cell(Msg::NoPrefix),
                Casefold::Unknown => ui::yellow_cell(Msg::CasefoldUnknown),
            },
            ui::yellow_cell(r.notes.clone()),
        ]);
    }
    ui::print_table(&t);
}

/// Full, quoted paths: they get pasted into commands such as rm.
fn print_leftovers(all: &[Leftover]) {
    let group = |title: Msg, items: &[&Leftover]| {
        ui::note(title);
        for l in items {
            ui::detail(util::shq(&l.path));
        }
    };
    let pick = |f: fn(&Advice) -> bool| all.iter().filter(|l| f(&l.advice)).collect::<Vec<_>>();

    let only = pick(|a| matches!(a, Advice::OnlyCopy(_)));
    if !only.is_empty() {
        group(
            Msg::LeftoversOnlyCopy {
                folders: only.len() as u64,
            },
            &only,
        );
        let commands = put_back_commands(&only);
        if !commands.is_empty() {
            ui::hint(Msg::LeftoversPutBack);
            for c in commands {
                ui::command(c);
            }
        }
    }
    let safety = pick(|a| *a == Advice::SafetyCopy);
    if !safety.is_empty() {
        group(
            Msg::LeftoversSafetyCopies {
                copies: safety.len() as u64,
            },
            &safety,
        );
    }
    let unneeded = pick(|a| *a == Advice::Unneeded);
    if !unneeded.is_empty() {
        group(
            Msg::LeftoversUnneeded {
                copies: unneeded.len() as u64,
            },
            &unneeded,
        );
    }
}

/// One `mv` per missing folder, using its newest copy (the names end in a sortable time).
fn put_back_commands(only: &[&Leftover]) -> Vec<String> {
    let mut newest: std::collections::BTreeMap<&Path, &Path> = Default::default();
    for l in only {
        if let Advice::OnlyCopy(Some(place)) = &l.advice {
            let path = newest.entry(place).or_insert(&l.path);
            if l.path.as_path() > *path {
                *path = &l.path;
            }
        }
    }
    newest
        .into_iter()
        .map(|(place, path)| format!("mv -T {} {}", util::shq(path), util::shq(place)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steam::Game;

    const T: &str = "20260101-120000";

    /// A library folder, and Steam with game 10 installed in it and game 20 in another one.
    fn mock() -> (tempfile::TempDir, PathBuf, Steam) {
        let t = tempfile::tempdir().unwrap();
        let lib = t.path().join("my lib");
        fs::create_dir_all(lib.join("steamapps/compatdata")).unwrap();
        let game = |lib: &Path, name: &str| Game {
            lib: lib.to_path_buf(),
            installdir: String::new(),
            name: name.into(),
            size: 0,
        };
        let steam = Steam {
            root: lib.clone(),
            libs: vec![lib.clone()],
            missing_libs: Vec::new(),
            games: [
                (10, game(&lib, "Ten")),
                (20, game(Path::new("/other"), "Twenty")),
            ]
            .into(),
            tool_dirs: Vec::new(),
        };
        (t, lib, steam)
    }

    fn mkdir(lib: &Path, sub: &str) -> PathBuf {
        let p = lib.join("steamapps/compatdata").join(sub);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn rows_and_labels() {
        let (_t, lib, steam) = mock();
        let cd = lib.join("steamapps/compatdata");
        for d in ["0", "10", "20", "30", "3221225472", "abc"] {
            mkdir(&lib, &format!("{d}/pfx/drive_c"));
        }
        fs::write(cd.join("10/version"), "11.0-100\n").unwrap();
        fs::write(cd.join("20/version"), "\n").unwrap();
        fs::write(cd.join("555"), "").unwrap();
        mkdir(&lib, "40");
        let get = |name: &str| row(&steam, &lib, &cd.join(name), &|_| Some(false));
        let label = |name: &str| get(name).unwrap().name;

        let ten = get("10").unwrap();
        assert_eq!(
            (ten.name.as_deref(), ten.proton.as_deref()),
            (Ok("Ten"), Some("11.0-100"))
        );
        assert_eq!(ten.casefold, Casefold::No);
        assert!(ten.notes.is_empty());
        let twenty = get("20").unwrap();
        assert_eq!(twenty.proton, None);
        assert_eq!(
            twenty.notes,
            [Msg::NotUsedGameElsewhere {
                library: Path::new("/other").into()
            }]
        );
        assert_eq!(label("30"), Err(Msg::NotInstalled));
        assert_eq!(label("3221225472"), Err(Msg::MaybeNonSteam));
        assert_eq!(label("0"), Err(Msg::NoAppId));
        assert_eq!(get("40").unwrap().casefold, Casefold::NoPrefix);
        assert!(get("555").is_none(), "a plain file is no prefix");
        assert!(get("abc").is_none());
    }

    #[test]
    fn casefold_states() {
        let (_t, lib, steam) = mock();
        let c = mkdir(&lib, "10");
        mkdir(&lib, "10/pfx/drive_c/users/steamuser");
        let cf = |f: &dyn Fn(&Path) -> Option<bool>| row(&steam, &lib, &c, f).unwrap().casefold;
        assert_eq!(cf(&|_| Some(true)), Casefold::Yes);
        assert_eq!(cf(&|_| None), Casefold::Unknown);
        assert_eq!(cf(&|p| Some(p.ends_with("drive_c"))), Casefold::Partly);

        let umu = mkdir(&lib, "30");
        mkdir(&lib, "30/drive_c");
        std::os::unix::fs::symlink(".", umu.join("pfx")).unwrap();
        let r = row(&steam, &lib, &umu, &|_| Some(true)).unwrap();
        assert_eq!(r.casefold, Casefold::Unknown);
        assert_eq!(r.notes, [Msg::PfxSymlinkUmu]);
    }

    #[test]
    fn set_aside_folder_is_the_only_copy_if_the_original_is_gone() {
        let (_t, lib, _s) = mock();
        let place = lib.join("steamapps/compatdata/10");
        let kept = mkdir(&lib, &format!("10.before-umu-{T}"));
        let advice = || leftovers_of(&kept).remove(0).advice;
        assert_eq!(advice(), Advice::OnlyCopy(Some(place)));
        // something without a prefix is in its place: still the only copy, but no command
        mkdir(&lib, "10/shadercache");
        assert_eq!(advice(), Advice::OnlyCopy(None));
        mkdir(&lib, "10/pfx/drive_c");
        assert_eq!(advice(), Advice::SafetyCopy);

        let failed = mkdir(&lib, &format!("10.failed-umu-{T}"));
        assert_eq!(leftovers_of(&failed)[0].advice, Advice::Unneeded);
        assert!(leftovers_of(&mkdir(&lib, "abc")).is_empty());
    }

    #[test]
    fn old_drive_c_is_the_only_copy_if_drive_c_is_gone() {
        let (_t, lib, steam) = mock();
        let c = mkdir(&lib, "10");
        let old = mkdir(&lib, &format!("10/pfx/drive_c.no-casefold-{T}"));
        let new = mkdir(&lib, &format!("10/pfx/drive_c.casefold-new-{T}"));
        let expect = |a, b| {
            vec![
                Leftover {
                    path: new.clone(),
                    advice: a,
                },
                Leftover {
                    path: old.clone(),
                    advice: b,
                },
            ]
        };
        let drive_c = c.join("pfx/drive_c");
        assert_eq!(
            leftovers_of(&c),
            expect(Advice::OnlyCopy(None), Advice::OnlyCopy(Some(drive_c)))
        );
        let notes = || row(&steam, &lib, &c, &|_| Some(true)).unwrap().notes;
        assert_eq!(notes(), [Msg::DriveCMissingCopyLeft]);
        mkdir(&lib, "10/pfx/drive_c");
        assert_eq!(
            leftovers_of(&c),
            expect(Advice::Unneeded, Advice::SafetyCopy)
        );
        assert_eq!(notes(), [Msg::OldCopyLeft]);
    }

    #[test]
    fn put_back_uses_the_newest_copy_and_quotes() {
        let left = |t: &str| Leftover {
            path: format!("/my lib/10.before-umu-{t}").into(),
            advice: Advice::OnlyCopy(Some("/my lib/10".into())),
        };
        let (a, b) = (left("20260101-120000"), left("20260202-120000"));
        assert_eq!(
            put_back_commands(&[&b, &a]),
            ["mv -T '/my lib/10.before-umu-20260202-120000' '/my lib/10'"]
        );
    }

    #[test]
    fn set_aside_by_an_undo() {
        let (_t, lib, _) = mock();
        let advice = |p: &Path| {
            let found = leftovers_of(p).into_iter();
            found.map(|l| l.advice).collect::<Vec<_>>()
        };
        let aside = mkdir(&lib, &format!("10.undone-{T}/pfx/drive_c"));
        let aside = aside.parent().unwrap().parent().unwrap();
        assert!(matches!(advice(aside)[..], [Advice::OnlyCopy(None)]));
        mkdir(&lib, &format!("10/pfx/drive_c.undone-{T}"));
        let game = lib.join("steamapps/compatdata/10");
        assert!(matches!(advice(&game)[..], [Advice::OnlyCopy(None)]));
        mkdir(&lib, "10/pfx/drive_c");
        assert!(matches!(advice(aside)[..], [Advice::SafetyCopy]));
        assert!(matches!(advice(&game)[..], [Advice::SafetyCopy]));
    }

    #[test]
    fn library_without_compatdata_is_empty() {
        let t = tempfile::tempdir().unwrap();
        assert!(compat_dirs(t.path()).unwrap().is_empty());
        fs::create_dir(t.path().join("steamapps")).unwrap();
        fs::write(t.path().join("steamapps/compatdata"), "").unwrap();
        assert!(
            compat_dirs(t.path()).is_err(),
            "unreadable is not the same as empty"
        );
    }
}
