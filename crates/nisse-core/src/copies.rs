//! Safety copies: what Nisse set aside, listed with its reason, and moved to the Trash when the user
//! asks for exactly those. Listing only reads.

use crate::doctor::{self, Advice, Leftover};
use crate::msg::Msg;
use crate::report::{Join, Text};
use crate::runlog::{self, Change, Run};
use crate::steam::{Steam, Vdf, vdf_load};
use crate::{trash, ui, undo, util};
use anyhow::{Result, bail};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub type Time = chrono::DateTime<chrono::Local>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reason {
    /// The Windows folder from before a new one was made.
    OldFolder,
    /// drive_c from before Windows-style file names.
    OldFileNames,
    /// A Windows folder that an undo set aside.
    UndoneFolder,
    /// A failed attempt or an unfinished copy; the original is in place.
    Unneeded,
    /// A save that a restore replaced.
    OldSave,
    /// A restored save that an undo set aside.
    UndoneSave,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    pub path: PathBuf,
    pub appid: Option<u64>,
    pub game: Option<String>,
    /// The game is installed.
    pub installed: bool,
    pub reason: Reason,
    /// When it was set aside.
    pub time: Option<Time>,
    /// The game was started after that, according to Steam. None: not known.
    pub played_since: Option<bool>,
    /// What it was set aside from is gone. It is never moved to the Trash.
    pub only_copy: bool,
    /// Undo needs it.
    pub for_undo: bool,
    pub bytes: u64,
}

/// "…-20261202-072400" (with "-x" when names clashed).
fn time_in_name(p: &Path) -> Option<Time> {
    let name = p.file_name()?.to_str()?.trim_end_matches("-x");
    let stamp = name.get(name.len().checked_sub(15)?..)?;
    let t = chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%d-%H%M%S").ok()?;
    t.and_local_timezone(chrono::Local).earliest()
}

fn time_of_run(r: &Run) -> Option<Time> {
    let t = chrono::DateTime::parse_from_rfc3339(&r.header.started).ok()?;
    Some(t.with_timezone(&chrono::Local))
}

/// Steam's own note of when the game was last started (seconds since 1970).
fn last_played(steam: &Steam, appid: u64) -> Option<i64> {
    let lib = &steam.games.get(&appid)?.lib;
    let acf = vdf_load(&lib.join(format!("steamapps/appmanifest_{appid}.acf")));
    let t = acf.path(&["appstate", "lastplayed"])?;
    Vdf::as_str(t)?.parse().ok().filter(|t| *t > 0)
}

fn size(p: &Path) -> u64 {
    let Ok(m) = p.symlink_metadata() else {
        return 0;
    };
    if !m.is_dir() || util::interrupted() {
        return m.len();
    }
    let entries = fs::read_dir(p).into_iter().flatten().flatten();
    entries.map(|e| size(&e.path())).sum()
}

/// `<appid>.before-umu-…` or `<appid>/pfx/drive_c.…` in a compatdata folder.
fn appid_of(compatdata: &Path, p: &Path) -> Option<u64> {
    let first = p.strip_prefix(compatdata).ok()?.components().next()?;
    let first = first.as_os_str().to_str()?;
    first.split('.').next()?.parse().ok()
}

fn reason(l: &Leftover) -> Reason {
    let name = l.path.file_name().unwrap_or_default().to_string_lossy();
    if name.contains(".undone-") {
        Reason::UndoneFolder
    } else if name.contains(".no-casefold-") {
        Reason::OldFileNames
    } else if name.contains(".before-umu-") {
        Reason::OldFolder
    } else {
        Reason::Unneeded
    }
}

/// Saves set aside, going by the run log: path, game, why, when. Only names that Nisse gives, next to the
/// save they belong to: the log alone must not be able to name any other file.
fn saves(runs: &[Run]) -> BTreeMap<PathBuf, (u64, String, Reason, Option<Time>)> {
    let fits = |copy: &Path, file: &Path, suffix: &str| {
        let names = copy.file_name().zip(file.file_name());
        file.is_absolute()
            && copy.parent() == file.parent()
            && names.is_some_and(|(c, f)| util::is_suffixed(c, f, suffix))
            && copy.symlink_metadata().is_ok_and(|m| m.is_file())
    };
    let mut out = BTreeMap::new();
    // oldest first, so that the newest run counts
    for r in runs.iter().rev() {
        for c in &r.changes {
            let (appid, game, copy, reason) = match c {
                Change::SaveCopied {
                    appid,
                    game,
                    file,
                    kept: Some(k),
                    ..
                } if fits(k, file, ".before-ludusavi") => (appid, game, k, Reason::OldSave),
                Change::SaveUndone {
                    appid,
                    game,
                    file,
                    aside: Some(a),
                    ..
                } if fits(a, file, ".undone-") => (appid, game, a, Reason::UndoneSave),
                _ => continue,
            };
            let entry = (*appid, game.clone(), reason, time_of_run(r));
            out.insert(copy.clone(), entry);
        }
    }
    out
}

