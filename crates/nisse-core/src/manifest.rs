//! Ludusavi manifest: which files a game saves, their tags, and the game's Steam AppIDs.

use crate::msg::Msg;
use anyhow::{Context, Result, bail};
use regex::Regex;
use serde::Deserialize;
use serde::de::{Deserializer, MapAccess, Visitor};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::marker::PhantomData;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::Duration;

/// A YAML mapping read in file order (the order decides ties, like Python dicts).
pub struct Ordered<T>(pub Vec<(String, T)>);

impl<T> Default for Ordered<T> {
    fn default() -> Self {
        Ordered(Vec::new())
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Ordered<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Ordered<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a mapping")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut a: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut v = Vec::new();
                while let Some((k, val)) = a.next_entry::<String, T>()? {
                    v.push((k, val));
                }
                Ok(Ordered(v))
            }
            fn visit_unit<E>(self) -> std::result::Result<Self::Value, E> {
                Ok(Ordered(Vec::new()))
            }
        }
        d.deserialize_map(V(PhantomData))
    }
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct When {
    pub os: Option<String>,
    pub store: Option<String>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Rule {
    pub tags: Vec<String>,
    pub when: Vec<Option<When>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawSteam {
    id: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawIds {
    steam_extra: Vec<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawGame {
    files: Option<Ordered<Option<Rule>>>,
    steam: Option<RawSteam>,
    id: Option<RawIds>,
}

pub struct ManifestGame {
    pub files: Vec<(String, Rule)>,
    pub steam_ids: Vec<u64>,
}

impl From<Option<RawGame>> for ManifestGame {
    fn from(g: Option<RawGame>) -> Self {
        let g = g.unwrap_or_default();
        let files = g
            .files
            .unwrap_or_default()
            .0
            .into_iter()
            .map(|(k, r)| (k, r.unwrap_or_default()))
            .collect();
        let mut steam_ids: Vec<u64> = g.steam.and_then(|s| s.id).into_iter().collect();
        steam_ids.extend(g.id.map(|i| i.steam_extra).unwrap_or_default());
        ManifestGame { files, steam_ids }
    }
}

/// One game of the file: where its text is, and the game once read.
struct Entry {
    at: Range<usize>,
    game: OnceLock<Option<ManifestGame>>,
}

pub struct Manifest {
    pub path: PathBuf,
    /// The file's text; a game's part of it is read when the game is first asked for.
    text: String,
    games: HashMap<String, Entry>,
    /// Compiled patterns, so each is built once and not again for every file.
    regexes: Mutex<HashMap<String, Regex>>,
}

pub const MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml";

/// A manifest Nisse downloaded itself is downloaded again when it is older than this.
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Nisse's own copy of the manifest, in the user's cache folder (not /tmp, where other users could
/// put a file of that name). A relative XDG_CACHE_HOME is ignored, as the XDG spec says.
fn cache_file() -> Result<PathBuf> {
    let base = match std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from) {
        Some(p) if p.is_absolute() => p,
        _ => crate::util::need_home()?.join(".cache"),
    };
    Ok(base.join("nisse/ludusavi-manifest.yaml"))
}

fn curl(dst: &Path) -> bool {
    std::process::Command::new("curl")
        .args(["-fsSL", "--proto", "=https", "-o"])
        .arg(dst)
        .arg(MANIFEST_URL)
        .status()
        .is_ok_and(|s| s.success())
}

/// Make sure `file` exists and isn't too old. `download` writes to a temporary name that only
/// replaces `file` once complete; if it fails, an older `file` is still used. False = no file.
fn refresh(file: &Path, download: impl Fn(&Path) -> bool) -> bool {
    let age = std::fs::metadata(file)
        .and_then(|m| m.modified())
        .ok()
        .map(|t| t.elapsed().unwrap_or_default());
    if age.is_some_and(|a| a < MAX_AGE) {
        return true;
    }
    fetch(file, download, |_| true) || age.is_some()
}

/// Download `file` anew; it replaces the old one only if it is complete and `good`.
fn fetch(file: &Path, download: impl Fn(&Path) -> bool, good: impl Fn(&Path) -> bool) -> bool {
    let part = crate::util::with_suffix(file, &crate::util::temp_suffix("part"));
    let done = file
        .parent()
        .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
        && download(&part)
        && std::fs::metadata(&part).is_ok_and(|m| m.len() > 0)
        && good(&part)
        && std::fs::rename(&part, file).is_ok();
    if !done {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// Download Nisse's own copy of the game save database now, whatever its age. Only a copy that can be
/// read replaces the one there is.
pub fn update() -> Result<PathBuf> {
    let file = cache_file()?;
    if !fetch(&file, curl, Manifest::readable) {
        bail!(Msg::ManifestNotUpdated);
    }
    Ok(file)
}

/// Which game save database would be used, without downloading one: where it is, how old, and whether
/// it is Nisse's own copy (which Nisse downloads again when it is older than a week).
pub fn which() -> Option<(PathBuf, Duration, bool)> {
    let home = crate::util::home()?;
    let theirs = [
        home.join(".config/ludusavi/manifest.yaml"),
        home.join(".var/app/com.github.mtkennerly.ludusavi/config/ludusavi/manifest.yaml"),
    ];
    let own = cache_file().ok();
    let found = theirs.into_iter().map(|p| (p, false));
    let mut found = found.chain(own.map(|p| (p, true)));
    found.find_map(|(p, own)| {
        let age = std::fs::metadata(&p)
            .ok()?
            .modified()
            .ok()?
            .elapsed()
            .unwrap_or_default();
        Some((p, age, own))
    })
}

impl Manifest {
    /// The manifest to use: `explicit`, else Ludusavi's own copy, else one Nisse downloads.
    pub fn locate(explicit: Option<&Path>) -> Result<PathBuf> {
        if let Some(p) = explicit {
            return Ok(p.to_path_buf());
        }
        let home = crate::util::need_home()?;
        for p in [
            home.join(".config/ludusavi/manifest.yaml"),
            home.join(".var/app/com.github.mtkennerly.ludusavi/config/ludusavi/manifest.yaml"),
        ] {
            if p.is_file() {
                return Ok(p);
            }
        }
        let p = cache_file()?;
        if !refresh(&p, curl) {
            bail!(Msg::ManifestNotFound);
        }
        Ok(p)
    }

    /// Read the file. Ludusavi's has ~50,000 games and a backup a few of them, so only where each game's
    /// entry starts is noted here, and a game is read when it is first asked for (reading all at once took
    /// 0.4 s and 340 MB at its peak). A file written in a style this doesn't know is read in full.
    pub fn load(path: &Path) -> Result<Manifest> {
        let text =
            std::fs::read_to_string(path).with_context(|| Msg::Reading { file: path.into() })?;
        let mut text = text;
        let games = match entries(&text) {
            Some(entries) => entries
                .into_iter()
                .map(|(name, at)| {
                    (
                        name,
                        Entry {
                            at,
                            game: OnceLock::new(),
                        },
                    )
                })
                .collect(),
            None => {
                let raw: HashMap<String, Option<RawGame>> = serde_norway::from_str(&text)
                    .with_context(|| Msg::Parsing { file: path.into() })?;
                text = String::new(); // every game is read already
                raw.into_iter()
                    .map(|(name, g)| {
                        let game = OnceLock::from(Some(ManifestGame::from(g)));
                        (name, Entry { at: 0..0, game })
                    })
                    .collect()
            }
        };
        Ok(Manifest {
            path: path.to_path_buf(),
            text,
            games,
            regexes: Mutex::default(),
        })
    }

    /// The whole file can be read (for a download, before it replaces the copy there is).
    pub fn readable(path: &Path) -> bool {
        std::fs::read_to_string(path)
            .is_ok_and(|t| serde_norway::from_str::<HashMap<String, Option<RawGame>>>(&t).is_ok())
    }

    /// How many games the file has.
    pub fn len(&self) -> usize {
        self.games.len()
    }

    pub fn is_empty(&self) -> bool {
        self.games.is_empty()
    }

    /// The names of all its games.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.games.keys().map(String::as_str)
    }

    /// A game, by its name as Ludusavi writes it. None: not in the file, or its entry can't be read
    /// (said once as a warning: reading the whole file at the start would have stopped there).
    pub fn game(&self, name: &str) -> Option<&ManifestGame> {
        let e = self.games.get(name)?;
        e.game
            .get_or_init(|| {
                let text = self.text.get(e.at.clone()).unwrap_or_default();
                match serde_norway::from_str::<HashMap<String, Option<RawGame>>>(text) {
                    Ok(raw) => raw.into_values().next().map(ManifestGame::from),
                    Err(error) => {
                        crate::ui::warn(Msg::ManifestGameUnreadable {
                            game: name.to_string(),
                            file: self.path.as_path().into(),
                            error: error.to_string(),
                        });
                        None
                    }
                }
            })
            .as_ref()
    }

    fn regex(&self, pattern: String) -> Option<Regex> {
        let mut cache = self.regexes.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(re) = cache.get(&pattern) {
            return Some(re.clone());
        }
        let re = Regex::new(&pattern).ok()?;
        cache.insert(pattern, re.clone());
        Some(re)
    }

    /// Where in a Windows path (at which "/") a rule matches, and the length of the matching part.
    ///
    /// `rx` is the rule's part after the placeholder as a regex, `rest` the same as written. What
    /// comes before the match must look like the placeholder's folder. A folder that may be anywhere
    /// (Documents, Steam) counts as found where it has its usual name; otherwise at the first
    /// match, but only for rules that name something: a bare wildcard would match anywhere.
    fn find(&self, rx: &str, rest: &str, placeholder: &str, path: &str) -> Option<(usize, usize)> {
        let re = self.regex(format!(r"(?i)^/({rx})(/.*)?$"))?;
        let mut hits = path.match_indices('/').filter_map(|(i, _)| {
            let len = re.captures(&path[i..])?.get(1)?.len();
            Some((i, len))
        });
        let looks_like = |hint: &str, i: usize| {
            self.regex(format!("(?i){hint}"))
                .is_some_and(|h| h.is_match(&path[..i]))
        };
        let hint = match placeholder {
            "<base>" => Some(r"/steamapps/common$"),
            _ => pfx_hint(placeholder),
        };
        if let Some(hint) = hint {
            return hits.find(|(i, _)| looks_like(hint, *i));
        }
        let usual = match placeholder {
            "<winDocuments>" => r"/(My )?Documents$",
            _ => r"/Steam$",
        };
        let hits: Vec<_> = hits.collect();
        if let Some(hit) = hits.iter().find(|(i, _)| looks_like(usual, *i)) {
            return Some(*hit);
        }
        let names_something = !rest.starts_with("**")
            && rest.split('/').any(|part| {
                part.contains(|c: char| c.is_alphanumeric()) && !part.starts_with(['<', '*'])
            });
        hits.into_iter().next().filter(|_| names_something)
    }

    pub fn steam_ids(&self, name: &str) -> &[u64] {
        self.game(name)
            .map(|g| g.steam_ids.as_slice())
            .unwrap_or(&[])
    }

    pub(crate) fn windows_rules<'a>(
        &'a self,
        name: &str,
    ) -> impl Iterator<Item = (&'a str, &'a Rule)> + 'a {
        self.game(name)
            .into_iter()
            .flat_map(|g| g.files.iter())
            .filter_map(|(p, r)| {
                let whens: Vec<When> = if r.when.is_empty() {
                    vec![When::default()]
                } else {
                    r.when
                        .iter()
                        .map(|w| w.clone().unwrap_or_default())
                        .collect()
                };
                whens
                    .iter()
                    .any(|w| matches!(w.os.as_deref(), None | Some("windows")))
                    .then_some((p.as_str(), r))
            })
    }

    /// Does the game have any rule that applies on Windows?
    pub fn has_files(&self, name: &str) -> bool {
        self.windows_rules(name).next().is_some()
    }

    /// Does any rule that applies on Windows have the "save" tag?
    pub fn has_save_tags(&self, name: &str) -> bool {
        self.windows_rules(name)
            .any(|(_, r)| r.tags.iter().any(|t| t == "save"))
    }

    /// Where a backed-up Windows file belongs inside the prefix, using the game's manifest rules.
    /// Works even if Documents/AppData were moved to another drive on Windows.
    /// None for a path with ".." in it: a real backup has none, and it could leave the prefix.
    pub fn target(
        &self,
        name: &str,
        win_path: &str,
        prefix: &Path,
        installdir: &str,
    ) -> Option<(PathBuf, Msg)> {
        if win_path.split(['/', '\\']).any(|part| part == "..") {
            return None;
        }
        let mut best: Option<(usize, PathBuf, Msg)> = None;
        for (pattern, _) in self.windows_rules(name) {
            let Some(c) = PLACEHOLDER_HEAD.captures(pattern) else {
                continue;
            };
            let (ph, rest) = (c.get(1).unwrap().as_str(), c.get(2).unwrap().as_str());
            let Some(base) = pfx_path(ph) else { continue };
            let Some(rx) = rest_regex(rest, installdir) else {
                continue;
            };
            let Some((start, len)) = self.find(&rx, rest, ph, win_path) else {
                continue;
            };
            let tail = &win_path[start + 1..];
            if best.as_ref().is_none_or(|b| len > b.0) {
                best = Some((
                    len,
                    prefix.join(base).join(tail),
                    Msg::PlaceManifest { rule: ph.into() },
                ));
            }
        }
        best.map(|(_, p, why)| (p, why))
    }

    /// Where a file belongs that was in a folder moved to another drive. People move a game's folder there
    /// and leave a link in its old place, and Ludusavi notes where the link leads. So only the last folders
    /// of a rule are in the path: "T:/Games/My Game/Saves/1.sav" for "<winDocuments>/Studio/My Game/Saves".
    ///
    /// The whole rule has to be there, or at least `MOVED_NAMES` of its names with only plain folder names
    /// missing before them. The rule with the longest match counts; None if two of those lead to different
    /// places. Never for a path on C:, which has a place of its own.
    pub(crate) fn moved(&self, name: &str, win_path: &str, installdir: &str) -> Option<Moved<'_>> {
        let on_other_drive = OTHER_DRIVE.is_match(win_path);
        if !on_other_drive || win_path.split('/').any(|part| part == "..") {
            return None;
        }
        let mut best: Option<(usize, Moved)> = None;
        let mut unclear = false;
        for (pattern, rule) in self.windows_rules(name) {
            let Some(c) = PLACEHOLDER_HEAD.captures(pattern) else {
                continue;
            };
            let (ph, rest) = (c.get(1).unwrap().as_str(), c.get(2).unwrap().as_str());
            let Some(base) = pfx_path(ph) else { continue };
            let Some((missing, start, len)) = self.end_of_rule(rest, win_path, installdir) else {
                continue;
            };
            let place = base.join(missing).join(&win_path[start + 1..]);
            match &best {
                Some((l, _)) if len < *l => continue,
                Some((l, b)) if len == *l => {
                    // Windows ignores case, and so do the folders in a prefix
                    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
                    unclear |= lower(&b.place) != lower(&place);
                    continue;
                }
                _ => {}
            }
            unclear = false;
            let moved = Moved {
                place,
                ph,
                pattern,
                rule,
            };
            best = Some((len, moved));
        }
        best.filter(|_| !unclear).map(|(_, m)| m)
    }

    /// The longest end of a rule that is in this path: the rule's folders that are missing before it, at
    /// which "/" of the path it starts, and its length there.
    fn end_of_rule<'a>(
        &self,
        rest: &'a str,
        path: &str,
        installdir: &str,
    ) -> Option<(&'a str, usize, usize)> {
        let is_name = |part: &str| {
            !part.contains(['<', '*', '?']) && part.contains(|c: char| c.is_alphanumeric())
        };
        let mut from = 0;
        loop {
            let end = &rest[from..];
            let first = end.split('/').next()?;
            // a missing folder has to be known by name, and so does the first one that is there
            if !is_name(first)
                || (from > 0 && end.split('/').filter(|p| is_name(p)).count() < MOVED_NAMES)
            {
                return None;
            }
            let re = self.regex(format!(r"(?i)^/({})(/.*)?$", rest_regex(end, installdir)?))?;
            let hit = path.match_indices('/').find_map(|(i, _)| {
                let len = re.captures(&path[i..])?.get(1)?.len();
                Some((&rest[..from], i, len))
            });
            if hit.is_some() {
                return hit;
            }
            from += first.len() + 1;
            if from >= rest.len() {
                return None;
            }
        }
    }

    /// Tags ("save", "config") of the manifest rule that best matches this backed-up Windows file,
    /// or None if no Windows rule of the game matches.
    pub fn file_tags(
        &self,
        name: &str,
        win_path: &str,
        installdir: &str,
    ) -> Option<HashSet<String>> {
        let (_, rule) = self.file_rule(name, win_path, installdir)?;
        Some(rule.tags.iter().cloned().collect())
    }

    /// The Windows rule that best matches this backed-up file, with its pattern.
    pub(crate) fn file_rule(
        &self,
        name: &str,
        win_path: &str,
        installdir: &str,
    ) -> Option<(&str, &Rule)> {
        let p = win_path.replace('\\', "/");
        let mut best: Option<(usize, (&str, &Rule))> = None;
        for (pattern, rule) in self.windows_rules(name) {
            let Some(c) = PLACEHOLDER_HEAD.captures(pattern) else {
                continue;
            };
            let (ph, rest) = (c.get(1).unwrap().as_str(), c.get(2).unwrap().as_str());
            if !(pfx_dir(ph).is_some() || ph == "<root>" || ph == "<base>") {
                continue;
            }
            let Some(mut rx) = rest_regex(rest, installdir) else {
                continue;
            };
            if ph == "<base>" {
                if installdir.is_empty() {
                    continue;
                }
                rx = format!("{}/{}", regex::escape(installdir), rx);
            }
            let Some((_, len)) = self.find(&rx, rest, ph, &p) else {
                continue;
            };
            if best.as_ref().is_none_or(|b| len > b.0) {
                best = Some((len, (pattern, rule)));
            }
        }
        best.map(|(_, rule)| rule)
    }
}

/// Where a file from a folder on another drive belongs (`Manifest::moved`).
pub(crate) struct Moved<'a> {
    /// Below the prefix.
    pub place: PathBuf,
    /// The rule's placeholder.
    pub ph: &'a str,
    pub pattern: &'a str,
    pub rule: &'a Rule,
}

