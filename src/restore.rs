//! `restore`: put a Windows Ludusavi backup into Linux Steam/Proton prefixes.

use crate::manifest::{Manifest, Ordered};
use crate::steam::{Game, Steam};
use crate::windrive::{self, Drive};
use crate::{prefix, ui, util};
use anyhow::{Context, Result, bail};
use regex::Regex;
use serde::Deserialize;
use serde::de::IgnoredAny;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Where the saves come from.
pub enum Source {
    /// A Ludusavi backup folder.
    Backup(PathBuf),
    /// A mounted Windows drive (only read).
    Drive(Drive),
}

pub struct Options {
    pub source: Source,
    pub only: Vec<String>,
    pub saves_only: bool,
    pub apply: bool,
    pub create_prefix: bool,
    pub proton: Option<PathBuf>,
    pub manifest: Option<PathBuf>,
    pub verbose: bool,
    /// Print only a JSON summary.
    pub json: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct Mapping {
    pub(crate) name: Option<String>,
    drives: Option<HashMap<String, String>>,
    backups: Vec<BackupEntry>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct BackupEntry {
    name: Option<String>,
    files: Option<Ordered<IgnoredAny>>,
    children: Option<Vec<IgnoredAny>>,
}

impl Mapping {
    pub(crate) fn read(gdir: &Path) -> Result<Mapping> {
        let text = fs::read_to_string(gdir.join("mapping.yaml"))?;
        Ok(serde_norway::from_str(&text)?)
    }

    /// Folder in the backup -> drive, turned around.
    fn drive_folders(&self) -> HashMap<String, String> {
        let drives = self.drives.clone().unwrap_or_default();
        drives.into_iter().map(|(k, v)| (v, k)).collect()
    }

    /// A Windows drive looks like a backup whose "C:" is the drive's own top folder.
    fn of_drive(name: String, files: Vec<String>) -> Mapping {
        Mapping {
            name: Some(name),
            drives: Some(HashMap::from([(".".into(), "C:".into())])),
            backups: vec![BackupEntry {
                name: Some(".".into()),
                files: Some(Ordered(
                    files.into_iter().map(|f| (f, IgnoredAny)).collect(),
                )),
                children: None,
            }],
        }
    }
}

/// Files Steam itself maintains inside userdata/<id>/<appid>/ - restoring Windows copies could confuse Steam Cloud.
const STEAM_OWN_FILES: &[&str] = &["remotecache.vdf"];
/// Files the manifest tags "config" that actually hold progress (Ren'Py "persistent" = unlocks).
const PROGRESS_FILES: &[&str] = &["persistent"];

#[derive(Default)]
struct Totals {
    copied: usize,
    same: usize,
    kept_old: usize,
    skipped: usize,
    steam_own: usize,
    settings: usize,
    /// Something went wrong (unlike skipped, which is expected): the exit code is 1.
    failed: usize,
}

static STEAMAPPS_COMMON: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)/steamapps/common/([^/]+)/(.*)$").unwrap());
static STEAM_USERDATA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^[A-Za-z]:/(?:.*/)?Steam/userdata/(.*)$").unwrap());
static DRIVE_C: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[Cc]:/(.*)$").unwrap());
static USERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z]:/Users/([^/]+)/").unwrap());
static DRIVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z]:").unwrap());

fn windows_user(paths: &[String]) -> Option<String> {
    paths.iter().find_map(|p| {
        let u = USERS.captures(p)?.get(1)?.as_str().to_string();
        (!["public", "default"].contains(&u.to_lowercase().as_str())).then_some(u)
    })
}

/// A path from the backup's own text that must not be followed: with ".." or an empty part (which
/// would make the rest an absolute path) it could point outside the game's folders.
fn unsafe_path(p: &str) -> bool {
    let p = p.replace('\\', "/");
    p.contains('\0')
        || p.split('/').any(|part| part == "..")
        || p.trim_start_matches('/').contains("//")
}

/// A backup or drive folder name from mapping.yaml: one plain name ("." = the game's own folder).
fn plain_name(n: &str) -> bool {
    n == "." || (!n.is_empty() && n != ".." && !n.contains(['/', '\\', '\0']))
}

