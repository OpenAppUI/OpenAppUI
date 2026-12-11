//! BEHAVIORAL acceptance — Phase 6.1 App Primitives, work-area B2-prefs (card
//! p61-07): the first-party `Preferences` KV store.
//!
//! This is the band-aid-immune downstream observable the source-presence guard
//! (`spec_red_p61_preferences_surface.rs`) cannot prove on its own: real on-DISK
//! STATE crossing a genuine serialize → disk → deserialize boundary, NOT a
//! return-value / trace proxy.
//!
//! Each test drives the REAL production path — `Preferences::load` / `set_str` /
//! `set_bytes` / `get_str` / `get_bytes` + the C3 `write_file` atomic flush — under
//! a UNIQUE `app_id` rooted at the real `~/Library/Application Support/<app_id>/`
//! (the production [`app_data_dir`] path), and cleans the directory up afterwards.
//! No mock substitution of the disk path: the assertion genuinely crosses disk.
//!
//! 1. **String round-trip across a FRESH load.** `set_str("unit", "C")` on one
//!    instance; a BRAND-NEW `Preferences::load(app_id)` (a separate instance that
//!    re-reads the file from disk) returns `Some("C")`. The proof is that the value
//!    survived a *new load* — it went to disk — not that `set` returned it.
//! 2. **Bytes round-trip incl. non-UTF-8.** `set_bytes("blob", &[0xFF,0x00,0xFE])`;
//!    a fresh `load(app_id).get_bytes("blob")` equals the exact bytes (the
//!    length-prefixed encoding round-trips raw bytes a string format would
//!    corrupt); `get_str("blob")` is `None` for that invalid-UTF-8 value (graceful
//!    decode, no panic).
//! 3. **Atomicity.** After a successful `set`, NO `*.tmp.*` orphan sibling remains
//!    in the app dir (the temp was consumed by the rename) and the destination
//!    always holds a fully-valid record stream (a fresh load decodes it cleanly).
//!
//! # AP#18 revert-replay (verified by the exec maker with a scratch revert)
//!
//! In `Preferences::flush()`, replace the C3 `write_file_std` call with a no-op
//! (drop the disk flush) → test (1)
//! [`set_str_then_fresh_load_returns_value_from_disk`] FAILS: the value does not
//! survive a new load (the byte map is never persisted). Restoring the flush
//! re-greens it. This proves the test pins genuine on-disk persistence, not the
//! in-memory return value. (Verified live: the no-op revert RED-ed observable (1)
//! with `assert get_str == Some("C")` left `None`; restore re-greened.)
//!
//! # Registry
//!
//! `docs/build/phase6.1-AppPrimitives/INDEX.md` (behavioral-witness table, card
//! p61-07). Binding decisions: `DECISIONS.md` §D-B2 (depends on §D-C3 + §D-B4).

#![forbid(unsafe_code)]

// Every test in this file drives the REAL `app_data_dir` path: the hosts with an
// app-dir arm (macOS, Windows and Linux).
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
use openapp_platform_services::{app_data_dir, Preferences, PreferencesError};

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
use std::path::PathBuf;

/// A hermetic, per-test `app_id` rooted at the REAL `app_data_dir` path, cleaned up
/// on `Drop`. Keyed by the process id + a test-name suffix so concurrent tests in
/// the same process do not collide. Used on macOS, Windows and Linux.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
struct AppIdScratch {
    app_id: String,
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
impl AppIdScratch {
    fn new(test_name: &str) -> Self {
        Self {
            app_id: format!("openapp.p61-07.behav.{}.{}", std::process::id(), test_name),
        }
    }

    fn app_id(&self) -> &str {
        &self.app_id
    }

