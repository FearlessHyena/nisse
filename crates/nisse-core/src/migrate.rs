//! `migrate`: copy installed games from a mounted Windows drive into a Steam library here.
//! The Windows drive is only read. (Port of the steam-copy script, with every byte compared.)
//!
//! A game is copied into `common/<folder>.nisse-copying`, compared with the original, renamed to
//! `common/<folder>`, and only then gets its appmanifest, so Steam never sees half a game.
//! Nothing that exists is overwritten. After a stop, running it again continues.

use crate::appinfo::AppInfo;
use crate::msg::{Bytes, Msg};
use crate::report::{Join, Text, Tone};
use crate::restore::ci_path;
use crate::runlog::{self, Change};
use crate::steam::{Steam, Vdf, tool_label, vdf_load};
use crate::{ui, util};
use anyhow::{Context, Result, bail};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub struct Options {
    /// Where the Windows drive is mounted, or a Steam library on it.
    pub drive: PathBuf,
    /// Games to copy; empty and not `all` = only list what is there.
    pub appids: Vec<u64>,
    pub all: bool,
    /// Library to copy to; None = the only one there is.
    pub to: Option<PathBuf>,
    pub apply: bool,
    /// Games to run as their Linux version (Steam downloads it). Every other game that has one gets
    /// Proton chosen in Steam, so it keeps running the copied Windows version.
    pub linux_version: Vec<u64>,
}

/// Free space to leave on the target drive.
const SPARE: u64 = 1 << 30;
const UNFINISHED: &str = ".nisse-copying";
const PART: &str = ".nisse-part";

/// The temporary name of a file while it is copied; shortened if the name is very long.
fn part_of(p: &Path) -> PathBuf {
    util::with_suffix_short(p, PART)
}
/// Steam's "fully installed".
const INSTALLED: &str = "4";
/// Folders of Windows that hold no Steam library.
const SKIP: &[&str] = &[
    "windows",
    "users",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "recovery",
];

#[derive(Debug, Clone)]
struct WinGame {
    id: u64,
    name: String,
    installdir: String,
    manifest: PathBuf,
    /// The game folder; None if it isn't there.
    folder: Option<PathBuf>,
    state: String,
    size: u64,
    /// When Windows Steam last started it (seconds since 1970); 0 if never or unknown.
    last_played: u64,
}

#[derive(Debug, PartialEq)]
enum State {
    New,
    Unfinished,
    /// The folder is here, but Steam has no manifest for it.
    NoManifest,
    OnLinux,
    NoFolder,
}

/// A game on the Windows drive, seen from the library it could be copied to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveGame {
    pub appid: u64,
    pub name: String,
    /// What Windows Steam says it takes.
    pub size: u64,
    pub state: DriveState,
    /// Windows Steam had not finished installing or updating it.
    pub update_pending: bool,
    /// When Windows Steam last started it (seconds since 1970); 0 if never or unknown.
    pub last_played: u64,
    /// Steam's cover picture of it: Windows Steam's on the drive, else Linux Steam's.
    pub cover: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DriveState {
    CanCopy,
    /// A copy was stopped; copying continues it.
    Unfinished,
    /// The folder is here already, but not in Steam; it would be compared and added.
    FolderHere,
    OnLinux,
    /// Windows Steam lists it, but its folder isn't there.
    FolderMissing,
}

