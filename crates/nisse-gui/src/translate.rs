//! Texts from Rust in the window's language (ui/words.slint, made from the Rust sources by
//! tests/translations.rs).

use crate::{App, Words};
use slint::ComponentHandle;
use std::cell::RefCell;

thread_local! {
    /// The windows, for texts in their language. Only on their own thread; elsewhere texts stay English.
    static WINDOWS: RefCell<Vec<slint::Weak<App>>> = const { RefCell::new(Vec::new()) };
}

/// A window whose language texts follow.
pub(crate) fn add_window(app: &App) {
    WINDOWS.with_borrow_mut(|w| {
        w.retain(|w| w.upgrade().is_some());
        w.push(app.as_weak());
    });
}

/// A text of the window in the chosen language (ui/words.slint, made from the Rust sources by
/// tests/translations.rs). English where it isn't translated, and on other threads.
pub(crate) fn t(english: &str) -> String {
    assert!(
        !crate::working(),
        "\"{english}\" is translated in background work, where the app shows it in English"
    );
    let app = WINDOWS.with_borrow(|w| w.iter().find_map(slint::Weak::upgrade));
    match app {
        Some(app) => app.global::<Words>().invoke_text(english.into()).into(),
        None => english.to_string(),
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

/// A count in a whole sentence, singular or plural: plural(2, "%0 game copied", "%0 games copied").
pub(crate) fn plural(n: impl Into<u64>, one: &str, many: &str) -> String {
    let n = n.into();
    tf(if n == 1 { one } else { many }, &[&n])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_are_filled_once() {
        let v: [&dyn std::fmt::Display; 2] = [&"a%1b", &"%0"];
        assert_eq!(fill("%0 and %1, 100% %2 %x", &v), "a%1b and %0, 100% %2 %x");
    }
}
