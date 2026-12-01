//! Nisse's window. All the work happens in `nisse-core`; this only shows it. Nothing here changes
//! anything on disk yet.

use nisse_core::overview::{GameState, Overview};
use nisse_core::{overview, runlog, util};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

slint::include_modules!();

/// What the window shows, collected away from the user interface's thread.
struct Loaded {
    overview: Result<Overview, String>,
    runs: Result<Vec<RunItem>, String>,
    helpers: Vec<HelperItem>,
}

/// Texts that come from Rust. (The ones in the .slint files are marked with @tr; these follow when
/// the translation format for Rust texts is chosen.)
mod text {
    pub const READY: &str = "Ready";
    pub const NOT_STARTED: &str = "No Windows folder yet";
    pub const ATTENTION: &str = "Needs attention";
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
            "undo" => "Undid a restore",
            "prefix create" => "Prepared a game",
            "prefix casefold" => "Turned on Windows-style file names",
            other => other,
        }
    }
}

fn load() -> Loaded {
    Loaded {
        overview: overview::load().map_err(|e| format!("{e:#}")),
        runs: runlog::runs()
            .map(|runs| runs.iter().map(run_item).collect())
            .map_err(|e| format!("{e:#}")),
        helpers: vec![
            helper("umu-launcher", text::UMU, util::which("umu-run").is_some()),
            helper(
                text::FILE_TOOLS_NAME,
                text::FILE_TOOLS,
                util::which("chattr").is_some() && util::which("lsattr").is_some(),
            ),
        ],
    }
}

fn helper(name: &str, why: &str, found: bool) -> HelperItem {
    HelperItem {
        name: name.into(),
        why: why.into(),
        status: if found { text::FOUND } else { text::MISSING }.into(),
        tone: if found { Tone::Good } else { Tone::Warning },
    }
}

fn run_item(r: &runlog::Run) -> RunItem {
    let done = r.end.as_ref().is_some_and(|e| e.exit_code == 0);
    RunItem {
        title: text::command(&r.header.command).into(),
        detail: runlog::summary(&r.changes).to_string().into(),
        result: runlog::result(r).to_string().into(),
        tone: if done { Tone::Good } else { Tone::Warning },
        when: runlog::short_time(&r.header.started).into(),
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

fn game_item(g: &overview::GameInfo) -> GameItem {
    let (status, tone, detail) = match &g.state {
        GameState::Ready => (text::READY, Tone::Good, String::new()),
        GameState::NeedsAttention(why) => (text::ATTENTION, Tone::Warning, why.to_string()),
        _ => (text::NOT_STARTED, Tone::Neutral, String::new()),
    };
    GameItem {
        name: g.name.as_str().into(),
        initials: initials(&g.name),
        detail: detail.into(),
        status: status.into(),
        tone,
    }
}

fn matches(g: &overview::GameInfo, filter: Filter, search: &str) -> bool {
    let kind = match filter {
        Filter::All => true,
        Filter::Attention => matches!(g.state, GameState::NeedsAttention(_)),
        Filter::NotStarted => g.state == GameState::NotStarted,
    };
    kind && g
        .name
        .to_lowercase()
        .contains(&search.trim().to_lowercase())
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn show_games(app: &App, o: &Overview) {
    let data = app.global::<Data>();
    let (filter, search) = (data.get_filter(), data.get_search());
    let shown = o.games.iter().filter(|g| matches(g, filter, &search));
    data.set_games(model(shown.map(game_item).collect()));
}

fn show(app: &App, loaded: Loaded) -> Overview {
    let data = app.global::<Data>();
    let (o, error) = match loaded.overview {
        Ok(o) => (o, String::new()),
        Err(e) => (Overview::default(), e),
    };
    let count = |f: fn(&GameState) -> bool| o.games.iter().filter(|g| f(&g.state)).count() as i32;
    data.set_error(error.into());
    data.set_total(o.games.len() as i32);
    data.set_ready(count(|s| *s == GameState::Ready));
    data.set_not_started(count(|s| *s == GameState::NotStarted));
    data.set_attention(count(|s| matches!(s, GameState::NeedsAttention(_))));
    data.set_safety_copies(o.safety_copies as i32);
    let gone = o.missing_libraries.iter().map(|l| {
        let place = util::tilde(l);
        format!("Steam lists the library {place}, but it isn't there (drive not mounted?)")
    });
    let unreadable = o.unreadable_libraries.iter().map(|l| {
        let place = util::tilde(l);
        format!("The library {place} could not be read")
    });
    let notices = gone.chain(unreadable).map(SharedString::from).collect();
    data.set_notices(model(notices));
    let (runs, runs_error) = match loaded.runs {
        Ok(r) => (r, String::new()),
        Err(e) => (Vec::new(), e),
    };
    data.set_runs(model(runs));
    data.set_runs_error(runs_error.into());
    let missing = loaded.helpers.iter().filter(|h| h.tone != Tone::Good);
    data.set_helpers_missing(missing.count() as i32);
    data.set_helpers(model(loaded.helpers));
    data.set_loading(false);
    show_games(app, &o);
    o
}

/// The window, not loaded yet.
pub fn create() -> Result<App, slint::PlatformError> {
    let app = App::new()?;
    app.global::<Data>()
        .set_version(env!("CARGO_PKG_VERSION").into());
    Ok(app)
}

thread_local! {
    /// What was loaded last, for filtering. (Only the user interface's thread uses it.)
    static CURRENT: Rc<RefCell<Overview>> = Rc::default();
}

fn connect(app: &App) {
    let weak = app.as_weak();
    app.global::<Data>().on_refilter(move || {
        if let Some(app) = weak.upgrade() {
            CURRENT.with(|c| show_games(&app, &c.borrow()));
        }
    });
    let weak = app.as_weak();
    app.global::<Data>()
        .on_reload(move || load_in_background(&weak));
}

fn load_in_background(weak: &slint::Weak<App>) {
    let weak = weak.clone();
    std::thread::spawn(move || {
        let loaded = load();
        let _ = weak.upgrade_in_event_loop(move |app| {
            let o = show(&app, loaded);
            CURRENT.with(|c| *c.borrow_mut() = o);
        });
    });
}

/// Load right here instead of in the background (for pictures and tests).
pub fn load_now(app: &App) {
    connect(app);
    let o = show(app, load());
    CURRENT.with(|c| *c.borrow_mut() = o);
}

/// Show the window until it is closed.
pub fn run() -> Result<(), slint::PlatformError> {
    let app = create()?;
    connect(&app);
    load_in_background(&app.as_weak());
    app.run()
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
    fn filter_and_search() {
        let g = |name: &str, state| overview::GameInfo {
            appid: 1,
            name: name.into(),
            state,
            safety_copies: 0,
        };
        let ready = g("Hades", GameState::Ready);
        let new = g("Sekiro", GameState::NotStarted);
        let bad = g("Foo", GameState::NeedsAttention(Msg::OldCopyLeft));
        assert!(matches(&ready, Filter::All, ""));
        assert!(matches(&ready, Filter::All, " hAd "));
        assert!(!matches(&ready, Filter::All, "x"));
        assert!(!matches(&ready, Filter::Attention, "") && matches(&bad, Filter::Attention, ""));
        assert!(matches(&new, Filter::NotStarted, "") && !matches(&bad, Filter::NotStarted, ""));
    }
}
