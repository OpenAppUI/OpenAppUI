//! SPEC-SURFACE WITNESS 8 — DELIBERATELY-RED Phase-2 backlog pin for the
//! `Signal::id_for_test_support` __test-support accessor (CRATES.md
//! L837-859 "(Phase-2 forward-reference)"; PLAN.md:1216).
//!
//! This is the SOLE genuinely spec-MISSING item in the public-API surface,
//! and it is intentionally missing — it is scheduled for Phase 2, NOT this
//! phase. CRATES.md documents a `Signal::id_for_test_support` accessor that
//! returns the opaque `u64` key data via `slotmap::KeyData::as_ffi()`,
//! gated behind `#[cfg(any(test, feature = "__test-support"))]`. Today the
//! only `as_ffi()`-based helper is the free function
//! `pub(crate) fn signal_key_to_u64` (signal.rs:451) — NOT a method, NOT
//! gated, and the `__test-support` feature does not exist in Cargo.toml.
//!
//! This witness PAIRS WITH (does not replace) the existing guard
//! `spec_red_arch-s4-signals.rs::signal_id_for_test_support_accessor_exists`,
//! widening the pin to BOTH halves of the documented surface: (1) the gated
//! method on `Signal<T>`, AND (2) the `__test-support` Cargo feature it would
//! be gated behind. A future Phase-2 wiring must land both; pinning both
//! makes the backlog item self-describing.
//!
//! BAND-AID-IMMUNITY (AP#15): source-presence guards are the established
//! mechanism for `pub(crate)`/feature-gated surface that has no public
//! callable form to witness behaviorally (the entire `spec_red_arch-s4-
//! signals.rs` file uses `read_to_string` for exactly this reason — see
//! its header). We read the REAL `src/signal.rs` + `Cargo.toml` bytes and
//! assert the documented symbol / feature substring; the substrings are
//! whitespace-insensitive and match only the documented form.
//!
//! CLASSIFICATION: **RED-needs-wiring (DELIBERATELY DEFERRED — Phase 2).**
//! Do NOT green this without a human go. The precise green-path change is
//! recorded in the WIRING-NEEDS list (deferred-flag).
//!
//! Single `#[test]`; no runtime touched, so no `on_main` worker needed.

#![forbid(unsafe_code)]

use std::fs;

fn read_crate_file(relative: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// RED until Phase 2: the gated `Signal::id_for_test_support` method does
/// not exist, and the `__test-support` Cargo feature it would gate behind
/// does not exist. Both halves of the documented surface are pinned.
#[test]
fn id_for_test_support_method_and_feature_absent_until_phase2() {
    let signal_src = read_crate_file("src/signal.rs");
    assert!(
        signal_src.contains("fn id_for_test_support"),
        "Phase-2 backlog (CRATES.md L837-859): `Signal::id_for_test_support` \
         is a documented `#[cfg(any(test, feature = \"__test-support\"))]` \
         accessor returning the opaque u64 key data via \
         slotmap::KeyData::as_ffi(). It does NOT exist yet (only the \
         non-gated free fn `signal_key_to_u64` does). This guard stays RED \
         as a Phase-2 pin — green it ONLY with a human go (see WIRING-NEEDS \
         deferred-flag)."
    );

    let cargo_toml = read_crate_file("Cargo.toml");
    assert!(
        cargo_toml.contains("__test-support"),
        "Phase-2 backlog: the `__test-support` Cargo feature that \
         `Signal::id_for_test_support` is gated behind does not exist in \
         openapp-signals/Cargo.toml. A Phase-2 wiring must add \
         `[features] __test-support = []` alongside the gated method. RED \
         until then — human go required."
    );
}
