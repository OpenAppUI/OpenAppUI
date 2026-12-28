//! LANDED regression guard (formerly INTENTIONAL RED) — source-presence witness
//! for the Phase 5.6 reactive WINDOW-size public API of `openapp-platform`.
//!
//! **Status: GREEN.** RS-3 (as amended by C-9 / A3) has LANDED both pieces this
//! file pins, so the two assertions below now PASS. The historical `spec_red_`
//! filename is retained for stability; it is no longer a pending RED. (Audit
//! 2026-09-02 A6-06: the dossier previously read "INTENTIONAL RED … EXPECTED TO
//! FAIL until RS-3", which lied to the next reader once RS-3 shipped.)
//!
//! ## What this pins
//!
//! Phase 5.6 ("Reactive Window / Container Size + Breakpoints") surfaces the
//! per-window viewport `Size` — already logical pixels by the time it reaches
//! the runtime (platform `phys.to_logical(scale)` boundary at
//! `openapp-platform/src/app.rs:936` → `draw(logical_size)` at `:1003`) — as an
//! app-facing reactive handle. The cross-crate accessor surface (card **RS-3**)
//! is the exact analogue of the shipped IME bridge:
//!
//!   * the accessor `WindowHandle::window_size(&self) -> WindowSizeHandle` on the
//!     LIVE handle in `crates/openapp-platform/src/window.rs`, sibling to the
//!     existing `ime_state` accessor. (C-9 renamed the former
//!     `window_size_signal` — a misnomer once it stopped returning a bare
//!     `Signal` — to `window_size`, returning the `Clone`-not-`Copy`
//!     `WindowSizeHandle` wrapper so no bare `Signal<Size>` escapes.) AND
//!   * the platform module `crates/openapp-platform/src/window_size_registry.rs`
//!     mirroring `crates/openapp-platform/src/ime_registry.rs` — a per-window
//!     `Signal<Size>` registry the runtime writes (`register_window` /
//!     `write_size` / `unregister_window`) and the accessor reads back, with a
//!     public `window_size_for(WindowId) -> Signal<Size>` counterpart for
//!     callers that do not hold a `WindowHandle` (mirror `ime_state_for`).
//!
//! Both exist today. This witness asserts the contract via source-presence
//! (AP#15 idiom) so it COMPILES and stands as a regression guard — never as a
//! build error (a missing method/module is a compile error, not a test failure,
//! so a behavioral call could not be the guard for this surface).
//!
//! ## AP#15 source-presence idiom (precedent: `tests/spec_red_scale_factor_plumbing.rs`)
//!
//! A direct behavioral call to a would-be-absent API is a *build* error, not a
//! *test* failure, so it cannot be a runnable regression guard. Instead, like
//! the scale-factor witness, this file reads the production source at RUNTIME
//! (via `std::fs`, NOT `include_str!` — a renamed/moved file must fail loudly at
//! the read, not silently bake a stale snapshot into the binary), strips comment
//! lines so the required code cannot be satisfied by a COMMENT (band-aid
//! immune), and asserts the real declarations are present.
//!
//! ## AP#18 (revert-replay) note
//!
//! Reverting RS-3's accessor (removing `fn window_size` from `impl
//! WindowHandle`) OR deleting/renaming `window_size_registry.rs` (or any of its
//! four functions) turns this witness RED again — that is the mutation this file
//! pins. The assertions key on the real `impl WindowHandle` slice and the real
//! module file, not a proxy, so the revert cannot be masked.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//!
//! This witness is un-`#[ignore]`'d and now GREEN. It is the source-presence
//! regression guard for RS-3's public surface. Do NOT delete it and do NOT
//! `#[ignore]` it — it stands as the guard against that surface regressing. Per
//! house convention the file is dependency-free (std-only) and ungated so it
//! always runs.
//!
//! ## Registry pointer
//!
//! Plan home: `docs/build/phase5.6/INDEX.md` (Phase 5.6 — RS-3 owns the
//! accessor + the `window_size_registry.rs` module; RS-5 authored/greened this
//! witness). Citations §8 anchor the accessor sibling, the IME-bridge clone
//! source (`ime_registry.rs`), and the units boundary (`app.rs:936`/`:1003`).

use std::fs;
use std::path::{Path, PathBuf};

/// Resolve a path under this crate's `src/` directory.
fn src_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel)
}

/// Read a file under this crate's `src/` directory. Panics with a re-anchoring
/// hint if the file moved.
fn src_file(rel: &str) -> String {
    let path = src_path(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Drop every line whose first non-whitespace token starts a line comment
/// (`//`, `///`, `//!`). This makes the structural assertions band-aid immune:
/// writing the required code in a COMMENT cannot green these tests — only real
/// code can.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Slice `src` from the first occurrence of `start_marker` up to (not
/// including) the next occurrence of `end_marker`; to end-of-input if the end
/// marker never appears. Panics with a re-anchoring hint if the start marker is
/// gone.
fn slice_between<'a>(src: &'a str, file: &str, start_marker: &str, end_marker: &str) -> &'a str {
    let start = src.find(start_marker).unwrap_or_else(|| {
        panic!(
            "structural anchor {start_marker:?} not found in src/{file} — the \
             region this Phase 5.6 source-presence witness pins was renamed or \
             moved. Re-anchor the witness to the new shape; do NOT delete it."
        )
    });
    let rest = &src[start..];
    match rest.find(end_marker) {
        Some(end) => &rest[..end],
        None => rest,
    }
}

