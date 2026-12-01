//! Overview of the Steam games on this PC, for a GUI's library. Only reads.

use crate::doctor::{self, Advice};
use crate::msg::Msg;
use crate::steam::{Game, Steam};
use anyhow::Result;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum GameState {
    /// It has its Windows folder (prefix).
    Ready,
    /// No Windows folder yet: never started with Proton, or a Linux version that needs none.
    NotStarted,
    NeedsAttention(Msg),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameInfo {
    pub appid: u64,
    pub name: String,
    pub state: GameState,
    /// Kept copies that belong to this game.
    pub safety_copies: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Overview {
    pub steam: PathBuf,
    /// Sorted by name; Proton and other tools are left out.
    pub games: Vec<GameInfo>,
    /// All kept copies, also of games that aren't installed.
    pub safety_copies: usize,
    /// Listed by Steam, but not there (drive not mounted?).
    pub missing_libraries: Vec<PathBuf>,
    /// Their compatdata folder could not be read.
    pub unreadable_libraries: Vec<PathBuf>,
}

/// Proton versions, the Steam Linux Runtime and similar: installed like games, but not games.
fn is_tool(appid: u64, g: &Game) -> bool {
    const STEAMWORKS_REDISTRIBUTABLES: u64 = 228980;
    appid == STEAMWORKS_REDISTRIBUTABLES
        || g.lib
            .join("steamapps/common")
            .join(&g.installdir)
            .join("toolmanifest.vdf")
            .is_file()
}

pub fn load() -> Result<Overview> {
    Ok(of(&Steam::locate()?))
}

pub fn of(steam: &Steam) -> Overview {
    let mut out = Overview {
        steam: steam.root.clone(),
        missing_libraries: steam.missing_libs.clone(),
        ..Overview::default()
    };
    let mut leftovers = Vec::new();
    for lib in &steam.libs {
        match doctor::compat_dirs(lib) {
            Ok(dirs) => leftovers.extend(dirs.iter().flat_map(|c| doctor::leftovers_of(c))),
            Err(_) => out.unreadable_libraries.push(lib.clone()),
        }
    }
    out.safety_copies = leftovers.len();
    for (&appid, g) in &steam.games {
        if is_tool(appid, g) {
            continue;
        }
        let compat = g.lib.join("steamapps/compatdata");
        let mine: Vec<_> = leftovers
            .iter()
            .filter(|l| {
                l.path.strip_prefix(&compat).is_ok_and(|rel| {
                    let first = rel.components().next().map(|c| c.as_os_str().to_owned());
                    let first = first.unwrap_or_default().to_string_lossy().into_owned();
                    first.split('.').next() == Some(&appid.to_string())
                })
            })
            .collect();
        let pfx = compat.join(appid.to_string()).join("pfx");
        let state = if mine.iter().any(|l| matches!(l.advice, Advice::OnlyCopy(_))) {
            GameState::NeedsAttention(Msg::GameFolderMissingCopyLeft)
        } else if pfx.is_symlink() {
            GameState::NeedsAttention(Msg::PfxSymlinkUmu)
        } else if pfx.join("drive_c").is_dir() {
            GameState::Ready
        } else {
            GameState::NotStarted
        };
        out.games.push(GameInfo {
            appid,
            name: if g.name.is_empty() {
                appid.to_string()
            } else {
                g.name.clone()
            },
            state,
            safety_copies: mine.len(),
        });
    }
    out.games.sort_by_key(|g| g.name.to_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn game(lib: &Path, id: u64, name: &str) {
        let sa = lib.join("steamapps");
        fs::create_dir_all(sa.join("common").join(name)).unwrap();
        fs::write(
            sa.join(format!("appmanifest_{id}.acf")),
            format!(r#""AppState" {{ "appid" "{id}" "name" "{name}" "installdir" "{name}" }}"#),
        )
        .unwrap();
    }

    #[test]
    fn states_tools_and_copies() {
        let t = tempfile::tempdir().unwrap();
        let lib = t.path();
        for (id, name) in [
            (1, "b ready"),
            (2, "A new"),
            (3, "c lost"),
            (4, "d umu"),
            (5, "Proton"),
        ] {
            game(lib, id, name);
        }
        game(lib, 228980, "Redist");
        fs::write(lib.join("steamapps/common/Proton/toolmanifest.vdf"), "").unwrap();
        fs::write(lib.join("steamapps/libraryfolders.vdf"), "").unwrap();
        let c = lib.join("steamapps/compatdata");
        let mk = |p: &str| fs::create_dir_all(c.join(p)).unwrap();
        mk("1/pfx/drive_c");
        mk("1.before-umu-20260101-000000/pfx");
        mk("12.before-umu-20260101-000000/pfx"); // another game's
        mk("3.before-umu-20260101-000000/pfx");
        mk("4/drive_c");
        std::os::unix::fs::symlink(".", c.join("4/pfx")).unwrap();
        let o = of(&Steam::at(lib));
        let short: Vec<_> = o
            .games
            .iter()
            .map(|g| (g.name.as_str(), &g.state, g.safety_copies))
            .collect();
        assert_eq!(
            short,
            [
                ("A new", &GameState::NotStarted, 0),
                ("b ready", &GameState::Ready, 1),
                (
                    "c lost",
                    &GameState::NeedsAttention(Msg::GameFolderMissingCopyLeft),
                    1
                ),
                ("d umu", &GameState::NeedsAttention(Msg::PfxSymlinkUmu), 0),
            ]
        );
        assert_eq!(o.safety_copies, 3);
    }
}
