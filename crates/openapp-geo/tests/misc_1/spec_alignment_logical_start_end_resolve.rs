//! C6 / p5i18n-19 + p5i18n-20 — geo `Alignment` gains logical `Start*`/`End*`
//! variants and a **direction-aware** resolve keyed on a new zero-dep
//! `openapp_geo::LayoutDirection { Auto, Ltr, Rtl }`. The exhaustive contract:
//! under `Ltr` a logical `Start` anchors at the x=0.0 (left) edge and `End` at
//! the (parent − child) right edge; under `Rtl` they swap; and **all 9 existing
//! physical variants resolve byte-identically across both directions** (they are
//! invariant to direction flips — that is the entire reason the physical cardinal
//! set exists alongside the logical pair).
//!
//! ## Classification: GREEN-coverage seam (`is_red = false`).
//!
//! This is NOT an INTENTIONAL-RED behavioral witness. The production symbols this
//! file names — `Alignment::StartTop` / `Alignment::EndCenter` / … and the
//! `LayoutDirection` enum and the direction-aware `resolve_directed` method — do
//! **not exist yet**. Today `crates/openapp-geo/src/alignment.rs:35` declares only
//! the 9 physical variants (no `Start*`/`End*`), there is no `LayoutDirection`
//! anywhere in `openapp-geo` (the `Alignment::resolve` at `alignment.rs:119` takes
//! no direction), and `lib.rs` exports no `LayoutDirection`. So a file naming them
//! cannot *compile* today — it fails with `E0599 no variant`/`E0433 failed to
//! resolve` (a COMPILE error), NOT a genuine downstream assertion. Per the
//! WORKFLOW_PLANNING_GUIDE.md coverage allowance, a gap where a clean behavioral
//! RED is infeasible ships a **mutation-resistant GREEN seam** that is RED-to-the-
//! compiler on `main` and flips GREEN the instant the production mechanism lands.
//!
//! ## Why a clean behavioral RED is infeasible here (the coverage rationale).
//!
//! A behavioral RED needs the witness to *compile* and then fail at runtime on a
//! real observable. That is impossible while the very enum variants and the
//! `LayoutDirection` type under test are absent: the file cannot be type-checked,
//! so there is no runtime to assert against. (Contrast the `Alignment::resolve`
//! W4 witness `spec_alignment_resolve_nine_way_handcomputed.rs`, which could fall
//! back to a `src`-text presence guard precisely because the *enum* already
//! existed — only the method was missing. Here the new **variants** and the new
//! **type** are missing, which a `src`-grep proxy could not assert without being a
//! band-aid: a maker could add the strings without wiring the resolve.) The
//! mutation-resistant alternative is this compile-gated literal table.
//!
//! ## Band-aid immunity — the forcing-function table.
//!
//! Every expected anchor below is a **hand-written literal coordinate** computed
//! from the spec, NOT a recomputation of whatever the resolver emits. The parent
//! (200×100) / child (60×20) slack is (140, 80) so that the left edge (x=0.0), the
//! right edge (x=140.0), and the vertical cohorts (0 / 40 / 80) are all mutually
//! distinct integers — a resolver that collapses `Start`/`End` to center, or that
//! ignores the `LayoutDirection` argument, fails a *specific named* row rather than
//! sliding through. The contract is asserted three ways that no single band-aid
//! can satisfy at once:
//!
//!   1. **Direction flips the logical pair.** `Start` under `Ltr` == left edge;
//!      `Start` under `Rtl` == right edge (and `End` the mirror). A resolver that
//!      hard-codes `Start → 0.0` regardless of direction fails the `Rtl` row; one
//!      that ignores the variant entirely fails the `Ltr` row.
//!   2. **Logical `Start`(Ltr) is byte-identical to the matching physical** anchor
//!      and `Start`(Rtl) is byte-identical to the *opposite* physical anchor —
//!      pinning the logical→physical resolution to the existing physical math
//!      (`alignment.rs:67` anchor table), so the two paths cannot drift.
//!   3. **The 9 physical variants are invariant across `Ltr`/`Rtl`** — asserted by
//!      resolving each physical variant under *both* directions and requiring
//!      byte-equality. A resolver that accidentally mirrors the physical cardinals
//!      (e.g. by routing them through the logical swap) fails here. This is the
//!      "exhaustive table over all 9 physical variants" the entry mandates, and it
//!      is the seam that the in-crate `#[non_exhaustive]` exhaustive `anchor()`
//!      match (`alignment.rs:67`) keeps mutation-resistant: a future variant added
//!      without an anchor fails to compile the production match, not this test.
//!
//! ## Mutations this seam catches (each keeps it RED-to-compiler or flips it RED
//! once production lands).
//!
//! - **Drop the `LayoutDirection` argument** (resolve ignores direction): fails
//!   `start_end_flip_under_rtl` — `Start` produces the same x under both directions.
//! - **Hard-code `Start → left` / `End → right`** regardless of direction: fails
//!   the `Rtl` assertions in `start_end_flip_under_rtl` and
//!   `logical_matches_physical_per_direction`.
//! - **Map logical `End` to center** (a lazy stub): fails the right-edge literal
//!   (x=140.0) in both the `Ltr` and `Rtl` rows.
//! - **Accidentally direction-flip a physical cardinal** (e.g. `TopRight` mirrors
//!   under `Rtl`): fails `physical_variants_are_direction_invariant` on that row.
//! - **Swap the `LayoutDirection::Ltr`/`Rtl` discriminants** at the resolve site:
//!   fails every `Rtl`/`Ltr` row symmetrically (the literals are pinned to the
//!   *named* direction, not to a discriminant value).
//! - **`Auto` does not resolve to a concrete physical edge** at the geo layer:
//!   fails `auto_resolves_to_a_concrete_edge` (geo's `Alignment::resolve_directed`
//!   must be total — `Auto` is resolved to a base direction *before* it reaches
//!   geo, so at this layer `Auto` is treated as the Ltr default rather than
//!   panicking or returning a sentinel).
//!
//! ## AP#18 revert-replay.
//!
//! Once p5i18n-19 (the `LayoutDirection` enum + export) and p5i18n-20 (the
//! `Start*`/`End*` variants + `resolve_directed`) land and this seam is GREEN,
//! reverting *either* card — removing the `LayoutDirection` type, or the logical
//! variants, or the direction-aware resolve — must send this file back to a hard
//! COMPILE failure (`E0433`/`E0599`). That proves the seam is wired to the real
//! production geo surface and not to a local shim.
//!
//! ## Greenability trace (planned mechanism → this observable).
//!
//! - **p5i18n-19** — NEW zero-dep `pub enum LayoutDirection { Auto, Ltr, Rtl }` in
//!   `openapp-geo` (beside `locale.rs`; geo `[dependencies]` stays empty), exported
//!   at `crates/openapp-geo/src/lib.rs` (`pub use … LayoutDirection;`).
//! - **p5i18n-20** — geo `Alignment` (`#[non_exhaustive]`, so additive) gains the
//!   logical `Start*`/`End*` variants and a direction-aware resolve **beside**
//!   `resolve` at `alignment.rs:119`. The logical variants resolve their horizontal
//!   anchor against the direction (`Ltr`: Start→0.0 ax, End→1.0 ax; `Rtl`: the
//!   mirror) and pass through to the SAME `(parent − child) * anchor` formula the
//!   physical variants use (`alignment.rs:120-124`), so logical and physical share
//!   one math path. The 9 physical variants ignore the direction argument entirely
//!   (their `anchor()` is direction-free), giving the byte-identical invariance
//!   this file pins. The vertical (y) anchor is direction-free for every variant.
//!
//!   The witness pins the direction-aware entry point as
//!   `Alignment::resolve_directed(self, parent: Size, child: Size, dir:
//!   LayoutDirection) -> Point` — the natural sibling of `resolve`. If p5i18n-20's
//!   card names it differently, this file is the binding contract for that surface:
//!   the card wires production to exactly this signature (it is the executable
//!   acceptance gate, not a suggestion).
//!
//! ## DO NOT delete, `#[ignore]`, weaken, or invert this file.
//!
//! It is the executable acceptance gate for the geo logical-alignment +
//! `LayoutDirection` resolve. It is intentionally compile-RED on `main` until
//! p5i18n-19 + p5i18n-20 land, then becomes a GREEN regression seam. Editing it to
//! compile against a stand-in, or relaxing the literal anchor table, defeats the
//! gate.
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md (cards p5i18n-19 + p5i18n-20 /
//! cluster C6 / Wave B2).
//! Decisions: docs/build/Phase5.0-i18n/DECISIONS.md Q1 (geo is the verified
//! zero-dep home for the locale + direction primitives) + Q7 (C6 BiDi cluster,
//! Wave B2 logical-layout primitives).
//! Gap today: `crates/openapp-geo/src/alignment.rs:35` — 9 physical variants only,
//! no `Start*`/`End*`; `alignment.rs:119` — `resolve` takes no direction; no
//! `LayoutDirection` type anywhere in `openapp-geo`; `crates/openapp-geo/src/lib.rs`
//! exports no `LayoutDirection`.

use openapp_geo::{Alignment, LayoutDirection, Point, Size};

/// Parent/child chosen so left edge (0.0), right edge (140.0), and the three
/// vertical cohorts (0 / 40 / 80) are all distinct integers — a resolver that
/// collapses to center or origin, or ignores direction, fails a named row.
const PARENT: Size = Size {
    width: 200.0,
    height: 100.0,
};
const CHILD: Size = Size {
    width: 60.0,
    height: 20.0,
};
// slack = (200 - 60, 100 - 20) = (140, 80).
const LEFT_X: f32 = 0.0; // ax = 0.0  → (200-60)*0.0
const RIGHT_X: f32 = 140.0; // ax = 1.0  → (200-60)*1.0
const TOP_Y: f32 = 0.0; // ay = 0.0
const MID_Y: f32 = 40.0; // ay = 0.5  → (100-20)*0.5
const BOT_Y: f32 = 80.0; // ay = 1.0  → (100-20)*1.0

/// Absolute tolerance — every expected coordinate here is an exact integer in
/// f32, so this only guards last-bit rounding (kept per the geo float convention).
const ABS_TOL: f32 = 1e-4;

fn assert_point_eq(got: Point, want: Point, ctx: &str) {
    assert!(
        (got.x - want.x).abs() <= ABS_TOL && (got.y - want.y).abs() <= ABS_TOL,
        "{ctx}: got ({}, {}), want ({}, {})",
        got.x,
        got.y,
        want.x,
        want.y
    );
}

/// The 9 physical variants, in source order, with their direction-INVARIANT
/// hand-computed anchors (identical math to the shipped physical `resolve`).
const PHYSICAL: [(Alignment, Point); 9] = [
    (Alignment::TopLeft, Point::new(LEFT_X, TOP_Y)),
    (
        Alignment::TopCenter,
        Point::new(70.0, TOP_Y), // ax=0.5 → 140*0.5
    ),
    (Alignment::TopRight, Point::new(RIGHT_X, TOP_Y)),
    (Alignment::CenterLeft, Point::new(LEFT_X, MID_Y)),
    (Alignment::Center, Point::new(70.0, MID_Y)),
    (Alignment::CenterRight, Point::new(RIGHT_X, MID_Y)),
    (Alignment::BottomLeft, Point::new(LEFT_X, BOT_Y)),
    (Alignment::BottomCenter, Point::new(70.0, BOT_Y)),
    (Alignment::BottomRight, Point::new(RIGHT_X, BOT_Y)),
];

/// (1) Direction flips the logical pair. `StartCenter` anchors at the LEFT edge
/// under `Ltr` and the RIGHT edge under `Rtl`; `EndCenter` is the exact mirror.
/// A resolver that ignores the `LayoutDirection` argument produces the same x
/// under both directions and fails here. The vertical anchor (centered) is
/// direction-free.
#[test]
fn start_end_flip_under_rtl() {
    // Start: leading edge.
    assert_point_eq(
        Alignment::StartCenter.resolve_directed(PARENT, CHILD, LayoutDirection::Ltr),
        Point::new(LEFT_X, MID_Y),
        "StartCenter under Ltr must anchor at the LEFT (x=0.0) edge",
    );
    assert_point_eq(
        Alignment::StartCenter.resolve_directed(PARENT, CHILD, LayoutDirection::Rtl),
        Point::new(RIGHT_X, MID_Y),
        "StartCenter under Rtl must anchor at the RIGHT (x=140.0) edge",
    );
    // End: trailing edge — the mirror of Start.
    assert_point_eq(
        Alignment::EndCenter.resolve_directed(PARENT, CHILD, LayoutDirection::Ltr),
        Point::new(RIGHT_X, MID_Y),
        "EndCenter under Ltr must anchor at the RIGHT (x=140.0) edge",
    );
    assert_point_eq(
        Alignment::EndCenter.resolve_directed(PARENT, CHILD, LayoutDirection::Rtl),
        Point::new(LEFT_X, MID_Y),
        "EndCenter under Rtl must anchor at the LEFT (x=0.0) edge",
    );

    // A resolver that ignores direction would make these two equal; they MUST
    // differ. (Independent cross-check of mutation "drop the direction arg".)
    let start_ltr = Alignment::StartCenter.resolve_directed(PARENT, CHILD, LayoutDirection::Ltr);
    let start_rtl = Alignment::StartCenter.resolve_directed(PARENT, CHILD, LayoutDirection::Rtl);
    assert_ne!(
        start_ltr.x, start_rtl.x,
        "Start must resolve to DIFFERENT x edges under Ltr vs Rtl"
    );
}

/// (2) Logical `Start`(Ltr) is byte-identical to the matching physical edge, and
/// `Start`(Rtl) is byte-identical to the OPPOSITE physical edge — pinning the
/// logical→physical resolution to the existing physical anchor math so the two
/// code paths cannot drift. Covers all three vertical bands (Top/Center/Bottom)
/// for both Start and End.
#[test]
fn logical_matches_physical_per_direction() {
    // (logical, physical-when-Ltr, physical-when-Rtl)
    let rows: [(Alignment, Alignment, Alignment); 6] = [
        // Start* (Ltr → Left family, Rtl → Right family)
        (Alignment::StartTop, Alignment::TopLeft, Alignment::TopRight),
        (
            Alignment::StartCenter,
            Alignment::CenterLeft,
            Alignment::CenterRight,
        ),
        (
            Alignment::StartBottom,
            Alignment::BottomLeft,
            Alignment::BottomRight,
        ),
        // End* (Ltr → Right family, Rtl → Left family)
        (Alignment::EndTop, Alignment::TopRight, Alignment::TopLeft),
        (
            Alignment::EndCenter,
            Alignment::CenterRight,
            Alignment::CenterLeft,
        ),
        (
            Alignment::EndBottom,
            Alignment::BottomRight,
            Alignment::BottomLeft,
        ),
    ];
    for (logical, phys_ltr, phys_rtl) in rows {
        let l = logical.resolve_directed(PARENT, CHILD, LayoutDirection::Ltr);
        let r = logical.resolve_directed(PARENT, CHILD, LayoutDirection::Rtl);
        // Physical resolve is the direction-free baseline; compare under either
        // direction (it is invariant — asserted separately below).
        let want_ltr = phys_ltr.resolve_directed(PARENT, CHILD, LayoutDirection::Ltr);
        let want_rtl = phys_rtl.resolve_directed(PARENT, CHILD, LayoutDirection::Ltr);
        assert_point_eq(
            l,
            want_ltr,
            &format!("{logical:?} under Ltr must equal physical {phys_ltr:?}"),
        );
        assert_point_eq(
            r,
            want_rtl,
            &format!("{logical:?} under Rtl must equal physical {phys_rtl:?}"),
        );
    }
}

/// (3) The 9 physical cardinal variants are INVARIANT across `Ltr`/`Rtl`:
/// resolving each under both directions yields byte-identical points, AND those
/// points equal the hand-computed direction-free table. A resolver that routes a
/// physical cardinal through the logical swap (mirroring `TopRight` under `Rtl`)
/// fails the exact row.
#[test]
fn physical_variants_are_direction_invariant() {
    for (variant, want) in PHYSICAL {
        let ltr = variant.resolve_directed(PARENT, CHILD, LayoutDirection::Ltr);
        let rtl = variant.resolve_directed(PARENT, CHILD, LayoutDirection::Rtl);
        assert_point_eq(
            ltr,
            want,
            &format!("{variant:?} under Ltr must match the hand-computed anchor"),
        );
        assert_point_eq(
            rtl,
            want,
            &format!("{variant:?} under Rtl must match the hand-computed anchor"),
        );
        assert_point_eq(
            ltr,
            rtl,
            &format!("{variant:?} must be byte-identical across Ltr/Rtl"),
        );
    }
}

/// Cross-check that the physical `resolve_directed` agrees with the existing
/// direction-free `resolve` (`alignment.rs:119`) for every physical variant —
/// the direction-aware path must NOT regress the established physical math.
#[test]
fn physical_resolve_directed_agrees_with_plain_resolve() {
    for (variant, _) in PHYSICAL {
        let directed = variant.resolve_directed(PARENT, CHILD, LayoutDirection::Ltr);
        let plain = variant.resolve(PARENT, CHILD);
        assert_point_eq(
            directed,
            plain,
            &format!("{variant:?}: resolve_directed(Ltr) must equal plain resolve()"),
        );
    }
}

/// At the geo layer `resolve_directed` must be TOTAL — `LayoutDirection::Auto`
/// resolves to a concrete physical edge (the Ltr default), not a panic or a
/// sentinel. (`Auto` is resolved to a base direction *upstream* of geo per the
/// I18N.md:188 override > locale-default chain; geo treats a residual `Auto` as
/// the conservative Ltr default rather than failing.)
#[test]
fn auto_resolves_to_a_concrete_edge() {
    let start_auto = Alignment::StartCenter.resolve_directed(PARENT, CHILD, LayoutDirection::Auto);
    let start_ltr = Alignment::StartCenter.resolve_directed(PARENT, CHILD, LayoutDirection::Ltr);
    assert_point_eq(
        start_auto,
        start_ltr,
        "Auto must resolve a logical Start to the Ltr default (left edge), not a sentinel",
    );
    // And a physical variant is unaffected by Auto, same as Ltr/Rtl.
    let top_left_auto = Alignment::TopLeft.resolve_directed(PARENT, CHILD, LayoutDirection::Auto);
    assert_point_eq(
        top_left_auto,
        Point::new(LEFT_X, TOP_Y),
        "TopLeft must resolve identically under Auto",
    );
}