    /// The on-disk app directory (created by `app_data_dir`).
    fn dir(&self) -> PathBuf {
        app_data_dir(&self.app_id).expect("app_data_dir should succeed with $HOME set")
    }
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
impl Drop for AppIdScratch {
    fn drop(&mut self) {
        if let Ok(dir) = app_data_dir(&self.app_id) {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// Observable 1: a string set on one `Preferences` survives a BRAND-NEW
/// `Preferences::load(app_id)` (the band-aid-immune anchor — the value travelled to
/// disk and back, NOT a return-value proxy).
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn set_str_then_fresh_load_returns_value_from_disk() {
    let scratch = AppIdScratch::new("strroundtrip");

    {
        let mut p =
            Preferences::load(scratch.app_id()).expect("a current-format preferences store");
        p.set_str("unit", "C");
        // `p` is dropped here — the only state crossing to the next block is on disk.
    }

    // A SEPARATE instance reading the file fresh from disk.
    let reloaded = Preferences::load(scratch.app_id()).expect("a current-format preferences store");
    assert_eq!(
        reloaded.get_str("unit"),
        Some("C".to_string()),
        "set_str must persist to disk under app_data_dir(app_id) so a FRESH \
         Preferences::load reads it back — not just return it in-memory"
    );

    // A key that was never set returns None (no spurious phantom values).
    assert_eq!(
        reloaded.get_str("missing"),
        None,
        "an unset key must read back as None after a fresh load"
    );
}

/// Observable 2: raw (non-UTF-8) bytes round-trip across a fresh load; the
/// length-prefixed encoding preserves bytes a string format would corrupt, and
/// `get_str` on an invalid-UTF-8 value degrades to `None` (no panic).
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn set_bytes_then_fresh_load_round_trips_non_utf8_and_get_str_is_none() {
    let scratch = AppIdScratch::new("bytesroundtrip");

    let blob: &[u8] = &[0xFF, 0x00, 0xFE, b'\n', 0x80];

    {
        let mut p =
            Preferences::load(scratch.app_id()).expect("a current-format preferences store");
        p.set_bytes("blob", blob);
    }

    let reloaded = Preferences::load(scratch.app_id()).expect("a current-format preferences store");

    // BAND-AID-IMMUNE: the exact raw bytes survive disk → fresh load.
    assert_eq!(
        reloaded.get_bytes("blob"),
        Some(blob.to_vec()),
        "set_bytes must round-trip the EXACT raw byte sequence (incl. non-UTF-8 / \
         embedded NUL / newline) across a fresh load — the length-prefixed encoding \
         is content-agnostic"
    );

    // Graceful UTF-8 decode: an invalid-UTF-8 value read as a string is None, not a
    // panic.
    assert_eq!(
        reloaded.get_str("blob"),
        None,
        "get_str on a non-UTF-8 value must degrade to None (graceful decode, no panic)"
    );
}

/// Observable 3: after a successful `set`, the app dir holds the destination prefs
/// file and NO orphan `*.tmp.*` sibling (the atomic temp was consumed by the
/// rename), and the destination decodes cleanly on a fresh load (a fully-valid
/// record stream — never a truncated/partial file).
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn set_leaves_no_temp_orphan_and_dest_is_a_valid_record_stream() {
    let scratch = AppIdScratch::new("atomic");

    {
        let mut p =
            Preferences::load(scratch.app_id()).expect("a current-format preferences store");
        p.set_str("a", "1");
        p.set_str("b", "2");
    }

    let dir = scratch.dir();
    let entries: Vec<String> = std::fs::read_dir(&dir)
        .expect("read app dir")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();

    // No orphan temp file remains after successful atomic writes.
    assert!(
        !entries.iter().any(|n| n.contains(".tmp.")),
        "after a successful Preferences flush no orphan `*.tmp.*` sibling may remain \
         (the atomic temp must be consumed by the rename); saw {entries:?}"
    );

    // Exactly one persisted file (the destination record stream).
    assert_eq!(
        entries.len(),
        1,
        "the app dir must contain exactly the destination prefs file after flush \
         (no orphan temp); saw {entries:?}"
    );

    // The destination is a fully-valid record stream: a fresh load decodes BOTH
    // values cleanly (never a truncated/partial file at dest).
    let reloaded = Preferences::load(scratch.app_id()).expect("a current-format preferences store");
    assert_eq!(reloaded.get_str("a"), Some("1".to_string()));
    assert_eq!(
        reloaded.get_str("b"),
        Some("2".to_string()),
        "the destination must always hold a fully-valid record stream — a fresh load \
         decodes every persisted value"
    );
}

/// The record stream of a store written by a NEWER build: the right magic, a
/// format-version byte this build does not know, and one record.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
fn newer_format_file(version: u8) -> Vec<u8> {
    let mut bytes = b"OAKV".to_vec();
    bytes.push(version);
    for part in [&b"theme"[..], &b"dark"[..]] {
        bytes.extend_from_slice(&(part.len() as u32).to_le_bytes());
        bytes.extend_from_slice(part);
    }
    bytes
}

/// api-h3 lane E (policy P5): a store whose format-version byte this build
/// does not know is NOT silently reset. `load` hands the app the typed
/// `PreferencesError::UnknownVersion`, the newer file stays on disk byte for
/// byte, and only the app's own `Preferences::reset` starts over.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn an_unknown_format_version_is_returned_to_the_app_not_silently_reset() {
    let scratch = AppIdScratch::new("unknown-version");
    let file = scratch.dir().join("preferences.kv");
    let newer = newer_format_file(9);
    std::fs::write(&file, &newer).expect("seed a newer-format store");

    let err = Preferences::load(scratch.app_id()).err();
    assert_eq!(
        err,
        Some(PreferencesError::UnknownVersion {
            found: 9,
            supported: 1
        }),
        "an unknown format version must reach the app as a typed error, never decode to an \
         empty store that the next write flushes over the newer file"
    );
    assert!(
        err.is_some_and(|e| e.to_string().contains("version 9")),
        "the message names the found version"
    );
    assert_eq!(
        std::fs::read(&file).expect("the store is still on disk"),
        newer,
        "load leaves the newer file untouched"
    );

    // The app decides to start over: reset writes an empty current-format store.
    let mut prefs = Preferences::reset(scratch.app_id());
    assert_eq!(prefs.get_str("theme"), None);
    prefs.set_str("locale", "de");
    let reloaded =
        Preferences::load(scratch.app_id()).expect("a reset store is in the current format");
    assert_eq!(reloaded.get_str("locale"), Some("de".to_string()));
    assert_eq!(
        reloaded.get_str("theme"),
        None,
        "reset dropped the newer store's records"
    );
}

#[test]
fn independently_loaded_handles_merge_keys_instead_of_overwriting_snapshots() {
    let scratch = AppIdScratch::new("independent-handles");
    let mut held = Preferences::load(scratch.app_id()).unwrap();
    let mut signal_store = Preferences::load(scratch.app_id()).unwrap();
    signal_store.set_str("signal", "kept");
    held.set_str("application", "also kept");
    signal_store.set_bytes("binary", &[0, 255]);
    let persisted = Preferences::load(scratch.app_id()).unwrap();
    assert_eq!(persisted.get_str("signal").as_deref(), Some("kept"));
    assert_eq!(
        persisted.get_str("application").as_deref(),
        Some("also kept")
    );
    assert_eq!(persisted.get_bytes("binary"), Some(vec![0, 255]));
}
