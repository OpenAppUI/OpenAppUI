//! W4 — every `Alignment` variant resolves a child within a parent at the
//! hand-computed position (the load-bearing "exhaustive" requirement).
//!
//! STRUCTURAL GAP (flagged): geo's `Alignment` is a bare enum with ZERO
//! behavior — there is NO `resolve` / `position_in` / `offsets` method in
//! `crates/openapp-geo/src/alignment.rs` (53 LOC, enum decl only). The
//! canonical resolve contract lives ONLY downstream in
//! `crates/openapp-widgets/src/image.rs:302-336`:
//!   anchor table (`alignment_offsets`, image.rs:320-336) + formula
//!   `dx = (parent_extent - child_extent) * ax; origin = parent_origin + dx`
//!   (image.rs:304-306).
//!
//! This file is therefore split into two parts:
//!   1. A SOURCE-PRESENCE RED guard (`resolve_method_present_in_geo_src`)
//!      that reads `src/alignment.rs` and asserts a `fn resolve` exists.
//!      It greens now that the Wire phase (W7) has added the resolver. This is
//!      the same pattern as the existing `spec_red_arch_s6_layout_1.rs` guard.
//!   2. The hand-computed 9-way table, asserted against the SHIPPED
//!      `Alignment::resolve`. This pins the exact math against the real method,
//!      so an axis-swap / anchor-swap / clamp regression in the resolver is
//!      caught (a local mirror could not catch a regression in the shipped
//!      code). The hand-computed expected table is independent of the impl.
//!
//! Classification: RED-needs-wiring (no geo resolver today). Wire = small/
//! safe additive `impl Alignment { pub fn resolve(self, parent: Size, child:
//! Size) -> Point }`. Recommended wire-now.
//!
//! Float discipline: positions here are integer-valued, so `ABS_TOL` is
//! effectively exact — but we keep the epsilon helper per the float-tolerance
//! convention.

use openapp_geo::{Alignment, Point, Size};
use std::fs;

/// Absolute tolerance for resolved positions (positions here are integer-
/// valued; the epsilon guards only against last-bit f32 rounding).
const ABS_TOL: f32 = 1e-4;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= ABS_TOL
}

fn assert_point_close(got: Point, want: Point, ctx: &str) {
    assert!(
        close(got.x, want.x) && close(got.y, want.y),
        "{ctx}: got ({}, {}), want ({}, {})",
        got.x,
        got.y,
        want.x,
        want.y
    );
}

#[test]
fn resolve_nine_way_handcomputed_distinct_cohorts() {
    // Parent 200x100, child 100x40 => slack (100, 60). This makes all three
    // x-cohorts distinct (0 / 50 / 100) AND all three y-cohorts distinct
    // (0 / 30 / 60), so a resolver that collapses everything to center or to
    // origin fails. Expected table is hand-computed, NOT read from any impl.
    let parent = Size {
        width: 200.0,
        height: 100.0,
    };
    let child = Size {
        width: 100.0,
        height: 40.0,
    };
    // slack_x = 100, slack_y = 60.
    let expected: [(Alignment, Point); 9] = [
        (Alignment::TopLeft, Point::new(0.0, 0.0)),
        (Alignment::TopCenter, Point::new(50.0, 0.0)),
        (Alignment::TopRight, Point::new(100.0, 0.0)),
        (Alignment::CenterLeft, Point::new(0.0, 30.0)),
        (Alignment::Center, Point::new(50.0, 30.0)),
        (Alignment::CenterRight, Point::new(100.0, 30.0)),
        (Alignment::BottomLeft, Point::new(0.0, 60.0)),
        (Alignment::BottomCenter, Point::new(50.0, 60.0)),
        (Alignment::BottomRight, Point::new(100.0, 60.0)),
    ];
    for (variant, want) in expected {
        let got = variant.resolve(parent, child);
        assert_point_close(got, want, &format!("{variant:?}"));
    }
}

#[test]
fn resolve_cohorts_are_genuinely_distinct() {
    // Guard the band-aid where a resolver returns a constant: the left,
    // center, and right x-values must differ; top/center/bottom y-values too.
    let parent = Size {
        width: 200.0,
        height: 100.0,
    };
    let child = Size {
        width: 100.0,
        height: 40.0,
    };
    let left = Alignment::TopLeft.resolve(parent, child).x;
    let cx = Alignment::TopCenter.resolve(parent, child).x;
    let right = Alignment::TopRight.resolve(parent, child).x;
    assert!(
        left < cx && cx < right,
        "x cohorts must be strictly ordered"
    );

    let top = Alignment::TopLeft.resolve(parent, child).y;
    let mid = Alignment::CenterLeft.resolve(parent, child).y;
    let bot = Alignment::BottomLeft.resolve(parent, child).y;
    assert!(top < mid && mid < bot, "y cohorts must be strictly ordered");
}

// ---- SOURCE-PRESENCE RED guard (greens when W7 wires the resolver) -------

// SPEC-RED: `Alignment::resolve` (or `position_in`) — the geo resolver.
//
// geo's `Alignment` (src/alignment.rs) is a bare enum with no
// position-computing method. The canonical resolve semantics exist only in
// `openapp-widgets/src/image.rs:302-336`. The Wire phase adds an additive
// `impl Alignment { pub fn resolve(self, parent: Size, child: Size) -> Point }`
// reproducing the formula above. Until then this asserts at the source level
// (calling a nonexistent method would not compile). Greens when `fn resolve`
// is added to src/alignment.rs.
#[test]
fn resolve_method_present_in_geo_src() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/alignment.rs");
    let src = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    assert!(
        src.contains("fn resolve") || src.contains("fn position_in"),
        "geo's Alignment has no resolve/position_in method in \
         src/alignment.rs; the child-within-parent contract lives only in \
         openapp-widgets/src/image.rs:302-336. Wire an additive \
         `impl Alignment {{ pub fn resolve(self, parent: Size, child: Size) \
         -> Point }}` (formula = image.rs:304-306, table = image.rs:320-336)."
    );
}
