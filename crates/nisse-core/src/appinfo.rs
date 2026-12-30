//! Steam's own data about apps, from its `appcache` folder (only read, never written; nothing is
//! downloaded): which systems a game runs on, which download package ("depot") is for which system, and
//! where Steam Cloud keeps its saves on each system.
//!
//! The files are binary. Until late 2026 it was one file, `appinfo.vdf`. Version 41 (magic 0x07564429, Steam
//! since June 2024) keeps key names in a table at the end; version 40 (0x07564428) writes them inline.
//! Layout: magic u32, universe u32, [v41: offset of the key table i64]; then one entry per app until appid
//! 0: appid u32, size u32 (bytes after this field), info state u32, last updated u32, access token u64,
//! sha1 (20 bytes), change number u32, binary sha1 (20 bytes), then the app's data as binary key/values. Key
//! table: count u32, then that many NUL-terminated strings.
//!
//! Version 42 (0x0756442A) spreads the apps over 256 files, `appinfo/appinfo_00.vdf` to `appinfo_ff.vdf`.
//! Layout of each: magic, universe, file number, number of files, app count, index size, key count, key
//! table size, data size, two checksums (all u32); the index; the key table (as in v41, without the count);
//! the data. Index entry: appid u32, offset in the data u32, size u32, length of the rest of the entry
//! u32, the rest (not needed here). An app's data: binary sha1 (20 bytes), then its binary key/values.
//!
//! Sources: xPaw/SteamAppInfo (format notes), ValvePython/vdf (the v41 key table); v42 compared with the
//! 2,423 apps of a real Steam folder.

use crate::steam::{Vdf, linux_runtime};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

const V40: u32 = 0x0756_4428;
const V41: u32 = 0x0756_4429;
const V42: u32 = 0x0756_442A;
/// Version 42: the file's header, and the sha1 before an app's key/values.
const V42_HEADER: usize = 11 * 4;
const SHA1: usize = 20;
/// From the size field's end to the key/values: state, updated, token, sha1, change number, binary sha1.
const ENTRY_INFO: usize = 4 + 4 + 8 + 20 + 4 + 20;
/// Deeper than any real app's data; guards against a broken file.
const MAX_DEPTH: usize = 64;

/// What Steam says about one app.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct AppInfo {
    pub name: String,
    /// "game", "tool", "demo", ... (lower case)
    pub kind: String,
    /// Systems it runs on: "windows", "linux", "macos" (empty: not stated)
    pub systems: Vec<String>,
    /// The compatibility tool Steam uses for it on Linux by itself, unless another one is chosen for the
    /// game (`config` app_mappings; empty: none)
    pub linux_tool: String,
    /// Download packages
    pub depots: BTreeMap<u64, Depot>,
    /// Steam Cloud save rules (`ufs` savefiles)
    pub saves: Vec<SaveRule>,
    /// Places that replace a save rule's root on one system (`ufs` rootoverrides)
    pub overrides: Vec<RootOverride>,
}

impl AppInfo {
    /// Steam runs a Linux version of it, unless a Proton is chosen for the game. Steam's own tool for it
    /// counts before the systems: Baldur's Gate 3 had a Linux version that `systems` left out.
    pub fn runs_on_linux(&self) -> bool {
        if self.linux_tool.is_empty() {
            self.systems.iter().any(|s| s == "linux")
        } else {
            linux_runtime(&self.linux_tool)
        }
    }
    /// The systems a package is for; an unknown package counts as for all.
    pub fn depot_systems(&self, depot: u64) -> &[String] {
        self.depots
            .get(&depot)
            .map_or(&[], |d| d.systems.as_slice())
    }

    /// What installing the Linux version takes: the size of its packages for Linux (public version).
    /// Steam reuses files that are the same in the installed version, so it downloads less. None: there
    /// is no package just for Linux (one package for all systems), or Steam doesn't state its size.
    pub fn linux_size(&self) -> Option<u64> {
        let linux: Vec<&Depot> = self.depots.values().filter(|d| d.for_linux()).collect();
        if linux.is_empty() {
            return None;
        }
        linux.iter().map(|d| d.size).sum()
    }

