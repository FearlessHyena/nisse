//! `undo`: put back the saves that a restore replaced, using the run log.
//!
//! Only files that are still exactly what the restore put there are touched (compared by SHA-1), so
//! progress made since is never lost. The restored file is set aside, the kept one is moved back;
//! nothing is deleted or overwritten.
//!
//! With `folders` also the Windows folders that a run set aside (a new prefix, casefold): the current one
//! is set aside as a whole, the kept one is moved back.

use crate::cloud::sha1;
use crate::msg::Msg;
use crate::report::{Join, Text, Tone};
use crate::runlog::{self, Change, Run};
use crate::{ui, util};
use anyhow::{Result, bail};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub struct Options {
    /// Run to undo, as `history` shows it.
    pub run: String,
    /// Only this game's saves.
    pub only: Option<u64>,
    /// Also put back folders that were set aside.
    pub folders: bool,
    pub apply: bool,
}

/// What happened (or would happen) to one restored file.
#[derive(Debug, Clone, PartialEq)]
pub struct FileReport {
    pub game: String,
    /// `file` is a folder.
    pub folder: bool,
    pub file: PathBuf,
    pub outcome: Outcome,
    pub what: Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Undone, or would be.
    Undone,
    /// Nothing to do: already undone or gone.
    Already,
    /// Not touched, `what` says why.
    Left,
    /// It went wrong, `what` says how.
    Failed,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub exit_code: i32,
    pub applied: bool,
    pub interrupted: bool,
    pub files: Vec<FileReport>,
    /// Changes of the run that aren't saves; they stay.
    pub others: u64,
}

/// What can be done about one restored file.
#[derive(Debug, PartialEq)]
enum Plan {
    /// Set the restored file aside and move the kept one back.
    Swap,
    /// There was no file before: only set the restored one aside.
    SetAside,
    /// The restored file is gone: only move the kept one back.
    MoveBack,
    /// Already as it was before the restore.
    Nothing,
    /// Not touched, and why.
    Leave(Msg),
}

fn plan(file: &Path, kept: Option<&Path>, recorded: Option<&str>) -> Plan {
    if !file.is_absolute() || kept.is_some_and(|k| !belongs_to(k, file)) {
        return Plan::Leave(Msg::UndoLogOdd);
    }
    let is_file = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_file());
    let there = |p: &Path| p.symlink_metadata().is_ok();
    if kept.is_some_and(|k| !there(k)) {
        return Plan::Leave(Msg::UndoKeptMissing);
    }
    if !there(file) {
        return match kept {
            Some(_) => Plan::MoveBack,
            None => Plan::Nothing,
        };
    }
    let Some(recorded) = recorded else {
        return Plan::Leave(Msg::UndoNoFingerprint);
    };
    if !is_file(file) {
        return Plan::Leave(Msg::UndoChanged);
    }
    match sha1(file) {
        Ok(now) if now != recorded => Plan::Leave(Msg::UndoChanged),
        Ok(_) if kept.is_some() => Plan::Swap,
        Ok(_) => Plan::SetAside,
        Err(e) => Plan::Leave(Msg::UndoUnreadable {
            error: e.to_string(),
        }),
    }
}

/// `kept` is next to `file` and named like a kept copy of it.
fn belongs_to(kept: &Path, file: &Path) -> bool {
    let (Some(k), Some(f)) = (kept.file_name(), file.file_name()) else {
        return false;
    };
    kept.parent() == file.parent() && util::is_suffixed(k, f, ".before-ludusavi")
}

/// Names that a run gives to a folder it sets aside.
const FOLDER_KEPT: &[&str] = &[".before-umu-", ".no-casefold-"];

/// The folder change in `c` that can be undone: game, place and what was kept.
fn folder_change(c: &Change) -> Option<(&str, u64, &Path, Option<&Path>)> {
    match c {
        Change::PrefixCreated {
            game,
            appid,
            place,
            kept,
        } => Some((game, *appid, place, kept.as_deref())),
        Change::CasefoldFixed {
            game,
            appid,
            place,
            kept,
        } => Some((game, *appid, place, Some(kept))),
        _ => None,
    }
}

