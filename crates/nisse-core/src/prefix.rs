//! `prefix create` and `prefix casefold`.

use crate::msg::{Bytes, Msg};
use crate::report::{Join, Text, Tone};
use crate::runlog::{self, Change};
use crate::steam::{Steam, tool_dir_ok};
use crate::{ui, util};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct CreateOptions {
    pub appid: u64,
    pub proton: PathBuf,
    pub move_existing: bool,
    /// Called from `restore`: shorter output, no "next steps".
    pub nested: bool,
}

/// A Steam-made prefix in the same library that has casefold (proves the filesystem supports it).
fn casefold_reference(lib: &Path, exclude: &Path) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(lib.join("steamapps/compatdata"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    dirs.sort();
    dirs.into_iter().map(|c| c.join("pfx/drive_c")).find(|d| {
        let pfx = d.parent().unwrap();
        d != exclude && !pfx.is_symlink() && d.is_dir() && util::has_casefold(d)
    })
}

fn have_casefold_tools() -> bool {
    util::which("chattr").is_some() && util::which("lsattr").is_some()
}

/// Are upper and lower case the same in a game's Windows folder?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileNames {
    /// Yes, as on Windows.
    WindowsStyle,
    /// No, but it can be turned on.
    LinuxStyle,
    /// No, and nothing on this drive shows that it can be.
    NotHere,
}

/// None: there is no Windows folder, or one that has to be built anew first (made by umu).
pub(crate) fn file_names(lib: &Path, compat: &Path) -> Option<FileNames> {
    let pfx = compat.join("pfx");
    let dc = pfx.join("drive_c");
    if pfx.is_symlink() || !dc.is_dir() {
        return None;
    }
    Some(if util::has_casefold(&dc) {
        FileNames::WindowsStyle
    } else if have_casefold_tools() && casefold_reference(lib, &dc).is_some() {
        FileNames::LinuxStyle
    } else {
        FileNames::NotHere
    })
}

/// Put a folder that was set aside back in its place. Err = message saying where it still is.
fn put_back(kept: &Path, place: &Path) -> Result<(), Msg> {
    util::rename(kept, place).map_err(|e| Msg::PutBackFailed {
        kept: kept.into(),
        place: place.into(),
        error: e.to_string(),
        command: format!("mv -T {} {}", util::shq(kept), util::shq(place)),
    })
}

/// Create a game's Steam/Proton prefix without starting the game. Returns an exit code:
/// 0 ok, 1 failed (rolled back), 2 created but not case-insensitive like Steam's, 130 interrupted.
pub fn create(o: &CreateOptions) -> i32 {
    let log = runlog::start("prefix create");
    let code = create_logged(o);
    log.finish(code);
    code
}

