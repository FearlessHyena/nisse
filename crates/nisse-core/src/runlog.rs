//! Run log: what each run changed and where the kept copies are. History, undo and Activity build on
//! it. One file per run in `~/.local/state/nisse/runs`, one JSON object per line: a header, one line
//! per change (written right after it happened), and an end line. A run that changes nothing leaves
//! no file. Nisse never deletes these files.

use crate::msg::Msg;
use crate::report::{Join, Text};
use crate::{ui, util};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// Goes up if old programs would misread newer files. New kinds of changes don't need that.
const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Change {
    /// A save was restored. `kept` = the file that was there before; `sha1` = of the restored file,
    /// to notice whether it was changed since (e.g. by playing).
    SaveCopied {
        game: String,
        appid: u64,
        file: PathBuf,
        kept: Option<PathBuf>,
        sha1: Option<String>,
    },
    PrefixCreated {
        game: String,
        appid: u64,
        place: PathBuf,
        kept: Option<PathBuf>,
    },
    /// Creating a prefix failed; the half-made one was moved here.
    PrefixFailed {
        appid: u64,
        place: PathBuf,
        moved_to: PathBuf,
    },
    /// A folder that was set aside could not be put back.
    LeftAside {
        appid: u64,
        place: PathBuf,
        kept: PathBuf,
    },
    CasefoldFixed {
        game: String,
        appid: u64,
        place: PathBuf,
        kept: PathBuf,
    },
    GameCopied {
        game: String,
        appid: u64,
        folder: PathBuf,
        manifest: PathBuf,
    },
    /// A compatibility tool was chosen for a game in Steam's settings (`file`, config.vdf); `kept` = the
    /// settings as they were before.
    ToolChosen {
        game: String,
        appid: u64,
        tool: String,
        file: PathBuf,
        kept: PathBuf,
    },
    /// A restored save was undone: `aside` = where the restored file is now, `back` = where the older
    /// file was kept until then.
    SaveUndone {
        run: String,
        game: String,
        appid: u64,
        file: PathBuf,
        aside: Option<PathBuf>,
        back: Option<PathBuf>,
    },
    /// The Windows folder (or drive_c) from before run `run` was put back: `aside` = where the newer one
    /// is now, `back` = where the older one was kept until then.
    FolderUndone {
        run: String,
        game: String,
        appid: u64,
        place: PathBuf,
        aside: Option<PathBuf>,
        back: PathBuf,
    },
    /// A safety copy was moved to the Trash.
    Trashed {
        game: String,
        appid: Option<u64>,
        place: PathBuf,
        moved_to: PathBuf,
    },
    /// Written by a newer Nisse.
    #[serde(other)]
    Unknown,
}