/// Where a backed-up Windows file is in the backup; None if its path is unsafe.
fn source_of(
    gdir: &Path,
    bname: &str,
    drives: &HashMap<String, String>,
    wp: &str,
) -> Option<PathBuf> {
    let drive = if DRIVE.is_match(wp) { &wp[..2] } else { "" };
    let folder = drives.get(drive).cloned().unwrap_or_else(|| {
        if drive.is_empty() {
            "drive-0".into()
        } else {
            format!("drive-{}", drive.trim_end_matches(':'))
        }
    });
    let rel = if drive.is_empty() {
        wp.trim_start_matches('/')
    } else {
        wp.get(3..).unwrap_or("")
    };
    (!unsafe_path(wp) && plain_name(&folder) && plain_name(bname))
        .then(|| gdir.join(bname).join(&folder).join(rel))
}

/// The files of a game's latest full backup: Windows path, and where it is (None = unsafe path).
pub(crate) fn backed_up_files(gdir: &Path, m: &Mapping) -> Vec<(String, Option<PathBuf>)> {
    let drives = m.drive_folders();
    let Some(full) = m.backups.last() else {
        return Vec::new();
    };
    let bname = full.name.as_deref().unwrap_or(".");
    let files = full.files.iter().flat_map(|f| &f.0);
    files
        .map(|(wp, _)| {
            let src = source_of(gdir, bname, &drives, wp);
            (
                wp.clone(),
                src.map(|s| if s.is_file() { s } else { ci_path(&s) }),
            )
        })
        .collect()
}

/// Linux destination for one backed-up Windows file: (path or None, reason).
fn target_for(
    win_path: &str,
    prefix: Option<&Path>,
    game: &Game,
    steam_root: &Path,
    winuser: Option<&str>,
    name: &str,
    man: &Manifest,
) -> (Option<PathBuf>, String) {
    let p = win_path.replace('\\', "/");
    if unsafe_path(&p) {
        return (None, "unsafe path in the backup - not copied".into());
    }
    if let Some(m) = STEAMAPPS_COMMON.captures(&p) {
        if m[1].to_lowercase() != game.installdir.to_lowercase() {
            return (None, "install folder name differs".into());
        }
        return (
            Some(
                game.lib
                    .join("steamapps/common")
                    .join(&game.installdir)
                    .join(&m[2]),
            ),
            "game folder".into(),
        );
    }
    if let Some(m) = STEAM_USERDATA.captures(&p) {
        return (
            Some(steam_root.join("userdata").join(&m[1])),
            "Steam userdata".into(),
        );
    }
    let Some(prefix) = prefix else {
        return (
            None,
            "no prefix yet - start the game once in Steam, quit, run again".into(),
        );
    };
    if let Some((t, why)) = man.target(name, &p, prefix, &game.installdir) {
        return (Some(t), why);
    }
    if let Some(u) = winuser {
        let re = Regex::new(&format!(r"(?i)^[A-Za-z]:/Users/{}/(.*)$", regex::escape(u))).unwrap();
        if let Some(m) = re.captures(&p) {
            let mut rest = m[1].to_string();
            let base = prefix.join("drive_c/users/steamuser");
            if rest.starts_with("Documents/")
                && !base.join("Documents").is_dir()
                && base.join("My Documents").is_dir()
            {
                rest = format!("My Documents/{}", &rest["Documents/".len()..]);
            }
            return (Some(base.join(rest)), "prefix user folder".into());
        }
    }
    if let Some(m) = DRIVE_C.captures(&p) {
        return (Some(prefix.join("drive_c").join(&m[1])), "prefix C:".into());
    }
    (None, "not on C: and not in a Steam game folder".into())
}

/// Path with each missing component replaced by an existing entry that differs only in
/// upper/lower case (if exactly one exists). Components that exist as written are kept.
pub fn ci_path(path: &Path) -> PathBuf {
    if !path.is_absolute() {
        return path.to_path_buf();
    }
    let parts: Vec<_> = path
        .components()
        .skip(1)
        .map(|c| c.as_os_str().to_owned())
        .collect();
    let mut cur = PathBuf::from("/");
    for (i, part) in parts.iter().enumerate() {
        let next = cur.join(part);
        if next.symlink_metadata().is_ok() {
            cur = next;
            continue;
        }
        let want = part.to_string_lossy().to_lowercase();
        let hits: Vec<_> = fs::read_dir(&cur)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name())
                    .filter(|n| n.to_string_lossy().to_lowercase() == want)
                    .collect()
            })
            .unwrap_or_default();
        if hits.len() == 1 {
            cur = cur.join(&hits[0]);
            continue;
        }
        for rest in &parts[i..] {
            cur.push(rest);
        }
        return cur;
    }
    cur
}

