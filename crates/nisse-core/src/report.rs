//! Where the library's messages go. Normally they are printed for the terminal (see `ui`). A caller
//! such as a GUI runs a command inside `with_reporter` and gets them as events instead.

use crate::msg::Msg;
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

/// How a text looks in the terminal. A GUI may ignore it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Normal,
    Good,
    Caution,
    Faint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Content {
    /// Something to translate.
    Msg(Msg),
    /// Names, paths, numbers; also texts that aren't in `Msg` yet.
    Raw(String),
    /// Several texts, one per line.
    Lines(Vec<Text>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    pub content: Content,
    pub tone: Tone,
}

impl Text {
    pub fn tone(self, tone: Tone) -> Text {
        Text { tone, ..self }
    }

    /// Without color codes that came in with a raw text.
    fn clean(self) -> Text {
        match self.content {
            Content::Raw(s) => Text {
                content: Content::Raw(plain(s)),
                tone: self.tone,
            },
            _ => self,
        }
    }

    /// For the terminal, with color.
    pub(crate) fn styled(&self) -> String {
        let s = console::style(self.to_string());
        match self.tone {
            Tone::Normal => return self.to_string(),
            Tone::Good => s.green(),
            Tone::Caution => s.yellow(),
            Tone::Faint => s.dim(),
        }
        .to_string()
    }
}

impl std::fmt::Display for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match &self.content {
            // pad: also with a width, as for the labels of the header block
            Content::Msg(m) => f.pad(&m.to_string()),
            Content::Raw(s) => f.pad(s),
            Content::Lines(l) => {
                let lines: Vec<String> = l.iter().map(Text::to_string).collect();
                f.pad(&lines.join("\n"))
            }
        }
    }
}

impl From<Msg> for Text {
    fn from(m: Msg) -> Text {
        Text {
            content: Content::Msg(m),
            tone: Tone::Normal,
        }
    }
}
impl From<String> for Text {
    fn from(s: String) -> Text {
        Text {
            content: Content::Raw(s),
            tone: Tone::Normal,
        }
    }
}
impl From<&String> for Text {
    fn from(s: &String) -> Text {
        s.clone().into()
    }
}
impl From<&str> for Text {
    fn from(s: &str) -> Text {
        s.to_string().into()
    }
}
impl From<usize> for Text {
    fn from(n: usize) -> Text {
        n.to_string().into()
    }
}
impl From<Vec<Msg>> for Text {
    fn from(l: Vec<Msg>) -> Text {
        Text {
            content: Content::Lines(l.into_iter().map(Text::from).collect()),
            tone: Tone::Normal,
        }
    }
}

/// One message. Texts have no color codes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// A command starts.
    Title(String),
    /// Key and value of the header block.
    Field(Text, Text),
    /// One game, prefix or library starts.
    Section {
        name: Text,
        meta: Text,
    },
    Message {
        level: Level,
        text: Text,
    },
    /// More about the message before, e.g. a path.
    Detail(Text),
    /// A command the user can copy.
    Command(String),
    /// Header row and the rows below it.
    Table(Vec<Vec<Text>>),
    /// Any other text.
    Text(String),
    /// Something slow starts; it ends with `Idle`.
    Busy(Text),
    /// How far something with a known size is, in bytes; ends with `Idle`.
    Progress {
        what: Text,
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

pub(crate) fn text(t: impl Into<Text>) -> Text {
    t.into().clean()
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
                t.add_row(vec![ui::green_cell("x"), Msg::Yes.into()]);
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
                Event::Field("k".into(), "v".into()),
                Event::Section {
                    name: "s".into(),
                    meta: "m".into()
                },
                Event::Message {
                    level: Level::Warning,
                    text: "w color".into()
                },
                Event::Text(s("free 1")),
                Event::Busy("slow".into()),
                Event::Idle,
                Event::Table(vec![
                    vec!["A".into(), "B".into()],
                    vec![Text::from("x").tone(Tone::Good), Msg::Yes.into()],
                ]),
            ]
        );
        assert!(!send(|| Event::Idle), "the reporter is gone afterwards");
    }

    #[test]
    fn texts_keep_column_widths() {
        assert_eq!(format!("{:<5}|", Text::from("ab")), "ab   |");
        assert_eq!(format!("{:<5}|", Text::from(Msg::Yes)), "yes  |");
    }

    #[test]
    fn reporter_is_removed_after_a_panic_too() {
        let r = std::panic::catch_unwind(|| with_reporter(|_: Event| {}, || panic!("test")));
        assert!(r.is_err() && !send(|| Event::Idle));
    }
}
