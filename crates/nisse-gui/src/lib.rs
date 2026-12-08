//! Nisse's window. All the work happens in `nisse-core`; this shows it and decides what may run.

use nisse_core::overview::{GameState, Overview};
use nisse_core::{overview, runlog, util};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

mod compat;
mod copies;
mod covers;
mod filter;
mod folder_dialog;
mod game;
pub mod migrate;
mod prefs;
mod reduced_motion;
mod restore;
mod settings;
mod steam;
mod udisks;
mod umu;
mod undo;
mod window_state;

pub use steam::Steam;

slint::include_modules!();

/// What the window shows, collected away from the user interface's thread.
struct Loaded {
    overview: Result<Overview, String>,
    runs: Result<Vec<RunItem>, String>,
    /// Each run's games (App ID if known, name, what was done), by run id: Activity's small posters.
    run_games: RunGames,
    /// Size of each installed game as Steam noted it, by appid (for the posters' tips).
    sizes: std::collections::HashMap<u64, u64>,
    /// Badges of the games, from the cache.
    compat: std::collections::HashMap<u64, compat::Known>,
    /// Name, package, why, found.
    helpers: Vec<(&'static str, &'static str, &'static str, bool)>,
    safety_copies: usize,
    /// When Steam last started the games (seconds since 1970), by appid; games never played are left out.
    played: std::collections::HashMap<u64, u64>,
}

/// Texts that come from Rust. (The ones in the .slint files are marked with @tr; these follow when
/// the translation format for Rust texts is chosen.)
mod text {
    pub const ATTENTION: &str = "Needs attention";
    pub const STARTED: &str = "started on Linux";
    pub const NOT_STARTED: &str = "not started on Linux";
    pub const FOUND: &str = "Found";
    pub const MISSING: &str = "Not installed";
    pub const UMU: &str = "Needed to prepare games you haven't started yet";
    pub const FILE_TOOLS_NAME: &str = "File-name tools (e2fsprogs)";
    pub const FILE_TOOLS: &str = "For Windows-style file names";