/// All of them; sizes are 0 without `sizes`, which can take a while.
pub fn list(sizes: bool) -> Result<Vec<Copy>> {
    list_of(&Steam::locate()?, &runlog::runs()?, sizes)
}

fn list_of(steam: &Steam, runs: &[Run], sizes: bool) -> Result<Vec<Copy>> {
    let mut out = Vec::new();
    let name = |appid: u64| steam.games.get(&appid).map(|g| g.name.clone());
    let needed = undo::kept_for_undo(runs);
    for lib in &steam.libs {
        let compatdata = lib.join("steamapps/compatdata");
        // A library that can't be read has nothing to show here; doctor says so.
        let dirs = doctor::compat_dirs(lib).unwrap_or_default();
        for l in dirs.iter().flat_map(|c| doctor::leftovers_of(c)) {
            let appid = appid_of(&compatdata, &l.path);
            out.push(Copy {
                appid,
                game: appid.and_then(name),
                installed: appid.is_some_and(|a| steam.games.contains_key(&a)),
                reason: reason(&l),
                time: time_in_name(&l.path),
                played_since: None,
                only_copy: matches!(l.advice, Advice::OnlyCopy(_)),
                for_undo: needed.contains(l.path.as_path()),
                bytes: 0,
                path: l.path,
            });
        }
    }
    for (path, (appid, game, reason, time)) in saves(runs) {
        out.push(Copy {
            appid: Some(appid),
            game: name(appid).or(Some(game)),
            installed: steam.games.contains_key(&appid),
            reason,
            time,
            played_since: None,
            only_copy: false,
            for_undo: needed.contains(path.as_path()),
            bytes: 0,
            path,
        });
    }
    let mut played: BTreeMap<u64, Option<i64>> = BTreeMap::new();
    for c in &mut out {
        if let (Some(id), Some(t)) = (c.appid, c.time) {
            let last = *played.entry(id).or_insert_with(|| last_played(steam, id));
            c.played_since = last.map(|last| last > t.timestamp());
        }
        if sizes {
            c.bytes = size(&c.path);
        }
    }
    out.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.path.cmp(&b.path)));
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct Report {
    pub exit_code: i32,
    pub interrupted: bool,
    /// Moved to the Trash: what, and where it is now.
    pub moved: Vec<(PathBuf, PathBuf)>,
    /// Not moved, and why.
    pub left: Vec<(PathBuf, Text)>,
}

/// Move these copies to the Trash. Anything that isn't a safety copy (any more), or may be the only
/// copy, stays.
pub fn clean_up(paths: &[PathBuf]) -> Result<Report> {
    let log = runlog::start("clean up");
    let result = clean_up_logged(paths);
    log.finish(result.as_ref().map_or(1, |r| r.exit_code));
    result
}

fn clean_up_logged(paths: &[PathBuf]) -> Result<Report> {
    if util::is_root() {
        bail!(Msg::NotAsRoot);
    }
    let mut out = Report {
        exit_code: 0,
        interrupted: false,
        moved: Vec::new(),
        left: Vec::new(),
    };
    let steam = Steam::locate()?;
    let runs = runlog::runs()?;
    ui::title("clean up");
    for path in paths {
        if util::interrupted() {
            ui::warn(Msg::Interrupted);
            out.interrupted = true;
            break;
        }
        // As it is now, not as it was when the list was shown.
        let now = list_of(&steam, &runs, false)?;
        let why = match now.iter().find(|c| c.path == *path) {
            None => Msg::CopyNotOne,
            Some(c) if c.only_copy => Msg::CopyOnlyOne,
            Some(c) => match trash::put(path) {
                Ok(to) => {
                    runlog::record(Change::Trashed {
                        game: c.game.clone().unwrap_or_default(),
                        appid: c.appid,
                        place: path.clone(),
                        moved_to: to.clone(),
                    });
                    ui::ok(Msg::CopyTrashed {
                        place: path.as_path().into(),
                    });
                    out.moved.push((path.clone(), to));
                    continue;
                }
                Err(why) => why,
            },
        };
        ui::skip(Text::list(
            Join::Causes,
            vec![util::tilde(path).into(), why.clone().into()],
        ));
        out.left.push((path.clone(), why.into()));
    }
    out.exit_code = match (out.interrupted, out.left.is_empty()) {
        (true, _) => 130,
        (false, done) => i32::from(!done),
    };
    Ok(out)
}