/// Short display form of a destination: pfx:/…, game:/…, userdata:/…
fn short_dst(
    dst: &Path,
    prefix: Option<&Path>,
    game: &Game,
    steam_root: &Path,
    verbose: bool,
) -> String {
    if verbose {
        return dst.display().to_string();
    }
    let gamedir = game.lib.join("steamapps/common").join(&game.installdir);
    for (base, label) in [
        (prefix.map(|p| p.join("drive_c")), "C:"),
        (Some(gamedir), "game:"),
        (Some(steam_root.join("userdata")), "userdata:"),
    ] {
        if let Some(b) = base
            && let Ok(r) = dst.strip_prefix(&b)
        {
            return format!("{label}/{}", r.display());
        }
    }
    util::tilde(dst)
}

/// A string as JSON.
fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The `--json` summary. "version" goes up if a field changes its meaning or disappears.
fn json_summary(
    apply: bool,
    interrupted: bool,
    t: &Totals,
    todo: &[String],
    regs: &[(String, u64, PathBuf)],
) -> String {
    let todo: Vec<String> = todo.iter().map(|s| json_str(s)).collect();
    let regs: Vec<String> = regs
        .iter()
        .map(|(name, appid, p)| {
            format!(
                "{{\"game\":{},\"appid\":{appid},\"file\":{}}}",
                json_str(name),
                json_str(&p.to_string_lossy())
            )
        })
        .collect();
    format!(
        "{{\"version\":1,\"applied\":{apply},\"interrupted\":{interrupted},\"copied\":{},\"identical\":{},\"old_kept\":{},\"skipped\":{},\"settings_skipped\":{},\"steam_records\":{},\"failed\":{},\"todo\":[{}],\"registry\":[{}]}}",
        t.copied,
        t.same,
        t.kept_old,
        t.skipped,
        t.settings,
        t.steam_own,
        t.failed,
        todo.join(","),
        regs.join(",")
    )
}

pub fn run(o: Options) -> Result<i32> {
    if o.json && !crate::report::active() {
        // Only the summary is printed.
        let o = Options { json: false, ..o };
        let (code, json) = crate::report::with_reporter(|_| {}, || run_inner(o))?;
        println!("{json}");
        return Ok(code);
    }
    Ok(run_inner(o)?.0)
}

