//! Nisse's own copy of umu-launcher (nisse_core::umu), downloaded only on the user's click: in the question
//! before a restore that needs it, or in Settings (Download / Update).

use crate::{App, Shared, job};
use slint::ComponentHandle;
use std::cell::Cell;

/// The newest release, downloaded and checked; its version.
fn download() -> Result<String, String> {
    use nisse_core::umu;
    let release = umu::latest(umu::curl).map_err(|e| format!("{e:#}"))?;
    umu::download(&release, umu::curl).map_err(|e| format!("{e:#}"))?;
    Ok(release.version)
}

thread_local! {
    /// Downloads umu-launcher (tests: no network).
    pub(crate) static DOWNLOADER: Cell<fn() -> Result<String, String>> = const { Cell::new(download) };
}

fn get(app: &App) {
    let shared = app.global::<Shared>();
    if shared.get_busy() || shared.get_umu_getting() {
        return;
    }
    shared.set_umu_getting(true);
    shared.set_umu_error("".into());
    shared.set_busy(true);
    let download = DOWNLOADER.get();
    job(app, download, |app, result| {
        let shared = app.global::<Shared>();
        shared.set_umu_getting(false);
        shared.set_busy(false);
        match result {
            Ok(_) => {
                // the question is answered: the games can be prepared now
                shared.set_umu_ask(0);
                crate::restore::umu_ready(app);
                app.global::<crate::Data>().invoke_reload();
            }
            Err(e) => shared.set_umu_error(e.into()),
        }
    });
}

pub(crate) fn connect(app: &App) {
    let shared = app.global::<Shared>();
    let weak = app.as_weak();
    shared.on_get_umu(move || {
        if let Some(app) = weak.upgrade() {
            get(&app);
        }
    });
    let weak = app.as_weak();
    shared.on_skip_umu(move || {
        if let Some(app) = weak.upgrade() {
            crate::restore::skip_umu(&app);
        }
    });
}
