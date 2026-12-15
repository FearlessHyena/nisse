//! Draws every screen into a picture without opening a window (PPM files), to check how it looks:
//! `cargo run -p nisse-gui --example pictures -- FOLDER [WIDTH HEIGHT]`
//! It shows the Steam that STEAM_ROOT points to; use a mock one. With BACKUP set, the Restore Saves
//! screen is drawn at every step, up to a real restore into that (mock!) Steam; with DRIVE set, the same
//! for Migrate Games. LANGUAGE=ja draws every picture in that language; SCALE=2 draws them twice as sharp
//! (WIDTH and HEIGHT stay the window's size in logical pixels). For pictures that must look real but
//! show mock data: SHOW_DRIVE=/run/media/shu/Windows shows the DRIVE folder under that name, and
//! SHOW_FREE=210G shows that much free space on Migrate Games (the mock folders are in a small /tmp).
//! STORYBOOK=1 draws the painted Storybook pictures instead of the Classic drawings.

use nisse_gui::{App, Copies, Data, Fix, FixKind, Game, Migrate, Page, Restore, Undo, Words};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, Model, PhysicalSize, Rgb8Pixel};
use std::io::Write;
use std::rc::Rc;

struct Headless(Rc<MinimalSoftwareWindow>);

/// Only for the picture: the mock drive under a real-looking name, and more free space (SHOW_DRIVE,
/// SHOW_FREE). Nisse itself never does this.
fn dress(app: &App) {
    let m = app.global::<Migrate>();
    if let (Some(real), Ok(shown)) = (std::env::var_os("DRIVE"), std::env::var("SHOW_DRIVE")) {
        let real = real.to_string_lossy().to_string();
        let swap = |t: &str| t.replace(&real, &shown);
        m.set_drive(swap(&m.get_drive()).into());
        // a real drive like that is mounted read-only: no "writable" warning
        m.set_warning("".into());
        let drives = m.get_drives();
        for i in 0..drives.row_count() {
            let mut d = drives.row_data(i).unwrap();
            d.place = swap(&d.place).into();
            drives.set_row_data(i, d);
        }
    }
    if let Ok(free) = std::env::var("SHOW_FREE") {
        let line = m.get_target_line().to_string();
        let chosen = m.get_targets().iter().find(|t| t.chosen);
        if let Some(t) = chosen.filter(|t| !t.free.is_empty() && t.free != free.as_str()) {
            m.set_target_line(line.replace(t.free.as_str(), &free).into());
        }
        let targets = m.get_targets();
        for i in 0..targets.row_count() {
            let mut t = targets.row_data(i).unwrap();
            t.free = free.clone().into();
            targets.set_row_data(i, t);
        }
        if !m.get_preview_left().is_empty() {
            // what the ticked games would take, as their sizes say (the mock files are tiny), and what
            // is left of the free space after that
            let need = m.get_selected_size().to_string();
            let gb = |t: &str| t.trim_end_matches('G').parse::<f64>().ok();
            let left = match (gb(&free), gb(&need)) {
                (Some(f), Some(n)) => format!("{:.0}G", f - n),
                _ => free.clone(),
            };
            m.set_preview_need(need.into());
            m.set_preview_left(left.into());
        }
    }
}

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder = args.first().ok_or("give a folder")?;
    let size = |i: usize, default: u32| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(default);
    let (w, h) = (size(1, 1280), size(2, 860));
    if std::env::var_os("STEAM_ROOT").is_none() {
        return Err("set STEAM_ROOT to a mock Steam folder".into());
    }
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window.clone())))?;
    let app: App = nisse_gui::create()?;
    if let Some(lang) = std::env::var_os("LANGUAGE") {
        slint::select_bundled_translation(&lang.to_string_lossy())?;
    }
    let scale: f32 = std::env::var("SCALE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0);
    // the pictures show a closed Steam, whether the real one is open or not
    nisse_gui::set_steam(nisse_gui::Steam {
        running: || false,
        game_running: || false,
        quit: || Ok(()),
        patience: std::time::Duration::ZERO,
    });
    // never the real system's drives
    nisse_gui::set_disks(
        || Ok(vec![("/x".into(), "Windows".into(), 500_000_000_000)]),
        |_| Err("only a picture".into()),
        |_| Err("only a picture".into()),
    );
    // never the real desktop's wishes
    nisse_gui::set_desktop_reduced_motion(|| false);
    nisse_gui::load_now(&app);
    if std::env::var_os("STORYBOOK").is_some() {
        // as the Settings button does: saved (in the mock HOME), so that loading keeps it
        app.global::<nisse_gui::Prefs>()
            .invoke_set_art_style(nisse_gui::ArtStyle::Storybook);
    }
    app.show()?;
    window.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
        scale_factor: scale,
    });
    // the picture's pixels; w and h stay the window's size in logical pixels
    let (pw, ph) = ((w as f32 * scale) as u32, (h as f32 * scale) as u32);
    window.set_size(PhysicalSize::new(pw, ph));
    let draw = |name: &str| -> std::io::Result<()> {
        dress(&app);
        for _ in 0..3 {
            slint::platform::update_timers_and_animations();
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
        let mut pixels = vec![Rgb8Pixel::default(); (pw * ph) as usize];
        window.request_redraw();
        window.draw_if_needed(|r| {
            r.render(&mut pixels, pw as usize);
        });
        let mut f = std::fs::File::create(format!("{folder}/{name}.ppm"))?;
        write!(f, "P6\n{pw} {ph}\n255\n")?;
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        f.write_all(&bytes)
    };
    // the mouse wheel over the lower part of the window (negative: down)
    let scroll = |dy: f32| {
        let at = slint::LogicalPosition::new(w as f32 * 0.6, h as f32 * 0.75);
        let _ = window.dispatch_event_with_result(slint::platform::WindowEvent::PointerMoved {
            position: at,
        });
        let _ = window.dispatch_event_with_result(slint::platform::WindowEvent::PointerScrolled {
            position: at,
            delta_x: 0.0,
            delta_y: dy,
        });
    };
    for (page, name) in [
        (Page::Home, "home"),
        (Page::Library, "library"),
        (Page::Migrate, "migrate"),
        (Page::Restore, "restore"),
        (Page::Activity, "activity"),
        (Page::Settings, "settings"),
    ] {
        app.set_page(page);
        draw(name)?;
        // scrolled down: what stays on top, and the thin banner
        scroll(-400.0);
        draw(&format!("{name}-scrolled"))?;
        if page == Page::Settings {
            // its end: the switches and About
            scroll(-5000.0);
            draw("settings-end")?;
            scroll(5000.0);
        }
        scroll(800.0);
    }
    // Activity as a list, and its grid with an entry opened (a click on the first card)
    app.set_page(Page::Activity);
    let data = app.global::<Data>();
    data.set_run_grid(false);
    draw("activity-list")?;
    data.set_run_grid(true);
    let click = |x: f32, y: f32| {
        use slint::platform::{PointerEventButton, WindowEvent};
        let position = slint::LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        for e in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            let _ = window.dispatch_event_with_result(e);
        }
    };
    // a card of the second day (window 1100 wide)
    let at = |name: &str, or: f32| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(or)
    };
    let (cx, cy) = (at("CLICK_X", 900.0), at("CLICK_Y", 660.0));
    click(cx, cy);
    draw("activity-open")?;
    click(cx, cy);
    // the menu folded to its icons
    app.set_page(Page::Home);
    app.global::<nisse_gui::Shared>().set_nav_folded(true);
    draw("home-menu-folded")?;
    app.global::<nisse_gui::Shared>().set_nav_folded(false);
    // Settings' Look & language: the picture style choice
    app.set_page(Page::Settings);
    scroll(-1500.0);
    draw("settings-look")?;
    scroll(4000.0);
    // the first game that has a Windows folder; only previews here
    let g = app.global::<Game>();
    let (data, x) = (app.global::<Data>(), app.global::<Fix>());
    for item in data.get_games().iter() {
        g.invoke_open(item.appid);
        if g.get_has_folder() {
            break;
        }
    }
    draw("game-1")?;
    g.set_show_technical(true);
    draw("game-2-technical")?;
    for (kind, name) in [
        (FixKind::Fresh, "game-3-fresh"),
        (FixKind::FileNames, "game-4-names"),
    ] {
        x.invoke_ask(kind);
        draw(name)?;
        x.invoke_close();
    }
    // compatibility badges, never from the network: saved ProtonDB summaries (COMPAT_DIR/APPID.json, no
    // anti-cheat list), else made-up answers
    if std::env::var_os("COMPAT").is_some() {
        nisse_gui::set_compat_download(|url, dst| {
            let saved = std::env::var_os("COMPAT_DIR").map(std::path::PathBuf::from);
            let text = match (&saved, url.ends_with("games.json")) {
                (Some(_), true) => "[]".to_string(),
                (Some(dir), false) => {
                    let file = url.rsplit('/').next().unwrap_or_default();
                    match std::fs::read_to_string(dir.join(file)) {
                        Ok(t) => t,
                        Err(_) => return false,
                    }
                }
                (None, true) => {
                    r#"[{"status":"Denied","anticheats":["BattlEye"],"storeIds":{"steam":"102"}}]"#
                        .to_string()
                }
                (None, false) => r#"{"tier":"gold","total":1536}"#.to_string(),
            };
            std::fs::write(dst, text).is_ok()
        });
        app.set_page(Page::Settings);
        app.global::<nisse_gui::Prefs>().invoke_set_compat(true);
        let g = app.global::<Game>();
        app.set_page(Page::Game);
        // the first game of the library (any mock Steam)
        let first = app
            .global::<Data>()
            .get_games()
            .row_data(0)
            .map(|g| g.appid);
        g.invoke_open(first.unwrap_or_default());
        draw("compat-game")?;
        app.set_page(Page::Library);
        draw("compat-library")?;
        app.global::<nisse_gui::Prefs>().invoke_set_compat(false);
    }

    if std::env::var_os("LIGHT").is_some() {
        app.global::<nisse_gui::Theme>().set_light(true);
        for (page, name) in [
            (Page::Home, "light-home"),
            (Page::Library, "light-library"),
            (Page::Settings, "light-settings"),
        ] {
            app.set_page(page);
            draw(name)?;
        }
    }
    // what a translation changes (the test language), then back
    // TEST_LANGUAGE=1 for the test language, or a language's code such as ja
    if let Some(lang) = std::env::var_os("TEST_LANGUAGE") {
        let lang = lang.to_string_lossy();
        let lang = if lang == "1" {
            "qps-ploc"
        } else {
            lang.as_ref()
        };
        slint::select_bundled_translation(lang)?;
        nisse_gui::load_now(&app); // texts from Rust are translated when they are shown
        app.set_page(Page::Library);
        draw("library-test-language")?;
        app.set_page(Page::Settings);
        draw("settings-test-language")?;
        app.set_page(Page::Home);
        draw("home-test-language")?;
        slint::select_bundled_translation("en")?;
    }
    if let Some(backup) = std::env::var_os("BACKUP") {
        app.set_page(Page::Restore);
        let r = app.global::<Restore>();
        r.invoke_use_path(backup.to_string_lossy().as_ref().into());
        draw("restore-1-games")?;
        // sorted by last played, only the games with something to restore
        r.set_sort(2);
        r.invoke_resort();
        r.set_show("restore".into());
        r.invoke_refilter();
        draw("restore-1-sorted")?;
        r.set_grid(true);
        draw("restore-1-grid")?;
        r.set_grid(false);
        r.set_sort(0);
        r.invoke_resort();
        r.set_show("all".into());
        r.invoke_refilter();
        // nothing is ticked after a scan: tick two to preview
        r.invoke_toggle(2);
        r.invoke_toggle(3);
        // with BACKUP from scratch/pic: the first has a newer save here
        r.invoke_toggle(0);
        r.invoke_preview_now();
        draw("restore-2-preview")?;
        // the result on the tiles
        r.set_grid(true);
        draw("restore-2-preview-grid")?;
        // the hover box of the first tile (where the pointer would be: the grid's first tile)
        let first = r.get_games().iter().next();
        if let Some(g) = first {
            let tip = app.global::<nisse_gui::Tip>();
            tip.invoke_show(g.name, g.tip, 244.0, 560.0, 150.0, 300.0, true);
            draw("restore-2-tip")?;
            tip.set_shown(false);
        }
        r.set_grid(false);
        r.set_steam_ask(true);
        draw("restore-3-steam")?;
        r.set_steam_ask(false);
        let shared = app.global::<nisse_gui::Shared>();
        shared.set_umu_ask(2);
        draw("restore-3-umu")?;
        shared.set_umu_ask(0);
        r.invoke_restore_now();
        draw("restore-4-done")?;
        let u = app.global::<Undo>();
        u.invoke_ask(r.get_result_run());
        draw("undo-1-preview")?;
        app.set_page(Page::Activity);
        u.invoke_close();
        draw("undo-2-activity")?;
        // with a history now
        for item in data.get_games().iter() {
            g.invoke_open(item.appid);
            if g.get_history().row_count() > 0 {
                break;
            }
        }
        draw("game-5-history")?;
        // only looks and asks
        let c = app.global::<Copies>();
        app.set_page(Page::Copies);
        c.invoke_opened();
        draw("copies-1")?;
        for i in 0..c.get_items().row_count() as i32 {
            c.invoke_toggle(i);
        }
        c.invoke_keep(0);
        draw("copies-2-ticked")?;
        c.invoke_ask();
        draw("copies-3-question")?;
        c.invoke_never_mind();
        c.invoke_keep(0);
        // what putting a folder back looks like
        u.set_folders(true);
        u.set_undone(1);
        u.set_open(true);
        draw("undo-3-folder")?;
        u.set_done(true);
        draw("undo-4-folder-done")?;
        u.set_done(false);
        u.set_open(false);
    }
    // the library as a grid of tiles
    app.set_page(Page::Library);
    app.global::<nisse_gui::Data>().set_grid(true);
    draw("library-grid")?;
    // far down: the tiles there get their pictures too
    scroll(-3000.0);
    draw("library-grid-scrolled")?;
    scroll(3000.0);
    app.global::<nisse_gui::Data>().set_grid(false);
    draw("library-list")?;
    if let Some(drive) = std::env::var_os("DRIVE") {
        app.set_page(Page::Migrate);
        let m = app.global::<Migrate>();
        m.invoke_opened();
        draw("migrate-0-start")?;
        m.invoke_find_disks();
        draw("migrate-0-unmounted")?;
        m.invoke_use_drive(drive.to_string_lossy().as_ref().into());
        m.invoke_select_target(0);
        draw("migrate-1-games")?;
        // sorted by last played: the day shows next to the size
        m.set_sort(4);
        m.invoke_resort();
        draw("migrate-1-sorted")?;
        m.set_grid(true);
        draw("migrate-1-grid")?;
        m.set_grid(false);
        m.set_sort(0);
        m.invoke_resort();
        // scrolled down the list: the banner is a thin strip, From/To and the heading stay
        scroll(-400.0);
        draw("migrate-1-scrolled")?;
        scroll(800.0);
        m.invoke_toggle(0);
        m.invoke_toggle(1);
        m.invoke_preview_now();
        draw("migrate-2-preview")?;
        m.set_grid(true);
        draw("migrate-2-preview-grid")?;
        m.set_grid(false);
        m.set_steam_ask(true);
        draw("migrate-3-steam")?;
        m.set_steam_ask(false);
        // what a running copy looks like
        m.set_busy(true);
        m.set_changing(true);
        m.set_progress(0.42);
        // (a made-up line: written here, not by Nisse, so in the picture's language by hand)
        // the first ticked game, 42 % done
        let games = m.get_games();
        let first = games.iter().find(|g| g.ticked);
        let (name, size) = first.map_or(("ELDEN RING".into(), "49G".into()), |g| {
            (g.name.to_string(), g.right.to_string())
        });
        let gb: f64 = size.trim_end_matches('G').parse().unwrap_or(49.0);
        let done = format!("{:.0}G", gb * 0.42);
        // the app's own text, in the picture's language
        let copying = app
            .global::<Words>()
            .invoke_text("Copying %0 · %1 of %2".into())
            .replace("%0", &name)
            .replace("%1", &done)
            .replace("%2", &size);
        m.set_busy_text(copying.into());
        // from the top: the progress, not the preview
        scroll(4000.0);
        draw("migrate-4-copying")?;
        m.set_busy(false);
        m.set_changing(false);
        m.invoke_start_now();
        draw("migrate-5-done")?;
        m.invoke_restore_saves();
        draw("migrate-6-saves")?;
        // closing while a drive Nisse mounted is in use
        m.set_exit_busy("/run/media/shu/Windows".into());
        draw("migrate-7-closing")?;
        m.set_exit_busy("".into());
    }
    Ok(())
}
