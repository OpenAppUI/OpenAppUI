//! Phase 6.4 AIRTIGHT (DOCK-CORE) — PURE-COMPUTE hardening witnesses for the
//! `DockArea` persist decode + the recursive carve. These exercise NO
//! `openapp-signals` runtime (no `Signal`, no `Tabbed` active handle), NO Skia
//! FFI, NO filesystem — so they run on a bare `cargo test` thread AND under
//! curated `cargo miri test` (the card names this file for the miri pass).
//!
//! Covered bugs (the interrelated dock cluster — see INDEX card DOCK-CORE):
//!
//!   * #1  (P0, HEADLINE) `LayoutSnapshot::from_bytes` STACK-OVERFLOWS the whole
//!         process (uncatchable SIGABRT) on a deeply-nested attacker blob —
//!         `decode_node` recurses per nested `Split` / `Float` with NO depth
//!         bound. The module's contract is "corrupt blob ⇒ None, never a panic".
//!         The fix threads a depth counter; this witness builds a ~50_000-deep
//!         single-child `Split` blob and asserts `from_bytes` returns `None`
//!         AND THE PROCESS SURVIVES (a SIGABRT would fail the test binary).
//!         BOUNDARY: a blob at the depth cap returns `Some`, one above `None`.
//!   * #11 (P1) `decode_node` accepts NON-FINITE `Split` weights / `Float` rect
//!         components verbatim — a `+Inf` weight / `NaN` rect round-trips and
//!         drives a NaN-positioned panel. The fix rejects non-finite reads
//!         (graceful `None`).
//!   * #10 (P1) `carve_regions` emits non-finite / negative region rects under
//!         `+Inf`/`NaN`/overflowing weights, an unclamped cross extent, and a
//!         verbatim `Float` rect. The fix finitizes + clamps. (The committed-rect
//!         arm of #10 lives in the runtime witness; here we proptest the carve
//!         in isolation: finite-in→finite-out, robustness, tiling.)
//!
//! These are BAND-AID-IMMUNE: they assert real values (the decoded `Option`,
//! the carved `Rect` components, process survival), never source strings, and
//! the proptests pin the totality invariants the card names.
//!
//! AP#18: reverting the depth cap re-SIGABRTs #1; reverting the finite reject
//! re-`Some`s #11; reverting the carve clamps re-non-finites #10.

#![forbid(unsafe_code)]

use openapp_widgets::{DockLayout, DockNode, DockPanelId, LayoutSnapshot};
use proptest::prelude::*;

// ─────────────────────────────────────────────────────────────────────────
// Hand-built OADK-v1 blob writer (the `persist.rs` wire format mirror).
//
// The card's #1 witness must feed `from_bytes` an attacker-controlled blob WAY
// deeper than any tree `to_snapshot` would produce, so we cannot go through the
// public `to_snapshot`/`to_bytes` path (it would itself overflow building the
// value). We hand-write the exact byte format `persist.rs` documents:
//   MAGIC(4)=b"OADK" ++ VERSION(1)=1 ++ encoded-node
// Node tags: 0=Leaf,1=Split,2=Tabbed,3=Float. Axis tags: 0=Horizontal.
// Counts u32-LE, panel ids u64-LE, weights/rect f32-LE.
// ─────────────────────────────────────────────────────────────────────────

const MAGIC: &[u8; 4] = b"OADK";
const VERSION: u8 = 1;
const TAG_LEAF: u8 = 0;
const TAG_SPLIT: u8 = 1;
const TAG_FLOAT: u8 = 3;
const AXIS_H: u8 = 0;

/// Write a header onto a fresh blob.
fn header() -> Vec<u8> {
    let mut b = MAGIC.to_vec();
    b.push(VERSION);
    b
}

/// Append a `Leaf(id)` encoding.
fn push_leaf(out: &mut Vec<u8>, id: u64) {
    out.push(TAG_LEAF);
    out.extend_from_slice(&id.to_le_bytes());
}

/// Build a blob that decodes to `depth` nested single-child horizontal Splits
/// (each Split has exactly ONE child: the next Split), bottoming out in a
/// `Leaf(0)`. This is the attacker shape that overflows the recursion.
///
/// Each `Split` frame is: TAG_SPLIT, axis(1), count=1 (u32-LE), weight=1.0
/// (f32-LE), <child>. We emit the `depth` Split prefixes, then the terminal
/// leaf, so the bytes are well-formed (no truncation) — the ONLY hazard is the
/// recursion depth.
fn nested_split_blob(depth: usize) -> Vec<u8> {
    let mut out = header();
    for _ in 0..depth {
        out.push(TAG_SPLIT);
        out.push(AXIS_H);
        out.extend_from_slice(&1u32.to_le_bytes()); // one child
        out.extend_from_slice(&1.0f32.to_le_bytes()); // weight
    }
    push_leaf(&mut out, 0);
    out
}

