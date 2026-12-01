//! Where the library's messages go. Normally they are printed for the terminal (see `ui`). A caller
//! such as a GUI runs a command inside `with_reporter` and gets them as events instead.

use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Copy,
    Skip,
    Same,
    Warning,
    Failed,
    Ok,
    Info,
    Step,
}

/// One message. Texts are plain, without color codes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// A command starts.
    Title(String),
    /// Key and value of the header block.
    Field(String, String),
    /// One game, prefix or library starts.
    Section {
        name: String,
        meta: String,
    },
    Message {
        level: Level,
        text: String,
    },
    /// More about the message before, e.g. a path.
    Detail(String),
    /// A command the user can copy.
    Command(String),
    /// Header row and the rows below it.
    Table(Vec<Vec<String>>),
    /// Any other text.
    Text(String),
    /// Something slow starts; it ends with `Idle`.
    Busy(String),
    /// How far something with a known size is, in bytes; ends with `Idle`.
    Progress {
        what: String,
        done: u64,
        total: u64,
    },
    Idle,
}

pub trait Reporter {
    fn event(&self, event: Event);
}

impl<F: Fn(Event)> Reporter for F {
    fn event(&self, event: Event) {
        self(event)
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<dyn Reporter>>> = const { RefCell::new(None) };
}

/// Run `f` with its messages (from this thread) sent to `reporter`; nothing is printed.
pub fn with_reporter<T>(reporter: impl Reporter + 'static, f: impl FnOnce() -> T) -> T {
    struct Restore(Option<Rc<dyn Reporter>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.set(self.0.take());
        }
    }
    let _restore = Restore(CURRENT.replace(Some(Rc::new(reporter))));
    f()
}

/// Send an event to the reporter, if there is one. False = print it.
pub(crate) fn send(event: impl FnOnce() -> Event) -> bool {
    let current = CURRENT.with_borrow(Clone::clone);
    match current {
        Some(r) => {
            r.event(event());
            true
        }
        None => false,
    }
}

pub(crate) fn active() -> bool {
    CURRENT.with_borrow(Option::is_some)
}

pub(crate) fn plain(text: impl std::fmt::Display) -> String {
    console::strip_ansi_codes(&text.to_string()).into_owned()
}

/// One line of free text (the crate's `println!`).
pub(crate) fn line(text: &str) {
    let sent = send(|| Event::Text(plain(text).trim().to_string()));
    if !sent {
        use std::io::Write as _;
        let _ = std::writeln!(std::io::stdout(), "{text}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui;

    #[test]
    fn events_are_plain_and_end_with_the_reporter() {
        let got = Rc::new(RefCell::new(Vec::new()));
        let sink = got.clone();
        let result = with_reporter(
            move |e| sink.borrow_mut().push(e),
            || {
                ui::title("t");
                ui::kv("k", ui::green("v"));
                ui::section("s", "m");
                ui::warn("w \u{1b}[33mcolor\u{1b}[0m");
                println!("\n  free {}", 1);
                ui::spinner("slow").finish_and_clear();
                let mut t = ui::table();
                t.set_header(vec!["A", "B"]);
                t.add_row(vec![ui::green_cell("x"), "y".into()]);
                ui::print_table(&t);
                7
            },
        );
        assert_eq!(result, 7);
        let s = String::from;
        assert_eq!(
            *got.borrow(),
            [
                Event::Title(s("t")),
                Event::Field(s("k"), s("v")),
                Event::Section {
                    name: s("s"),
                    meta: s("m")
                },
                Event::Message {
                    level: Level::Warning,
                    text: s("w color")
                },
                Event::Text(s("free 1")),
                Event::Busy(s("slow")),
                Event::Idle,
                Event::Table(vec![vec![s("A"), s("B")], vec![s("x"), s("y")]]),
            ]
        );
        assert!(!send(|| Event::Idle), "the reporter is gone afterwards");
    }

    #[test]
    fn reporter_is_removed_after_a_panic_too() {
        let r = std::panic::catch_unwind(|| with_reporter(|_: Event| {}, || panic!("test")));
        assert!(r.is_err() && !send(|| Event::Idle));
    }
}
