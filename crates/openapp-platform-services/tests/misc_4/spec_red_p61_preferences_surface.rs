//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 6.1 (App Primitives) B2 `Preferences` KV store surface
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase6.1 p61-07 (Preferences IO).**
//! This file lands on `main` UN-`#[ignore]`'d and STAYS RED until the execution
//! card wires the production `Preferences` service. RED is the entire mechanism
//! here — a falsifiable, executable acceptance gate that proves the
//! *designed-but-absent* preferences/KV surface genuinely does not exist yet.
//!
//! ## Gap (file:line — re-derived on this tree @ 142b10c5)
//! There is **no** KV/Preferences/Settings store among the seven v0.1 platform
//! services. `crates/openapp-platform-services/src/lib.rs` (re-derived: the
//! `pub mod` block at `src/lib.rs:202-210` declares
//! `filesystem/locale/menu/mime/notification/power/single_instance/tray/url` —
//! NO `pub mod preferences`). `crates/openapp-platform-services/src/preferences.rs`
//! **does not exist** (confirmed `ls crates/openapp-platform-services/src/`).
//! DECISIONS.md §D-B2 (lines 181-204) specifies the surface:
//!   - `pub struct Preferences` with `fn load(app_id: &str) -> Self` (now
//!     `-> Result<Self, PreferencesError>`, api-h3 lane E);
//!   - `fn get_str(&self, key: &str) -> Option<String>` / `fn set_str(&mut self, key: &str, val: &str)`;
//!   - `fn get_bytes(&self, key: &str) -> Option<Vec<u8>>` / `fn set_bytes(&mut self, key: &str, val: &[u8])`;
//!   - serialized to a file under `app_data_dir(app_id)` (DECISIONS.md §D-C3,
//!     the app-data-dir helper card p61-06) **WITHOUT serde** — a simple
//!     length-prefixed / escaped-line format, atomic-write via C3's `write_file`;
//!   - typed `get::<T>()` / `set::<T>()` are feature-gated behind an OPTIONAL
//!     `serde` feature that is NOT in the default build (DECISIONS.md §D-DEP).
//!
//! ## Why this is RED (not a band-aid-able compile/setup error)
//! This is a **SOURCE-PRESENCE** guard, the established house shape for a
//! greenfield API surface that has no type to assert against yet (direct
//! same-crate precedent: `tests/spec_red_p5ps_url_service_surface.rs`,
//! `tests/spec_red_p5i18n_locale_source_surface.rs`,
//! `tests/spec_red_p5ps_mime_surface.rs`). It uses only `std::fs` — it compiles
//! today with no new API named and no dev-dependency change. The *behavioral*
//! AP#15 observable for B2 (the `set_str`/`get_str` round-trip across a fresh
//! `load(app_id)`; the single-coalesced-flush write-count spy on
//! `persisted_signal`) requires the `Preferences` type to EXIST, so it cannot be
//! authored RED under planning-only constraints — the EXECUTION maker authors it
//! when the API lands (see card p61-07). This witness guards the SHAPE so the
//! signature can't drift from the frozen DECISIONS.md surface.
//!
//! Per the AP#15 RED-witness idiom (`feedback_ap15_red_witness_idiom`), each
//! assertion strips line/block comments before matching, so a signature that
//! appears only inside a doc-comment can NOT false-green the guard — only a real
//! `impl`/`fn`/`struct`-level item satisfies it. A missing target file is read as
//! the empty string (NOT `.expect()`-ed), so each assertion fails at its genuine
//! source-presence claim ("the spec'd symbol is absent"), never at a
//! file-not-found panic.
//!
//! ## Production mechanism it greens on (AP#18 revert-replay)
//! Card **p61-07** greens this by landing the real symbols:
//! - `src/preferences.rs`: `pub struct Preferences` + `load` / `get_str` /
//!   `set_str` / `get_bytes` / `set_bytes` (string/bytes KV first, serialized
//!   WITHOUT serde under `app_data_dir(app_id)`, atomic-write via the C3
//!   `write_file`), mirroring the module shape of `src/power.rs` / `src/url.rs`.
//! - `src/lib.rs`: `pub mod preferences;` + the `pub use preferences::Preferences;`
//!   crate-root re-export, mirroring `pub use power::{..}` (lib.rs:236) /
//!   `pub use crate::url::{..}` (lib.rs:288).
//! **Reverting that module / the lib.rs re-export re-REDs every assertion below**
//! (the substrings vanish with the symbols) — the AP#18 revert-replay property.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//! This witness is a committed, falsifiable acceptance gate on `main`. Do NOT
//! add `#[ignore]`, delete it, comment it out, or weaken/invert its assertions.
//! It is RED **by design** and flips GREEN ONLY when card p61-07 lands the real
//! production wiring. Its RED status is not a CI failure to "fix" by editing the
//! test (read `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are
//! the point").
//!
//! ## Registry
//! `docs/build/phase6.1-AppPrimitives/INDEX.md` (RED-test registry; area
//! B2-prefs, card p61-07). Binding decisions:
//! `docs/build/phase6.1-AppPrimitives/DECISIONS.md` §D-B2 (depends on §D-C3 + §D-B4).

