//! How well a game runs on Linux, from two community sources, kept in the cache folder:
//!
//! - ProtonDB (<https://www.protondb.com>): players' reports, summed up per game. Nisse reads the
//!   summary the website itself uses (`/api/v1/reports/summaries/<appid>.json`); it isn't a documented
//!   API, so it can change. Each lookup tells ProtonDB one Steam App ID.
//! - AreWeAntiCheatYet (<https://areweanticheatyet.com>, MIT license): which games' anti-cheat works on
//!   Linux. One file for all games, so it tells nobody which games someone has.
//!
//! Nothing here goes online unless the caller passes a `Download`; reading the cache never does.

use crate::util;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Fetch `url` into the file given; true = it worked. Tests pass their own.
pub type Download = fn(&str, &Path) -> bool;

pub const PROTONDB: &str = "https://www.protondb.com/api/v1/reports/summaries/";
pub const AWACY: &str =
    "https://raw.githubusercontent.com/AreWeAntiCheatYet/AreWeAntiCheatYet/HEAD/games.json";
/// Looked up again after this.
const FRESH: Duration = Duration::from_secs(7 * 24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Platinum,
    Gold,
    Silver,
    Bronze,
    Borked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtonDb {
    pub tier: Tier,
    /// How many reports it is made of.
    pub reports: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AntiCheatState {
    /// Works on Linux ("Supported", "Running").
    Works,
    /// Not yet; its makers said it will ("Planned").
    Planned,
    /// Doesn't work ("Broken", "Denied").
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AntiCheat {
    pub state: AntiCheatState,
    /// e.g. "Easy Anti-Cheat"
    pub names: Vec<String>,
}

/// The real curl, over https only, and not for ever.
pub fn curl(url: &str, dst: &Path) -> bool {
    std::process::Command::new("curl")
        .args(["-fsSL", "--proto", "=https", "--max-time", "30", "-o"])
        .arg(dst)
        .arg(url)
        .stdin(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn dir() -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from) {
        Some(p) if p.is_absolute() => p,
        _ => util::home()?.join(".cache"),
    };
    Some(base.join("nisse/compat"))
}

fn fresh(p: &Path) -> bool {
    let age = std::fs::metadata(p).and_then(|m| m.modified()).ok();
    age.and_then(|t| t.elapsed().ok())
        .is_some_and(|a| a < FRESH)
}

/// Download to a temporary name; it replaces `file` only when complete and `good`.
fn fetch(url: &str, file: &Path, download: Download, good: impl Fn(&[u8]) -> bool) -> bool {
    let Some(folder) = file.parent() else {
        return false;
    };
    let part = util::with_suffix(file, &format!(".part-{}", std::process::id()));
    let done = std::fs::create_dir_all(folder).is_ok()
        && download(url, &part)
        && std::fs::read(&part).is_ok_and(|b| good(&b))
        && std::fs::rename(&part, file).is_ok();
    if !done {
        let _ = std::fs::remove_file(&part);
    }
    done
}

fn tier(text: &str) -> Option<Tier> {
    Some(match text {
        "platinum" => Tier::Platinum,
        "gold" => Tier::Gold,
        "silver" => Tier::Silver,
        "bronze" => Tier::Bronze,
        "borked" => Tier::Borked,
        _ => return None,
    })
}

/// A summary file: its tier (the trending one if there is none yet) and number of reports.
fn parse_protondb(bytes: &[u8]) -> Option<ProtonDb> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let tier = ["tier", "trendingTier"]
        .iter()
        .find_map(|k| v.get(k).and_then(|t| t.as_str()).and_then(tier))?;
    Some(ProtonDb {
        tier,
        reports: v.get("total").and_then(|t| t.as_u64()).unwrap_or(0),
    })
}

/// ProtonDB's answer for this game is in the cache and less than a week old.
pub fn protondb_fresh(appid: u64) -> bool {
    dir().is_some_and(|d| fresh(&d.join(format!("protondb/{appid}.json"))))
}

/// ProtonDB's summary of a game. With `download` it is looked up when the cached one is older than a
/// week (an older one is used when that fails); without, only the cache is read.
pub fn protondb(appid: u64, download: Option<Download>) -> Option<ProtonDb> {
    let file = dir()?.join(format!("protondb/{appid}.json"));
    if let Some(download) = download.filter(|_| !fresh(&file)) {
        let url = format!("{PROTONDB}{appid}.json");
        fetch(&url, &file, download, |b| parse_protondb(b).is_some());
    }
    parse_protondb(&std::fs::read(&file).ok()?)
}

fn parse_awacy(bytes: &[u8]) -> Option<HashMap<u64, AntiCheat>> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let mut out = HashMap::new();
    for game in v.as_array()? {
        let steam = game.pointer("/storeIds/steam").and_then(|s| s.as_str());
        let Some(appid) = steam.and_then(|s| s.parse().ok()) else {
            continue;
        };
        let state = match game.get("status").and_then(|s| s.as_str()) {
            Some("Supported" | "Running") => AntiCheatState::Works,
            Some("Planned") => AntiCheatState::Planned,
            Some("Broken" | "Denied") => AntiCheatState::Blocked,
            _ => continue,
        };
        let names = game.get("anticheats").and_then(|a| a.as_array());
        let names = names.into_iter().flatten().filter_map(|n| n.as_str());
        out.insert(
            appid,
            AntiCheat {
                state,
                names: names.map(str::to_string).collect(),
            },
        );
    }
    Some(out)
}

/// AreWeAntiCheatYet's list, from the cache; empty if there is none.
pub fn anticheat() -> HashMap<u64, AntiCheat> {
    let file = dir().map(|d| d.join("awacy.json"));
    let bytes = file.and_then(|f| std::fs::read(f).ok());
    bytes.and_then(|b| parse_awacy(&b)).unwrap_or_default()
}

/// Download AreWeAntiCheatYet's list anew. Only a readable list replaces the one there is.
pub fn update_anticheat(download: Download) -> bool {
    let Some(file) = dir().map(|d| d.join("awacy.json")) else {
        return false;
    };
    fetch(AWACY, &file, download, |b| {
        parse_awacy(b).is_some_and(|l| !l.is_empty())
    })
}

/// When the list was downloaded, if it is there.
pub fn anticheat_age() -> Option<Duration> {
    let file = dir()?.join("awacy.json");
    std::fs::metadata(file)
        .ok()?
        .modified()
        .ok()?
        .elapsed()
        .ok()
}

/// Whether the list should be downloaded again (missing or older than a week).
pub fn anticheat_stale() -> bool {
    dir().is_none_or(|d| !fresh(&d.join("awacy.json")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protondb_summaries() {
        let real = br#"{"bestReportedTier":"platinum","confidence":"strong","score":0.84,"tier":"gold","total":1536,"trendingTier":"platinum"}"#;
        let p = parse_protondb(real).unwrap();
        assert_eq!((p.tier, p.reports), (Tier::Gold, 1536));
        let pending = br#"{"tier":"pending","trendingTier":"borked","total":2}"#;
        assert_eq!(parse_protondb(pending).unwrap().tier, Tier::Borked);
        assert!(parse_protondb(br#"{"tier":"pending"}"#).is_none());
        assert!(parse_protondb(b"<html>").is_none());
    }

    #[test]
    fn anticheat_list() {
        let list = br#"[
          {"name":"Halo","status":"Supported","anticheats":["Easy Anti-Cheat"],"storeIds":{"steam":"976730"}},
          {"name":"Fortnite","status":"Denied","anticheats":["Easy Anti-Cheat"],"storeIds":{"epic":{"slug":"fortnite"}}},
          {"name":"X","status":"Broken","anticheats":["BattlEye","VAC"],"storeIds":{"steam":"12"}},
          {"name":"Y","status":"Planned","anticheats":[],"storeIds":{"steam":"13"}},
          {"name":"Z","status":"Something new","storeIds":{"steam":"14"}},
          {"name":"W","storeIds":{"steam":"not a number"},"status":"Running"}
        ]"#;
        let l = parse_awacy(list).unwrap();
        assert_eq!(l.len(), 3);
        assert_eq!(l[&976730].state, AntiCheatState::Works);
        assert_eq!(l[&12].state, AntiCheatState::Blocked);
        assert_eq!(l[&12].names, ["BattlEye", "VAC"]);
        assert_eq!(l[&13].state, AntiCheatState::Planned);
        assert!(parse_awacy(b"{}").is_none());
    }

    #[test]
    fn only_good_downloads_count() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("x/a.json");
        let write = |text: &'static str| -> Download {
            match text {
                "good" => |_, p| std::fs::write(p, "[1]").is_ok(),
                _ => |_, p| std::fs::write(p, "nope").is_ok(),
            }
        };
        let good = |b: &[u8]| b == b"[1]";
        assert!(!fetch("u", &f, write("bad"), good));
        assert!(!f.exists());
        assert!(fetch("u", &f, write("good"), good));
        assert!(fresh(&f));
        assert_eq!(std::fs::read_dir(f.parent().unwrap()).unwrap().count(), 1);
    }
}