    /// It has a package just for Linux (else one package serves all systems).
    pub fn has_linux_package(&self) -> bool {
        self.depots.values().any(Depot::for_linux)
    }
}

/// One download package ("depot").
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Depot {
    /// The systems it is for (empty: all systems)
    pub systems: Vec<String>,
    /// Its size once installed (public version), if Steam states it
    pub size: Option<u64>,
}

impl Depot {
    fn for_linux(&self) -> bool {
        self.systems.iter().any(|s| s == "linux")
    }
}

/// Which system's version of a game a set of installed packages is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    /// a package for Linux is installed
    Linux,
    /// a package for Windows (and none for Linux)
    Windows,
    /// only packages for all systems, or unknown ones
    Unknown,
}

impl AppInfo {
    /// The version that `installed` (an appmanifest's InstalledDepots) amounts to.
    pub fn version(&self, installed: &[u64]) -> Version {
        let for_system = |os: &str| {
            installed
                .iter()
                .any(|d| self.depot_systems(*d).iter().any(|s| s == os))
        };
        if for_system("linux") {
            Version::Linux
        } else if for_system("windows") {
            Version::Windows
        } else {
            Version::Unknown
        }
    }
}

/// Steam Cloud save rule: files matching `pattern` in `root`/`path`.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct SaveRule {
    /// e.g. "gameinstall", "WinAppDataLocal", "LinuxXdgDataHome"
    pub root: String,
    pub path: String,
    pub pattern: String,
    /// Systems the rule is for (empty: all)
    pub platforms: Vec<String>,
}

/// On `os`, saves under `root` live under `use_instead` + `add_path` instead.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct RootOverride {
    pub root: String,
    pub os: String,
    pub use_instead: String,
    pub add_path: String,
}

/// Steam's data for the asked apps (those it has), from its `appcache` folder. None: no such data, or in a
/// format this doesn't know. An app missing from the result: Steam has no data on it, or its file can't
/// be read.
pub fn read(appcache: &Path, apps: &HashSet<u64>) -> Option<BTreeMap<u64, AppInfo>> {
    // The single file first: a Steam that uses the folder turns it into the folder's files and deletes
    // it, so where both are, an older Steam ran last and the folder is out of date.
    let single = std::fs::read(appcache.join("appinfo.vdf")).ok();
    single
        .and_then(|data| parse(&data, apps))
        .or_else(|| read_folder(&appcache.join("appinfo"), apps))
}

/// All readable `appinfo_XX.vdf` files of the folder together. None: there is none.
fn read_folder(dir: &Path, apps: &HashSet<u64>) -> Option<BTreeMap<u64, AppInfo>> {
    let mut found = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with("appinfo_") && name.ends_with(".vdf")) {
            continue;
        }
        let part = std::fs::read(e.path()).ok().and_then(|d| parse(&d, apps));
        if let Some(part) = part {
            found.get_or_insert_with(BTreeMap::new).extend(part);
        }
    }
    found
}

/// The asked apps in one file's bytes, any version.
pub fn parse(data: &[u8], apps: &HashSet<u64>) -> Option<BTreeMap<u64, AppInfo>> {
    let mut r = Reader { data, pos: 0 };
    let magic = r.u32()?;
    let _universe = r.u32()?;
    let keys = match magic {
        V42 => return parse_v42(r, apps),
        V41 => {
            let at = usize::try_from(r.i64()?).ok()?;
            let mut table = Reader { data, pos: at };
            let count = table.u32()? as usize;
            Some(table.strings(count)?)
        }
        V40 => None,
        _ => return None,
    };
    let mut found = BTreeMap::new();
    loop {
        let appid = r.u32()?;
        if appid == 0 {
            break;
        }
        let size = r.u32()? as usize;
        let end = r.pos.checked_add(size).filter(|e| *e <= data.len())?;
        if apps.contains(&u64::from(appid)) && size >= ENTRY_INFO {
            let body = &data[r.pos + ENTRY_INFO..end];
            add(&mut found, appid, body, keys.as_deref());
        }
        r.pos = end;
    }
    Some(found)
}