/// What a list shows: the game's name, else its number, else the place.
pub fn title(c: &Copy) -> String {
    match (&c.game, c.appid) {
        (Some(g), _) if !g.is_empty() => g.clone(),
        (_, Some(id)) => id.to_string(),
        _ => util::tilde(&c.path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "20260101-120000";

    fn put(p: &Path) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "12345").unwrap();
    }

    fn run(id: &str, changes: Vec<Change>) -> Run {
        Run {
            id: id.into(),
            header: runlog::Header {
                version: 1,
                nisse: "0".into(),
                command: "restore".into(),
                started: "2026-01-01T12:00:00+00:00".into(),
            },
            changes,
            end: None,
            damaged: 0,
        }
    }

    #[test]
    fn listed_with_reasons() {
        let t = tempfile::tempdir().unwrap();
        let lib = t.path().canonicalize().unwrap();
        let sa = lib.join("steamapps");
        let cd = sa.join("compatdata");
        fs::create_dir_all(&cd).unwrap();
        let acf = |id: u64, played: &str| {
            fs::write(
                sa.join(format!("appmanifest_{id}.acf")),
                format!(r#""AppState" {{ "appid" "{id}" "name" "G{id}" "installdir" "x" "LastPlayed" "{played}" }}"#),
            )
            .unwrap();
        };
        fs::write(sa.join("libraryfolders.vdf"), "").unwrap();
        acf(1, "4000000000");
        acf(2, "0");
        put(&cd.join("1/pfx/drive_c/x"));
        put(&cd.join(format!("1.before-umu-{T}/pfx/drive_c/x")));
        put(&cd.join(format!("1.failed-umu-{T}/x")));
        put(&cd.join(format!("1.undone-{T}-x/x")));
        put(&cd.join(format!("1/pfx/drive_c.no-casefold-{T}/x")));
        put(&cd.join(format!("2.before-umu-{T}/x"))); // nothing in its place
        put(&cd.join(format!("3.failed-umu-{T}/x"))); // not installed
        let dir = cd.join("1/pfx/drive_c");
        let file = dir.join("s.sav");
        for n in ["s.sav", "s.sav.before-ludusavi", "s.sav.undone-1", "other"] {
            put(&dir.join(n));
        }
        put(&lib.join("s.sav.before-ludusavi"));
        let saved = |kept: PathBuf| Change::SaveCopied {
            game: "Log".into(),
            appid: 1,
            file: file.clone(),
            kept: Some(kept),
            sha1: None,
        };
        let runs = [run(
            "1",
            vec![
                saved(dir.join("s.sav.before-ludusavi")),
                saved(dir.join("other")), // not a name Nisse gives
                saved(lib.join("s.sav.before-ludusavi")), // not next to the save
                saved(dir.join("s.sav.before-ludusavi-9")), // not there
                saved("/etc/passwd".into()),
                Change::SaveUndone {
                    run: "0".into(),
                    game: "Log".into(),
                    appid: 1,
                    file: file.clone(),
                    aside: Some(dir.join("s.sav.undone-1")),
                    back: None,
                },
            ],
        )];
        let all = list_of(&Steam::at(&lib), &runs, true).unwrap();
        let of = |r: Reason| {
            let mut found = all.iter().filter(|c| c.reason == r);
            let one = found.next().unwrap().clone();
            assert!(found.next().is_none() || r == Reason::Unneeded || r == Reason::OldFolder);
            one
        };
        assert_eq!(all.len(), 8, "{all:#?}");
        assert!(all.iter().all(|c| c.bytes >= 5));
        for r in [Reason::UndoneFolder, Reason::OldFileNames] {
            let c = of(r);
            assert_eq!((c.appid, c.installed, c.only_copy), (Some(1), true, false));
            assert_eq!(c.played_since, Some(true));
        }
        assert!(of(Reason::OldSave).for_undo && !of(Reason::UndoneSave).for_undo);
        let only: Vec<_> = all.iter().filter(|c| c.only_copy).collect();
        assert_eq!((only.len(), only[0].appid), (1, Some(2)));
        assert_eq!(only[0].played_since, None, "never started");
        let gone = all.iter().find(|c| c.appid == Some(3)).unwrap();
        assert!(!gone.installed && title(gone) == "3");
    }
}
