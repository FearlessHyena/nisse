//! Nisse's window. All the work happens in `nisse-core`; this shows it and decides what may run.

use nisse_core::overview::{GameState, Overview};
use nisse_core::{overview, runlog, util};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

mod activity;
mod compat;
mod copies;
mod covers;
mod filter;
mod folder_dialog;
mod game;
mod library;
pub mod migrate;
mod prefs;
mod reduced_motion;
mod restore;
mod settings;
mod steam;
mod translate;
mod udisks;
mod umu;
mod undo;
mod window_state;

pub use steam::Steam;
pub(crate) use translate::{plural, t, tf};

slint::include_modules!();

/// What the window shows, collected away from the user interface's thread.
struct Loaded {
    overview: Result<Overview, String>,
    runs: Result<activity::LoadedRuns, String>,
    /// Each run's games (App ID if known, name, what was done), by run id: Activity's small posters.
    run_games: activity::RunGames,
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
/// Texts that come from Rust (found by tests/translations.rs).
mod text {
    pub const FOUND: &str = "Found";
    pub const MISSING: &str = "Not installed";
    pub const UMU: &str = "Needed to prepare games you haven't started yet";
    pub const FILE_TOOLS_NAME: &str = "File-name tools (e2fsprogs)";
    pub const FILE_TOOLS: &str = "For Windows-style file names";
}

/// Everything the window shows, read once: Steam and the run history are each read one time here.
fn load() -> Loaded {
    let steam = nisse_core::steam::Steam::locate().map_err(|e| format!("{e:#}"));
    let overview = steam.as_ref().map(overview::of).map_err(Clone::clone);
    let runs = runlog::runs().map_err(|e| format!("{e:#}"));
    let (run_games, run_items) = activity::load(&runs);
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
        run_games,
        runs: run_items,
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
/// Up to two letters for a game without a picture.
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
fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}
/// The setting that says a page shows its games as a grid ("library", "migrate", "restore").
fn grid_key(page: &str) -> String {
    format!("{page}_grid")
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
fn show(app: &App, loaded: Loaded) -> Overview {
    if let Ok(o) = &loaded.overview {
        let paths = o
            .games
            .iter()
            .filter_map(|g| Some((g.appid, g.cover.clone()?)));
        covers::set_paths(paths.collect());
    }
    library::remember(loaded.compat, loaded.played);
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
        Ok(r) => (activity::with_texts(r, &loaded.run_games), String::new()),
        Err(e) => (Vec::new(), e),
    };
    data.set_last_run(runs.first().map(|r| r.when.clone()).unwrap_or_default());
    // for Home's first steps: done once one run of that kind went well
    let went_well = |kind: &str| runs.iter().any(|r| r.kind == kind && r.tone == Tone::Good);
    data.set_migrated(went_well("migrate"));
    data.set_restored(went_well("restore"));
    activity::show(app, runs, loaded.run_games, loaded.sizes);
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
    library::show_games(app, &o);
    o
}

/// The Steam numbers of the library's games, as last loaded.
pub(crate) fn library_appids() -> Vec<u64> {
    CURRENT.with(|o| o.borrow().games.iter().map(|g| g.appid).collect())
}

/// Another pause between questions to ProtonDB (tests: none).
pub fn set_compat_pause(pause: std::time::Duration) {
    compat::PAUSE.set(pause);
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
    translate::add_window(&app);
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
    /// A job's work is running right here (INLINE). In the app it runs on another thread, where texts stay
    /// English, so translating then is a mistake that only tests and pictures can see.
    static WORKING: Cell<bool> = const { Cell::new(false) };
    /// How many reloads were started (only the window's thread counts).
    static RELOADS: Cell<u64> = const { Cell::new(0) };
    /// Watches for the moment the window can close, once closing was asked for.
    static CLOSE_WATCH: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    /// What was loaded last, for filtering. (Only the user interface's thread uses it.)
    static CURRENT: Rc<RefCell<Overview>> = Rc::default();
}

/// True while a job's work runs on this thread (only in tests and pictures, see WORKING).
pub(crate) fn working() -> bool {
    WORKING.get()
}

/// Do `work` away from the user interface's thread, then `done` on it.
fn job<T: Send + 'static>(
    app: &App,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&App, T) + Send + 'static,
) {
    if INLINE.get() {
        struct Working;
        impl Drop for Working {
            fn drop(&mut self) {
                WORKING.set(false);
            }
        }
        WORKING.set(true);
        let working = Working;
        let result = work();
        drop(working);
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
    library::connect(app);
    activity::connect(app);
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
    shared.on_tile_picture(|appid| {
        appid
            .parse()
            .map_or_else(|_| slint::Image::default(), covers::tile)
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
}