/// Exit code and JSON summary.
fn run_inner(o: Options) -> Result<(i32, String)> {
    let from = match &o.source {
        Source::Backup(p) => p.clone(),
        Source::Drive(d) => std::path::absolute(&d.root).unwrap_or_else(|_| d.root.clone()),
    };
    let drive = match &o.source {
        Source::Backup(_) => None,
        Source::Drive(d) => Some(d),
    };
    if !from.is_dir() {
        bail!(
            "{} folder not found: {}",
            if drive.is_some() { "drive" } else { "backup" },
            from.display()
        );
    }
    let drive_user = drive.map(windrive::user).transpose()?;
    if o.apply && util::steam_running() {
        bail!(
            "Steam is running and may sync or change save files while they are copied. Quit Steam fully (Steam menu > Exit), then run again. Nothing changed.",
        );
    }
    if o.apply && util::wineserver_running() {
        bail!(
            "a wineserver is running (a Windows program is still open). Close it, then run again. Nothing changed.",
        );
    }
    let steam = Steam::locate()?;
    let man_path = Manifest::locate(o.manifest.as_deref())?;
    let sp = ui::spinner("Reading Ludusavi manifest");
    let t0 = std::time::Instant::now();
    let man = Manifest::load(&man_path)?;
    sp.finish_and_clear();

    ui::title(if drive.is_some() {
        "restore-drive"
    } else {
        "restore"
    });
    ui::kv(
        if drive.is_some() {
            "Windows drive"
        } else {
            "Backup"
        },
        util::tilde(&from),
    );
    if let Some(u) = &drive_user {
        ui::kv("Windows user", u);
    }
    ui::kv(
        "Manifest",
        format!(
            "{} {}",
            util::tilde(&man.path),
            ui::dim(format!(
                "({} games, {:.1}s)",
                man.games.len(),
                t0.elapsed().as_secs_f64()
            ))
        ),
    );
    ui::kv(
        "Libraries",
        steam
            .libs
            .iter()
            .map(|l| util::tilde(l))
            .collect::<Vec<_>>()
            .join(", "),
    );
    ui::kv(
        "Mode",
        if o.apply {
            ui::green("APPLY - copying files")
        } else {
            format!(
                "{} {}",
                ui::yellow("DRY RUN"),
                ui::dim("- nothing is changed (add --apply)")
            )
        },
    );
    let mut opts = Vec::new();
    if o.saves_only {
        opts.push("saves only (settings files skipped)".to_string());
    }
    if o.create_prefix {
        opts.push(match &o.proton {
            Some(p) => format!(
                "create missing prefixes (default Proton: {})",
                util::tilde(p)
            ),
            None => "create missing prefixes".to_string(),
        });
    }
    if !opts.is_empty() {
        ui::kv("Options", opts.join(" · "));
    }

    let only: BTreeSet<String> = o.only.iter().map(|s| s.to_lowercase()).collect();
    let mut seen = BTreeSet::new();
    let mut totals = Totals::default();
    let mut todo: Vec<String> = Vec::new();
    let mut regs: Vec<(String, u64, PathBuf)> = Vec::new();

    if drive.is_some() && util::read_only(&from) == Some(false) {
        println!();
        ui::warn(
            "the Windows drive is mounted writable. Nisse only reads it, but a read-only mount is safer: udisksctl mount -b DEVICE -o ro",
        );
    }
    let entries: Vec<(String, Option<Mapping>)> = match drive {
        Some(d) => {
            let sp = ui::spinner("Looking for saves on the Windows drive");
            let found = windrive::find(&man, &steam, d, &only);
            sp.finish_and_clear();
            found?
                .into_iter()
                .map(|(name, files)| (name.clone(), Some(Mapping::of_drive(name, files))))
                .collect()
        }
        None => {
            let mut names: Vec<String> = fs::read_dir(&from)
                .with_context(|| format!("reading {}", from.display()))?
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names.into_iter().map(|n| (n, None)).collect()
        }
    };
    if drive.is_some() && entries.is_empty() {
        println!();
        ui::info("no saves found on the Windows drive");
    }

    'games: for (entry, mapping) in entries {
        if util::interrupted() {
            break;
        }
        let gdir = match drive {
            Some(_) => from.clone(),
            None => from.join(&entry),
        };
        let mapping = match mapping {
            Some(m) => m,
            None => {
                let mp = gdir.join("mapping.yaml");
                if !mp.is_file() {
                    continue;
                }
                match Mapping::read(&gdir) {
                    Ok(m) => m,
                    Err(e) => {
                        ui::section(&entry, "");
                        ui::fail(format!("cannot read mapping.yaml: {e}"));
                        totals.failed += 1;
                        todo.push(format!("{entry}: mapping.yaml could not be read"));
                        continue;
                    }
                }
            }
        };
        let name = mapping.name.clone().unwrap_or_else(|| entry.clone());
        if !only.is_empty() && !only.contains(&name.to_lowercase()) {
            continue;
        }
        seen.insert(name.to_lowercase());
        let Some(full) = mapping.backups.last() else {
            continue;
        };
        let files: Vec<String> = full
            .files
            .as_ref()
            .map(|f| f.0.iter().map(|(k, _)| k.clone()).collect())
            .unwrap_or_default();
        let bname = full.name.clone().unwrap_or_else(|| ".".into());
        let drives = mapping.drive_folders();
        let cand = man.steam_ids(&name);
        let appid = cand
            .iter()
            .copied()
            .find(|a| steam.games.contains_key(a))
            .or_else(|| cand.first().copied());
        let game = appid.and_then(|a| steam.games.get(&a));
        let mut prefix = appid.and_then(|a| steam.find_prefix(a));
        let winuser = windows_user(&files);
        let state = match (appid, game, &prefix) {
            (None, _, _) => ui::yellow("no Steam AppID in manifest"),
            (Some(_), None, _) => ui::yellow("not installed on Linux"),
            (_, _, Some(_)) => ui::green("prefix OK"),
            _ => ui::yellow("NO PREFIX YET"),
        };
        ui::section(
            &name,
            &format!(
                "{} · {} file{} · {}",
                appid.map(|a| a.to_string()).unwrap_or("?".into()),
                files.len(),
                if files.len() == 1 { "" } else { "s" },
                state
            ),
        );
        if full.children.as_ref().is_some_and(|c| !c.is_empty()) {
            ui::warn("has differential backups; using the full backup only");
            todo.push(format!(
                "{name}: newer differential backups were not used - check its save date, or make a full backup in Ludusavi"
            ));
        }
        if bname.to_lowercase().ends_with(".zip") || !plain_name(&bname) {
            ui::fail(if plain_name(&bname) {
                "zip backups are not supported - make a backup in Ludusavi's simple format"
            } else {
                "unsafe backup name in mapping.yaml - nothing copied for this game"
            });
            totals.failed += 1;
            totals.skipped += files.len();
            todo.push(format!("{name}: its backup could not be used (see above)"));
            continue;
        }
        let (Some(appid), Some(game)) = (appid, game) else {
            totals.skipped += files.len();
            todo.push(format!(
                "{name}: {}",
                if appid.is_none() {
                    "no Steam AppID in manifest"
                } else {
                    "not installed on Linux"
                }
            ));
            continue;
        };

        let mut cant_create = String::new();
        if prefix.is_none() && o.create_prefix {
            match steam.proton_for(appid, o.proton.as_deref()) {
                Err(why) => {
                    ui::warn(format!("cannot create prefix: {why}"));
                    cant_create = why;
                }
                Ok((dir, how)) if !o.apply => {
                    ui::step(format!(
                        "would create the prefix with {} {}",
                        util::tilde(&dir),
                        ui::dim(format!("({how})"))
                    ));
                    prefix = steam.compat_dir(appid).map(|c| c.join("pfx"));
                }
                Ok((dir, how)) => {
                    ui::step(format!(
                        "creating the prefix with {} {}",
                        util::tilde(&dir),
                        ui::dim(format!("({how})"))
                    ));
                    let rc = prefix::create(&prefix::CreateOptions {
                        appid,
                        proton: dir,
                        move_existing: false,
                        nested: true,
                    });
                    prefix = if rc == 0 {
                        steam.find_prefix(appid)
                    } else {
                        None
                    };
                    if prefix.is_none() {
                        ui::fail(format!(
                            "prefix not created (exit code {rc}) - nothing copied for this game"
                        ));
                        totals.skipped += files.len();
                        totals.failed += 1;
                        todo.push(format!("{name}: prefix creation failed (see above)"));
                        continue 'games;
                    }
                }
            }
        }
        let no_save_tags = o.saves_only && man.has_files(&name) && !man.has_save_tags(&name);
        if no_save_tags {
            ui::info(
                "Ludusavi tags no file of this game as a save, so its 'settings' files may hold progress - copying them",
            );
        }

        let mut missing_prefix = false;
        // Destinations already used for this game (lower case: Windows names are case-insensitive).
        let mut taken: HashSet<String> = HashSet::new();
        let mut clashing = false;
        let same_before = totals.same;
        for wp in &files {
            if util::interrupted() {
                break 'games;
            }
            let base_lower = Path::new(wp)
                .file_name()
                .map(|f| f.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if wp.replace('\\', "/").to_lowercase().contains("/userdata/")
                && STEAM_OWN_FILES.contains(&base_lower.as_str())
            {
                totals.steam_own += 1;
                ui::skip(format!(
                    "{wp}  {}",
                    ui::dim("Steam's own sync record - left to Steam")
                ));
                continue;
            }
            let mut kind = String::new();
            if o.saves_only {
                let tags = man.file_tags(&name, wp, &game.installdir);
                let is_setting = tags.as_ref().is_some_and(|t| !t.contains("save"));
                if is_setting && PROGRESS_FILES.contains(&base_lower.as_str()) {
                    kind = "Ren'Py unlocks - always copied".into();
                } else if is_setting && no_save_tags {
                    kind = "tagged settings, but the game has no save-tagged files - copied as possible save".into();
                } else if is_setting {
                    totals.settings += 1;
                    ui::skip(format!("{wp}  {}", ui::dim("settings file (--saves-only)")));
                    continue;
                } else if tags.is_none() {
                    kind = "type unknown - not in the manifest".into();
                }
            }
            let Some(mut src) = source_of(&gdir, &bname, &drives, wp) else {
                totals.skipped += 1;
                totals.failed += 1;
                ui::fail(format!("{wp}  unsafe path in the backup - not copied"));
                continue;
            };
            let (dst, why) = target_for(
                wp,
                prefix.as_deref(),
                game,
                &steam.root,
                winuser.as_deref(),
                &name,
                &man,
            );
            if !src.is_file() {
                src = ci_path(&src);
            }
            let Some(dst) = dst.map(|d| ci_path(&d)) else {
                totals.skipped += 1;
                ui::skip(format!("{wp}  {}", ui::dim(&why)));
                missing_prefix |= why.starts_with("no prefix");
                continue;
            };
            if !src.is_file() {
                totals.skipped += 1;
                totals.failed += 1;
                ui::fail(format!("missing in backup: {}", src.display()));
                continue;
            }
            if !taken.insert(dst.to_string_lossy().to_lowercase()) {
                totals.skipped += 1;
                clashing = true;
                ui::skip(format!(
                    "{wp}  {}",
                    ui::dim("another file of this backup already goes to the same place")
                ));
                continue;
            }
            if dst.is_file() && util::same_file(&src, &dst) {
                totals.same += 1;
                if o.verbose {
                    ui::same(wp);
                }
                continue;
            }
            let exists = dst.symlink_metadata().is_ok();
            let label = if exists { "replace" } else { "copy" };
            let note = if kind.is_empty() {
                String::new()
            } else {
                format!("  {}", ui::yellow(format!("({kind})")))
            };
            if o.apply
                && let Err(e) = apply_copy(&src, &dst)
            {
                ui::fail(format!("{wp}  → {}: {e:#}", dst.display()));
                totals.skipped += 1;
                totals.failed += 1;
                continue;
            }
            ui::copy(label, format!("{wp}{note}"));
            ui::detail(format!(
                "→ {}  [{why}]{}",
                short_dst(&dst, prefix.as_deref(), game, &steam.root, o.verbose),
                if exists {
                    "  old file kept as .before-ludusavi"
                } else {
                    ""
                }
            ));
            totals.copied += 1;
            if exists {
                totals.kept_old += 1;
            }
        }
        let same_here = totals.same - same_before;
        if same_here > 0 && !o.verbose {
            ui::same(format!(
                "{same_here} file{} already identical",
                if same_here == 1 { "" } else { "s" }
            ));
        }
        if clashing {
            todo.push(format!(
                "{name}: several backed-up files belong in the same place; only the first was used (see above)"
            ));
        }
        if missing_prefix && !cant_create.is_empty() {
            todo.push(format!("{name}: prefix not created - {cant_create}"));
        } else if missing_prefix {
            todo.push(format!(
                "{name}: start it once in Steam, quit, then run this again (or use --create-prefix)"
            ));
        }
        for regname in ["registry.reg", "registry.yaml"] {
            if drive.is_some() {
                break;
            }
            let rp = gdir.join(&bname).join(regname);
            if rp.is_file() {
                regs.push((name.clone(), appid, rp));
            }
        }
    }

    for o in only.difference(&seen) {
        println!();
        ui::warn(format!(
            "{}: '{o}' (use the game name exactly as Ludusavi shows it)",
            if drive.is_some() {
                "no saves found on the drive"
            } else {
                "not in the backup"
            }
        ));
    }

    println!();
    ui::rule();
    let mut t = ui::table();
    t.set_header(vec![
        if o.apply { "Copied" } else { "Would copy" },
        "Identical",
        "Old kept",
        "Skipped",
        "Settings skipped",
        "Steam records",
    ]);
    t.add_row(vec![
        ui::green_cell(totals.copied),
        totals.same.into(),
        totals.kept_old.into(),
        if totals.skipped > 0 {
            ui::yellow_cell(totals.skipped)
        } else {
            "0".into()
        },
        totals.settings.into(),
        totals.steam_own.into(),
    ]);
    ui::print_table(&t);
    if util::interrupted() {
        ui::warn("interrupted - stopped after the last file shown above");
    }
    if !todo.is_empty() {
        println!("\n  {}", ui::bold("To do"));
        for t in &todo {
            println!("  {} {t}", ui::yellow("•"));
        }
    }
    if !regs.is_empty() {
        println!("\n  {}", ui::bold("Registry saves"));
        println!(
            "  {}",
            ui::dim(
                "Import by hand after the game has started once. They can hold PROGRESS (Unity games keep progress in the registry):"
            )
        );
        for (name, appid, rp) in &regs {
            if rp.extension().is_some_and(|e| e == "yaml") {
                println!(
                    "  {} {name}: {} is the old YAML format; re-run the backup with Ludusavi 0.31+",
                    ui::yellow("•"),
                    rp.display()
                );
            } else {
                let dir = util::state_dir()?.join("registry");
                let safe = dir.join(format!("{appid}.reg"));
                if o.apply
                    && let Err(e) = fs::create_dir_all(&dir).and_then(|()| fs::copy(rp, &safe))
                {
                    ui::fail(format!("{name}: could not write {}: {e}", safe.display()));
                    totals.failed += 1;
                    continue;
                }
                println!(
                    "  {} {name}{}",
                    ui::cyan("•"),
                    if o.apply {
                        ""
                    } else {
                        "  (file is put there by --apply)"
                    }
                );
                ui::command(regedit_command(&safe, *appid));
            }
        }
    }
    if o.apply && totals.copied > 0 {
        println!("\n  {}", ui::bold("Before you delete anything"));
        println!(
            "  Keep your {} until you've started each game once and seen its saves.",
            if drive.is_some() {
                "Windows drive as it is"
            } else {
                "Ludusavi backup"
            }
        );
        println!(
            "  If Steam asks which save to keep: \"Local\" is the one just restored. Compare both first - a newer date can hold less progress."
        );
    }
    if !o.apply && totals.copied > 0 {
        println!(
            "\n  {} add {} to copy these files",
            ui::cyan("→"),
            ui::bold("--apply")
        );
    }
    println!();
    let json = json_summary(o.apply, util::interrupted(), &totals, &todo, &regs);
    let code = if util::interrupted() {
        130
    } else {
        i32::from(totals.failed > 0)
    };
    Ok((code, json))
}

