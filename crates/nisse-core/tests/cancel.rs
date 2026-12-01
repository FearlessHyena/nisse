//! In a file (= process) of its own, because the cancel flag counts for the whole program.

use nisse_core::{prefix, util};

#[test]
fn a_cancel_does_not_stop_the_next_command() {
    util::cancel();
    assert!(util::interrupted());
    // ends with an error right away (no App IDs), but it is a new command
    let o = prefix::CasefoldOptions {
        appids: Vec::new(),
        all: false,
        apply: false,
    };
    assert!(prefix::casefold(&o).is_err());
    assert!(!util::interrupted());
}