/// How many names of a rule a path must have when the rule's first folders are missing. One alone
/// ("Saves") could be any folder.
const MOVED_NAMES: usize = 2;

static OTHER_DRIVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[ABD-Zabd-z]:/").unwrap());

pub(crate) static PLACEHOLDER_HEAD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(<[A-Za-z]+>)/(.+)$").unwrap());
static PATTERN_PARTS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[A-Za-z]+>|\*\*/|\*\*|\*|\?").unwrap());

/// Where each Ludusavi placeholder lives inside a Proton prefix (U = drive_c/users/steamuser, C = drive_c).
fn pfx_dir(ph: &str) -> Option<&'static str> {
    Some(match ph {
        "<home>" => "U",
        "<winDocuments>" => "U/Documents",
        "<winAppData>" => "U/AppData/Roaming",
        "<winLocalAppData>" => "U/AppData/Local",
        "<winLocalAppDataLow>" => "U/AppData/LocalLow",
        "<winPublic>" => "C/users/Public",
        "<winProgramData>" => "C/ProgramData",
        "<winDir>" => "C/windows",
        _ => return None,
    })
}

/// The same as a path below the prefix.
fn pfx_path(ph: &str) -> Option<PathBuf> {
    let dir = pfx_dir(ph)?;
    let (base, rest) = match dir.strip_prefix('U') {
        Some(rest) => ("drive_c/users/steamuser", rest),
        None => ("drive_c", dir.trim_start_matches('C')),
    };
    Some(Path::new(base).join(rest.trim_start_matches('/')))
}

