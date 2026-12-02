//! Draws every screen into a picture without opening a window (PPM files), to check how it looks:
//! `cargo run -p nisse-gui --example pictures -- FOLDER [WIDTH HEIGHT]`
//! It shows the Steam that STEAM_ROOT points to; use a mock one. With BACKUP set, the Restore Saves
//! screen is drawn at every step, up to a real restore into that (mock!) Steam; with DRIVE set, the same
//! for Migrate Games. LANGUAGE=ja draws every picture in that language; SCALE=2 draws them twice as sharp
//! (WIDTH and HEIGHT stay the window's size in logical pixels).

use nisse_gui::{App, Copies, Data, Fix, FixKind, Game, Migrate, Page, Restore, Undo};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, Model, PhysicalSize, Rgb8Pixel};
use std::io::Write;
use std::rc::Rc;

struct Headless(Rc<MinimalSoftwareWindow>);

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
    // never the real system's drives
    nisse_gui::set_disks(
        || Ok(vec![("/x".into(), "Windows".into(), 500_000_000_000)]),
        |_| Err("only a picture".into()),
        |_| Err("only a picture".into()),
    );
    nisse_gui::load_now(&app);
    app.show()?;
    window.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
        scale_factor: scale,
    });
    // the picture's pixels; w and h stay the window's size in logical pixels
    let (pw, ph) = ((w as f32 * scale) as u32, (h as f32 * scale) as u32);
    window.set_size(PhysicalSize::new(pw, ph));
    let draw = |name: &str| -> std::io::Result<()> {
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
        scroll(800.0);
    }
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
    // compatibility badges, with made-up answers instead of the network
    if std::env::var_os("COMPAT").is_some() {
        nisse_gui::set_compat_download(|url, dst| {
            let text = if url.ends_with("games.json") {
                r#"[{"status":"Denied","anticheats":["BattlEye"],"storeIds":{"steam":"102"}}]"#
            } else {
                r#"{"tier":"gold","total":1536}"#
            };
            std::fs::write(dst, text).is_ok()
        });
        app.set_page(Page::Settings);
        app.global::<nisse_gui::Prefs>().invoke_set_compat(true);
        let g = app.global::<Game>();
        app.set_page(Page::Game);
        g.invoke_open("101".into());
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
        r.invoke_preview_now();
        draw("restore-2-preview")?;
        r.set_steam_ask(true);
        draw("restore-3-steam")?;
        r.set_steam_ask(false);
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
        // scrolled down the list: the banner is a thin strip, From/To and the heading stay
        scroll(-400.0);
        draw("migrate-1-scrolled")?;
        scroll(800.0);
        m.invoke_toggle(0);
        m.invoke_toggle(1);
        m.invoke_preview_now();
        draw("migrate-2-preview")?;
        m.set_steam_ask(true);
        draw("migrate-3-steam")?;
        m.set_steam_ask(false);
        // what a running copy looks like
        m.set_busy(true);
        m.set_changing(true);
        m.set_progress(0.42);
        // (a made-up line: written here, not by Nisse, so in the picture's language by hand)
        let copying = match std::env::var("LANGUAGE").as_deref() {
            Ok("ja") => "コピー中: ELDEN RING · 49Gのうち20G",
            _ => "Copying: ELDEN RING · 20G of 49G",
        };
        m.set_busy_text(copying.into());
        draw("migrate-4-copying")?;
        m.set_busy(false);
        m.set_changing(false);
        m.invoke_start_now();
        draw("migrate-5-done")?;
        m.invoke_restore_saves();
        draw("migrate-6-saves")?;
        // closing while a drive Nisse mounted is in use
        m.set_exit_busy("/run/media/alex/Games".into());
        draw("migrate-7-closing")?;
        m.set_exit_busy("".into());
    }
    Ok(())
}
