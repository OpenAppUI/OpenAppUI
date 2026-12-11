//! The leak sentinel's once-per-site warning reaches stderr in a debug build.
//! The framework installs no `log` backend, so a `log::warn!` alone is
//! invisible to an app that adds none.

#![forbid(unsafe_code)]

use openapp_signals::{leak_sentinel, Signal};
use openapp_test_worker::on_main;

use crate::child_stderr::{child_stderr, in_child};

#[cfg(debug_assertions)]
#[test]
fn the_leak_warning_reaches_stderr_without_a_logger() {
    if in_child() {
        on_main(|| {
            leak_sentinel::set_threshold_for_test(5);
            let mut retained: Vec<Signal<i32>> = Vec::new();
            for i in 0..20 {
                retained.push(Signal::new(i));
            }
            drop(retained);
        });
        return;
    }
    let stderr =
        child_stderr("leak_sentinel_stderr::the_leak_warning_reaches_stderr_without_a_logger");
    let hits = stderr.lines().filter(|l| l.contains(file!())).count();
    assert_eq!(
        hits, 1,
        "the leak warning names the mint site once on stderr\n{stderr}"
    );
}
