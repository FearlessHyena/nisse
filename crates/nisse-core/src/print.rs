//! `println!`/`eprintln!` for this crate that never panic. The standard ones do when the reader goes
//! away (e.g. `nisse ... | head`), which could stop a command halfway through moving folders.
//! `println!` goes to the current reporter, if there is one (see `report`).

macro_rules! println {
    () => {
        crate::report::line("")
    };
    ($($arg:tt)*) => {
        crate::report::line(&format!($($arg)*))
    };
}

macro_rules! eprintln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = std::writeln!(std::io::stderr(), $($arg)*);
    }};
}