/// The newest run after `run` that changed the same folder and wasn't undone. (`runs` is newest first.)
fn changed_later<'a>(runs: &'a [Run], run: &Run, place: &Path) -> Option<&'a Run> {
    let mut later = runs.iter().take_while(|r| r.id != run.id);
    later.find(|r| {
        let undone = undone_files(runs, &r.id);
        let mut changes = r.changes.iter().filter_map(folder_change);
        changes.any(|(.., p, k)| p == place && !undone.contains(&(p, k)))
    })
}

fn plan_folder(runs: &[Run], run: &Run, place: &Path, kept: Option<&Path>) -> Plan {
    let Some(kept) = kept else {
        return Plan::Leave(Msg::UndoFolderWasNew);
    };
    let fits = || {
        let (k, p) = (kept.file_name()?, place.file_name()?);
        let named = |s: &&str| util::is_suffixed(k, p, s);
        (kept.parent() == place.parent() && FOLDER_KEPT.iter().any(named)).then_some(())
    };
    if !place.is_absolute() || fits().is_none() {
        return Plan::Leave(Msg::UndoLogOdd);
    }
    if let Some(r) = changed_later(runs, run, place) {
        return Plan::Leave(Msg::UndoFolderNewerFirst { run: r.id.clone() });
    }
    let is_dir = |p: &Path| p.symlink_metadata().map(|m| m.is_dir());
    match (is_dir(kept), is_dir(place)) {
        (Err(_), _) => Plan::Leave(Msg::UndoKeptMissing),
        (Ok(true), Ok(true)) => Plan::Swap,
        (Ok(true), Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Plan::MoveBack,
        _ => Plan::Leave(Msg::UndoFolderOdd),
    }
}

/// Do it. Returns where the restored file was set aside, if there was one.
fn carry_out(
    plan: &Plan,
    file: &Path,
    kept: Option<&Path>,
) -> std::result::Result<Option<PathBuf>, Msg> {
    let aside = match plan {
        Plan::Swap | Plan::SetAside => {
            let aside = util::unique(util::with_suffix_short(
                file,
                &format!(".undone-{}", util::stamp()),
            ));
            util::rename(file, &aside).map_err(|e| Msg::UndoNotSetAside {
                error: e.to_string(),
            })?;
            Some(aside)
        }
        _ => None,
    };
    if let (Plan::Swap | Plan::MoveBack, Some(kept)) = (plan, kept)
        && let Err(e) = util::rename(kept, file)
    {
        let error = e.to_string();
        return Err(match &aside {
            None => Msg::UndoNotMovedBack { error },
            Some(a) => match util::rename(a, file) {
                Ok(()) => Msg::UndoNotMovedBack { error },
                Err(back) => Msg::UndoHalfDone {
                    error,
                    place: a.as_path().into(),
                    problem: back.to_string(),
                },
            },
        });
    }
    Ok(aside)
}

pub fn run(o: &Options) -> Result<i32> {
    Ok(run_report(o)?.exit_code)
}

/// Like `run`, with the result as data. Messages are sent as usual.
pub fn run_report(o: &Options) -> Result<Report> {
    let log = runlog::start("undo");
    let result = run_logged(o);
    log.finish(result.as_ref().map_or(1, |r| r.exit_code));
    result
}

fn run_logged(o: &Options) -> Result<Report> {
    if util::is_root() {
        bail!(Msg::NotAsRoot);
    }
    if o.apply && util::steam_running() {
        bail!(Msg::SteamRunning);
    }
    if o.apply && util::wineserver_running() {
        bail!(Msg::WineserverRunning);
    }
    let runs = runlog::runs()?;
    let Some(run) = runs.iter().find(|r| r.id == o.run) else {
        bail!(Msg::HistoryNoSuchRun { run: o.run.clone() });
    };
    if run.is_newer() {
        bail!(Msg::UndoNewerNisse);
    }
    ui::title("undo");
    ui::kv(Msg::ColumnRun, &run.id);
    ui::kv(Msg::ColumnCommand, &run.header.command);
    ui::kv(
        Msg::LabelMode,
        if o.apply {
            Text::from(Msg::ModeApply).tone(Tone::Good)
        } else {
            ui::dry_run()
        },
    );
    ui::gap();
    let undone = undone_files(&runs, &run.id);
    let mut files: Vec<FileReport> = Vec::new();
    let mut saves = 0u64;
    let report = |exit_code, files, others| Report {
        exit_code,
        applied: o.apply,
        interrupted: exit_code == 130,
        files,
        others,
    };
    let save = |c: &&Change| {
        matches!(c, Change::SaveCopied { .. }) || (o.folders && folder_change(c).is_some())
    };
    let wanted = |c: &&Change| o.only.is_none() || c.appid() == o.only;
    let others = run
        .changes
        .iter()
        .filter(wanted)
        .filter(|c| !save(c))
        .count() as u64;
    // Newest change first, so that steps on top of each other come off in the right order.
    for change in run.changes.iter().filter(wanted).rev() {
        if util::interrupted() {
            ui::warn(Msg::Interrupted);
            return Ok(report(130, files, others));
        }
        let (game, appid, file, kept, sha1, folder) = match (change, folder_change(change)) {
            (
                Change::SaveCopied {
                    game,
                    appid,
                    file,
                    kept,
                    sha1,
                },
                _,
            ) => (
                game.as_str(),
                *appid,
                file.as_path(),
                kept.as_deref(),
                sha1.as_deref(),
                false,
            ),
            (_, Some((game, appid, place, kept))) if o.folders => {
                (game, appid, place, kept, None, true)
            }
            _ => continue,
        };
        saves += 1;
        let mut note = |outcome, what: Text| {
            files.push(FileReport {
                game: game.to_string(),
                folder,
                file: file.to_path_buf(),
                outcome,
                what,
            });
        };
        let name: Text = Msg::UndoFile {
            game: game.to_string(),
            file: file.into(),
        }
        .into();
        if undone.contains(&(file, kept)) {
            note(Outcome::Already, Msg::UndoAlready.into());
            ui::same(Text::list(
                Join::Wide,
                vec![name, Text::from(Msg::UndoAlready).tone(Tone::Faint)],
            ));
            continue;
        }
        let plan = match folder {
            true => plan_folder(&runs, run, file, kept),
            false => plan(file, kept, sha1),
        };
        let what = match &plan {
            Plan::Leave(why) => {
                note(Outcome::Left, why.clone().into());
                ui::skip(Text::list(
                    Join::Wide,
                    vec![name, Text::from(why.clone()).tone(Tone::Faint)],
                ));
                continue;
            }
            Plan::Nothing => {
                note(Outcome::Already, Msg::UndoNothingThere.into());
                ui::same(Text::list(
                    Join::Wide,
                    vec![name, Text::from(Msg::UndoNothingThere).tone(Tone::Faint)],
                ));
                continue;
            }
            Plan::Swap if folder => Msg::UndoFolderSwap,
            Plan::MoveBack if folder => Msg::UndoFolderMoveBack,
            Plan::Swap => Msg::UndoSwap,
            Plan::SetAside => Msg::UndoSetAside,
            Plan::MoveBack => Msg::UndoMoveBack,
        };
        if !o.apply {
            note(Outcome::Undone, what.clone().into());
            ui::step(name);
            ui::detail(what);
            continue;
        }
        match carry_out(&plan, file, kept) {
            Ok(aside) => {
                let (run, game) = (run.id.clone(), game.to_string());
                let place = file.to_path_buf();
                runlog::record(match kept {
                    Some(back) if folder => Change::FolderUndone {
                        run,
                        game,
                        appid,
                        place,
                        aside: aside.clone(),
                        back: back.to_path_buf(),
                    },
                    back => Change::SaveUndone {
                        run,
                        game,
                        appid,
                        file: place,
                        aside: aside.clone(),
                        back: back.map(Path::to_path_buf),
                    },
                });
                note(Outcome::Undone, what.clone().into());
                ui::ok(name);
                ui::detail(what);
                if let Some(a) = aside {
                    ui::detail(Msg::HistoryKeptAt {
                        place: a.as_path().into(),
                    });
                }
            }
            Err(e) => {
                note(Outcome::Failed, e.clone().into());
                ui::fail(Text::list(Join::Causes, vec![name, e.into()]));
            }
        }
    }
    let count = |f: fn(Outcome) -> bool| files.iter().filter(|x| f(x.outcome)).count() as u64;
    let done = count(|x| x == Outcome::Undone);
    let left = count(|x| matches!(x, Outcome::Left | Outcome::Failed));
    if others > 0 {
        ui::info(Msg::UndoOthers { changes: others });
    }
    ui::gap();
    ui::rule();
    if saves == 0 {
        ui::line(if o.folders {
            Msg::UndoNoFolders
        } else {
            Msg::UndoNoSaves
        });
    } else {
        ui::line(if o.apply {
            Msg::UndoSummary { done, left }
        } else {
            Msg::UndoWould { done, left }
        });
        if !o.apply && done > 0 {
            let option = "--apply".to_string();
            ui::next(Text::from(Msg::UndoAddApply { option }).mark("option", Tone::Strong));
        }
    }
    ui::gap();
    Ok(report(i32::from(left > 0), files, others))
}

/// How many saves of this run (and this game, if given) weren't undone yet, going by the run log.
pub fn open_saves(undone: &Undone, run: &Run, only: Option<u64>) -> usize {
    let undone = undone.of(&run.id);
    let wanted = |c: &&Change| only.is_none() || c.appid() == only;
    let saves = run.changes.iter().filter(wanted).filter(|c| match c {
        Change::SaveCopied { file, kept, .. } => {
            !undone.contains(&(file.as_path(), kept.as_deref()))
        }
        _ => false,
    });
    saves.count()
}

/// How many folders that this run set aside weren't put back yet.
pub fn open_folders(undone: &Undone, run: &Run, only: Option<u64>) -> usize {
    let undone = undone.of(&run.id);
    let wanted = |c: &&Change| only.is_none() || c.appid() == only;
    let folders = run.changes.iter().filter(wanted).filter_map(folder_change);
    folders
        .filter(|(.., place, kept)| kept.is_some() && !undone.contains(&(place, *kept)))
        .count()
}

/// Everything kept that an undo would put back.
pub(crate) fn kept_for_undo(runs: &[Run]) -> HashSet<&Path> {
    let mut out = HashSet::new();
    let all = Undone::new(runs);
    for r in runs {
        let undone = all.of(&r.id);
        for c in &r.changes {
            let (place, kept) = match (c, folder_change(c)) {
                (Change::SaveCopied { file, kept, .. }, _) => (file.as_path(), kept.as_deref()),
                (_, Some((.., place, kept))) => (place, kept),
                _ => continue,
            };
            if let Some(k) = kept.filter(|_| !undone.contains(&(place, kept))) {
                out.insert(k);
            }
        }
    }
    out
}

/// File (or folder) and kept copy that an undo put back.
type Back<'a> = (&'a Path, Option<&'a Path>);

/// What earlier undos put back, for every run, from one pass over the history (asking per run would go
/// through all runs each time).
#[derive(Default)]
pub struct Undone<'a>(HashMap<&'a str, HashSet<Back<'a>>>);

impl<'a> Undone<'a> {
    pub fn new(runs: &'a [Run]) -> Undone<'a> {
        let mut all: HashMap<&str, HashSet<Back>> = HashMap::new();
        for c in runs.iter().flat_map(|r| &r.changes) {
            let (run, back) = match c {
                Change::SaveUndone {
                    run, file, back, ..
                } => (run, (file.as_path(), back.as_deref())),
                Change::FolderUndone {
                    run, place, back, ..
                } => (run, (place.as_path(), Some(back.as_path()))),
                _ => continue,
            };
            all.entry(run.as_str()).or_default().insert(back);
        }
        Undone(all)
    }

    /// What was put back of this run. (One run can have changed the same file twice, each time keeping
    /// another copy.)
    fn of(&self, id: &str) -> HashSet<Back<'a>> {
        self.0.get(id).cloned().unwrap_or_default()
    }
}

/// What an earlier undo of this run already put back: file and kept copy.
fn undone_files<'a>(runs: &'a [Run], id: &str) -> HashSet<Back<'a>> {
    Undone::new(runs).of(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct T {
        _dir: tempfile::TempDir,
        file: PathBuf,
        kept: PathBuf,
        sha: String,
    }

    /// A restored file ("new") and the kept one ("old").
    fn setup() -> T {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("s.sav");
        let kept = dir.path().join("s.sav.before-ludusavi");
        fs::write(&file, "new").unwrap();
        fs::write(&kept, "old").unwrap();
        let sha = sha1(&file).unwrap();
        T {
            _dir: dir,
            file,
            kept,
            sha,
        }
    }

    fn read(p: &Path) -> String {
        fs::read_to_string(p).unwrap()
    }

    #[test]
    fn puts_the_kept_file_back() {
        let t = setup();
        let p = plan(&t.file, Some(&t.kept), Some(&t.sha));
        assert_eq!(p, Plan::Swap);
        let aside = carry_out(&p, &t.file, Some(&t.kept)).unwrap().unwrap();
        assert_eq!((read(&t.file), read(&aside)), ("old".into(), "new".into()));
        assert!(!t.kept.exists());
    }

    #[test]
    fn new_files_are_only_set_aside() {
        let t = setup();
        let p = plan(&t.file, None, Some(&t.sha));
        assert_eq!(p, Plan::SetAside);
        let aside = carry_out(&p, &t.file, None).unwrap().unwrap();
        assert!(!t.file.exists());
        assert_eq!(read(&aside), "new");
    }

    #[test]
    fn changed_files_are_left_alone() {
        let t = setup();
        fs::write(&t.file, "played").unwrap();
        let p = |sha| plan(&t.file, Some(&t.kept), sha);
        assert_eq!(p(Some(&*t.sha)), Plan::Leave(Msg::UndoChanged));
        assert_eq!(p(None), Plan::Leave(Msg::UndoNoFingerprint));
        fs::remove_file(&t.file).unwrap();
        std::os::unix::fs::symlink(&t.kept, &t.file).unwrap();
        assert_eq!(p(Some(&*t.sha)), Plan::Leave(Msg::UndoChanged));
    }

    #[test]
    fn missing_files() {
        let t = setup();
        fs::remove_file(&t.file).unwrap();
        let p = plan(&t.file, Some(&t.kept), Some(&t.sha));
        assert_eq!(p, Plan::MoveBack);
        assert_eq!(carry_out(&p, &t.file, Some(&t.kept)).unwrap(), None);
        assert_eq!(read(&t.file), "old");
        let t = setup();
        fs::remove_file(&t.kept).unwrap();
        assert_eq!(
            plan(&t.file, Some(&t.kept), Some(&t.sha)),
            Plan::Leave(Msg::UndoKeptMissing)
        );
        fs::remove_file(&t.file).unwrap();
        assert_eq!(plan(&t.file, None, Some(&t.sha)), Plan::Nothing);
    }

    #[test]
    fn undone_means_this_copy() {
        use crate::runlog::Header;
        let run = Run {
            id: "u".into(),
            header: Header {
                version: 1,
                nisse: "0".into(),
                command: "undo".into(),
                started: "x".into(),
            },
            changes: vec![Change::SaveUndone {
                run: "r".into(),
                game: "G".into(),
                appid: 1,
                file: "/s".into(),
                aside: None,
                back: Some("/s.before-ludusavi-2".into()),
            }],
            end: None,
            damaged: 0,
        };
        let runs = [run];
        let undone = undone_files(&runs, "r");
        let has = |kept: &str| undone.contains(&(Path::new("/s"), Some(Path::new(kept))));
        assert!(has("/s.before-ludusavi-2"));
        assert!(
            !has("/s.before-ludusavi"),
            "the other copy isn't undone yet"
        );
        assert!(undone_files(&runs, "other").is_empty());
    }

    #[test]
    fn paths_must_fit_together() {
        let t = setup();
        for kept in ["/etc/passwd", "/tmp/s.sav.before-ludusavi"] {
            assert_eq!(
                plan(&t.file, Some(Path::new(kept)), Some(&t.sha)),
                Plan::Leave(Msg::UndoLogOdd)
            );
        }
        assert_eq!(
            plan(&t.file, Some(&t.file), Some(&t.sha)),
            Plan::Leave(Msg::UndoLogOdd)
        );
        assert_eq!(
            plan(Path::new("s.sav"), None, None),
            Plan::Leave(Msg::UndoLogOdd)
        );
    }

    #[test]
    fn folders() {
        let t = tempfile::tempdir().unwrap();
        let place = t.path().join("10");
        let kept = t.path().join("10.before-umu-20260101-000000");
        let run = |id: &str, changes| Run {
            id: id.into(),
            header: runlog::Header {
                version: 1,
                nisse: "0".into(),
                command: "prefix create".into(),
                started: String::new(),
            },
            changes,
            end: None,
            damaged: 0,
        };
        let created = |kept: Option<&Path>| Change::PrefixCreated {
            game: "G".into(),
            appid: 10,
            place: place.clone(),
            kept: kept.map(Path::to_path_buf),
        };
        let one = run("1", vec![created(Some(&kept))]);
        let plan = |runs: &[Run], kept: Option<&Path>| plan_folder(runs, &one, &place, kept);
        let runs = [one.clone()];
        assert_eq!(plan(&runs, Some(&kept)), Plan::Leave(Msg::UndoKeptMissing));
        fs::create_dir(&kept).unwrap();
        assert_eq!(plan(&runs, Some(&kept)), Plan::MoveBack);
        fs::create_dir(&place).unwrap();
        assert_eq!(plan(&runs, Some(&kept)), Plan::Swap);
        assert_eq!(plan(&runs, None), Plan::Leave(Msg::UndoFolderWasNew));
        for odd in ["/etc", "11.before-umu-1", "10.else-1", "x/10.before-umu-1"] {
            let odd = t.path().join(odd);
            assert_eq!(plan(&runs, Some(&odd)), Plan::Leave(Msg::UndoLogOdd));
        }
        assert_eq!(
            (
                open_folders(&Undone::new(&runs), &one, None),
                open_folders(&Undone::new(&runs), &one, Some(9))
            ),
            (1, 0)
        );

        // a later run, until it is undone
        let two = run("2", vec![created(Some(&t.path().join("10.before-umu-2")))]);
        let runs = [two.clone(), one.clone()];
        let newer = Msg::UndoFolderNewerFirst { run: "2".into() };
        assert_eq!(plan(&runs, Some(&kept)), Plan::Leave(newer));
        let undone = Change::FolderUndone {
            run: "2".into(),
            game: "G".into(),
            appid: 10,
            place: place.clone(),
            aside: None,
            back: t.path().join("10.before-umu-2"),
        };
        let runs = [run("3", vec![undone]), two, one.clone()];
        assert_eq!(plan(&runs, Some(&kept)), Plan::Swap);

        fs::remove_dir(&place).unwrap();
        std::os::unix::fs::symlink(&kept, &place).unwrap();
        assert_eq!(plan(&runs, Some(&kept)), Plan::Leave(Msg::UndoFolderOdd));
    }

    #[test]
    fn failed_move_leaves_the_restored_file_in_place() {
        let t = setup();
        fs::remove_file(&t.kept).unwrap(); // gone between planning and doing
        let e = carry_out(&Plan::Swap, &t.file, Some(&t.kept)).unwrap_err();
        assert!(matches!(e, Msg::UndoNotMovedBack { .. }));
        assert_eq!(read(&t.file), "new");
    }
}