/// `wine regedit` through protontricks. Its -c text is run by a shell, so the path is quoted again
/// inside it.
fn regedit_command(reg: &Path, appid: u64) -> String {
    let inner = format!("wine regedit {}", util::shq(reg));
    format!("protontricks -c {} {appid}", util::shq(Path::new(&inner)))
}

/// Copy one file into place. The copy is made and checked under a temporary name first, so a full
/// disk or an error never leaves the game with half a save or none. An existing file is kept.
fn apply_copy(src: &Path, dst: &Path) -> Result<()> {
    if dst.is_dir() {
        bail!("there is a folder with this name");
    }
    let parent = dst.parent().context("no parent folder")?;
    fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    let part = util::unique(util::with_suffix(
        dst,
        &format!(".nisse-part-{}", std::process::id()),
    ));
    let copied = copy_checked(src, &part).and_then(|()| swap_in(&part, dst));
    if copied.is_err() {
        // only the unfinished copy made above
        let _ = fs::remove_file(&part);
    }
    copied
}

fn copy_checked(src: &Path, part: &Path) -> Result<()> {
    util::copy_keep_time(src, part).context("copying")?;
    if !util::same_file(src, part) {
        bail!("the copy does not match the backup");
    }
    // A read-only backup must not give a save that the game can't write.
    use std::os::unix::fs::PermissionsExt;
    let mut perm = fs::metadata(part)?.permissions();
    if perm.mode() & 0o600 != 0o600 {
        perm.set_mode(perm.mode() | 0o600);
        fs::set_permissions(part, perm)?;
    }
    Ok(())
}

