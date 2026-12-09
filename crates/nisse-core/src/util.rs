//! Small helpers: time stamps, processes, files.

use std::ffi::{CString, OsStr, OsString};
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

pub static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// Ctrl+C sets a flag instead of killing us, so every command can clean up / roll back.
pub fn install_ctrlc() {
    let _ = ctrlc::set_handler(cancel);
}

/// Ctrl+C cancels, then runs `then` (on the handler's own thread, not in a signal handler).
pub fn install_ctrlc_then(then: impl Fn() + Send + 'static) {
    let _ = ctrlc::set_handler(move || {
        cancel();
        then();
    });
}

pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

/// A new command starts: a cancel of an earlier one doesn't count for it. (A program runs one command
/// at a time.)
pub fn reset_interrupted() {
    INTERRUPTED.store(false, Ordering::SeqCst);
}

/// Cancel the running command, like Ctrl+C does.
pub fn cancel() {
    INTERRUPTED.store(true, Ordering::SeqCst);
}

pub fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

/// Nisse's own folder for logs and similar: ~/.local/state/nisse. A relative XDG_STATE_HOME is
/// ignored, as the XDG spec says.
pub fn state_dir() -> anyhow::Result<PathBuf> {
    let base = match std::env::var_os("XDG_STATE_HOME").map(PathBuf::from) {
        Some(p) if p.is_absolute() => p,
        _ => need_home()?.join(".local/state"),
    };
    Ok(base.join(crate::ui::APP))
}

pub fn is_root() -> bool {
    // SAFETY: geteuid has no preconditions and cannot fail.
    unsafe { libc::geteuid() == 0 }
}

/// True if any live process has exactly this name (like `pgrep -x`, but zombies - processes
/// that already exited and were not reaped yet - don't count).
pub fn process_running(names: &[&str]) -> bool {
    let Ok(rd) = fs::read_dir("/proc") else {
        return false;
    };
    for e in rd.flatten() {
        let file_name = e.file_name();
        if !file_name.as_bytes().iter().all(u8::is_ascii_digit) {
            continue;
        }
        if let Ok(comm) = fs::read_to_string(e.path().join("comm"))
            && names.contains(&comm.trim_end())
            && !is_zombie(&e.path())
        {
            return true;
        }
    }
    false
}

/// /proc/<pid>/stat: "pid (comm) STATE ..." - comm may contain spaces or ')', so split at the last ')'.
fn is_zombie(proc_dir: &Path) -> bool {
    fs::read_to_string(proc_dir.join("stat"))
        .ok()
        .and_then(|s| {
            s.rsplit_once(')')
                .map(|(_, rest)| rest.trim_start().starts_with(['Z', 'X']))
        })
        .unwrap_or(false)
}

pub fn steam_running() -> bool {
    process_running(&["steam", "steamwebhelper"])
}

/// Steam runs each game inside a process of this name.
pub fn steam_game_running() -> bool {
    process_running(&["reaper"]) || wineserver_running()
}

pub fn wineserver_running() -> bool {
    process_running(&["wineserver"])
}

/// Find an executable in PATH.
pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|p| is_executable(p))
}

pub fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(p)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// `path` with `-x` suffixes added until nothing with that name exists.
/// A suffix for a temporary name that no other run, and no other thread of this one, uses:
/// `.part-<process>-<count>`.
pub fn temp_suffix(tag: &str) -> String {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!(".{tag}-{}-{n}", std::process::id())
}

pub fn unique(path: PathBuf) -> PathBuf {
    let mut p = path;
    while p.symlink_metadata().is_ok() {
        let mut s = p.into_os_string();
        s.push("-x");
        p = PathBuf::from(s);
    }
    p
}

pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Linux file names have at most 255 bytes.
const NAME_MAX: usize = 255;
/// What is left of a name that is too long with a suffix; enough room for the longest one.
const SHORTENED: usize = NAME_MAX - 50;

/// Like `with_suffix`, with the name itself shortened if it would get too long.
pub fn with_suffix_short(path: &Path, suffix: &str) -> PathBuf {
    match path.file_name() {
        Some(name) if name.len() + suffix.len() > NAME_MAX => {
            let mut short = shortened(name);
            short.push(suffix);
            path.with_file_name(short)
        }
        _ => with_suffix(path, suffix),
    }
}