/// What the Windows path just before the matched part must look like (None = anything,
/// e.g. a Documents folder moved to another drive).
fn pfx_hint(ph: &str) -> Option<&'static str> {
    match ph {
        "<home>" => Some(r"^[A-Za-z]:/Users/[^/]+$"),
        "<winAppData>" => Some(r"/AppData/Roaming$"),
        "<winLocalAppData>" => Some(r"/AppData/Local$"),
        "<winLocalAppDataLow>" => Some(r"/AppData/LocalLow$"),
        "<winPublic>" => Some(r"^[A-Za-z]:/Users/Public$"),
        "<winProgramData>" => Some(r"^[A-Za-z]:/ProgramData$"),
        "<winDir>" => Some(r"^[A-Za-z]:/Windows$"),
        _ => None,
    }
}

/// Each game's name and where its entry is in a Ludusavi manifest's text: a game starts at a line that
/// isn't indented. None: a style Ludusavi doesn't write (then the file is read in full).
fn entries(text: &str) -> Option<Vec<(String, Range<usize>)>> {
    let mut starts: Vec<(String, usize)> = Vec::new();
    let mut pos = 0;
    for line in text.split_inclusive('\n') {
        let start = pos;
        pos += line.len();
        let bare = line.trim_end_matches(['\n', '\r']);
        match bare.bytes().next() {
            None | Some(b' ' | b'#') => continue,
            _ if bare == "---" && starts.is_empty() => continue,
            _ => starts.push((top_key(bare)?, start)),
        }
    }
    if starts.is_empty() {
        return None;
    }
    let ends = starts.iter().skip(1).map(|(_, s)| *s).chain([text.len()]);
    let out: Vec<_> = starts
        .iter()
        .zip(ends)
        .map(|((name, start), end)| (name.clone(), *start..end))
        .collect();
    let mut names: HashSet<&str> = HashSet::new();
    out.iter().all(|(n, _)| names.insert(n)).then_some(out)
}