use std::fs;

/// Read a crate-relative source file, returning the empty string if it does
/// not exist yet. A missing target file is itself the absence the gap asserts,
/// so we map it to `""` rather than `.expect()`-ing — keeping every failure at
/// the genuine source-presence assertion, never at a file-not-found setup panic.
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments from
/// source text so a spec'd signature that appears ONLY inside a doc-comment can
/// not false-green a source-presence guard.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The comment-stripped contents of `src/preferences.rs` (empty string if the
/// file does not exist yet — the greenfield case this witness is RED for).
fn preferences_src_code() -> String {
    strip_comments(&read_crate_src("src/preferences.rs"))
}

/// The comment-stripped contents of `src/lib.rs`.
fn lib_src_code() -> String {
    strip_comments(&read_crate_src("src/lib.rs"))
}

// SPEC-RED (a): `pub struct Preferences` is declared in src/preferences.rs.
//
// DECISIONS.md §D-B2 (line 185): `Preferences` (in `openapp-platform-services`).
// Today `src/preferences.rs` does not exist, so the (comment-stripped) substring
// is absent. Greens when card p61-07 lands the struct.
#[test]
fn preferences_struct_is_declared_per_decisions_db2() {
    let src = preferences_src_code();
    assert!(
        src.contains("pub struct Preferences"),
        "Phase 6.1 B2-prefs (DECISIONS.md §D-B2) requires a `pub struct Preferences` in \
         `crates/openapp-platform-services/src/preferences.rs`, mirroring the module shape of \
         `src/power.rs` / `src/url.rs`. `src/preferences.rs` does not exist / the struct is \
         absent today (checked comment-stripped). Land card p61-07."
    );
}

// SPEC-RED (b): `pub fn load(app_id: &str) -> Result<Self, PreferencesError>`.
//
// DECISIONS.md §D-B2 (line 185): `load(app_id)` loads the persisted KV file
// from under `app_data_dir(app_id)` (C3), or an empty store if absent. Amended
// by api-h3 lane E (policy P5, 2026-10-23): a store in a format version this
// build does not read is returned to the app as `PreferencesError`, never
// silently reset.
#[test]
fn preferences_load_takes_app_id_returns_self_or_the_typed_error() {
    let src = preferences_src_code();
    assert!(
        src.contains("pub fn load(app_id: &str) -> Result<Self, PreferencesError>")
            && src.contains("pub enum PreferencesError"),
        "Phase 6.1 B2-prefs (DECISIONS.md §D-B2, amended by api-h3 lane E) requires \
         `pub fn load(app_id: &str) -> Result<Self, PreferencesError>` on `Preferences` in \
         `src/preferences.rs` — it loads the persisted KV file from `app_data_dir(app_id)` \
         (§D-C3) or an empty store if absent, and returns a store it cannot read to the app. \
         Absent today (checked comment-stripped)."
    );
}

