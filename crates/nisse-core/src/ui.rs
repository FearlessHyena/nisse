//! Terminal output: colors, symbols, spinners, tables. Colors switch off automatically when the
//! output is not a terminal, or with NO_COLOR=1 / --no-color.

use crate::msg::Msg;
use crate::report::{self, Event, Join, Level, Text, Tone, plain, text};
use comfy_table::{Attribute, Cell, Color};
use console::{Style, style};
use indicatif::{ProgressBar, ProgressStyle};
use std::fmt::Display;
use std::time::{Duration, Instant};

pub const APP: &str = "nisse";

pub fn title(command: &str) {
    if report::send(|| Event::Title(command.into())) {
        return;
    }
    println!();
    println!(
        "{} {}",
        style(format!(" {APP} ")).black().on_cyan().bold(),
        style(command).cyan().bold()
    );
    rule();
}

pub fn rule() {
    if report::active() {
        return;
    }
    let width = console::Term::stdout().size().1.clamp(40, 90) as usize;
    println!("{}", style("─".repeat(width)).dim());
}

/// "  Key       value" line for the header block.
pub fn kv(key: impl Into<Text>, value: impl Into<Text>) {
    let (key, value) = (key.into(), value.into());
    if report::send(|| Event::Field(text(key.clone()), text(value.clone()))) {
        return;
    }
    println!("  {:<13} {}", style(key).dim(), value.styled());
}

/// Value of "Mode" in a dry run.
pub fn dry_run() -> Text {
    let mode = Text::from(Msg::ModeDryRun).tone(Tone::Caution);
    let why = Text::from(Msg::ModeNothingChanged).tone(Tone::Faint);
    Text::list(Join::Parts, vec![mode, why])
}

/// Section header for one game / prefix.
pub fn section(name: impl Into<Text>, meta: impl Into<Text>) {
    let (name, meta) = (name.into(), meta.into());
    if report::send(|| Event::Section {
        name: text(name.clone()),
        meta: text(meta.clone()),
    }) {
        return;
    }
    println!();
    println!(
        "{} {}  {}",
        style("▸").cyan().bold(),
        style(name).bold(),
        style(meta.styled()).dim()
    );
}

fn item(level: Level, symbol: &str, sym_style: Style, label: &str, message: impl Into<Text>) {
    let message = message.into();
    if report::send(|| Event::Message {
        level,
        text: text(message.clone()),
    }) {
        return;
    }
    println!(
        "  {} {:<9} {}",
        sym_style.apply_to(symbol),
        sym_style.apply_to(label),
        message.styled()
    );
}

/// "!" line outside a section, with an empty line before it.
pub fn note(message: impl Into<Text>) {
    let message = message.into();
    if report::send(|| Event::Message {
        level: Level::Warning,
        text: text(message.clone()),
    }) {
        return;
    }
    println!("\n  {} {message}", yellow("!"));
}

/// Line outside a section.
pub fn line(message: impl Into<Text>) {
    let message = message.into();
    if report::send(|| Event::Text(text(message.clone()))) {
        return;
    }
    println!("  {}", message.styled());
}

/// Heading of a list at the end.
pub fn heading(message: impl Into<Text>) {
    let message = message.into();
    if report::send(|| Event::Heading(text(message.clone()))) {
        return;
    }
    println!("\n  {}", bold(&message));
}

/// Item below a heading; `Tone::Caution` if the user has to do something.
pub fn bullet(message: impl Into<Text>) {
    let message = message.into();
    if report::send(|| Event::Item(text(message.clone()))) {
        return;
    }
    let dot = match message.tone {
        Tone::Caution => yellow("•"),
        _ => cyan("•"),
    };
    println!("  {dot} {message}");
}

/// What to do next.
pub fn next(message: impl Into<Text>) {
    let message = message.into();
    if report::send(|| Event::Message {
        level: Level::Step,
        text: text(message.clone()),
    }) {
        return;
    }
    println!("\n  {} {}", cyan("→"), message.styled());
}

