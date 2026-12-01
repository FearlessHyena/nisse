//! Terminal output: colors, symbols, spinners, tables. Colors switch off automatically when the
//! output is not a terminal, or with NO_COLOR=1 / --no-color.

use comfy_table::{Attribute, Cell, Color};
use console::{Style, style};
use indicatif::{ProgressBar, ProgressStyle};
use std::fmt::Display;
use std::time::Duration;

pub const APP: &str = env!("CARGO_PKG_NAME");

pub fn title(command: &str) {
    println!();
    println!(
        "{} {}",
        style(format!(" {APP} ")).black().on_cyan().bold(),
        style(command).cyan().bold()
    );
    rule();
}

pub fn rule() {
    let width = console::Term::stdout().size().1.clamp(40, 90) as usize;
    println!("{}", style("─".repeat(width)).dim());
}

/// "  Key       value" line for the header block.
pub fn kv(key: &str, value: impl Display) {
    println!("  {:<13} {}", style(key).dim(), value);
}

/// Section header for one game / prefix.
pub fn section(name: &str, meta: &str) {
    println!();
    println!(
        "{} {}  {}",
        style("▸").cyan().bold(),
        style(name).bold(),
        style(meta).dim()
    );
}

fn item(symbol: &str, sym_style: Style, label: &str, text: impl Display) {
    println!(
        "  {} {:<9} {}",
        sym_style.apply_to(symbol),
        sym_style.apply_to(label),
        text
    );
}

pub fn copy(label: &str, text: impl Display) {
    item("✓", Style::new().green(), label, text);
}
pub fn skip(text: impl Display) {
    item("–", Style::new().yellow(), "skip", text);
}
pub fn same(text: impl Display) {
    item("=", Style::new().dim(), "same", text);
}
pub fn warn(text: impl Display) {
    item("!", Style::new().yellow().bold(), "warning", text);
}
pub fn fail(text: impl Display) {
    item("✗", Style::new().red().bold(), "failed", text);
}
pub fn ok(text: impl Display) {
    item("✓", Style::new().green().bold(), "ok", text);
}
pub fn info(text: impl Display) {
    item("•", Style::new().cyan(), "", text);
}
pub fn step(text: impl Display) {
    item("→", Style::new().cyan(), "", text);
}

/// Indented continuation line (e.g. destination path), dimmed.
pub fn detail(text: impl Display) {
    println!("              {}", style(text).dim());
}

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
    println!("    {}", style(cmd).cyan());
}

pub fn spinner(msg: impl Into<String>) -> ProgressBar {
    let pb = ProgressBar::new_spinner();
    pb.set_style(
        ProgressStyle::with_template("  {spinner:.cyan} {msg} {elapsed:.dim}")
            .unwrap()
            .tick_strings(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏", "✓"]),
    );
    pb.enable_steady_tick(Duration::from_millis(90));
    pb.set_message(msg.into());
    pb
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
    for line in t.to_string().lines() {
        println!("  {line}");
    }
}
