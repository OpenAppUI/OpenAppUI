//! Phase 4.13 COVERAGE probe — **layout/layout** Row `AlignItems::Stretch`
//! makes every child FILL the cross axis (height == row cross extent),
//! through the **production Runtime path** (POSITIVE-PATH correctness).
//!
//! # Why this probe exists (the gap it fills)
//!
//! The only existing Stretch witness is
//! `crates/openapp-widgets/tests/misc_20/column_row_layout.rs`
//! (`column_align_items_stretch_fills_cross_axis`), and it is narrow on
//! TWO independent axes:
//!
//!   * It covers a **Column** (cross axis = WIDTH), never a **Row**
//!     (cross axis = HEIGHT). The Row→height mapping of
//!     `constrain_child_for_flex` (`crates/openapp-widgets/src/flex_helper.rs`
//!     ~:431-436, the `FlexDirection::Row` Stretch branch that pins
//!     `height: parent_c.max.height`) is therefore UNWITNESSED.
//!   * It runs only at the **__test-support helper** level
//!     (`common::lay_out_column` → `Column::compute_with_child_rects_for_test`,
//!     a `#[cfg(any(test, feature = "__test-support"))]` shim over a throwaway
//!     `taffy::TaffyTree`). It NEVER drives the real frame path
//!     (`Runtime::layout` → arena walk → `WidgetBounds` sidecar), so the
//!     PRODUCTION stretched geometry that hit-test and paint actually
//!     consume is unproven.
//!
//! Adjacent Row probes pin the OTHER cross-axis align modes at production
//! Runtime but deliberately exclude Stretch:
//!   * `probe_p413_cov_layout_row_align_center_production.rs` — Center
//!     POSITION (`origin.y`), explicitly with INTRINSIC heights preserved.
//!   * `crates/openapp-widgets/tests/probe_3/probe_p413_cov_layout_row_cross_axis_align_start_height.rs`
//!     — Start: top-align + PRESERVE each intrinsic height (the explicit
//!     "no stretch" contract — the opposite of what THIS probe pins).
//!
//! No prior test pins Row `AlignItems::Stretch` cross-axis HEIGHT at the
//! production Runtime + `bounds_for_test_support` level. This probe closes
//! that gap — the Row analog of the covered Column-Stretch case, at the
//! production frame path (parity with T4 / the Center production probe).
//!
//! # The Taffy-Stretch-on-a-definite-leaf caveat (per the card)
//!
//! The existing column-stretch test warns that under Stretch the child's
//! cross-axis size resolves to the parent's DEFINITE cross constraint, not
//! to an intrinsic. At the production Runtime the root Row is laid out with
//! a TIGHT viewport constraint
//! (`crates/openapp-widget/src/runtime.rs::layout` →
//! `BoxConstraints { min == max == viewport }`), and the Row's connected solve
//! (`crates/openapp-widgets/src/row.rs` ~:307-310) rebuilds that as
//! `parent_c { min == max == parent_size }`. So
//! `constrain_child_for_flex` pins each Stretch child's height to
//! `parent_c.max.height` — i.e. the row's RESOLVED CROSS EXTENT, which
//! under the definite root constraint is the viewport height itself, NOT
//! the tallest-sibling height. This probe therefore asserts against the
//! **resolved cross extent read back from the root Row's OWN stored
//! bounds** (`bounds_for_test_support().get(root_id).size.height`) — not a
//! hardcoded number — exactly as the card directs.
//!
//! # The meaningful, band-aid-immune observable
//!
//! Build `row().align(AlignItems::Stretch)` with one TALL (50×120) and one
//! SHORT (50×20) leaf, drive `Runtime::layout(800×200)`, read the STORED
//! per-child rects via the CANONICAL accessor
//! `Runtime::bounds_for_test_support().get(id)` (Defect E: the ONLY
//! accessor that returns real flex-child bounds; `bounds_snapshot_for_test`
//! enumerates synthetic `widget_to_node` keys and MISSES them), and assert:
//!
//!   (1) BOTH children's `size.height` ≈ the row's resolved cross extent
//!       (the root Row's own stored height) — every child FILLS the cross
//!       axis, the load-bearing Stretch correctness observable.
//!   (2) The SHORT child's height is stretched FAR beyond its intrinsic
//!       (`short.size.height` ≫ `SHORT_H == 20`; we require it grew by at
//!       least 4× to a value well above the tall sibling's intrinsic 120) —
//!       this makes (1) NON-VACUOUS: a `Start` regression (or any "preserve
//!       intrinsic" branch) would leave the short child at ~20 and FAIL
//!       here, while the Start probe's "heights stay distinct" contract
//!       would also be violated. A regression that mis-mapped Row→width
//!       (the Column branch) would leave the height intrinsic and FAIL.
//!   (3) The two children now share ONE uniform height (within EPS) — under
//!       Stretch their intrinsic 120 vs 20 delta is ERASED. This directly
//!       contrasts the Start probe's "heights remain distinct by the
//!       intrinsic delta", so the same tree under the two align modes is
//!       provably discriminated.
//!
//! # Expected outcome
//!
//! GREEN — Column Stretch is already GREEN at the helper level (the feature
//! works) and the Row branch is symmetric; this probe proves the Row branch
//! survives the full production frame path. If it FAILS it is a NEW, honest
//! RED witness that Row cross-axis Stretch mis-sizes children at the
//! production Runtime even though the Column helper does not — a genuine
//! divergence beyond the known defect set. Either way the probe is a
//! legitimate committed witness; NO production code is touched.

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
// The Runtime + arena machinery is `!Send`/thread-affine; every body runs
// on ONE dedicated worker thread. Same shape as the sibling
// `probe_p413_cov_layout_row_align_center_production.rs`.

