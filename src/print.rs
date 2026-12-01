//! `println!`/`eprintln!` for this crate that never panic. The standard ones do when the reader goes
//! away (e.g. `nisse ... | head`), which could stop a command halfway through moving folders.

use std::sync::atomic::AtomicBool;

/// Print nothing to stdout (for `--json`, where only the JSON belongs there).
pub(crate) static QUIET: AtomicBool = AtomicBool::new(false);

macro_rules! println {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        if !crate::print::QUIET.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = std::writeln!(std::io::stdout(), $($arg)*);
        }
    }};
}

macro_rules! eprintln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = std::writeln!(std::io::stderr(), $($arg)*);
    }};
}