// SPEC-RED (c): `pub fn get_str(&self, key: &str) -> Option<String>`.
//
// DECISIONS.md §D-B2 (line 185-186): the STRING KV read half.
#[test]
fn preferences_get_str_returns_option_string_per_decisions_db2() {
    let src = preferences_src_code();
    assert!(
        src.contains("pub fn get_str(&self, key: &str) -> Option<String>"),
        "Phase 6.1 B2-prefs (DECISIONS.md §D-B2) requires \
         `pub fn get_str(&self, key: &str) -> Option<String>` on `Preferences` in \
         `src/preferences.rs` (the string KV read half). Absent today (checked comment-stripped). \
         Land card p61-07."
    );
}

// SPEC-RED (d): `pub fn set_str(&mut self, key: &str, val: &str)`.
//
// DECISIONS.md §D-B2 (line 185-186): the STRING KV write half. `&mut self`
// because a `set` mutates the in-memory map then atomic-flushes to disk.
#[test]
fn preferences_set_str_mutates_and_persists_per_decisions_db2() {
    let src = preferences_src_code();
    assert!(
        src.contains("pub fn set_str(&mut self, key: &str, val: &str)"),
        "Phase 6.1 B2-prefs (DECISIONS.md §D-B2) requires \
         `pub fn set_str(&mut self, key: &str, val: &str)` on `Preferences` in \
         `src/preferences.rs` (the string KV write half — mutates the in-memory map then \
         atomic-flushes via the §D-C3 `write_file`). Absent today (checked comment-stripped). \
         Land card p61-07."
    );
}

// SPEC-RED (e): `pub fn get_bytes(&self, key: &str) -> Option<Vec<u8>>`.
//
// DECISIONS.md §D-B2 (line 185-186): the BYTES KV read half.
#[test]
fn preferences_get_bytes_returns_option_vec_per_decisions_db2() {
    let src = preferences_src_code();
    assert!(
        src.contains("pub fn get_bytes(&self, key: &str) -> Option<Vec<u8>>"),
        "Phase 6.1 B2-prefs (DECISIONS.md §D-B2) requires \
         `pub fn get_bytes(&self, key: &str) -> Option<Vec<u8>>` on `Preferences` in \
         `src/preferences.rs` (the bytes KV read half — the serde-free encoding round-trips raw \
         bytes). Absent today (checked comment-stripped). Land card p61-07."
    );
}

// SPEC-RED (f): `pub fn set_bytes(&mut self, key: &str, val: &[u8])`.
//
// DECISIONS.md §D-B2 (line 185-186): the BYTES KV write half.
#[test]
fn preferences_set_bytes_mutates_and_persists_per_decisions_db2() {
    let src = preferences_src_code();
    assert!(
        src.contains("pub fn set_bytes(&mut self, key: &str, val: &[u8])"),
        "Phase 6.1 B2-prefs (DECISIONS.md §D-B2) requires \
         `pub fn set_bytes(&mut self, key: &str, val: &[u8])` on `Preferences` in \
         `src/preferences.rs` (the bytes KV write half). Absent today (checked comment-stripped). \
         Land card p61-07."
    );
}

// SPEC-RED (g): lib.rs declares `pub mod preferences` and re-exports `Preferences`.
//
// DECISIONS.md §D-B2 + the power/url crate-root re-export precedent (lib.rs:236 /
// :288). The crate root must surface `Preferences` via `pub use preferences::..`.
#[test]
fn lib_declares_and_reexports_preferences_per_crate_root_precedent() {
    let src = lib_src_code();
    let has_mod = src.contains("pub mod preferences");
    let reexports_struct = src.contains("Preferences");
    assert!(
        has_mod && reexports_struct,
        "Phase 6.1 B2-prefs (DECISIONS.md §D-B2 + the power/url crate-root re-export precedent at \
         lib.rs:236/288) requires `src/lib.rs` to `pub mod preferences;` and `pub use` the \
         `Preferences` struct at the crate root, mirroring `pub use power::{{..}}` / \
         `pub use crate::url::{{..}}`. Today: pub-mod-preferences={has_mod}, \
         names-Preferences={reexports_struct} (checked comment-stripped). Land card p61-07."
    );
}