use openapp_widgets_testkit::on_main;

// ── A plain fixed-size leaf (TEST CODE ONLY) ──────────────────────────
//
// Mirrors `openapp-widgets/tests/common/mod.rs::TestBox` and the sibling
// Center probe's `FixedLeaf`: reports a fixed intrinsic size from
// `layout`, paints nothing. Deliberately NOT a `Spacer` — `Spacer`'s
// `type_name() == "Spacer"` triggers `flex_helper`'s flex-grow special-
// casing AND its `is_spacer` Stretch bypass (the Spacer leaf is pinned to
// (0,0), NOT stretched), which would defeat the very cross-axis stretch
// under test. A neutral leaf isolates the `AlignItems::Stretch` behavior.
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
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.width,
            height: self.height,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
}

// Probe geometry. Two leaves of DISTINCT intrinsic heights (120 vs 20) so
// a "preserve intrinsic" regression keeps them distinct and small; under
// Stretch both must grow to the cross extent. The viewport height (200)
// exceeds the tall leaf's intrinsic (120), so a correct Stretch makes BOTH
// children TALLER than their intrinsics — the strongest non-vacuous signal.
const TALL_H: f32 = 120.0;
const SHORT_H: f32 = 20.0;
const LEAF_W: f32 = 50.0;
const VIEWPORT_W: f32 = 800.0;
const VIEWPORT_H: f32 = 200.0;

// Taffy rounds to whole pixels by default; sub-pixel drift across the
// layout chain is not user-observable. EPS is far below both the stretch
// signal (short grows 20 → ~200, a ~180 px swing) and the uniform-height
// signal (the 100 px intrinsic delta collapses to ~0).
const EPS: f32 = 1.0;

