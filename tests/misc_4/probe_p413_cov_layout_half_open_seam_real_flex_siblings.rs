//! **P4.13 coverage probe — the half-open boundary invariant holds on the
//! shared vertical seam between two REAL adjacent flex Row siblings laid out
//! by `Runtime::layout` (positive-path / correctness; expected GREEN if the
//! feature works).**
//!
//! # Seam
//!
//! `crates/openapp-widget/src/runtime.rs` flex rect placement (the
//! Taffy-rects -> absolute-origin `zip` that lands each child's `Rect` in the
//! `WidgetBounds` sidecar) feeds `openapp_geo::Rect::contains`
//! (`crates/openapp-geo/src/rect.rs:77` — half-open: `p.x < origin.x +
//! width`, right edge EXCLUSIVE) which is consumed by the hit-test visitor
//! (`crates/openapp-widget/src/hit_test.rs` `visit`) through the public
//! `openapp_widget::test_support::hit_test` shim.
//!
//! The whole chain is driven through the PRODUCTION `Runtime::layout(viewport)`
//! entry with a tight root viewport; per-child geometry is read back via the
//! CORRECT accessor `Runtime::bounds_for_test_support()` (the real
//! `WidgetBounds` keyed by canonical arena ids — NOT the corrupted
//! `bounds_snapshot_for_test()`, DEFECT E).
//!
//! # Construction
//!
//! Two `FixedLeaf` children (a neutral test-only leaf that reports a fixed
//! intrinsic `(W, H)` and paints nothing — deliberately NOT a `Spacer`, whose
//! `flex_grow:1.0` special-case clamps the cross-axis height to ZERO and
//! would leave no band to hit-test through) in a `row().gap(0.0)`. Each leaf
//! is `(VIEWPORT.width / 2, LEAF_H)`, so the gap-0 Row's flex pass places them
//! flush and ADJACENT: left at `x ∈ [0, W/2)`, right at `x ∈ [W/2, W)` — a
//! single shared vertical seam at `x = W/2`, produced by REAL layout (not
//! hand-placed). The probe NEVER assumes the seam coordinate: it computes the
//! seam from the two ACTUALLY-RESOLVED rects read back from the bounds sidecar.
//!
//! # What this probe asserts (meaningful, band-aid-immune correctness)
//!
//! At the seam `x` (mid-y), the half-open invariant requires the seam point
//! belongs to EXACTLY ONE child — the RIGHT one (the left child's right edge
//! is exclusive). The probe asserts:
//!
//!   1. (PRECONDITION) the two leaves abut: `left.right ≈ right.origin.x`
//!      within EPS, both carry positive non-degenerate width AND positive
//!      height — so there really is a shared seam BAND to test (not the
//!      vacuous degenerate case).
//!   2. (LOAD-BEARING) hit-test at `(seam, mid_y)` resolves to the RIGHT
//!      child as the innermost target (path tail == right id) and NOT the
//!      left child — the right child CLAIMS the seam.
//!   3. (LOAD-BEARING) hit-test at `(seam - EPS_HIT, mid_y)` — one epsilon
//!      LEFT of the seam — resolves to the LEFT child as the innermost
//!      target (path tail == left id) and NOT the right child — the left
//!      child owns everything strictly left of the seam.
//!   4. (NO DOUBLE-CLAIM) the seam point's hit path contains the right id and
//!      does NOT contain the left id; the just-left point's hit path contains
//!      the left id and does NOT contain the right id. Neither point is
//!      claimed by both children — the half-open invariant means adjacent
//!      flex siblings never both own the boundary.
//!
//! Both targets are derived from the ACTUALLY-RESOLVED rects, so the assertion
//! is host-INDEPENDENT: it never assumes a particular seam coordinate — it
//! computes the seam from the two real rects and probes EXACTLY there and one
//! epsilon to its left.
//!
//! # EXPECTED vs would-be-RED
//!
//! - EXPECTED (correct behavior): the seam `x` belongs to exactly the RIGHT
//!   child; `seam - eps` belongs to the LEFT child; neither point is claimed
//!   by both. This probe is GREEN when the half-open invariant holds on real
//!   layout output.
//! - If hit-test at the seam returns the LEFT child (right edge treated as
//!   INCLUSIVE) — or if BOTH children claim the seam — this probe FAILS RED:
//!   a NEW double-claim bug on real abutting flex siblings, beyond the known
//!   set. The RED would be honest and is NOT to be weakened or ignored.
//!
//! # Distinctness (DEDUP)
//!
//! - `crates/openapp-widget/src/hit_test.rs::boundary_point_is_excluded` (an
//!   in-crate unit test) pins the half-open edge on a SINGLE hand-placed
//!   synthetic `Rect` — it asserts the right/bottom edge of one root rect is
//!   excluded. It NEVER places two ADJACENT children and asserts the shared
//!   seam resolves to exactly one of them, and it uses synthetic bounds, not
//!   `Runtime::layout` output.
//! - The hit-test overlap proptests / tile-grid proptests use gap-SEPARATED
//!   tiles or nested overlap, never two ABUTTING flex siblings sharing a
//!   seam.
//! - `later_declared_sibling_wins_on_overlap` covers OVERLAPPING (identical)
//!   sibling rects — the reverse-iteration tie-break — NOT the half-open
//!   no-double-claim on a single shared seam between non-overlapping
//!   abutting siblings.
//!
//! This probe is the FIRST to pin the half-open no-double-claim invariant on
//! the shared seam of two REAL adjacent flex Row siblings produced by
//! `Runtime::layout` + read via `bounds_for_test_support` + resolved through
//! the public `test_support::hit_test`.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×bounds; kind=correctness; mechanism=shared-vertical-seam-x-
//! between-two-real-abutting-flex-Row-siblings-belongs-to-EXACTLY-the-RIGHT-
//! child-(half-open-right-edge-exclusive)-while-seam-minus-eps-belongs-to-the-
//! LEFT-child-resolved-through-Runtime::layout+bounds_for_test_support+
//! test_support::hit_test; P4.13 positive-path GREEN coverage probe`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{test_support, PaintCtx, Renderable, Runtime, Widget, WidgetArena};
use openapp_widgets::row;