/// One of version 42's files; `r` is after the magic and the universe.
fn parse_v42(mut r: Reader, apps: &HashSet<u64>) -> Option<BTreeMap<u64, AppInfo>> {
    let (_number, _files) = (r.u32()?, r.u32()?);
    let count = r.u32()?;
    let index_size = r.u32()? as usize;
    let key_count = r.u32()? as usize;
    let keys_size = r.u32()? as usize;
    let data_size = r.u32()? as usize;
    r.pos = V42_HEADER;
    let mut index = Reader {
        data: r.take(index_size)?,
        pos: 0,
    };
    let mut table = Reader {
        data: r.take(keys_size)?,
        pos: 0,
    };
    let data = r.take(data_size)?;
    let keys = table.strings(key_count)?;
    let mut found = BTreeMap::new();
    for _ in 0..count {
        let appid = index.u32()?;
        let (at, size) = (index.u32()? as usize, index.u32()? as usize);
        let rest = index.u32()? as usize;
        index.take(rest)?;
        if !apps.contains(&u64::from(appid)) {
            continue;
        }
        let body = at
            .checked_add(size)
            .and_then(|end| data.get(at..end))
            .and_then(|b| b.get(SHA1..));
        if let Some(body) = body {
            add(&mut found, appid, body, Some(&keys));
        }
    }
    Some(found)
}

/// Read one app's key/values. A broken entry is left out; the others are still read.
fn add(found: &mut BTreeMap<u64, AppInfo>, appid: u32, body: &[u8], keys: Option<&[String]>) {
    let mut body = Reader { data: body, pos: 0 };
    if let Some(tree) = body.map(keys, 0) {
        found.insert(u64::from(appid), app_info(&tree));
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n).filter(|e| *e <= self.data.len())?;
        let s = &self.data[self.pos..end];
        self.pos = end;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    }
    fn i32(&mut self) -> Option<i32> {
        self.take(4)
            .map(|b| i32::from_le_bytes(b.try_into().unwrap()))
    }
    fn u64(&mut self) -> Option<u64> {
        self.take(8)
            .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
    }
    fn i64(&mut self) -> Option<i64> {
        self.take(8)
            .map(|b| i64::from_le_bytes(b.try_into().unwrap()))
    }
    fn cstr(&mut self) -> Option<String> {
        let rest = self.data.get(self.pos..)?;
        let len = rest.iter().position(|b| *b == 0)?;
        let s = String::from_utf8_lossy(&rest[..len]).into_owned();
        self.pos += len + 1;
        Some(s)
    }
    /// A key table: `count` NUL-terminated strings.
    fn strings(&mut self, count: usize) -> Option<Vec<String>> {
        // each takes at least its NUL: a count larger than that is a broken file
        if count > self.data.len().saturating_sub(self.pos) {
            return None;
        }
        (0..count).map(|_| self.cstr()).collect()
    }
    /// Binary key/values up to the end mark, as a map (keys lower-cased like the text VDF reader).
    fn map(&mut self, keys: Option<&[String]>, depth: usize) -> Option<Vdf> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut items = Vec::new();
        loop {
            let kind = self.u8()?;
            // 8 ends a map; 11 is an alternative end some files use
            if kind == 8 || kind == 11 {
                return Some(Vdf::Map(items));
            }
            let key = match keys {
                Some(table) => table.get(self.u32()? as usize)?.clone(),
                None => self.cstr()?,
            };
            let value = match kind {
                0 => self.map(keys, depth + 1)?,
                1 => Vdf::Str(self.cstr()?),
                2 => Vdf::Str(self.i32()?.to_string()),
                3 => Vdf::Str(f32::from_le_bytes(self.take(4)?.try_into().ok()?).to_string()),
                4 | 6 => Vdf::Str(self.u32()?.to_string()),
                7 => Vdf::Str(self.u64()?.to_string()),
                10 => Vdf::Str(self.i64()?.to_string()),
                _ => return None,
            };
            items.push((key.to_lowercase(), value));
        }
    }
}