    /// What a run did, in plain words.
    pub fn command(c: &str) -> &str {
        match c {
            "restore" => "Restored saves",
            "restore-drive" => "Restored saves from a Windows drive",
            "migrate" => "Migrated games",
            "clean up" => "Moved safety copies to the Trash",
            "undo" => "Undid a change",
            "prefix create" => "Prepared a game",
            "prefix casefold" => "Turned on Windows-style file names",
            other => other,
        }
    }
}

/// Everything the window shows, read once: Steam and the run history are each read one time here.
fn load() -> Loaded {
    let steam = nisse_core::steam::Steam::locate().map_err(|e| format!("{e:#}"));
    let overview = steam.as_ref().map(overview::of).map_err(Clone::clone);
    let runs = runlog::runs().map_err(|e| format!("{e:#}"));
    let appids = overview
        .iter()
        .flat_map(|o| o.games.iter().map(|g| g.appid));
    // The anti-cheat list is one download for all games; it is fetched when it is old, if allowed.
    if compat::online() && nisse_core::compat::anticheat_stale() {
        nisse_core::compat::update_anticheat(compat::DOWNLOAD.get());
    }
    let compat = compat::cached(appids.collect::<Vec<_>>().into_iter());
    let played = match (&overview, &steam) {
        (Ok(o), Ok(steam)) => {
            let shown: std::collections::HashSet<u64> = o.games.iter().map(|g| g.appid).collect();
            let mut dates = steam.play_dates();
            dates.retain(|id, _| shown.contains(id));
            dates
        }
        _ => Default::default(),
    };
    let sizes = overview
        .iter()
        .flat_map(|o| o.games.iter().map(|g| (g.appid, g.size)))
        .collect();
    Loaded {
        sizes,
        compat,
        played,
        overview,
        // an error shows up in the overview already
        safety_copies: match (&steam, &runs) {
            (Ok(steam), Ok(runs)) => nisse_core::copies::copies_of(steam, runs).len(),
            _ => 0,
        },
        run_games: runs.as_ref().map_or_else(
            |_| Default::default(),
            |runs| runs.iter().map(|r| (r.id.clone(), run_games(r))).collect(),
        ),
        runs: runs.map(|runs| {
            let undone = nisse_core::undo::Undone::new(&runs);
            runs.iter().map(|r| run_item(&undone, r)).collect()
        }),
        // made into texts on the window's thread, in its language
        helpers: vec![
            (
                "umu-launcher",
                "umu-launcher",
                text::UMU,
                nisse_core::umu::find().is_some(),
            ),
            (
                text::FILE_TOOLS_NAME,
                "e2fsprogs",
                text::FILE_TOOLS,
                util::which("chattr").is_some() && util::which("lsattr").is_some(),
            ),
        ],
    }
}

/// umu-launcher can also be Nisse's own copy, which Nisse downloads and updates itself.
fn umu_helper(item: HelperItem) -> HelperItem {
    if nisse_core::umu::is_own() {
        let version = nisse_core::umu::own_version().unwrap_or_default();
        HelperItem {
            status: crate::tf("Nisse's copy %0", &[&version]).into(),
            action: crate::t("Update").into(),
            ..item
        }
    } else if item.tone != Tone::Good {
        HelperItem {
            install: crate::tf(
                "Nisse can download it for you, or install it yourself: %0",
                &[&item.install],
            )
            .into(),
            action: crate::t("Download").into(),
            ..item
        }
    } else {
        item
    }
}

fn helper(name: &str, package: &str, why: &str, found: bool) -> HelperItem {
    let install = match prefs::install_command(package) {
        Some(c) => c,
        None => crate::tf("Install the package \"%0\".", &[&package]),
    };
    HelperItem {
        install: if found { String::new() } else { install }.into(),
        name: name.into(),
        why: why.into(),
        status: if found {
            crate::t(text::FOUND)
        } else {
            crate::t(text::MISSING)
        }
        .into(),
        tone: if found { Tone::Good } else { Tone::Warning },
        action: SharedString::new(),
    }
}

/// For the filters: migrate, restore or fix.
fn kind(command: &str) -> (&'static str, &'static str) {
    match command {
        "migrate" => ("migrate", "M"),
        "restore" | "restore-drive" => ("restore", "R"),
        "clean up" => ("fix", "C"),
        "undo" => ("fix", "U"),
        _ => ("fix", "F"),
    }
}

fn run_item(undone: &nisse_core::undo::Undone, r: &runlog::Run) -> RunItem {
    let (kind, letter) = kind(&r.header.command);
    let done = r.end.as_ref().is_some_and(|e| e.exit_code == 0);
    RunItem {
        title: text::command(&r.header.command).into(),
        detail: run_detail(&runlog::counts(&r.changes)).into(),
        result: run_result(r).into(),
        tone: if done { Tone::Good } else { Tone::Warning },
        when: runlog::short_time(&r.header.started).into(),
        id: r.id.as_str().into(),
        can_undo: can_undo(undone, r, None),
        kind: kind.into(),
        letter: letter.into(),
        games: run_games(r)
            .into_iter()
            .map(|(_, name, did)| format!("{name} · {did}"))
            .collect::<Vec<_>>()
            .join("\n")
            .into(),
    }
}

/// What a run did to each game, one line each ("Hades · 2 saves restored · 1 older save kept"), with the
/// game's App ID when the log has it.
/// Each run's games, by run id: App ID if known, name, what was done to it.
type RunGames = std::collections::HashMap<String, Vec<(Option<u64>, String, String)>>;

/// Each game of a run: its App ID if known, its name and what was done to it.
fn run_games(r: &runlog::Run) -> Vec<(Option<u64>, String, String)> {
    use runlog::Change as C;
    let mut games: Vec<(String, runlog::Counts, Option<u64>)> = Vec::new();
    for c in &r.changes {
        let name = match c {
            C::SaveCopied { game, .. }
            | C::PrefixCreated { game, .. }
            | C::CasefoldFixed { game, .. }
            | C::GameCopied { game, .. }
            | C::ToolChosen { game, .. }
            | C::SaveUndone { game, .. }
            | C::FolderUndone { game, .. }
            | C::Trashed { game, .. } => game.clone(),
            C::PrefixFailed { appid, .. } | C::LeftAside { appid, .. } => {
                crate::tf("Steam App %0", &[appid])
            }
            _ => continue,
        };
        let i = games
            .iter()
            .position(|(n, ..)| *n == name)
            .unwrap_or_else(|| {
                games.push((name, runlog::Counts::default(), c.appid()));
                games.len() - 1
            });
        let n = &mut games[i].1;
        match c {
            C::SaveCopied { kept, .. } => {
                n.saves += 1;
                n.kept += u64::from(kept.is_some());
            }
            C::PrefixCreated { .. } => n.prefixes += 1,
            C::CasefoldFixed { .. } => n.casefold += 1,
            C::GameCopied { .. } => n.games += 1,
            // part of copying the game
            C::ToolChosen { .. } => {}
            C::SaveUndone { .. } => n.undone += 1,
            C::FolderUndone { .. } => n.folders += 1,
            C::Trashed { .. } => n.trashed += 1,
            _ => n.failed += 1,
        }
    }
    let line = |(name, c, appid): &(String, runlog::Counts, Option<u64>)| {
        // one game: "copied" says it better than "1 game copied"
        let copied = (c.games > 0).then(|| crate::t("copied"));
        let rest = run_detail(&runlog::Counts { games: 0, ..*c });
        let parts: Vec<String> = copied
            .into_iter()
            .chain([rest])
            .filter(|p| !p.is_empty())
            .collect();
        let name = if name.is_empty() {
            crate::t("Safety copy")
        } else {
            name.clone()
        };
        (*appid, name, parts.join(" · "))
    };
    games.iter().map(line).collect()
}

/// Windows folders are put back only for a run that was about them (a restore that prepared a game first
/// keeps the prepared folder).
fn undoes_folders(r: &runlog::Run) -> bool {
    r.header.command.starts_with("prefix ")
}

fn can_undo(undone: &nisse_core::undo::Undone, r: &runlog::Run, only: Option<u64>) -> bool {
    !r.is_newer()
        && (nisse_core::undo::open_saves(undone, r, only) > 0
            || undoes_folders(r) && nisse_core::undo::open_folders(undone, r, only) > 0)
}

/// A picture that can't be read is no picture.
/// Up to two letters for a game without a picture.
/// A game to tick in Migrate Games or Restore Saves, with what a row and a tile of it share; the page fills in
/// the rest.
pub(crate) fn choice_game(appid: Option<u64>, name: &str) -> ChoiceGame {
    ChoiceGame {
        appid: appid.map(|id| id.to_string()).unwrap_or_default().into(),
        name: name.into(),
        initials: initials(name),
        has_cover: appid.is_some_and(covers::has),
        ..Default::default()
    }
}

fn initials(name: &str) -> SharedString {
    let mut words = name
        .split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()));
    match (words.next(), words.next()) {
        (Some(a), Some(b)) => [a, b].iter().flat_map(|c| c.to_uppercase()).collect(),
        (Some(_), None) => name
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .flat_map(char::to_uppercase)
            .collect(),
        _ => "?".to_string(),
    }
    .into()
}