/// The start of a long name, not cut inside a character.
fn shortened(name: &OsStr) -> OsString {
    let bytes = name.as_bytes();
    let mut end = bytes.len().min(SHORTENED);
    while end > 0 && end < bytes.len() && bytes[end] & 0b1100_0000 == 0b1000_0000 {
        end -= 1;
    }
    OsStr::from_bytes(&bytes[..end]).to_os_string()
}

/// Is `name` what `with_suffix_short` makes of `of` (possibly with more added at the end)?
pub fn is_suffixed(name: &OsStr, of: &OsStr, suffix: &str) -> bool {
    let starts = |base: &OsStr| {
        let mut want = base.to_os_string();
        want.push(suffix);
        name.as_bytes().starts_with(want.as_bytes())
    };
    starts(of) || (of.len() > SHORTENED && starts(&shortened(of)))
}

fn cstr(p: &Path) -> std::io::Result<CString> {
    CString::new(p.as_os_str().as_bytes()).map_err(std::io::Error::other)
}

/// Rename like `mv -T --no-clobber`: never into a directory and never over anything that
/// exists. The kernel checks and renames in one step (renameat2 with RENAME_NOREPLACE), so
/// nothing that appears in the meantime can get overwritten.
pub fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let exists = || {
        std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{} already exists", to.display()),
        )
    };
    let (f, t) = (cstr(from)?, cstr(to)?);
    // SAFETY: both paths are valid NUL-terminated strings; AT_FDCWD makes them relative to the
    // current directory like rename(2).
    let rc = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            f.as_ptr(),
            libc::AT_FDCWD,
            t.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if rc == 0 {
        return Ok(());
    }
    let err = std::io::Error::last_os_error();
    match err.raw_os_error() {
        Some(libc::EEXIST) => Err(exists()),
        // Filesystem without RENAME_NOREPLACE (some network/FUSE ones): check, then rename.
        Some(libc::EINVAL | libc::ENOSYS) => {
            if to.symlink_metadata().is_ok() {
                return Err(exists());
            }
            fs::rename(from, to)
        }
        _ => Err(err),
    }
}

/// Copy a file and keep its modification time (like Python's shutil.copy2).
pub fn copy_keep_time(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::copy(src, dst)?;
    let meta = fs::metadata(src)?;
    use std::os::unix::fs::MetadataExt;
    let times = [
        libc::timespec {
            tv_sec: meta.atime() as libc::time_t,
            tv_nsec: meta.atime_nsec() as _,
        },
        libc::timespec {
            tv_sec: meta.mtime() as libc::time_t,
            tv_nsec: meta.mtime_nsec() as _,
        },
    ];
    let c = cstr(dst)?;
    // SAFETY: valid NUL-terminated path and a 2-element timespec array, as utimensat requires.
    let rc = unsafe { libc::utimensat(libc::AT_FDCWD, c.as_ptr(), times.as_ptr(), 0) };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Write a folder's entries (new names, renames) to the drive. Best effort: some file systems refuse.
pub fn sync_dir(dir: &Path) {
    let _ = fs::File::open(dir).and_then(|d| d.sync_all());
}

/// Same size and modification time, without reading them: a file copied before with its time kept (as
/// restores and migrations copy). Only `b` must be a plain file.
pub fn same_size_and_time(a: &Path, b: &Path) -> bool {
    match (fs::symlink_metadata(a), fs::symlink_metadata(b)) {
        (Ok(a), Ok(b)) => {
            b.is_file()
                && a.len() == b.len()
                && matches!((a.modified(), b.modified()), (Ok(x), Ok(y)) if x == y)
        }
        _ => false,
    }
}

/// The same contents, read only if size and time don't tell already (a save restored before has its
/// backup's time, so a backup of 8 GB isn't read again just to say "already the same"). Not for checking
/// a copy just made: use `same_file` for that.
pub fn same_contents_quick(a: &Path, b: &Path) -> bool {
    same_size_and_time(a, b) || same_file(a, b)
}

pub fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::metadata(a), fs::metadata(b)) {
        (Ok(ma), Ok(mb)) if ma.len() == mb.len() => same_contents(a, b).unwrap_or(false),
        _ => false,
    }
}

