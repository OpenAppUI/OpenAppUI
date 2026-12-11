//! Phase 4.13 COVERAGE probe — **layout/layout** cross-axis center
//! through the **production Runtime path** (POSITIVE-PATH correctness).
//!
//! # Why this probe exists (the gap it fills)
//!
//! The existing cross-axis-center witness
//! (`crates/openapp-widgets/tests/misc_20/column_row_layout.rs` —
//! `row_align_items_center_centers_short_children`) asserts the correct
//! centering BUT only at the TEST-SUPPORT helper level: it routes the
//! `Row` through `common::lay_out_row` →
//! `Row::compute_with_child_rects_for_test`
//! (`crates/openapp-widgets/src/row.rs`), a `#[cfg(any(test,
//! feature = "__test-support"))]` shim that builds a throwaway
//! `taffy::TaffyTree` and reads child rects directly out of the flex
//! compute. It NEVER drives the real frame path
//! (`Runtime::layout` → arena walk → `WidgetBounds` sidecar), so the
//! PRODUCTION cross-axis-center placement — the geometry hit-test and
//! paint actually consume — is unwitnessed.
//!
//! This probe closes that gap: it builds `row().align(AlignItems::
//! Center)` with one TALL + one SHORT leaf through the public widget
//! API, drives it through `Runtime::layout(viewport)`
//! (`crates/openapp-widget/src/runtime.rs::layout`, which lays the root
//! out with `BoxConstraints::tight(viewport)`), and reads the STORED
//! per-child rects back through the CANONICAL test accessor
//! `Runtime::bounds_for_test_support().get(id)`
//! (`crates/openapp-widget/src/runtime.rs::bounds_for_test_support`).
//! Per Phase-4.13 ground-truth Defect E, this is the ONLY accessor that
//! returns the real flex-child bounds keyed by the widget ids the arena
//! walk recorded (the other accessor, `bounds_snapshot_for_test`,
//! enumerates synthetic `widget_to_node` keys and would MISS them).
//!
//! # The meaningful, band-aid-immune observable
//!
//! Cross-axis (vertical) `AlignItems::Center` must place a SHORT child
//! so its vertical CENTER coincides with the TALL child's vertical
//! center — i.e. both children share the same cross-axis midline. This
//! probe asserts, on the STORED production bounds:
//!
//!   (1) `short.center_y ≈ tall.center_y`  (centering correctness), AND
//!   (2) the short child is actually SHIFTED DOWN by centering —
//!       `short.origin.y` is meaningfully > 0 — which a `Start`-aligned
//!       row would NOT do (origin.y == 0). This makes the GREEN
//!       non-vacuous: a regression to top-alignment FAILS (2), and a
//!       regression that mis-centers FAILS (1).
//!
//! Assertion (2) is what makes (1) non-trivially-true: if both children
//! degenerated to origin.y = 0 (no centering at all) the centers would
//! still be unequal (tall.center_y = tall/2, short.center_y = short/2),
//! so (1) alone already discriminates; (2) additionally pins that the
//! placement is a genuine center shift, not a coincidence.
//!
//! # Expected outcome
//!
//! GREEN if production cross-axis center works (the helper-level test is
//! already GREEN, so the feature itself is correct; this probe proves it
//! survives the full Runtime frame path). If it FAILS, that is a NEW,
//! honest RED witness that the production path mis-places cross-axis-
//! centered children even though the __test-support helper does not — a
//! genuine divergence beyond the known defect set. Either way the probe
//! is a legitimate committed witness; no production code is touched.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{test_support::WidgetBounds, PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::row;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
//
// The Runtime + arena machinery is `!Send`/thread-affine; every body
// runs on ONE dedicated worker thread. Same shape as
// `tests/probe_p413_text_bounds_store.rs` /
// `tests/seam_layout_to_bounds.rs`.

use openapp_widgets_testkit::on_main;

// ── A plain fixed-size leaf (TEST CODE ONLY) ──────────────────────────
//
// Mirrors `openapp-widgets/tests/common/mod.rs::TestBox`: reports a
// fixed intrinsic size from `layout`, paints nothing. Defined inline
// because that helper lives in a test-only module not exported from the
// library crate. Deliberately NOT a `Spacer` — `Spacer`'s
// `type_name() == "Spacer"` triggers `flex_helper`'s flex-grow special-
// casing (`flex_grow: 1.0`), which would distort the very cross-axis
// geometry under test. A neutral leaf isolates the AlignItems::Center
// behavior.
struct FixedLeaf {
    width: f32,
    height: f32,
}

impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FixedLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
    // P4.15.14-a — Class-1 fixture mirror (the `TestBox`/`deep_dirty`
    // precedent): the fixture leaf gains the first-class intrinsic style
    // source so the connected solve sizes it to its declared (w, h) in
    // both worlds (a hook-less leaf collapses to 0×0 under the
    // capture-fallback retirement — the "TALL child height got 0.000px"
    // precondition trip). `Renderable::layout` is UNCHANGED.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.width,
            height: self.height,
        }))
    }
}

// Probe geometry. The viewport is tall enough that the TALL leaf fits
// with vertical slack on both sides, so centering visibly shifts BOTH
// children inward (origin.y > 0) — making the witness non-vacuous.
const TALL_H: f32 = 120.0;
const SHORT_H: f32 = 20.0;
const LEAF_W: f32 = 50.0;
const VIEWPORT_W: f32 = 800.0;
const VIEWPORT_H: f32 = 200.0;

// Cross-axis assertions don't compound across multiple rounded Taffy
// boundaries; the existing helper-level test uses EPS_CROSS = 1.0. We
// use the same tolerance for the center-equality assertion.
const EPS_CROSS: f32 = 1.0;

