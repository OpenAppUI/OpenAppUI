//! HARD-RED architecture-conformance guards for ARCH §7.1 (Paint core).
//!
//! Each test pins a DOCUMENTED constraint from `docs/ARCHITECTURE.md` §7.1
//! about the v0.1 default `SkiaPainter` raster backend. The tests are written
//! to COMPILE today and FAIL today, and to turn GREEN only once the backend is
//! brought into line with the documented specification.
//!
//! These are SOURCE-MEASUREMENT guards: they read the owning source file via
//! `CARGO_MANIFEST_DIR` (so no nonexistent symbol is referenced and the crate
//! test build is never broken) and assert the documented size/identity
//! constraints. The mechanism is chosen because the relevant ARCH claim is a
//! quantitative module-size *constraint*, not a per-call API behavior.

use std::fs;
use std::path::PathBuf;

/// Absolute path to the `SkiaPainter` backend source file (the subject of
/// ARCH §7.1's "~500 LOC" constraint).
fn painter_src_path() -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("src/skia/painter.rs");
    p
}

fn painter_src() -> String {
    let path = painter_src_path();
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

// SPEC-RED: module-doc "~500 LOC" claim must match the file — ARCH §7.1 L2107
//
// The module doc of `src/skia/painter.rs` (L9) literally states "It is ~500
// LOC", echoing ARCH §7.1. That self-description is a documented invariant of
// the file; it is FALSE today because the file is ~1805 lines. This guard binds
// the in-source claim to reality: if the file still claims "~500 LOC" it must
// actually be close to 500 LOC. It FAILS today (claim present, but 1805 lines)
// and GREENS either when the file is shrunk to ~500 LOC or when the stale claim
// is corrected to match the real size.
#[test]
fn skia_painter_module_doc_500_loc_claim_matches_actual_size_per_arch_7_1() {
    let src = painter_src();
    let line_count = src.lines().count();
    let claims_500_loc = src.contains("~500 LOC");

    // If the source still carries the "~500 LOC" self-description, the file had
    // better actually be near that size.
    if claims_500_loc {
        const UPPER_BOUND: usize = 750; // ~500 LOC + 50% slack
        assert!(
            line_count <= UPPER_BOUND,
            "src/skia/painter.rs still asserts \"~500 LOC\" in its module doc, but the file is \
             {line_count} lines (> {UPPER_BOUND}). The self-description (and ARCH §7.1 L2107) \
             contradicts the actual size — fix the size or remove/correct the stale claim.",
        );
    }
}
