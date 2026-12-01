//! `doctor`: overview of every prefix - Proton version, casefold, leftovers from earlier fixes.
//! Only reads; changes nothing.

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
    name: Result<String, &'static str>,
    proton: Option<String>,
    casefold: Casefold,
    notes: Vec<String>,
}

/// What may happen to a folder left over from an earlier fix.
#[derive(Debug, PartialEq)]
enum Advice {
    /// The folder it was set aside from is gone, so this may be the only copy. The path is where
    /// it can be put back; None if something else is in the way or it isn't known to be complete.
    OnlyCopy(Option<PathBuf>),
    /// Kept in case the game has problems.
    SafetyCopy,
    /// Failed attempt or unfinished copy; the original is in place.
    Unneeded,
}

#[derive(Debug, PartialEq)]
struct Leftover {
    path: PathBuf,
    advice: Advice,
}

pub fn run() -> anyhow::Result<i32> {
    let steam = Steam::locate()?;
    ui::title("doctor");
    ui::kv("Steam", util::tilde(&steam.root));
    ui::kv(
        "Steam running",
        if util::steam_running() {
            ui::yellow("yes")
        } else {
            ui::green("no")
        },
    );
    ui::kv(
        "umu-run",
        util::which("umu-run")
            .map(|p| util::tilde(&p))
            .unwrap_or_else(|| ui::yellow("not found (needed for prefix create)")),
    );
    let have_lsattr = util::which("lsattr").is_some();
    let no_tools: Vec<&str> = ["chattr", "lsattr"]
        .into_iter()
        .filter(|t| util::which(t).is_none())
        .collect();
    ui::kv(
        "chattr/lsattr",
        if no_tools.is_empty() {
            ui::green("found")
        } else {
            ui::yellow(format!(
                "{} not found (package e2fsprogs, needed for casefold)",
                no_tools.join(" and ")
            ))
        },
    );
    let casefold = |p: &Path| have_lsattr.then(|| util::has_casefold(p));

    let mut leftovers = Vec::new();
    for lib in &steam.libs {
        let dirs = match compat_dirs(lib) {
            Ok(d) => d,
            Err(e) => {
                ui::section(&util::tilde(lib), "");
                ui::warn(format!("could not read steamapps/compatdata: {e}"));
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
            &util::tilde(lib),
            if rows.is_empty() {
                ""
            } else if !have_lsattr {
                "casefold unknown (lsattr not found)"
            } else if lib_cf {
                "casefold supported"
            } else {
                "no prefix here has casefold"
            },
        );
        if rows.is_empty() {
            ui::info("no prefixes");
        } else {
            print_rows(&rows, lib_cf);
        }
    }
    for lib in &steam.missing_libs {
        ui::section(&util::tilde(lib), "");
        ui::warn("Steam lists this library, but it has no steamapps folder (drive not mounted?)");
    }
    print_leftovers(&leftovers);
    println!();
    Ok(0)
}

/// Everything in a library's compatdata folder, sorted. No compatdata folder = empty.
fn compat_dirs(lib: &Path) -> std::io::Result<Vec<PathBuf>> {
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
        notes.push(format!("not used: the game is in {}", util::tilde(&g.lib)));
    }
    let cf = if pfx.is_symlink() {
        let own = match (fs::canonicalize(&pfx), fs::canonicalize(c)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        };
        notes.push(
            if own {
                "pfx is a symlink (umu-made)"
            } else {
                "pfx is a symlink to another place"
            }
            .into(),
        );
        Casefold::Unknown
    } else if !drive_c.is_dir() {
        Casefold::NoPrefix
    } else {
        let user = drive_c.join("users/steamuser");
        match casefold(&drive_c) {
            None => Casefold::Unknown,
            Some(false) => Casefold::No,
            Some(true) if user.is_dir() && casefold(&user) == Some(false) => {
                notes.push("users/steamuser (saves) has no casefold".into());
                Casefold::Partly
            }
            Some(true) => Casefold::Yes,
        }
    };
    let left = leftovers_of(c);
    if left.iter().any(|l| matches!(l.advice, Advice::OnlyCopy(_))) {
        notes.push("drive_c is missing, a copy is left (see below)".into());
    } else if !left.is_empty() {
        notes.push("old copy left (see below)".into());
    }
    Some(Row {
        id,
        name: match game {
            Some(g) if g.name.is_empty() => Err("(no name)"),
            Some(g) => Ok(g.name.clone()),
            None if id == 0 => Err("(no App ID)"),
            None if id >= NON_STEAM => Err("(non-Steam game?)"),
            None => Err("(not installed)"),
        },
        proton: fs::read(c.join("version"))
            .ok()
            .map(|v| String::from_utf8_lossy(&v).trim().to_string())
            .filter(|v| !v.is_empty()),
        casefold: cf,
        notes,
    })
}

