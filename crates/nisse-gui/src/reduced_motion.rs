//! Does the desktop ask apps to reduce motion?
//!
//! First the XDG Settings portal: `org.freedesktop.appearance` / `reduced-motion`, a u32 (0 = no
//! preference, 1 = reduced motion; xdg-desktop-portal 1.21, "Add a new reduced motion setting to the
//! Settings Portal"). Docs: <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html>
//! It is read with zbus, like the light/dark setting (folder_dialog.rs): no extra crate. A desktop whose
//! portal doesn't have the key yet answers nothing, and the fallback is used.
//!
//! Fallback below: Plasma's animation speed slider. "Instant" writes
//! `AnimationDurationFactor=0` under `[KDE]` in ~/.config/kdeglobals.
//!
//! The result only sets the DEFAULT of Settings > Reduce motion; the user's
//! own choice in Nisse always wins.

use std::path::PathBuf;

pub fn system_prefers_reduced_motion() -> bool {
    if crate::folder_dialog::appearance("reduced-motion") == Some(1) {
        return true;
    }
    kde_animations_instant().unwrap_or(false)
}

fn kde_animations_instant() -> Option<bool> {
    let path = config_home()?.join("kdeglobals");
    let text = std::fs::read_to_string(path).ok()?;
    let mut in_kde = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_kde = line == "[KDE]";
        } else if in_kde && let Some(v) = line.strip_prefix("AnimationDurationFactor=") {
            let factor: f32 = v.trim().parse().ok()?;
            return Some(factor <= 0.0);
        }
    }
    None
}

fn config_home() -> Option<PathBuf> {
    // a relative XDG_CONFIG_HOME is ignored, as the XDG spec says (like settings.rs)
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}
