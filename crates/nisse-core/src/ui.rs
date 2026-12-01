//! Terminal output: colors, symbols, spinners, tables. Colors switch off automatically when the
//! output is not a terminal, or with NO_COLOR=1 / --no-color.

use crate::report::{self, Event, Level, plain};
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
pub fn kv(key: &str, value: impl Display) {
    if report::send(|| Event::Field(key.into(), plain(&value))) {
        return;
    }
    println!("  {:<13} {}", style(key).dim(), value);
}

/// Section header for one game / prefix.
pub fn section(name: &str, meta: &str) {
    if report::send(|| Event::Section {
        name: plain(name),
        meta: plain(meta),
    }) {
        return;
    }
    println!();
    println!(
        "{} {}  {}",
        style("▸").cyan().bold(),
        style(name).bold(),
        style(meta).dim()
    );
}

fn item(level: Level, symbol: &str, sym_style: Style, label: &str, text: impl Display) {
    if report::send(|| Event::Message {
        level,
        text: plain(&text),
    }) {
        return;
    }
    println!(
        "  {} {:<9} {}",
        sym_style.apply_to(symbol),
        sym_style.apply_to(label),
        text
    );
}

pub fn copy(label: &str, text: impl Display) {
    item(Level::Copy, "✓", Style::new().green(), label, text);
}
pub fn skip(text: impl Display) {
    item(Level::Skip, "–", Style::new().yellow(), "skip", text);
}
pub fn same(text: impl Display) {
    item(Level::Same, "=", Style::new().dim(), "same", text);
}
pub fn warn(text: impl Display) {
    item(
        Level::Warning,
        "!",
        Style::new().yellow().bold(),
        "warning",
        text,
    );
}
pub fn fail(text: impl Display) {
    item(
        Level::Failed,
        "✗",
        Style::new().red().bold(),
        "failed",
        text,
    );
}
pub fn ok(text: impl Display) {
    item(Level::Ok, "✓", Style::new().green().bold(), "ok", text);
}
pub fn info(text: impl Display) {
    item(Level::Info, "•", Style::new().cyan(), "", text);
}
pub fn step(text: impl Display) {
    item(Level::Step, "→", Style::new().cyan(), "", text);
}

/// Indented continuation line (e.g. destination path), dimmed.
pub fn detail(text: impl Display) {
    if report::send(|| Event::Detail(plain(&text))) {
        return;
    }
    println!("              {}", style(text).dim());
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

/// Shown while something slow runs; ends with `finish_and_clear`.
pub struct Spinner(Option<ProgressBar>);

impl Spinner {
    pub fn finish_and_clear(self) {
        match self.0 {
            Some(pb) => pb.finish_and_clear(),
            None => {
                report::send(|| Event::Idle);
            }
        }
    }
}

pub fn spinner(msg: impl Into<String>) -> Spinner {
    let msg = msg.into();
    if report::send(|| Event::Busy(msg.clone())) {
        return Spinner(None);
    }
    let pb = ProgressBar::new_spinner();
    pb.set_style(
        ProgressStyle::with_template("  {spinner:.cyan} {msg} {elapsed:.dim}")
            .unwrap()
            .tick_strings(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏", "✓"]),
    );
    pb.enable_steady_tick(Duration::from_millis(90));
    pb.set_message(msg);
    Spinner(Some(pb))
}

/// Progress of something with a known size in bytes.
pub struct Progress {
    what: String,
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

    pub fn finish(self) {
        match &self.bar {
            Some(b) => b.finish_and_clear(),
            None => {
                self.send();
                report::send(|| Event::Idle);
            }
        }
    }
}

pub fn progress(what: &str, total: u64) -> Progress {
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
        what: what.into(),
        done: 0,
        total,
        bar,
        last: None,
    }
}

pub fn table() -> comfy_table::Table {
    let mut t = comfy_table::Table::new();
    t.load_style(comfy_table::presets::UTF8_FULL_CONDENSED.with_rounded_corners())
        .set_content_arrangement(comfy_table::ContentArrangement::Dynamic);
    if !console::colors_enabled() {
        t.force_no_tty();
    }
    // Wrap to the terminal, minus the indent of print_table. Piped output is never wrapped.
    let term = console::Term::stdout();
    if term.is_term()
        && let Some((_, columns)) = term.size_checked()
    {
        t.set_width(columns.saturating_sub(2).max(40));
    }
    t
}

/// Colored table cells. Cells must not contain text colored with `dim`, `green` etc.: the table
/// counts the invisible color codes as text, which breaks columns and wrapping.
pub fn dim_cell(text: impl Display) -> Cell {
    Cell::new(text).add_attribute(Attribute::Dim)
}
pub fn green_cell(text: impl Display) -> Cell {
    Cell::new(text).fg(Color::DarkGreen)
}
pub fn yellow_cell(text: impl Display) -> Cell {
    Cell::new(text).fg(Color::DarkYellow)
}

pub fn print_table(t: &comfy_table::Table) {
    if report::send(|| {
        let cells = |row: &comfy_table::Row| row.cell_iter().map(Cell::content).collect();
        Event::Table(
            t.header()
                .into_iter()
                .chain(t.row_iter())
                .map(cells)
                .collect(),
        )
    }) {
        return;
    }
    for line in t.to_string().lines() {
        println!("  {line}");
    }
}
