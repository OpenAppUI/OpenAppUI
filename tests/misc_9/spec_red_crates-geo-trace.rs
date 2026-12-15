// SPEC-GREEN: openapp-geo participates in the workspace-root Phase-0 soak
// ship-gate at `tests/p0_14_phase0_soak.rs` — ARCH docs/CRATES.md L133.
//
// Finding crates-geo-trace:C34 (status: RESOLVED by doc-fix). docs/CRATES.md
// L133 (Crate 0 "openapp-geo" → Test Strategy) now documents:
//   "Plus participation in the workspace-root cross-crate ship-gate
//    `tests/p0_14_phase0_soak.rs` (PLAN.md §8.1) — the 5-minute synthetic
//    soak that gates Phase 0 ship."
//
// The C34 doc-fix renamed the documented spec path to match the REAL on-disk
// file: the cross-crate ship-gate lives at `tests/p0_14_phase0_soak.rs`, and
// that IS the soak that exercises openapp-geo (it carries
// `use openapp_geo::{Point, Rect, Size};`). The documented artifact path now
// resolves; this guard pins that the gate exists and references openapp-geo
// at the corrected, real path.
//
// MECHANISM: source-presence. These tests read the workspace tree via
// std::fs and assert the DOCUMENTED soak-file path exists and references
// openapp-geo. They COMPILE today (pure std::fs) and GREEN today (the
// documented path resolves to the real on-disk file). They would FAIL if the
// soak ship-gate were removed/relocated away from the spec-documented
// `tests/p0_14_phase0_soak.rs`, or if it stopped exercising openapp-geo.
//
// Placement: workspace-tests crate (`openapp-workspace-tests`). Its
// CARGO_MANIFEST_DIR IS the repo root, so the paths below are repo-root-
// relative — matching the canonical pattern in
// `tests/spec_red_arch-overview-scaffold_2.rs`.

use std::fs;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

// SPEC-GREEN: the documented Phase-0 soak ship-gate path resolves — ARCH docs/CRATES.md L133
#[test]
fn phase0_soak_ship_gate_lives_at_documented_path() {
    // docs/CRATES.md L133 names the cross-crate ship-gate
    // `tests/p0_14_phase0_soak.rs`. It must exist at exactly that documented path.
    let documented = repo_root().join("tests/misc_1/p0_14_phase0_soak.rs");
    assert!(
        documented.is_file(),
        "docs/CRATES.md L133 documents the Phase-0 cross-crate soak ship-gate \
         (which openapp-geo participates in) at `tests/p0_14_phase0_soak.rs`, \
         but no such file exists at that path. The soak ship-gate must live at \
         the spec-documented path (finding crates-geo-trace:C34)."
    );
}

// SPEC-GREEN: the documented soak file references openapp-geo — ARCH docs/CRATES.md L133
#[test]
fn documented_phase0_soak_exercises_openapp_geo() {
    // The claim is specifically that openapp-geo *participates in* the
    // ship-gate at `tests/p0_14_phase0_soak.rs`. The participation witness is
    // that the documented soak file consumes openapp-geo's primitives.
    let documented = repo_root().join("tests/misc_1/p0_14_phase0_soak.rs");
    let soak = fs::read_to_string(&documented).unwrap_or_else(|_| {
        panic!(
            "docs/CRATES.md L133 documents the Phase-0 soak ship-gate that \
             openapp-geo participates in at `tests/p0_14_phase0_soak.rs`, but \
             that file could not be read at the documented path. \
             Finding crates-geo-trace:C34."
        )
    });
    assert!(
        soak.contains("openapp_geo"),
        "The documented Phase-0 soak ship-gate `tests/p0_14_phase0_soak.rs` \
         must exercise openapp-geo (CRATES.md L133: geo 'participation in the \
         workspace-root cross-crate ship-gate `tests/p0_14_phase0_soak.rs`'). \
         The file at the documented path does not reference `openapp_geo`."
    );
}
