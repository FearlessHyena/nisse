//! Steam's own data about apps, from `appcache/appinfo.vdf` (only read, never written; nothing is
//! downloaded): which systems a game runs on, which download package ("depot") is for which system, and
//! where Steam Cloud keeps its saves on each system.
//!
//! The file is binary. Version 41 (magic 0x07564429, Steam since June 2024) keeps key names in a table at
//! the end; version 40 (0x07564428) writes them inline. Layout: magic u32, universe u32, [v41: offset of
//! the key table i64]; then one entry per app until appid 0: appid u32, size u32 (bytes after this field),
//! info state u32, last updated u32, access token u64, sha1 (20 bytes), change number u32, binary sha1 (20 bytes), then
//! the app's data as binary key/values. Key table: count u32, then that many NUL-terminated strings.
//! Sources: ValveResourceFormat/SteamAppInfo (format notes), ValvePython/vdf (the v41 key table).

use crate::steam::Vdf;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

const V40: u32 = 0x0756_4428;
const V41: u32 = 0x0756_4429;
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
    /// Download packages
    pub depots: BTreeMap<u64, Depot>,
    /// Steam Cloud save rules (`ufs` savefiles)
    pub saves: Vec<SaveRule>,
    /// Places that replace a save rule's root on one system (`ufs` rootoverrides)
    pub overrides: Vec<RootOverride>,
}

impl AppInfo {
    /// Steam has a Linux version of it.
    pub fn runs_on_linux(&self) -> bool {
        self.systems.iter().any(|s| s == "linux")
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

/// Steam's data for the asked apps (those it has). None: no file, or a format this doesn't know.
pub fn read(file: &Path, apps: &HashSet<u64>) -> Option<BTreeMap<u64, AppInfo>> {
    let data = std::fs::read(file).ok()?;
    parse(&data, apps)
}

/// Like `read`, from the file's bytes.
pub fn parse(data: &[u8], apps: &HashSet<u64>) -> Option<BTreeMap<u64, AppInfo>> {
    let mut r = Reader { data, pos: 0 };
    let magic = r.u32()?;
    let _universe = r.u32()?;
    let keys = match magic {
        V41 => {
            let at = usize::try_from(r.i64()?).ok()?;
            Some(key_table(data, at)?)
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
            let mut body = Reader {
                data: &data[..end],
                pos: r.pos + ENTRY_INFO,
            };
            // a broken entry is left out; the others are still read
            if let Some(tree) = body.map(keys.as_deref(), 0) {
                found.insert(u64::from(appid), app_info(&tree));
            }
        }
        r.pos = end;
    }
    Some(found)
}

fn key_table(data: &[u8], at: usize) -> Option<Vec<String>> {
    let mut r = Reader { data, pos: at };
    let count = r.u32()? as usize;
    // each key takes at least its NUL: a count larger than that is a broken file
    if count > data.len().saturating_sub(r.pos) {
        return None;
    }
    let mut keys = Vec::with_capacity(count);
    for _ in 0..count {
        keys.push(r.cstr()?);
    }
    Some(keys)
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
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

    /// Builds appinfo files like Steam's, version 40 or 41.
    struct Writer {
        v41: bool,
        keys: Vec<String>,
    }

    enum Kv {
        Map(Vec<(&'static str, Kv)>),
        Str(&'static str),
        Int(i32),
        U64(u64),
    }

    impl Writer {
        fn key(&mut self, out: &mut Vec<u8>, k: &str) {
            if self.v41 {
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
            out.extend((if self.v41 { V41 } else { V40 }).to_le_bytes());
            out.extend(1u32.to_le_bytes());
            if self.v41 {
                let at = 16 + body.len();
                out.extend((at as i64).to_le_bytes());
            }
            out.extend(body);
            if self.v41 {
                out.extend((self.keys.len() as u32).to_le_bytes());
                for k in &self.keys {
                    out.extend(k.as_bytes());
                    out.push(0);
                }
            }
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

    /// The made-up appinfo.vdf of the mock tests (tests/fixtures/appinfo.vdf), for the games of the mock
    /// Windows drive: Alpha Game has a Linux package, Beta Episode one package for all systems, Beta is
    /// Windows only. Game 1 ("Alpha") is the GUI test's (crates/nisse-gui/tests/migrate.rs). `NISSE_WRITE_FIXTURES=1 cargo test -p nisse-core appinfo` writes it again.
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
        let file = Writer {
            v41: true,
            keys: Vec::new(),
        }
        .file(vec![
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
        ]);
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/appinfo.vdf");
        if std::env::var_os("NISSE_WRITE_FIXTURES").is_some() {
            std::fs::write(&path, &file).unwrap();
        }
        let have = std::fs::read(&path).unwrap_or_default();
        assert!(
            have == file,
            "run NISSE_WRITE_FIXTURES=1 cargo test -p nisse-core appinfo"
        );
        let apps = parse(&have, &want(&[500001, 500002, 500003])).unwrap();
        assert_eq!(apps[&500001].linux_size(), Some(5242880));
        assert!(!apps[&500002].runs_on_linux());
        assert!(apps[&500003].runs_on_linux() && !apps[&500003].has_linux_package());
    }

    fn want(ids: &[u64]) -> HashSet<u64> {
        ids.iter().copied().collect()
    }

    #[test]
    fn reads_both_versions() {
        for v41 in [true, false] {
            let file = Writer {
                v41,
                keys: Vec::new(),
            }
            .file(vec![(20, other()), (10, game())]);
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
        let file = Writer {
            v41: true,
            keys: Vec::new(),
        }
        .file(vec![(20, other()), (10, game())]);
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
        let mut garbled = Writer {
            v41: false,
            keys: Vec::new(),
        }
        .file(vec![(10, game()), (20, other())]);
        garbled[8 + 8 + ENTRY_INFO] = 99;
        let apps = parse(&garbled, &want(&[10, 20])).unwrap();
        assert_eq!(apps.keys().collect::<Vec<_>>(), [&20]);
    }

    #[test]
    fn version_of_installed_packages() {
        let file = Writer {
            v41: true,
            keys: Vec::new(),
        }
        .file(vec![(10, game())]);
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
    fn missing_file() {
        assert_eq!(
            read(Path::new("/nonexistent/appinfo.vdf"), &want(&[10])),
            None
        );
    }
}
