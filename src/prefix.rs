//! `prefix create` and `prefix casefold`.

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

const NO_CASEFOLD_TOOLS: &str = "chattr/lsattr not found (package e2fsprogs)";

/// Put a folder that was set aside back in its place. Err = message saying where it still is.
fn put_back(kept: &Path, place: &Path) -> Result<(), String> {
    util::rename(kept, place).map_err(|e| {
        format!(
            "could NOT put {} back as {} ({e}). Move it back yourself before starting the game: mv -T {} {}",
            util::tilde(kept),
            util::tilde(place),
            util::shq(kept),
            util::shq(place)
        )
    })
}

/// Create a game's Steam/Proton prefix without starting the game. Returns an exit code:
/// 0 ok, 1 failed (rolled back), 2 created but not case-insensitive like Steam's, 130 interrupted.
pub fn create(o: &CreateOptions) -> i32 {
    let fail = |msg: String| -> i32 {
        ui::fail(format!("{msg}. Nothing changed."));
        1
    };
    if util::is_root() {
        return fail("run as your normal user, not with sudo".into());
    }
    if !tool_dir_ok(&o.proton) {
        return fail(format!("no executable 'proton' in {}", o.proton.display()));
    }
    let Some(umu) = util::which("umu-run") else {
        return fail("umu-run not found (CachyOS package: umu-launcher)".into());
    };
    let logs = match util::state_dir() {
        Ok(d) => d,
        Err(e) => return fail(e.to_string()),
    };
    if !have_casefold_tools() {
        return fail(NO_CASEFOLD_TOOLS.into());
    }
    if util::steam_running() {
        return fail(
            "Steam is running. Quit Steam fully (Steam menu > Exit), then run again".into(),
        );
    }
    let steam = match Steam::locate() {
        Ok(s) => s,
        Err(e) => return fail(e.to_string()),
    };
    let Some(game) = steam.games.get(&o.appid) else {
        return fail(format!(
            "app {} is not installed in any Steam library",
            o.appid
        ));
    };
    let compat = steam.compat_dir(o.appid).unwrap();
    if !o.nested {
        ui::title("prefix create");
        ui::kv(
            "Game",
            format!(
                "{} {}",
                ui::bold(&game.name),
                ui::dim(format!("({})", o.appid))
            ),
        );
        ui::kv("Library", util::tilde(&game.lib));
        ui::kv("Prefix", util::tilde(&compat));
        ui::kv("Proton", util::tilde(&o.proton));
        println!();
    }

    let pfx = compat.join("pfx");
    let has_prefix = pfx.symlink_metadata().is_ok();
    if has_prefix && !o.move_existing {
        return fail("this game already has a prefix. Restore saves into it directly, or add --move-existing to set it aside and build a new one".into());
    }
    if has_prefix && util::wineserver_running() {
        return fail(
            "a wineserver is running (a Windows program is still open). Close it, then run again"
                .into(),
        );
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
            return fail(format!("could not rename the old folder: {e}"));
        }
        ui::info(format!(
            "{} kept as {}",
            if has_prefix {
                "old prefix"
            } else {
                "existing folder (no prefix inside)"
            },
            util::tilde(&target)
        ));
        old = Some(target);
    }

    let rollback = |old: &Option<PathBuf>| {
        if compat.symlink_metadata().is_ok() {
            let failed = util::unique(util::with_suffix(
                &compat,
                &format!(".failed-umu-{}", util::stamp()),
            ));
            match util::rename(&compat, &failed) {
                Ok(()) => ui::info(format!(
                    "half-made prefix moved to {} (safe to delete)",
                    util::tilde(&failed)
                )),
                Err(e) => {
                    ui::warn(format!(
                        "could not move {} aside ({e}) - check it before starting the game",
                        compat.display()
                    ));
                }
            }
        }
        if let Some(o) = old {
            match put_back(o, &compat) {
                Ok(()) => ui::info(format!("old folder put back: {}", util::tilde(&compat))),
                Err(e) => ui::fail(e),
            }
        }
    };

    let drive_c = pfx.join("drive_c");
    let reference = casefold_reference(&game.lib, &drive_c);
    if let Err(e) = fs::create_dir_all(&drive_c) {
        ui::fail(format!("could not create {}: {e}", drive_c.display()));
        rollback(&old);
        return 1;
    }
    // Real pfx/drive_c (not umu's pfx symlink), case-insensitive while still empty - like Steam does.
    match (util::set_casefold(&drive_c), &reference) {
        (Ok(()), _) => ui::ok("drive_c created and set case-insensitive (casefold)"),
        (Err(why), Some(r)) => {
            ui::fail(format!(
                "could not set casefold on the new drive_c ({why}), but Steam's prefixes here have it (e.g. {})",
                util::tilde(r)
            ));
            rollback(&old);
            return 1;
        }
        (Err(_), None) => ui::info(
            "casefold not available here (no Steam prefix in this library has it) - continuing without",
        ),
    }

    if util::interrupted() {
        ui::warn("interrupted");
        rollback(&old);
        return 130;
    }
    let _ = fs::create_dir_all(&logs);
    let log_path = logs.join(format!("umu-{}-{}.log", o.appid, util::stamp()));
    let log = fs::File::create(&log_path).ok();
    let sp =
        ui::spinner("Proton is building the prefix (first run downloads the Steam Linux Runtime)");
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
        ui::warn("interrupted");
        rollback(&old);
        return 130;
    }

    // Check the result rather than trusting the exit code alone (umu may exit non-zero after creating it)
    let mut missing = Vec::new();
    if !(pfx.is_dir() && !pfx.is_symlink()) {
        missing.push(format!("not a real folder: {}", pfx.display()));
    }
    if !drive_c.join("users/steamuser").is_dir() {
        missing.push(format!(
            "missing: {}",
            drive_c.join("users/steamuser").display()
        ));
    }
    if !compat.join("version").is_file() {
        missing.push(format!("missing: {}", compat.join("version").display()));
    }
    if !missing.is_empty() {
        for m in &missing {
            ui::fail(m);
        }
        ui::fail(format!(
            "prefix creation FAILED (umu-run exit code {rc}); log: {}",
            util::tilde(&log_path)
        ));
        print_log_tail(&log_path);
        rollback(&old);
        return 1;
    }
    let version = fs::read_to_string(compat.join("version")).unwrap_or_default();
    ui::ok(format!(
        "prefix created - Proton {} {}",
        version.trim(),
        ui::dim(format!(
            "(umu-run exit code {rc}; log: {})",
            util::tilde(&log_path)
        ))
    ));
    let cf = util::has_casefold(&drive_c) && util::has_casefold(&drive_c.join("users/steamuser"));
    if cf {
        ui::ok("drive_c is case-insensitive, like a prefix made by Steam");
    } else if let Some(r) = &reference {
        ui::warn(format!(
            "drive_c (or users/steamuser) is NOT case-insensitive, but Steam's prefixes here are (e.g. {})",
            util::tilde(r)
        ));
        println!("  Don't start the game with it. Undo:");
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
        ui::info("drive_c is not case-insensitive - same as the other prefixes in this library");
    }
    if !o.nested {
        println!(
            "\n  {}",
            ui::bold("Next: restore saves (dry run first), then start the game from Steam")
        );
        ui::command(format!(
            "{} restore BACKUP --only {} --saves-only",
            ui::APP,
            util::shq(Path::new(&game.name))
        ));
        println!();
    }
    0
}