// ── #1 (P0 HEADLINE) — deep blob must degrade to None, process must survive ──

/// A ~50_000-deep nested-Split blob must decode to `None` WITHOUT overflowing
/// the stack and aborting the process. If the fix is absent the call SIGABRTs
/// and this whole test binary fails (a crash is not catchable, so the binary's
/// non-zero exit is the RED signal — there is no green path without the cap).
#[test]
fn from_bytes_deeply_nested_blob_degrades_to_none_no_overflow() {
    let blob = nested_split_blob(50_000);
    let decoded = LayoutSnapshot::from_bytes(&blob);
    assert!(
        decoded.is_err(),
        "DOCK-CORE #1: a 50_000-deep nested-Split blob must degrade to None \
         (the documented 'corrupt blob ⇒ None, never a panic' contract), \
         not decode to Some — and the process must SURVIVE (no stack-overflow \
         SIGABRT). Got Some(..)."
    );
}

/// An even deeper blob (250_000) still degrades to `None` and survives — well
/// past the ~150k overflow point, proving the cap (not luck) bounds it.
#[test]
fn from_bytes_extremely_deep_blob_survives() {
    let blob = nested_split_blob(250_000);
    assert!(
        LayoutSnapshot::from_bytes(&blob).is_err(),
        "DOCK-CORE #1: a 250_000-deep blob must still degrade to None without \
         a stack-overflow abort."
    );
}

/// BOUNDARY (clean cap) — a moderately deep but well-within-bound blob still
/// decodes to `Some` (the cap rejects only pathological depth, not legitimately
/// nested user trees). 200 nested splits is a deep-but-real arrangement.
#[test]
fn from_bytes_moderately_deep_blob_still_decodes_some() {
    let blob = nested_split_blob(200);
    assert!(
        LayoutSnapshot::from_bytes(&blob).is_ok(),
        "DOCK-CORE #1: a 200-deep blob is a legitimate (if deep) arrangement \
         and must still decode to Some — the depth cap must be GENEROUS \
         (256–1024), not so tight it rejects real nesting."
    );
}

/// BOUNDARY (exact cap edge) — `nested_split_blob(d)` bottoms out in a leaf at
/// recursion depth `d`. The implementation's `MAX_DECODE_DEPTH` is the deepest
/// frame allowed, so there exists a `cap` where `cap` decodes `Some` and
/// `cap + 1` decodes `None` — a clean, off-by-none cap with no green-by-luck
/// gap. We discover the boundary by scanning a tight band around the known
/// 512 cap and assert the transition is sharp: there is exactly ONE flip from
/// Some to None across consecutive depths.
#[test]
fn from_bytes_depth_cap_is_a_clean_sharp_boundary() {
    // Scan depths 510..=515 (straddling the 512 cap). Each is a well-formed
    // blob; only depth crosses the cap.
    let outcomes: Vec<(usize, bool)> = (510..=515)
        .map(|d| (d, LayoutSnapshot::from_bytes(&nested_split_blob(d)).is_ok()))
        .collect();
    // The lowest depth in the band decodes Some (below the cap).
    assert!(
        outcomes.first().map(|&(_, ok)| ok).unwrap_or(false),
        "DOCK-CORE #1: the shallow end of the boundary band must decode Some; \
         got {outcomes:?}"
    );
    // The highest depth in the band decodes None (above the cap).
    assert!(
        outcomes.last().map(|&(_, ok)| !ok).unwrap_or(false),
        "DOCK-CORE #1: the deep end of the boundary band must decode None; \
         got {outcomes:?}"
    );
    // Exactly ONE Some→None transition (a sharp, monotone cap — never flips back
    // to Some at a deeper depth).
    let flips = outcomes.windows(2).filter(|w| w[0].1 && !w[1].1).count();
    assert_eq!(
        flips, 1,
        "DOCK-CORE #1: the depth cap must be a SHARP monotone boundary (exactly \
         one Some→None flip across consecutive depths); got {flips} flips in \
         {outcomes:?}"
    );
    // Monotone: once None, always None (no Some at a deeper depth than a None).
    let first_none = outcomes.iter().position(|&(_, ok)| !ok);
    if let Some(idx) = first_none {
        assert!(
            outcomes[idx..].iter().all(|&(_, ok)| !ok),
            "DOCK-CORE #1: past the cap every deeper depth must stay None \
             (monotone); got {outcomes:?}"
        );
    }
}

