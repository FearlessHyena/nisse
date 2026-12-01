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
    Strong,
}

/// How the texts of a list belong together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    Lines,
    /// Side by side.
    Parts,
    /// Side by side, set apart more.
    Wide,
    /// Facts in a row.
    Dots,
    /// What happened, then why.
    Dash,
    /// A problem, then its cause.
    Causes,
    Sentences,
}

impl Join {
    fn separator(self) -> &'static str {
        match self {
            Join::Lines => "\n",
            Join::Parts => " ",
            Join::Wide => "  ",
            Join::Dots => " · ",
            Join::Dash => " - ",
            Join::Causes => ": ",
            Join::Sentences => ". ",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Content {
    /// Something to translate.
    Msg(Msg),
    /// Names, paths, numbers; also texts that aren't in `Msg` yet.
    Raw(String),
    /// Several texts next to or below each other.
    List(Join, Vec<Text>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    pub content: Content,
    pub tone: Tone,
    /// Values of the message that stand out, by name.
    pub marks: Vec<(&'static str, Tone)>,
}

impl Tone {
    fn paint(self, s: String) -> String {
        let s = console::style(s);
        match self {
            Tone::Normal => return s.to_string(),
            Tone::Good => s.green(),
            Tone::Caution => s.yellow(),
            Tone::Faint => s.dim(),
            Tone::Strong => s.bold(),
        }
        .to_string()
    }
}

impl Text {
    fn new(content: Content) -> Text {
        Text {
            content,
            tone: Tone::Normal,
            marks: Vec::new(),
        }
    }

    pub fn list(join: Join, texts: Vec<Text>) -> Text {
        Text::new(Content::List(join, texts))
    }

    pub fn tone(self, tone: Tone) -> Text {
        Text { tone, ..self }
    }

    /// Let one value of the message stand out.
    pub fn mark(mut self, value: &'static str, tone: Tone) -> Text {
        self.marks.push((value, tone));
        self
    }

    /// Without color codes that came in with a raw text.
    fn clean(self) -> Text {
        let content = match self.content {
            Content::Raw(s) => Content::Raw(plain(s)),
            Content::List(j, l) => Content::List(j, l.into_iter().map(Text::clean).collect()),
            c => c,
        };
        Text { content, ..self }
    }

    /// For the terminal, with color.
    pub(crate) fn styled(&self) -> String {
        let s = match &self.content {
            Content::Msg(m) if !self.marks.is_empty() => m.render_with(m.english(), |name, v| {
                match self.marks.iter().find(|(n, _)| *n == name) {
                    Some((_, tone)) => tone.paint(v),
                    None => v,
                }
            }),
            Content::List(j, l) => {
                let l: Vec<String> = l.iter().map(Text::styled).collect();
                l.join(j.separator())
            }
            _ => self.to_string(),
        };
        self.tone.paint(s)
    }
}

impl std::fmt::Display for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match &self.content {
            // pad: also with a width, as for the labels of the header block
            Content::Msg(m) => f.pad(&m.to_string()),
            Content::Raw(s) => f.pad(s),
            Content::List(j, l) => {
                let l: Vec<String> = l.iter().map(Text::to_string).collect();
                f.pad(&l.join(j.separator()))
            }
        }
    }
}

impl From<Msg> for Text {
    fn from(m: Msg) -> Text {
        Text::new(Content::Msg(m))
    }
}
impl From<String> for Text {
    fn from(s: String) -> Text {
        Text::new(Content::Raw(s))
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
/// The problem as a message (if it is one), then the causes, e.g. the system's reason.
impl From<&anyhow::Error> for Text {
    fn from(e: &anyhow::Error) -> Text {
        let mut parts: Vec<Text> = e.chain().map(|c| c.to_string().into()).collect();
        if let Some(m) = e.downcast_ref::<Msg>()
            && m.to_string() == e.to_string()
        {
            parts[0] = m.clone().into();
        }
        match parts.len() {
            1 => parts.remove(0),
            _ => Text::list(Join::Causes, parts),
        }
    }
}
impl From<u64> for Text {
    fn from(n: u64) -> Text {
        n.to_string().into()
    }
}
impl From<Vec<Msg>> for Text {
    fn from(l: Vec<Msg>) -> Text {
        Text::list(Join::Lines, l.into_iter().map(Text::from).collect())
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
    /// A heading with items below it.
    Heading(Text),
    Item(Text),
    /// Header row and the rows below it.
    Table(Vec<Vec<Text>>),
    /// Any other text.
    Text(Text),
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
    let sent = send(|| Event::Text(plain(text).trim().into()));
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
                Event::Text("free 1".into()),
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
    fn errors_keep_their_message_and_cause() {
        use anyhow::Context;
        let m = Msg::NoPrefixes;
        let e = Err::<(), _>(std::io::Error::other("disk full"))
            .context(m.clone())
            .unwrap_err();
        let t = Text::from(&e);
        assert_eq!(t.to_string(), format!("{e:#}"));
        let Content::List(Join::Causes, parts) = t.content else {
            panic!()
        };
        assert_eq!(parts[0].content, Content::Msg(m.clone()));
        assert_eq!(Text::from(&anyhow::Error::from(m.clone())), m.into());
        assert_eq!(
            Text::from(&anyhow::anyhow!("other")).content,
            Content::Raw("other".into())
        );
    }

    #[test]
    fn texts_keep_column_widths() {
        assert_eq!(format!("{:<5}|", Text::from("ab")), "ab   |");
        assert_eq!(format!("{:<5}|", Text::from(Msg::Yes)), "yes  |");
    }

    #[test]
    fn busy_ends_with_an_early_return_too() {
        let got = Rc::new(RefCell::new(Vec::new()));
        let sink = got.clone();
        with_reporter(
            move |e| sink.borrow_mut().push(e),
            || {
                let failing = || -> Result<(), ()> {
                    let _sp = ui::spinner("slow");
                    let _bar = ui::progress("bytes", 10);
                    Err(())
                };
                assert!(failing().is_err());
            },
        );
        let idle = got.borrow().iter().filter(|e| **e == Event::Idle).count();
        assert_eq!(idle, 2);
    }

    #[test]
    fn reporter_is_removed_after_a_panic_too() {
        let r = std::panic::catch_unwind(|| with_reporter(|_: Event| {}, || panic!("test")));
        assert!(r.is_err() && !send(|| Event::Idle));
    }
}