/// Compare piece by piece, so big files don't have to fit into memory.
fn same_contents(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    const PIECE: u64 = 64 * 1024;
    let (mut fa, mut fb) = (fs::File::open(a)?, fs::File::open(b)?);
    let (mut x, mut y) = (Vec::new(), Vec::new());
    loop {
        x.clear();
        y.clear();
        (&mut fa).take(PIECE).read_to_end(&mut x)?;
        (&mut fb).take(PIECE).read_to_end(&mut y)?;
        if x != y {
            return Ok(false);
        }
        if x.is_empty() {
            return Ok(true);
        }
    }
}

/// Free bytes on the filesystem holding `p`.
pub fn free_bytes(p: &Path) -> Option<u64> {
    let c = CString::new(p.as_os_str().as_bytes()).ok()?;
    // SAFETY: statvfs is a plain C struct of numbers, for which all zeros is a valid value.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: the path is NUL-terminated and `st` is a valid place for the result.
    let rc = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    (rc == 0).then(|| st.f_bavail as u64 * st.f_frsize as u64)
}

/// Is the filesystem holding `p` mounted read-only? None if that can't be found out.
pub fn read_only(p: &Path) -> Option<bool> {
    let c = cstr(p).ok()?;
    // SAFETY: statvfs is a plain C struct of numbers, for which all zeros is a valid value.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: the path is NUL-terminated and `st` is a valid place for the result.
    let rc = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    (rc == 0).then_some(st.f_flag & libc::ST_RDONLY != 0)
}

/// How many calendar days ago (here, in local time) this was: 0 today, 1 yesterday. None: never (0) or
/// not a time.
pub fn days_ago(secs: u64) -> Option<i64> {
    let t = chrono::DateTime::from_timestamp(i64::try_from(secs).ok().filter(|&s| s > 0)?, 0)?;
    let then = t.with_timezone(&chrono::Local).date_naive();
    Some((chrono::Local::now().date_naive() - then).num_days())
}

/// A day in the local time zone ("2024-03-18"), from seconds since 1970; None for 0 or a time out of range.
pub fn day(secs: u64) -> Option<String> {
    let t = chrono::DateTime::from_timestamp(i64::try_from(secs).ok().filter(|&s| s > 0)?, 0)?;
    Some(
        t.with_timezone(&chrono::Local)
            .format("%Y-%m-%d")
            .to_string(),
    )
}

/// The day of a time as the run log writes it (RFC 3339, local time with its offset): "2024-03-18". The
/// time's own offset, like the time shown next to it (runlog::short_time).
pub fn log_day(rfc3339: &str) -> Option<String> {
    let t = chrono::DateTime::parse_from_rfc3339(rfc3339).ok()?;
    Some(t.format("%Y-%m-%d").to_string())
}

/// A day ("2024-03-18") in parts, for writing it out in words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayParts {
    /// 0 today, 1 yesterday (local time)
    pub days_ago: i64,
    /// 0 Monday
    pub weekday: usize,
    pub day: u32,
    /// 0 January
    pub month: usize,
    /// None: this year
    pub year: Option<i32>,
}

pub fn day_parts(day: &str) -> Option<DayParts> {
    use chrono::Datelike;
    let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    let today = chrono::Local::now().date_naive();
    Some(DayParts {
        days_ago: (today - d).num_days(),
        weekday: d.weekday().num_days_from_monday() as usize,
        day: d.day(),
        month: d.month0() as usize,
        year: (d.year() != today.year()).then_some(d.year()),
    })
}

pub fn human(bytes: u64) -> String {
    let units = ["B", "K", "M", "G", "T"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes}B")
    } else if v < 10.0 {
        format!("{v:.1}{}", units[i])
    } else {
        format!("{v:.0}{}", units[i])
    }
}

/// ext4 casefold flag ("F" in lsattr). Uses the lsattr/chattr tools (e2fsprogs).
pub fn has_casefold(p: &Path) -> bool {
    Command::new("lsattr")
        .arg("-d")
        .arg(p)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .split_whitespace()
                .next()
                .unwrap_or("")
                .contains('F')
        })
        .unwrap_or(false)
}