impl Change {
    /// The game it belongs to.
    pub fn appid(&self) -> Option<u64> {
        match self {
            Change::SaveCopied { appid, .. }
            | Change::PrefixCreated { appid, .. }
            | Change::PrefixFailed { appid, .. }
            | Change::LeftAside { appid, .. }
            | Change::CasefoldFixed { appid, .. }
            | Change::GameCopied { appid, .. }
            | Change::ToolChosen { appid, .. }
            | Change::FolderUndone { appid, .. }
            | Change::SaveUndone { appid, .. } => Some(*appid),
            Change::Trashed { appid, .. } => *appid,
            Change::Unknown => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub version: u32,
    pub nisse: String,
    pub command: String,
    /// Local time with its offset (RFC 3339).
    pub started: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct End {
    pub finished: String,
    pub exit_code: i32,
}

/// A run as read from its file.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// Name of the file without ".jsonl".
    pub id: String,
    pub header: Header,
    pub changes: Vec<Change>,
    /// None: stopped without an end (crash, power cut) or still running.
    pub end: Option<End>,
    /// Lines that couldn't be read, e.g. the last one after a power cut.
    pub damaged: usize,
}

impl Run {
    /// Written in a newer format, so its changes weren't read.
    pub fn is_newer(&self) -> bool {
        self.header.version > VERSION
    }
}

struct Current {
    command: &'static str,
    file: Option<fs::File>,
    /// As in `Run::id`; set with the file.
    id: Option<String>,
    /// Writing failed; said so once.
    broken: bool,
}

thread_local! {
    static CURRENT: RefCell<Option<Current>> = const { RefCell::new(None) };
}

/// The run of this thread; ends when dropped.
pub(crate) struct Guard {
    owner: bool,
}

/// Start a run. Inside another one (restore creating a prefix) changes belong to that one.
pub(crate) fn start(command: &'static str) -> Guard {
    CURRENT.with_borrow_mut(|c| {
        let owner = c.is_none();
        if owner {
            util::reset_interrupted();
            *c = Some(Current {
                command,
                file: None,
                id: None,
                broken: false,
            });
        }
        Guard { owner }
    })
}

impl Guard {
    pub(crate) fn finish(self, exit_code: i32) {
        if !self.owner {
            return;
        }
        let end = End {
            finished: now(),
            exit_code,
        };
        let result = CURRENT.with_borrow_mut(|c| match c {
            Some(Current {
                file: Some(f),
                broken: false,
                ..
            }) => write_line(f, &end).and_then(|()| Ok(f.sync_all()?)),
            _ => Ok(()),
        });
        if let Err(e) = result {
            warn(&e);
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if self.owner {
            CURRENT.set(None);
        }
    }
}

/// Id of this thread's run, once it has changed something.
pub(crate) fn current_id() -> Option<String> {
    CURRENT.with_borrow(|c| c.as_ref()?.id.clone())
}

/// Note a change that just happened. Never stops the run: if it can't be written, that is said once.
pub(crate) fn record(change: Change) {
    let noting = CURRENT.with_borrow(|c| c.as_ref().is_some_and(|c| !c.broken));
    if !noting {
        return;
    }
    // A path that isn't text can't be noted: that line is missing, the next ones aren't.
    let line = match line(&change) {
        Ok(line) => line,
        Err(e) => {
            ui::warn(Text::list(
                Join::Causes,
                vec![Msg::RunLogChangeSkipped.into(), (&e).into()],
            ));
            return;
        }
    };
    let result = CURRENT.with_borrow_mut(|c| {
        let Some(c) = c else { return Ok(()) };
        let result = (|| {
            if c.file.is_none() {
                let (file, id) = create(&dir()?, c.command)?;
                c.file = Some(file);
                c.id = Some(id);
            }
            match &mut c.file {
                Some(f) => Ok(f.write_all(&line)?),
                None => Ok(()),
            }
        })();
        c.broken = result.is_err();
        result
    });
    if let Err(e) = result {
        warn(&e);
    }
}

fn warn(e: &anyhow::Error) {
    ui::warn(Text::list(
        Join::Causes,
        vec![Msg::RunLogNotWritten.into(), e.into()],
    ));
}

fn now() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, false)
}

pub fn dir() -> Result<PathBuf> {
    Ok(util::state_dir()?.join("runs"))
}

/// A new file that only the user can read (paths and game names are nobody else's business).
fn create(dir: &Path, command: &str) -> Result<(fs::File, String)> {
    let writing = |p: &Path| Msg::Writing { file: p.into() };
    let mut builder = fs::DirBuilder::new();
    builder
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .with_context(|| writing(dir))?;
    let name = format!("{}-{}", util::stamp(), command.replace(' ', "-"));
    let mut n = 1;
    loop {
        let id = match n {
            1 => name.clone(),
            n => format!("{name}-{n}"),
        };
        let path = dir.join(format!("{id}.jsonl"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(mut f) => {
                let header = Header {
                    version: VERSION,
                    nisse: env!("CARGO_PKG_VERSION").into(),
                    command: command.into(),
                    started: now(),
                };
                write_line(&mut f, &header).with_context(|| writing(&path))?;
                return Ok((f, id));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 1000 => n += 1,
            Err(e) => return Err(e).with_context(|| writing(&path)),
        }
    }
}

/// One write per line, so a stop in between leaves at most one incomplete line.
fn write_line(f: &mut fs::File, value: &impl Serialize) -> Result<()> {
    Ok(f.write_all(&line(value)?)?)
}

fn line(value: &impl Serialize) -> Result<Vec<u8>> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    Ok(line)
}

/// All runs, newest first. Files that aren't run logs are left out.
pub fn runs() -> Result<Vec<Run>> {
    runs_in(&dir()?)
}

fn runs_in(dir: &Path) -> Result<Vec<Run>> {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| Msg::Reading { file: dir.into() }),
    };
    let mut out: Vec<Run> = rd.flatten().filter_map(|e| read(&e.path())).collect();
    newest_first(&mut out);
    Ok(out)
}

/// By the time they started, not by name: names only have seconds, and in local time they go back an hour
/// in autumn. (Older logs have seconds only; those of the same second are sorted by name.)
fn newest_first(runs: &mut [Run]) {
    let key = |r: &Run| {
        let started = chrono::DateTime::parse_from_rfc3339(&r.header.started).ok();
        (started, r.id.clone())
    };
    runs.sort_by_cached_key(|r| std::cmp::Reverse(key(r)));
}