/// Leftover folders that one entry of compatdata is (`<appid>.before-umu-*`, `.failed-umu-*`) or
/// has inside (`<appid>/pfx/drive_c.*`).
fn leftovers_of(c: &Path) -> Vec<Leftover> {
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
            let advice = match (old, new) {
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
    t.set_header(vec!["AppID", "Game", "Proton", "Casefold", "Notes"]);
    for r in rows {
        t.add_row(vec![
            r.id.to_string().into(),
            match &r.name {
                Ok(n) => n.into(),
                Err(why) => ui::dim_cell(why),
            },
            match &r.proton {
                Some(v) => v.into(),
                None => ui::dim_cell("not recorded"),
            },
            match r.casefold {
                Casefold::Yes => ui::green_cell("yes"),
                Casefold::Partly => ui::yellow_cell("partly"),
                Casefold::No if lib_cf => ui::yellow_cell("no"),
                Casefold::No => ui::dim_cell("no"),
                Casefold::NoPrefix => ui::dim_cell("no prefix"),
                Casefold::Unknown => ui::yellow_cell("?"),
            },
            ui::yellow_cell(r.notes.join("\n")),
        ]);
    }
    ui::print_table(&t);
}

/// Full, quoted paths: they get pasted into commands such as rm.
fn print_leftovers(all: &[Leftover]) {
    let group = |title: String, items: &[&Leftover]| {
        println!("\n  {} {title}", ui::yellow("!"));
        for l in items {
            ui::detail(util::shq(&l.path));
        }
    };
    let pick = |f: fn(&Advice) -> bool| all.iter().filter(|l| f(&l.advice)).collect::<Vec<_>>();

    let only = pick(|a| matches!(a, Advice::OnlyCopy(_)));
    if !only.is_empty() {
        group(
            format!(
                "{} folder(s) may be the ONLY copy: the original is missing. Don't delete before checking:",
                only.len()
            ),
            &only,
        );
        let commands = put_back_commands(&only);
        if !commands.is_empty() {
            println!("    To put back the newest one of each (quit Steam first):");
            for c in commands {
                ui::command(c);
            }
        }
    }
    let safety = pick(|a| *a == Advice::SafetyCopy);
    if !safety.is_empty() {
        group(
            format!(
                "{} safety copy/copies from earlier fixes. Delete each one after its game is confirmed working:",
                safety.len()
            ),
            &safety,
        );
    }
    let unneeded = pick(|a| *a == Advice::Unneeded);
    if !unneeded.is_empty() {
        group(
            format!(
                "{} failed attempt(s) or unfinished copy/copies, safe to delete:",
                unneeded.len()
            ),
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
        assert_eq!(twenty.notes, ["not used: the game is in /other"]);
        assert_eq!(label("30"), Err("(not installed)"));
        assert_eq!(label("3221225472"), Err("(non-Steam game?)"));
        assert_eq!(label("0"), Err("(no App ID)"));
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
        assert_eq!(r.notes, ["pfx is a symlink (umu-made)"]);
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
        assert_eq!(notes(), ["drive_c is missing, a copy is left (see below)"]);
        mkdir(&lib, "10/pfx/drive_c");
        assert_eq!(
            leftovers_of(&c),
            expect(Advice::Unneeded, Advice::SafetyCopy)
        );
        assert_eq!(notes(), ["old copy left (see below)"]);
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
