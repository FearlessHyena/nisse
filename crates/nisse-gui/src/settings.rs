//! What the window remembers: ~/.config/nisse/settings.json.

use nisse_core::util;
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const BACKUP: &str = "backup_folder";
pub const DRIVE: &str = "windows_drive";
pub const MIGRATE_TO: &str = "migrate_to";
/// The drives Nisse mounted and hasn't unmounted yet ("UDisks object\nwhere"), so that they are
/// still known as Nisse's after a crash.
pub const MOUNTED: &str = "mounted_by_nisse";
/// Restore Saves starts with "Only saves" like this.
pub const SAVES_ONLY: &str = "saves_only";
/// Proton for games without their own setting; none = as Steam's default.
pub const PROTON: &str = "proton";
/// No loops, changes at once. Not saved yet: as the desktop asks (reduced_motion.rs).
pub const REDUCE_MOTION: &str = "reduce_motion";
/// "classic" (the original drawings) or "storybook" (the painted scenes).
pub const ART_STYLE: &str = "art_style";
/// Language of the window; empty = the system's.
pub const LANGUAGE: &str = "language";
/// "night", "cottage" (light) or "system".
pub const THEME: &str = "theme";
/// Compatibility is looked up online (ProtonDB, AreWeAntiCheatYet).
pub const COMPAT: &str = "compat_online";
/// Technical names are shown.
pub const TECHNICAL: &str = "technical_terms";
/// The menu on the left shows only its icons.
pub const NAV_FOLDED: &str = "menu_folded";
/// Safety copies that are never cleaned up.
pub const KEPT: &str = "kept_copies";
// Also "<page>_grid" (library, migrate, restore): the page shows its games as a grid (crate::grid_key).

/// A relative XDG_CONFIG_HOME is ignored, as the XDG spec says.
fn file() -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
        Some(p) if p.is_absolute() => p,
        _ => util::home()?.join(".config"),
    };
    Some(base.join("nisse/settings.json"))
}

pub fn path(key: &str) -> Option<PathBuf> {
    let text = read(&file()?)?.get(key)?.as_str()?.to_string();
    Some(PathBuf::from(text)).filter(|p| p.is_absolute())
}

/// Err = why it could not be remembered.
pub fn set_path(key: &str, folder: &Path) -> Result<(), String> {
    let file = file().ok_or("HOME is not set")?;
    set(&file, key, Value::from(folder.to_string_lossy()))
}

/// Remove a setting.
pub fn forget(key: &str) -> Result<(), String> {
    let file = file().ok_or("HOME is not set")?;
    set(&file, key, Value::Null)
}

/// The chosen Proton, if it is still there.
pub fn proton() -> Option<PathBuf> {
    path(PROTON).filter(|p| nisse_core::steam::tool_dir_ok(p))
}

/// None = as Steam's default. Err = why it could not be remembered.
pub fn set_proton(dir: Option<&Path>) -> Result<(), String> {
    let file = file().ok_or("HOME is not set")?;
    let value = dir.map_or(Value::Null, |d| Value::from(d.to_string_lossy()));
    set(&file, PROTON, value)
}

pub fn flag(key: &str) -> Option<bool> {
    read(&file()?)?.get(key)?.as_bool()
}

/// Err = why it could not be remembered.
pub fn set_flag(key: &str, on: bool) -> Result<(), String> {
    let file = file().ok_or("HOME is not set")?;
    set(&file, key, Value::from(on))
}

pub fn text(key: &str) -> Option<String> {
    Some(read(&file()?)?.get(key)?.as_str()?.to_string())
}

/// Err = why it could not be remembered.
pub fn set_text(key: &str, value: &str) -> Result<(), String> {
    let file = file().ok_or("HOME is not set")?;
    set(&file, key, Value::from(value))
}

pub fn paths(key: &str) -> Vec<PathBuf> {
    let all = file().and_then(|f| read(&f)).unwrap_or_default();
    let list = all.get(key).and_then(Value::as_array);
    let texts = list.into_iter().flatten().filter_map(Value::as_str);
    texts.map(PathBuf::from).collect()
}

/// Only paths that are text. Err = why they could not be remembered.
pub fn set_paths<'a>(key: &str, list: impl IntoIterator<Item = &'a PathBuf>) -> Result<(), String> {
    let file = file().ok_or("HOME is not set")?;
    let texts = list.into_iter().filter_map(|p| p.to_str());
    set(&file, key, texts.map(Value::from).collect())
}

fn read(file: &Path) -> Option<Map<String, Value>> {
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

/// Change one setting and keep all others, also ones this version doesn't know. A file that can't
/// be understood is kept under another name.
fn set(file: &Path, key: &str, value: Value) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    let mut all = match read(file) {
        Some(all) => all,
        None => {
            if file.symlink_metadata().is_ok() {
                let kept = util::with_suffix(file, &format!(".before-{}", util::stamp()));
                util::rename(file, &util::unique(kept)).map_err(text)?;
            }
            Map::new()
        }
    };
    all.insert(key.into(), value);
    fs::create_dir_all(file.parent().ok_or("no folder")?).map_err(text)?;
    // Whole or not at all. Through a link (e.g. settings kept elsewhere), its target is replaced.
    let target = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let part = util::unique(util::with_suffix(&target, ".part"));
    let json = serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?;
    let written = fs::write(&part, json).and_then(|()| fs::rename(&part, &target));
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written.map_err(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_other_settings_and_broken_files() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("nisse/settings.json");
        assert_eq!(read(&f), None);
        set(&f, "a", Value::from("1")).unwrap();
        set(&f, "b", Value::from("ü\"")).unwrap();
        set(&f, "a", Value::from("2")).unwrap();
        let all = read(&f).unwrap();
        assert_eq!(
            (all["a"].as_str(), all["b"].as_str()),
            (Some("2"), Some("ü\""))
        );
        let names = || fs::read_dir(f.parent().unwrap()).unwrap().count();
        assert_eq!(names(), 1);
        fs::write(&f, "{ broken").unwrap();
        set(&f, "a", Value::from("3")).unwrap();
        assert_eq!(read(&f).unwrap()["a"], "3");
        assert_eq!(names(), 2, "the broken file is kept");
    }
}
