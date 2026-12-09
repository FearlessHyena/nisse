//! Library: the games in Steam, filtered, searched and sorted, with their badges.

use crate::{App, CURRENT, Data, GameItem, Tone, compat, covers, filter, initials, model};
use nisse_core::overview::{self, GameState, Overview};
use slint::{ComponentHandle, SharedString};
use std::cell::RefCell;

/// Texts that come from Rust (found by tests/translations.rs).
mod text {
    pub const ATTENTION: &str = "Needs attention";
    pub const STARTED: &str = "started on Linux";
    pub const NOT_STARTED: &str = "not started on Linux";
}

thread_local! {
    /// When Steam last started the library's games, as last loaded.
    static PLAYED: RefCell<std::collections::HashMap<u64, u64>> = RefCell::default();
    /// Badges of the library's games, as last loaded.
    static COMPAT: RefCell<std::collections::HashMap<u64, compat::Known>> = RefCell::default();
}

/// What was loaded for the library: when its games were last played, and their badges.
pub(crate) fn remember(
    compat: std::collections::HashMap<u64, compat::Known>,
    played: std::collections::HashMap<u64, u64>,
) {
    COMPAT.set(compat);
    PLAYED.set(played);
}

pub(crate) fn connect(app: &App) {
    let weak = app.as_weak();
    app.global::<Data>().on_refilter(move || {
        if let Some(app) = weak.upgrade() {
            CURRENT.with(|c| show_games(&app, &c.borrow()));
        }
    });
    let weak = app.as_weak();
    app.global::<Data>().on_resort(move || {
        if let Some(app) = weak.upgrade() {
            CURRENT.with(|c| show_games(&app, &c.borrow()));
        }
    });
}

pub(crate) fn game_item(g: &overview::GameInfo) -> GameItem {
    // Only trouble gets a chip: whether a game has its Windows folder yet says little on its own (a
    // native Linux game never gets one), and the chip would crowd out the compatibility badge.
    let (status, tone, detail) = match &g.state {
        GameState::Ready => (String::new(), Tone::Good, String::new()),
        GameState::NeedsAttention(why) => {
            (crate::t(text::ATTENTION), Tone::Warning, why.to_string())
        }
        _ => (String::new(), Tone::Neutral, String::new()),
    };
    GameItem {
        name: g.name.as_str().into(),
        initials: initials(&g.name),
        has_cover: covers::has(g.appid),
        detail: detail.into(),
        status: status.into(),
        tone,
        appid: g.appid.to_string().into(),
        badge: SharedString::new(),
        badge_tone: Tone::Neutral,
        badge_tip: SharedString::new(),
        right: SharedString::new(),
        tile_status: SharedString::new(),
        tile_tone: Tone::Neutral,
        played: SharedString::new(),
    }
}

/// A grid tile always says where the game stands, like the other pages' tiles (a card only shows trouble).
fn tile_status(state: &GameState) -> (String, Tone) {
    match state {
        GameState::Ready => (crate::t(text::STARTED), Tone::Good),
        GameState::NotStarted => (crate::t(text::NOT_STARTED), Tone::Neutral),
        _ => (crate::t(text::ATTENTION), Tone::Warning),
    }
}

/// Library's filter: "all", "attention" or "not-started" (see `Data.filter`), and the search.
fn matches(g: &overview::GameInfo, filter: &str, search: &str) -> bool {
    let kind = match filter {
        "attention" => matches!(g.state, GameState::NeedsAttention(_)),
        "not-started" => g.state == GameState::NotStarted,
        _ => true,
    };
    kind && filter::name_matches(&g.name, search)
}

/// Library's Sort by menu, in its order (app.slint).
mod by {
    pub const NAME_DOWN: i32 = 1;
    pub const PLAYED: i32 = 2;
    pub const PLAYED_UP: i32 = 3;
}

pub(crate) fn show_games(app: &App, o: &Overview) {
    let data = app.global::<Data>();
    let (filter, search, how) = (data.get_filter(), data.get_search(), data.get_sort());
    let mut shown: Vec<&overview::GameInfo> = o
        .games
        .iter()
        .filter(|g| matches(g, &filter, &search))
        .collect();
    let played =
        |g: &overview::GameInfo| PLAYED.with_borrow(|p| p.get(&g.appid).copied().unwrap_or(0));
    filter::sort_by_name(&mut shown, |g| g.name.clone(), how == by::NAME_DOWN);
    let by_played = matches!(how, by::PLAYED | by::PLAYED_UP);
    if by_played {
        filter::sort_by_played(&mut shown, |g| played(g), how == by::PLAYED);
    }
    let item = |g: &&overview::GameInfo| {
        let g = *g;
        let item = game_item(g);
        let known = COMPAT
            .with_borrow(|c| c.get(&g.appid).cloned())
            .unwrap_or_default();
        let (badge, badge_tone) = compat::badge(&known);
        GameItem {
            status: crate::t(&item.status).into(),
            badge: badge.into(),
            badge_tone,
            badge_tip: compat::details(&known).into(),
            right: if by_played {
                filter::played(played(g)).into()
            } else {
                SharedString::new()
            },
            tile_status: tile_status(&g.state).0.into(),
            tile_tone: tile_status(&g.state).1,
            played: filter::played(played(g)).into(),
            ..item
        }
    };
    data.set_games(model(shown.iter().map(item).collect()));
}

/// Games were looked up: the library shows their badges now, without loading everything again.
pub(crate) fn compat_found(app: &App, found: std::collections::HashMap<u64, compat::Known>) {
    COMPAT.with_borrow_mut(|c| c.extend(found));
    CURRENT.with(|o| show_games(app, &o.borrow()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use nisse_core::msg::Msg;

    #[test]
    fn filter_and_search() {
        let g = |name: &str, state| overview::GameInfo {
            appid: 1,
            name: name.into(),
            state,
            safety_copies: 0,
            cover: None,
            size: 0,
        };
        let ready = g("Hades", GameState::Ready);
        let new = g("Sekiro", GameState::NotStarted);
        let bad = g("Foo", GameState::NeedsAttention(Msg::OldCopyLeft));
        assert!(matches(&ready, "all", ""));
        assert!(matches(&ready, "all", " hAd "));
        assert!(!matches(&ready, "all", "x"));
        assert!(!matches(&ready, "attention", "") && matches(&bad, "attention", ""));
        assert!(matches(&new, "not-started", "") && !matches(&bad, "not-started", ""));
    }
}