/// Turn casefold on for an empty folder. Err = the reason, as chattr gave it.
pub fn set_casefold(p: &Path) -> Result<(), String> {
    let out = Command::new("chattr")
        .arg("+F")
        .arg(p)
        .output()
        .map_err(|e| format!("chattr: {e}"))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if why.is_empty() {
            format!("chattr: {}", out.status)
        } else {
            why
        });
    }
    if !has_casefold(p) {
        return Err("chattr reported no error, but the folder has no F flag".into());
    }
    Ok(())
}

/// The user's home folder from $HOME; None if HOME is missing or not an absolute path (no guessing:
/// Steam, Ludusavi and the logs are all found from here).
pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|h| h.is_absolute())
}

/// Like `home`, with an error to show.
pub fn need_home() -> anyhow::Result<PathBuf> {
    home().ok_or_else(|| crate::msg::Msg::HomeNotSet.into())
}

/// Shorten $HOME to ~ for display.
pub fn tilde(p: &Path) -> String {
    match home() {
        Some(h) if h != Path::new("/") => match p.strip_prefix(&h) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => p.display().to_string(),
        },
        _ => p.display().to_string(),
    }
}

/// Quote a path for a shell command line, for bash and fish: in single quotes, with ' written as
/// '\'' and \ as '\\' (outside the quotes, where both read it the same way; inside single quotes fish
/// treats backslashes specially and bash doesn't).
pub fn shq(p: &Path) -> String {
    let s = p.display().to_string();
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+:,@%".contains(c))
    {
        s
    } else {
        let mut out = String::from("'");
        for c in s.chars() {
            match c {
                '\'' => out.push_str(r"'\''"),
                '\\' => out.push_str(r"'\\'"),
                _ => out.push(c),
            }
        }
        out.push('\'');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_of_logged_times() {
        // the time's own day, whatever the time zone here
        assert_eq!(log_day("2026-12-06T23:30:00+01:00").unwrap(), "2026-12-06");
        assert_eq!(log_day("2026-12-06T00:10:00-08:00").unwrap(), "2026-12-06");
        assert!(log_day("yesterday").is_none());
        let d = day_parts("2020-03-02").unwrap();
        assert_eq!((d.weekday, d.day, d.month, d.year), (0, 2, 2, Some(2020)));
    }
    use std::fs::{File, FileTimes};
    use std::time::{Duration, SystemTime};

    #[test]
    fn long_names() {
        let fits = Path::new("/a/b.txt");
        assert_eq!(with_suffix_short(fits, ".x"), with_suffix(fits, ".x"));
        let name = "東".repeat(84);
        let long = Path::new("/a").join(&name);
        let got = with_suffix_short(&long, ".before-ludusavi-2");
        let short = got.file_name().unwrap();
        assert!(short.len() <= NAME_MAX && short.to_str().is_some());
        assert_eq!(got.parent(), long.parent());
        assert!(is_suffixed(short, OsStr::new(&name), ".before-ludusavi"));
        assert!(!is_suffixed(short, OsStr::new(&name[3..]), ".undone"));
        assert!(!is_suffixed(
            OsStr::new("b.before-x"),
            OsStr::new("a"),
            ".before-x"
        ));
    }

    #[test]
    fn human_sizes() {
        assert_eq!(human(0), "0B");
        assert_eq!(human(1023), "1023B");
        assert_eq!(human(1024), "1.0K");
        assert_eq!(human(1536), "1.5K");
        assert_eq!(human(10 * 1024), "10K");
        assert_eq!(human(5 << 40), "5.0T");
        assert_eq!(human(5000 << 40), "5000T");
    }

    #[test]
    fn shell_quoting() {
        assert_eq!(shq(Path::new("/games/a/b.txt")), "/games/a/b.txt");
        assert_eq!(shq(Path::new("/a b/c")), "'/a b/c'");
        assert_eq!(shq(Path::new("/it's")), r"'/it'\''s'");
        assert_eq!(shq(Path::new(r"/a\b")), r"'/a'\\'b'");
    }

    #[test]
    fn suffixes() {
        assert_eq!(
            with_suffix(Path::new("/a/b.txt"), ".before-x"),
            Path::new("/a/b.txt.before-x")
        );
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("f");
        assert_eq!(unique(p.clone()), p);
        File::create(&p).unwrap();
        assert_eq!(unique(p.clone()), d.path().join("f-x"));
        // a dangling symlink counts as taken too
        std::os::unix::fs::symlink("missing", d.path().join("f-x")).unwrap();
        assert_eq!(unique(p), d.path().join("f-x-x"));
    }

    #[test]
    fn tilde_shortens_home_only() {
        let h = home().unwrap_or_else(|| "/".into());
        if h != Path::new("/") {
            assert_eq!(tilde(&h.join("x/y")), "~/x/y");
        }
        assert_eq!(
            tilde(Path::new("/nonexistent-root/x")),
            "/nonexistent-root/x"
        );
    }

    #[test]
    fn rename_never_overwrites() {
        let d = tempfile::tempdir().unwrap();
        let (a, b, c) = (d.path().join("a"), d.path().join("b"), d.path().join("c"));
        fs::write(&a, "A").unwrap();
        fs::write(&b, "B").unwrap();

        let e = rename(&a, &b).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&a).unwrap(), "A");
        assert_eq!(fs::read_to_string(&b).unwrap(), "B");

        fs::create_dir(&c).unwrap(); // an empty folder must not be replaced either
        assert!(rename(&a, &c).is_err());
        assert!(c.is_dir());

        let free = d.path().join("free");
        rename(&a, &free).unwrap();
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(&free).unwrap(), "A");
    }

    #[test]
    fn copy_keeps_modification_time() {
        let d = tempfile::tempdir().unwrap();
        let (src, dst) = (d.path().join("src"), d.path().join("dst"));
        fs::write(&src, "save").unwrap();
        let old = SystemTime::UNIX_EPOCH + Duration::new(1_600_000_000, 123_456_789);
        File::options()
            .write(true)
            .open(&src)
            .unwrap()
            .set_times(FileTimes::new().set_modified(old))
            .unwrap();
        copy_keep_time(&src, &dst).unwrap();
        assert_eq!(fs::read_to_string(&dst).unwrap(), "save");
        assert_eq!(fs::metadata(&dst).unwrap().modified().unwrap(), old);
    }

    #[test]
    fn temp_names_differ_within_one_run() {
        let (a, b) = (temp_suffix("part"), temp_suffix("part"));
        assert_ne!(a, b);
        assert!(a.starts_with(&format!(".part-{}-", std::process::id())));
    }

    #[test]
    fn quick_compare_trusts_size_and_time() {
        let d = tempfile::tempdir().unwrap();
        let (a, b, c) = (d.path().join("a"), d.path().join("b"), d.path().join("c"));
        fs::write(&a, "save 1").unwrap();
        copy_keep_time(&a, &b).unwrap();
        assert!(same_size_and_time(&a, &b) && same_contents_quick(&a, &b));
        // other time: read and compared
        fs::write(&c, "save 1").unwrap();
        let old = fs::File::options().write(true).open(&c).unwrap();
        old.set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();
        assert!(!same_size_and_time(&a, &c) && same_contents_quick(&a, &c));
        fs::write(&c, "save 2").unwrap();
        assert!(!same_contents_quick(&a, &c));
        assert!(!same_contents_quick(&a, &d.path().join("gone")));
    }

    #[test]
    fn same_file_compares_contents() {
        let d = tempfile::tempdir().unwrap();
        let p = |n: &str| d.path().join(n);
        fs::write(p("a"), "abc").unwrap();
        fs::write(p("b"), "abc").unwrap();
        fs::write(p("c"), "abd").unwrap();
        fs::write(p("e"), "abcd").unwrap();
        assert!(same_file(&p("a"), &p("b")));
        assert!(!same_file(&p("a"), &p("c")));
        assert!(!same_file(&p("a"), &p("e")));
        assert!(!same_file(&p("a"), &p("missing")));
        // longer than one piece, different only at the very end
        let mut big = vec![7u8; 200_000];
        fs::write(p("big1"), &big).unwrap();
        fs::write(p("big2"), &big).unwrap();
        assert!(same_file(&p("big1"), &p("big2")));
        *big.last_mut().unwrap() = 8;
        fs::write(p("big2"), &big).unwrap();
        assert!(!same_file(&p("big1"), &p("big2")));
    }

    #[test]
    fn finds_own_process_by_name() {
        let me = fs::read_to_string("/proc/self/comm").unwrap();
        assert!(process_running(&[me.trim_end()]));
        assert!(!process_running(&["nisse-no-such-process"]));
    }
}