/// Empty line; nothing for a GUI.
pub fn gap() {
    if !report::active() {
        println!();
    }
}

/// Indented line before a command.
pub fn hint(message: impl Into<Text>) {
    let message = message.into();
    if report::send(|| Event::Detail(text(message.clone()))) {
        return;
    }
    println!("    {message}");
}

pub fn copy(label: &str, text: impl Into<Text>) {
    item(Level::Copy, "✓", Style::new().green(), label, text);
}
pub fn skip(text: impl Into<Text>) {
    item(Level::Skip, "–", Style::new().yellow(), "skip", text);
}
pub fn same(text: impl Into<Text>) {
    item(Level::Same, "=", Style::new().dim(), "same", text);
}
pub fn warn(text: impl Into<Text>) {
    item(
        Level::Warning,
        "!",
        Style::new().yellow().bold(),
        "warning",
        text,
    );
}
pub fn fail(text: impl Into<Text>) {
    item(
        Level::Failed,
        "✗",
        Style::new().red().bold(),
        "failed",
        text,
    );
}
pub fn ok(text: impl Into<Text>) {
    item(Level::Ok, "✓", Style::new().green().bold(), "ok", text);
}
pub fn info(text: impl Into<Text>) {
    item(Level::Info, "•", Style::new().cyan(), "", text);
}
pub fn step(text: impl Into<Text>) {
    item(Level::Step, "→", Style::new().cyan(), "", text);
}

/// Indented continuation line (e.g. destination path), dimmed.
pub fn detail(message: impl Into<Text>) {
    let message = message.into();
    if report::send(|| Event::Detail(text(message.clone()))) {
        return;
    }
    println!("              {}", style(message).dim());
}

/// Print an error and end the program. Only for the command line, never inside the library.
pub fn stop(text: impl Display) -> ! {
    eprintln!("{} {}", style("✗ STOP").red().bold(), text);
    std::process::exit(1);
}

pub fn dim(text: impl Display) -> String {
    style(text).dim().to_string()
}
pub fn bold(text: impl Display) -> String {
    style(text).bold().to_string()
}
pub fn green(text: impl Display) -> String {
    style(text).green().to_string()
}
pub fn yellow(text: impl Display) -> String {
    style(text).yellow().to_string()
}
pub fn cyan(text: impl Display) -> String {
    style(text).cyan().to_string()
}

/// A command the user can copy: printed on its own line, highlighted.
pub fn command(cmd: impl Display) {
    if report::send(|| Event::Command(plain(&cmd))) {
        return;
    }
    println!("    {}", style(cmd).cyan());
}

/// Shown while something slow runs, until it is dropped (so also if an error ends it early).
pub struct Spinner(Option<ProgressBar>);

impl Spinner {
    pub fn finish_and_clear(self) {}
}

impl Drop for Spinner {
    fn drop(&mut self) {
        match &self.0 {
            Some(pb) => pb.finish_and_clear(),
            None => {
                report::send(|| Event::Idle);
            }
        }
    }
}

