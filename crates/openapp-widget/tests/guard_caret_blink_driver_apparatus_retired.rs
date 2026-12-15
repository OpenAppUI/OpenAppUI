//! **Clean caret/editing redesign (C8) — source-presence GUARD: the Gen-1
//! `CaretBlinkDriver` apparatus is GONE crate-wide.**
//!
//! ## What this pins (the −2 hook delta + 3-generation collapse)
//!
//! The caret-redesign campaign collapses three thrashed blink generations into
//! ONE focus-gated 500 ms `interval()` the runtime arms on focus-gain
//! (`Runtime::arm_blink_timer` → `Runtime::on_blink_tick`, drained through
//! `advance_intervals_at`). Gen-1 was the `CaretBlinkDriver` `AnimationTickable`
//! that `openapp_text::Caret::new` installed via
//! `__install_caret_blink_for_current_scope` — an `openapp-text → openapp-widget`
//! (Layer-4 → Layer-6) coupling AND a `__`-prefixed hook. C8 RETIRES the whole
//! Gen-1 apparatus:
//!
//! - `CaretBlinkDriver` / `CaretBlinkDriverInner` / `CaretBlinkTickable`,
//! - `install_caret_blink_driver`,
//! - `__install_caret_blink_for_current_scope` (a `__` hook — further −1),
//! - `tick_caret_blink_for_test` / `caret_blink_driver_for_test`,
//! - the `Caret::blink_driver` field + getter (the Layer-4→Layer-6 coupling).
//!
//! After C8 NONE of these symbol names may appear in ANY crate's production
//! source. Their behavioral coverage now lives in the focus-gated witnesses
//! (`behav_caret_blink_2hz_when_focused.rs`,
//! `behav_caret_blink_registers_through_production_insert_dyn.rs`,
//! `seam_p3_7_e1_caret_blink_pause_axes.rs`,
//! `tests/seam_wall_clock_blink_driver_pin.rs`).
//!
//! ## Why this is a SOURCE-presence guard (and band-aid-immune)
//!
//! The symbols are the literal Gen-1 type / fn names. A guard that scans the
//! real `crates/*/src` tree (not a mock, not a re-declared stub) cannot be
//! greened by anything except actually removing every occurrence —
//! re-introducing any of them (a regression that resurrects the perpetual-60 Hz
//! `AnimationTickable` blink, the W1/W2 bug) re-REDs it. It is the AP#15
//! source-presence idiom in its deletion form, mirroring
//! `guard_caret_visible_signal_hook_deleted.rs` (the C2 hook-deletion guard).
//!
//! ## RED-first (the right reason)
//!
//! Authored BEFORE the retirement: at that point `animation.rs` (the apparatus
//! block + re-exports), `caret.rs` (field + install + getter), and the doc
//! references in `runtime.rs` / `timer.rs` / `app.rs` / `text_field.rs` each name
//! at least one of these symbols, so the count is > 0 and the assert is RED. It
//! greens ONLY when the retirement is complete.
//!
//! ## DO NOT WEAKEN
//!
//! Do not narrow the scan to a single file, do not `#[ignore]`, do not exclude
//! comments/doc-prose. The campaign retires the *names* entirely, including their
//! rustdoc references — a lingering doc mention is a stale-doc regression worth
//! catching (and risks a copy-paste resurrection of the type). The scan covers
//! EVERY `crates/*/src/**/*.rs` so a re-introduction in any crate is caught.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

/// The retired Gen-1 caret-blink apparatus symbol names. Each is a literal type
/// or free-fn identifier that uniquely belongs to the deleted apparatus.
const RETIRED_SYMBOLS: &[&str] = &[
    "CaretBlinkDriver",
    "CaretBlinkDriverInner",
    "CaretBlinkTickable",
    "install_caret_blink_driver",
    "__install_caret_blink_for_current_scope",
    "tick_caret_blink_for_test",
    "caret_blink_driver_for_test",
    // The `Caret::blink_driver` accessor + field (the Layer-4 → Layer-6 coupling
    // that named `openapp_widget::CaretBlinkDriver` from `openapp-text`).
    "blink_driver",
];

/// Walk up from `CARGO_MANIFEST_DIR` to the `[workspace]` root (the idiom the
/// sibling source-scanning witnesses use).
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Recursively collect every `.rs` file under `dir`.
fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn gen1_caret_blink_driver_apparatus_is_absent_from_all_crate_src() {
    let root = workspace_root();
    let crates_dir = root.join("crates");
    assert!(
        crates_dir.is_dir(),
        "expected a `crates/` directory under the workspace root {}",
        root.display()
    );

    // Every `<crate>/src/**/*.rs` across the whole workspace.
    let mut src_files = Vec::new();
    for entry in std::fs::read_dir(&crates_dir)
        .expect("read crates/ dir")
        .flatten()
    {
        let src = entry.path().join("src");
        if src.is_dir() {
            collect_rs_files(&src, &mut src_files);
        }
    }
    assert!(
        !src_files.is_empty(),
        "no crate src files found under {} — the scan would be vacuously green",
        crates_dir.display()
    );

    // EXCLUDE this guard's own file: it necessarily names the symbols (in the
    // const + prose) to assert their ABSENCE elsewhere. The guard lives in
    // `tests/`, not `src/`, so it is already outside the scanned tree — but
    // make the exclusion explicit so a future relocation cannot self-trip.
    let this_file = Path::new(file!()).file_name().and_then(|n| n.to_str());

    let mut offenders: Vec<String> = Vec::new();
    for path in &src_files {
        if path.file_name().and_then(|n| n.to_str()) == this_file {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let mut hits: Vec<String> = Vec::new();
        for sym in RETIRED_SYMBOLS {
            let count = text.matches(sym).count();
            if count > 0 {
                hits.push(format!("{sym}×{count}"));
            }
        }
        if !hits.is_empty() {
            let rel = path.strip_prefix(&root).unwrap_or(path);
            offenders.push(format!("{} [{}]", rel.display(), hits.join(", ")));
        }
    }

    assert!(
        offenders.is_empty(),
        "the retired Gen-1 `CaretBlinkDriver` apparatus still appears in \
         production source — C8 must DELETE every occurrence (the apparatus block \
         in animation.rs, the re-exports in lib.rs, the field/install/getter in \
         caret.rs, and every doc reference in runtime.rs / timer.rs / app.rs / \
         text_field.rs). The blink is now a focus-gated `interval()`; resurrecting \
         any of these names risks the perpetual-60Hz `AnimationTickable` wake \
         (the W1/W2 bug). Net hook delta is only −2 when this is empty.\n\
         Offenders:\n  {}",
        offenders.join("\n  ")
    );
}