fn read(path: &Path) -> Option<Run> {
    let id = path
        .file_name()?
        .to_str()?
        .strip_suffix(".jsonl")?
        .to_string();
    let bytes = fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.lines();
    let header: Header = serde_json::from_str(lines.next()?).ok()?;
    let mut run = Run {
        id,
        header,
        changes: Vec::new(),
        end: None,
        damaged: 0,
    };
    if run.is_newer() {
        return Some(run);
    }
    for line in lines {
        if let Ok(c) = serde_json::from_str::<Change>(line) {
            run.changes.push(c);
        } else if let Ok(e) = serde_json::from_str::<End>(line) {
            run.end = Some(e);
        } else {
            run.damaged += 1;
        }
    }
    Some(run)
}

/// "2026-12-01 20:15" of an RFC 3339 time, in the time zone it was written in.
pub fn short_time(t: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(t) {
        Ok(t) => t.format("%Y-%m-%d %H:%M").to_string(),
        Err(_) => t.to_string(),
    }
}

/// "3 saves · 1 prefix"
/// How many changes of each kind a run made (for a summary).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub saves: u64,
    /// Of the saves: an older one was kept as a safety copy.
    pub kept: u64,
    pub prefixes: u64,
    pub casefold: u64,
    pub games: u64,
    /// Folders left from failed prefix creation, or set aside.
    pub failed: u64,
    pub undone: u64,
    pub folders: u64,
    pub trashed: u64,
    /// Written by a newer Nisse.
    pub unknown: u64,
}

pub fn counts(changes: &[Change]) -> Counts {
    let count = |f: fn(&Change) -> bool| changes.iter().filter(|c| f(c)).count() as u64;
    Counts {
        saves: count(|c| matches!(c, Change::SaveCopied { .. })),
        kept: count(|c| matches!(c, Change::SaveCopied { kept: Some(_), .. })),
        prefixes: count(|c| matches!(c, Change::PrefixCreated { .. })),
        casefold: count(|c| matches!(c, Change::CasefoldFixed { .. })),
        games: count(|c| matches!(c, Change::GameCopied { .. })),
        failed: count(|c| matches!(c, Change::PrefixFailed { .. } | Change::LeftAside { .. })),
        undone: count(|c| matches!(c, Change::SaveUndone { .. })),
        folders: count(|c| matches!(c, Change::FolderUndone { .. })),
        trashed: count(|c| matches!(c, Change::Trashed { .. })),
        unknown: count(|c| matches!(c, Change::Unknown)),
    }
}

pub fn summary(changes: &[Change]) -> Text {
    let Counts {
        saves,
        kept,
        prefixes,
        casefold,
        games,
        failed,
        undone,
        folders,
        trashed,
        unknown,
    } = counts(changes);
    let mut parts: Vec<Text> = Vec::new();
    for (n, msg) in [
        (saves, Msg::HistorySaves { saves, kept }),
        (prefixes, Msg::HistoryPrefixes { prefixes }),
        (casefold, Msg::HistoryCasefold { prefixes: casefold }),
        (games, Msg::HistoryGames { games }),
        (failed, Msg::HistoryFailedPrefixes { folders: failed }),
        (undone, Msg::HistoryUndone { saves: undone }),
        (folders, Msg::HistoryFoldersUndone { folders }),
        (trashed, Msg::HistoryTrashedCount { copies: trashed }),
        (unknown, Msg::HistoryUnknown { changes: unknown }),
    ] {
        if n > 0 {
            parts.push(msg.into());
        }
    }
    Text::list(Join::Dots, parts)
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Interrupted,
    Problems,
    NotFinished,
    /// Written by a newer Nisse, which may end runs differently.
    Newer,
}

pub fn outcome(run: &Run) -> Outcome {
    match &run.end {
        None if run.is_newer() => Outcome::Newer,
        None => Outcome::NotFinished,
        Some(End { exit_code: 0, .. }) => Outcome::Done,
        Some(End { exit_code: 130, .. }) => Outcome::Interrupted,
        Some(_) => Outcome::Problems,
    }
}

/// How a run ended, for the history table.
pub fn result(run: &Run) -> Text {
    match outcome(run) {
        Outcome::Newer => ui::yellow_cell(Msg::HistoryNewerNisse),
        Outcome::NotFinished => ui::yellow_cell(Msg::HistoryNotFinished),
        Outcome::Done => ui::green_cell(Msg::HistoryDone),
        Outcome::Interrupted => ui::yellow_cell(Msg::HistoryInterrupted),
        Outcome::Problems => ui::yellow_cell(Msg::HistoryProblems),
    }
}