/// PROBE — production cross-axis `AlignItems::Stretch`.
///
/// `row().align(AlignItems::Stretch)` with a 50×120 TALL leaf and a 50×20
/// SHORT leaf, driven through `Runtime::layout(800×200)`, then the STORED
/// child bounds read via `bounds_for_test_support().get(id)`.
///
/// Asserts every child's height fills the row's RESOLVED cross extent (read
/// from the root Row's own stored height), that the short child was
/// genuinely stretched far beyond its intrinsic (non-vacuous), and that the
/// two children now share one uniform height (the intrinsic delta erased).
#[test]
fn probe_p413_cov_layout_row_align_stretch_fills_cross_axis_through_runtime() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Producer's public API: a Stretch Row, tall then short ──
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let body = runtime.scope_run(|| {
                row()
                    .align(AlignItems::Stretch)
                    .child(FixedLeaf {
                        width: LEAF_W,
                        height: TALL_H,
                    })
                    .child(FixedLeaf {
                        width: LEAF_W,
                        height: SHORT_H,
                    })
            });

            // ── Consumer's public API: full Runtime frame layout ───────
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: VIEWPORT_W,
                height: VIEWPORT_H,
            });

            // ── Resolve the two child ids from the arena walk ──────────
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

            // ── Post-consumer observable: STORED bounds via the CANONICAL
            //    accessor (Defect E: NOT bounds_snapshot_for_test) ───────
            let bounds: &WidgetBounds = runtime.bounds_for_test_support();

            // The row's RESOLVED cross extent — read from the root Row's
            // OWN stored bounds, per the card's "assert against the
            // resolved cross extent, not a fixed number" directive.
            let row_rect: Rect = bounds.get(root_id).unwrap_or_else(|| {
                panic!(
                    "precondition: root Row (WidgetId={}) has NO stored bounds \
                     after Runtime::layout — cannot read the resolved cross extent.",
                    root_id.raw().get()
                )
            });
            let cross_extent = row_rect.size.height;

            let tall: Rect = bounds.get(child_ids[0]).unwrap_or_else(|| {
                panic!(
                    "precondition: TALL child (WidgetId={}) has NO stored bounds \
                     after Runtime::layout (setup/Defect-E condition).",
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

            // Sanity: the resolved cross extent must be a real, positive,
            // sensible value (the definite viewport height under the tight
            // root constraint). If it degenerated the height assertions
            // below would measure the wrong reference — surface it.
            assert!(
                cross_extent > TALL_H - EPS,
                "precondition: row resolved cross extent ({cross_extent:.3}px) is \
                 not greater than the tall child's intrinsic ({TALL_H}px). Under \
                 the tight root viewport ({VIEWPORT_H}px) the cross extent should \
                 be the definite viewport height; a smaller value means the cross \
                 axis was squeezed and the stretch reference is invalid."
            );

            // ── (1) Stretch correctness — EVERY child FILLS the cross axis.
            //
            // Band-aid-immune: both children's resolved height must equal
            // the row's resolved cross extent. A child that kept its
            // intrinsic (no stretch) FAILS here at a measured stored-bounds
            // height.
            for (label, rect) in [("tall(50x120)", tall), ("short(50x20)", short)] {
                assert!(
                    (rect.size.height - cross_extent).abs() < EPS,
                    "[P4.13 cov row-align-stretch] PRODUCTION cross-axis Stretch is \
                     WRONG: child {label:?} did NOT fill the cross axis — its \
                     resolved height ({h:.3}px) does NOT match the row's resolved \
                     cross extent ({cross_extent:.3}px), |delta| = {d:.3}px > EPS \
                     {EPS}. AlignItems::Stretch must size every child's cross-axis \
                     (height) to the container cross extent (see flex_helper.rs \
                     constrain_child_for_flex FlexDirection::Row Stretch branch). \
                     The Column-Stretch helper test gets the analog right; if THIS \
                     fails the divergence is in the production Runtime::layout Row \
                     path (record RED; do NOT fix).",
                    h = rect.size.height,
                    d = (rect.size.height - cross_extent).abs(),
                );
            }

            // ── (2) Non-vacuous guard — the SHORT child was genuinely
            //    STRETCHED far beyond its intrinsic. A `Start` (or any
            //    "preserve intrinsic") regression leaves it at ~20; we
            //    demand it grew to at least 4× its intrinsic AND above the
            //    tall sibling's intrinsic, which only a real cross-axis
            //    stretch to the (>120) viewport extent can satisfy. A
            //    Row→width mis-mapping (the Column branch) would also leave
            //    the height intrinsic and FAIL here.
            // (`> TALL_H` subsumes `> 4×SHORT_H`: 120 > 80 — the single
            // comparison is the logically-identical form of the documented
            // "4× AND above the tall sibling" demand; clippy
            // `redundant_comparisons` deny-level, P4.15.14-a2 lint pass.)
            assert!(
                short.size.height > TALL_H,
                "[P4.13 cov row-align-stretch] the SHORT child was NOT stretched: \
                 resolved height = {h:.3}px (intrinsic {SHORT_H}px). Under \
                 AlignItems::Stretch it must grow to the row cross extent \
                 ({cross_extent:.3}px), well past both 4×{SHORT_H} and the tall \
                 sibling's {TALL_H}px. A height near {SHORT_H} means the row \
                 degenerated to a preserve-intrinsic (Start-like) placement — this \
                 assertion makes (1) non-vacuous.",
                h = short.size.height,
            );

            // ── (3) Discriminator vs Start — the two children now share
            //    ONE uniform height; their 120-vs-20 intrinsic delta is
            //    ERASED. The Row-Start probe asserts the OPPOSITE (heights
            //    stay distinct by the intrinsic delta), so the same tree
            //    under the two align modes is provably discriminated. A
            //    regression that stretched only one child (or neither)
            //    leaves a non-zero delta and FAILS.
            let delta = (tall.size.height - short.size.height).abs();
            assert!(
                delta < EPS,
                "[P4.13 cov row-align-stretch] the two children do NOT share one \
                 uniform stretched height: tall={t:.3}px, short={s:.3}px, \
                 |delta|={delta:.3}px > EPS {EPS}. Under Stretch the intrinsic \
                 120-vs-20 delta must collapse to ~0 (both fill the cross extent). \
                 A surviving delta means stretch did not apply uniformly — the \
                 direct contrast to the Row-Start probe's preserved delta (record \
                 RED; do NOT fix).",
                t = tall.size.height,
                s = short.size.height,
            );
        });
    })
}
