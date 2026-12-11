//! Tier 1b — `watched_file`: the caller's parser over the watch pipeline.
//!
//! - the initial value is `parse` of the file; a save re-parses it;
//! - a save `parse` rejects keeps the prior value, and a later valid save
//!   recovers;
//! - an initial parse failure is `AssetError::Parse` carrying the parser's
//!   message, with no watch started;
//! - two calls on one file are two watches (two parsers may disagree), and
//!   each ends with its own signal.

#![forbid(unsafe_code)]

use std::path::Path;
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_style::{pump_registry_len_for_test, watched_file, AssetError};
use openapp_test_worker::on_main;
use tempfile::TempDir;

/// Far above the 100 ms debounce window: a gate runs on a loaded host.
const BUDGET: Duration = Duration::from_secs(10);
/// How often an unapplied file is written again (a lost FS event is re-issued).
const REWRITE_EVERY: Duration = Duration::from_secs(1);

/// The test parser: a decimal number, or the parser's own error text.
fn number(bytes: &[u8]) -> Result<u32, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    text.trim()
        .parse::<u32>()
        .map_err(|e| format!("not a number: {e}"))
}

fn pump_until(path: &Path, text: &str, what: &str, applied: impl Fn() -> bool) {
    let start = Instant::now();
    let mut last_write = start;
    std::fs::write(path, text).expect("write");
    while !applied() {
        assert!(
            start.elapsed() < BUDGET,
            "{what}: not applied after {BUDGET:?}"
        );
        if last_write.elapsed() >= REWRITE_EVERY {
            std::fs::write(path, text).expect("rewrite");
            last_write = Instant::now();
        }
        let _ = pump_pending_reloads();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[serial_test::serial(theme_system_signal)]
fn watched_file_parses_follows_saves_and_keeps_the_prior_value_on_a_bad_save() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("count.txt");
        std::fs::write(&path, "1\n").expect("initial");

        let count = watched_file(&path, number).expect("watched_file");
        assert_eq!(count.peek(), 1, "the initial value is parse(file)");

        pump_until(&path, "2\n", "a valid save", || count.peek() == 2);

        // A save the parser rejects: the prior value stays.
        std::fs::write(&path, "two\n").expect("bad save");
        let until = Instant::now() + Duration::from_millis(600);
        while Instant::now() < until {
            let _ = pump_pending_reloads();
            assert_eq!(count.peek(), 2, "a rejected save keeps the prior value");
            std::thread::sleep(Duration::from_millis(10));
        }

        pump_until(&path, "3\n", "recovery after a bad save", || {
            count.peek() == 3
        });
    });
}

#[test]
#[serial_test::serial(theme_system_signal)]
fn watched_file_initial_parse_failure_is_parse_with_the_parsers_message() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("count.txt");
        std::fs::write(&path, "many\n").expect("initial");
        let len_before = pump_registry_len_for_test();
        match watched_file(&path, number) {
            Err(AssetError::Parse(message)) => assert!(
                message.starts_with("not a number"),
                "Parse carries the parser's own message; got {message:?}"
            ),
            Err(other) => panic!("expected AssetError::Parse, got {other:?}"),
            Ok(_) => panic!("expected AssetError::Parse, got a live signal"),
        }
        assert_eq!(
            pump_registry_len_for_test(),
            len_before,
            "no watch on a failed start"
        );
        match watched_file(temp.path().join("missing.txt"), number) {
            Err(AssetError::NotFound(_)) => {}
            Err(other) => panic!("expected AssetError::NotFound, got {other:?}"),
            Ok(_) => panic!("expected AssetError::NotFound, got a live signal"),
        }
    });
}

#[test]
#[serial_test::serial(theme_system_signal)]
fn each_watched_file_call_is_its_own_watch() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("count.txt");
        std::fs::write(&path, "7\n").expect("initial");

        let len_before = pump_registry_len_for_test();
        let plain = watched_file(&path, number).expect("plain");
        let doubled =
            watched_file(&path, |bytes: &[u8]| number(bytes).map(|n| n * 2)).expect("doubled");
        assert_ne!(
            plain.id(),
            doubled.id(),
            "two parsers never share one signal"
        );
        assert_eq!((plain.peek(), doubled.peek()), (7, 14));
        assert_eq!(pump_registry_len_for_test(), len_before + 2);

        drop(plain);
        let _ = pump_pending_reloads();
        assert_eq!(
            pump_registry_len_for_test(),
            len_before + 1,
            "dropping one signal ends only its own watch"
        );
        pump_until(&path, "8\n", "the surviving watch", || doubled.peek() == 16);
    });
}