fn print_log_tail(log: &Path) {
    if let Ok(t) = fs::read_to_string(log) {
        let lines: Vec<&str> = t.lines().collect();
        for l in &lines[lines.len().saturating_sub(8)..] {
            ui::detail(l);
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

/// First file that differs between two folders, or a note that the listings differ; None = same.
fn first_difference(a: &Path, b: &Path) -> Option<String> {
    let list = listing(a);
    if list != listing(b) {
        return Some("different files".into());
    }
    list.iter()
        .filter(|(_, k)| matches!(k, Kind::File(_)))
        .find(|(rel, _)| util::interrupted() || !util::same_file(&a.join(rel), &b.join(rel)))
        .map(|(rel, _)| rel.display().to_string())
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
    if o.appids.is_empty() && !o.all {
        anyhow::bail!("give one or more App IDs, or --all. Nothing changed.");
    }
    if util::is_root() {
        anyhow::bail!("run as your normal user, not with sudo. Nothing changed.");
    }
    if !have_casefold_tools() {
        anyhow::bail!("{NO_CASEFOLD_TOOLS}. Nothing changed.");
    }
    if util::steam_running() {
        anyhow::bail!(
            "Steam is running. Quit Steam fully (Steam menu > Exit), then run again. Nothing changed.",
        );
    }
    if util::wineserver_running() {
        anyhow::bail!(
            "a wineserver is running (a Windows program is still open). Close it, then run again. Nothing changed.",
        );
    }
    let steam = Steam::locate()?;
    ui::title("prefix casefold");
    ui::kv(
        "Mode",
        if o.apply {
            ui::green("APPLY")
        } else {
            format!(
                "{} {}",
                ui::yellow("DRY RUN"),
                ui::dim("- nothing is changed (add --apply)")
            )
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
                ui::info(format!(
                    "skipping library {}: no prefix there has casefold (filesystem may not support it)",
                    util::tilde(lib)
                ));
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
                None => ui::info(format!(
                    "{id}: no prefix found in its Steam library - skipped"
                )),
            }
        }
    }
    if targets.is_empty() {
        println!("\n  Nothing to do.\n");
        return Ok(0);
    }

    let mut fixed: Vec<(String, PathBuf)> = Vec::new();
    let mut problems = 0;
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
        ui::section(&name, &format!("{id} · {}", util::tilde(c)));
        let pfx = c.join("pfx");
        let dc = pfx.join("drive_c");
        if pfx.is_symlink() {
            ui::skip(format!(
                "pfx is a symlink (umu-made prefix). Rebuild it with: {} prefix create {id} --proton DIR --move-existing",
                ui::APP
            ));
            problems += 1;
            continue;
        }
        if !dc.is_dir() {
            ui::skip("no drive_c in this prefix");
            continue;
        }
        if util::has_casefold(&dc) {
            ui::ok("already case-insensitive");
            continue;
        }
        let cl = clashes(&dc);
        if !cl.is_empty() {
            ui::skip("these names differ only in upper/lower case and would clash:");
            for (a, b) in &cl {
                ui::detail(format!("{a}  <->  {b}"));
            }
            problems += 1;
            continue;
        }
        let (need, files) = tree_size(&dc);
        let avail = util::free_bytes(&pfx).unwrap_or(0);
        ui::info(format!(
            "{files} files, {} · free on this drive: {}",
            util::human(need),
            util::human(avail)
        ));
        if avail < need + (1 << 30) {
            ui::skip("not enough free space for the temporary copy (needs its size + 1 GiB)");
            problems += 1;
            continue;
        }
        if !o.apply {
            ui::step("would fix (dry run)");
            continue;
        }
        match fix_one(&pfx, &dc) {
            Ok(old) => {
                ui::ok(format!("fixed - old copy kept: {}", util::tilde(&old)));
                fixed.push((name, old));
            }
            Err(e) => {
                ui::fail(e);
                problems += 1;
            }
        }
    }

    println!();
    ui::rule();
    if o.apply {
        println!(
            "  Fixed: {}   Problems/skipped: {}",
            ui::green(fixed.len()),
            if problems > 0 {
                ui::yellow(problems)
            } else {
                "0".into()
            }
        );
        if !fixed.is_empty() {
            println!(
                "  Start each fixed game once and check its saves. Then free the space of the old copies with:"
            );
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
        println!(
            "  Dry run only. Add {} to fix. Problems/skipped: {problems}",
            ui::bold("--apply")
        );
    }
    if util::interrupted() {
        ui::warn("interrupted");
        return Ok(130);
    }
    println!();
    Ok(i32::from(problems > 0))
}

/// Copy drive_c into a new case-insensitive folder, verify, swap. Returns the kept old copy.
fn fix_one(pfx: &Path, dc: &Path) -> Result<PathBuf, String> {
    let mut t = util::stamp();
    while pfx.join(format!("drive_c.casefold-new-{t}")).exists()
        || pfx.join(format!("drive_c.no-casefold-{t}")).exists()
    {
        t.push_str("-x");
    }
    let new = pfx.join(format!("drive_c.casefold-new-{t}"));
    let old = pfx.join(format!("drive_c.no-casefold-{t}"));
    fs::create_dir(&new).map_err(|e| format!("could not create {}: {e}", new.display()))?;
    if let Err(why) = util::set_casefold(&new) {
        let _ = fs::remove_dir(&new);
        return Err(format!(
            "could not turn casefold on for a new folder here ({why}). Nothing changed for this prefix."
        ));
    }
    let sp = ui::spinner("copying");
    let status = Command::new("cp")
        .arg("-a")
        .arg(dc.join("."))
        .arg(&new)
        .status();
    sp.finish_and_clear();
    if util::interrupted() {
        return Err(format!(
            "interrupted during copy. Original drive_c untouched; unfinished copy: {} (safe to delete)",
            new.display()
        ));
    }
    if !status.map(|s| s.success()).unwrap_or(false) {
        return Err(format!(
            "copy error. Original drive_c untouched; partial copy: {} (safe to delete)",
            new.display()
        ));
    }
    let sp = ui::spinner("comparing the copy with the original");
    let difference = first_difference(dc, &new);
    sp.finish_and_clear();
    if util::interrupted() {
        return Err(format!(
            "interrupted while comparing. Original drive_c untouched; copy: {} (safe to delete)",
            new.display()
        ));
    }
    if let Some(d) = difference {
        return Err(format!(
            "the copy does not match the original ({d}). Original drive_c untouched; copy: {} (safe to delete)",
            new.display()
        ));
    }
    let first_sub = fs::read_dir(&new).ok().and_then(|rd| {
        rd.flatten()
            .map(|e| e.path())
            .find(|p| p.is_dir() && !p.is_symlink())
    });
    if let Some(sub) = first_sub
        && !util::has_casefold(&sub)
    {
        return Err(format!(
            "subfolders did not inherit casefold. Original drive_c untouched; copy: {} (safe to delete)",
            new.display()
        ));
    }
    util::rename(dc, &old).map_err(|e| {
        format!(
            "could not rename drive_c ({e}). Original untouched; copy: {} (safe to delete)",
            new.display()
        )
    })?;
    if let Err(e) = util::rename(&new, dc) {
        let state = match put_back(&old, dc) {
            Ok(()) => "original put back".to_string(),
            Err(why) => why,
        };
        return Err(format!(
            "could not move the new drive_c into place ({e}); {state}. Copy: {}",
            new.display()
        ));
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
        assert_eq!(first_difference(&a, &b).as_deref(), Some("x/f"));
        fs::write(b.join("x/f"), "same").unwrap();
        fs::write(b.join("extra"), "").unwrap();
        assert!(first_difference(&a, &b).is_some());
    }

    #[test]
    fn put_back_says_where_the_folder_still_is() {
        let d = tempfile::tempdir().unwrap();
        let (kept, place) = (d.path().join("kept"), d.path().join("place"));
        fs::create_dir(&kept).unwrap();
        fs::create_dir(&place).unwrap();
        let e = put_back(&kept, &place).unwrap_err();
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