fn app_info(tree: &Vdf) -> AppInfo {
    let app = tree.get("appinfo").unwrap_or(tree);
    let text = |v: Option<&Vdf>| v.and_then(Vdf::as_str).unwrap_or("").to_string();
    let list = |v: Option<&Vdf>| -> Vec<String> {
        text(v)
            .split(',')
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    };
    let common = app.get("common");
    let mut info = AppInfo {
        name: text(common.and_then(|c| c.get("name"))),
        kind: text(common.and_then(|c| c.get("type"))).to_lowercase(),
        systems: list(common.and_then(|c| c.get("oslist"))),
        ..AppInfo::default()
    };
    // an entry with a branch is only for that test version
    let mapped = entries(app.path(&["config", "app_mappings"]))
        .map(|(_, m)| m)
        .filter(|m| text(m.get("platform")).eq_ignore_ascii_case("linux"))
        .find(|m| text(m.get("branch")).is_empty());
    info.linux_tool = text(mapped.and_then(|m| m.get("tool")));
    for (key, depot) in entries(app.get("depots")) {
        if let Ok(id) = key.parse::<u64>() {
            // newer data: {gid, size, download}; older data: only the manifest's number
            let size = depot
                .path(&["manifests", "public", "size"])
                .and_then(Vdf::as_str)
                .and_then(|s| s.parse().ok());
            let systems = list(depot.path(&["config", "oslist"]));
            info.depots.insert(id, Depot { systems, size });
        }
    }
    let ufs = app.get("ufs");
    for (_, rule) in entries(ufs.and_then(|u| u.get("savefiles"))) {
        info.saves.push(SaveRule {
            root: text(rule.get("root")),
            path: text(rule.get("path")),
            pattern: text(rule.get("pattern")),
            platforms: entries(rule.get("platforms"))
                .filter_map(|(_, p)| p.as_str())
                .map(str::to_lowercase)
                .collect(),
        });
    }
    for (_, o) in entries(ufs.and_then(|u| u.get("rootoverrides"))) {
        info.overrides.push(RootOverride {
            root: text(o.get("root")),
            os: text(o.get("os")).to_lowercase(),
            use_instead: text(o.get("useinstead")),
            add_path: text(o.get("addpath")),
        });
    }
    info
}