#[allow(unused_imports)]
use crate::common;
use common::on_main::on_main;

/// Tight root viewport. Width is wide enough that the 1:1 split puts the
/// seam hundreds of px from either edge, so a half-open misclaim is an
/// unambiguous, large-margin signal — never confounded by sub-pixel
/// rounding at an edge.
const VIEWPORT: Size = Size {
    width: 800.0,
    height: 120.0,
};

/// Width of each abutting `FixedLeaf` (logical px). Exactly half the viewport
/// width, so the two gap-0 leaves tile the main axis and abut at the midpoint
/// `x = VIEWPORT.width / 2 = 400`.
const LEAF_W: f32 = VIEWPORT.width / 2.0;

/// Cross-axis (height) of each `FixedLeaf` (logical px). A non-Stretch Row
/// preserves a leaf's intrinsic height, so each abutting child carries this
/// positive height — the seam is a real vertical BAND to hit-test through.
/// Comfortably inside the viewport height so the row isn't clipped.
const LEAF_H: f32 = 60.0;

/// Tolerance for the abut PRECONDITION (logical px). Sub-pixel rounding from
/// the Taffy layout chain is not user-observable. Far smaller than the
/// hundreds-of-px swing any real placement defect would produce.
const EPS_ABUT: f32 = 1.0;

/// The "one epsilon left of the seam" offset (logical px). A point at
/// `seam - EPS_HIT` is strictly inside the LEFT child's half-open span and
/// strictly outside the RIGHT child's. Chosen well above any float-rounding
/// noise yet far inside the left child (its width is ~400 px), so the verdict
/// is robust: the left child owns this point unambiguously, the right does
/// not.
const EPS_HIT: f32 = 0.5;