fn game_item(g: &overview::GameInfo) -> GameItem {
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

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

/// Library's Sort by menu, in its order (app.slint).
mod by {
    pub const NAME_DOWN: i32 = 1;
    pub const PLAYED: i32 = 2;
    pub const PLAYED_UP: i32 = 3;
}

fn show_games(app: &App, o: &Overview) {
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

thread_local! {
    /// When Steam last started the library's games, as last loaded.
    static PLAYED: RefCell<std::collections::HashMap<u64, u64>> = RefCell::default();
    /// Badges of the library's games, as last loaded.
    static COMPAT: RefCell<std::collections::HashMap<u64, compat::Known>> = RefCell::default();
    /// The windows, for texts in their language. Only on their own thread; elsewhere texts stay English.
    static WINDOWS: RefCell<Vec<slint::Weak<App>>> = const { RefCell::new(Vec::new()) };
}

/// The setting that says a page shows its games as a grid ("library", "migrate", "restore").
fn grid_key(page: &str) -> String {
    format!("{page}_grid")
}

/// A text of the window in the chosen language (ui/words.slint, made from the Rust sources by
/// tests/translations.rs). English where it isn't translated, and on other threads.
pub(crate) fn t(english: &str) -> String {
    let app = WINDOWS.with_borrow(|w| w.iter().find_map(slint::Weak::upgrade));
    match app {
        Some(app) => app.global::<Words>().invoke_text(english.into()).into(),
        None => english.to_string(),
    }
}

/// The Proton to prepare a game with when the game has none of its own in Steam: the one chosen in
/// Settings; else none, if Steam's default can be read (the library uses it); else the newest stable
/// Proton that is installed (Steam keeps its default where Nisse can't read it).
pub(crate) fn proton_choice() -> Option<std::path::PathBuf> {
    settings::proton().or_else(|| {
        let steam = nisse_core::steam::Steam::locate().ok()?;
        if steam.proton_for(0, None).is_ok() {
            return None;
        }
        steam.likely_default().map(|(_, dir)| dir)
    })
}

/// Ticked ones first, each part keeping its own order, so that a long list needn't be searched for them.
/// Done when a list is read, shown again or previewed; never on a click (the row would jump away).
pub(crate) fn ticked_first<T>(items: &mut [T], ticked: impl Fn(&T) -> bool) {
    items.sort_by_key(|i| !ticked(i));
}

/// A count in a whole sentence, singular or plural: plural(2, "%0 game copied", "%0 games copied").
pub(crate) fn plural(n: impl Into<u64>, one: &str, many: &str) -> String {
    let n = n.into();
    tf(if n == 1 { one } else { many }, &[&n])
}

/// What a run changed, in sentences ("2 saves restored · 1 older save kept").
fn run_detail(c: &runlog::Counts) -> String {
    let mut parts = Vec::new();
    let mut add = |n: u64, text: String| {
        if n > 0 {
            parts.push(text);
        }
    };
    add(
        c.saves,
        plural(c.saves, "%0 save restored", "%0 saves restored"),
    );
    add(
        c.kept,
        plural(c.kept, "%0 older save kept", "%0 older saves kept"),
    );
    add(
        c.prefixes,
        plural(
            c.prefixes,
            "%0 Windows folder made",
            "%0 Windows folders made",
        ),
    );
    add(
        c.casefold,
        plural(
            c.casefold,
            "%0 folder got Windows-style file names",
            "%0 folders got Windows-style file names",
        ),
    );
    add(
        c.games,
        plural(c.games, "%0 game copied", "%0 games copied"),
    );
    add(
        c.failed,
        plural(c.failed, "%0 folder set aside", "%0 folders set aside"),
    );
    add(
        c.undone,
        plural(c.undone, "%0 save undone", "%0 saves undone"),
    );
    add(
        c.folders,
        plural(c.folders, "%0 folder put back", "%0 folders put back"),
    );
    add(
        c.trashed,
        plural(
            c.trashed,
            "%0 safety copy moved to the Trash",
            "%0 safety copies moved to the Trash",
        ),
    );
    add(
        c.unknown,
        plural(
            c.unknown,
            "%0 change by a newer Nisse",
            "%0 changes by a newer Nisse",
        ),
    );
    parts.join(" · ")
}

// (each text in its own crate::t call, where tests/translations.rs finds it)
fn run_result(r: &runlog::Run) -> String {
    match runlog::outcome(r) {
        runlog::Outcome::Done => crate::t("Done"),
        runlog::Outcome::Interrupted => crate::t("Stopped"),
        runlog::Outcome::Problems => crate::t("With problems"),
        runlog::Outcome::NotFinished => crate::t("Not finished"),
        runlog::Outcome::Newer => crate::t("Made by a newer Nisse"),
    }
}

/// `t` for a text with values: "%0", "%1"… are replaced after it was translated.
pub(crate) fn tf(template: &str, values: &[&dyn std::fmt::Display]) -> String {
    fill(&t(template), values)
}

/// "%0", "%1"… replaced in one pass, so that a value with "%1" in it stays as it is.
fn fill(text: &str, values: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        let value = after[..digits]
            .parse::<usize>()
            .ok()
            .and_then(|i| values.get(i));
        match value {
            Some(v) => {
                out.push_str(&v.to_string());
                rest = &after[digits..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn show(app: &App, loaded: Loaded) -> Overview {
    if let Ok(o) = &loaded.overview {
        let paths = o
            .games
            .iter()
            .filter_map(|g| Some((g.appid, g.cover.clone()?)));
        covers::set_paths(paths.collect());
    }
    COMPAT.set(loaded.compat);
    PLAYED.set(loaded.played);
    let data = app.global::<Data>();
    let (o, error) = match loaded.overview {
        Ok(o) => (o, String::new()),
        Err(e) => (Overview::default(), e),
    };
    let count = |f: fn(&GameState) -> bool| o.games.iter().filter(|g| f(&g.state)).count() as i32;
    data.set_error(error.into());
    data.set_total(o.games.len() as i32);
    data.set_not_started(count(|s| *s == GameState::NotStarted));
    data.set_attention(count(|s| matches!(s, GameState::NeedsAttention(_))));
    data.set_safety_copies(loaded.safety_copies as i32);
    let gone = o.missing_libraries.iter().map(|l| {
        let place = util::tilde(l);
        crate::tf(
            "Steam lists the library %0, but it isn't there. Is its drive mounted?",
            &[&place],
        )
    });
    let unreadable = o.unreadable_libraries.iter().map(|l| {
        let place = util::tilde(l);
        crate::tf("The library %0 could not be read", &[&place])
    });
    let notices = gone.chain(unreadable).map(SharedString::from).collect();
    data.set_notices(model(notices));
    let (runs, runs_error) = match loaded.runs {
        Ok(r) => (r, String::new()),
        Err(e) => (Vec::new(), e),
    };
    data.set_last_run(runs.first().map(|r| r.when.clone()).unwrap_or_default());
    // for Home's first steps: done once one run of that kind went well
    let went_well = |kind: &str| runs.iter().any(|r| r.kind == kind && r.tone == Tone::Good);
    data.set_migrated(went_well("migrate"));
    data.set_restored(went_well("restore"));
    RUNS.set(runs);
    RUN_GAMES.set(loaded.run_games);
    SIZES.set(loaded.sizes);
    show_runs(app);
    data.set_runs_error(runs_error.into());
    let helpers = loaded.helpers.iter();
    let helpers = helpers.map(|(name, package, why, found)| {
        let item = helper(&crate::t(name), package, &crate::t(why), *found);
        if *package == "umu-launcher" {
            umu_helper(item)
        } else {
            item
        }
    });
    let helpers: Vec<HelperItem> = helpers.collect();
    data.set_helpers_missing(helpers.iter().filter(|h| h.tone != Tone::Good).count() as i32);
    data.set_helpers(model(helpers));
    data.set_loading(false);
    show_games(app, &o);
    o
}

fn show_runs(app: &App) {
    let data = app.global::<Data>();
    let filter = data.get_run_filter();
    let shown = RUNS.with_borrow(|runs| {
        let wanted = |r: &&RunItem| filter == "all" || r.kind == filter;
        let shown = runs.iter().filter(wanted).cloned();
        let item = |r: RunItem| RunItem {
            title: crate::t(&r.title).into(),
            ..r
        };
        shown.map(item).collect()
    });
    data.set_runs(model(shown));
}

/// The Steam numbers of the library's games, as last loaded.
pub(crate) fn library_appids() -> Vec<u64> {
    CURRENT.with(|o| o.borrow().games.iter().map(|g| g.appid).collect())
}

/// Another pause between questions to ProtonDB (tests: none).
pub fn set_compat_pause(pause: std::time::Duration) {
    compat::PAUSE.set(pause);
}

/// Games were looked up: the library shows their badges now, without loading everything again.
pub(crate) fn compat_found(app: &App, found: std::collections::HashMap<u64, compat::Known>) {
    COMPAT.with_borrow_mut(|c| c.extend(found));
    CURRENT.with(|o| show_games(app, &o.borrow()));
}

/// Close now: everything that had to happen first has happened.
pub(crate) fn close_now(app: &App) {
    CLOSED.set(true);
    let _ = app.hide();
    let _ = slint::quit_event_loop();
}

/// The window was closed by Nisse itself, after unmounting its drives (tests).
pub fn closed() -> bool {
    CLOSED.get()
}

/// The window, not loaded yet.
pub fn create() -> Result<App, slint::PlatformError> {
    let app = App::new()?;
    // the desktop matches the window to data/nisse-gui.desktop by this name (its icon, its title)
    slint::set_xdg_app_id("nisse-gui")?;
    WINDOWS.with_borrow_mut(|w| {
        w.retain(|w| w.upgrade().is_some());
        w.push(app.as_weak());
    });
    prefs::use_language();
    app.global::<Data>()
        .set_version(env!("CARGO_PKG_VERSION").into());
    Ok(app)
}

thread_local! {
    static CHOOSER: Cell<FolderChooser> = const { Cell::new(folder_dialog::choose) };
    static CLOSED: Cell<bool> = const { Cell::new(false) };
    /// Run jobs right here instead of in the background (pictures and tests have no event loop).
    static INLINE: Cell<bool> = const { Cell::new(false) };
    /// How many reloads were started (only the window's thread counts).
    static RELOADS: Cell<u64> = const { Cell::new(0) };
    /// Watches for the moment the window can close, once closing was asked for.
    static CLOSE_WATCH: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    /// Each run's games, for Activity's small posters (see Loaded::run_games).
    static RUN_GAMES: RefCell<RunGames> = RefCell::default();
    /// Installed games' sizes (see Loaded::sizes).
    static SIZES: RefCell<std::collections::HashMap<u64, u64>> = RefCell::default();
    /// All runs; the filter of Activity shows some of them.
    static RUNS: RefCell<Vec<RunItem>> = const { RefCell::new(Vec::new()) };
    /// What was loaded last, for filtering. (Only the user interface's thread uses it.)
    static CURRENT: Rc<RefCell<Overview>> = Rc::default();
}

/// Do `work` away from the user interface's thread, then `done` on it.
fn job<T: Send + 'static>(
    app: &App,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&App, T) + Send + 'static,
) {
    if INLINE.get() {
        let result = work();
        done(app, result);
        return;
    }
    let weak = app.as_weak();
    std::thread::spawn(move || {
        let result = work();
        let _ = weak.upgrade_in_event_loop(move |app| done(&app, result));
    });
}

fn connect(app: &App) {
    restore::connect(app);
    migrate::connect(app);
    undo::connect(app);
    game::connect(app);
    copies::connect(app);
    prefs::connect(app);
    steam::connect(app);
    umu::connect(app);
    // Don't disappear in the middle of a copy: stop safely first, then close. Drives Nisse mounted are
    // unmounted before it closes.
    let weak = app.as_weak();
    app.window().on_close_requested(move || {
        let Some(app) = weak.upgrade() else {
            return slint::CloseRequestResponse::HideWindow;
        };
        if app.global::<Shared>().get_changing() {
            util::cancel();
            close_when_idle(&app);
            slint::CloseRequestResponse::KeepWindowShown
        } else if migrate::ours_left() {
            close_when_idle(&app);
            migrate::unmount_on_exit(&app);
            slint::CloseRequestResponse::KeepWindowShown
        } else {
            slint::CloseRequestResponse::HideWindow
        }
    });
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
    // grid or list, remembered per page; the grid unless the user chose the list
    let shared = app.global::<Shared>();
    app.global::<Data>()
        .set_grid(settings::flag(&grid_key("library")).unwrap_or(true));
    app.global::<Migrate>()
        .set_grid(settings::flag(&grid_key("migrate")).unwrap_or(true));
    app.global::<Restore>()
        .set_grid(settings::flag(&grid_key("restore")).unwrap_or(true));
    shared.set_nav_folded(settings::flag(settings::NAV_FOLDED).unwrap_or(false));
    shared.on_nav_fold(|folded| {
        let _ = settings::set_flag(settings::NAV_FOLDED, folded);
    });
    shared.on_view_switched(|page, grid| {
        let _ = settings::set_flag(&grid_key(&page), grid);
    });
    // Activity: the games of one run, as small posters with what was done to each
    app.global::<Data>().on_run_games(|id| {
        let games = RUN_GAMES.with_borrow(|all| all.get(id.as_str()).cloned().unwrap_or_default());
        let item = |(appid, name, did): (Option<u64>, String, String)| {
            // Steam's own note of its size; no folder is read for it
            let size = appid.map(|id| SIZES.with_borrow(|s| s.get(&id).copied()));
            let size = match size {
                Some(Some(0)) | None => String::new(),
                Some(Some(bytes)) => {
                    crate::tf("%0 on the drive", &[&nisse_core::util::human(bytes)])
                }
                Some(None) => crate::t("Not installed now"),
            };
            RunGame {
                appid: appid.map(|id| id.to_string()).unwrap_or_default().into(),
                initials: initials(&name),
                has_cover: appid.is_some_and(covers::has),
                name: name.into(),
                did: did.into(),
                size: size.into(),
            }
        };
        model(games.into_iter().map(item).collect())
    });
    shared.on_tile_picture(|appid| {
        appid
            .parse()
            .map_or_else(|_| slint::Image::default(), covers::tile)
    });
    let weak = app.as_weak();
    app.global::<Data>().on_refilter_runs(move || {
        if let Some(app) = weak.upgrade() {
            show_runs(&app);
        }
    });
    let weak = app.as_weak();
    app.global::<Data>().on_reload(move || {
        if let Some(app) = weak.upgrade() {
            reload(&app);
        }
    });
}

fn reload(app: &App) {
    // reloads can end in another order than they started: only the newest one is shown
    let n = RELOADS.get() + 1;
    RELOADS.set(n);
    job(app, load, move |app, loaded| {
        if RELOADS.get() != n {
            return;
        }
        let o = show(app, loaded);
        CURRENT.with(|c| *c.borrow_mut() = o);
    });
    game::reload(app);
}

/// Load right here instead of in the background, and run jobs like that too (for pictures and tests).
pub fn load_now(app: &App) {
    INLINE.set(true);
    connect(app);
    reload(app);
}

/// Use another way to choose a folder (tests: no real dialog).
pub fn set_folder_chooser(choose: FolderChooser) {
    CHOOSER.set(choose);
}

/// Another Steam to ask and close (tests: no real one).
pub fn set_steam(steam: Steam) {
    steam::STEAM.set(steam);
}

/// Another way to find and mount Windows drives (tests: never the real system).
pub fn set_disks(list: DiskLister, mount: DiskMounter, unmount: DiskUnmounter) {
    migrate::DISKS.set((list, mount, unmount));
}

/// Unmounted Windows drives: what UDisks calls it, a name to show, the size.
pub type DiskLister = fn() -> Result<Vec<(String, String, u64)>, String>;
/// Mount this one read-only; where it is now.
pub type DiskMounter = fn(&str) -> Result<PathBuf, String>;
/// Unmount this one again.
pub type DiskUnmounter = fn(&str) -> Result<(), String>;

/// Another way to ask the desktop whether it wants less motion (tests: not the real desktop).
pub fn set_desktop_reduced_motion(ask: fn() -> bool) {
    prefs::DESKTOP_MOTION.set(ask);
}

/// Another way to ask the desktop for light or dark (tests: not the real desktop).
pub fn set_desktop_light(ask: fn() -> Option<bool>) {
    prefs::DESKTOP_LIGHT.set(ask);
}

/// How many card pictures are kept in memory (tests).
pub fn pictures_kept() -> usize {
    covers::kept()
}

/// Another way to download compatibility data (tests: no network).
pub fn set_compat_download(download: nisse_core::compat::Download) {
    compat::DOWNLOAD.set(download);
}

/// Another way to download the game save database (tests: no network).
pub fn set_database_updater(update: fn() -> Result<(), String>) {
    prefs::UPDATER.set(update);
}

/// Use another way to download umu-launcher (tests: no network). It returns the version.
pub fn set_umu_downloader(download: fn() -> Result<String, String>) {
    umu::DOWNLOADER.set(download);
}

/// Use another way to open links and folders (tests: no Steam, no file manager).
pub fn set_link_opener(open: migrate::LinkOpener) {
    migrate::OPENER.set(open);
}

/// Title and where to start; Ok(None) = canceled, Err = no dialog available.
pub type FolderChooser = fn(&str, Option<&Path>) -> Result<Option<PathBuf>, String>;

/// Show the window until it is closed.
pub fn run() -> Result<(), slint::PlatformError> {
    let app = create()?;
    connect(&app);
    reload(&app);
    // the moving pictures rest while the window is minimized or covered; kept until the window closes
    let _watch = window_state::watch(&app);
    // Ctrl+C in the terminal stops a running copy safely instead of killing it halfway, then closes.
    let weak = app.as_weak();
    util::install_ctrlc_then(move || {
        let _ = weak.upgrade_in_event_loop(|app| close_when_idle(&app));
    });
    app.run()
}

/// Close once nothing runs any more (a copy stops safely first). Checked 5 times a second, but only from
/// now on: an open window that isn't closing doesn't wake up for it.
fn close_when_idle(app: &App) {
    if CLOSE_WATCH.with_borrow(Option::is_some) {
        return;
    }
    let weak = app.as_weak();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(200),
        move || {
            let Some(app) = weak.upgrade() else { return };
            if !app.global::<Shared>().get_busy() {
                if migrate::ours_left() {
                    // once; the window asks if a drive is in use
                    migrate::unmount_on_exit(&app);
                } else {
                    let _ = slint::quit_event_loop();
                }
            }
        },
    );
    CLOSE_WATCH.set(Some(timer));
}

#[cfg(test)]
mod tests {
    use super::*;
    use nisse_core::msg::Msg;

    #[test]
    fn initials_of_names() {
        for (name, want) in [
            ("Baldur's Gate 3", "BG"),
            ("Hades", "HA"),
            ("NieR:Automata", "NI"),
            ("  ", "?"),
            ("東方", "東方"),
            ("ß x", "SSX"),
        ] {
            assert_eq!(initials(name), want, "{name}");
        }
    }

    #[test]
    fn what_can_be_undone() {
        let run = |command: &str, kept: Option<&str>| runlog::Run {
            id: "1".into(),
            header: runlog::Header {
                version: 1,
                nisse: "0".into(),
                command: command.into(),
                started: String::new(),
            },
            changes: vec![runlog::Change::PrefixCreated {
                game: "G".into(),
                appid: 1,
                place: "/c/1".into(),
                kept: kept.map(Into::into),
            }],
            end: None,
            damaged: 0,
        };
        let kept = Some("/c/1.before-umu-1");
        let can = |r: runlog::Run| {
            can_undo(
                &nisse_core::undo::Undone::new(std::slice::from_ref(&r)),
                &r,
                None,
            )
        };
        assert!(can(run("prefix create", kept)));
        assert!(!can(run("prefix create", None)), "nothing was there before");
        assert!(!can(run("restore", kept)), "keeps what it prepared");
        assert!(!undoes_folders(&run("restore", kept)));
    }

    #[test]
    fn kinds_for_the_filters() {
        assert_eq!(kind("migrate").0, "migrate");
        assert_eq!(kind("restore-drive").0, "restore");
        for c in [
            "prefix create",
            "prefix casefold",
            "undo",
            "clean up",
            "new",
        ] {
            assert_eq!(kind(c).0, "fix", "{c}");
        }
    }

    #[test]
    fn gaps_are_filled_once() {
        let v: [&dyn std::fmt::Display; 2] = [&"a%1b", &"%0"];
        assert_eq!(fill("%0 and %1, 100% %2 %x", &v), "a%1b and %0, 100% %2 %x");
    }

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