/// Slice the `impl WindowHandle { ... }` block of `window.rs`, comments
/// stripped. Same anchors the scale-factor witness uses (the block opens at
/// `window.rs:472` and ends just before the multi-window-dispatcher region at
/// `window.rs:897`).
fn window_handle_impl_block(window_rs: &str) -> String {
    strip_comment_lines(slice_between(
        window_rs,
        "window.rs",
        "impl WindowHandle {",
        // The block ends just before the multi-window-dispatcher region.
        "// Multi-window dispatcher (Phase 1",
    ))
}

// ─────────────────────────────────────────────────────────────────────────
// RS-3 (accessor) — the LIVE WindowHandle exposes window_size()
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(RS-3, source-structural) — UPDATED by C-9 (AMENDMENTS A3): the LIVE
// user-facing `WindowHandle` (window.rs:472+) must expose
// `pub fn window_size(&self) -> WindowSizeHandle`, sibling to the existing
// `ime_state` accessor. C-9 renamed the former `window_size_signal` (a misnomer
// once it stopped returning a bare `Signal`) to `window_size` and changed the
// return type to the `Clone`-not-`Copy` `WindowSizeHandle` (no bare `Signal<Size>`
// escape). It forwards into `window_size_registry` (mirror `ime_state`). A direct
// behavioral call cannot be a RED test (a missing method is a build error, not a
// failure), so this is source-structural: slice the `impl WindowHandle` block,
// strip comments, require a `fn window_size(`.
#[test]
fn window_handle_exposes_window_size_signal() {
    let window_rs = src_file("window.rs");
    let block = window_handle_impl_block(&window_rs);
    assert!(
        block.contains("fn window_size("),
        "CONTRACT (Phase 5.6 / RS-3, as amended by C-9 / A3): the LIVE \
         `WindowHandle` must expose `pub fn window_size(&self) -> \
         WindowSizeHandle`, sibling to the existing `ime_state` accessor, \
         forwarding into `window_size_registry` (`window_size_for(self.id)`). \
         C-9 renamed `window_size_signal` -> `window_size` and returns the \
         reclaimable `WindowSizeHandle` wrapper (no bare `Signal<Size>` escape). \
         The handle carries the per-window viewport in LOGICAL pixels (the \
         platform `to_logical` boundary at app.rs:936 → draw(logical_size) at \
         :1003 has already converted; no scale-factor math). The accessor must \
         live on the LIVE handle (window.rs:472+), not only any dead/never- \
         constructed wrapper. (Comment lines are stripped before this check; \
         only a real `fn window_size(` in the `impl WindowHandle` block \
         satisfies it — a comment cannot green it.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// RS-3 (registry) — window_size_registry.rs mirrors ime_registry.rs
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(RS-3, source-structural): a new platform module
// `src/window_size_registry.rs` must exist, mirroring `src/ime_registry.rs` —
// a per-window `Signal<Size>` registry the runtime writes and the
// `WindowHandle::window_size()` accessor reads back. It must expose the
// IME-bridge function shape, keyed by `Size` instead of `ImeState`:
//
//   * `register_window(WindowId, Signal<Size>)` — the runtime registers each
//     window's size signal (mirror `ime_registry::register_window`);
//   * `write_size(WindowId, Size)`              — the runtime publishes the
//     latest size (mirror `write_state`);
//   * `unregister_window(WindowId)`             — the runtime removes the entry
//     on drop (mirror `unregister_window`);
//   * `window_size_for(WindowId) -> Signal<Size>` — the public counterpart for
//     callers without a `WindowHandle` (mirror `ime_state_for`), and the source
//     the accessor reads back through.
//
// The module file does NOT exist today, so `src_file("window_size_registry.rs")`
// would panic at the read with the re-anchoring hint — to keep this a CLEAN
// source-presence FAILURE (not a panic-in-helper) the test checks existence
// first, then reads + asserts the four functions on the comment-stripped source.
#[test]
fn window_size_registry_module_mirrors_ime_registry() {
    let path = src_path("window_size_registry.rs");

    assert!(
        path.exists(),
        "REGRESSION (Phase 5.6 / RS-3): `crates/openapp-platform/src/\
         window_size_registry.rs` is gone from {} — RS-3 landed it (mirroring \
         `src/ime_registry.rs`: a per-window `Signal<Size>` registry the runtime \
         writes via `register_window` / `write_size` / `unregister_window`, that \
         `WindowHandle::window_size()` reads back through `window_size_for`). \
         Restore the module with its four functions; do NOT delete this guard.",
        path.display()
    );

    // File exists (RS-3 has landed it) — assert the four IME-bridge-shaped
    // functions are present in real (comment-stripped) code.
    let registry = strip_comment_lines(&src_file("window_size_registry.rs"));

    for needle in [
        "fn register_window",
        "fn write_size",
        "fn unregister_window",
        "fn window_size_for",
    ] {
        assert!(
            registry.contains(needle),
            "CONTRACT (Phase 5.6 / RS-3): `src/window_size_registry.rs` must \
             expose `{needle}(...)`, mirroring the `ime_registry.rs` shape \
             (`register_window` / `write_size` / `unregister_window` / \
             `window_size_for`), keyed on `Signal<Size>` instead of \
             `Signal<ImeState>`. The runtime registers each window's size \
             signal, publishes the latest LOGICAL-pixel viewport via \
             `write_size`, and the `WindowHandle::window_size()` accessor \
             reads it back through `window_size_for`. (Comment lines are \
             stripped before this check; only a real `{needle}` in the module \
             satisfies it.)"
        );
    }
}
