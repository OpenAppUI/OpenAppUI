//! AIRTIGHT campaign — FIX-2 ERROR-PROPAGATION witnesses, part (b):
//! the [`openapp_layout::LayoutError`] `Display` + `Error` + `Debug`
//! behavioral oracle (worklist fix_item "LayoutError Display impl";
//! test 13 "LAYOUTERROR DISPLAY"; mutations 20, 21).
//!
//! `LayoutError`'s four variants are `pub` and constructible TODAY (no
//! production change is needed for THIS file to compile + run), but the
//! `Display` impl (`src/error.rs`) had ZERO coverage — mutating any arm
//! literal, dropping a `{msg}` / `{message}` interpolation, or
//! variant→variant swapping the match arms survived ALL 41+ existing
//! tests. This file is the exact-string oracle that kills that whole
//! mutant family, plus the trait-bound witness that makes
//! `impl Error for LayoutError {}` (error.rs) load-bearing.
//!
//! WITNESS DOCTRINE (AP#15 + AP#18): every assertion is on a REAL
//! observable — the EXACT `Display` string each variant produces, the
//! pairwise-distinct prefixes, the `{msg}` / `{message}` pass-through,
//! the `Debug` output, and the `std::error::Error` trait bound (proven by
//! a turbofish call into a generic `assert_err::<E: Error>()` helper, which
//! fails to compile — i.e. is load-bearing — if the `impl Error` line is
//! deleted). No bool / return-value proxies, no source greps.
//!
//! RED-AT-HEAD note: these assertions are GREEN at HEAD for the CURRENT
//! `Display` arm strings (the impl already exists). They are RED for any
//! *mutation* of those arms / the `Error` impl — which is the point: the
//! oracle pins the live behavior so the mutant family that currently
//! survives the suite is killed. (Part-(a)'s `try_compute` witnesses carry
//! the RED-at-HEAD-then-GREEN-after-fix obligation for the new API.)
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! export CARGO_TARGET_DIR=$WORKTREE
//! cargo test -p openapp-layout --test harden_layout_error_display
//! ```

#![forbid(unsafe_code)]

use openapp_layout::LayoutError;

/// Generic bound-prover: monomorphises ONLY if `E: std::error::Error`.
/// Calling `assert_err::<LayoutError>()` therefore COMPILES iff
/// `impl std::error::Error for LayoutError {}` (error.rs) exists — making
/// that impl line load-bearing (kills mutation 21: deleting the
/// `impl Error for LayoutError {}` line makes this test fail to compile).
fn assert_err<E: std::error::Error>() {}

// ─────────────────────────────────────────────────────────────────────
// (b1) EXACT Display string per variant — the four-arm oracle.
//      Kills mutation 20 (mutate any literal / drop the {msg}/{message}
//      interpolation / variant→variant arm swap): each arm produces a
//      distinct, exact string with the message interpolated verbatim.
// ─────────────────────────────────────────────────────────────────────

/// `LayoutError::Taffy(msg)` Displays as `"taffy layout failed: {msg}"`
/// with the wrapped message passed through verbatim.
#[test]
fn display_taffy_variant_exact() {
    let e = LayoutError::Taffy("cycle detected".to_string());
    assert_eq!(
        e.to_string(),
        "taffy layout failed: cycle detected",
        "LayoutError::Taffy Display must be the exact prefix + verbatim \
         pass-through of the wrapped message",
    );
}

/// `LayoutError::UnknownChild(msg)` Displays as
/// `"unknown child widget: {msg}"` with verbatim pass-through.
#[test]
fn display_unknown_child_variant_exact() {
    let e = LayoutError::UnknownChild("WidgetId(42)".to_string());
    assert_eq!(
        e.to_string(),
        "unknown child widget: WidgetId(42)",
        "LayoutError::UnknownChild Display must be the exact prefix + \
         verbatim message",
    );
}

/// `LayoutError::LayoutEngine { message }` Displays as
/// `"layout engine failed: {message}"` — note this arm interpolates the
/// `message` STRUCT FIELD (a distinct `{message}` interpolation that a
/// drop/rename mutation breaks independently of the tuple arms).
#[test]
fn display_layout_engine_variant_exact() {
    let e = LayoutError::LayoutEngine {
        message: "invariant broken".to_string(),
    };
    assert_eq!(
        e.to_string(),
        "layout engine failed: invariant broken",
        "LayoutError::LayoutEngine Display must be the exact prefix + the \
         verbatim `message` struct field",
    );
}

