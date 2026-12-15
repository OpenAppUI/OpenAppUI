//! **C-5 (signal-lifetime refactor) — hot-reload per-path dedup memo.**
//!
//! `theme_from_path` / `watched_font` / `watched_image` each `Box::leak`
//! a debouncer, mint a registry-anchored `Signal` cell, and
//! push a pump entry into the thread-local registry (hot_reload.rs
//! :307/:579 + `register_pump`). At HEAD every repeat call for an
//! ALREADY-WATCHED path mints a SECOND immortal signal + a SECOND leaked
//! debouncer worker + a SECOND pump entry — unbounded growth keyed by
//! (path × call count).
//!
//! C-5 adds a thread-local `HashMap<PathBuf, Signal<..>>` memo so a
//! repeat same-path call returns the EXISTING signal. Watcher immortality
//! itself is a documented v0.1 acceptance (hot_reload.rs Pitfall 8); C-5
//! only bounds the growth by DISTINCT PATHS.
//!
//! ## Witnesses
//! - **W5-1** (RED at HEAD): two `theme_from_path(same_path)` calls return
//!   the SAME `SignalId` and add exactly ONE pump-registry entry (today:
//!   two distinct signals + two entries). Asserts BOTH the signal-identity
//!   index AND the pump-registry-length index (a count-only assertion
//!   would false-green a memo that dedups the pump entry but still mints a
//!   fresh signal, and vice-versa).
//! - **W5-2** (GREEN both sides — the over-dedup guard): two DISTINCT
//!   paths still mint two distinct signals + two pump entries.
//! - **W5-3** (RED at HEAD): the same dedup holds for the `watch_asset`
//!   hunk via `watched_image` — a second same-path call returns the same
//!   `SignalId` and adds exactly one pump entry.
//!
//! AP#18: reverting the memo re-REDs W5-1 + W5-3 (distinct ids, +2 entries).

#![forbid(unsafe_code)]

use openapp_paint::test_support::fixtures::sample_png_bytes;
use openapp_style::{pump_registry_len_for_test, theme_from_path, watched_image};
use tempfile::TempDir;

// ── Singleton main-thread worker (mirror of the sibling seam_hot_reload_*
//    tests: the openapp-signals runtime is thread-affine, so the whole
//    body — including the thread-local pump registry + dedup memo — runs
//    on ONE worker thread).

use openapp_test_worker::on_main;

// ─────────────────────────────────────────────────────────────────────────
// W5-1 — theme_from_path: repeat same-path call dedups to ONE signal + ONE
//        pump entry. RED at HEAD.
// ─────────────────────────────────────────────────────────────────────────

#[test]
#[serial_test::serial(theme_system_signal)]
fn theme_from_path_same_path_dedups_to_one_signal_and_one_pump() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("theme.toml");
        std::fs::write(&path, "[colors]\nbackground = \"#000000\"\n").expect("init write");

        // Snapshot the registry length BEFORE — sibling #[test] bodies on
        // this same worker may have left entries, so the load-bearing
        // assertion is on the DELTA, not an absolute count.
        let len_before = pump_registry_len_for_test();

        let sig1 = theme_from_path(&path).expect("first theme_from_path");
        let sig2 = theme_from_path(&path).expect("second theme_from_path (same path)");

        // Index 1 — signal identity: the second call must return the SAME
        // cell, not a fresh immortal signal.
        assert_eq!(
            sig1.id(),
            sig2.id(),
            "a repeat theme_from_path(same_path) must return the EXISTING signal \
             (same SignalId), not mint a second registry-anchored Signal"
        );

        // Index 2 — pump-registry length: exactly ONE new pump entry, not
        // two. Guards the count-only false-green: a memo that reused the
        // signal but still pushed a second pump entry (+ leaked a second
        // debouncer) would pass the id check yet grow the registry by 2.
        assert_eq!(
            pump_registry_len_for_test(),
            len_before + 1,
            "two same-path calls must register EXACTLY one pump entry \
             (one debouncer, one channel), not two"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W5-2 — theme_from_path: DISTINCT paths still mint two. GREEN both sides
//        (the over-dedup guard).
// ─────────────────────────────────────────────────────────────────────────

#[test]
#[serial_test::serial(theme_system_signal)]
fn theme_from_path_distinct_paths_still_mint_two_signals() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path_a = temp.path().join("theme_a.toml");
        let path_b = temp.path().join("theme_b.toml");
        std::fs::write(&path_a, "[colors]\nbackground = \"#010203\"\n").expect("write a");
        std::fs::write(&path_b, "[colors]\nbackground = \"#040506\"\n").expect("write b");

        let len_before = pump_registry_len_for_test();

        let sig_a = theme_from_path(&path_a).expect("theme_from_path a");
        let sig_b = theme_from_path(&path_b).expect("theme_from_path b");

        assert_ne!(
            sig_a.id(),
            sig_b.id(),
            "distinct paths must mint distinct signals — the memo must key on \
             the path, never over-dedup across different files"
        );
        assert_eq!(
            pump_registry_len_for_test(),
            len_before + 2,
            "two distinct-path calls must register two pump entries"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W5-3 — watch_asset (via watched_image): repeat same-path call dedups to
//        ONE signal + ONE pump entry. RED at HEAD.
// ─────────────────────────────────────────────────────────────────────────

#[test]
#[serial_test::serial(theme_system_signal)]
fn watched_image_same_path_dedups_to_one_signal_and_one_pump() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("asset.png");
        std::fs::write(&path, sample_png_bytes(2, 2, [255, 0, 0, 255])).expect("init write");

        let len_before = pump_registry_len_for_test();

        let sig1 = watched_image(&path).expect("first watched_image");
        let sig2 = watched_image(&path).expect("second watched_image (same path)");

        assert_eq!(
            sig1.id(),
            sig2.id(),
            "a repeat watched_image(same_path) must return the EXISTING signal, \
             not mint a second immortal cell + second leaked debouncer"
        );
        assert_eq!(
            pump_registry_len_for_test(),
            len_before + 1,
            "two same-path watched_image calls must register exactly one pump entry"
        );
    });
}
