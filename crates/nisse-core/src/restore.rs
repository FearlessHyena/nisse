//! `restore`: put a Windows Ludusavi backup into Linux Steam/Proton prefixes.

use crate::manifest::{Manifest, Ordered, Rule};
use crate::msg::Msg;
use crate::report::{Join, Text, Tone};
use crate::runlog::{self, Change};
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
/// Steam's marker in every folder it syncs. Steam makes it itself.
const STEAM_MARKER: &str = "steam_autocloud.vdf";
/// Files the manifest tags "config" that actually hold progress (Ren'Py "persistent" = unlocks).
const PROGRESS_FILES: &[&str] = &["persistent"];

#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Totals {
    copied: usize,
    same: usize,
    kept_old: usize,
    skipped: usize,
    steam_own: usize,
    settings: usize,
    /// Log files left out by `saves_only`.
    logs: usize,
    /// Of the copied: pictures.
    pictures: usize,
    /// Of the skipped: those whose place on Linux isn't known.
    no_place: usize,
    /// Of the skipped: those for the Windows version of a game that Steam runs as a Linux game.
    for_windows: usize,
    /// Something went wrong (unlike skipped, which is expected): the exit code is 1.
    failed: usize,
    /// Files that would replace an existing one with a newer / older date.
    newer_here: usize,
    newer_in_backup: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum GameState {
    /// Its files can be restored (or are already the same).
    Ready,
    /// Like `Ready`; its prefix was or would be created first.
    Prepare,
    /// It has no prefix, and none was asked for or possible.
    NoPrefix,
    NotInstalled,
    NoAppId,
    /// The backup of this game can't be read, or preparing it failed.
    Unusable,
}

/// What a run did for one game, or would do (dry run).
#[derive(Debug, Clone, PartialEq)]
pub struct GameReport {
    /// As Ludusavi names it; this is what `Options::only` takes.
    pub name: String,
    pub appid: Option<u64>,
    pub state: GameState,
    /// Files in the backup.
    pub files: usize,
    /// Copied, or would be.
    pub copied: usize,
    /// Of those: how many are pictures (often a save's preview, of no use without it).
    pub pictures: usize,
    /// Of those: how many replace a file that is there (it is kept).
    pub replaced: usize,
    /// Of those: how many replace a file with a newer date. A newer date can hold less progress.
    pub newer_here: usize,
    pub newer_in_backup: usize,
    /// Of the files that replace one here: the newest date and the size in all, in the backup and here
    /// (to compare both saves before choosing).
    pub backup_date: Option<std::time::SystemTime>,
    pub here_date: Option<std::time::SystemTime>,
    pub backup_bytes: u64,
    pub here_bytes: u64,
    pub same: usize,
    pub skipped: usize,
    /// Of those: how many Nisse can't tell a place on Linux for.
    pub no_place: usize,
    /// Of those: how many are for the Windows version, while Steam runs the game's Linux version.
    pub for_windows: usize,
    pub settings_skipped: usize,
    /// Log files left out by `Options::saves_only`.
    pub logs_skipped: usize,
    pub failed: usize,
    /// What the user should know or do about it.
    pub todo: Vec<Text>,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub exit_code: i32,
    pub applied: bool,
    pub interrupted: bool,
    pub games: Vec<GameReport>,
    /// Its id in the run log, for `undo`. None: nothing was changed.
    pub run: Option<String>,
    json: String,
}

impl GameReport {
    fn new(name: &str, appid: Option<u64>, state: GameState, files: usize) -> GameReport {
        GameReport {
            name: name.into(),
            appid,
            state,
            files,
            copied: 0,
            pictures: 0,
            replaced: 0,
            newer_here: 0,
            newer_in_backup: 0,
            backup_date: None,
            here_date: None,
            backup_bytes: 0,
            here_bytes: 0,
            same: 0,
            skipped: 0,
            no_place: 0,
            for_windows: 0,
            settings_skipped: 0,
            logs_skipped: 0,
            failed: 0,
            todo: Vec::new(),
        }
    }