fn create_logged(o: &CreateOptions) -> i32 {
    let fail = |msg: Msg| -> i32 {
        ui::fail(msg);
        1
    };
    let fail_error = |e: anyhow::Error| -> i32 {
        let nothing = Msg::NothingChanged.into();
        ui::fail(Text::list(Join::Sentences, vec![(&e).into(), nothing]));
        1
    };
    if util::is_root() {
        return fail(Msg::NotAsRoot);
    }
    if !tool_dir_ok(&o.proton) {
        return fail(Msg::NoProtonThere {
            folder: o.proton.as_path().into(),
        });
    }
    let Some(umu) = util::which("umu-run") else {
        return fail(Msg::UmuNeeded);
    };
    let logs = match util::state_dir() {
        Ok(d) => d,
        Err(e) => return fail_error(e),
    };
    if !have_casefold_tools() {
        return fail(Msg::CasefoldToolsNeeded);
    }
    if util::steam_running() {
        return fail(Msg::SteamRunning);
    }
    let steam = match Steam::locate() {
        Ok(s) => s,
        Err(e) => return fail_error(e),
    };
    let Some(game) = steam.games.get(&o.appid) else {
        return fail(Msg::AppNotInstalled { appid: o.appid });
    };
    let compat = steam.compat_dir(o.appid).unwrap();
    if !o.nested {
        ui::title("prefix create");
        ui::kv(
            Msg::LabelGame,
            Text::list(
                Join::Parts,
                vec![
                    Text::from(&game.name).tone(Tone::Strong),
                    Text::from(format!("({})", o.appid)).tone(Tone::Faint),
                ],
            ),
        );
        ui::kv(Msg::LabelLibrary, util::tilde(&game.lib));
        ui::kv(Msg::LabelPrefix, util::tilde(&compat));
        ui::kv(Msg::LabelProton, util::tilde(&o.proton));
        ui::gap();
    }

    let pfx = compat.join("pfx");
    let has_prefix = pfx.symlink_metadata().is_ok();
    if has_prefix && !o.move_existing {
        return fail(Msg::HasPrefix);
    }
    if has_prefix && util::wineserver_running() {
        return fail(Msg::WineserverRunning);
    }
    // Anything already there is set aside, even without a prefix inside: an old "version" file would
    // make a failed run look complete, and only files made by this run may end up in .failed-umu-*.
    let empty = fs::read_dir(&compat).is_ok_and(|mut rd| rd.next().is_none());
    let mut old: Option<PathBuf> = None;
    if compat.symlink_metadata().is_ok() && !empty {
        let target = util::unique(util::with_suffix(
            &compat,
            &format!(".before-umu-{}", util::stamp()),
        ));
        if let Err(e) = util::rename(&compat, &target) {
            return fail(Msg::CouldNotSetAside {
                error: e.to_string(),
            });
        }
        let place = target.as_path().into();
        ui::info(if has_prefix {
            Msg::OldPrefixKept { place }
        } else {
            Msg::OldFolderKept { place }
        });
        old = Some(target);
    }

    let rollback = |old: &Option<PathBuf>| {
        if compat.symlink_metadata().is_ok() {
            let failed = util::unique(util::with_suffix(
                &compat,
                &format!(".failed-umu-{}", util::stamp()),
            ));
            match util::rename(&compat, &failed) {
                Ok(()) => {
                    ui::info(Msg::HalfMadeMoved {
                        place: failed.as_path().into(),
                    });
                    runlog::record(Change::PrefixFailed {
                        appid: o.appid,
                        place: compat.clone(),
                        moved_to: failed,
                    });
                }
                Err(e) => {
                    ui::warn(Msg::HalfMadeNotMoved {
                        path: compat.as_path().into(),
                        error: e.to_string(),
                    });
                }
            }
        }
        if let Some(kept) = old {
            match put_back(kept, &compat) {
                Ok(()) => ui::info(Msg::OldFolderPutBack {
                    place: compat.as_path().into(),
                }),
                Err(e) => {
                    ui::fail(e);
                    runlog::record(Change::LeftAside {
                        appid: o.appid,
                        place: compat.clone(),
                        kept: kept.clone(),
                    });
                }
            }
        }
    };

    let drive_c = pfx.join("drive_c");
    let reference = casefold_reference(&game.lib, &drive_c);
    if let Err(e) = fs::create_dir_all(&drive_c) {
        ui::fail(Msg::CouldNotCreate {
            path: drive_c.as_path().into(),
            error: e.to_string(),
        });
        rollback(&old);
        return 1;
    }
    // Real pfx/drive_c (not umu's pfx symlink), case-insensitive while still empty - like Steam does.
    match (util::set_casefold(&drive_c), &reference) {
        (Ok(()), _) => ui::ok(Msg::DriveCCreated),
        (Err(error), Some(r)) => {
            ui::fail(Msg::CasefoldFailed {
                error,
                example: r.as_path().into(),
            });
            rollback(&old);
            return 1;
        }
        (Err(_), None) => ui::info(Msg::CasefoldNotAvailable),
    }

    if util::interrupted() {
        ui::warn(Msg::Interrupted);
        rollback(&old);
        return 130;
    }
    let _ = fs::create_dir_all(&logs);
    let log_path = logs.join(format!("umu-{}-{}.log", o.appid, util::stamp()));
    let log = fs::File::create(&log_path).ok();
    let sp = ui::spinner(Msg::BusyBuildingPrefix);
    let mut cmd = Command::new(&umu);
    cmd.arg("")
        .env("WINEPREFIX", &compat)
        .env("PROTONPATH", &o.proton)
        .env("GAMEID", format!("umu-{}", o.appid))
        .env("STEAM_COMPAT_CLIENT_INSTALL_PATH", &steam.root)
        .stdin(Stdio::null());
    match &log {
        Some(f) => {
            cmd.stdout(f.try_clone().map(Stdio::from).unwrap_or(Stdio::null()));
            cmd.stderr(f.try_clone().map(Stdio::from).unwrap_or(Stdio::null()));
        }
        None => {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
    }
    let status = cmd.status();
    sp.finish_and_clear();
    let rc = status.as_ref().ok().and_then(|s| s.code()).unwrap_or(-1);
    if util::interrupted() {
        ui::warn(Msg::Interrupted);
        rollback(&old);
        return 130;
    }

    // Check the result rather than trusting the exit code alone (umu may exit non-zero after creating it)
    let mut missing = Vec::new();
    if !(pfx.is_dir() && !pfx.is_symlink()) {
        missing.push(Msg::NotARealFolder {
            path: pfx.as_path().into(),
        });
    }
    if !drive_c.join("users/steamuser").is_dir() {
        missing.push(Msg::Missing {
            path: drive_c.join("users/steamuser").as_path().into(),
        });
    }
    if !compat.join("version").is_file() {
        missing.push(Msg::Missing {
            path: compat.join("version").as_path().into(),
        });
    }
    if !missing.is_empty() {
        for m in missing {
            ui::fail(m);
        }
        ui::fail(Msg::PrefixFailed {
            code: rc.to_string(),
            log: log_path.as_path().into(),
        });
        print_log_tail(&log_path);
        rollback(&old);
        return 1;
    }
    let version = fs::read_to_string(compat.join("version")).unwrap_or_default();
    ui::ok(Text::list(
        Join::Parts,
        vec![
            Msg::PrefixCreated {
                version: version.trim().to_string(),
            }
            .into(),
            Text::from(Msg::UmuCodeAndLog {
                code: rc.to_string(),
                log: log_path.as_path().into(),
            })
            .tone(Tone::Faint),
        ],
    ));
    let created = || {
        runlog::record(Change::PrefixCreated {
            game: game.name.clone(),
            appid: o.appid,
            place: compat.clone(),
            kept: old.clone(),
        })
    };
    let cf = util::has_casefold(&drive_c) && util::has_casefold(&drive_c.join("users/steamuser"));
    if cf {
        ui::ok(Msg::PrefixCasefoldOk);
    } else if let Some(r) = &reference {
        ui::warn(Msg::PrefixCasefoldMissing {
            example: r.as_path().into(),
        });
        if o.nested {
            // Left in place, the next restore would take it for a good one.
            rollback(&old);
            return 1;
        }
        created();
        ui::line(Msg::DontStartUndo);
        let aside = util::with_suffix(&compat, &format!(".failed-umu-{}", util::stamp()));
        match &old {
            Some(o) => ui::command(format!(
                "mv -T {} {} && mv -T {} {}",
                util::shq(&compat),
                util::shq(&aside),
                util::shq(o),
                util::shq(&compat)
            )),
            None => ui::command(format!(
                "mv -T {} {}",
                util::shq(&compat),
                util::shq(&aside)
            )),
        }
        return 2;
    } else {
        ui::info(Msg::PrefixNoCasefoldHere);
    }
    created();
    if !o.nested {
        ui::gap();
        ui::line(Text::from(Msg::NextRestoreSaves).tone(Tone::Strong));
        ui::command(format!(
            "{} restore BACKUP --only {} --saves-only",
            ui::APP,
            util::shq(Path::new(&game.name))
        ));
        ui::gap();
    }
    0
}

fn print_log_tail(log: &Path) {
    if let Ok(t) = fs::read_to_string(log) {
        let lines: Vec<&str> = t.lines().collect();
        for l in &lines[lines.len().saturating_sub(8)..] {
            ui::detail(*l);
        }
    }
}

pub struct CasefoldOptions {
    pub appids: Vec<u64>,
    pub all: bool,
    pub apply: bool,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Dir,
    File(u64),
    Link(PathBuf),
    Other,
}

/// Everything below `root` (path relative to it, kind), sorted. Used to compare two drive_c folders.
fn listing(root: &Path) -> Vec<(PathBuf, Kind)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, Kind)>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let kind = match p.symlink_metadata() {
                Ok(m) if m.file_type().is_symlink() => {
                    Kind::Link(fs::read_link(&p).unwrap_or_default())
                }
                Ok(m) if m.is_dir() => {
                    walk(root, &p, out);
                    Kind::Dir
                }
                Ok(m) if m.is_file() => Kind::File(m.len()),
                _ => Kind::Other,
            };
            out.push((p.strip_prefix(root).unwrap().to_path_buf(), kind));
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