// ── #11 (P1) — non-finite Split weight / Float rect must be rejected ──────────

/// A `Split` whose single child carries a `+Inf` weight must decode to `None`
/// (the finite-reject gate), not `Some` with a non-finite weight that would
/// drive a NaN-positioned panel on carve.
#[test]
fn from_bytes_rejects_infinite_split_weight() {
    let mut out = header();
    out.push(TAG_SPLIT);
    out.push(AXIS_H);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&f32::INFINITY.to_le_bytes()); // +Inf weight
    push_leaf(&mut out, 7);
    assert!(
        LayoutSnapshot::from_bytes(&out).is_err(),
        "DOCK-CORE #11: a Split weight of +Inf must be rejected (graceful None), \
         not round-tripped into a non-finite-weighted tree."
    );
}

/// A `Split` whose child carries a `NaN` weight must decode to `None`.
#[test]
fn from_bytes_rejects_nan_split_weight() {
    let mut out = header();
    out.push(TAG_SPLIT);
    out.push(AXIS_H);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&f32::NAN.to_le_bytes()); // NaN weight
    push_leaf(&mut out, 7);
    assert!(
        LayoutSnapshot::from_bytes(&out).is_err(),
        "DOCK-CORE #11: a NaN Split weight must be rejected (graceful None)."
    );
}

/// A `Float` whose rect carries a `NaN` origin / `+Inf` size must decode to
/// `None` — each of the four rect components is finite-gated.
#[test]
fn from_bytes_rejects_nonfinite_float_rect() {
    // Build: Float { panel=5, rect=(NaN, 0, +Inf, 10), base=Leaf(6) }.
    let mut out = header();
    out.push(TAG_FLOAT);
    out.extend_from_slice(&5u64.to_le_bytes()); // panel
    out.extend_from_slice(&f32::NAN.to_le_bytes()); // x = NaN
    out.extend_from_slice(&0.0f32.to_le_bytes()); // y
    out.extend_from_slice(&f32::INFINITY.to_le_bytes()); // w = +Inf
    out.extend_from_slice(&10.0f32.to_le_bytes()); // h
    push_leaf(&mut out, 6); // base
    assert!(
        LayoutSnapshot::from_bytes(&out).is_err(),
        "DOCK-CORE #11: a Float rect with a NaN origin / +Inf size must be \
         rejected (graceful None), not round-tripped into a NaN-positioned float."
    );
}

/// Sibling sanity — a FINITE Float rect + finite Split weight still decodes
/// (the finite gate rejects only non-finite reads, not legitimate values).
#[test]
fn from_bytes_accepts_finite_float_and_split() {
    let mut out = header();
    out.push(TAG_FLOAT);
    out.extend_from_slice(&5u64.to_le_bytes());
    out.extend_from_slice(&12.0f32.to_le_bytes());
    out.extend_from_slice(&34.0f32.to_le_bytes());
    out.extend_from_slice(&56.0f32.to_le_bytes());
    out.extend_from_slice(&78.0f32.to_le_bytes());
    // base = Split [Leaf(6) @ 1.0]
    out.push(TAG_SPLIT);
    out.push(AXIS_H);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&1.0f32.to_le_bytes());
    push_leaf(&mut out, 6);
    assert!(
        LayoutSnapshot::from_bytes(&out).is_ok(),
        "DOCK-CORE #11: a finite Float rect + finite Split weight must still \
         decode to Some (the gate rejects ONLY non-finite reads)."
    );
}

// ── #10 (P1) — carve_regions finitization (pure-compute proptests) ────────────

/// Every component of every carved rect is finite and the sizes are
/// non-negative.
fn all_finite_nonneg(
    rects: &[(
        DockPanelId,
        openapp_geo::space::Rect<openapp_geo::space::Local>,
    )],
) -> bool {
    rects.iter().all(|(_, r)| {
        r.origin.x.is_finite()
            && r.origin.y.is_finite()
            && r.size.width.is_finite()
            && r.size.height.is_finite()
            && r.size.width >= 0.0
            && r.size.height >= 0.0
    })
}