    /// Fill in what happened between two states of the totals.
    fn fill(&mut self, before: &Totals, after: &Totals, todo: &[Text]) {
        self.copied = after.copied - before.copied;
        self.pictures = after.pictures - before.pictures;
        self.replaced = after.kept_old - before.kept_old;
        self.newer_here = after.newer_here - before.newer_here;
        self.newer_in_backup = after.newer_in_backup - before.newer_in_backup;
        self.same = after.same - before.same;
        self.skipped = after.skipped - before.skipped;
        self.no_place = after.no_place - before.no_place;
        self.for_windows = after.for_windows - before.for_windows;
        self.settings_skipped = after.settings - before.settings;
        self.logs_skipped = after.logs - before.logs;
        self.failed = after.failed - before.failed;
        self.todo = todo.to_vec();
    }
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

/// Why a backup of this name (Ludusavi's "name" of a backup) can't be read; None = it can.
pub(crate) fn unusable(bname: &str) -> Option<Msg> {
    if !plain_name(bname) {
        Some(Msg::UnsafeBackupName)
    } else if bname.to_lowercase().ends_with(".zip") {
        Some(Msg::ZipBackup)
    } else {
        None
    }
}

/// The name of the backup that `backed_up_files` reads.
pub(crate) fn backup_name(m: &Mapping) -> String {
    let full = m.backups.last().and_then(|b| b.name.clone());
    full.unwrap_or_else(|| ".".into())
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

/// The Windows user's own folder in a backed-up path ("C:/Users/alex/..."); made once per game.
fn user_folder(user: &str) -> Regex {
    Regex::new(&format!(
        r"(?i)^[A-Za-z]:/Users/{}/(.*)$",
        regex::escape(user)
    ))
    .unwrap()
}

/// In the game's own folder or Steam's userdata.
fn in_steam(p: &str) -> bool {
    STEAMAPPS_COMMON.is_match(p) || STEAM_USERDATA.is_match(p)
}

/// Whether a backed-up file goes into the game's Windows folder (prefix). Files for the game's own
/// folder or Steam's userdata don't (see `target_for`); unsafe paths and files without a known place go
/// nowhere.
fn goes_in_prefix(
    win_path: &str,
    user_dir: Option<&Regex>,
    name: &str,
    installdir: &str,
    man: &Manifest,
) -> bool {
    let p = win_path.replace('\\', "/");
    !unsafe_path(&p)
        && !in_steam(&p)
        && in_prefix(&p, Path::new(""), user_dir, name, installdir, man).is_some()
}

/// A file's name in lower case.
fn base_name(win_path: &str) -> String {
    let name = win_path.rsplit(['/', '\\']).next().unwrap_or(win_path);
    name.to_lowercase()
}

/// Files Steam makes itself; never restored.
fn steams_own(win_path: &str) -> bool {
    let (base, path) = (base_name(win_path), win_path.replace('\\', "/"));
    base == STEAM_MARKER
        || (path.to_lowercase().contains("/userdata/") && STEAM_OWN_FILES.contains(&base.as_str()))
}

/// A log file by its name. Not "000003.log": such numbered ones hold the data of games made with web
/// technology (LevelDB).
fn is_log(win_path: &str) -> bool {
    let base = base_name(win_path);
    let stem = base.strip_suffix(".log");
    stem.is_some_and(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()))
}

fn is_picture(win_path: &str) -> bool {
    let base = base_name(win_path);
    let ending = base.rsplit_once('.').map_or("", |(_, e)| e);
    ["jpg", "jpeg", "png", "bmp", "webp", "tga"].contains(&ending)
}

/// How `--saves-only` treats one file.
enum SavesOnly {
    /// Tagged as settings only: left out.
    Skip,
    /// A log file: left out.
    Log,
    /// Copied, with a note when it may not be a save.
    Copy(Option<Msg>),
}

fn saves_only(
    man: &Manifest,
    name: &str,
    win_path: &str,
    installdir: &str,
    no_save_tags: bool,
) -> SavesOnly {
    let base = base_name(win_path);
    let rule = man.file_rule(name, win_path, installdir).or_else(|| {
        let p = win_path.replace('\\', "/");
        let moved = man.moved(name, &p, installdir).filter(|_| !in_steam(&p))?;
        Some((moved.pattern, moved.rule))
    });
    // some games' saves are named .log: then the rule says so
    let named = |pattern: &str, rule: &Rule| {
        pattern.to_lowercase().ends_with(".log") && rule.tags.iter().any(|t| t == "save")
    };
    if is_log(win_path) && !rule.is_some_and(|(pattern, rule)| named(pattern, rule)) {
        return SavesOnly::Log;
    }
    let is_setting = rule.is_some_and(|(_, rule)| !rule.tags.iter().any(|t| t == "save"));
    if is_setting && PROGRESS_FILES.contains(&base.as_str()) {
        SavesOnly::Copy(Some(Msg::KindUnlocks))
    } else if is_setting && no_save_tags {
        SavesOnly::Copy(Some(Msg::KindPossibleSave))
    } else if is_setting {
        SavesOnly::Skip
    } else if rule.is_none() {
        SavesOnly::Copy(Some(Msg::KindUnknown))
    } else {
        SavesOnly::Copy(None)
    }
}

/// Where a backed-up file goes and which rule says so, or why it can't go anywhere.
type Place = std::result::Result<(PathBuf, Msg), Msg>;

/// Linux destination for one backed-up Windows file and which rule gave it, or why there is none.
fn target_for(
    win_path: &str,
    prefix: Option<&Path>,
    game: &Game,
    steam_root: &Path,
    user_dir: Option<&Regex>,
    name: &str,
    man: &Manifest,
) -> Place {
    let p = win_path.replace('\\', "/");
    if unsafe_path(&p) {
        return Err(Msg::UnsafePath);
    }
    if let Some(m) = STEAMAPPS_COMMON.captures(&p) {
        if m[1].to_lowercase() != game.installdir.to_lowercase() {
            return Err(Msg::InstallFolderDiffers);
        }
        return Ok((
            game.lib
                .join("steamapps/common")
                .join(&game.installdir)
                .join(&m[2]),
            Msg::PlaceGameFolder,
        ));
    }
    if let Some(m) = STEAM_USERDATA.captures(&p) {
        return Ok((steam_root.join("userdata").join(&m[1]), Msg::PlaceUserdata));
    }
    let known = in_prefix(
        &p,
        prefix.unwrap_or(Path::new("")),
        user_dir,
        name,
        &game.installdir,
        man,
    );
    match (known, prefix) {
        (Some(place), Some(_)) => Ok(place),
        (Some(_), None) => Err(Msg::NoPrefixYet),
        (None, _) => Err(Msg::NotOnC),
    }
}

/// Where a file belongs in the game's prefix, and which rule says so.
fn in_prefix(
    p: &str,
    prefix: &Path,
    user_dir: Option<&Regex>,
    name: &str,
    installdir: &str,
    man: &Manifest,
) -> Option<(PathBuf, Msg)> {
    if let Some(place) = man.target(name, p, prefix, installdir) {
        return Some(place);
    }
    if let Some(m) = user_dir.and_then(|re| re.captures(p)) {
        let mut rest = m[1].to_string();
        let base = prefix.join("drive_c/users/steamuser");
        if rest.starts_with("Documents/")
            && !base.join("Documents").is_dir()
            && base.join("My Documents").is_dir()
        {
            rest = format!("My Documents/{}", &rest["Documents/".len()..]);
        }
        return Some((base.join(rest), Msg::PlaceUserFolder));
    }
    if let Some(m) = DRIVE_C.captures(p) {
        return Some((prefix.join("drive_c").join(&m[1]), Msg::PlaceC));
    }
    let moved = man.moved(name, p, installdir)?;
    let rule = moved.ph.into();
    Some((prefix.join(moved.place), Msg::PlaceMoved { rule }))
}

/// Path with each missing component replaced by an existing entry that differs only in
/// upper/lower case (if exactly one exists). Components that exist as written are kept.
pub fn ci_path(path: &Path) -> PathBuf {
    // there as written: nothing to look up (most files, and one check instead of one per folder)
    if !path.is_absolute() || path.symlink_metadata().is_ok() {
        return path.to_path_buf();
    }
    let parts: Vec<_> = path
        .components()
        .skip(1)
        .map(|c| c.as_os_str().to_owned())
        .collect();
    // The folders down to the deepest one that is there as written stay as they are; the search
    // starts below it.
    let mut start = parts.len() - 1;
    while start > 0
        && Path::new("/")
            .join(parts[..start].iter().collect::<PathBuf>())
            .symlink_metadata()
            .is_err()
    {
        start -= 1;
    }
    let mut cur = Path::new("/").join(parts[..start].iter().collect::<PathBuf>());
    for (i, part) in parts.iter().enumerate().skip(start) {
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
    todo: &[Text],
    regs: &[(String, u64, PathBuf)],
) -> String {
    let todo: Vec<String> = todo.iter().map(|t| json_str(&t.to_string())).collect();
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
        "{{\"version\":1,\"applied\":{apply},\"interrupted\":{interrupted},\"copied\":{},\"identical\":{},\"old_kept\":{},\"skipped\":{},\"settings_skipped\":{},\"logs_skipped\":{},\"steam_records\":{},\"failed\":{},\"todo\":[{}],\"registry\":[{}]}}",
        t.copied,
        t.same,
        t.kept_old,
        t.skipped,
        t.settings,
        t.logs,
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
        let report = crate::report::with_reporter(|_| {}, || run_report(o))?;
        println!("{}", report.json);
        return Ok(report.exit_code);
    }
    Ok(run_report(o)?.exit_code)
}

/// Like `run`, with the result as data. Messages are sent as usual.
pub fn run_report(o: Options) -> Result<Report> {
    let log = runlog::start(match o.source {
        Source::Backup(_) => "restore",
        Source::Drive(_) => "restore-drive",
    });
    let result = run_logged(o);
    log.finish(result.as_ref().map_or(1, |r| r.exit_code));
    result
}

fn run_logged(o: Options) -> Result<Report> {
    let from = match &o.source {
        // absolute, so that upper/lower case can be matched (see ci_path)
        Source::Backup(p) => std::path::absolute(p).unwrap_or_else(|_| p.clone()),
        Source::Drive(d) => std::path::absolute(&d.root).unwrap_or_else(|_| d.root.clone()),
    };
    let drive = match &o.source {
        Source::Backup(_) => None,
        Source::Drive(d) => Some(d),
    };
    if !from.is_dir() {
        let folder = from.as_path().into();
        bail!(if drive.is_some() {
            Msg::DriveFolderNotFound { folder }
        } else {
            Msg::BackupFolderNotFound { folder }
        });
    }
    let drive_user = drive.map(windrive::user).transpose()?;
    if o.apply && util::steam_running() {
        bail!(Msg::SteamRunningMaySync);
    }
    if o.apply && util::wineserver_running() {
        bail!(Msg::WineserverRunning);
    }
    let steam = Steam::locate()?;
    let man_path = Manifest::locate(o.manifest.as_deref())?;
    let sp = ui::spinner(Msg::BusyReadingManifest);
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
            Msg::LabelWindowsDrive
        } else {
            Msg::LabelBackup
        },
        util::tilde(&from),
    );
    if let Some(u) = &drive_user {
        ui::kv(Msg::LabelWindowsUser, u);
    }
    let seconds = format!("{:.1}", t0.elapsed().as_secs_f64());
    let games = man.len() as u64;
    ui::kv(
        Msg::LabelManifest,
        Text::list(
            Join::Parts,
            vec![
                util::tilde(&man.path).into(),
                Text::from(Msg::GamesAndSeconds { games, seconds }).tone(Tone::Faint),
            ],
        ),
    );
    ui::kv(
        Msg::LabelLibraries,
        steam
            .libs
            .iter()
            .map(|l| util::tilde(l))
            .collect::<Vec<_>>()
            .join(", "),
    );
    ui::kv(
        Msg::LabelMode,
        if o.apply {
            Text::from(Msg::ModeApplyFiles).tone(Tone::Good)
        } else {
            ui::dry_run()
        },
    );
    let mut opts: Vec<Text> = Vec::new();
    if o.saves_only {
        opts.push(Msg::OptionSavesOnly.into());
    }
    if o.create_prefix {
        opts.push(match &o.proton {
            Some(p) => Msg::OptionCreatePrefixesWith {
                proton: p.as_path().into(),
            }
            .into(),
            None => Msg::OptionCreatePrefixes.into(),
        });
    }
    if !opts.is_empty() {
        ui::kv(Msg::LabelOptions, Text::list(Join::Dots, opts));
    }

    let linux_games = steam.linux_games();
    let only: BTreeSet<String> = o.only.iter().map(|s| s.to_lowercase()).collect();
    let mut seen = BTreeSet::new();
    let mut totals = Totals::default();
    let mut todo: Vec<Text> = Vec::new();
    let mut regs: Vec<(String, u64, PathBuf)> = Vec::new();
    // One entry per game; the numbers are filled in when the next game starts.
    let mut games: Vec<GameReport> = Vec::new();
    let mut mark = (Totals::default(), 0);

    if drive.is_some() && util::read_only(&from) == Some(false) {
        ui::gap();
        ui::warn(Msg::DriveWritable);
    }
    let entries: Vec<(String, Option<Mapping>)> = match drive {
        Some(d) => {
            let sp = ui::spinner(Msg::BusyLookingForSaves);
            let found = windrive::find(&man, &steam, d, &only);
            sp.finish_and_clear();
            found?
                .into_iter()
                .map(|(name, files)| (name.clone(), Some(Mapping::of_drive(name, files))))
                .collect()
        }
        None => {
            let mut names: Vec<String> = fs::read_dir(&from)
                .with_context(|| Msg::Reading {
                    file: from.as_path().into(),
                })?
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names.into_iter().map(|n| (n, None)).collect()
        }
    };
    if drive.is_some() && entries.is_empty() {
        ui::gap();
        ui::info(Msg::NoSavesOnDrive);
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
                        if let Some(g) = games.last_mut() {
                            g.fill(&mark.0, &totals, &todo[mark.1..]);
                        }
                        mark = (totals, todo.len());
                        games.push(GameReport::new(&entry, None, GameState::Unusable, 0));
                        ui::section(&entry, "");
                        ui::fail(Msg::CannotReadMapping {
                            error: e.to_string(),
                        });
                        totals.failed += 1;
                        todo.push(Msg::TodoMappingUnreadable { game: entry }.into());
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
        let user_dir = windows_user(&files).as_deref().map(user_folder);
        if let Some(g) = games.last_mut() {
            g.fill(&mark.0, &totals, &todo[mark.1..]);
        }
        mark = (totals, todo.len());
        let no_save_tags = o.saves_only && man.has_files(&name) && !man.has_save_tags(&name);
        let linux = game.is_some() && appid.is_some_and(|a| linux_games.contains(&a));
        // Without a Windows folder, a game needs one only if a file it copies goes there.
        let needs_prefix = prefix.is_none()
            && !linux
            && game.is_some_and(|g| {
                files.iter().any(|wp| {
                    goes_in_prefix(wp, user_dir.as_ref(), &name, &g.installdir, &man)
                        && !steams_own(wp)
                        && !(o.saves_only
                            && matches!(
                                saves_only(&man, &name, wp, &g.installdir, no_save_tags),
                                SavesOnly::Skip | SavesOnly::Log
                            ))
                })
            });
        let game_state = match (appid, game, &prefix) {
            (None, _, _) => GameState::NoAppId,
            (Some(_), None, _) => GameState::NotInstalled,
            (_, _, Some(_)) => GameState::Ready,
            _ if needs_prefix => GameState::NoPrefix,
            _ => GameState::Ready,
        };
        games.push(GameReport::new(&name, appid, game_state, files.len()));
        let here = games.len() - 1;
        let state = match (appid, game, &prefix) {
            (None, _, _) => Text::from(Msg::StateNoAppId).tone(Tone::Caution),
            (Some(_), None, _) => Text::from(Msg::StateNotInstalled).tone(Tone::Caution),
            _ if linux => Text::from(Msg::StateLinuxVersion).tone(Tone::Good),
            (_, _, Some(_)) => Text::from(Msg::StatePrefixOk).tone(Tone::Good),
            _ if needs_prefix => Text::from(Msg::StateNoPrefix).tone(Tone::Caution),
            _ => Text::from(Msg::StateNoPrefixNeeded).tone(Tone::Good),
        };
        ui::section(
            &name,
            Text::list(
                Join::Dots,
                vec![
                    appid.map(|a| a.to_string()).unwrap_or("?".into()).into(),
                    match files.len() {
                        1 => Msg::OneFile.into(),
                        n => Msg::Files { files: n as u64 }.into(),
                    },
                    state,
                ],
            ),
        );
        if full.children.as_ref().is_some_and(|c| !c.is_empty()) {
            ui::warn(Msg::DifferentialBackups);
            todo.push(Msg::TodoDifferential { game: name.clone() }.into());
        }
        if let Some(why) = unusable(&bname) {
            ui::fail(why);
            totals.failed += 1;
            totals.skipped += files.len();
            games[here].state = GameState::Unusable;
            todo.push(Msg::TodoBackupUnusable { game: name }.into());
            continue;
        }
        let (Some(appid), Some(game)) = (appid, game) else {
            totals.skipped += files.len();
            todo.push(if appid.is_none() {
                Msg::TodoNoAppId { game: name }.into()
            } else {
                Msg::TodoNotInstalled { game: name }.into()
            });
            continue;
        };

        let mut cant_create: Option<Msg> = None;
        if needs_prefix && o.create_prefix {
            match steam.proton_for(appid, o.proton.as_deref()) {
                Err(why) => {
                    ui::warn(Text::list(
                        Join::Causes,
                        vec![Msg::CannotCreatePrefix.into(), why.clone().into()],
                    ));
                    cant_create = Some(why);
                }
                Ok((dir, how)) if !o.apply => {
                    let proton = dir.as_path().into();
                    ui::step(Text::list(
                        Join::Parts,
                        vec![
                            Msg::WouldCreatePrefix { proton }.into(),
                            Text::from(how).tone(Tone::Faint),
                        ],
                    ));
                    games[here].state = GameState::Prepare;
                    prefix = steam.compat_dir(appid).map(|c| c.join("pfx"));
                }
                Ok((dir, how)) => {
                    let proton = dir.as_path().into();
                    ui::step(Text::list(
                        Join::Parts,
                        vec![
                            Msg::CreatingPrefix { proton }.into(),
                            Text::from(how).tone(Tone::Faint),
                        ],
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
                        ui::fail(Msg::PrefixNotCreated {
                            code: rc.to_string(),
                        });
                        totals.skipped += files.len();
                        totals.failed += 1;
                        games[here].state = GameState::Unusable;
                        todo.push(Msg::TodoPrefixFailed { game: name }.into());
                        continue 'games;
                    }
                    games[here].state = GameState::Prepare;
                }
            }
        }
        if no_save_tags {
            ui::info(Msg::NoSaveTags);
        }

        let mut missing_prefix = false;
        let key = |dst: &Path| dst.to_string_lossy().to_lowercase(); // Windows ignores case
        // Where each file is in the backup (None: unsafe path) and where it goes: worked out once, it is
        // the slow part (a folder lookup that ignores upper/lower case).
        let places: Vec<(Option<PathBuf>, Place)> = files
            .iter()
            .map(|wp| {
                let src = source_of(&gdir, &bname, &drives, wp)
                    .map(|src| if src.is_file() { src } else { ci_path(&src) });
                // the Linux version doesn't use the prefix
                let user = user_dir.as_ref();
                if linux && goes_in_prefix(wp, user, &name, &game.installdir, &man) {
                    return (src, Err(Msg::ForWindowsVersion));
                }
                let target =
                    target_for(wp, prefix.as_deref(), game, &steam.root, user, &name, &man)
                        .map(|(dst, rule)| (ci_path(&dst), rule));
                (src, target)
            })
            .collect();
        // Where this game's files go, and from where. Normally one file per place.
        let mut sources: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for (src, target) in &places {
            if let (Some(src), Ok((dst, _))) = (src, target) {
                let from = sources.entry(key(dst)).or_default();
                if src.is_file() && !from.contains(src) {
                    from.push(src.clone());
                }
            }
        }
        let mut taken: HashSet<String> = HashSet::new();
        let mut clashing = false;
        let (no_place_before, for_windows_before) = (totals.no_place, totals.for_windows);
        let same_before = totals.same;
        for (wp, (src, target)) in files.iter().zip(places) {
            if util::interrupted() {
                break 'games;
            }
            if steams_own(wp) {
                totals.steam_own += 1;
                ui::skip(Text::list(
                    Join::Wide,
                    vec![
                        wp.into(),
                        Text::from(Msg::SteamsOwnRecord).tone(Tone::Faint),
                    ],
                ));
                continue;
            }
            let kind = if o.saves_only {
                match saves_only(&man, &name, wp, &game.installdir, no_save_tags) {
                    SavesOnly::Copy(kind) => kind,
                    left_out => {
                        let why = if matches!(left_out, SavesOnly::Log) {
                            totals.logs += 1;
                            Msg::LogFile
                        } else {
                            totals.settings += 1;
                            Msg::SettingsFile
                        };
                        ui::skip(Text::list(
                            Join::Wide,
                            vec![wp.into(), Text::from(why).tone(Tone::Faint)],
                        ));
                        continue;
                    }
                }
            } else {
                None
            };
            let Some(src) = src else {
                totals.skipped += 1;
                totals.failed += 1;
                ui::fail(Text::list(
                    Join::Wide,
                    vec![wp.into(), Msg::UnsafePath.into()],
                ));
                continue;
            };
            let (dst, rule) = match target {
                Ok(place) => place,
                Err(why) => {
                    totals.skipped += 1;
                    match why {
                        Msg::NoPrefixYet => missing_prefix = true,
                        Msg::NotOnC | Msg::InstallFolderDiffers => totals.no_place += 1,
                        Msg::ForWindowsVersion => totals.for_windows += 1,
                        _ => {}
                    }
                    ui::skip(Text::list(
                        Join::Wide,
                        vec![wp.into(), Text::from(why).tone(Tone::Faint)],
                    ));
                    continue;
                }
            };
            if !src.is_file() {
                totals.skipped += 1;
                totals.failed += 1;
                ui::fail(Msg::MissingInBackup {
                    file: src.as_path().into(),
                });
                continue;
            }
            // Which of several different files is the right one can't be known from here.
            let others = sources.get(&key(&dst)).map_or(&[][..], Vec::as_slice);
            if others
                .iter()
                .any(|o| *o != src && !util::same_file(o, &src))
            {
                totals.skipped += 1;
                clashing = true;
                ui::skip(Text::list(
                    Join::Wide,
                    vec![wp.into(), Text::from(Msg::SamePlaceTaken).tone(Tone::Faint)],
                ));
                continue;
            }
            if !taken.insert(key(&dst)) {
                totals.same += 1; // the same contents twice in the backup
                continue;
            }
            if dst.is_file() && util::same_contents_quick(&src, &dst) {
                totals.same += 1;
                if o.verbose {
                    ui::same(wp);
                }
                continue;
            }
            let exists = dst.symlink_metadata().is_ok();
            let date = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
            let dates = (date(&src), date(&dst));
            // before the copy replaces it
            let size = |p: &Path| fs::metadata(p).map_or(0, |m| m.len());
            let sizes = (size(&src), size(&dst));
            let label = if exists { "replace" } else { "copy" };
            let copied = match o.apply {
                true => apply_copy(&src, &dst),
                false => Ok(None),
            };
            if let Err(e) = &copied {
                let what = Msg::CopyFileTo {
                    file: wp.clone(),
                    place: dst.as_path().into(),
                };
                ui::fail(Text::list(Join::Causes, vec![what.into(), e.into()]));
                totals.skipped += 1;
                totals.failed += 1;
                continue;
            }
            if o.apply {
                runlog::record(Change::SaveCopied {
                    game: name.clone(),
                    appid,
                    sha1: crate::cloud::sha1(&dst).ok(),
                    file: dst.clone(),
                    kept: copied.ok().flatten(),
                });
            }
            let mut line: Vec<Text> = vec![wp.into()];
            line.extend(kind.map(|k| Text::from(k).tone(Tone::Caution)));
            ui::copy(label, Text::list(Join::Wide, line));
            let place = short_dst(&dst, prefix.as_deref(), game, &steam.root, o.verbose);
            let mut line: Vec<Text> = vec![format!("→ {place}").into(), rule.into()];
            if exists {
                line.push(Msg::OldFileKept.into());
            }
            ui::detail(Text::list(Join::Wide, line));
            totals.copied += 1;
            totals.pictures += usize::from(is_picture(wp));
            if exists {
                totals.kept_old += 1;
                if let Some(g) = games.last_mut() {
                    g.backup_bytes += sizes.0;
                    g.here_bytes += sizes.1;
                    g.backup_date = g.backup_date.max(dates.0);
                    g.here_date = g.here_date.max(dates.1);
                }
                match dates {
                    (Some(backup), Some(here)) if here > backup => totals.newer_here += 1,
                    (Some(backup), Some(here)) if here < backup => totals.newer_in_backup += 1,
                    _ => {}
                }
            }
        }
        let same_here = totals.same - same_before;
        if same_here > 0 && !o.verbose {
            ui::same(match same_here {
                1 => Msg::OneIdentical,
                n => Msg::Identical { files: n as u64 },
            });
        }
        if clashing {
            todo.push(Msg::TodoSamePlace { game: name.clone() }.into());
        }
        let no_place = totals.no_place - no_place_before;
        if no_place > 0 {
            let (game, files) = (name.clone(), no_place as u64);
            todo.push(Msg::TodoNoPlace { game, files }.into());
        }
        let for_windows = totals.for_windows - for_windows_before;
        if for_windows > 0 {
            let (game, files) = (name.clone(), for_windows as u64);
            todo.push(Msg::TodoLinuxVersion { game, files }.into());
        }
        if missing_prefix {
            let game = name.clone();
            todo.push(match cant_create {
                Some(why) => Text::list(
                    Join::Dash,
                    vec![Msg::TodoPrefixNotCreated { game }.into(), why.into()],
                ),
                None => Msg::TodoStartOnce { game }.into(),
            });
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

    if let Some(g) = games.last_mut() {
        g.fill(&mark.0, &totals, &todo[mark.1..]);
    }
    for o in only.difference(&seen) {
        ui::gap();
        let game = o.clone();
        ui::warn(if drive.is_some() {
            Msg::NoSavesOnDriveFor { game }
        } else {
            Msg::NotInBackup { game }
        });
    }

    ui::gap();
    ui::rule();
    let mut t = ui::table();
    t.set_header(vec![
        if o.apply {
            Msg::ColumnCopied
        } else {
            Msg::ColumnWouldCopy
        },
        Msg::ColumnIdentical,
        Msg::ColumnOldKept,
        Msg::ColumnSkipped,
        Msg::ColumnSettingsSkipped,
        Msg::ColumnSteamRecords,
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
        (totals.settings + totals.logs).into(),
        totals.steam_own.into(),
    ]);
    ui::print_table(&t);
    if util::interrupted() {
        ui::warn(Msg::RestoreInterrupted);
    }
    if !todo.is_empty() {
        ui::heading(Msg::HeadingToDo);
        for t in &todo {
            ui::bullet(t.clone().tone(Tone::Caution));
        }
    }
    if !regs.is_empty() {
        ui::heading(Msg::HeadingRegistry);
        ui::line(Text::from(Msg::RegistryHowTo).tone(Tone::Faint));
        let mut used: HashSet<u64> = HashSet::new();
        for (name, appid, rp) in &regs {
            if rp.extension().is_some_and(|e| e == "yaml") {
                let msg = Msg::RegistryOldFormat {
                    game: name.clone(),
                    file: rp.as_path().into(),
                };
                ui::bullet(Text::from(msg).tone(Tone::Caution));
            } else {
                let dir = util::state_dir()?.join("registry");
                let safe = dir.join(if used.insert(*appid) {
                    format!("{appid}.reg")
                } else {
                    let name: String = name
                        .chars()
                        .map(|c| if c.is_alphanumeric() { c } else { '_' })
                        .collect();
                    format!("{appid}-{name}.reg")
                });
                if o.apply
                    && let Err(e) = put_registry(rp, &safe)
                {
                    ui::fail(Msg::CouldNotWriteFor {
                        game: name.clone(),
                        file: safe.as_path().into(),
                        error: e.to_string(),
                    });
                    totals.failed += 1;
                    continue;
                }
                let mut line: Vec<Text> = vec![name.into()];
                if !o.apply {
                    line.push(Msg::RegistryPutThereByApply.into());
                }
                ui::bullet(Text::list(Join::Wide, line));
                ui::command(regedit_command(&safe, *appid));
            }
        }
    }
    if o.apply && totals.copied > 0 {
        ui::heading(Msg::HeadingBeforeDelete);
        ui::line(if drive.is_some() {
            Msg::KeepDrive
        } else {
            Msg::KeepBackup
        });
        ui::line(Msg::CloudLocalHint);
    }
    if !o.apply && totals.copied > 0 {
        let option = "--apply".to_string();
        ui::next(Text::from(Msg::AddToCopy { option }).mark("option", Tone::Strong));
    }
    ui::gap();
    let json = json_summary(o.apply, util::interrupted(), &totals, &todo, &regs);
    let interrupted = util::interrupted();
    let exit_code = if interrupted {
        130
    } else {
        i32::from(totals.failed > 0)
    };
    Ok(Report {
        exit_code,
        applied: o.apply,
        interrupted,
        games,
        run: runlog::current_id(),
        json,
    })
}

/// Copy an exported registry file into Nisse's own folder, with normal permissions (the backup may be
/// read-only). Another one that is there already is kept.
fn put_registry(src: &Path, dst: &Path) -> std::io::Result<()> {
    if util::same_file(src, dst) {
        return Ok(());
    }
    if let Some(dir) = dst.parent() {
        fs::create_dir_all(dir)?;
    }
    let text = fs::read(src)?;
    if dst.symlink_metadata().is_ok() {
        let kept = util::with_suffix(dst, &format!(".before-{}", util::stamp()));
        util::rename(dst, &util::unique(kept))?;
    }
    fs::write(dst, text)
}

/// `wine regedit` through protontricks. Its -c text is run by a shell, so the path is quoted again
/// inside it.
fn regedit_command(reg: &Path, appid: u64) -> String {
    let inner = format!("wine regedit {}", util::shq(reg));
    format!("protontricks -c {} {appid}", util::shq(Path::new(&inner)))
}

/// Copy one file into place. The copy is made and checked under a temporary name first, so a full
/// disk or an error never leaves the game with half a save or none. An existing file is kept; Some =
/// where.
fn apply_copy(src: &Path, dst: &Path) -> Result<Option<PathBuf>> {
    if dst.is_dir() {
        bail!(Msg::FolderWithThisName);
    }
    let parent = dst.parent().context(Msg::NoParentFolder)?;
    fs::create_dir_all(parent).with_context(|| Msg::Creating {
        file: parent.into(),
    })?;
    let part = util::unique(util::with_suffix_short(
        dst,
        &format!(".nisse-part-{}", std::process::id()),
    ));
    let copied = copy_checked(src, &part).and_then(|()| swap_in(&part, dst));
    if copied.is_err() {
        // only the unfinished copy made above
        let _ = fs::remove_file(&part);
    } else {
        util::sync_dir(parent); // the new names, too
    }
    copied
}

fn copy_checked(src: &Path, part: &Path) -> Result<()> {
    util::copy_keep_time(src, part).context(Msg::BusyCopying)?;
    if !util::same_file(src, part) {
        bail!(Msg::CopyDiffersFromBackup);
    }
    // A read-only backup must not give a save that the game can't write.
    use std::os::unix::fs::PermissionsExt;
    let mut perm = fs::metadata(part)?.permissions();
    if perm.mode() & 0o600 != 0o600 {
        perm.set_mode(perm.mode() | 0o600);
        fs::set_permissions(part, perm)?;
    }
    // on the drive before it takes the save's place: a power cut must not leave an empty save there
    fs::File::open(part)
        .and_then(|f| f.sync_all())
        .context(Msg::BusyCopying)?;
    Ok(())
}

/// Put `part` in place of `dst`; what was there is kept as .before-ludusavi.
fn swap_in(part: &Path, dst: &Path) -> Result<Option<PathBuf>> {
    if dst.symlink_metadata().is_err() {
        util::rename(part, dst)?;
        return Ok(None);
    }
    let mut keep = util::with_suffix_short(dst, ".before-ludusavi");
    let mut n = 1;
    while keep.symlink_metadata().is_ok() {
        n += 1;
        keep = util::with_suffix_short(dst, &format!(".before-ludusavi-{n}"));
    }
    util::rename(dst, &keep).context(Msg::KeepingOldFile)?;
    if let Err(e) = util::rename(part, dst) {
        if let Err(back) = util::rename(&keep, dst) {
            bail!(Msg::OldFileNow {
                error: e.to_string(),
                place: keep.as_path().into(),
                problem: back.to_string(),
            });
        }
        bail!(Msg::OldFilePutBack {
            error: e.to_string(),
        });
    }
    Ok(Some(keep))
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
    fn ci_path_starts_below_the_deepest_folder_there() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("a/Saves")).unwrap();
        fs::write(d.path().join("a/Saves/s.sav"), "x").unwrap();
        // there as written
        let p = d.path().join("a/Saves/s.sav");
        assert_eq!(ci_path(&p), p);
        // other case deep down, then folders that aren't there at all
        let p = ci_path(&d.path().join("a/saves/S.SAV"));
        assert_eq!(p, d.path().join("a/Saves/s.sav"));
        let p = ci_path(&d.path().join("a/SAVES/new/x.sav"));
        assert_eq!(p, d.path().join("a/Saves/new/x.sav"));
        let p = ci_path(&d.path().join("b/c/d"));
        assert_eq!(p, d.path().join("b/c/d"));
        assert_eq!(ci_path(Path::new("rel/x")), Path::new("rel/x"));
        assert_eq!(ci_path(Path::new("/")), Path::new("/"));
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
            size: 0,
        }
    }

    fn man() -> Manifest {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("m.yaml");
        fs::write(
            &p,
            r#""Foo": {files: {"<winAppData>/Foo": {tags: [save]}, "<winAppData>/Studio/Foo/opt.ini": {tags: [config]}}, steam: {id: 1}}"#,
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
            Some(&user_folder("alex")),
            "Foo",
            &man(),
        )
        .ok()
        .map(|(p, _)| p)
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
        // its folder was moved to another drive
        assert_eq!(
            t(r"E:\Moved\Foo\s.sav"),
            some("/pfx/drive_c/users/steamuser/AppData/Roaming/Foo/s.sav")
        );
    }

    #[test]
    fn files_without_a_place_dont_ask_for_a_windows_folder() {
        let why = |p: &str| {
            let user = user_folder("alex");
            let steam = Path::new("/steam");
            target_for(p, None, &game(), steam, Some(&user), "Foo", &man()).unwrap_err()
        };
        assert_eq!(why("E:/x"), Msg::NotOnC);
        assert_eq!(why("E:/Moved/Foo/s.sav"), Msg::NoPrefixYet);
        assert_eq!(why("C:/x"), Msg::NoPrefixYet);
    }

    #[test]
    fn settings_in_a_moved_folder_are_settings() {
        let skipped =
            |p: &str| matches!(saves_only(&man(), "Foo", p, "Foo", false), SavesOnly::Skip);
        assert!(skipped("E:/Moved/Foo/opt.ini"));
        assert!(!skipped("E:/Moved/Foo/s.sav"));
        // Steam's folders have their own rules
        assert!(!skipped("E:/Steam/userdata/1/2/remote/Foo/opt.ini"));
    }

    #[test]
    fn files_that_are_no_saves() {
        assert!(steams_own(r"C:\Users\alex\AppData\Foo\steam_autocloud.vdf"));
        assert!(steams_own("L:/Steam/userdata/1/2/remotecache.vdf"));
        assert!(!steams_own("C:/Foo/remotecache.vdf"));
        assert!(is_log("C:/a/Foo.LOG") && is_log("C:/a/.log") && is_log("C:/a/log2.log"));
        // LevelDB's data, and names that only look like one
        assert!(!is_log("C:/a/leveldb/000003.log"));
        assert!(!is_log("C:/a.log/s.sav") && !is_log("C:/a/log"));
        assert!(is_picture("C:/a/save_1.JPG") && !is_picture("C:/a/jpg"));

        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("m.yaml");
        fs::write(
            &p,
            r#""Foo": {files: {"<winAppData>/Foo": {tags: [save]}, "<winAppData>/Studio/Foo/Slots/*.log": {tags: [save]}, "<base>/logs/*.LOG": {tags: [save]}, "<base>/debug.log": {tags: [config]}}}"#,
        )
        .unwrap();
        let man = Manifest::load(&p).unwrap();
        let log = |p: &str| matches!(saves_only(&man, "Foo", p, "Foo", false), SavesOnly::Log);
        assert!(log("C:/Users/alex/AppData/Roaming/Foo/Player.log"));
        assert!(log("C:/Users/alex/Documents/Foo/Foo.log"), "no rule at all");
        assert!(log("D:/Steam/steamapps/common/Foo/debug.log"));
        assert!(!log("C:/Users/alex/AppData/Roaming/Foo/000003.log"));
        assert!(
            !log("D:/Steam/steamapps/common/Foo/logs/slot.log"),
            "the rule names it as a save"
        );
        assert!(!log("T:/Data/Foo/Slots/slot.log"), "also in a moved folder");
        assert!(log("T:/Data/Foo/Other/slot.log"));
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
    fn only_files_for_the_windows_folder_need_one() {
        let user = user_folder("alex");
        let goes_in_prefix = |p: &str| super::goes_in_prefix(p, Some(&user), "Foo", "Foo", &man());
        assert!(goes_in_prefix(
            "C:/Users/alex/AppData/Local/Foo/Saved/SaveGames/a.sav"
        ));
        assert!(goes_in_prefix(
            r"C:\Users\alex\Documents\My Games\Foo\a.sav"
        ));
        // Steam's userdata (cloud saves) and the game's own folder are outside it
        assert!(!goes_in_prefix(
            "L:/Steam/userdata/123456789/8930/remote/cloudsave 1.civ5save"
        ));
        assert!(!goes_in_prefix(
            "D:/SteamLibrary/steamapps/common/Foo/save.dat"
        ));
        assert!(goes_in_prefix("E:/Moved/Foo/a.sav"));
        // goes nowhere at all
        assert!(!goes_in_prefix("C:/Users/alex/../../x"));
        assert!(!goes_in_prefix("E:/Other/a.sav"));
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
            r#"{"version":1,"applied":true,"interrupted":false,"copied":2,"identical":0,"old_kept":0,"skipped":0,"settings_skipped":0,"logs_skipped":0,"steam_records":0,"failed":0,"todo":["x"],"registry":[{"game":"A","appid":1,"file":"/r.reg"}]}"#
        );
    }

    #[test]
    fn registry_files_from_a_read_only_backup() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let (src, dst) = (d.path().join("registry.reg"), d.path().join("r/1.reg"));
        fs::write(&src, "one").unwrap();
        fs::set_permissions(&src, fs::Permissions::from_mode(0o444)).unwrap();
        put_registry(&src, &dst).unwrap();
        put_registry(&src, &dst).unwrap(); // the same again: nothing to keep
        assert_eq!(fs::read_dir(d.path().join("r")).unwrap().count(), 1);
        let other = d.path().join("other.reg");
        fs::write(&other, "two").unwrap();
        put_registry(&other, &dst).unwrap();
        assert_eq!(fs::read_to_string(&dst).unwrap(), "two");
        assert_eq!(fs::read_dir(d.path().join("r")).unwrap().count(), 2);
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