#[derive(Debug, PartialEq)]
enum Difference {
    /// Not the same files and folders.
    List,
    /// This file's contents.
    File(String),
}

/// First file that differs between two folders, or a note that the listings differ; None = same.
fn first_difference(a: &Path, b: &Path) -> Option<Difference> {
    let list = listing(a);
    if list != listing(b) {
        return Some(Difference::List);
    }
    list.iter()
        .filter(|(_, k)| matches!(k, Kind::File(_)))
        .find(|(rel, _)| util::interrupted() || !util::same_file(&a.join(rel), &b.join(rel)))
        .map(|(rel, _)| Difference::File(rel.display().to_string()))
}

/// Names that differ only in upper/lower case (they would clash in a case-insensitive folder).
fn clashes(root: &Path) -> Vec<(String, String)> {
    let mut seen: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut out = Vec::new();
    for (rel, _) in listing(root) {
        let rel = rel.to_string_lossy().into_owned();
        let key = rel.to_lowercase();
        match seen.get(&key) {
            Some(first) => out.push((first.clone(), rel)),
            None => {
                seen.insert(key, rel);
            }
        }
    }
    out
}

fn tree_size(root: &Path) -> (u64, usize) {
    listing(root)
        .iter()
        .filter_map(|(_, k)| match k {
            Kind::File(size) => Some(size),
            _ => None,
        })
        .fold((0, 0), |(b, n), s| (b + s, n + 1))
}

