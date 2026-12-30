//! Steam side: root folder, libraries, installed games, prefixes, compatibility tools.

use crate::msg::Msg;
use crate::util;
use anyhow::{Result, bail};
use regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// One VDF token: a quoted string (may contain \" and \\), a brace, or a // comment (skipped).
static VDF_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""((?:[^"\\]|\\.)*)"|([{}])|//[^\n]*"#).unwrap());
static APPMANIFEST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^appmanifest_(\d+)\.acf$").unwrap());

pub struct Game {
    pub lib: PathBuf,
    pub installdir: String,
    pub name: String,
    /// How much it takes on the drive, as Steam noted it (SizeOnDisk; 0: not noted).
    pub size: u64,
}

pub struct Steam {
    pub root: PathBuf,
    pub libs: Vec<PathBuf>,
    /// Libraries Steam lists that have no steamapps folder right now (e.g. drive not mounted).
    pub missing_libs: Vec<PathBuf>,
    pub games: BTreeMap<u64, Game>,
    /// Folders searched for custom compatibility tools (GE-Proton etc.), in this order.
    pub tool_dirs: Vec<PathBuf>,
}

impl Steam {
    /// Find Steam ($STEAM_ROOT, ~/.local/share/Steam or ~/.steam/steam) and read its libraries.
    pub fn locate() -> Result<Steam> {
        let home = util::need_home()?;
        let mut candidates = Vec::new();
        if let Some(r) = std::env::var_os("STEAM_ROOT") {
            candidates.push(PathBuf::from(r));
        }
        candidates.push(home.join(".local/share/Steam"));
        candidates.push(home.join(".steam/steam"));
        let Some(root) = candidates
            .iter()
            .find(|r| r.join("steamapps/libraryfolders.vdf").is_file())
        else {
            let tried: Vec<String> = candidates.iter().map(|c| util::tilde(c)).collect();
            bail!(Msg::SteamNotFound {
                places: tried.join(", ")
            });
        };
        let mut steam = Steam::at(root);
        // Also searched for custom tools: $STEAM_EXTRA_COMPAT_TOOLS_PATHS (colon-separated, set
        // e.g. by NixOS) and the system-wide folder that distro packages install into.
        if let Some(extra) = std::env::var_os("STEAM_EXTRA_COMPAT_TOOLS_PATHS") {
            steam
                .tool_dirs
                .extend(std::env::split_paths(&extra).filter(|p| p.is_absolute()));
        }
        steam
            .tool_dirs
            .push(PathBuf::from("/usr/share/steam/compatibilitytools.d"));
        Ok(steam)
    }

    /// Read the Steam install at `root`: its libraries (libraryfolders.vdf) and installed games
    /// (appmanifest_*.acf). Custom tools are only looked up in `root/compatibilitytools.d`.
    pub fn at(root: &Path) -> Steam {
        let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let folders = vdf_load(&root.join("steamapps/libraryfolders.vdf"));
        let listed: Vec<PathBuf> = match folders.get("libraryfolders") {
            Some(Vdf::Map(m)) => m
                .iter()
                .filter(|(k, _)| k.bytes().all(|b| b.is_ascii_digit()))
                .filter_map(|(_, v)| v.get("path").and_then(Vdf::as_str))
                .map(PathBuf::from)
                .collect(),
            _ => Vec::new(),
        };
        let mut libs: Vec<PathBuf> = Vec::new();
        let mut missing_libs: Vec<PathBuf> = Vec::new();
        let mut seen = Vec::new();
        for p in std::iter::once(root.clone()).chain(listed) {
            if !p.join("steamapps").is_dir() {
                if !missing_libs.contains(&p) {
                    missing_libs.push(p);
                }
                continue;
            }
            let canon = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
            if !seen.contains(&canon) {
                seen.push(canon);
                libs.push(p);
            }
        }
        let mut games = BTreeMap::new();
        for lib in &libs {
            let steamapps = lib.join("steamapps");
            let Ok(rd) = fs::read_dir(&steamapps) else {
                continue;
            };
            let mut entries: Vec<_> = rd
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            entries.sort();
            for f in entries {
                let Some(id) = APPMANIFEST
                    .captures(&f)
                    .and_then(|c| c[1].parse::<u64>().ok())
                else {
                    continue;
                };
                let acf = vdf_load(&steamapps.join(&f));
                let field = |key: &str| {
                    acf.path(&["appstate", key])
                        .and_then(Vdf::as_str)
                        .unwrap_or_default()
                        .to_string()
                };
                games.insert(
                    id,
                    Game {
                        lib: lib.clone(),
                        installdir: field("installdir"),
                        name: field("name"),
                        size: field("sizeondisk").parse().unwrap_or(0),
                    },
                );
            }
        }
        let tool_dirs = vec![root.join("compatibilitytools.d")];
        Steam {
            root,
            libs,
            missing_libs,
            games,
            tool_dirs,
        }
    }

    /// The pfx folder of a game, if it has one (pfx/drive_c exists). For an installed game only
    /// its own library counts: Steam keeps the prefix in the library the game is installed in, so
    /// a pfx left in another library (e.g. after moving the game) is not the one it uses.
    /// For a game that isn't installed: the first library that has one.
    pub fn find_prefix(&self, appid: u64) -> Option<PathBuf> {
        let pfx = |lib: &Path| {
            lib.join("steamapps/compatdata")
                .join(appid.to_string())
                .join("pfx")
        };
        let has_drive_c = |p: &PathBuf| p.join("drive_c").is_dir();
        match self.games.get(&appid) {
            Some(g) => Some(pfx(&g.lib)).filter(has_drive_c),
            None => self.libs.iter().map(|l| pfx(l)).find(has_drive_c),
        }
    }

    /// `compatdata/<appid>` in the game's own library.
    pub fn compat_dir(&self, appid: u64) -> Option<PathBuf> {
        self.games
            .get(&appid)
            .map(|g| g.lib.join("steamapps/compatdata").join(appid.to_string()))
    }

    /// Proton folder to create a game's prefix with: the game's forced Steam setting, else
    /// `override_dir`, else Steam's global setting if stored. Err = reason it can't be decided.
    /// When Steam last started each installed game (seconds since 1970; games never started are left
    /// out). Two places: the game's appmanifest and each account's `config/localconfig.vdf`. Only the
    /// second has dates from before Steam wrote them into appmanifests, and dates from other PCs (Steam
    /// keeps them with the account), e.g. for a game copied over from Windows. The newer one counts.
    pub fn play_dates(&self) -> HashMap<u64, u64> {
        let number = |v: &Vdf| v.as_str()?.parse::<u64>().ok().filter(|t| *t > 0);
        let mut dates: HashMap<u64, u64> = HashMap::new();
        let mut note = |appid: u64, t: u64| {
            if self.games.contains_key(&appid) {
                let d = dates.entry(appid).or_insert(t);
                *d = (*d).max(t);
            }
        };
        for (appid, game) in &self.games {
            let acf = vdf_load(&game.lib.join(format!("steamapps/appmanifest_{appid}.acf")));
            if let Some(t) = acf.path(&["appstate", "lastplayed"]).and_then(number) {
                note(*appid, t);
            }
        }
        let accounts = fs::read_dir(self.root.join("userdata"))
            .into_iter()
            .flatten();
        for account in accounts.flatten() {
            let config = vdf_load(&account.path().join("config/localconfig.vdf"));
            let apps = config.path(&["userlocalconfigstore", "software", "valve", "steam", "apps"]);
            if let Some(Vdf::Map(apps)) = apps {
                for (key, app) in apps {
                    if let (Ok(appid), Some(t)) =
                        (key.parse(), app.get("lastplayed").and_then(number))
                    {
                        note(appid, t);
                    }
                }
            }
        }
        dates
    }

    /// Steam's own data about these apps (systems, packages, Steam Cloud save places), from its cache.
    /// None: it is missing or in a format not known here.
    pub fn appinfo(&self, apps: &HashSet<u64>) -> Option<BTreeMap<u64, crate::appinfo::AppInfo>> {
        crate::appinfo::read(&self.root.join("appcache"), apps)
    }

    /// The compatibility tool chosen for this game in its Steam Properties (e.g. "proton_experimental"),
    /// not Steam's global default. None: nothing chosen, so Steam decides.
    pub fn game_tool(&self, appid: u64) -> Option<String> {
        self.game_tools().remove(&appid)
    }

    /// Every game's chosen compatibility tool (see game_tool), from one read of Steam's config.vdf.
    /// Key 0 is Steam's global default.
    pub fn game_tools(&self) -> BTreeMap<u64, String> {
        let cfg = vdf_load(&self.root.join("config/config.vdf"));
        let path = [
            "installconfigstore",
            "software",
            "valve",
            "steam",
            "compattoolmapping",
        ];
        let Some(Vdf::Map(mapping)) = cfg.path(&path) else {
            return BTreeMap::new();
        };
        let mut tools = BTreeMap::new();
        for (key, entry) in mapping {
            if let Ok(appid) = key.parse() {
                // the first entry counts, as Vdf::get finds it
                let tool = entry.get("name").and_then(Vdf::as_str).unwrap_or("");
                tools.entry(appid).or_insert_with(|| tool.to_string());
            }
        }
        tools.retain(|_, tool: &mut String| !tool.is_empty());
        tools
    }

    /// The installed games that Steam runs as Linux games: they have a Linux version, and no Proton is
    /// chosen for them (Steam's global default is only for games without one). Such a game doesn't use its
    /// prefix. Empty if Steam's app data can't be read.
    pub fn linux_games(&self) -> HashSet<u64> {
        let tools = self.game_tools();
        let proton = |id: &u64| tools.get(id).is_some_and(|t| !linux_runtime(t));
        let ids = self.games.keys().copied().filter(|id| !proton(id));
        let apps = self.appinfo(&ids.collect()).unwrap_or_default();
        let linux = apps.into_iter().filter(|(_, app)| app.runs_on_linux());
        linux.map(|(id, _)| id).collect()
    }

    /// The Proton to choose for a migrated game that has a Linux version, so Steam keeps running its
    /// Windows version: Steam's own default (CompatToolMapping "0") if one is set and installed, else Proton
    /// Experimental if installed, else the newest stable Valve Proton installed ("Proton 10.0" ->
    /// "proton_10"). Only installed ones: Steam's Install button stays grey for a game whose chosen tool is
    /// missing. None: no Valve Proton is installed.
    pub fn proton_to_choose(&self) -> Option<String> {
        let default = self.game_tool(0);
        let chosen = default
            .into_iter()
            .chain(["proton_experimental".to_string()])
            .find(|t| self.resolve_tool(t).is_some());
        chosen.or_else(|| {
            let (name, dir) = likely_default(self.protons())?;
            let (major, minor) = name.strip_prefix("Proton ")?.split_once('.')?;
            let minor: String = minor.chars().take_while(char::is_ascii_digit).collect();
            // Steam's name for it: proton_10 for "Proton 10.0"; older ones join the numbers (proton_513)
            let tool = match minor.as_str() {
                "0" => format!("proton_{major}"),
                _ => format!("proton_{major}{minor}"),
            };
            (self.resolve_tool(&tool).as_deref() == Some(dir.as_path())).then_some(tool)
        })
    }

    /// Choose `tool` for these games in Steam's `config/config.vdf`, as a game's Properties >
    /// Compatibility does. Steam must be closed (it writes the file when it quits). Games that have a
    /// choice already keep it. The file as it was is kept next to it first, and the new one replaces it in
    /// one step. Returns that kept copy; None: nothing to change.
    pub fn choose_tool(&self, tool: &str, appids: &[u64]) -> Result<Option<PathBuf>> {
        // a link: change the file it points to, and keep the link
        let file = self.root.join("config/config.vdf");
        let file = fs::canonicalize(&file).unwrap_or(file);
        let unknown = || Msg::SteamConfigUnknown {
            file: file.as_path().into(),
        };
        let text = fs::read_to_string(&file).map_err(|_| unknown())?;
        let Some(new) = with_tools(&text, tool, appids) else {
            bail!(unknown());
        };
        if new == text {
            return Ok(None);
        }
        let kept = util::unique(util::with_suffix(
            &file,
            &format!(".before-nisse-{}", util::stamp()),
        ));
        util::copy_keep_time(&file, &kept).map_err(|_| unknown())?;
        let part = util::unique(util::with_suffix(&file, ".nisse-part"));
        let write = || -> std::io::Result<()> {
            let mut f = fs::File::create_new(&part)?;
            std::io::Write::write_all(&mut f, new.as_bytes())?;
            f.set_permissions(fs::metadata(&file)?.permissions())?;
            f.sync_all()?;
            fs::rename(&part, &file)
        };
        if let Err(e) = write() {
            let _ = fs::remove_file(&part); // only the unfinished new file; the old one is untouched
            bail!(Msg::SteamConfigNotWritten {
                file: file.as_path().into(),
                error: e.to_string(),
            });
        }
        Ok(Some(kept))
    }

    pub fn proton_for(
        &self,
        appid: u64,
        override_dir: Option<&Path>,
    ) -> std::result::Result<(PathBuf, Msg), Msg> {
        let cfg = vdf_load(&self.root.join("config/config.vdf"));
        let mapping = cfg.path(&[
            "installconfigstore",
            "software",
            "valve",
            "steam",
            "compattoolmapping",
        ]);
        for key in [appid.to_string(), "0".to_string()] {
            let tool = mapping
                .and_then(|m| m.get(&key))
                .and_then(|e| e.get("name"))
                .and_then(Vdf::as_str)
                .unwrap_or("")
                .to_string();
            if tool.is_empty() {
                continue;
            }
            if key == "0" && override_dir.is_some() {
                break; // an explicit --proton beats the global default
            }
            return match (self.resolve_tool(&tool), key == "0") {
                (Some(d), false) => Ok((d, Msg::ProtonGameSetting { tool })),
                (Some(d), true) => Ok((d, Msg::ProtonSteamDefault { tool })),
                (None, false) => Err(Msg::ProtonGameSettingMissing { tool }),
                (None, true) => Err(Msg::ProtonSteamDefaultMissing { tool }),
            };
        }
        match override_dir {
            Some(d) if tool_dir_ok(d) => Ok((d.to_path_buf(), Msg::ProtonOption)),
            Some(d) => Err(Msg::ProtonOptionWrong { folder: d.into() }),
            None => Err(Msg::ProtonUnknown),
        }
    }

    /// The game's cover picture as Steam keeps it for its own library, if it is there. Steam has put
    /// them in `appcache/librarycache/<appid>/` (sometimes one folder deeper) and, in older versions,
    /// directly in `librarycache` as `<appid>_library_600x900.jpg`.
    pub fn cover(&self, appid: u64) -> Option<PathBuf> {
        cover_in(&self.root.join("appcache/librarycache"), appid)
    }

    /// The Proton to use when neither the game nor Steam's settings name one Nisse can read: the newest
    /// stable Valve Proton ("Proton 10.0"), else Proton Experimental, else the first one installed.
    pub fn likely_default(&self) -> Option<(String, PathBuf)> {
        likely_default(self.protons())
    }

    /// Every Proton that is installed: Valve's own (installed like games) and custom ones, by name.
    pub fn protons(&self) -> Vec<(String, PathBuf)> {
        let mut out: Vec<(String, PathBuf)> = Vec::new();
        let mut add = |d: PathBuf| {
            let name = d.file_name().map(|n| n.to_string_lossy().into_owned());
            if let Some(name) = name.filter(|_| tool_dir_ok(&d))
                && !out.iter().any(|(_, p)| *p == d)
            {
                out.push((name, d));
            }
        };
        for lib in &self.libs {
            for d in sorted_dirs(&lib.join("steamapps/common")) {
                let n = d.file_name().unwrap_or_default().to_string_lossy();
                if n.starts_with("Proton") && d.join("toolmanifest.vdf").is_file() {
                    add(d);
                }
            }
        }
        for base in &self.tool_dirs {
            for d in sorted_dirs(base) {
                add(d);
            }
        }
        out
    }

    /// Steam compatibility tool internal name -> folder containing 'proton'.
    pub fn resolve_tool(&self, name: &str) -> Option<PathBuf> {
        let lname = name.to_lowercase();
        for base in &self.tool_dirs {
            let Ok(rd) = fs::read_dir(base) else {
                continue;
            };
            let mut dirs: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            dirs.sort();
            // Usually one tool per subfolder; a manifest directly in the folder is also allowed.
            for d in std::iter::once(base.clone()).chain(dirs) {
                let vdf = vdf_load(&d.join("compatibilitytool.vdf"));
                let Some(Vdf::Map(tools)) = vdf.path(&["compatibilitytools", "compat_tools"])
                else {
                    continue;
                };
                for (tname, info) in tools {
                    if *tname == lname {
                        let install = info
                            .get("install_path")
                            .and_then(Vdf::as_str)
                            .unwrap_or(".");
                        let dir = normalize(&d.join(install));
                        if tool_dir_ok(&dir) {
                            return Some(dir);
                        }
                    }
                }
            }
        }
        // Valve's own Proton builds, installed like games under steamapps/common.
        let patterns: Vec<String> = match lname.as_str() {
            "proton_experimental" => vec!["^Proton - Experimental$".into()],
            "proton_hotfix" => vec!["^Proton Hotfix$".into()],
            n => match n.strip_prefix("proton_") {
                Some(v) if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => {
                    // proton_9 -> "Proton 9.0", proton_10 -> "Proton 10.0". Older names join
                    // major and minor: proton_513 -> "Proton 5.13", proton_63 -> "Proton 6.3".
                    let mut p = vec![format!(r"^Proton {v}\.\d+.*$")];
                    if v.len() > 1 {
                        p.push(format!(r"^Proton {}\.{}(\D.*)?$", &v[..1], &v[1..]));
                    }
                    p
                }
                _ => Vec::new(),
            },
        };
        for pat in patterns {
            let re = Regex::new(&pat).ok()?;
            for lib in &self.libs {
                let Ok(rd) = fs::read_dir(lib.join("steamapps/common")) else {
                    continue;
                };
                let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                dirs.sort();
                for d in dirs {
                    let n = d
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if re.is_match(&n) && tool_dir_ok(&d) {
                        return Some(d);
                    }
                }
            }
        }
        None
    }
}

fn sorted_dirs(base: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(base)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    dirs.sort();
    dirs
}

/// See [`Steam::likely_default`].
fn likely_default(all: Vec<(String, PathBuf)>) -> Option<(String, PathBuf)> {
    // "Proton 9.0", "Proton 10.0": numbers compared as numbers; betas and hotfixes don't count
    let stable = |name: &str| {
        let v = name.strip_prefix("Proton ")?;
        let (major, minor) = v.split_once('.')?;
        Some((major.parse::<u32>().ok()?, minor.parse::<u32>().ok()?))
    };
    let newest = all
        .iter()
        .filter_map(|(n, d)| stable(n).map(|v| (v, n, d)))
        .max_by_key(|(v, _, _)| *v)
        .map(|(_, n, d)| (n.clone(), d.clone()));
    newest
        .or_else(|| {
            all.iter()
                .find(|(n, _)| n == "Proton - Experimental")
                .cloned()
        })
        .or_else(|| all.into_iter().next())
}

pub fn tool_dir_ok(d: &Path) -> bool {
    util::is_executable(&d.join("proton"))
}

/// Remove "." and ".." components without touching the filesystem.
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Minimal Valve KeyValues (text VDF). Keys are lower-cased.
#[derive(Debug, Clone, PartialEq)]
pub enum Vdf {
    Str(String),
    Map(Vec<(String, Vdf)>),
}

impl Vdf {
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Map(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            Vdf::Str(_) => None,
        }
    }
    pub fn path(&self, keys: &[&str]) -> Option<&Vdf> {
        keys.iter().try_fold(self, |v, k| v.get(k))
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Vdf::Str(s) => Some(s),
            Vdf::Map(_) => None,
        }
    }
}

/// A compatibility tool that runs a game's Linux version (Steam Linux Runtime), unlike Proton.
pub(crate) fn linux_runtime(tool: &str) -> bool {
    let tool = tool.to_lowercase();
    ["steamlinuxruntime", "steamrt"]
        .iter()
        .any(|name| tool.starts_with(name))
        || tool == "legacysteamruntime"
}

/// The download packages an appmanifest says are installed (its InstalledDepots), in its order.
pub fn installed_depots(acf: &Path) -> Vec<u64> {
    match vdf_load(acf).path(&["appstate", "installeddepots"]) {
        Some(Vdf::Map(m)) => m.iter().filter_map(|(k, _)| k.parse().ok()).collect(),
        _ => Vec::new(),
    }
}

/// Read a VDF file; a missing or unreadable file gives an empty map.
pub fn vdf_load(path: &Path) -> Vdf {
    let txt = fs::read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    vdf_parse(&txt)
}

/// Only \" and \\ are decoded (what Steam writes for quotes and Windows paths); any other
/// backslash is kept as it is.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some(e @ ('"' | '\\')) => out.push(e),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

pub fn vdf_parse(txt: &str) -> Vdf {
    let toks: Vec<(String, Option<char>)> = VDF_TOKEN
        .captures_iter(txt)
        .filter_map(|c| match (c.get(1), c.get(2)) {
            (_, Some(b)) => Some((String::new(), b.as_str().chars().next())),
            (Some(t), None) => Some((unescape(t.as_str()), None)),
            (None, None) => None, // a // comment
        })
        .collect();
    let mut pos = 0;
    fn block(toks: &[(String, Option<char>)], pos: &mut usize) -> Vdf {
        let mut items = Vec::new();
        while *pos < toks.len() {
            let (s, br) = &toks[*pos];
            *pos += 1;
            match br {
                Some('}') => return Vdf::Map(items),
                Some(_) => continue,
                None => {}
            }
            if *pos < toks.len() && toks[*pos].1 == Some('{') {
                *pos += 1;
                let v = block(toks, pos);
                items.push((s.to_lowercase(), v));
            } else if *pos < toks.len() {
                items.push((s.to_lowercase(), Vdf::Str(toks[*pos].0.clone())));
                *pos += 1;
            }
        }
        Vdf::Map(items)
    }
    block(&toks, &mut pos)
}

/// A compatibility tool's name as people know it: "proton_experimental" -> "Proton Experimental",
/// "proton_9" -> "Proton 9", "proton_hotfix" -> "Proton Hotfix"; other names (custom tools) as they are.
pub fn tool_label(name: &str) -> String {
    match name.strip_prefix("proton_") {
        Some("experimental") => "Proton Experimental".into(),
        Some("hotfix") => "Proton Hotfix".into(),
        Some(v) if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => format!("Proton {v}"),
        _ => name.into(),
    }
}

/// `config.vdf`'s text with `tool` chosen for each of `appids` that has no choice yet (no entry, or one
/// with an empty name, which Steam leaves when "Force" is unticked), written the way Steam writes it
/// (tabs, priority 250 like a choice in a game's Properties). Everything else stays as it was, byte for
/// byte. None: not the layout of Steam's config.vdf, or the result doesn't read back as intended.
fn with_tools(txt: &str, tool: &str, appids: &[u64]) -> Option<String> {
    const STEAM: [&str; 4] = ["installconfigstore", "software", "valve", "steam"];
    let mapping = |p: &[String]| p.len() == 5 && p[..4] == STEAM && p[4] == "compattoolmapping";
    let mut path: Vec<String> = Vec::new();
    let mut key: Option<String> = None;
    let (mut steam_end, mut mapping_end) = (None, None);
    // games with an entry, and where its name's value is (with the quotes)
    let mut entries: BTreeMap<String, Option<(std::ops::Range<usize>, String)>> = BTreeMap::new();
    for c in VDF_TOKEN.captures_iter(txt) {
        let whole = c.get(0)?.range();
        match (c.get(1), c.get(2).map(|b| b.as_str())) {
            (_, Some("{")) => path.push(key.take()?.to_lowercase()),
            (_, Some(_)) => {
                if path == STEAM {
                    steam_end = Some(whole.start);
                } else if mapping(&path) {
                    mapping_end = Some(whole.start);
                }
                path.pop()?;
                key = None;
            }
            (Some(text), None) => match key.take() {
                // a value
                Some(k) => {
                    if path.len() == 6 && mapping(&path[..5]) && k.eq_ignore_ascii_case("name") {
                        entries.insert(path[5].clone(), Some((whole, unescape(text.as_str()))));
                    }
                }
                None => {
                    let k = unescape(text.as_str());
                    if mapping(&path) {
                        entries.entry(k.to_lowercase()).or_insert(None);
                    }
                    key = Some(k);
                }
            },
            (None, None) => {} // a comment
        }
    }
    if !path.is_empty() || key.is_some() {
        return None;
    }
    let mut ids: Vec<u64> = appids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let quoted = format!("\"{}\"", tool.replace('\\', "\\\\").replace('"', "\\\""));
    // (where, how much to replace, the new text); an entry without a name can't be added safely
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut added: Vec<String> = Vec::new();
    let mut set: Vec<String> = Vec::new();
    for id in ids.iter().map(u64::to_string) {
        match entries.get(&id) {
            None => added.push(id.clone()),
            Some(Some((span, name))) if name.is_empty() => {
                edits.push((span.start, span.len(), quoted.clone()))
            }
            Some(Some(_)) => continue, // chosen already
            Some(None) => return None,
        }
        set.push(id);
    }
    if set.is_empty() {
        return Some(txt.to_string());
    }
    let tabs = |n: usize| "\t".repeat(n);
    let blocks: String = added
        .iter()
        .map(|id| {
            format!(
                "{0}\"{id}\"\n{0}{{\n{1}\"name\"\t\t{quoted}\n{1}\"config\"\t\t\"\"\n{1}\"priority\"\t\t\"250\"\n{0}}}\n",
                tabs(5),
                tabs(6)
            )
        })
        .collect();
    if !blocks.is_empty() {
        let (at, add) = match (mapping_end, steam_end) {
            (Some(at), _) => (at, blocks),
            (None, Some(at)) => (
                at,
                format!("{0}\"CompatToolMapping\"\n{0}{{\n{blocks}{0}}}\n", tabs(4)),
            ),
            (None, None) => return None,
        };
        // before the line of the closing brace, or right before it if it shares a line with other text
        let line = txt[..at].rfind('\n').map_or(0, |n| n + 1);
        edits.push(if txt[line..at].trim().is_empty() {
            (line, 0, add)
        } else {
            (at, 0, format!("\n{add}"))
        });
    }
    edits.sort_by_key(|(at, ..)| std::cmp::Reverse(*at));
    let mut new = txt.to_string();
    for (at, len, text) in edits {
        new.replace_range(at..at + len, &text);
    }
    // read back as a check: these games have the tool, and everything else is as it was
    let read = |t: &str| vdf_parse(t).path(&STEAM).cloned();
    let (Some(Vdf::Map(old)), Some(Vdf::Map(now))) = (read(txt), read(&new)) else {
        return None;
    };
    let same = |a: &Vdf, b: &Vdf, id: &str| {
        let (Vdf::Map(a), Vdf::Map(b)) = (a, b) else {
            return a == b;
        };
        let name = |m: &[(String, Vdf)]| {
            m.iter()
                .filter(|(k, _)| k != "name")
                .cloned()
                .collect::<Vec<_>>()
        };
        if set.iter().any(|s| s == id) {
            name(a) == name(b)
        } else {
            a == b
        }
    };
    let kept = old.iter().all(|(k, v)| match (k.as_str(), v) {
        ("compattoolmapping", Vdf::Map(games)) => games.iter().all(|(id, e)| {
            let m = now.iter().find(|(k, _)| k == "compattoolmapping");
            m.and_then(|(_, m)| m.get(id))
                .is_some_and(|n| same(e, n, id))
        }),
        _ => now.iter().any(|(k2, v2)| k2 == k && v2 == v),
    });
    let now = Vdf::Map(now);
    let chosen = set.iter().all(|id| {
        let name = now.path(&["compattoolmapping", id, "name"]);
        name.and_then(Vdf::as_str) == Some(tool)
    });
    (kept && chosen).then_some(new)
}

/// A game's cover picture in a Steam picture cache (`appcache/librarycache`, see `Steam::cover`); also one
/// of a Windows Steam on a Windows drive.
pub fn cover_in(cache: &Path, appid: u64) -> Option<PathBuf> {
    let dir = cache.join(appid.to_string());
    let names = ["library_600x900.jpg", "library_capsule.jpg", "header.jpg"];
    for name in names {
        let mut places = vec![dir.join(name)];
        places.extend(sorted_dirs(&dir).into_iter().map(|d| d.join(name)));
        places.push(cache.join(format!("{appid}_{name}")));
        if let Some(p) = places.into_iter().find(|p| p.is_file()) {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn likely_default_proton() {
        let p = |names: &[&str]| -> Vec<(String, PathBuf)> {
            names
                .iter()
                .map(|n| (n.to_string(), PathBuf::from(format!("/t/{n}"))))
                .collect()
        };
        let name = |names: &[&str]| super::likely_default(p(names)).map(|(n, _)| n);
        assert_eq!(
            name(&[
                "Proton 9.0 (Beta)",
                "Proton 9.0",
                "Proton 10.0",
                "Proton - Experimental"
            ]),
            Some("Proton 10.0".into()),
            "the newest stable, numbers as numbers"
        );
        assert_eq!(
            name(&["GE-Proton10-1", "Proton - Experimental", "Proton Hotfix"]),
            Some("Proton - Experimental".into())
        );
        assert_eq!(name(&["GE-Proton10-1"]), Some("GE-Proton10-1".into()));
        assert_eq!(name(&[]), None);
    }

    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn write(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    /// A folder with an executable `proton` in it.
    fn proton(dir: &Path) {
        let exe = dir.join("proton");
        write(&exe, "#!/bin/sh\n");
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn manifest(lib: &Path, id: u64, name: &str, installdir: &str) {
        write(
            &lib.join(format!("steamapps/appmanifest_{id}.acf")),
            &format!(
                "\"AppState\"\n{{\n \"appid\" \"{id}\"\n \"name\" \"{name}\"\n \"installdir\" \"{installdir}\"\n \"UserConfig\" {{ \"language\" \"english\" }}\n}}\n"
            ),
        );
    }

    /// Mock Steam: root folder plus a second library; game 10 in the root, game 20 in lib2.
    /// A third listed library has no steamapps folder and must be ignored.
    fn mock() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(t.path()).unwrap();
        let (root, lib2) = (base.join("steam"), base.join("lib2"));
        write(
            &root.join("steamapps/libraryfolders.vdf"),
            &format!(
                "\"libraryfolders\"\n{{\n \"0\" {{ \"path\" \"{}\" }}\n \"1\" {{ \"path\" \"{}\" }}\n \"2\" {{ \"path\" \"{}\" }}\n}}\n",
                root.display(),
                lib2.display(),
                base.join("gone").display()
            ),
        );
        manifest(&root, 10, r#"Foo \"Bar\""#, "Foo");
        manifest(&lib2, 20, "Second", "Second");
        (t, root, lib2)
    }

    /// config.vdf as Steam writes it: tabs, one entry per line.
    const CONFIG: &str = "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"AutoUpdateWindowEnabled\"\t\t\"0\"\n\t\t\t\t\"CompatToolMapping\"\n\t\t\t\t{\n\t\t\t\t\t\"10\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"name\"\t\t\"proton_9\"\n\t\t\t\t\t\t\"config\"\t\t\"\"\n\t\t\t\t\t\t\"priority\"\t\t\"250\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t\t\"Path\"\t\t\"C:\\\\x \\\"q\\\"\"\n\t\t\t}\n\t\t}\n\t}\n}\n";

    #[test]
    fn tools_written_like_steam() {
        let new = with_tools(CONFIG, "proton_experimental", &[20, 10, 20]).unwrap();
        // only added: the entry for 20, once, before the mapping's closing line; 10 keeps its choice
        let entry = "\t\t\t\t\t\"20\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"name\"\t\t\"proton_experimental\"\n\t\t\t\t\t\t\"config\"\t\t\"\"\n\t\t\t\t\t\t\"priority\"\t\t\"250\"\n\t\t\t\t\t}\n";
        let at = CONFIG.find("\t\t\t\t}\n\t\t\t\t\"Path\"").unwrap();
        assert_eq!(new, format!("{}{entry}{}", &CONFIG[..at], &CONFIG[at..]));
        // nothing to add: the same text
        assert_eq!(with_tools(&new, "proton_9", &[10, 20]).unwrap(), new);

        // no mapping yet: one is made in "Steam"; a one-line file works too
        let one_line = r#""InstallConfigStore" { "Software" { "Valve" { "Steam" { "x" "1" } } } }"#;
        let made = with_tools(one_line, "GE \"9\"", &[30]).unwrap();
        let read = vdf_parse(&made);
        let steam = ["installconfigstore", "software", "valve", "steam"];
        let tool = read.path(&[&steam[..], &["compattoolmapping", "30", "name"]].concat());
        assert_eq!(tool.and_then(Vdf::as_str), Some("GE \"9\""));
        assert_eq!(
            read.path(&[&steam[..], &["x"]].concat())
                .and_then(Vdf::as_str),
            Some("1")
        );

        // an entry with an empty name (Force unticked) gets the tool; its other values stay
        let unticked = CONFIG.replace("\"proton_9\"", "\"\"");
        let new = with_tools(&unticked, "proton_experimental", &[10]).unwrap();
        assert_eq!(new, CONFIG.replace("proton_9", "proton_experimental"));
        // an entry without a name: not guessed at
        let no_name = CONFIG.replace("\t\t\t\t\t\t\"name\"\t\t\"proton_9\"\n", "");
        assert_eq!(with_tools(&no_name, "p", &[10]), None);
        // comments are skipped, even with quotes and braces in them
        let commented = CONFIG.replace("\"Path\"", "// a \"note\" {\n\t\t\t\t\"Path\"");
        let new = with_tools(&commented, "proton_experimental", &[20]).unwrap();
        assert!(new.contains("// a \"note\" {") && new.contains("\"20\""));

        // not Steam's settings, or broken: no text, so nothing is written
        assert_eq!(with_tools(r#""Other" { "a" "b" }"#, "p", &[1]), None);
        assert_eq!(with_tools(&CONFIG[..CONFIG.len() - 3], "p", &[1]), None);
        assert_eq!(with_tools("", "p", &[1]), None);
    }

    #[test]
    fn choose_tool_keeps_the_old_settings() {
        let (_t, root, _) = mock();
        let file = root.join("config/config.vdf");
        let s = Steam::at(&root);
        assert_eq!(s.proton_to_choose(), None, "no Proton installed");
        // only custom tools and an old stable Valve Proton: that one, by Steam's name for it
        proton(&root.join("compatibilitytools.d/GE-Proton10-4"));
        let valve = |name: &str| {
            let dir = root.join("steamapps/common").join(name);
            proton(&dir);
            write(&dir.join("toolmanifest.vdf"), "\"manifest\" { }");
        };
        valve("Proton 5.13");
        assert_eq!(s.proton_to_choose().as_deref(), Some("proton_513"));
        valve("Proton 10.0");
        assert_eq!(
            s.proton_to_choose().as_deref(),
            Some("proton_10"),
            "the newest"
        );
        assert!(
            s.choose_tool("proton_experimental", &[20]).is_err(),
            "no config.vdf"
        );
        assert!(!file.exists(), "nothing made");

        write(&file, CONFIG);
        proton(&root.join("steamapps/common/Proton - Experimental"));
        assert_eq!(s.proton_to_choose().as_deref(), Some("proton_experimental"));
        let kept = s
            .choose_tool("proton_experimental", &[20])
            .unwrap()
            .unwrap();
        assert_eq!(
            fs::read_to_string(&kept).unwrap(),
            CONFIG,
            "the old settings, kept"
        );
        assert!(kept.to_string_lossy().contains("config.vdf.before-nisse-"));
        assert_eq!(s.game_tool(20).as_deref(), Some("proton_experimental"));
        assert_eq!(
            s.game_tool(10).as_deref(),
            Some("proton_9"),
            "its own choice stays"
        );
        assert_eq!(
            s.choose_tool("proton_9", &[10, 20]).unwrap(),
            None,
            "nothing to change"
        );
        let names: Vec<_> = fs::read_dir(root.join("config"))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(names.len(), 2, "config.vdf and one kept copy, no leftovers");

        // config.vdf is a link: the file it points to changes, the link stays
        let elsewhere = root.join("elsewhere/config.vdf");
        write(&elsewhere, CONFIG);
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &file).unwrap();
        assert!(
            s.choose_tool("proton_experimental", &[30])
                .unwrap()
                .is_some()
        );
        assert!(file.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(s.game_tool(30).as_deref(), Some("proton_experimental"));

        // Steam's own default wins when it is installed
        let with_default = CONFIG.replace("\"10\"", "\"0\"");
        write(&file, &with_default);
        assert_eq!(
            s.proton_to_choose().as_deref(),
            Some("proton_experimental"),
            "proton_9 not installed"
        );
        proton(&root.join("steamapps/common/Proton 9.0"));
        assert_eq!(s.proton_to_choose().as_deref(), Some("proton_9"));
    }

    #[test]
    fn tool_labels() {
        assert_eq!(tool_label("proton_experimental"), "Proton Experimental");
        assert_eq!(tool_label("proton_hotfix"), "Proton Hotfix");
        assert_eq!(tool_label("proton_10"), "Proton 10");
        assert_eq!(tool_label("GE-Proton10-4"), "GE-Proton10-4");
        assert_eq!(tool_label("proton_"), "proton_");
    }

    #[test]
    fn game_tool_and_installed_depots() {
        let (_t, root, lib2) = mock();
        write(
            &root.join("config/config.vdf"),
            r#""InstallConfigStore" { "Software" { "Valve" { "Steam" { "CompatToolMapping" {
                "0" { "name" "proton_9" }
                "10" { "name" "proton_experimental" }
                "20" { "name" "" }
                "20" { "name" "proton_9" }
                "10" { "name" "proton_9" }
            } } } } }"#,
        );
        let s = Steam::at(&root);
        let all: Vec<_> = s.game_tools().into_iter().collect();
        assert_eq!(
            all,
            [(0, "proton_9".into()), (10, "proton_experimental".into())],
            "the first entry of a game counts"
        );
        assert_eq!(s.game_tool(10).as_deref(), Some("proton_experimental"));
        assert_eq!(s.game_tool(20), None, "empty: nothing chosen");
        assert_eq!(s.game_tool(30), None, "the global default doesn't count");
        let acf = lib2.join("steamapps/appmanifest_20.acf");
        write(
            &acf,
            r#""AppState" { "appid" "20" "InstalledDepots" { "22" { "manifest" "1" } "21" { "manifest" "2" } } }"#,
        );
        assert_eq!(installed_depots(&acf), [22, 21]);
        assert!(installed_depots(&lib2.join("none.acf")).is_empty());
    }

    #[test]
    fn linux_runtimes_are_no_proton() {
        for t in [
            "steamlinuxruntime",
            "SteamLinuxRuntime_sniper",
            "steamrt4-any",
            "legacysteamruntime",
        ] {
            assert!(linux_runtime(t), "{t}");
        }
        assert!(!linux_runtime("proton_experimental") && !linux_runtime("GE-Proton11-11"));
    }

    #[test]
    fn play_dates_from_appmanifest_and_account() {
        let (_t, root, lib2) = mock();
        // game 20's appmanifest has a date; game 10's (an older one) has none
        write(
            &lib2.join("steamapps/appmanifest_20.acf"),
            r#""AppState" { "appid" "20" "name" "Second" "installdir" "Second" "LastPlayed" "1700000000" }"#,
        );
        // the accounts' notes: 10 played on another PC, 20 older than its appmanifest, 30 not installed
        let config = |account: &str, apps: &str| {
            write(
                &root.join(format!("userdata/{account}/config/localconfig.vdf")),
                &format!(
                    r#""UserLocalConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ {apps} }} }} }} }} }}"#
                ),
            );
        };
        config(
            "1",
            r#""10" { "LastPlayed" "1600000000" "Playtime" "319" } "20" { "LastPlayed" "1500000000" }"#,
        );
        config(
            "2",
            r#""10" { "LastPlayed" "1650000000" } "30" { "LastPlayed" "1600000000" } "x" { }"#,
        );
        let dates = Steam::at(&root).play_dates();
        assert_eq!(
            dates.get(&10),
            Some(&1_650_000_000),
            "the newest of the accounts"
        );
        assert_eq!(
            dates.get(&20),
            Some(&1_700_000_000),
            "the newer of the two places"
        );
        assert_eq!(dates.len(), 2, "only installed games");
    }

    #[test]
    fn reads_libraries_and_games() {
        let (_t, root, lib2) = mock();
        let s = Steam::at(&root);
        assert_eq!(s.libs, vec![root.clone(), lib2.clone()]);
        assert_eq!(s.missing_libs, vec![root.with_file_name("gone")]);
        assert_eq!(s.games[&10].name, r#"Foo "Bar""#);
        assert_eq!(s.games[&10].installdir, "Foo");
        assert_eq!(s.games[&20].lib, lib2);
        assert_eq!(s.compat_dir(20), Some(lib2.join("steamapps/compatdata/20")));
        assert_eq!(s.compat_dir(99), None);
    }

    #[test]
    fn prefix_comes_from_games_own_library() {
        let (_t, root, lib2) = mock();
        let pfx = |lib: &Path, id: u64| lib.join(format!("steamapps/compatdata/{id}/pfx"));
        // Left-over prefix in the wrong library: not the one Steam uses for game 20.
        fs::create_dir_all(pfx(&root, 20).join("drive_c")).unwrap();
        let s = Steam::at(&root);
        assert_eq!(s.find_prefix(20), None);
        fs::create_dir_all(pfx(&lib2, 20).join("drive_c")).unwrap();
        assert_eq!(s.find_prefix(20), Some(pfx(&lib2, 20)));
        // Not installed: any library.
        fs::create_dir_all(pfx(&lib2, 30).join("drive_c")).unwrap();
        assert_eq!(s.find_prefix(30), Some(pfx(&lib2, 30)));
    }

    #[test]
    fn proton_choice_order() {
        let (t, root, lib2) = mock();
        write(
            &root.join("config/config.vdf"),
            r#""InstallConfigStore" { "Software" { "Valve" { "Steam" { "CompatToolMapping" {
                "20" { "name" "MyTool" }
                "40" { "name" "SomethingGone" }
                "0"  { "name" "proton_9" }
            } } } } }"#,
        );
        let my = root.join("compatibilitytools.d/My");
        proton(&my);
        write(
            &my.join("compatibilitytool.vdf"),
            r#""compatibilitytools" { "compat_tools" { "MyTool" { "install_path" "." } } }"#,
        );
        let p9 = lib2.join("steamapps/common/Proton 9.0");
        proton(&p9);
        let other = t.path().join("other");
        proton(&other);
        let s = Steam::at(&root);

        let (dir, how) = s.proton_for(20, None).unwrap();
        assert_eq!(
            (dir, how.to_string().as_str()),
            (my, "(game's Steam setting: MyTool)")
        );
        let (dir, how) = s.proton_for(10, None).unwrap();
        assert_eq!(
            (dir, how.to_string().as_str()),
            (p9, "(Steam default setting: proton_9)")
        );
        // --proton beats the global default, but not a game's own setting
        let (dir, how) = s.proton_for(10, Some(&other)).unwrap();
        assert_eq!(
            (dir, how.to_string().as_str()),
            (other.clone(), "(--proton)")
        );
        assert!(
            s.proton_for(20, Some(&other))
                .unwrap()
                .1
                .to_string()
                .contains("MyTool")
        );
        assert!(
            s.proton_for(10, Some(&t.path().join("nothing")))
                .unwrap_err()
                .to_string()
                .contains("no executable")
        );
        assert!(
            s.proton_for(40, None)
                .unwrap_err()
                .to_string()
                .contains("not found")
        );
    }

    #[test]
    fn valve_proton_names() {
        let (_t, root, lib2) = mock();
        let common = lib2.join("steamapps/common");
        for n in [
            "Proton 4.11",
            "Proton 5.13",
            "Proton 6.3",
            "Proton 10.0",
            "Proton - Experimental",
        ] {
            proton(&common.join(n));
        }
        let s = Steam::at(&root);
        let found = |name: &str| {
            s.resolve_tool(name)
                .map(|d| d.file_name().unwrap().to_owned())
        };
        assert_eq!(found("proton_513").unwrap(), "Proton 5.13");
        assert_eq!(found("proton_63").unwrap(), "Proton 6.3");
        assert_eq!(found("proton_411").unwrap(), "Proton 4.11");
        assert_eq!(found("proton_10").unwrap(), "Proton 10.0");
        assert_eq!(
            found("Proton_Experimental").unwrap(),
            "Proton - Experimental"
        );
        assert_eq!(found("proton_42"), None); // "Proton 4.11" must not match 4.2
        assert_eq!(found("proton_hotfix"), None);
    }

    #[test]
    fn tool_manifest_directly_in_tool_folder() {
        let (t, root, _lib2) = mock();
        let extra = t.path().join("extra");
        let install = t.path().join("tools/direct");
        proton(&install);
        write(
            &extra.join("compatibilitytool.vdf"),
            &format!(
                r#""compatibilitytools" {{ "compat_tools" {{ "Direct" {{ "install_path" "{}" }} }} }}"#,
                install.display()
            ),
        );
        let mut s = Steam::at(&root);
        assert_eq!(s.resolve_tool("direct"), None);
        s.tool_dirs.push(extra);
        assert_eq!(s.resolve_tool("direct"), Some(install));
    }

    #[test]
    fn vdf_nested_and_comments() {
        let v = vdf_parse(
            r#""compatibilitytools" { "compat_tools" { "GE-Proton11-11" // comment
              { "install_path" "." "display_name" "GE" } } }"#,
        );
        let tools = v.path(&["compatibilitytools", "compat_tools"]).unwrap();
        assert_eq!(
            tools
                .get("ge-proton11-11")
                .unwrap()
                .get("install_path")
                .unwrap()
                .as_str(),
            Some(".")
        );
    }

    #[test]
    fn vdf_escapes() {
        let v = vdf_parse(r#""a" { "b" "x\"y" "c" "D:\\Games" "d" "keep\n" }"#);
        assert_eq!(v.path(&["a", "b"]).unwrap().as_str(), Some(r#"x"y"#));
        assert_eq!(v.path(&["a", "c"]).unwrap().as_str(), Some(r"D:\Games"));
        assert_eq!(v.path(&["a", "d"]).unwrap().as_str(), Some(r"keep\n"));
    }

    #[test]
    fn installed_protons() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let exe = |d: &Path| {
            fs::create_dir_all(d).unwrap();
            let p = d.join("proton");
            fs::write(&p, "").unwrap();
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        };
        let common = root.join("steamapps/common");
        exe(&common.join("Proton 9.0"));
        fs::write(common.join("Proton 9.0/toolmanifest.vdf"), "").unwrap();
        exe(&common.join("Proton Game")); // a game called like that
        exe(&root.join("compatibilitytools.d/GE-Proton10-1"));
        fs::create_dir_all(root.join("compatibilitytools.d/broken")).unwrap();
        fs::write(root.join("steamapps/libraryfolders.vdf"), "").unwrap();
        let names: Vec<String> = Steam::at(root).protons().into_iter().map(|p| p.0).collect();
        assert_eq!(names, ["Proton 9.0", "GE-Proton10-1"]);
    }

    #[test]
    fn covers() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        fs::create_dir_all(root.join("steamapps")).unwrap();
        fs::write(root.join("steamapps/libraryfolders.vdf"), "").unwrap();
        let cache = root.join("appcache/librarycache");
        let put = |p: &str| {
            let p = cache.join(p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x").unwrap();
        };
        put("1/library_600x900.jpg");
        put("1/header.jpg");
        put("2/abc/library_600x900.jpg");
        put("3/header.jpg");
        put("4_library_600x900.jpg");
        let steam = Steam::at(root);
        let cover = |id| {
            steam
                .cover(id)
                .map(|p| p.strip_prefix(&cache).unwrap().to_owned())
        };
        assert_eq!(cover(1).unwrap(), Path::new("1/library_600x900.jpg"));
        assert_eq!(cover(2).unwrap(), Path::new("2/abc/library_600x900.jpg"));
        assert_eq!(cover(3).unwrap(), Path::new("3/header.jpg"));
        assert_eq!(cover(4).unwrap(), Path::new("4_library_600x900.jpg"));
        assert_eq!(cover(5), None);
    }

    #[test]
    fn normalize_dots() {
        assert_eq!(
            normalize(Path::new("/a/b/./c/../d")),
            PathBuf::from("/a/b/d")
        );
    }
}