/// `history`: list the runs, or everything one run changed. Only reads.
pub fn history(id: Option<&str>) -> Result<i32> {
    let runs = runs()?;
    ui::title("history");
    let Some(id) = id else {
        if runs.is_empty() {
            ui::info(Msg::HistoryEmpty);
            ui::gap();
            return Ok(0);
        }
        let mut t = ui::table();
        t.set_header(vec![
            Msg::ColumnRun,
            Msg::ColumnTime,
            Msg::ColumnCommand,
            Msg::ColumnChanges,
            Msg::ColumnResult,
        ]);
        for r in &runs {
            t.add_row(vec![
                (&r.id).into(),
                short_time(&r.header.started).into(),
                (&r.header.command).into(),
                summary(&r.changes),
                result(r),
            ]);
        }
        ui::print_table(&t);
        ui::gap();
        return Ok(0);
    };
    let Some(run) = runs.iter().find(|r| r.id == id) else {
        anyhow::bail!(Msg::HistoryNoSuchRun { run: id.into() });
    };
    ui::kv(Msg::ColumnCommand, &run.header.command);
    ui::kv(Msg::ColumnTime, short_time(&run.header.started));
    ui::kv(Msg::ColumnResult, result(run));
    ui::gap();
    for c in &run.changes {
        print_change(c);
    }
    if run.damaged > 0 {
        ui::warn(Msg::HistoryDamaged {
            lines: run.damaged as u64,
        });
    }
    ui::gap();
    Ok(0)
}