/// Put `part` in place of `dst`; what was there is kept as .before-ludusavi.
fn swap_in(part: &Path, dst: &Path) -> Result<()> {
    if dst.symlink_metadata().is_err() {
        return Ok(util::rename(part, dst)?);
    }
    let mut keep = util::with_suffix(dst, ".before-ludusavi");
    let mut n = 1;
    while keep.symlink_metadata().is_ok() {
        n += 1;
        keep = util::with_suffix(dst, &format!(".before-ludusavi-{n}"));
    }
    util::rename(dst, &keep).context("keeping the old file")?;
    if let Err(e) = util::rename(part, dst) {
        if let Err(back) = util::rename(&keep, dst) {
            bail!("{e}; the old file is now {} ({back})", keep.display());
        }
        bail!("{e}; the old file was put back");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ci_path_reuses_existing_case() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("Documents/my games/X")).unwrap();
        let p = ci_path(&d.path().join("Documents/My Games/X/s.sav"));
        assert_eq!(p, d.path().join("Documents/my games/X/s.sav"));
        // ambiguous: two case variants -> keep as written
        fs::create_dir_all(d.path().join("Documents/MY GAMES")).unwrap();
        let p = ci_path(&d.path().join("Documents/My Games/Y"));
        assert_eq!(p, d.path().join("Documents/My Games/Y"));
    }

    #[test]
    fn windows_user_skips_public() {
        let v = vec![
            "C:/Users/Public/x".to_string(),
            "C:/Users/alex/AppData/y".to_string(),
        ];
        assert_eq!(windows_user(&v).as_deref(), Some("alex"));
    }

    fn game() -> Game {
        Game {
            lib: "/lib".into(),
            installdir: "Foo".into(),
            name: "Foo".into(),
        }
    }

    fn man() -> Manifest {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("m.yaml");
        fs::write(
            &p,
            r#""Foo": {files: {"<winAppData>/Foo": {tags: [save]}}, steam: {id: 1}}"#,
        )
        .unwrap();
        Manifest::load(&p).unwrap()
    }

    fn target(p: &str) -> Option<PathBuf> {
        let pfx = Path::new("/pfx");
        target_for(
            p,
            Some(pfx),
            &game(),
            Path::new("/steam"),
            Some("alex"),
            "Foo",
            &man(),
        )
        .0
    }

    #[test]
    fn targets() {
        let t = |p: &str| target(p).map(|p| p.display().to_string());
        let some = |s: &str| Some(s.to_string());
        assert_eq!(
            t("D:/Steam/steamapps/common/foo/s.sav"),
            some("/lib/steamapps/common/Foo/s.sav")
        );
        assert_eq!(t("D:/Steam/steamapps/common/Bar/s.sav"), None);
        assert_eq!(
            t("C:/Steam/userdata/1/2/remote/s"),
            some("/steam/userdata/1/2/remote/s")
        );
        assert_eq!(
            t(r"C:\Users\alex\AppData\Roaming\Foo\s.sav"),
            some("/pfx/drive_c/users/steamuser/AppData/Roaming/Foo/s.sav")
        );
        assert_eq!(
            t("C:/Users/alex/Other/s"),
            some("/pfx/drive_c/users/steamuser/Other/s")
        );
        assert_eq!(t("C:/ProgramData/x"), some("/pfx/drive_c/ProgramData/x"));
        assert_eq!(t("E:/x"), None);
    }

    #[test]
    fn unsafe_paths_are_refused_in_every_rule() {
        for p in [
            "D:/Steam/steamapps/common/Foo/../../x",
            "C:/Steam/userdata/../x",
            r"C:\Users\alex\AppData\Roaming\Foo\..\..\x",
            "C:/Users/alex/../../x",
            "C:/../x",
            "C://etc/x",
            "C:/Steam/userdata//etc/x",
            "D:/Steam/steamapps/common/Foo//etc/x",
            "C:/Users/alex//etc/x",
        ] {
            assert_eq!(target(p), None, "{p}");
        }
        assert!(!unsafe_path("C:/a..b/..c/d.."));
        assert!(!unsafe_path("/srv/alex/x"));
        for n in ["..", "", "/etc", "a/b", r"a\b"] {
            assert!(!plain_name(n), "{n}");
        }
        assert!(plain_name(".") && plain_name("backup-1") && plain_name("drive-C"));
    }

    #[test]
    fn copies_keep_the_old_file_and_are_writable() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let (src, dst) = (d.path().join("src"), d.path().join("sub/dst"));
        fs::write(&src, "new").unwrap();
        fs::set_permissions(&src, fs::Permissions::from_mode(0o444)).unwrap();
        apply_copy(&src, &dst).unwrap();
        assert_eq!(
            fs::metadata(&dst).unwrap().permissions().mode() & 0o777,
            0o644
        );
        fs::write(&dst, "old").unwrap();
        apply_copy(&src, &dst).unwrap();
        fs::write(&dst, "older").unwrap();
        apply_copy(&src, &dst).unwrap();
        let read = |n: &str| fs::read_to_string(d.path().join("sub").join(n)).unwrap();
        assert_eq!(read("dst"), "new");
        assert_eq!(read("dst.before-ludusavi"), "old");
        assert_eq!(read("dst.before-ludusavi-2"), "older");
        assert_eq!(fs::read_dir(d.path().join("sub")).unwrap().count(), 3);
    }

    #[test]
    fn failed_copy_leaves_everything_as_it_was() {
        let d = tempfile::tempdir().unwrap();
        let dst = d.path().join("dst");
        fs::write(&dst, "old").unwrap();
        assert!(apply_copy(&d.path().join("missing"), &dst).is_err());
        assert_eq!(fs::read_to_string(&dst).unwrap(), "old");
        // a folder in the way is never moved aside
        let src = d.path().join("src");
        fs::write(&src, "new").unwrap();
        let folder = d.path().join("folder");
        fs::create_dir(&folder).unwrap();
        assert!(apply_copy(&src, &folder).is_err());
        assert!(folder.is_dir());
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 3);
    }

    #[test]
    fn json_is_escaped() {
        assert_eq!(json_str("a\"b\\c\nü"), r#""a\"b\\c\u000aü""#);
        let t = Totals {
            copied: 2,
            ..Default::default()
        };
        let regs = [("A".to_string(), 1, PathBuf::from("/r.reg"))];
        assert_eq!(
            json_summary(true, false, &t, &["x".into()], &regs),
            r#"{"version":1,"applied":true,"interrupted":false,"copied":2,"identical":0,"old_kept":0,"skipped":0,"settings_skipped":0,"steam_records":0,"failed":0,"todo":["x"],"registry":[{"game":"A","appid":1,"file":"/r.reg"}]}"#
        );
    }

    #[test]
    fn regedit_command_quotes_twice() {
        assert_eq!(
            regedit_command(Path::new("/s/1.reg"), 1),
            "protontricks -c 'wine regedit /s/1.reg' 1"
        );
        assert_eq!(
            regedit_command(Path::new("/a b/1.reg"), 1),
            r"protontricks -c 'wine regedit '\''/a b/1.reg'\''' 1"
        );
    }
}