/// A bounded-depth `Split`/`Leaf`/`Float` tree generator over FINITE weights +
/// a FINITE region (no `Tabbed` — that needs a `Signal` handle, exercised in the
/// runtime witness). Depth-bounded so the generated value never itself overflows.
fn finite_tree() -> impl Strategy<Value = DockLayout> {
    let leaf = (0u64..8).prop_map(|n| DockLayout::leaf(DockPanelId::named(&n.to_string())));
    leaf.prop_recursive(4, 32, 4, |inner| {
        prop_oneof![
            // Split with 1..=4 finite-weighted children.
            (
                prop::bool::ANY,
                prop::collection::vec((inner.clone(), -10.0f32..10.0f32), 1..=4)
            )
                .prop_map(|(vert, kids)| {
                    let children = kids
                        .into_iter()
                        .map(|(layout, w)| DockNode::new(layout, w))
                        .collect();
                    if vert {
                        DockLayout::vertical(children)
                    } else {
                        DockLayout::horizontal(children)
                    }
                }),
            // Float over a finite rect + a base sub-tree.
            (
                (0u64..8).prop_map(|n| DockPanelId::named(&n.to_string())),
                -100.0f32..100.0f32,
                -100.0f32..100.0f32,
                0.0f32..500.0f32,
                0.0f32..500.0f32,
                inner,
            )
                .prop_map(|(panel, x, y, w, h, base)| DockLayout::Float {
                    panel,
                    rect: openapp_geo::space::Rect::<openapp_geo::space::Local>::new(x, y, w, h),
                    base: Box::new(base),
                }),
        ]
    })
}