fn print_change(c: &Change) {
    let kept_at = |p: &Path| ui::detail(Msg::HistoryKeptAt { place: p.into() });
    match c {
        Change::SaveCopied {
            game, file, kept, ..
        } => {
            ui::info(Msg::HistorySave {
                game: game.clone(),
                file: file.as_path().into(),
            });
            if let Some(k) = kept {
                kept_at(k);
            }
        }
        Change::PrefixCreated {
            game, place, kept, ..
        } => {
            ui::info(Msg::HistoryPrefix {
                game: game.clone(),
                place: place.as_path().into(),
            });
            if let Some(k) = kept {
                kept_at(k);
            }
        }
        Change::PrefixFailed {
            place, moved_to, ..
        } => {
            ui::warn(Msg::HistoryPrefixFailed {
                place: place.as_path().into(),
            });
            kept_at(moved_to);
        }
        Change::LeftAside { place, kept, .. } => {
            ui::warn(Msg::HistoryLeftAside {
                place: place.as_path().into(),
            });
            kept_at(kept);
        }
        Change::CasefoldFixed {
            game, place, kept, ..
        } => {
            ui::info(Msg::HistoryFixed {
                game: game.clone(),
                place: place.as_path().into(),
            });
            kept_at(kept);
        }
        Change::GameCopied { game, folder, .. } => ui::info(Msg::HistoryGame {
            game: game.clone(),
            place: folder.as_path().into(),
        }),
        Change::ToolChosen {
            game, tool, kept, ..
        } => {
            ui::info(Msg::HistoryToolChosen {
                game: game.clone(),
                tool: crate::steam::tool_label(tool),
            });
            kept_at(kept);
        }
        Change::SaveUndone {
            game, file, aside, ..
        } => {
            ui::info(Msg::HistoryUndo {
                game: game.clone(),
                file: file.as_path().into(),
            });
            if let Some(a) = aside {
                kept_at(a);
            }
        }
        Change::FolderUndone {
            game, place, aside, ..
        } => {
            ui::info(Msg::HistoryFolderUndo {
                game: game.clone(),
                place: place.as_path().into(),
            });
            if let Some(a) = aside {
                kept_at(a);
            }
        }
        Change::Trashed {
            game,
            place,
            moved_to,
            ..
        } => {
            ui::info(Msg::HistoryTrashed {
                game: game.clone(),
                place: place.as_path().into(),
            });
            kept_at(moved_to);
        }
        Change::Unknown => ui::info(Msg::HistoryUnknown { changes: 1 }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn save(n: u64) -> Change {
        Change::SaveCopied {
            game: format!("G\"ame\n{n}"),
            appid: n,
            file: "/p/ü s.sav".into(),
            kept: (n > 1).then(|| "/p/s.sav.before-ludusavi".into()),
            sha1: None,
        }
    }

    fn text(dir: &Path) -> (PathBuf, String) {
        let p = fs::read_dir(dir).unwrap().next().unwrap().unwrap().path();
        let t = fs::read_to_string(&p).unwrap();
        (p, t)
    }

    #[test]
    fn written_and_read_back() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("runs");
        let (mut f, _) = create(&dir, "prefix create").unwrap();
        write_line(&mut f, &save(1)).unwrap();
        write_line(&mut f, &save(2)).unwrap();
        let end = End {
            finished: now(),
            exit_code: 0,
        };
        write_line(&mut f, &end).unwrap();
        let runs = runs_in(&dir).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].header.command, "prefix create");
        assert!(runs[0].id.ends_with("-prefix-create"));
        assert_eq!(runs[0].changes, [save(1), save(2)]);
        assert_eq!(runs[0].end, Some(end));
        assert_eq!(
            summary(&runs[0].changes).to_string(),
            "2 save(s), 1 replaced"
        );
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&dir), mode(&text(&dir).0)), (0o700, 0o600));
        // same second: never the same file
        create(&dir, "prefix create").unwrap();
        assert_eq!(runs_in(&dir).unwrap().len(), 2);
    }

    #[test]
    fn damaged_and_newer_files() {
        let t = tempfile::tempdir().unwrap();
        let (mut f, _) = create(t.path(), "restore").unwrap();
        write_line(&mut f, &save(1)).unwrap();
        let (p, full) = text(t.path());
        // power cut in the middle of a line, and a change from a newer Nisse
        fs::write(
            &p,
            format!("{full}{{\"change\":\"new_thing\",\"x\":1}}\n{{\"change\":\"sa"),
        )
        .unwrap();
        let r = &runs_in(t.path()).unwrap()[0];
        assert_eq!(r.changes, [save(1), Change::Unknown]);
        assert_eq!((r.damaged, &r.end), (1, &None));
        // a newer format is listed but not interpreted
        fs::write(&p, full.replace("\"version\":1", "\"version\":2")).unwrap();
        assert!(runs_in(t.path()).unwrap()[0].changes.is_empty());
        // other files and an empty folder
        fs::write(&p, "not a log").unwrap();
        fs::write(t.path().join("x.txt"), "").unwrap();
        assert!(runs_in(t.path()).unwrap().is_empty());
        assert!(runs_in(&t.path().join("missing")).unwrap().is_empty());
    }

    #[test]
    fn inner_run_belongs_to_the_outer_one() {
        let outer = start("restore");
        assert!(outer.owner);
        let inner = start("prefix create");
        assert!(!inner.owner);
        drop(inner);
        CURRENT.with_borrow(|c| assert_eq!(c.as_ref().unwrap().command, "restore"));
        drop(outer);
        CURRENT.with_borrow(|c| assert!(c.is_none()));
        record(save(1)); // no run: nothing happens
    }

    #[test]
    fn a_path_that_is_not_text_does_not_stop_the_log() {
        use std::os::unix::ffi::OsStrExt;
        let t = tempfile::tempdir().unwrap();
        let (file, id) = create(t.path(), "restore").unwrap();
        CURRENT.set(Some(Current {
            command: "restore",
            file: Some(file),
            id: Some(id.clone()),
            broken: false,
        }));
        record(Change::SaveCopied {
            game: "G".into(),
            appid: 1,
            file: std::ffi::OsStr::from_bytes(b"/a/\xff").into(),
            kept: None,
            sha1: None,
        });
        record(save(2));
        assert_eq!(current_id(), Some(id));
        CURRENT.set(None);
        let runs = runs_in(t.path()).unwrap();
        assert_eq!((runs[0].changes.len(), runs[0].damaged), (1, 0));
    }

    #[test]
    fn newest_comes_first() {
        let run = |id: &str, started: &str| Run {
            id: id.into(),
            header: Header {
                version: 1,
                nisse: "0".into(),
                command: "undo".into(),
                started: started.into(),
            },
            changes: Vec::new(),
            end: None,
            damaged: 0,
        };
        let mut runs = [
            run("z-odd", "?"),
            run("c-same-second", "2026-12-02T07:24:00.100+01:00"),
            run("a-same-second", "2026-12-02T07:24:00.200+01:00"),
            run("20261025-025900-summer", "2026-10-25T02:59:00+02:00"),
            run("20261025-020100-winter", "2026-10-25T02:01:00+01:00"),
        ];
        newest_first(&mut runs);
        let ids: Vec<_> = runs.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "a-same-second",
                "c-same-second",
                "20261025-020100-winter",
                "20261025-025900-summer",
                "z-odd"
            ]
        );
    }

    #[test]
    fn times() {
        assert_eq!(short_time("2026-12-01T20:15:30+09:00"), "2026-12-01 20:15");
        assert_eq!(short_time("?"), "?");
    }
}