/// The key of a not-indented line ("Hades:", "\"Abha \\\"Light\\\"\": {}"). None: written in another style.
fn top_key(line: &str) -> Option<String> {
    if let Some(rest) = line.strip_prefix('"') {
        let mut escaped = false;
        let end = rest.char_indices().find_map(|(i, c)| {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => return Some(i),
                _ => {}
            }
            None
        })?;
        let after = &rest[end + 1..];
        if !(after == ":" || after.starts_with(": ")) {
            return None;
        }
        let raw = &rest[..end];
        return if raw.contains('\\') {
            serde_norway::from_str(&line[..end + 2]).ok()
        } else {
            Some(raw.to_string())
        };
    }
    // a plain name: YAML's signs can't start one, except "-", "?" and ":" right before more text
    let mut chars = line.chars();
    let (first, second) = (chars.next()?, chars.next());
    let sign = "-?:,[]{}#&*!|>'%@`".contains(first);
    if sign && !("-?:".contains(first) && second.is_some_and(|c| !c.is_whitespace())) {
        return None;
    }
    let end = line
        .find(": ")
        .or_else(|| line.ends_with(':').then(|| line.len() - 1))?;
    let key = &line[..end];
    // " #" starts a comment; a space before the colon would be dropped by YAML
    (!key.contains(" #") && !key.ends_with(char::is_whitespace)).then(|| key.to_string())
}

