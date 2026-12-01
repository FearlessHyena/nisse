//! `undo`: put back the saves that a restore replaced, using the run log.
//!
//! Only files that are still exactly what the restore put there are touched (compared by SHA-1), so
//! progress made since is never lost. The restored file is set aside, the kept one is moved back;
//! nothing is deleted or overwritten.

use crate::cloud::sha1;
use crate::msg::Msg;
use crate::report::{Join, Text, Tone};
use crate::runlog::{self, Change, Run};
use crate::{ui, util};
use anyhow::{Result, bail};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub struct Options {
    /// Run to undo, as `history` shows it.
    pub run: String,
    pub apply: bool,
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
    kept.parent() == file.parent()
        && k.to_string_lossy()
            .starts_with(&format!("{}.before-ludusavi", f.to_string_lossy()))
}

/// Do it. Returns where the restored file was set aside, if there was one.
fn carry_out(
    plan: &Plan,
    file: &Path,
    kept: Option<&Path>,
) -> std::result::Result<Option<PathBuf>, Msg> {
    let aside = match plan {
        Plan::Swap | Plan::SetAside => {
            let aside = util::unique(util::with_suffix(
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
    let log = runlog::start("undo");
    let result = run_logged(o);
    log.finish(result.as_ref().map_or(1, |code| *code));
    result
}

fn run_logged(o: &Options) -> Result<i32> {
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
    let (mut done, mut left, mut saves) = (0u64, 0u64, 0u64);
    // Newest change first, so that steps on top of each other come off in the right order.
    for change in run.changes.iter().rev() {
        if util::interrupted() {
            ui::warn(Msg::Interrupted);
            return Ok(130);
        }
        let Change::SaveCopied {
            game,
            appid,
            file,
            kept,
            sha1,
        } = change
        else {
            continue;
        };
        saves += 1;
        let name: Text = Msg::UndoFile {
            game: game.clone(),
            file: file.as_path().into(),
        }
        .into();
        if undone.contains(&(file.as_path(), kept.as_deref())) {
            ui::same(Text::list(
                Join::Wide,
                vec![name, Text::from(Msg::UndoAlready).tone(Tone::Faint)],
            ));
            continue;
        }
        let plan = plan(file, kept.as_deref(), sha1.as_deref());
        let what = match &plan {
            Plan::Leave(why) => {
                left += 1;
                ui::skip(Text::list(
                    Join::Wide,
                    vec![name, Text::from(why.clone()).tone(Tone::Faint)],
                ));
                continue;
            }
            Plan::Nothing => {
                ui::same(Text::list(
                    Join::Wide,
                    vec![name, Text::from(Msg::UndoNothingThere).tone(Tone::Faint)],
                ));
                continue;
            }
            Plan::Swap => Msg::UndoSwap,
            Plan::SetAside => Msg::UndoSetAside,
            Plan::MoveBack => Msg::UndoMoveBack,
        };
        if !o.apply {
            ui::step(name);
            ui::detail(what);
            done += 1;
            continue;
        }
        match carry_out(&plan, file, kept.as_deref()) {
            Ok(aside) => {
                runlog::record(Change::SaveUndone {
                    run: run.id.clone(),
                    game: game.clone(),
                    appid: *appid,
                    file: file.clone(),
                    aside: aside.clone(),
                    back: kept.clone(),
                });
                ui::ok(name);
                ui::detail(what);
                if let Some(a) = aside {
                    ui::detail(Msg::HistoryKeptAt {
                        place: a.as_path().into(),
                    });
                }
                done += 1;
            }
            Err(e) => {
                ui::fail(Text::list(Join::Causes, vec![name, e.into()]));
                left += 1;
            }
        }
    }
    let others = run.changes.len() as u64 - saves;
    if others > 0 {
        ui::info(Msg::UndoOthers { changes: others });
    }
    ui::gap();
    ui::rule();
    if saves == 0 {
        ui::line(Msg::UndoNoSaves);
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
    Ok(i32::from(left > 0))
}

/// What an earlier undo of this run already put back: file and kept copy. (One run can have changed the
/// same file twice, each time keeping another copy.)
fn undone_files<'a>(runs: &'a [Run], id: &str) -> HashSet<(&'a Path, Option<&'a Path>)> {
    runs.iter()
        .flat_map(|r| &r.changes)
        .filter_map(|c| match c {
            Change::SaveUndone {
                run, file, back, ..
            } if run == id => Some((file.as_path(), back.as_deref())),
            _ => None,
        })
        .collect()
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
    fn failed_move_leaves_the_restored_file_in_place() {
        let t = setup();
        fs::remove_file(&t.kept).unwrap(); // gone between planning and doing
        let e = carry_out(&Plan::Swap, &t.file, Some(&t.kept)).unwrap_err();
        assert!(matches!(e, Msg::UndoNotMovedBack { .. }));
        assert_eq!(read(&t.file), "new");
    }
}