pub fn casefold(o: &CasefoldOptions) -> anyhow::Result<i32> {
    let log = runlog::start("prefix casefold");
    let result = casefold_logged(o);
    log.finish(result.as_ref().map_or(1, |code| *code));
    result
}

fn casefold_logged(o: &CasefoldOptions) -> anyhow::Result<i32> {
    if o.appids.is_empty() && !o.all {
        anyhow::bail!(Msg::GiveAppIds);
    }
    if util::is_root() {
        anyhow::bail!(Msg::NotAsRoot);
    }
    if !have_casefold_tools() {
        anyhow::bail!(Msg::CasefoldToolsNeeded);
    }
    if util::steam_running() {
        anyhow::bail!(Msg::SteamRunning);
    }
    if util::wineserver_running() {
        anyhow::bail!(Msg::WineserverRunning);
    }
    let steam = Steam::locate()?;
    ui::title("prefix casefold");
    ui::kv(
        Msg::LabelMode,
        if o.apply {
            Text::from(Msg::ModeApply).tone(Tone::Good)
        } else {
            ui::dry_run()
        },
    );

    let mut targets: Vec<PathBuf> = Vec::new();
    if o.all {
        for lib in &steam.libs {
            let cd = lib.join("steamapps/compatdata");
            if !cd.is_dir() {
                continue;
            }
            if casefold_reference(lib, Path::new("")).is_none() {
                ui::info(Msg::SkippingLibrary {
                    library: lib.as_path().into(),
                });
                continue;
            }
            let mut dirs: Vec<PathBuf> = fs::read_dir(&cd)
                .map(|rd| rd.flatten().map(|e| e.path()).collect())
                .unwrap_or_default();
            dirs.sort();
            for c in dirs {
                let numeric = c
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().chars().all(|ch| ch.is_ascii_digit()));
                let dc = c.join("pfx/drive_c");
                if numeric && dc.is_dir() && !util::has_casefold(&dc) {
                    targets.push(c);
                }
            }
        }
    } else {
        for id in &o.appids {
            // An installed game uses the prefix in its own library (see Steam::find_prefix).
            let found = match steam.compat_dir(*id) {
                Some(c) => Some(c).filter(|c| c.is_dir()),
                None => steam
                    .libs
                    .iter()
                    .map(|l| l.join("steamapps/compatdata").join(id.to_string()))
                    .find(|c| c.is_dir()),
            };
            match found {
                Some(c) => targets.push(c),
                None => ui::info(Msg::NoPrefixInLibrary { appid: *id }),
            }
        }
    }
    if targets.is_empty() {
        ui::gap();
        ui::line(Msg::NothingToDo);
        ui::gap();
        return Ok(0);
    }

    let mut fixed: Vec<(String, PathBuf)> = Vec::new();
    let mut problems = 0u64;
    for c in &targets {
        if util::interrupted() {
            break;
        }
        let id: u64 = c
            .file_name()
            .and_then(|n| n.to_string_lossy().parse().ok())
            .unwrap_or(0);
        let name = steam
            .games
            .get(&id)
            .map(|g| g.name.clone())
            .unwrap_or_else(|| "?".into());
        ui::section(
            &name,
            Msg::AppIdAndPlace {
                appid: id,
                place: c.as_path().into(),
            },
        );
        let pfx = c.join("pfx");
        let dc = pfx.join("drive_c");
        if pfx.is_symlink() {
            ui::skip(Msg::RebuildUmuPrefix {
                command: format!(
                    "{} prefix create {id} --proton DIR --move-existing",
                    ui::APP
                ),
            });
            problems += 1;
            continue;
        }
        if !dc.is_dir() {
            ui::skip(Msg::NoDriveC);
            continue;
        }
        if util::has_casefold(&dc) {
            ui::ok(Msg::AlreadyCasefold);
            continue;
        }
        let cl = clashes(&dc);
        if !cl.is_empty() {
            ui::skip(Msg::NamesClash);
            for (a, b) in &cl {
                ui::detail(format!("{a}  <->  {b}"));
            }
            problems += 1;
            continue;
        }
        let (need, files) = tree_size(&dc);
        let avail = util::free_bytes(&pfx).unwrap_or(0);
        ui::info(Msg::FilesSizeFree {
            files: files as u64,
            size: Bytes(need),
            free: Bytes(avail),
        });
        if avail < need + (1 << 30) {
            ui::skip(Msg::NoSpaceForCopy);
            problems += 1;
            continue;
        }
        if !o.apply {
            ui::step(Msg::WouldFix);
            continue;
        }
        match fix_one(&pfx, &dc) {
            Ok(old) => {
                ui::ok(Msg::CasefoldFixed {
                    place: old.as_path().into(),
                });
                runlog::record(Change::CasefoldFixed {
                    game: name.clone(),
                    appid: id,
                    place: dc,
                    kept: old.clone(),
                });
                fixed.push((name, old));
            }
            Err(e) => {
                ui::fail(e);
                problems += 1;
            }
        }
    }

    ui::gap();
    ui::rule();
    if o.apply {
        let t = Text::from(Msg::FixedAndProblems {
            fixed: fixed.len() as u64,
            problems,
        });
        let t = t.mark("fixed", Tone::Good);
        ui::line(if problems > 0 {
            t.mark("problems", Tone::Caution)
        } else {
            t
        });
        if !fixed.is_empty() {
            ui::line(Msg::StartFixedGames);
            ui::command(format!(
                "rm -rf {}",
                fixed
                    .iter()
                    .map(|(_, p)| util::shq(p))
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
    } else {
        let option = "--apply".to_string();
        ui::line(Text::from(Msg::DryRunAddToFix { option, problems }).mark("option", Tone::Strong));
    }
    if util::interrupted() {
        ui::warn(Msg::Interrupted);
        return Ok(130);
    }
    ui::gap();
    Ok(i32::from(problems > 0))
}

/// Copy drive_c into a new case-insensitive folder, verify, swap. Returns the kept old copy.
fn fix_one(pfx: &Path, dc: &Path) -> Result<PathBuf, Msg> {
    let mut t = util::stamp();
    while pfx.join(format!("drive_c.casefold-new-{t}")).exists()
        || pfx.join(format!("drive_c.no-casefold-{t}")).exists()
    {
        t.push_str("-x");
    }
    let new = pfx.join(format!("drive_c.casefold-new-{t}"));
    let old = pfx.join(format!("drive_c.no-casefold-{t}"));
    fs::create_dir(&new).map_err(|e| Msg::CouldNotCreate {
        path: new.as_path().into(),
        error: e.to_string(),
    })?;
    if let Err(error) = util::set_casefold(&new) {
        let _ = fs::remove_dir(&new);
        return Err(Msg::CasefoldNotOnHere { error });
    }
    let sp = ui::spinner(Msg::BusyCopying);
    let status = Command::new("cp")
        .arg("-a")
        .arg(dc.join("."))
        .arg(&new)
        .status();
    sp.finish_and_clear();
    if util::interrupted() {
        return Err(Msg::FixInterruptedCopy {
            copy: new.as_path().into(),
        });
    }
    if !status.map(|s| s.success()).unwrap_or(false) {
        return Err(Msg::FixCopyError {
            copy: new.as_path().into(),
        });
    }
    let sp = ui::spinner(Msg::BusyComparing);
    let difference = first_difference(dc, &new);
    sp.finish_and_clear();
    if util::interrupted() {
        return Err(Msg::FixInterruptedCompare {
            copy: new.as_path().into(),
        });
    }
    if let Some(d) = difference {
        let copy = new.as_path().into();
        return Err(match d {
            Difference::List => Msg::FixListDiffers { copy },
            Difference::File(file) => Msg::FixFileDiffers { file, copy },
        });
    }
    let first_sub = fs::read_dir(&new).ok().and_then(|rd| {
        rd.flatten()
            .map(|e| e.path())
            .find(|p| p.is_dir() && !p.is_symlink())
    });
    if let Some(sub) = first_sub
        && !util::has_casefold(&sub)
    {
        return Err(Msg::FixNotInherited {
            copy: new.as_path().into(),
        });
    }
    util::rename(dc, &old).map_err(|e| Msg::FixRenameFailed {
        error: e.to_string(),
        copy: new.as_path().into(),
    })?;
    if let Err(e) = util::rename(&new, dc) {
        let (error, copy) = (e.to_string(), new.as_path().into());
        return Err(match put_back(&old, dc) {
            Ok(()) => Msg::FixSwapPutBack { error, copy },
            Err(why) => Msg::FixSwapFailed {
                error,
                problem: why.to_string(),
                copy,
            },
        });
    }
    Ok(old)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clash_detection() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("users/steamuser")).unwrap();
        fs::write(d.path().join("users/steamuser/Save.dat"), "a").unwrap();
        fs::write(d.path().join("users/steamuser/save.dat"), "b").unwrap();
        let c = clashes(d.path());
        assert_eq!(c.len(), 1);
    }

    #[test]
    fn listing_compares_types_sizes_links() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("a/b")).unwrap();
        fs::write(d.path().join("a/b/f"), "12345").unwrap();
        std::os::unix::fs::symlink("./b", d.path().join("a/l")).unwrap();
        let kinds: Vec<_> = listing(d.path());
        let want = |p: &str, k: Kind| (PathBuf::from(p), k);
        assert_eq!(
            kinds,
            vec![
                want("a", Kind::Dir),
                want("a/b", Kind::Dir),
                want("a/b/f", Kind::File(5)),
                want("a/l", Kind::Link("./b".into())),
            ]
        );
        assert_eq!(tree_size(d.path()), (5, 1));
    }

    #[test]
    fn names_with_a_pipe_dont_clash() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("a|1"), "").unwrap();
        fs::write(d.path().join("a|2"), "").unwrap();
        assert!(clashes(d.path()).is_empty());
    }

    #[test]
    fn difference_looks_at_contents() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        for p in [&a, &b] {
            fs::create_dir_all(p.join("x")).unwrap();
            fs::write(p.join("x/f"), "same").unwrap();
        }
        assert_eq!(first_difference(&a, &b), None);
        fs::write(b.join("x/f"), "emas").unwrap(); // same size
        assert_eq!(
            first_difference(&a, &b),
            Some(Difference::File("x/f".into()))
        );
        fs::write(b.join("x/f"), "same").unwrap();
        fs::write(b.join("extra"), "").unwrap();
        assert_eq!(first_difference(&a, &b), Some(Difference::List));
    }

    #[test]
    fn put_back_says_where_the_folder_still_is() {
        let d = tempfile::tempdir().unwrap();
        let (kept, place) = (d.path().join("kept"), d.path().join("place"));
        fs::create_dir(&kept).unwrap();
        fs::create_dir(&place).unwrap();
        let e = put_back(&kept, &place).unwrap_err().to_string();
        assert!(e.contains("mv -T") && e.contains(&*kept.to_string_lossy()));
        assert!(kept.is_dir() && place.is_dir());
        fs::remove_dir(&place).unwrap();
        assert!(put_back(&kept, &place).is_ok() && place.is_dir() && !kept.exists());
    }

    #[test]
    fn casefold_without_targets_is_an_error_not_an_exit() {
        let o = CasefoldOptions {
            appids: Vec::new(),
            all: false,
            apply: false,
        };
        assert!(casefold(&o).is_err());
    }
}
