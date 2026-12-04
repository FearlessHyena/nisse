//! Compatibility badges, without a window and without the network: a fake download notes every address
//! it is asked for. One test only: it sets environment variables, which count for the whole process.

use nisse_gui::{Data, Game, Page, Prefs, Tone};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, Model};
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::Mutex;

struct Headless(Rc<MinimalSoftwareWindow>);

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

fn put(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Answers like ProtonDB and the anti-cheat list would; game 2 has no ProtonDB page.
fn fake(url: &str, dst: &Path) -> bool {
    ASKED.lock().unwrap().push(url.to_string());
    let text = if url.ends_with("games.json") {
        r#"[{"name":"Three","status":"Denied","anticheats":["BattlEye"],"storeIds":{"steam":"3"}},
            {"name":"One","status":"Supported","anticheats":["Easy Anti-Cheat"],"storeIds":{"steam":"1"}}]"#
    } else if url.ends_with("/1.json") {
        r#"{"tier":"gold","total":1536,"trendingTier":"platinum"}"#
    } else if url.ends_with("/3.json") {
        r#"{"tier":"platinum","total":9}"#
    } else {
        return false;
    };
    fs::write(dst, text).is_ok()
}

fn badges(data: &Data) -> Vec<(String, String)> {
    let games = data.get_games();
    let all = games
        .iter()
        .map(|g| (g.name.to_string(), g.badge.to_string()));
    all.collect()
}

#[test]
fn whole_flow() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    let sa = root.join("steam/steamapps");
    put(&sa.join("libraryfolders.vdf"), "");
    for (id, name) in [(1, "One"), (2, "Two"), (3, "Three")] {
        put(
            &sa.join(format!("appmanifest_{id}.acf")),
            &format!(r#""AppState" {{ "appid" "{id}" "name" "{name}" "installdir" "G{id}" }}"#),
        );
    }
    // SAFETY: the only test of this process, and no other thread is running yet that reads them.
    unsafe {
        std::env::set_var("HOME", root.join("home"));
        std::env::set_var("STEAM_ROOT", root.join("steam"));
        for v in ["XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME"] {
            std::env::remove_var(v);
        }
    }
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window))).unwrap();
    // never the real desktop
    nisse_gui::set_desktop_reduced_motion(|| false);
    let app = nisse_gui::create().unwrap();
    nisse_gui::set_compat_download(fake);
    nisse_gui::load_now(&app);
    let (data, game, p) = (
        app.global::<Data>(),
        app.global::<Game>(),
        app.global::<Prefs>(),
    );
    let asked = || ASKED.lock().unwrap().clone();

    // off at first: nothing is asked for, no badges, also on a game's page
    assert!(!p.get_compat_online());
    game.invoke_open("1".into());
    p.invoke_update_compat();
    assert!(asked().is_empty());
    assert!(badges(&data).iter().all(|b| b.1.is_empty()));
    assert!(game.get_badge().is_empty() && game.get_compat().is_empty());

    // on (from Settings): the anti-cheat list is fetched once for all games; ProtonDB is not asked for the library
    app.set_page(Page::Settings);
    p.invoke_set_compat(true);
    assert_eq!(asked().len(), 1, "{:?}", asked());
    assert!(asked()[0].ends_with("games.json"));
    // sorted by name: One, Three, Two
    let b = badges(&data);
    assert_eq!(b[1], ("Three".into(), "✗ Anti-cheat".into()));
    assert!(b[0].1.is_empty() && b[2].1.is_empty());
    assert!(p.get_compat_age().contains("today"));

    // a game's page asks ProtonDB for that game only
    game.invoke_open("1".into());
    assert_eq!(asked().len(), 2);
    assert!(asked()[1].ends_with("/summaries/1.json"));
    assert_eq!(game.get_badge(), "✓ Linux");
    assert!(game.get_badge_tone() == Tone::Good);
    assert!(game.get_compat().contains("Gold (1536 reports)"));
    assert!(game.get_compat().contains("Easy Anti-Cheat"));
    // the library shows it right away, without loading again
    assert_eq!(badges(&data)[0].1, "✓ Linux");
    // cached: no second question
    game.invoke_open("1".into());
    assert_eq!(asked().len(), 2);
    data.invoke_reload();
    assert_eq!(badges(&data)[0].1, "✓ Linux");
    // no ProtonDB page: no badge, asked once per open (nothing to keep)
    game.invoke_open("2".into());
    assert!(game.get_badge().is_empty() && game.get_compat().is_empty());
    // the anti-cheat counts first
    game.invoke_open("3".into());
    assert_eq!(game.get_badge(), "✗ Anti-cheat");
    assert!(game.get_compat().contains("Platinum"));

    // all games at once: only those without a fresh answer are asked for
    nisse_gui::set_compat_pause(std::time::Duration::ZERO);
    let before = asked().len();
    app.global::<nisse_gui::Shared>().set_busy(true);
    p.invoke_look_up_all();
    assert_eq!(asked().len(), before, "not while something runs");
    app.global::<nisse_gui::Shared>().set_busy(false);
    p.invoke_look_up_all();
    let new: Vec<String> = asked()[before..].to_vec();
    assert_eq!(new.len(), 1, "{new:?}");
    assert!(new[0].ends_with("/2.json"), "1 and 3 were fresh");
    assert!(p.get_compat_progress().contains("3 games"));
    assert!(!p.get_updating() && !app.global::<nisse_gui::Shared>().get_busy());

    // updating the list on request
    let before = asked().len();
    p.invoke_update_compat();
    assert_eq!(asked().len(), before + 1);
    assert!(p.get_error().is_empty());

    // off again: nothing shown, nothing asked
    p.invoke_set_compat(false);
    let before = asked().len();
    game.invoke_open("1".into());
    assert!(game.get_badge().is_empty() && asked().len() == before);
    assert!(badges(&data).iter().all(|b| b.1.is_empty()));
    p.invoke_look_up_all();
    assert_eq!(asked().len(), before, "not while it is off");
}
