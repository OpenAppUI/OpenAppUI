//! COV — `Rect::intersects` X-axis edge-touch strictness (mutation-survivor kill).
//!
//! Area: Rect::intersects — mutation-survivor kill. (`src/rect.rs:119`.)
//!
//! ## Why this file exists
//!
//! A scoped `cargo-mutants` run over `rect.rs` surfaced two killable survivors,
//! both on the final overlap predicate at line 119:
//!
//! ```text
//! crates/openapp-geo/src/rect.rs:119:13: replace `<` with `<=` in Rect::intersects
//! crates/openapp-geo/src/rect.rs:119:39: replace `<` with `<=` in Rect::intersects
//! ```
//!
//! The predicate is `ax0 < bx1 && bx0 < ax1 && ay0 < by1 && by0 < ay1`. The two
//! survivors are the X-axis comparisons:
//!
//! - col 13 = `ax0 < bx1`: flips at `ax0 == bx1` — A's **left** edge exactly
//!   meets B's **right** edge.
//! - col 39 = `bx0 < ax1`: flips at `bx0 == ax1` — A's **right** edge exactly
//!   meets B's **left** edge.
//!
//! In both cases the rectangles share only a vertical seam (zero-area contact),
//! so `intersects` must return `false` per the documented contract ("two
//! rectangles that meet only on an edge or a corner return false"). The `<=`
//! mutant would report `true`. The existing suite covered Y-axis edge contact
//! (top/bottom touch) but not these two X-axis orientations with the strict
//! inequality pinned — so these mutants survived.
//!
//! Each test holds Y-overlap fixed (so the Y comparisons stay satisfied) and
//! varies only the X seam, isolating one survivor per case. All GREEN against
//! the unmutated tree; verified RED-against-mutant during authoring.
//!
//! Classification: GREEN_COVERAGE (mutation-survivor kill).

use openapp_geo::Rect;

/// KILL col 39 (`bx0 < ax1`): A's right edge (`ax1 = 10`) exactly meets B's left
/// edge (`bx0 = 10`). They overlap in Y. Strict `<` ⇒ no shared area ⇒ `false`;
/// the `<=` mutant would see `bx0 <= ax1` satisfied and report `true`.
#[test]
fn a_right_edge_touching_b_left_edge_does_not_intersect() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(10.0, 0.0, 10.0, 10.0); // bx0 == ax1 == 10
    assert!(
        !a.intersects(b),
        "right/left seam is zero-area contact, not overlap"
    );
    assert!(
        !b.intersects(a),
        "symmetric: same seam from B's perspective"
    );
}

/// KILL col 13 (`ax0 < bx1`): A's left edge (`ax0 = 10`) exactly meets B's right
/// edge (`bx1 = 10`). They overlap in Y. Strict `<` ⇒ `false`; the `<=` mutant
/// would see `ax0 <= bx1` satisfied and report `true`.
#[test]
fn a_left_edge_touching_b_right_edge_does_not_intersect() {
    let a = Rect::new(10.0, 0.0, 10.0, 10.0);
    let b = Rect::new(0.0, 0.0, 10.0, 10.0); // bx1 == ax0 == 10
    assert!(
        !a.intersects(b),
        "left/right seam is zero-area contact, not overlap"
    );
    assert!(
        !b.intersects(a),
        "symmetric: same seam from B's perspective"
    );
}

/// KILL (both at once, fractional seam): an off-integer X seam still must not
/// intersect. Guards against a fix that only special-cases integer coordinates.
#[test]
fn fractional_x_seam_does_not_intersect() {
    let a = Rect::new(0.0, 2.5, 3.25, 4.0);
    let b = Rect::new(3.25, 4.0, 5.0, 5.0); // bx0 == ax1 == 3.25, Y overlaps [4.0,6.5)
    assert!(!a.intersects(b));
    assert!(!b.intersects(a));
}

/// FENCE: a hair of real X-overlap past the seam DOES intersect. This proves the
/// kill tests pin the exact boundary (the seam is excluded, the interior is not)
/// rather than just "edge-touching is false" — a mutant that broke strictness in
/// the other direction (`<` → `>` style) would fail here, and a correct fix must
/// keep this GREEN.
#[test]
fn one_unit_of_x_overlap_does_intersect() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(9.0, 0.0, 10.0, 10.0); // bx0 = 9 < ax1 = 10 ⇒ 1px overlap
    assert!(a.intersects(b));
    assert!(b.intersects(a));
}

/// FENCE: a tiny sub-pixel overlap (1e-3) still counts as intersection. Locks the
/// strict-but-inclusive-of-interior semantic at micro scale.
#[test]
fn sub_pixel_x_overlap_does_intersect() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(10.0 - 1e-3, 0.0, 5.0, 10.0);
    assert!(
        a.intersects(b),
        "0.001px of shared width is still positive area"
    );
    assert!(b.intersects(a));
}