fn entries(v: Option<&Vdf>) -> impl Iterator<Item = (&String, &Vdf)> {
    let items = match v {
        Some(Vdf::Map(m)) => m.as_slice(),
        _ => &[],
    };
    items.iter().map(|(k, v)| (k, v))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds appinfo files like Steam's, version 40, 41 or 42.
    struct Writer {
        version: u32,
        keys: Vec<String>,
    }

    fn writer(version: u32) -> Writer {
        let keys = Vec::new();
        Writer { version, keys }
    }

    enum Kv {
        Map(Vec<(&'static str, Kv)>),
        Str(&'static str),
        Int(i32),
        U64(u64),
    }

    impl Writer {
        fn key(&mut self, out: &mut Vec<u8>, k: &str) {
            if self.version != V40 {
                let i = self.keys.iter().position(|x| x == k).unwrap_or_else(|| {
                    self.keys.push(k.into());
                    self.keys.len() - 1
                });
                out.extend((i as u32).to_le_bytes());
            } else {
                out.extend(k.as_bytes());
                out.push(0);
            }
        }
        fn kv(&mut self, out: &mut Vec<u8>, items: &[(&'static str, Kv)]) {
            for (k, v) in items {
                match v {
                    Kv::Map(m) => {
                        out.push(0);
                        self.key(out, k);
                        self.kv(out, m);
                    }
                    Kv::Str(s) => {
                        out.push(1);
                        self.key(out, k);
                        out.extend(s.as_bytes());
                        out.push(0);
                    }
                    Kv::Int(n) => {
                        out.push(2);
                        self.key(out, k);
                        out.extend(n.to_le_bytes());
                    }
                    Kv::U64(n) => {
                        out.push(7);
                        self.key(out, k);
                        out.extend(n.to_le_bytes());
                    }
                }
            }
            out.push(8);
        }
        fn file(mut self, apps: Vec<(u32, Vec<(&'static str, Kv)>)>) -> Vec<u8> {
            if self.version == V42 {
                return self.file_v42(apps);
            }
            let v41 = self.version == V41;
            let mut body = Vec::new();
            for (id, data) in apps {
                let mut kv = Vec::new();
                self.kv(&mut kv, &data);
                body.extend(id.to_le_bytes());
                body.extend(((ENTRY_INFO + kv.len()) as u32).to_le_bytes());
                body.extend([0u8; ENTRY_INFO]);
                body.extend(kv);
            }
            body.extend(0u32.to_le_bytes());
            let mut out = Vec::new();
            out.extend(self.version.to_le_bytes());
            out.extend(1u32.to_le_bytes());
            if v41 {
                let at = 16 + body.len();
                out.extend((at as i64).to_le_bytes());
            }
            out.extend(body);
            if v41 {
                out.extend((self.keys.len() as u32).to_le_bytes());
                for k in &self.keys {
                    out.extend(k.as_bytes());
                    out.push(0);
                }
            }
            out
        }
        /// One of version 42's files. The first app's index entry is longer than the others (a game with
        /// add-ons in Steam's data).
        fn file_v42(mut self, apps: Vec<(u32, Vec<(&'static str, Kv)>)>) -> Vec<u8> {
            let (mut index, mut data) = (Vec::new(), Vec::new());
            let count = apps.len();
            for (i, (id, items)) in apps.into_iter().enumerate() {
                let at = data.len();
                data.extend([0u8; SHA1]);
                self.kv(&mut data, &items);
                let rest: usize = if i == 0 { 72 } else { 64 };
                for n in [id as usize, at, data.len() - at, rest] {
                    index.extend((n as u32).to_le_bytes());
                }
                index.extend(vec![0xAA; rest]);
            }
            let keys: Vec<u8> = self
                .keys
                .iter()
                .flat_map(|k| [k.as_bytes(), b"\0"].concat())
                .collect();
            let sizes = [count, index.len(), self.keys.len(), keys.len(), data.len()];
            let mut out = Vec::new();
            out.extend(V42.to_le_bytes());
            for n in [1, 0, 256]
                .into_iter()
                .chain(sizes.map(|n| n as u32))
                .chain([0, 0])
            {
                out.extend(n.to_le_bytes());
            }
            assert_eq!(out.len(), V42_HEADER);
            out.extend([index, keys, data].concat());
            out
        }
    }

    fn game() -> Vec<(&'static str, Kv)> {
        use Kv::*;
        vec![(
            "appinfo",
            Map(vec![
                ("appid", Int(10)),
                (
                    "common",
                    Map(vec![
                        ("name", Str("Ten")),
                        ("type", Str("Game")),
                        ("oslist", Str("windows,macos,linux")),
                    ]),
                ),
                (
                    "depots",
                    Map(vec![
                        (
                            "11",
                            Map(vec![("config", Map(vec![("oslist", Str("windows"))]))]),
                        ),
                        (
                            "12",
                            Map(vec![
                                ("config", Map(vec![("oslist", Str("linux"))])),
                                (
                                    "manifests",
                                    Map(vec![(
                                        "public",
                                        Map(vec![
                                            ("gid", U64(5)),
                                            ("size", Str("4096")),
                                            ("download", Str("1024")),
                                        ]),
                                    )]),
                                ),
                            ]),
                        ),
                        (
                            "13",
                            Map(vec![("manifests", Map(vec![("public", U64(77))]))]),
                        ),
                        ("branches", Map(vec![])),
                    ]),
                ),
                (
                    "ufs",
                    Map(vec![
                        (
                            "savefiles",
                            Map(vec![(
                                "0",
                                Map(vec![
                                    ("root", Str("gameinstall")),
                                    ("path", Str(".")),
                                    ("pattern", Str("*.sav")),
                                ]),
                            )]),
                        ),
                        (
                            "rootoverrides",
                            Map(vec![(
                                "0",
                                Map(vec![
                                    ("root", Str("gameinstall")),
                                    ("os", Str("Linux")),
                                    ("oscompare", Str("=")),
                                    ("useinstead", Str("LinuxXdgDataHome")),
                                    ("addpath", Str("Ten")),
                                ]),
                            )]),
                        ),
                    ]),
                ),
            ]),
        )]
    }

    fn other() -> Vec<(&'static str, Kv)> {
        use Kv::*;
        vec![(
            "appinfo",
            Map(vec![(
                "common",
                Map(vec![("name", Str("Twenty")), ("type", Str("Tool"))]),
            )]),
        )]
    }

    /// An app's `config` with the tools Steam uses for it by itself: (tool, branch).
    fn mapped(tools: Vec<(&'static str, &'static str)>) -> Kv {
        use Kv::*;
        let entry = |(tool, branch): (&'static str, &'static str)| {
            let mut items = vec![("platform", Str("linux")), ("tool", Str(tool))];
            if !branch.is_empty() {
                items.push(("branch", Str(branch)));
            }
            Map(items)
        };
        let keys = ["0", "1", "2"].into_iter();
        let entries = keys.zip(tools.into_iter().map(entry)).collect();
        Map(vec![("app_mappings", Map(entries))])
    }

    #[test]
    fn steams_own_tool_decides() {
        let runs = |systems: &'static str, tools: Vec<(&'static str, &'static str)>| {
            let common = Kv::Map(vec![("oslist", Kv::Str(systems))]);
            let app = Kv::Map(vec![("common", common), ("config", mapped(tools))]);
            let file = writer(V42).file(vec![(10, vec![("appinfo", app)])]);
            parse(&file, &want(&[10])).unwrap()[&10].runs_on_linux()
        };
        let sniper = "SteamLinuxRuntime_sniper";
        assert!(runs("windows,macos", vec![(sniper, "")]));
        assert!(!runs("windows", vec![("proton_experimental", "")]));
        assert!(!runs("windows,linux", vec![("proton_experimental", "")]));
        // entries for a test version don't count
        assert!(!runs("windows", vec![(sniper, "beta")]));
        assert!(runs("windows", vec![("proton_9", "beta"), (sniper, "")]));
        assert!(runs("windows,linux", vec![("proton_9", "beta")]));
    }

    /// The made-up app data of the mock tests (tests/fixtures/appinfo_00.vdf, and appinfo.vdf as older Steam
    /// had it), for the games of the mock Windows drive: Alpha Game has a Linux package, Beta Episode one
    /// package for all systems, Beta is Windows only, Gate has a Linux version that its systems leave out.
    /// Game 1 ("Alpha") is the GUI test's (crates/nisse-gui/tests/migrate.rs).
    /// `NISSE_WRITE_FIXTURES=1 cargo test -p nisse-core appinfo` writes it again.
    #[test]
    fn mock_test_appinfo() {
        use Kv::*;
        let app = |id: i32, name: &'static str, os: &'static str, depots| {
            vec![(
                "appinfo",
                Map(vec![
                    ("appid", Int(id)),
                    (
                        "common",
                        Map(vec![
                            ("name", Str(name)),
                            ("type", Str("Game")),
                            ("oslist", Str(os)),
                        ]),
                    ),
                    ("depots", Map(depots)),
                ]),
            )]
        };
        let depot = |os: &'static str, size: &'static str| {
            Map(vec![
                ("config", Map(vec![("oslist", Str(os))])),
                (
                    "manifests",
                    Map(vec![(
                        "public",
                        Map(vec![
                            ("gid", U64(1)),
                            ("size", Str(size)),
                            ("download", Str(size)),
                        ]),
                    )]),
                ),
            ])
        };
        let apps = || {
            vec![
                (
                    1,
                    app(
                        1,
                        "Alpha",
                        "windows,linux",
                        vec![
                            ("11", depot("windows", "5")),
                            ("12", depot("linux", "1048576")),
                        ],
                    ),
                ),
                (
                    2,
                    app(2, "Beta", "windows", vec![("21", depot("windows", "4"))]),
                ),
                (
                    5,
                    app(5, "Huge", "windows", vec![("51", depot("windows", "4"))]),
                ),
                (
                    500001,
                    app(
                        500001,
                        "Alpha Game",
                        "windows,linux",
                        vec![
                            ("500011", depot("windows", "3000004")),
                            ("500012", depot("linux", "5242880")),
                        ],
                    ),
                ),
                (
                    500002,
                    app(
                        500002,
                        "Beta",
                        "windows",
                        vec![("500021", depot("windows", "2"))],
                    ),
                ),
                (
                    500003,
                    app(
                        500003,
                        "Beta Episode",
                        "windows,linux",
                        vec![("500031", depot("", "2"))],
                    ),
                ),
                (500005, {
                    let depots = vec![
                        ("500051", depot("windows", "2")),
                        ("500052", depot("linux", "2097152")),
                    ];
                    let mut gate = app(500005, "Gate", "windows,macos", depots);
                    if let Map(items) = &mut gate[0].1 {
                        items.push(("config", mapped(vec![("SteamLinuxRuntime_sniper", "")])));
                    }
                    gate
                }),
            ]
        };
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
        for (version, name) in [(V41, "appinfo.vdf"), (V42, "appinfo_00.vdf")] {
            let (path, file) = (dir.join(name), writer(version).file(apps()));
            if std::env::var_os("NISSE_WRITE_FIXTURES").is_some() {
                std::fs::write(&path, &file).unwrap();
            }
            let have = std::fs::read(&path).unwrap_or_default();
            assert!(
                have == file,
                "{name}: run NISSE_WRITE_FIXTURES=1 cargo test -p nisse-core appinfo"
            );
            let apps = parse(&have, &want(&[500001, 500002, 500003, 500005])).unwrap();
            assert!(apps[&500005].runs_on_linux() && apps[&500005].systems == ["windows", "macos"]);
            assert_eq!(apps[&500001].linux_size(), Some(5242880));
            assert!(!apps[&500002].runs_on_linux());
            assert!(apps[&500003].runs_on_linux() && !apps[&500003].has_linux_package());
        }
    }

    fn want(ids: &[u64]) -> HashSet<u64> {
        ids.iter().copied().collect()
    }

    #[test]
    fn reads_every_version() {
        for version in [V40, V41, V42] {
            let file = writer(version).file(vec![(20, other()), (10, game())]);
            let apps = parse(&file, &want(&[10, 20, 30])).unwrap();
            assert_eq!(apps.len(), 2, "30 isn't in the file");
            let ten = &apps[&10];
            assert_eq!((ten.name.as_str(), ten.kind.as_str()), ("Ten", "game"));
            assert!(ten.runs_on_linux());
            assert_eq!(ten.depot_systems(11), ["windows"]);
            assert_eq!(ten.depot_systems(12), ["linux"]);
            assert!(ten.depot_systems(13).is_empty(), "no oslist: all systems");
            assert!(!ten.depots.contains_key(&0), "'branches' is not a package");
            assert_eq!(ten.linux_size(), Some(4096), "only the package for Linux");
            assert_eq!(
                ten.depots[&13].size, None,
                "older data: only the manifest's number"
            );
            assert_eq!(apps[&20].linux_size(), None, "no package for Linux");
            assert!(ten.has_linux_package() && !apps[&20].has_linux_package());
            assert_eq!(ten.saves[0].pattern, "*.sav");
            assert_eq!(ten.overrides[0].os, "linux");
            assert_eq!(ten.overrides[0].use_instead, "LinuxXdgDataHome");
            assert_eq!(ten.overrides[0].add_path, "Ten");
            assert!(!apps[&20].runs_on_linux());
            assert_eq!(apps[&20].kind, "tool");
        }
    }

    #[test]
    fn only_asked_apps_and_never_a_panic() {
        let file = writer(V41).file(vec![(20, other()), (10, game())]);
        assert_eq!(parse(&file, &want(&[20])).unwrap().len(), 1);
        assert!(parse(&file, &want(&[])).unwrap().is_empty());
        // unknown version, too short, cut anywhere: nothing, or the apps before the cut
        let mut old = file.clone();
        old[0] = 0x27;
        assert_eq!(parse(&old, &want(&[10])), None);
        assert_eq!(parse(&[], &want(&[10])), None);
        for cut in 0..file.len() {
            let _ = parse(&file[..cut], &want(&[10, 20]));
        }
        // an unknown value type: that app is left out, the next one is still read
        let mut garbled = writer(V40).file(vec![(10, game()), (20, other())]);
        garbled[8 + 8 + ENTRY_INFO] = 99;
        let apps = parse(&garbled, &want(&[10, 20])).unwrap();
        assert_eq!(apps.keys().collect::<Vec<_>>(), [&20]);
    }

    #[test]
    fn version_of_installed_packages() {
        let file = writer(V41).file(vec![(10, game())]);
        let ten = &parse(&file, &want(&[10])).unwrap()[&10];
        assert_eq!(ten.version(&[11]), Version::Windows);
        assert_eq!(ten.version(&[12, 13]), Version::Linux);
        assert_eq!(
            ten.version(&[11, 12]),
            Version::Linux,
            "Linux wins: Steam runs that one"
        );
        assert_eq!(ten.version(&[13]), Version::Unknown);
        assert_eq!(ten.version(&[99]), Version::Unknown);
    }

    #[test]
    fn broken_new_file() {
        let file = writer(V42).file(vec![(20, other()), (10, game())]);
        assert_eq!(parse(&file, &want(&[10])).unwrap().len(), 1);
        for cut in 0..file.len() {
            assert_eq!(parse(&file[..cut], &want(&[10, 20])), None, "cut at {cut}");
        }
        // sizes that point outside the file, in the header and in the first app's index entry
        let header = (16..36).step_by(4);
        for at in header.chain((V42_HEADER + 4..V42_HEADER + 16).step_by(4)) {
            let mut bad = file.clone();
            bad[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            let found = parse(&bad, &want(&[10, 20])).unwrap_or_default();
            assert!(!found.contains_key(&20), "{at}");
        }
    }

    #[test]
    fn folder_of_files() {
        let t = tempfile::tempdir().unwrap();
        let (all, dir) = (want(&[10, 20, 30]), t.path().join("appinfo"));
        assert_eq!(read(t.path(), &all), None, "no data at all");
        std::fs::create_dir(&dir).unwrap();
        assert_eq!(read(t.path(), &all), None, "an empty folder");
        let put = |name: &str, data: &[u8]| std::fs::write(dir.join(name), data).unwrap();
        put("appinfo_07.vdf", b"half written");
        assert_eq!(read(t.path(), &all), None, "no readable file");
        put("appinfo_00.vdf", &writer(V42).file(vec![(10, game())]));
        put("appinfo_ff.vdf", &writer(V42).file(vec![(20, other())]));
        put("appinfo_01.vdf", &writer(V42).file(vec![]));
        put("other_00.vdf", &writer(V42).file(vec![(30, other())]));
        let found = read(t.path(), &all).unwrap();
        assert_eq!(found.keys().collect::<Vec<_>>(), [&10, &20]);
        assert!(found[&10].runs_on_linux() && !found[&20].runs_on_linux());

        // the single file is there too: written later, by an older Steam
        let single = t.path().join("appinfo.vdf");
        std::fs::write(&single, writer(V41).file(vec![(10, other())])).unwrap();
        let found = read(t.path(), &all).unwrap();
        assert!(found.len() == 1 && !found[&10].runs_on_linux());
        std::fs::write(&single, b"broken").unwrap();
        assert_eq!(read(t.path(), &all).unwrap().len(), 2, "then the folder");
    }
}