// ── A plain fixed-size leaf (TEST CODE ONLY) ──────────────────────────────
//
// Reports a fixed intrinsic `(width, height)` from `layout`, paints nothing.
// Deliberately NOT a `Spacer`: `Spacer`'s `type_name() == "Spacer"` triggers
// the `flex_helper` flex-grow special-case (`flex_grow: 1.0`) whose cross-axis
// clamp collapses the leaf height to ZERO — leaving no vertical band at the
// seam to hit-test through. A neutral leaf keeps its intrinsic height in a
// non-Stretch Row (mirrors the inline `FixedLeaf` in
// `crates/openapp-widgets/tests/probe_3/probe_p413_cov_layout_row_align_center_production.rs`).
struct FixedLeaf {
    geometry: openapp_widget::GeometryBounds,
    width: f32,
    height: f32,
}

impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp::space::Rect<openapp::space::Committed>,
    ) {
    }
}

impl Widget for FixedLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.width,
            height: self.height,
        }))
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
}

/// Mint a per-test `Runtime` (seeded for isolation under the shared singleton
/// scope). Mirrors the sibling cov probes' `make_runtime`.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Read a widget's bounds rect from the CORRECT accessor
/// (`bounds_for_test_support` — NOT the corrupted `bounds_snapshot_for_test`,
/// DEFECT E). A missing entry is a precondition failure (the rects-out path
/// failed to reach the child), surfaced with a clear diagnostic.
fn bounds_of(
    runtime: &Runtime,
    id: WidgetId,
    role: &str,
    geometry: &openapp_widget::GeometryBounds,
) -> Rect {
    runtime
        .with_geometry_frame_for_test(id, |frame| {
            let local = frame.local_bounds();
            let origin = geometry.to_window(frame, local.origin)?;
            let far = geometry.to_window(
                frame,
                openapp_geo::space::Point::new(
                    local.origin.x + local.size.width,
                    local.origin.y + local.size.height,
                ),
            )?;
            Some(Rect::new(
                origin.x,
                origin.y,
                far.x - origin.x,
                far.y - origin.y,
            ))
        })
        .flatten()
        .unwrap_or_else(|| {
            panic!(
                "P4.13 cov half-open-seam — {role} child (id {id_raw}) has NO entry \
                 in the WidgetBounds sidecar after Runtime::layout({VIEWPORT:?}). \
                 The flex rects-out path did not reach this widget — see \
                 runtime.rs flex rect placement.",
                id_raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=layout × bounds; kind=correctness; mechanism=shared-vertical-seam-x-between-two-real-abutting-flex-Row-siblings-belongs-to-EXACTLY-the-RIGHT-child-(half-open-right-edge-exclusive)-while-seam-minus-eps-belongs-to-the-LEFT-child-resolved-through-Runtime::layout+bounds_for_test_support+test_support::hit_test
#[test]
fn half_open_seam_between_real_flex_siblings_belongs_to_exactly_the_right_child() {
    on_main(|| {
        let scope = openapp_widget::build_arena::paint_build(SignalScope::new);
        scope.run(|| {
            // ── row().gap(0).child(FixedLeaf{W/2,H}).child(FixedLeaf{W/2,H})
            //    — two neutral leaves that tile the gap-0 Row's main axis and
            //    ABUT at the midpoint: left at x ∈ [0, W/2), right at
            //    x ∈ [W/2, W), a single shared vertical seam produced by REAL
            //    layout. Each leaf keeps its intrinsic height H (non-Stretch
            //    Row) so the seam is a vertical band to hit-test through.
            let geometry = openapp_widget::GeometryBounds::default();
            let geometry_right = openapp_widget::GeometryBounds::default();
            let body = openapp_widget::build_arena::paint_build(|| {
                row()
                    .gap(0.0)
                    .child(FixedLeaf {
                        width: LEAF_W,
                        height: LEAF_H,
                        geometry: geometry.clone(),
                    })
                    .child(FixedLeaf {
                        width: LEAF_W,
                        height: LEAF_H,
                        geometry: geometry_right.clone(),
                    })
            });

            let mut runtime = make_runtime(0x4513_05EA);
            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(body));
            runtime.set_root(root_id);
            // Production layout walk: tight root viewport -> Row flex
            // rects-out path -> bounds sidecar.
            runtime.layout(VIEWPORT);

            // ── Resolve the two child ids in declaration order
            //    ([0] LEFT, [1] RIGHT) via the canonical children walk.
            let mut child_ids: Vec<WidgetId> = Vec::new();
            {
                let arena: &WidgetArena = &runtime.arena();
                let root_widget = arena.get(root_id).expect("root Row exists in arena");
                root_widget.children(&mut child_ids);
            }
            assert_eq!(
                child_ids.len(),
                2,
                "P4.13 cov half-open-seam — the Row must register both leaf children \
                 in the arena (post-SA32 register_children walk); found {found}. \
                 If this trips the probe is mis-wired — fix the SETUP.",
                found = child_ids.len(),
            );
            let left_id = child_ids[0];
            let right_id = child_ids[1];

            let left = bounds_of(&runtime, left_id, "left", &geometry);
            let right = bounds_of(&runtime, right_id, "right", &geometry_right);

            // ── PRECONDITION (OBSERVABLE 1) — both children carry positive,
            //    non-degenerate width AND height, and they abut. Without a
            //    real shared seam band the seam test is vacuous.
            assert!(
                left.size.width > EPS_ABUT && right.size.width > EPS_ABUT,
                "P4.13 cov half-open-seam — both children must have positive resolved \
                 WIDTH (a real tiled split happened) so there is a genuine seam to \
                 test.\n\
                   left  rect = {left:?}\n\
                   right rect = {right:?}",
            );
            assert!(
                left.size.height > EPS_ABUT && right.size.height > EPS_ABUT,
                "P4.13 cov half-open-seam — both children must have positive resolved \
                 HEIGHT so the seam is a vertical band with a hit-testable y. (A bare \
                 Spacer would collapse to height 0 — that is why this probe uses a \
                 neutral FixedLeaf.)\n\
                   left  rect = {left:?}\n\
                   right rect = {right:?}",
            );
            let left_right_edge = left.origin.x + left.size.width;
            let abut_delta = (left_right_edge - right.origin.x).abs();
            assert!(
                abut_delta <= EPS_ABUT,
                "P4.13 cov half-open-seam — the two leaves must ABUT: left child's \
                 right edge x must equal the right child's left edge x.\n\
                   left.right     : {left_right_edge} px  (= left.origin.x + left.width)\n\
                   right.origin.x : {right_x} px\n\
                   |delta|        : {abut_delta} px  (eps = {EPS_ABUT})\n\
                   left  rect     : {left:?}\n\
                   right rect     : {right:?}\n\
                 A gap or overlap here means the children do not share a single seam \
                 — the half-open no-double-claim test below would not be on real \
                 abutting siblings. See runtime.rs flex rect placement (gap 0).",
                right_x = right.origin.x,
            );

            // The shared seam x (use the right child's left edge as the
            // canonical seam: half-open contains() keys off origin.x).
            let seam_x = right.origin.x;
            // Mid-y of the row band (both leaves span the same cross-axis
            // band; pick a y strictly inside both so the x verdict is the
            // only variable).
            let mid_y = right.origin.y + right.size.height / 2.0;
            assert!(
                mid_y > left.origin.y
                    && mid_y < left.origin.y + left.size.height
                    && mid_y > right.origin.y
                    && mid_y < right.origin.y + right.size.height,
                "P4.13 cov half-open-seam — chosen mid_y {mid_y} must be strictly \
                 inside BOTH children's cross-axis band so the x-coordinate is the \
                 only variable in the seam verdict.\n\
                   left  rect = {left:?}\n\
                   right rect = {right:?}",
            );

            let arena = runtime.arena();
            let bounds = runtime.bounds_for_test_support();

            // ── OBSERVABLE 2 (LOAD-BEARING) — hit-test AT the seam x resolves
            //    to the RIGHT child (innermost target). The left child's right
            //    edge is EXCLUSIVE; the right child's left edge is INCLUSIVE,
            //    so the seam belongs to the right.
            let at_seam = test_support::hit_test(
                &arena,
                bounds,
                root_id,
                openapp_geo::space::Point::new(seam_x, mid_y),
            );
            let seam_tail = at_seam.last().copied();
            assert_eq!(
                seam_tail,
                Some(right_id),
                "P4.13 cov half-open-seam — the seam point (x = {seam_x}, y = {mid_y}) \
                 must resolve to the RIGHT child (id {right_raw}) as the innermost \
                 hit, NOT the left child (id {left_raw}). The right child's left edge \
                 is inclusive and the left child's right edge is exclusive \
                 (Rect::contains half-open, rect.rs:77).\n\
                   hit path (root-first) : {at_seam:?}\n\
                   left  rect            : {left:?}\n\
                   right rect            : {right:?}\n\
                 A tail of the LEFT child means the right edge was treated as \
                 INCLUSIVE — a half-open violation (new bug). An empty path means \
                 NEITHER child claimed the seam.",
                left_raw = left_id.raw().get(),
                right_raw = right_id.raw().get(),
            );

            // ── OBSERVABLE 4a (NO DOUBLE-CLAIM, seam side) — the seam hit
            //    path must NOT contain the left child at all: the left child
            //    does not even appear on the capture chain for the seam point,
            //    so the seam is claimed by the right child ALONE.
            assert!(
                !at_seam.contains(&left_id),
                "P4.13 cov half-open-seam — the seam point (x = {seam_x}) must NOT be \
                 claimed by the LEFT child (id {left_raw}); its right edge is \
                 exclusive. Both children claiming the seam is a half-open \
                 double-claim violation.\n\
                   hit path : {at_seam:?}",
                left_raw = left_id.raw().get(),
            );

            // ── OBSERVABLE 3 (LOAD-BEARING) — hit-test one epsilon LEFT of
            //    the seam resolves to the LEFT child (innermost target). The
            //    left child owns everything strictly left of the seam.
            let just_left_x = seam_x - EPS_HIT;
            let at_just_left = test_support::hit_test(
                &arena,
                bounds,
                root_id,
                openapp_geo::space::Point::new(just_left_x, mid_y),
            );
            let just_left_tail = at_just_left.last().copied();
            assert_eq!(
                just_left_tail,
                Some(left_id),
                "P4.13 cov half-open-seam — the point one epsilon LEFT of the seam \
                 (x = {just_left_x} = seam {seam_x} - {EPS_HIT}, y = {mid_y}) must \
                 resolve to the LEFT child (id {left_raw}) as the innermost hit, NOT \
                 the right child (id {right_raw}). Everything strictly left of the \
                 seam belongs to the left child.\n\
                   hit path (root-first) : {at_just_left:?}\n\
                   left  rect            : {left:?}\n\
                   right rect            : {right:?}",
                left_raw = left_id.raw().get(),
                right_raw = right_id.raw().get(),
            );

            // ── OBSERVABLE 4b (NO DOUBLE-CLAIM, just-left side) — the
            //    just-left hit path must NOT contain the right child: the
            //    right child's left edge is the seam, so a point strictly left
            //    of it is outside the right child entirely.
            assert!(
                !at_just_left.contains(&right_id),
                "P4.13 cov half-open-seam — the point one epsilon left of the seam \
                 (x = {just_left_x}) must NOT be claimed by the RIGHT child \
                 (id {right_raw}); it lies strictly left of the right child's left \
                 edge ({seam_x}).\n\
                   hit path : {at_just_left:?}",
                right_raw = right_id.raw().get(),
            );
        });
    });
}