/// Manifest path pattern (after the leading placeholder) -> regex, or None if it uses a
/// placeholder we can't map.
pub fn rest_regex(rest: &str, installdir: &str) -> Option<String> {
    let mut out = String::new();
    let mut last = 0;
    for m in PATTERN_PARTS.find_iter(rest) {
        out.push_str(&regex::escape(&rest[last..m.start()]));
        last = m.end();
        out.push_str(&match m.as_str() {
            "<storeUserId>" | "<osUserName>" => r"[^/]+".to_string(),
            "<storeGameId>" => r"\d+".to_string(),
            "<game>" if !installdir.is_empty() => regex::escape(installdir),
            "<game>" => r"[^/]+".to_string(),
            // A whole "**" part also matches no folder at all, as in Ludusavi (globetter crate).
            "**/" if rest[..m.start()].is_empty() || rest[..m.start()].ends_with('/') => {
                "(?:.*/)?".to_string()
            }
            "**/" => ".*/".to_string(),
            "**" => ".*".to_string(),
            "*" => "[^/]*".to_string(),
            "?" => "[^/]".to_string(),
            _ => return None,
        });
    }
    out.push_str(&regex::escape(&rest[last..]));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(yaml: &str) -> Manifest {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("m.yaml");
        std::fs::write(&p, yaml).unwrap();
        Manifest::load(&p).unwrap()
    }

    #[test]
    fn games_read_one_by_one() {
        let yaml = "---\n# a comment\nHades:\n  steam:\n    id: 1145360\n\"Abha \\\"Light\\\"\":\n  steam:\n    id: 7\n-Dash-: {}\nEmpty:\nLast Game:\n  files:\n    <base>/s.sav:\n      tags:\n        - save\n";
        let m = manifest(yaml);
        assert_eq!(m.len(), 5);
        let lazy = |m: &Manifest| {
            m.games
                .values()
                .all(|e| !e.at.is_empty() && e.game.get().is_none())
        };
        assert!(lazy(&m), "read game by game, not in full");
        assert_eq!(m.steam_ids("Hades"), [1145360]);
        assert_eq!(
            m.steam_ids("Abha \"Light\""),
            [7],
            "escaped quotes in a name"
        );
        assert!(m.game("-Dash-").is_some() && m.game("Empty").is_some());
        assert!(m.has_save_tags("Last Game"));
        assert!(m.game("Nope").is_none());

        // a damaged entry: only that game is left out (with a warning), the others still read
        let m = manifest("Broken:\n  files: [\nHades:\n  steam:\n    id: 1145360\n");
        assert!(lazy(&m));
        assert!(m.game("Broken").is_none());
        assert_eq!(m.steam_ids("Hades"), [1145360]);

        // styles Ludusavi doesn't write: read in full, same answers
        for odd in [
            "'Single': {}\n",
            "? Long\n: {}\n",
            "Hades:\n  steam:\n    id: 1\n",
        ] {
            let text = format!("{yaml}{odd}");
            assert_eq!(entries(&text), None, "{odd}");
        }
        let m = manifest(&format!("{yaml}'Single': {{}}\n"));
        assert!(
            m.text.is_empty(),
            "the text isn't kept when every game is read"
        );
        assert!(
            m.games
                .values()
                .all(|e| e.at.is_empty() && e.game.get().is_some())
        );
        assert_eq!(m.steam_ids("Abha \"Light\""), [7]);
        assert_eq!(m.len(), 6);
    }

    #[test]
    fn plain_and_quoted_names() {
        assert_eq!(top_key("Hades:").as_deref(), Some("Hades"));
        assert_eq!(top_key("Hades: {}").as_deref(), Some("Hades"));
        assert_eq!(top_key("$1 Ride:").as_deref(), Some("$1 Ride"));
        assert_eq!(
            top_key("(Buried Tapes) The Cleaner:").as_deref(),
            Some("(Buried Tapes) The Cleaner")
        );
        assert_eq!(top_key("\"! Bastard !\":").as_deref(), Some("! Bastard !"));
        assert_eq!(
            top_key(r#""a \"b\" \\ c": {}"#).as_deref(),
            Some(r#"a "b" \ c"#)
        );
        assert_eq!(top_key("-Dash-:").as_deref(), Some("-Dash-"));
        for odd in [
            "- item",
            "'single':",
            "&anchor x:",
            "Name #c:",
            "\"open:",
            "Spaced :",
            "no colon",
        ] {
            assert_eq!(top_key(odd), None, "{odd}");
        }
    }

    #[test]
    fn rest_regex_placeholders() {
        assert_eq!(
            rest_regex("a/<storeUserId>/*.sav", "").unwrap(),
            r"a/[^/]+/[^/]*\.sav"
        );
        assert_eq!(rest_regex("<game>/x", "My Game").unwrap(), r"My Game/x");
        assert!(rest_regex("<xdgData>/x", "").is_none());
        let full = |p: &str| Regex::new(&format!("^{}$", rest_regex(p, "").unwrap())).unwrap();
        let re = full("a/**/s.sav");
        assert!(re.is_match("a/s.sav") && re.is_match("a/b/s.sav") && re.is_match("a/b/c/s.sav"));
        assert!(!re.is_match("a/xs.sav") && !re.is_match("as.sav"));
        assert!(full("**/s.sav").is_match("s.sav"));
        assert!(!full("a**/s.sav").is_match("as.sav"));
        assert!(full("a/**").is_match("a/b/c"));
    }

    #[test]
    fn target_and_tags() {
        let m = manifest(
            r#"
"Sherlock":
  files:
    "<winDocuments>/My Games/SH/SH7Game": {tags: [save], when: [{os: windows}]}
    "<winDocuments>/My Games/SH/SH7Game/Config": {tags: [config], when: [{os: windows}]}
    "<home>/Library/x": {tags: [save], when: [{os: mac}]}
  steam: {id: 241260}
  id: {steamExtra: [5]}
"PW":
  files:
    "<root>/userdata/<storeUserId>/787480/remote/systemdata": {tags: [config], when: [{store: steam}]}
"#,
        );
        assert_eq!(m.steam_ids("Sherlock"), &[241260, 5]);
        let pfx = Path::new("/p/pfx");
        let (t, why) = m
            .target(
                "Sherlock",
                "D:/OneDrive/Documents/my games/SH/SH7Game/1.sav",
                pfx,
                "",
            )
            .unwrap();
        assert_eq!(
            t,
            PathBuf::from("/p/pfx/drive_c/users/steamuser/Documents/my games/SH/SH7Game/1.sav")
        );
        assert_eq!(why.to_string(), "[manifest <winDocuments>]");
        let tags = m
            .file_tags(
                "Sherlock",
                "C:/Users/x/Documents/My Games/SH/SH7Game/Config/a.ini",
                "",
            )
            .unwrap();
        assert!(tags.contains("config") && !tags.contains("save"));
        assert!(
            m.file_tags("PW", "C:/Steam/userdata/1/787480/remote/systemdata", "")
                .unwrap()
                .contains("config")
        );
        assert!(!m.has_save_tags("PW") && m.has_save_tags("Sherlock") && m.has_files("PW"));
    }

    #[test]
    fn every_windows_folder_has_its_place() {
        let m = manifest(
            r#"
"G":
  files:
    "<home>/a": {}
    "<winDocuments>/b": {}
    "<winAppData>/c": {}
    "<winLocalAppData>/d": {}
    "<winLocalAppDataLow>/e": {}
    "<winPublic>/f": {}
    "<winProgramData>/g": {}
    "<winDir>/h": {}
    "<home>/linux-only": {when: [{os: linux}]}
"#,
        );
        let place = |win: &str| {
            m.target("G", win, Path::new("/p"), "")
                .map(|(t, _)| t.display().to_string())
        };
        let user = "/p/drive_c/users/steamuser";
        for (win, linux) in [
            ("C:/Users/alex/a/1", format!("{user}/a/1")),
            (
                "C:/Users/alex/Documents/b/1",
                format!("{user}/Documents/b/1"),
            ),
            ("E:/Moved/b/1", format!("{user}/Documents/b/1")),
            (
                "C:/Users/alex/AppData/Roaming/c/1",
                format!("{user}/AppData/Roaming/c/1"),
            ),
            (
                "C:/Users/alex/AppData/Local/d/1",
                format!("{user}/AppData/Local/d/1"),
            ),
            (
                "C:/Users/alex/AppData/LocalLow/e/1",
                format!("{user}/AppData/LocalLow/e/1"),
            ),
            ("C:/Users/Public/f/1", "/p/drive_c/users/Public/f/1".into()),
            ("C:/ProgramData/g/1", "/p/drive_c/ProgramData/g/1".into()),
            ("C:/Windows/h/1", "/p/drive_c/windows/h/1".into()),
        ] {
            assert_eq!(place(win), Some(linux), "{win}");
        }
        // Right folder name in the wrong place, another system's rule, unknown game
        assert_eq!(place("C:/Other/d/1"), None);
        assert_eq!(place("C:/Users/alex/linux-only"), None);
        assert!(
            m.target("No", "C:/Windows/h/1", Path::new("/p"), "")
                .is_none()
        );
    }

    #[test]
    fn a_folder_moved_to_another_drive() {
        let m = manifest(
            r#"
"G":
  files:
    "<winLocalAppData>/Studio/My Game/Profiles/Public/Saves": {tags: [save], when: [{os: windows}]}
    "<winLocalAppData>/Studio/My Game/settings.ini": {tags: [config]}
    "<winLocalAppData>/Old Studio/My Game/Profiles": {tags: [config]}
    "<home>/Studio/My Game/Profiles/Public/Saves/Mac": {tags: [save], when: [{os: mac}]}
"Twice":
  files:
    "<winAppData>/Studio/Other Game/Saves": {tags: [save]}
    "<winLocalAppData>/Studio/Other Game/Saves": {tags: [save]}
"Case": {files: {"<winAppData>/Studio/Fourth Game/Saves": {tags: [save]}, "<winAppData>/studio/fourth game/saves": {tags: [save]}}}
"Id": {files: {"<winAppData>/Studio/<storeUserId>/Third Game/Saves": {tags: [save]}}}
"#,
        );
        let place = |game: &str, win: &str| {
            let m = m.moved(game, win, "")?;
            let place = m.place.strip_prefix("drive_c/users/steamuser").unwrap();
            Some((place.display().to_string(), m.rule.tags.join(",")))
        };
        let some = |p: &str, tag: &str| Some((format!("AppData/{p}"), tag.to_string()));
        // "Studio" was moved and got another name on the way; the longest rule counts
        assert_eq!(
            place("G", "T:/Studio/Data/my game/Profiles/Public/Saves/a/1.sav"),
            some("Local/Studio/my game/Profiles/Public/Saves/a/1.sav", "save")
        );
        assert_eq!(
            place("G", "T:/Studio/Data/My Game/settings.ini"),
            some("Local/Studio/My Game/settings.ini", "config")
        );
        // the whole rule, without its usual folder before it
        assert_eq!(
            place("G", "t:/Studio/My Game/Profiles/Public/Saves/1.sav"),
            some("Local/Studio/My Game/Profiles/Public/Saves/1.sav", "save")
        );
        // too little of a rule, no rule, a place of its own on C:, another game, a path that leaves
        for win in [
            "T:/Backup/Saves/1.sav",
            "T:/Studio/Data/My Game/other.txt",
            "C:/Studio/Data/My Game/settings.ini",
            "/srv/Studio/My Game/settings.ini",
            "T:/My Game/settings.ini/../../../x",
        ] {
            assert_eq!(place("G", win), None, "{win}");
        }
        assert_eq!(place("No", "T:/Studio/Data/My Game/settings.ini"), None);
        // two places fit equally well
        assert_eq!(place("Twice", "T:/x/Other Game/Saves/1.sav"), None);
        // the same place, written differently
        assert_eq!(
            place("Case", "T:/x/Fourth Game/Saves/1.sav"),
            some("Roaming/Studio/Fourth Game/Saves/1.sav", "save")
        );
        // a missing folder that only Windows knew the name of
        assert_eq!(place("Id", "T:/x/Third Game/Saves/1.sav"), None);
    }

    #[test]
    fn rules_starting_with_a_wildcard() {
        let m = manifest(
            r#"
"Deep": {files: {"<winDocuments>/**/x.sav": {tags: [save]}}}
"Any": {files: {"<winDocuments>/*": {tags: [save]}}}
"Home": {files: {"<winAppData>/**/y.sav": {tags: [config]}}}
"Named": {files: {"<winDocuments>/*/z.sav": {tags: [save]}}}
"#,
        );
        let place = |game: &str, win: &str| {
            m.target(game, win, Path::new("/p"), "")
                .map(|(t, _)| t.display().to_string())
        };
        let user = "/p/drive_c/users/steamuser";
        let some = |s: &str| Some(format!("{user}/{s}"));
        assert_eq!(
            place("Deep", "C:/Users/alex/Documents/Foo/Bar/x.sav"),
            some("Documents/Foo/Bar/x.sav")
        );
        assert_eq!(
            place("Deep", "C:/Users/alex/OneDrive/Documents/x.sav"),
            some("Documents/x.sav")
        );
        assert_eq!(
            place("Any", "C:/Users/alex/Documents/Foo/1.sav"),
            some("Documents/Foo/1.sav")
        );
        // nothing says where Documents would be: left to the other rules
        assert_eq!(place("Deep", "E:/Moved/Foo/x.sav"), None);
        assert_eq!(place("Any", "E:/Moved/Foo/1.sav"), None);
        assert_eq!(
            place("Named", "E:/Moved/Foo/z.sav"),
            some("Documents/Foo/z.sav")
        );
        assert_eq!(
            place("Home", "C:/Users/alex/AppData/Roaming/A/B/y.sav"),
            some("AppData/Roaming/A/B/y.sav")
        );
        assert!(
            m.file_tags("Home", "C:/Users/alex/AppData/Roaming/A/B/y.sav", "")
                .unwrap()
                .contains("config")
        );
    }

    #[test]
    fn paths_with_dotdot_are_refused() {
        let m = manifest("\"G\":\n  files:\n    \"<winDocuments>/G\": {}\n");
        let place = |win: &str| m.target("G", win, Path::new("/p"), "");
        assert!(place("C:/Users/alex/Documents/G/../../x").is_none());
        assert!(place(r"C:/Users/alex/Documents/G/..\..\x").is_none());
        assert!(place("C:/Users/alex/Documents/G/a..b").is_some());
    }

    #[test]
    fn longest_rule_decides_the_tags() {
        let m = manifest(
            r#"
"G":
  files:
    "<base>/Saves": {tags: [save]}
    "<base>/Saves/options.ini": {tags: [config]}
"#,
        );
        let tags = |win: &str| m.file_tags("G", win, "My Game");
        let lib = "D:/Steam/steamapps/common";
        assert!(
            tags(&format!("{lib}/My Game/Saves/1.sav"))
                .unwrap()
                .contains("save")
        );
        assert!(
            tags(&format!("{lib}/My Game/Saves/options.ini"))
                .unwrap()
                .contains("config")
        );
        assert!(tags(&format!("{lib}/Other/Saves/1.sav")).is_none());
        assert!(tags("D:/My Game/Saves/1.sav").is_none());
    }

    #[test]
    fn save_tags_of_other_systems_dont_count() {
        let m = manifest(
            r#"
"Mac":
  files:
    "<winDocuments>/G": {tags: [config], when: [{os: windows}]}
    "<home>/G": {tags: [save], when: [{os: mac}]}
"OnlyMac":
  files:
    "<home>/G": {tags: [save], when: [{os: mac}]}
"Any":
  files:
    "<winDocuments>/G": {tags: [save]}
"#,
        );
        assert!(!m.has_save_tags("Mac") && m.has_files("Mac"));
        assert!(!m.has_save_tags("OnlyMac") && !m.has_files("OnlyMac"));
        assert!(m.has_save_tags("Any"));
    }

    #[test]
    fn only_a_readable_download_replaces_the_old_one() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("m.yaml");
        std::fs::write(&f, "old").unwrap();
        let put = |text: &'static str| move |p: &Path| std::fs::write(p, text).is_ok();
        assert!(!fetch(&f, put("broken"), |p| std::fs::read_to_string(p)
            .unwrap()
            != "broken"));
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "old");
        assert!(fetch(&f, put("new"), |_| true));
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "new");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }

    #[test]
    fn download_only_replaces_when_complete() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("nisse/m.yaml");
        let put = |txt: &'static str, ok: bool| {
            move |p: &Path| {
                std::fs::write(p, txt).unwrap();
                ok
            }
        };
        let text = || std::fs::read_to_string(&f).unwrap();
        let names = || std::fs::read_dir(f.parent().unwrap()).unwrap().count();

        assert!(!refresh(&f, put("half", false))); // stopped half way: nothing left behind
        assert_eq!(names(), 0);
        assert!(!refresh(&f, put("", true))); // empty answer
        assert_eq!(names(), 0);
        assert!(refresh(&f, put("one", true)));
        assert_eq!(text(), "one");
        assert!(refresh(&f, |_| panic!("still fresh, no download")));

        let old = std::time::SystemTime::now() - MAX_AGE - Duration::from_secs(60);
        let set_old = || {
            let h = std::fs::File::options().write(true).open(&f).unwrap();
            h.set_modified(old).unwrap();
        };
        set_old();
        assert!(refresh(&f, put("half", false))); // offline: the old one is still used
        assert_eq!(text(), "one");
        assert!(refresh(&f, put("two", true)));
        assert_eq!(text(), "two");
        assert_eq!(names(), 1);
    }
}
