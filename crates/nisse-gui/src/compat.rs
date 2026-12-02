//! Compatibility badges: ProtonDB's reports and AreWeAntiCheatYet's list, only when the user turned on
//! "Look up compatibility online". Without it nothing is looked up and no badge is shown.

use crate::{Tone, settings};
use nisse_core::compat::{self, AntiCheat, AntiCheatState, Download, ProtonDb, Tier};
use std::cell::Cell;
use std::collections::HashMap;

thread_local! {
    /// Downloads (tests: no network).
    pub(crate) static DOWNLOAD: Cell<Download> = const { Cell::new(compat::curl) };
    /// Between two questions to ProtonDB when all games are looked up.
    pub(crate) static PAUSE: Cell<std::time::Duration> =
        const { Cell::new(std::time::Duration::from_millis(500)) };
}

/// The user allowed looking things up online.
pub(crate) fn online() -> bool {
    settings::flag(settings::COMPAT).unwrap_or(false)
}

/// What is known about one game.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Known {
    pub protondb: Option<ProtonDb>,
    pub anticheat: Option<AntiCheat>,
}

/// From the cache only (no network): for the library.
pub(crate) fn cached(appids: impl Iterator<Item = u64>) -> HashMap<u64, Known> {
    if !online() {
        return HashMap::new();
    }
    let mut anticheat = compat::anticheat();
    appids
        .map(|id| {
            let known = Known {
                protondb: compat::protondb(id, None),
                anticheat: anticheat.remove(&id),
            };
            (id, known)
        })
        .collect()
}

/// Looked up where the cache is old (network, so away from the window): for a few games.
pub(crate) fn looked_up(appids: &[u64], download: Download) -> HashMap<u64, Known> {
    if compat::anticheat_stale() {
        compat::update_anticheat(download);
    }
    let mut anticheat = compat::anticheat();
    let found = appids.iter().map(|&id| {
        let known = Known {
            protondb: compat::protondb(id, Some(download)),
            anticheat: anticheat.remove(&id),
        };
        (id, known)
    });
    found.collect()
}

/// Every game of the library, one after another with a pause in between, so that ProtonDB isn't
/// flooded; answers less than a week old are used without asking. `progress(done, all)` after each one.
pub(crate) fn look_up_all(
    appids: &[u64],
    download: Download,
    progress: impl Fn(usize, usize),
) -> HashMap<u64, Known> {
    if compat::anticheat_stale() {
        compat::update_anticheat(download);
    }
    let mut anticheat = compat::anticheat();
    let mut out = HashMap::new();
    for (i, &id) in appids.iter().enumerate() {
        if nisse_core::util::interrupted() {
            break;
        }
        let asked = !compat::protondb_fresh(id);
        let known = Known {
            protondb: compat::protondb(id, Some(download)),
            anticheat: anticheat.remove(&id),
        };
        out.insert(id, known);
        progress(i + 1, appids.len());
        if asked {
            std::thread::sleep(PAUSE.get());
        }
    }
    out
}

/// The badge: a few plain words and a tone; empty when nothing is known.
pub(crate) fn badge(k: &Known) -> (String, Tone) {
    match &k.anticheat {
        Some(a) if a.state == AntiCheatState::Blocked => {
            return (crate::t("Anti-cheat blocks Linux"), Tone::Warning);
        }
        Some(a) if a.state == AntiCheatState::Planned => {
            return (crate::t("Anti-cheat: not on Linux yet"), Tone::Warning);
        }
        _ => {}
    }
    match k.protondb.as_ref().map(|p| p.tier) {
        Some(Tier::Platinum | Tier::Gold) => (crate::t("Runs well"), Tone::Good),
        Some(Tier::Silver | Tier::Bronze) => (crate::t("May need tweaks"), Tone::Neutral),
        Some(Tier::Borked) => (crate::t("Doesn't run"), Tone::Warning),
        None => (String::new(), Tone::Neutral),
    }
}

/// More words for a game's page, with where they come from.
pub(crate) fn details(k: &Known) -> String {
    let mut parts = Vec::new();
    if let Some(p) = &k.protondb {
        let tier = match p.tier {
            Tier::Platinum => "platinum",
            Tier::Gold => "gold",
            Tier::Silver => "silver",
            Tier::Bronze => "bronze",
            Tier::Borked => "borked",
        };
        parts.push(crate::tf(
            "ProtonDB: %0 from %1 reports",
            &[&tier, &p.reports],
        ));
    }
    if let Some(a) = &k.anticheat {
        let state = match a.state {
            AntiCheatState::Works => crate::t("works on Linux"),
            AntiCheatState::Planned => crate::t("not on Linux yet"),
            AntiCheatState::Blocked => crate::t("blocks Linux"),
        };
        let names = a.names.join(", ");
        parts.push(crate::tf("Anti-cheat (%0): %1", &[&names, &state]));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges() {
        let pdb = |tier| Some(ProtonDb { tier, reports: 3 });
        let ac = |state| {
            Some(AntiCheat {
                state,
                names: vec!["EAC".into()],
            })
        };
        let b = |protondb, anticheat| {
            badge(&Known {
                protondb,
                anticheat,
            })
        };
        assert_eq!(b(pdb(Tier::Gold), None), ("Runs well".into(), Tone::Good));
        assert_eq!(b(pdb(Tier::Bronze), None).0, "May need tweaks");
        assert_eq!(b(pdb(Tier::Borked), None).1, Tone::Warning);
        // the anti-cheat counts first: a game that runs well can still be blocked online
        let blocked = b(pdb(Tier::Platinum), ac(AntiCheatState::Blocked));
        assert_eq!(blocked, ("Anti-cheat blocks Linux".into(), Tone::Warning));
        assert_eq!(b(None, ac(AntiCheatState::Works)).0, "");
        assert_eq!(b(None, None).0, "");
        let d = details(&Known {
            protondb: pdb(Tier::Gold),
            anticheat: ac(AntiCheatState::Works),
        });
        assert_eq!(
            d,
            "ProtonDB: gold from 3 reports · Anti-cheat (EAC): works on Linux"
        );
    }
}