proptest! {
    /// finite-in → finite-out: any bounded-depth FINITE tree carved over a
    /// FINITE region yields only finite, non-negative rects.
    #[test]
    fn carve_finite_in_finite_out(
        tree in finite_tree(),
        rx in -1000.0f32..1000.0,
        ry in -1000.0f32..1000.0,
        rw in 0.0f32..2000.0,
        rh in 0.0f32..2000.0,
    ) {
        let mut out = Vec::new();
        tree.carve_regions(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(rx, ry, rw, rh), &mut out);
        prop_assert!(
            all_finite_nonneg(&out),
            "DOCK-CORE #10: finite tree + finite region must carve only finite \
             non-negative rects; got {out:?}"
        );
    }

    /// ROBUSTNESS: ANY weights (incl. NaN / +Inf / negative) over ANY region
    /// (incl. non-finite extents) must STILL carve only finite non-negative
    /// rects — the carve is the last line of defense for a persist-gated tree
    /// AND an app-built one. (The region is arbitrary finite here; the weight
    /// pathology is the focus, the named #10 repro.)
    #[test]
    fn carve_robust_to_pathological_weights(
        w0 in prop::num::f32::ANY,
        w1 in prop::num::f32::ANY,
        w2 in prop::num::f32::ANY,
        rx in -1000.0f32..1000.0,
        ry in -1000.0f32..1000.0,
        rw in 0.0f32..2000.0,
        rh in 0.0f32..2000.0,
        vert in prop::bool::ANY,
    ) {
        let children = vec![
            DockNode::new(DockLayout::leaf(openapp_widgets::DockPanelId::named("1")), w0),
            DockNode::new(DockLayout::leaf(openapp_widgets::DockPanelId::named("2")), w1),
            DockNode::new(DockLayout::leaf(openapp_widgets::DockPanelId::named("3")), w2),
        ];
        let tree = if vert {
            DockLayout::vertical(children)
        } else {
            DockLayout::horizontal(children)
        };
        let mut out = Vec::new();
        tree.carve_regions(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(rx, ry, rw, rh), &mut out);
        prop_assert!(
            all_finite_nonneg(&out),
            "DOCK-CORE #10: pathological weights {w0},{w1},{w2} must NOT produce \
             non-finite/negative rects (the three-1e38-overflow-to-Inf repro); \
             got {out:?}"
        );
    }

    /// ROBUSTNESS incl. a Float whose recorded rect is itself non-finite — the
    /// carve must finitize the Float rect too (it is pushed into the committed
    /// rects, so a NaN there NaN-positions a panel).
    #[test]
    fn carve_finitizes_nonfinite_float_rect(
        fx in prop::num::f32::ANY,
        fy in prop::num::f32::ANY,
        fw in prop::num::f32::ANY,
        fh in prop::num::f32::ANY,
        rw in 0.0f32..2000.0,
        rh in 0.0f32..2000.0,
    ) {
        let tree = DockLayout::Float {
            panel: openapp_widgets::DockPanelId::named("9"),
            rect: openapp_geo::space::Rect::<openapp_geo::space::Local>::new(fx, fy, fw, fh),
            base: Box::new(DockLayout::leaf(openapp_widgets::DockPanelId::named("1"))),
        };
        let mut out = Vec::new();
        tree.carve_regions(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(0.0, 0.0, rw, rh), &mut out);
        prop_assert!(
            all_finite_nonneg(&out),
            "DOCK-CORE #10: a Float with a non-finite recorded rect \
             ({fx},{fy},{fw},{fh}) must be finitized before being pushed; \
             got {out:?}"
        );
    }

    /// TILING: N FINITE non-negative weights over a FINITE region → the child
    /// split-axis extents sum to ≈ the region extent, origins are monotonic
    /// non-decreasing along the axis, and adjacent sub-regions do not overlap.
    #[test]
    fn carve_tiles_split_axis(
        ws in prop::collection::vec(0.1f32..10.0, 1..=6),
        ext in 50.0f32..1500.0,
        horizontal in prop::bool::ANY,
    ) {
        let n = ws.len();
        let children: Vec<DockNode> = ws
            .iter()
            .enumerate()
            .map(|(i, &w)| DockNode::new(DockLayout::leaf(DockPanelId::named(&i.to_string())), w))
            .collect();
        let (region, tree) = if horizontal {
            (openapp_geo::space::Rect::<openapp_geo::space::Local>::new(0.0, 0.0, ext, 100.0), DockLayout::horizontal(children))
        } else {
            (openapp_geo::space::Rect::<openapp_geo::space::Local>::new(0.0, 0.0, 100.0, ext), DockLayout::vertical(children))
        };
        let mut out = Vec::new();
        tree.carve_regions(region, &mut out);
        prop_assert_eq!(out.len(), n);

        // Extract split-axis (origin, extent) per child.
        let axis: Vec<(f32, f32)> = out
            .iter()
            .map(|(_, r)| {
                if horizontal {
                    (r.origin.x, r.size.width)
                } else {
                    (r.origin.y, r.size.height)
                }
            })
            .collect();

        // Monotonic non-decreasing origins + no overlap (next origin >= this
        // origin+extent within an epsilon).
        let eps = 0.5f32;
        for w in axis.windows(2) {
            let (o0, e0) = w[0];
            let (o1, _e1) = w[1];
            prop_assert!(
                o1 + eps >= o0,
                "origins must be monotonic non-decreasing; {o0} then {o1}"
            );
            prop_assert!(
                o1 + eps >= o0 + e0,
                "adjacent sub-regions must not overlap; child0 ends at {} but \
                 child1 starts at {o1}",
                o0 + e0
            );
        }

        // Sum of extents ≈ region extent (gap-free tiling — the final child
        // absorbs the remainder).
        let sum: f32 = axis.iter().map(|&(_, e)| e).sum();
        prop_assert!(
            (sum - ext).abs() <= 1.0,
            "DOCK-CORE #10 tiling: child split-axis extents must sum to ≈ the \
             region extent {ext}; got {sum}"
        );
    }
}

// ── PROPTEST: from_bytes is a TOTAL function over arbitrary bytes ─────────────

proptest! {
    /// `from_bytes` over ANY byte slice (incl. deep blobs) TERMINATES and
    /// returns an `Option` — never aborts the process. (The bytes are random
    /// here, so most decode to None; the point is totality, not a Some.)
    #[test]
    fn from_bytes_is_total_over_arbitrary_bytes(
        bytes in prop::collection::vec(prop::num::u8::ANY, 0..512)
    ) {
        // The mere fact this returns (does not abort) is the assertion; we touch
        // the result so the call is not optimized away.
        let _ = LayoutSnapshot::from_bytes(&bytes);
        prop_assert!(true);
    }

    /// `from_bytes` over a hand-built nested-Split blob of ARBITRARY (possibly
    /// deep) depth terminates and never aborts. The depth spans the cap boundary
    /// (1..=2000), so both Some (shallow) and None (over-cap, were the cap tight
    /// enough) are exercised — all without an overflow abort.
    #[test]
    fn from_bytes_total_over_arbitrary_nested_depth(depth in 1usize..2000) {
        let blob = nested_split_blob(depth);
        let _ = LayoutSnapshot::from_bytes(&blob);
        prop_assert!(true);
    }
}
