//! Read-only check of Steam's own data: which installed games have a Linux version, which version is
//! installed, and whether a compatibility tool is chosen for them. Nothing is written.
//!
//!   cargo run -q -p nisse-core --example native              # every installed game with a Linux version
//!   cargo run -q -p nisse-core --example native -- 422810    # these games (installed or not)
//!   cargo run -q -p nisse-core --example native -- --library "/path/to/steamapps"
//!                                                            # a library on another drive (e.g. Windows):
//!                                                            # its appmanifests, judged with this Steam's data

use nisse_core::appinfo::Version;
use nisse_core::steam::{Steam, installed_depots, vdf_load};
use std::collections::HashSet;
use std::path::PathBuf;

fn main() {
    let steam = match Steam::locate() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e:#}");
            std::process::exit(1);
        }
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    // (appid, appmanifest) pairs to look at
    let mut games: Vec<(u64, Option<PathBuf>)> = Vec::new();
    if let Some(i) = args.iter().position(|a| a == "--library") {
        let Some(dir) = args.get(i + 1).map(PathBuf::from) else {
            eprintln!("--library needs a steamapps folder");
            std::process::exit(2);
        };
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let id = name
                .strip_prefix("appmanifest_")
                .and_then(|n| n.strip_suffix(".acf"))
                .and_then(|n| n.parse().ok());
            if let Some(id) = id {
                games.push((id, Some(e.path())));
            }
        }
    } else if !args.is_empty() {
        for a in &args {
            match a.parse::<u64>() {
                Ok(id) => games.push((id, acf(&steam, id))),
                Err(_) => {
                    eprintln!("not an appid: {a}");
                    std::process::exit(2);
                }
            }
        }
    } else {
        games = steam
            .games
            .keys()
            .map(|id| (*id, acf(&steam, *id)))
            .collect();
    }
    let wanted: HashSet<u64> = games.iter().map(|(id, _)| *id).collect();
    let Some(info) = steam.appinfo(&wanted) else {
        eprintln!("Steam's app data (appcache/appinfo) is missing or in an unknown format");
        std::process::exit(1);
    };
    let all = !args.is_empty();
    let mut rows: Vec<(String, String)> = Vec::new();
    for (id, manifest) in &games {
        let Some(app) = info.get(id) else {
            if all {
                rows.push((id.to_string(), format!("{id:>8}  (not in Steam's data)")));
            }
            continue;
        };
        if !all && (app.kind != "game" || !app.runs_on_linux()) {
            continue;
        }
        let depots = manifest
            .as_deref()
            .map(installed_depots)
            .unwrap_or_default();
        let version = match (depots.is_empty(), app.version(&depots)) {
            (true, _) => "not installed",
            (_, Version::Linux) => "Linux",
            (_, Version::Windows) => "Windows",
            (_, Version::Unknown) => "unknown",
        };
        let tool = steam.game_tool(*id).unwrap_or_else(|| "-".into());
        let launcher = manifest
            .as_deref()
            .map(vdf_load)
            .and_then(|m| {
                m.path(&["appstate", "launcherpath"])
                    .and_then(|v| v.as_str())
                    .map(|p| {
                        if p.contains(":\\") {
                            "Windows Steam"
                        } else {
                            "Linux Steam"
                        }
                    })
            })
            .unwrap_or("");
        let linux_saves: Vec<String> = app
            .overrides
            .iter()
            .filter(|o| o.os == "linux")
            .map(|o| format!("{} -> {}/{}", o.root, o.use_instead, o.add_path))
            .collect();
        rows.push((
            app.name.to_lowercase(),
            format!(
                "{id:>8}  {:34} linux:{:3}  installed:{version:13} tool:{tool:20} {launcher:13} linux size:{:>10} {}",
                app.name.chars().take(34).collect::<String>(),
                if app.runs_on_linux() { "yes" } else { "no" },
                app.linux_size().map_or("-".into(), |b| format!("{:.1} MB", b as f64 / 1e6)),
                linux_saves.join("; "),
            ),
        ));
    }
    rows.sort();
    for (_, row) in &rows {
        println!("{row}");
    }
    println!("{} shown", rows.len());
}

fn acf(steam: &Steam, id: u64) -> Option<PathBuf> {
    let g = steam.games.get(&id)?;
    Some(g.lib.join(format!("steamapps/appmanifest_{id}.acf")))
}