/// `LayoutError::ConstraintViolation(msg)` Displays as
/// `"layout constraint violated: {msg}"` with verbatim pass-through.
#[test]
fn display_constraint_violation_variant_exact() {
    let e = LayoutError::ConstraintViolation("size 500 exceeds max 200".to_string());
    assert_eq!(
        e.to_string(),
        "layout constraint violated: size 500 exceeds max 200",
        "LayoutError::ConstraintViolation Display must be the exact prefix \
         + verbatim message",
    );
}

// ─────────────────────────────────────────────────────────────────────
// (b2) PAIRWISE-DISTINCT prefixes — a variant→variant arm SWAP (e.g. the
//      Taffy arm emits the ConstraintViolation string) would make two
//      variants Display identically for the same payload. With the SAME
//      payload string in every variant, all four Displays must differ.
// ─────────────────────────────────────────────────────────────────────

/// All four variants carrying the SAME message string still produce four
/// PAIRWISE-DISTINCT `Display` outputs — so no two arms share a prefix and
/// a variant→variant arm swap (mutation 20) is detected.
#[test]
fn display_prefixes_pairwise_distinct() {
    let payload = "X".to_string();
    let displays = [
        LayoutError::Taffy(payload.clone()).to_string(),
        LayoutError::UnknownChild(payload.clone()).to_string(),
        LayoutError::LayoutEngine {
            message: payload.clone(),
        }
        .to_string(),
        LayoutError::ConstraintViolation(payload.clone()).to_string(),
    ];
    for i in 0..displays.len() {
        for j in (i + 1)..displays.len() {
            assert_ne!(
                displays[i], displays[j],
                "LayoutError variants {i} and {j} produced identical Display \
                 output {:?} for the same payload — the per-variant prefixes \
                 must be pairwise-distinct (an arm swap collapses two arms)",
                displays[i],
            );
        }
    }
    // And each contains its own message verbatim (interpolation present).
    for d in &displays {
        assert!(
            d.ends_with(&payload),
            "every variant's Display must end with the verbatim message \
             {payload:?}; got {d:?} (a dropped {{msg}}/{{message}} \
             interpolation breaks this)",
        );
    }
}

// ─────────────────────────────────────────────────────────────────────
// (b3) {msg} / {message} PASS-THROUGH with a non-trivial payload — pins
//      that the interpolation is the WHOLE message (not a truncation /
//      hardcoded literal).
// ─────────────────────────────────────────────────────────────────────

/// A message containing punctuation + the colon the prefix uses is passed
/// through verbatim (the impl interpolates the field, not a literal).
#[test]
fn display_message_passed_through_verbatim() {
    let msg = "node 7: expected 1 child, found 0 (gap=4.5)";
    let e = LayoutError::ConstraintViolation(msg.to_string());
    let s = e.to_string();
    assert!(
        s.contains(msg),
        "the wrapped message must appear verbatim in the Display output; \
         msg={msg:?} display={s:?}",
    );
    assert_eq!(
        s,
        format!("layout constraint violated: {msg}"),
        "the Display is exactly the prefix followed by the verbatim message",
    );
}

// ─────────────────────────────────────────────────────────────────────
// (b4) TRAIT BOUNDS — std::error::Error (load-bearing via the generic
//      bound prover) + Debug.
// ─────────────────────────────────────────────────────────────────────

/// `LayoutError` implements `std::error::Error`. The generic
/// `assert_err::<E: Error>()` monomorphises ONLY for an `Error` type, so
/// this line fails to COMPILE if `impl Error for LayoutError {}` is removed
/// (mutation 21) — making the impl load-bearing.
#[test]
fn layout_error_implements_std_error() {
    assert_err::<LayoutError>();
}

/// `LayoutError` implements `Debug` and the Debug output names the variant
/// (distinct from the human-readable `Display`). Pins that the
/// `#[derive(Debug)]` is present and that Debug != Display (so a future
/// hand-rolled Debug that merely forwards to Display is caught).
#[test]
fn layout_error_debug_names_variant_and_differs_from_display() {
    let e = LayoutError::Taffy("boom".to_string());
    let dbg = format!("{e:?}");
    assert!(
        dbg.contains("Taffy"),
        "Debug output must name the `Taffy` variant, got {dbg:?}",
    );
    assert!(
        dbg.contains("boom"),
        "Debug output must include the wrapped payload, got {dbg:?}",
    );
    assert_ne!(
        dbg,
        e.to_string(),
        "Debug ({dbg:?}) must differ from the human-readable Display \
         (\"taffy layout failed: boom\")",
    );
}