#[derive(Debug, Clone)]
pub struct DriveList {
    pub games: Vec<DriveGame>,
    /// Mounted writable. Nisse only reads it all the same.
    pub writable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum GameOutcome {
    WouldCopy,
    WouldContinue,
    /// The folder is or will be there; only compared and added to Steam.
    WouldAdd,
    Copied,
    AlreadyOnLinux,
    Failed,
    /// The run was stopped before or during this game.
    Stopped,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GameResult {
    pub appid: u64,
    pub name: String,
    pub outcome: GameOutcome,
    pub files: u64,
    pub bytes: u64,
    pub update_pending: bool,
    /// Why it failed.
    pub problem: Option<Text>,
    /// How Steam will run a game that has a Linux version; None: it has none (Steam's default
    /// Proton runs it), or Steam's app data couldn't be read.
    pub runs: Option<Runs>,
}

/// How Steam runs a game that has a Linux version (or may have one).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Runs {
    /// The Windows version, with this Proton. `ours`: Nisse chooses it (false: chosen in Steam before).
    /// `chosen`: it is set in Steam's settings (in a dry run: not yet).
    Proton {
        tool: String,
        ours: bool,
        chosen: bool,
    },
    /// Its Linux version. `download`: at most this much to download (None: one package for all
    /// systems, nothing to download; or the size isn't known, see `own_package`).
    Linux {
        why: LinuxWhy,
        own_package: bool,
        download: Option<u64>,
    },
    /// Steam's data on the game couldn't be read, and no tool is chosen for it: if it has a Linux
    /// version, Steam switches to that.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LinuxWhy {
    /// asked for (`Options::linux_version`)
    Chosen,
    /// no Proton is installed to choose
    NoProton,
    /// choosing Proton failed (Steam was started meanwhile, or its settings couldn't be written)
    NotChosen,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub exit_code: i32,
    pub applied: bool,
    pub interrupted: bool,
    /// Bytes still to copy, and free on the target (as measured before copying).
    pub need: u64,
    pub free: u64,
    pub games: Vec<GameResult>,
}

/// Steam's libraries here, with their free space.
pub fn targets() -> Result<Vec<(PathBuf, u64)>> {
    let libs = Steam::locate()?.libs;
    Ok(libs
        .into_iter()
        .map(|l| {
            let free = util::free_bytes(&l.join("steamapps")).unwrap_or(0);
            (l, free)
        })
        .collect())
}

/// The games on a Windows drive. Only reads.
pub fn list(drive: &Path, to: &Path) -> Result<DriveList> {
    let steam = Steam::locate()?;
    let lib = choose_library(&steam, Some(to))?;
    let target = Target {
        steamapps: lib.join("steamapps"),
    };
    let (drive, all) = read_drive(drive, &lib)?;
    // Windows Steam's picture caches: next to the steamapps folder of its own install
    let caches: Vec<PathBuf> = libraries(&drive)
        .iter()
        .filter_map(|l| Some(ci_path(&l.parent()?.join("appcache/librarycache"))))
        .filter(|c| c.is_dir())
        .collect();
    let cover = |id: u64| {
        let windows = caches.iter().find_map(|c| crate::steam::cover_in(c, id));
        windows.or_else(|| steam.cover(id))
    };
    let games = all.iter().map(|g| DriveGame {
        appid: g.id,
        name: g.name.clone(),
        size: g.size,
        state: match target.state(&steam, g) {
            State::New => DriveState::CanCopy,
            State::Unfinished => DriveState::Unfinished,
            State::NoManifest => DriveState::FolderHere,
            State::OnLinux => DriveState::OnLinux,
            State::NoFolder => DriveState::FolderMissing,
        },
        update_pending: g.state != INSTALLED,
        last_played: g.last_played,
        cover: cover(g.id),
    });
    Ok(DriveList {
        games: games.collect(),
        writable: util::read_only(&drive) == Some(false),
    })
}

/// The real path of the drive and the games on it.
fn read_drive(drive: &Path, lib: &Path) -> Result<(PathBuf, Vec<WinGame>)> {
    if !drive.is_dir() {
        bail!(Msg::DriveFolderNotFound {
            folder: drive.into()
        });
    }
    let real = fs::canonicalize(drive)?;
    if fs::canonicalize(lib).is_ok_and(|l| l.starts_with(&real) || real.starts_with(l)) {
        bail!(Msg::DriveAndLibrarySame);
    }
    let libraries = libraries(&real);
    if libraries.is_empty() {
        bail!(Msg::NoLibraryOnDrive {
            folder: drive.into()
        });
    }
    let mut all: Vec<WinGame> = Vec::new();
    for l in &libraries {
        for g in games(l) {
            match all.iter_mut().find(|x| x.id == g.id) {
                None => all.push(g),
                // a leftover manifest without its folder doesn't count
                Some(x) if x.folder.is_none() && g.folder.is_some() => *x = g,
                Some(_) => {}
            }
        }
    }
    Ok((real, all))
}

/// `steamapps` folders on the drive, up to a few folders deep. Links are not followed.
fn libraries(drive: &Path) -> Vec<PathBuf> {
    fn look(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        let mut dirs: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .collect();
        dirs.sort();
        for d in dirs {
            let name = lower_name(&d);
            if name == "steamapps" {
                out.push(d);
            } else if depth > 1 && !SKIP.contains(&name.as_str()) {
                look(&d, depth - 1, out);
            }
        }
    }
    if lower_name(drive) == "steamapps" {
        return vec![drive.to_path_buf()];
    }
    let mut out = Vec::new();
    look(drive, 4, &mut out);
    out
}

fn lower_name(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

fn plain(n: &str) -> bool {
    !n.is_empty() && n != "." && n != ".." && !n.contains(['/', '\\', '\0'])
}

/// A real folder (not a link).
fn real_dir(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| m.is_dir())
}

fn games(steamapps: &Path) -> Vec<WinGame> {
    let Ok(rd) = fs::read_dir(steamapps) else {
        return Vec::new();
    };
    let mut out: Vec<WinGame> = rd
        .flatten()
        .map(|e| e.path())
        .filter_map(|p| {
            let id: u64 = lower_name(&p)
                .strip_prefix("appmanifest_")?
                .strip_suffix(".acf")?
                .parse()
                .ok()?;
            let acf = vdf_load(&p);
            let field = |k: &str| {
                acf.path(&["appstate", k])
                    .and_then(Vdf::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            let installdir = field("installdir");
            if field("appid") != id.to_string() || !plain(&installdir) {
                return None;
            }
            let folder = ci_path(&steamapps.join("common").join(&installdir));
            Some(WinGame {
                id,
                name: field("name"),
                folder: real_dir(&folder).then_some(folder),
                installdir,
                state: field("stateflags"),
                size: field("sizeondisk").parse().unwrap_or(0),
                last_played: field("lastplayed").parse().unwrap_or(0),
                manifest: p,
            })
        })
        .collect();
    out.sort_by_key(|g| g.name.to_lowercase());
    out
}

struct Target {
    steamapps: PathBuf,
}

impl Target {
    fn folder(&self, g: &WinGame) -> PathBuf {
        ci_path(&self.steamapps.join("common").join(&g.installdir))
    }
    fn unfinished(&self, g: &WinGame) -> PathBuf {
        let name = format!("{}{UNFINISHED}", g.installdir);
        self.steamapps.join("common").join(name)
    }
    fn manifest(&self, g: &WinGame) -> PathBuf {
        self.steamapps.join(format!("appmanifest_{}.acf", g.id))
    }
    fn state(&self, steam: &Steam, g: &WinGame) -> State {
        if steam.games.contains_key(&g.id) || self.manifest(g).symlink_metadata().is_ok() {
            State::OnLinux
        } else if g.folder.is_none() {
            State::NoFolder
        } else if self.folder(g).symlink_metadata().is_ok() {
            State::NoManifest
        } else if self.unfinished(g).symlink_metadata().is_ok() {
            State::Unfinished
        } else {
            State::New
        }
    }
}

/// What is in a game folder: files with their size, and folders; relative paths. Links and other
/// special files can't be copied faithfully, so they are an error.
#[derive(Debug, Default, PartialEq)]
struct Listing {
    files: BTreeMap<PathBuf, u64>,
    dirs: BTreeSet<PathBuf>,
}

impl Listing {
    fn of(root: &Path) -> Result<Listing> {
        fn walk(root: &Path, rel: &Path, out: &mut Listing) -> Result<()> {
            let dir = root.join(rel);
            let rd = fs::read_dir(&dir).with_context(|| Msg::Reading {
                file: dir.as_path().into(),
            })?;
            for e in rd {
                let e = e.with_context(|| Msg::Reading {
                    file: dir.as_path().into(),
                })?;
                let sub = rel.join(e.file_name());
                let meta = e.metadata().with_context(|| Msg::Reading {
                    file: e.path().as_path().into(),
                })?;
                if meta.is_dir() {
                    out.dirs.insert(sub.clone());
                    walk(root, &sub, out)?;
                } else if meta.is_file() {
                    out.files.insert(sub, meta.len());
                } else {
                    bail!(Msg::LinkOrSpecialFile {
                        path: e.path().as_path().into()
                    });
                }
            }
            Ok(())
        }
        let mut out = Listing::default();
        walk(root, Path::new(""), &mut out)?;
        Ok(out)
    }
    fn bytes(&self) -> u64 {
        self.files.values().sum()
    }
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Done,
    Interrupted,
}

/// Copy one file to a temporary name next to it, then put it in place (both inside the unfinished
/// copy, which is Nisse's own).
fn copy_file(src: &Path, dst: &Path, progress: &mut dyn FnMut(u64)) -> Result<Outcome> {
    let part = part_of(dst);
    let mut from = fs::File::open(src).with_context(|| Msg::Reading { file: src.into() })?;
    let mut to = fs::File::create(&part).with_context(|| Msg::Writing {
        file: part.as_path().into(),
    })?;
    let mut buf = vec![0; 1 << 20];
    // the file's first bytes: they say whether it is a program (see `runnable`)
    let mut start: Vec<u8> = Vec::new();
    loop {
        if util::interrupted() {
            drop(to);
            let _ = fs::remove_file(&part);
            return Ok(Outcome::Interrupted);
        }
        let n = from
            .read(&mut buf)
            .with_context(|| Msg::Reading { file: src.into() })?;
        if n == 0 {
            break;
        }
        if start.len() < 4 {
            start.extend(buf[..n].iter().take(4 - start.len()));
        }
        to.write_all(&buf[..n]).with_context(|| Msg::Writing {
            file: part.as_path().into(),
        })?;
        progress(n as u64);
    }
    let time = from.metadata()?.modified()?;
    to.set_modified(time)?;
    if runnable(&start) {
        to.set_permissions(fs::Permissions::from_mode(0o755))
            .with_context(|| Msg::Writing {
                file: part.as_path().into(),
            })?;
    }
    to.sync_all().with_context(|| Msg::Writing {
        file: part.as_path().into(),
    })?;
    // Forget the cached data, so that comparing reads what is really on the drive. Only a hint to
    // the system: a failure changes nothing.
    // SAFETY: the file descriptor is open and valid for the whole call.
    unsafe { libc::posix_fadvise(to.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
    drop(to);
    fs::rename(&part, dst).with_context(|| Msg::Writing { file: dst.into() })?;
    Ok(Outcome::Done)
}

/// A Linux program (ELF) or a script ("#!"), going by a file's first bytes. Windows drives don't keep
/// Linux's "executable" mark, so it is set from this when copying, the way Steam's own Linux install has
/// it; without it, games that run natively (start scripts, bundled programs) can't start.
fn runnable(start: &[u8]) -> bool {
    start.starts_with(b"\x7fELF") || start.starts_with(b"#!")
}

/// Mark an already copied file executable if it is a program (a copy resumed after a stop).
fn mark_runnable(file: &Path) -> Result<()> {
    let mut start = [0u8; 4];
    let n = fs::File::open(file)
        .and_then(|mut f| f.read(&mut start))
        .with_context(|| Msg::Reading { file: file.into() })?;
    let mode = fs::metadata(file)?.permissions().mode();
    if runnable(&start[..n]) && mode & 0o111 == 0 {
        fs::set_permissions(file, fs::Permissions::from_mode(0o755))
            .with_context(|| Msg::Writing { file: file.into() })?;
    }
    Ok(())
}

/// None = interrupted.
fn same_contents(a: &Path, b: &Path, progress: &mut dyn FnMut(u64)) -> Result<Option<bool>> {
    let open = |p: &Path| fs::File::open(p).with_context(|| Msg::Reading { file: p.into() });
    let (mut fa, mut fb) = (open(a)?, open(b)?);
    let (mut x, mut y) = (Vec::new(), Vec::new());
    loop {
        if util::interrupted() {
            return Ok(None);
        }
        x.clear();
        y.clear();
        (&mut fa)
            .take(1 << 20)
            .read_to_end(&mut x)
            .with_context(|| Msg::Reading { file: a.into() })?;
        (&mut fb)
            .take(1 << 20)
            .read_to_end(&mut y)
            .with_context(|| Msg::Reading { file: b.into() })?;
        if x != y {
            return Ok(Some(false));
        }
        if x.is_empty() {
            return Ok(Some(true));
        }
        progress(x.len() as u64);
    }
}

/// Compare a copy with the original, byte by byte. Ok(None) = interrupted, otherwise what differs.
fn compare(src: &Path, list: &Listing, copy: &Path) -> Result<Option<Vec<PathBuf>>> {
    let mut differs: Vec<PathBuf> = Vec::new();
    let have = Listing::of(copy)?;
    differs.extend(
        have.files
            .keys()
            .filter(|f| !list.files.contains_key(*f))
            .cloned(),
    );
    differs.extend(have.dirs.difference(&list.dirs).cloned());
    differs.extend(list.dirs.difference(&have.dirs).cloned());
    let mut bar = ui::progress(Msg::BusyChecking, list.bytes());
    for (rel, size) in &list.files {
        if have.files.get(rel) != Some(size) {
            differs.push(rel.clone());
            continue;
        }
        match same_contents(&src.join(rel), &copy.join(rel), &mut |n| bar.add(n))? {
            None => {
                bar.finish();
                return Ok(None);
            }
            Some(true) => {}
            Some(false) => differs.push(rel.clone()),
        }
    }
    bar.finish();
    Ok(Some(differs))
}

/// Copy and check one game folder into the unfinished copy.
fn copy_folder(src: &Path, list: &Listing, unfinished: &Path) -> Result<Outcome> {
    if unfinished.symlink_metadata().is_ok() && !real_dir(unfinished) {
        bail!(Msg::NotAFolder {
            path: unfinished.into()
        });
    }
    fs::create_dir_all(unfinished).with_context(|| Msg::Creating {
        file: unfinished.into(),
    })?;
    for d in &list.dirs {
        let d = unfinished.join(d);
        fs::create_dir_all(&d).with_context(|| Msg::Creating {
            file: d.as_path().into(),
        })?;
        if !real_dir(&d) {
            bail!(Msg::NotAFolder {
                path: d.as_path().into()
            });
        }
    }
    // own temporary files from a stop at a bad moment (e.g. power cut)
    for rel in list.files.keys() {
        let part = part_of(&unfinished.join(rel));
        if !list.files.contains_key(&part_of(rel)) {
            let _ = fs::remove_file(part);
        }
    }
    let mut bar = ui::progress(Msg::BusyCopying, list.bytes());
    for (rel, size) in &list.files {
        let (from, to) = (src.join(rel), unfinished.join(rel));
        if util::same_size_and_time(&from, &to) {
            mark_runnable(&to)?;
            bar.add(*size);
            continue;
        }
        if copy_file(&from, &to, &mut |n| bar.add(n))? == Outcome::Interrupted {
            bar.finish();
            return Ok(Outcome::Interrupted);
        }
    }
    bar.finish();
    match compare(src, list, unfinished)? {
        None => Ok(Outcome::Interrupted),
        Some(d) if d.is_empty() => Ok(Outcome::Done),
        Some(d) => {
            // Copied files that differ are removed from the unfinished copy, so the next run
            // copies them again. Files that the original doesn't have stay where they are.
            for rel in d.iter().filter(|r| list.files.contains_key(*r)) {
                let _ = fs::remove_file(unfinished.join(rel));
            }
            bail!(Msg::FilesDontMatch {
                count: d.len() as u64,
                example: d[0].as_path().into()
            })
        }
    }
}

/// Copy the manifest last; never over an existing one.
fn add_manifest(g: &WinGame, target: &Path) -> Result<()> {
    let part = util::unique(part_of(target));
    let text = fs::read(&g.manifest).with_context(|| Msg::Reading {
        file: g.manifest.as_path().into(),
    })?;
    let written = fs::write(&part, text).and_then(|()| util::rename(&part, target));
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written.with_context(|| Msg::Writing {
        file: target.into(),
    })
}

fn choose_library(steam: &Steam, to: Option<&Path>) -> Result<PathBuf> {
    let list = || {
        steam
            .libs
            .iter()
            .map(|l| util::tilde(l))
            .collect::<Vec<_>>()
            .join(", ")
    };
    match to {
        Some(t) => {
            let canon = |p: &Path| fs::canonicalize(p).ok();
            match steam
                .libs
                .iter()
                .find(|l| canon(l) == canon(t) && canon(t).is_some())
            {
                Some(l) => Ok(l.clone()),
                None => bail!(Msg::NotASteamLibrary {
                    folder: t.into(),
                    libraries: list()
                }),
            }
        }
        None if steam.libs.len() == 1 => Ok(steam.libs[0].clone()),
        None => bail!(Msg::ChooseLibrary { libraries: list() }),
    }
}

pub fn run(o: &Options) -> Result<i32> {
    Ok(run_report(o)?.exit_code)
}

/// Like `run`, with the result as data. Messages are sent as usual.
pub fn run_report(o: &Options) -> Result<Report> {
    let log = runlog::start("migrate");
    let result = run_logged(o);
    log.finish(result.as_ref().map_or(1, |r| r.exit_code));
    result
}

fn run_logged(o: &Options) -> Result<Report> {
    if !o.drive.is_dir() {
        bail!(Msg::DriveFolderNotFound {
            folder: o.drive.as_path().into()
        });
    }
    if util::is_root() {
        bail!(Msg::NotAsRoot);
    }
    if o.apply && util::steam_running() {
        bail!(Msg::SteamRunning);
    }
    let steam = Steam::locate()?;
    let only_list = o.appids.is_empty() && !o.all;
    let lib = match choose_library(&steam, o.to.as_deref()) {
        Ok(l) => l,
        Err(_) if only_list && o.to.is_none() => steam.libs[0].clone(),
        Err(e) => return Err(e),
    };
    let target = Target {
        steamapps: lib.join("steamapps"),
    };
    let (drive, all) = read_drive(&o.drive, &lib)?;

    ui::title("migrate");
    ui::kv(Msg::LabelWindowsDrive, util::tilde(&o.drive));
    if !only_list {
        ui::kv(Msg::LabelCopyTo, util::tilde(&lib));
        ui::kv(
            Msg::LabelMode,
            if o.apply {
                Text::from(Msg::ModeApplyGames).tone(Tone::Good)
            } else {
                ui::dry_run()
            },
        );
    }
    if util::read_only(&drive) == Some(false) {
        ui::gap();
        ui::warn(Msg::DriveWritable);
    }
    let mut report = Report {
        exit_code: 0,
        applied: o.apply,
        interrupted: false,
        need: 0,
        free: 0,
        games: Vec::new(),
    };
    if only_list {
        print_list(&steam, &target, &all);
        return Ok(report);
    }

    let mut problems = 0u64;
    let mut wanted: Vec<WinGame> = Vec::new();
    if o.all {
        wanted = all;
    } else {
        for id in &o.appids {
            match all.iter().find(|g| g.id == *id) {
                Some(g) if wanted.iter().any(|w| w.id == g.id) => {}
                Some(g) => wanted.push(g.clone()),
                None => {
                    let why = Msg::GameNotOnDrive { appid: *id };
                    report.games.push(GameResult {
                        appid: *id,
                        name: String::new(),
                        outcome: GameOutcome::Failed,
                        files: 0,
                        bytes: 0,
                        update_pending: false,
                        problem: Some(why.clone().into()),
                        runs: None,
                    });
                    ui::fail(why);
                    problems += 1;
                }
            }
        }
    }

    // Look at everything before copying anything: sizes and free space.
    struct Job {
        game: WinGame,
        src: PathBuf,
        list: Listing,
        state: State,
        /// Another game of this run copies the same folder.
        shared: bool,
        /// Its place in the report.
        result: usize,
    }
    let mut jobs: Vec<Job> = Vec::new();
    let mut need = 0u64;
    let sp = ui::spinner(Msg::BusyReadingGames);
    let mut messages: Vec<(usize, Text)> = Vec::new();
    for g in wanted {
        let state = target.state(&steam, &g);
        let (game, appid) = (g.name.clone(), g.id);
        let result = report.games.len();
        report.games.push(GameResult {
            appid,
            name: game.clone(),
            outcome: GameOutcome::Failed,
            files: 0,
            bytes: 0,
            update_pending: g.state != INSTALLED,
            problem: None,
            runs: None,
        });
        match (&state, g.folder.clone()) {
            (State::OnLinux, _) => {
                report.games[result].outcome = GameOutcome::AlreadyOnLinux;
                messages.push((result, Msg::GameAlreadyOnLinux { game, appid }.into()))
            }
            (State::NoFolder, _) | (_, None) => {
                messages.push((result, Msg::GameFolderNotOnDrive { game, appid }.into()))
            }
            (_, Some(src)) => {
                let list = match Listing::of(&src) {
                    Ok(l) if l.files.is_empty() => {
                        messages.push((result, Msg::GameFolderEmpty { game, appid }.into()));
                        continue;
                    }
                    Ok(l) => l,
                    Err(e) => {
                        let label = Msg::GameLabel { game, appid }.into();
                        messages.push((result, Text::list(Join::Causes, vec![label, (&e).into()])));
                        continue;
                    }
                };
                let same_name =
                    |j: &&Job| j.game.installdir.to_lowercase() == g.installdir.to_lowercase();
                let other = jobs.iter().find(same_name);
                // The same name in another library is another folder, with files of its own.
                if other.is_some_and(|j| j.src != src) {
                    messages.push((result, Msg::GameFolderNameTaken { game, appid }.into()));
                    continue;
                }
                let shared = other.is_some();
                if !shared && state != State::NoManifest {
                    let unfinished = target.unfinished(&g);
                    need += list
                        .files
                        .iter()
                        .filter(|(f, _)| {
                            !util::same_size_and_time(&src.join(f), &unfinished.join(f))
                        })
                        .map(|(_, size)| size)
                        .sum::<u64>();
                }
                let r = &mut report.games[result];
                r.files = list.files.len() as u64;
                r.bytes = list.bytes();
                r.outcome = match state {
                    // what it would be; the copying below says what it became
                    _ if o.apply => GameOutcome::Stopped,
                    _ if shared => GameOutcome::WouldAdd,
                    State::Unfinished => GameOutcome::WouldContinue,
                    State::NoManifest => GameOutcome::WouldAdd,
                    _ => GameOutcome::WouldCopy,
                };
                jobs.push(Job {
                    game: g,
                    src,
                    list,
                    state,
                    shared,
                    result,
                });
            }
        }
    }
    sp.finish_and_clear();
    for (result, m) in messages {
        let r = &mut report.games[result];
        if r.outcome == GameOutcome::AlreadyOnLinux {
            ui::skip(m);
        } else {
            r.problem = Some(m.clone());
            ui::fail(m);
            problems += 1;
        }
    }
    // A game with a Linux version: Steam would switch to it (a download, saves maybe elsewhere) unless
    // a Proton is chosen for the game, which keeps the copied Windows version.
    let ids: std::collections::HashSet<u64> = jobs.iter().map(|j| j.game.id).collect();
    let apps = if ids.is_empty() {
        Some(BTreeMap::new())
    } else {
        steam.appinfo(&ids)
    };
    if apps.is_none() {
        ui::gap();
        ui::warn(Msg::SteamAppDataUnreadable);
    }
    let apps = apps.unwrap_or_default();
    let linux = |id: u64, why: LinuxWhy| {
        let app = apps.get(&id);
        Runs::Linux {
            why,
            own_package: app.is_some_and(AppInfo::has_linux_package),
            download: app.and_then(AppInfo::linux_size),
        }
    };
    let proton = steam.proton_to_choose();
    let tools = steam.game_tools();
    for j in &jobs {
        let id = j.game.id;
        let app = apps.get(&id);
        if app.is_some_and(|a| !a.runs_on_linux()) || (app.is_none() && tools.contains_key(&id)) {
            continue;
        }
        report.games[j.result].runs = Some(match (tools.get(&id).cloned(), &proton) {
            (Some(tool), _) => Runs::Proton {
                tool,
                ours: false,
                chosen: true,
            },
            _ if app.is_none() => Runs::Unknown,
            _ if o.linux_version.contains(&id) => linux(id, LinuxWhy::Chosen),
            (None, Some(tool)) => Runs::Proton {
                tool: tool.clone(),
                ours: true,
                chosen: false,
            },
            (None, None) => linux(id, LinuxWhy::NoProton),
        });
    }
    if jobs.is_empty() {
        ui::gap();
        ui::line(Msg::NothingToCopy);
        ui::gap();
        report.exit_code = i32::from(problems > 0);
        return Ok(report);
    }
    let free = util::free_bytes(&target.steamapps).unwrap_or(0);
    (report.need, report.free) = (need, free);
    ui::gap();
    ui::info(Msg::ToCopyAndFree {
        size: Bytes(need),
        free: Bytes(free),
    });
    if free < need.saturating_add(SPARE) {
        bail!(Msg::NotEnoughSpace {
            needed: Bytes(need),
            free: Bytes(free)
        });
    }

    let mut done: Vec<u64> = Vec::new();
    let mut failed_dirs: BTreeSet<String> = BTreeSet::new();
    let mut stopped = false;
    for j in &jobs {
        if util::interrupted() {
            stopped = true;
            break;
        }
        let g = &j.game;
        let dir_key = g.installdir.to_lowercase();
        ui::section(
            &g.name,
            Msg::GameFilesAndSize {
                appid: g.id,
                files: j.list.files.len() as u64,
                size: Bytes(j.list.bytes()),
            },
        );
        if g.state != INSTALLED {
            ui::warn(Msg::WindowsUpdatePending);
        }
        if !o.apply {
            ui::step(match j.state {
                _ if j.shared => Msg::WouldAddShared,
                State::Unfinished => Msg::WouldContinue,
                State::NoManifest => Msg::WouldCompareAndAdd,
                _ => Msg::WouldCopyGame,
            });
            tell(report.games[j.result].runs.as_ref(), true);
            continue;
        }
        let result = (|| -> Result<Outcome> {
            if failed_dirs.contains(&dir_key) {
                bail!(Msg::SharedFolderNotCopied);
            }
            let place = target.folder(g);
            if j.shared {
                // copied and compared just before
            } else if j.state == State::NoManifest {
                if !real_dir(&place) {
                    bail!(Msg::NotAFolder {
                        path: place.as_path().into()
                    });
                }
                match compare(&j.src, &j.list, &place)? {
                    None => return Ok(Outcome::Interrupted),
                    Some(d) if d.is_empty() => {}
                    Some(d) => bail!(Msg::FolderHereDiffers {
                        folder: place.as_path().into(),
                        example: d[0].as_path().into()
                    }),
                }
            } else {
                let unfinished = target.unfinished(g);
                if copy_folder(&j.src, &j.list, &unfinished)? == Outcome::Interrupted {
                    return Ok(Outcome::Interrupted);
                }
                // also refuses a folder that appeared meanwhile
                util::rename(&unfinished, &place).context(Msg::PuttingCopyInPlace)?;
            }
            if !real_dir(&target.folder(g)) {
                bail!(Msg::GameFolderMissing);
            }
            add_manifest(g, &target.manifest(g))?;
            Ok(Outcome::Done)
        })();
        match result {
            Ok(Outcome::Done) => {
                ui::ok(Msg::GameCopied);
                tell(report.games[j.result].runs.as_ref(), false);
                runlog::record(Change::GameCopied {
                    game: g.name.clone(),
                    appid: g.id,
                    folder: target.folder(g),
                    manifest: target.manifest(g),
                });
                report.games[j.result].outcome = GameOutcome::Copied;
                done.push(g.id);
            }
            Ok(Outcome::Interrupted) => {
                stopped = true;
                break;
            }
            Err(e) => {
                ui::fail(&e);
                let r = &mut report.games[j.result];
                r.outcome = GameOutcome::Failed;
                r.problem = Some((&e).into());
                failed_dirs.insert(dir_key);
                problems += 1;
            }
        }
    }

    // Proton for the copied games that have a Linux version, all in one change of Steam's settings
    let to_choose: Vec<(usize, u64, String)> = jobs
        .iter()
        .filter(|j| done.contains(&j.game.id))
        .filter_map(|j| match &report.games[j.result].runs {
            Some(Runs::Proton {
                tool, ours: true, ..
            }) => Some((j.result, j.game.id, tool.clone())),
            _ => None,
        })
        .collect();
    if let Some((_, _, tool)) = to_choose.first() {
        let ids: Vec<u64> = to_choose.iter().map(|(_, id, _)| *id).collect();
        // copying takes a while: Steam may have been started meanwhile
        let result = if util::steam_running() {
            Err(anyhow::anyhow!(Msg::SteamRunning))
        } else {
            steam.choose_tool(tool, &ids)
        };
        ui::gap();
        match result {
            Ok(kept) => {
                for (r, appid, tool) in &to_choose {
                    let game = &mut report.games[*r];
                    if let Some(Runs::Proton { chosen, .. }) = &mut game.runs {
                        *chosen = true;
                    }
                    if let Some(kept) = &kept {
                        runlog::record(Change::ToolChosen {
                            game: game.name.clone(),
                            appid: *appid,
                            tool: tool.clone(),
                            file: steam.root.join("config/config.vdf"),
                            kept: kept.clone(),
                        });
                    }
                }
                if let Some(kept) = kept {
                    ui::ok(Msg::ProtonChosen {
                        tool: tool_label(tool),
                        games: ids.len() as u64,
                        kept: kept.as_path().into(),
                    });
                }
            }
            Err(e) => {
                ui::fail(&e);
                ui::warn(Msg::ProtonNotChosen);
                for (r, appid, _) in &to_choose {
                    let game = &mut report.games[*r];
                    game.runs = Some(linux(*appid, LinuxWhy::NotChosen));
                    ui::line(Msg::GameLabel {
                        game: game.name.clone(),
                        appid: *appid,
                    });
                }
                problems += 1;
            }
        }
    }

    ui::gap();
    ui::rule();
    if !o.apply {
        let option = "--apply".to_string();
        ui::line(Text::from(Msg::DryRunAddToCopy { option }).mark("option", Tone::Strong));
    } else {
        let t = Text::from(Msg::CopiedAndProblems {
            copied: done.len() as u64,
            problems,
        });
        let t = t.mark("copied", Tone::Good);
        ui::line(if problems > 0 {
            t.mark("problems", Tone::Caution)
        } else {
            t
        });
        if !done.is_empty() {
            ui::line(Msg::VerifyEachGame);
            for id in &done {
                ui::command(format!("steam steam://validate/{id}"));
            }
            ui::line(Msg::KeepWindowsCopy);
        }
    }
    if stopped {
        ui::warn(Msg::MigrateStopped);
        report.exit_code = 130;
        report.interrupted = true;
        return Ok(report);
    }
    ui::gap();
    report.exit_code = i32::from(problems > 0);
    Ok(report)
}

/// How Steam will run a game that has a Linux version. Proton that Nisse chooses is said per game in a
/// dry run, and once for all games after copying.
fn tell(runs: Option<&Runs>, dry_run: bool) {
    match runs {
        None => {}
        Some(Runs::Proton {
            tool, ours: true, ..
        }) if dry_run => ui::info(Msg::ProtonWouldBeChosen {
            tool: tool_label(tool),
        }),
        Some(Runs::Proton { ours: true, .. }) => {}
        Some(Runs::Proton { tool, .. }) => ui::info(Msg::ProtonChosenBefore {
            tool: tool_label(tool),
        }),
        Some(Runs::Linux {
            why: LinuxWhy::NoProton | LinuxWhy::NotChosen,
            ..
        }) => ui::warn(Msg::NoProtonInstalled),
        Some(Runs::Linux {
            own_package: false, ..
        }) => ui::info(Msg::LinuxVersionChosenSamePackage),
        Some(Runs::Linux { download, .. }) => match download {
            Some(size) => ui::info(Msg::LinuxVersionChosen { size: Bytes(*size) }),
            None => ui::info(Msg::LinuxVersionChosenNoSize),
        },
        Some(Runs::Unknown) => ui::warn(Msg::LinuxVersionUnknown),
    }
}

fn print_list(steam: &Steam, target: &Target, all: &[WinGame]) {
    ui::gap();
    let mut t = ui::table();
    t.set_header(vec![
        Msg::ColumnAppId,
        Msg::ColumnGame,
        Msg::ColumnSize,
        Msg::ColumnState,
    ]);
    for g in all {
        t.add_row(vec![
            g.id.to_string().into(),
            if g.name.is_empty() {
                ui::dim_cell(Msg::NoName)
            } else {
                (&g.name).into()
            },
            util::human(g.size).into(),
            match target.state(steam, g) {
                State::OnLinux => ui::dim_cell(Msg::StateOnLinux),
                State::NoFolder => ui::dim_cell(Msg::StateFolderMissing),
                State::Unfinished => ui::yellow_cell(Msg::StateUnfinished),
                State::NoManifest => ui::yellow_cell(Msg::StateNotInSteam),
                State::New if g.state != INSTALLED => ui::yellow_cell(Msg::StateUpdatePending),
                State::New => ui::green_cell(Msg::StateCanCopy),
            },
        ]);
    }
    if all.is_empty() {
        ui::info(Msg::NoGames);
    } else {
        ui::print_table(&t);
        ui::gap();
        ui::line(Msg::CopyWith);
        ui::command(format!("{} migrate DRIVE APPID --to LIBRARY", ui::APP));
    }
    ui::gap();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(p: &Path, text: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn game(t: &Path) -> (PathBuf, PathBuf, Listing) {
        let src = t.join("src");
        put(&src.join("a.exe"), "aaaa");
        put(&src.join("data/b.pak"), "bbbb");
        fs::create_dir_all(src.join("empty")).unwrap();
        let list = Listing::of(&src).unwrap();
        (src, t.join("Game.nisse-copying"), list)
    }

    #[test]
    fn copies_and_compares_everything() {
        let t = tempfile::tempdir().unwrap();
        let (src, dst, list) = game(t.path());
        assert_eq!(list.bytes(), 8);
        assert_eq!(copy_folder(&src, &list, &dst).unwrap(), Outcome::Done);
        assert_eq!(Listing::of(&dst).unwrap(), list);
        assert!(util::same_size_and_time(
            &src.join("a.exe"),
            &dst.join("a.exe")
        ));
    }

    #[test]
    fn continues_and_repairs() {
        let t = tempfile::tempdir().unwrap();
        let (src, dst, list) = game(t.path());
        copy_folder(&src, &list, &dst).unwrap();
        // left over from a power cut, and a file whose contents are wrong although size and time fit
        put(&dst.join("data/b.pak.nisse-part"), "b");
        let time = fs::metadata(src.join("a.exe")).unwrap().modified().unwrap();
        fs::write(dst.join("a.exe"), "xxxx").unwrap();
        let f = fs::File::options()
            .write(true)
            .open(dst.join("a.exe"))
            .unwrap();
        f.set_modified(time).unwrap();
        let e = copy_folder(&src, &list, &dst).unwrap_err().to_string();
        assert!(e.contains("a.exe") && e.contains("1 file"), "{e}");
        assert_eq!(copy_folder(&src, &list, &dst).unwrap(), Outcome::Done);
        assert_eq!(fs::read_to_string(dst.join("a.exe")).unwrap(), "aaaa");
    }

    #[test]
    fn unknown_files_in_the_copy_are_reported_and_kept() {
        let t = tempfile::tempdir().unwrap();
        let (src, dst, list) = game(t.path());
        put(&dst.join("mine.txt"), "x");
        assert!(copy_folder(&src, &list, &dst).is_err());
        assert!(dst.join("mine.txt").exists());
    }

    #[test]
    fn links_are_refused() {
        let t = tempfile::tempdir().unwrap();
        let (src, ..) = game(t.path());
        std::os::unix::fs::symlink("/etc", src.join("link")).unwrap();
        assert!(Listing::of(&src).is_err());
        assert!(!real_dir(&src.join("link")));
    }

    #[test]
    fn finds_libraries_and_games() {
        let t = tempfile::tempdir().unwrap();
        let sa = t.path().join("Games/Steam/SteamApps");
        put(
            &sa.join("appmanifest_10.acf"),
            r#""AppState" { "appid" "10" "name" "Ten" "installdir" "ten" "StateFlags" "4" "SizeOnDisk" "5" "LastPlayed" "1700000000" }"#,
        );
        put(
            &sa.join("appmanifest_11.acf"),
            r#""AppState" { "appid" "11" "name" "Bad" "installdir" "../../x" }"#,
        );
        put(&sa.join("common/Ten/x"), "x");
        put(&t.path().join("Windows/steamapps/x"), "x");
        assert_eq!(libraries(t.path()), std::slice::from_ref(&sa));
        let g = games(&sa);
        assert_eq!(
            g.len(),
            1,
            "a folder name that leaves the library is refused"
        );
        assert_eq!((g[0].id, g[0].size, g[0].state.as_str()), (10, 5, "4"));
        assert_eq!(g[0].folder, Some(sa.join("common/Ten")));
        assert_eq!((g[0].size, g[0].last_played), (5, 1_700_000_000));
        assert!(!plain("..") && !plain("a/b") && !plain(r"a\b") && plain("Foo: Bar"));
    }

    #[test]
    fn manifest_is_never_overwritten() {
        let t = tempfile::tempdir().unwrap();
        let g = WinGame {
            id: 1,
            name: "N".into(),
            installdir: "n".into(),
            manifest: t.path().join("win.acf"),
            folder: None,
            state: "4".into(),
            size: 0,
            last_played: 0,
        };
        fs::write(&g.manifest, "new").unwrap();
        let to = t.path().join("appmanifest_1.acf");
        add_manifest(&g, &to).unwrap();
        assert_eq!(fs::read_to_string(&to).unwrap(), "new");
        fs::write(&to, "steam's").unwrap();
        assert!(add_manifest(&g, &to).is_err());
        assert_eq!(fs::read_to_string(&to).unwrap(), "steam's");
        assert_eq!(
            fs::read_dir(t.path()).unwrap().count(),
            2,
            "nothing left behind"
        );
    }

    #[test]
    fn programs_and_scripts_become_executable() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        for (name, data, runs) in [
            ("game.x86_64", &b"\x7fELF\x02\x01rest"[..], true),
            ("start.sh", b"#!/bin/sh\necho hi\n", true),
            ("game.exe", b"MZ\x90\x00", false),
            ("save.dat", b"#", false),
            ("empty", b"", false),
        ] {
            let (src, dst) = (t.path().join(format!("{name}.src")), t.path().join(name));
            fs::write(&src, data).unwrap();
            fs::set_permissions(&src, fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(copy_file(&src, &dst, &mut |_| {}).unwrap(), Outcome::Done);
            assert_eq!(fs::read(&dst).unwrap(), data);
            assert_eq!(mode(&dst), if runs { 0o755 } else { 0o644 }, "{name}");
        }
        // a copy resumed after a stop: files already there get the mark too, others stay as they are
        let old = t.path().join("old.sh");
        fs::write(&old, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&old, fs::Permissions::from_mode(0o644)).unwrap();
        mark_runnable(&old).unwrap();
        assert_eq!(mode(&old), 0o755);
        let data = t.path().join("data.bin");
        fs::write(&data, "abc").unwrap();
        fs::set_permissions(&data, fs::Permissions::from_mode(0o600)).unwrap();
        mark_runnable(&data).unwrap();
        assert_eq!(mode(&data), 0o600);
    }

    #[test]
    fn very_long_names_can_be_copied() {
        let t = tempfile::tempdir().unwrap();
        let name = "é".repeat(126); // 252 bytes, the longest that fits with an ending
        let (src, dst) = (t.path().join("a"), t.path().join(&name));
        fs::write(&src, "data").unwrap();
        assert_eq!(copy_file(&src, &dst, &mut |_| {}).unwrap(), Outcome::Done);
        assert_eq!(fs::read_to_string(&dst).unwrap(), "data");
        assert_eq!(
            fs::read_dir(t.path()).unwrap().count(),
            2,
            "no temporary file left"
        );
    }

    #[test]
    fn steam_library_must_be_one_of_steams() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        let steam = |libs: &[&PathBuf]| Steam {
            root: a.clone(),
            libs: libs.iter().map(|p| p.to_path_buf()).collect(),
            missing_libs: Vec::new(),
            games: BTreeMap::new(),
            tool_dirs: Vec::new(),
        };
        assert_eq!(choose_library(&steam(&[&a]), None).unwrap(), a);
        assert!(choose_library(&steam(&[&a, &b]), None).is_err());
        assert_eq!(choose_library(&steam(&[&a, &b]), Some(&b)).unwrap(), b);
        assert!(choose_library(&steam(&[&a]), Some(&b)).is_err());
        assert!(choose_library(&steam(&[&a]), Some(Path::new("/nonexistent"))).is_err());
    }
}