/// PROBE — production cross-axis `AlignItems::Center`.
///
/// `row().align(AlignItems::Center)` with a 50×120 TALL leaf and a
/// 50×20 SHORT leaf, driven through `Runtime::layout(800×200)`, then the
/// STORED child bounds read via `bounds_for_test_support().get(id)`.
///
/// Asserts the SHORT child's vertical center coincides with the TALL
/// child's vertical center (centering correctness), and that the SHORT
/// child was genuinely shifted down off the top edge (origin.y > 0),
/// which top-alignment would not do.
#[test]
fn probe_p413_cov_layout_row_align_center_centers_short_child_through_runtime() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Producer's public API: a centered Row, tall then short ─
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let body = runtime.scope_run(|| {
                row()
                    .align(AlignItems::Center)
                    .child(FixedLeaf {
                        width: LEAF_W,
                        height: TALL_H,
                    })
                    .child(FixedLeaf {
                        width: LEAF_W,
                        height: SHORT_H,
                    })
            });

            // ── Consumer's public API: full Runtime frame layout ──────
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: VIEWPORT_W,
                height: VIEWPORT_H,
            });

            // ── Resolve the two child ids from the arena walk ─────────
            let mut child_ids: Vec<WidgetId> = Vec::new();
            {
                let arena = runtime.arena();
                let root_widget = arena.get(root_id).expect("root Row exists in arena");
                root_widget.children(&mut child_ids);
            }
            assert_eq!(
                child_ids.len(),
                2,
                "precondition: the Row should register both leaf children in the \
                 arena (post-SA32 register_children walk). If this trips the \
                 probe is mis-wired — fix the SETUP, not the assertion."
            );

            // ── Post-consumer observable: STORED bounds via the
            //    CANONICAL accessor (NOT bounds_snapshot_for_test, which
            //    would miss real flex-child bounds — Defect E) ─────────
            let bounds: &WidgetBounds = runtime.bounds_for_test_support();
            let tall: Rect = bounds.get(child_ids[0]).unwrap_or_else(|| {
                panic!(
                    "precondition: TALL child (WidgetId={}) has NO stored bounds \
                     after Runtime::layout. The leaf was registered in the arena \
                     but the layout walk never recorded its rect — a setup/Defect-E \
                     condition, not the centering observable this probe targets.",
                    child_ids[0].raw().get()
                )
            });
            let short: Rect = bounds.get(child_ids[1]).unwrap_or_else(|| {
                panic!(
                    "precondition: SHORT child (WidgetId={}) has NO stored bounds \
                     after Runtime::layout (setup/Defect-E condition).",
                    child_ids[1].raw().get()
                )
            });

            // Sanity: the leaves kept their intrinsic cross-axis heights
            // (this Row is NOT Stretch, so heights are the intrinsic
            // 120/20). If they didn't, the center math below would be
            // measuring the wrong thing — surface it as a precondition.
            assert!(
                (tall.size.height - TALL_H).abs() < EPS_CROSS,
                "precondition: TALL child height should be ~{TALL_H}px (intrinsic, \
                 non-Stretch row); got {:.3}px. If this trips, cross-axis sizing \
                 changed and the center assertion's reference is invalid.",
                tall.size.height
            );
            assert!(
                (short.size.height - SHORT_H).abs() < EPS_CROSS,
                "precondition: SHORT child height should be ~{SHORT_H}px; got \
                 {:.3}px.",
                short.size.height
            );

            let tall_center_y = tall.origin.y + tall.size.height / 2.0;
            let short_center_y = short.origin.y + short.size.height / 2.0;

            // ── (1) Centering correctness — the load-bearing observable ─
            //
            // AlignItems::Center makes the SHORT child share the TALL
            // child's vertical midline. Band-aid-immune: a mis-centered
            // placement FAILS here at a measured stored-bounds y.
            assert!(
                (short_center_y - tall_center_y).abs() < EPS_CROSS,
                "[P4.13 cov row-align-center] PRODUCTION cross-axis center is \
                 WRONG: short child's vertical center ({short_center_y:.3}px = \
                 origin.y {:.3} + height/2 {:.3}) does NOT coincide with the tall \
                 child's vertical center ({tall_center_y:.3}px = origin.y {:.3} + \
                 height/2 {:.3}), |delta| = {:.3}px > EPS {EPS_CROSS}. \
                 AlignItems::Center must align both children on the same cross-axis \
                 midline. The __test-support helper \
                 (column_row_layout::row_align_items_center_centers_short_children) \
                 gets this right; if THIS fails the divergence is in the production \
                 Runtime::layout path.",
                short.origin.y,
                short.size.height / 2.0,
                tall.origin.y,
                tall.size.height / 2.0,
                (short_center_y - tall_center_y).abs()
            );

            // ── (2) Non-vacuous guard — centering actually shifted the
            //    short child DOWN off the top edge. A Start-aligned row
            //    would leave origin.y == 0; centering must not. With the
            //    tall leaf (120) shorter than the viewport (200), even
            //    the tall child is inset, so the short child sits well
            //    below y=0. Expected short.origin.y ≈ (cross - short)/2.
            assert!(
                short.origin.y > EPS_CROSS,
                "[P4.13 cov row-align-center] centering did NOT shift the short \
                 child down: origin.y = {:.3}px (≈ 0). Under AlignItems::Center the \
                 short child must be inset from the top by ~(cross - short)/2; an \
                 origin.y of ~0 means the row degenerated to top-alignment (the \
                 placement is NOT centered). This assertion makes (1) non-vacuous.",
                short.origin.y
            );
        });
    })
}