pub fn spinner(msg: impl Into<Text>) -> Spinner {
    let msg = msg.into();
    if report::send(|| Event::Busy(text(msg.clone()))) {
        return Spinner(None);
    }
    let pb = ProgressBar::new_spinner();
    pb.set_style(
        ProgressStyle::with_template("  {spinner:.cyan} {msg} {elapsed:.dim}")
            .unwrap()
            .tick_strings(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏", "✓"]),
    );
    pb.enable_steady_tick(Duration::from_millis(90));
    pb.set_message(msg.to_string());
    Spinner(Some(pb))
}

/// Progress of something with a known size in bytes.
pub struct Progress {
    what: Text,
    done: u64,
    total: u64,
    bar: Option<ProgressBar>,
    last: Option<Instant>,
}

impl Progress {
    pub fn add(&mut self, bytes: u64) {
        self.done += bytes;
        match &self.bar {
            Some(b) => b.inc(bytes),
            None => {
                // a few times per second is enough for a GUI
                if self
                    .last
                    .is_none_or(|t| t.elapsed() > Duration::from_millis(200))
                {
                    self.last = Some(Instant::now());
                    self.send();
                }
            }
        }
    }

    fn send(&self) {
        report::send(|| Event::Progress {
            what: self.what.clone(),
            done: self.done,
            total: self.total,
        });
    }

    pub fn finish(self) {}
}

impl Drop for Progress {
    fn drop(&mut self) {
        match &self.bar {
            Some(b) => b.finish_and_clear(),
            None => {
                self.send();
                report::send(|| Event::Idle);
            }
        }
    }
}

pub fn progress(what: impl Into<Text>, total: u64) -> Progress {
    let what = what.into();
    let bar = (!report::active()).then(|| {
        let pb = ProgressBar::new(total);
        pb.set_style(
            ProgressStyle::with_template(
                "  {msg} {bar:30.cyan/dim} {percent:>3}%  {bytes}/{total_bytes}  {bytes_per_sec}  {eta}",
            )
            .unwrap(),
        );
        pb.set_message(what.to_string());
        pb
    });
    Progress {
        what,
        done: 0,
        total,
        bar,
        last: None,
    }
}

/// A table; its cells are texts, so they can be translated.
#[derive(Default)]
pub struct Table {
    header: Vec<Text>,
    rows: Vec<Vec<Text>>,
}

impl Table {
    pub fn set_header(&mut self, header: Vec<impl Into<Text>>) {
        self.header = header.into_iter().map(Into::into).collect();
    }
    pub fn add_row(&mut self, row: Vec<Text>) {
        self.rows.push(row);
    }
}

pub fn table() -> Table {
    Table::default()
}

/// Colored table cells. Raw texts in cells must not have color codes (from `dim`, `green` etc.):
/// the table counts them as text, which breaks columns and wrapping.
pub fn dim_cell(text: impl Into<Text>) -> Text {
    text.into().tone(Tone::Faint)
}
pub fn green_cell(text: impl Into<Text>) -> Text {
    text.into().tone(Tone::Good)
}
pub fn yellow_cell(text: impl Into<Text>) -> Text {
    text.into().tone(Tone::Caution)
}

fn cell(t: &Text) -> Cell {
    let c = Cell::new(t);
    match t.tone {
        Tone::Normal => c,
        Tone::Good => c.fg(Color::DarkGreen),
        Tone::Caution => c.fg(Color::DarkYellow),
        Tone::Faint => c.add_attribute(Attribute::Dim),
        Tone::Strong => c.add_attribute(Attribute::Bold),
    }
}

pub fn print_table(table: &Table) {
    if report::send(|| {
        let header = std::iter::once(&table.header);
        let rows = header.chain(&table.rows);
        Event::Table(
            rows.map(|r| r.iter().cloned().map(text).collect())
                .collect(),
        )
    }) {
        return;
    }
    let mut t = comfy_table::Table::new();
    t.load_style(comfy_table::presets::UTF8_FULL_CONDENSED.with_rounded_corners())
        .set_content_arrangement(comfy_table::ContentArrangement::Dynamic);
    if !console::colors_enabled() {
        t.force_no_tty();
    }
    // Wrap to the terminal, minus the indent below. Piped output is never wrapped.
    let term = console::Term::stdout();
    if term.is_term()
        && let Some((_, columns)) = term.size_checked()
    {
        t.set_width(columns.saturating_sub(2).max(40));
    }
    t.set_header(table.header.iter().map(Text::to_string).collect::<Vec<_>>());
    for row in &table.rows {
        t.add_row(row.iter().map(cell).collect::<Vec<_>>());
    }
    for line in t.to_string().lines() {
        println!("  {line}");
    }
}
