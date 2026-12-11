#![allow(clippy::assertions_on_constants)] // intentional compile-time precondition guards on test constants
//! # Phase 6.6 AIRTIGHT — sizing-builder FOOTGUN regression witnesses
//!
//! Band-aid-immune behavioral pins for the two sizing-builder footguns the
//! Wave-1 hunt confirmed on the A5/A6 `Sizable` sweep. Every observable is the
//! SOLVED absolute `Rect` read back from the production `WidgetBounds` sidecar
//! (`Runtime::bounds_for_test_support()`) — the very map paint / hit-test
//! consume — never a return value, a source-string grep, or a trace.
//!
//! ## SWEEP-03 [P3] — `CustomPaint::width()/.height()` must not be silently
//!    nullified by the intrinsic `min == max == self.size` clamp.
//!
//! `CustomPaint` layers a bespoke intrinsic FIXED clamp
//! (`min_* == max_* == Dimension::Px(self.size)`) UNDER the `Sizable`-declared
//! overlay. Pre-fix, the clamp's `max_*` fallback ceilinged a declared
//! `.width(120)` back down to `self.size.width` (80) — so `.width(120)` on an
//! 80×80 box solved to 80, while the sibling `.min_width(120).max_width(120)`
//! (which OVERWRITES the fallback) solved to 120: same widget, sibling builders,
//! OPPOSITE outcome, and the widget's own doc claimed `.width()` "still flows."
//! The fix gates the per-axis intrinsic clamp on the corresponding declared
//! width/height being UNSET, so a user `.width()`/`.height()` suppresses the
//! intrinsic ceiling on that axis and resolves to the declared value, at PARITY
//! with `.min/.max`. When NO size builder is called, the intrinsic clamp is
//! unchanged (the box still resolves to `self.size`), keeping
//! `behav_p66_custompaint_invokes_closure_and_sizes_via_layout_style`'s
//! layout_style pins GREEN.
//!
//! AP#18: reverting the per-axis gate (restoring the unconditional
//! `.or(Some(Px(self.size.*)))` fallback) re-ceilings `.width(120)` to 80 →
//! `custompaint_declared_width_overrides_intrinsic_clamp` re-REDs.
//!
//! ## SWEEP-02 [P2] — Sidebar `.width()` (outer frame) vs `.resizable_width()`
//!    (inner content) are TWO DISTINCT, complementary effective axes.
//!
//! The A5 rename + A6 `Sizable` sweep gave `Sidebar` BOTH an inherited
//! `Sizable::width(Dimension)` AND an inherent `resizable_width(Signal)`. The
//! sibling SWEEP-01 shadow-sizing fix (which made the `C::StructuralContainer`
//! arm honor `node_sizing`) made the inherited `.width()` LIVE — it now sets the
//! Sidebar's OUTER structural box. `resizable_width(Signal)` drives the INNER
//! reactive content panel's target-width. They are complementary, NOT redundant:
//! `.width(280)` → outer frame 280 wide; `.resizable_width(160)` → inner content
//! panel 160 wide; both at once → outer 280, inner 160. This witness pins that
//! contract so the now-LIVE `.width()` cannot silently regress back to a no-op
//! (which is what the footgun WAS before SWEEP-01), and so the
//! distinct-effective-axes contract documented on the builders is enforced.
//!
//! AP#18: reverting the SWEEP-01 `C::StructuralContainer` `node_sizing` override
//! drops `.width(280)` back to a viewport-fill (800) → the outer-box assertion
//! re-REDs (this witness also guards that sibling fix from regressing the
//! Sidebar surface specifically).
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --test behav_p66_airtight_footguns
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{Runtime, Sizable};
use openapp_widgets::{custom_paint, sidebar, SidebarPosition};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tolerance for floating-point `Rect` comparisons (logical px). Every fixture
/// is even-integral; taffy's whole-pixel rounding is the identity, so a 0.5 px
/// window never admits a real regression (the divergences under test are ≥ 40 px).
const EPS: f32 = 0.5;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

/// Read a widget's resolved ABSOLUTE rect from the production `WidgetBounds`
/// sidecar — the same map paint / hit-test consume.
fn bounds_of(rt: &Runtime, id: WidgetId, label: &str) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "p66 footgun seam — node `{label}` (id {raw}) has NO entry in the \
             WidgetBounds sidecar after Runtime::layout(...). The connected solve \
             did not reach this widget (precondition failure, not the size observable).",
            raw = id.raw().get(),
        )
    })
}

// ════════════════════════════════════════════════════════════════════════════
// SWEEP-03 — CustomPaint `.width()`/`.height()` override the intrinsic clamp.
// ════════════════════════════════════════════════════════════════════════════

/// `custom_paint(Size{80,80}, _).width(Px(120))` mounted as the `Runtime` root
/// must SOLVE to width 120 (the declared preferred size), NOT be re-ceilinged to
/// the intrinsic 80 by the `max_* == self.size` fallback. The HEIGHT axis (no
/// `.height()` call) keeps its intrinsic 80 — proving the gate is PER-AXIS.
///
/// Band-aid-immunity: the witness pins width ≈ 120 AND height ≈ 80 (the
/// un-overridden axis still clamps to intrinsic), so a fix that simply DROPPED
/// the intrinsic clamp entirely (making height resolve to the 600 viewport or
/// some content size) would also fail. Only the per-axis gate produces 120×80.
#[test]
fn custompaint_declared_width_overrides_intrinsic_clamp() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const INTRINSIC: f32 = 80.0;
            const DECL_W: f32 = 120.0;
            const VIEW: Size = Size {
                width: 600.0,
                height: 400.0,
            };

            // Precondition: the declared width is ABOVE the intrinsic size, so a
            // re-ceiling to intrinsic is observable (120 → 80 is a 40 px drop).
            assert!(
                DECL_W > INTRINSIC + EPS,
                "p66 PRECONDITION — declared width ({DECL_W}) must exceed the \
                 intrinsic size ({INTRINSIC}) so the intrinsic ceiling is observable.",
            );

            let view = custom_paint(
                Size {
                    width: INTRINSIC,
                    height: INTRINSIC,
                },
                |_p: &mut openapp_paint::LocalPaintScope<'_>, _s| {},
            )
            .width(Dimension::Px(DECL_W));

            let mut rt = make_runtime(0x66_F3_01);
            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);
            let rect = bounds_of(&rt, root, "custompaint-declared-width");

            // ── OBSERVABLE — the declared width resolves to 120, NOT the
            //    intrinsic 80 (the pre-fix re-ceiling).
            assert!(
                (rect.size.width - DECL_W).abs() <= EPS,
                "p66 SWEEP-03 — `.width({DECL_W})` on a {INTRINSIC}×{INTRINSIC} \
                 CustomPaint must SOLVE to {DECL_W}, not be re-ceilinged to the \
                 intrinsic {INTRINSIC} by the `max_width == self.size` fallback. \
                 A measured ~{INTRINSIC} means the intrinsic clamp still nullified \
                 the declared width. rect = {rect:?}",
            );

            // ── PER-AXIS — the un-overridden HEIGHT axis still clamps to its
            //    intrinsic 80 (a fix that nuked the clamp wholesale would diverge).
            assert!(
                (rect.size.height - INTRINSIC).abs() <= EPS,
                "p66 SWEEP-03 (per-axis) — the un-declared HEIGHT axis must keep \
                 its intrinsic {INTRINSIC} clamp (only the declared WIDTH axis is \
                 freed). A divergence means the intrinsic clamp was dropped \
                 wholesale instead of gated per-axis. rect = {rect:?}",
            );
        });
    });
}

/// PARITY sibling — `.width(120)` and `.min_width(120).max_width(120)` on the
/// SAME intrinsic-80 CustomPaint must resolve to the SAME width (120). Pre-fix
/// these diverged (80 vs 120) — the defining inconsistency of SWEEP-03.
#[test]
fn custompaint_width_parity_with_minmax_width() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const INTRINSIC: f32 = 80.0;
            const DECL: f32 = 120.0;
            const VIEW: Size = Size {
                width: 600.0,
                height: 400.0,
            };

            // (a) declared via `.width()`.
            let via_width = custom_paint(
                Size {
                    width: INTRINSIC,
                    height: INTRINSIC,
                },
                |_p: &mut openapp_paint::LocalPaintScope<'_>, _s| {},
            )
            .width(Dimension::Px(DECL));
            let mut rt_a = make_runtime(0x66_F3_02);
            let (root_a, _h) = rt_a.insert_dyn_scoped(Box::new(via_width));
            rt_a.set_root(root_a);
            rt_a.layout(VIEW);
            let w_a = bounds_of(&rt_a, root_a, "custompaint-via-width").size.width;

            // (b) declared via `.min_width().max_width()`.
            let via_minmax = custom_paint(
                Size {
                    width: INTRINSIC,
                    height: INTRINSIC,
                },
                |_p: &mut openapp_paint::LocalPaintScope<'_>, _s| {},
            )
            .min_width(Dimension::Px(DECL))
            .max_width(Dimension::Px(DECL));
            let mut rt_b = make_runtime(0x66_F3_03);
            let (root_b, _h) = rt_b.insert_dyn_scoped(Box::new(via_minmax));
            rt_b.set_root(root_b);
            rt_b.layout(VIEW);
            let w_b = bounds_of(&rt_b, root_b, "custompaint-via-minmax")
                .size
                .width;

            // Both resolve to the declared 120 — and to EACH OTHER (parity).
            assert!(
                (w_a - DECL).abs() <= EPS && (w_b - DECL).abs() <= EPS,
                "p66 SWEEP-03 parity — `.width({DECL})` solved {w_a} and \
                 `.min/.max_width({DECL})` solved {w_b}; BOTH must be {DECL}. \
                 Pre-fix `.width()` re-ceilinged to the intrinsic 80 while \
                 `.min/.max` was honored — the sibling-builder inconsistency.",
            );
            assert!(
                (w_a - w_b).abs() <= EPS,
                "p66 SWEEP-03 parity — sibling builders on the SAME widget must \
                 resolve to the SAME width; got `.width()`={w_a}, `.min/.max`={w_b}.",
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// SWEEP-02 — Sidebar `.width()` (outer frame) and `.resizable_width()` (inner
// content) are two DISTINCT, complementary effective axes.
// ════════════════════════════════════════════════════════════════════════════

/// The inherited `Sizable::width(Dimension)` sets the Sidebar's OUTER structural
/// box; `resizable_width(Signal)` sets the INNER content panel's target-width.
/// Both are effective, on DIFFERENT targets — the documented contract that
/// resolves the A5/A6 name-collision footgun (pre-SWEEP-01 `.width()` was a
/// silent no-op; this pins it LIVE and distinct from `resizable_width`).
#[test]
fn sidebar_outer_width_and_resizable_inner_width_are_distinct_axes() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const OUTER_W: f32 = 280.0;
            const INNER_W: f32 = 160.0;
            const VIEW: Size = Size {
                width: 800.0,
                height: 600.0,
            };

            // Precondition for non-vacuity: outer ≠ inner ≠ viewport-fill, so each
            // observable is distinguishable from the others and from a no-op fill.
            assert!(
                (OUTER_W - INNER_W).abs() > EPS
                    && OUTER_W + EPS < VIEW.width
                    && INNER_W + EPS < VIEW.width,
                "p66 PRECONDITION — outer ({OUTER_W}), inner ({INNER_W}), and \
                 viewport ({vw}) must be mutually distinct so each axis is \
                 observable.",
                vw = VIEW.width,
            );

            let mut rt = make_runtime(0x66_F2_01);
            let view = rt.scope_run(|| {
                sidebar(test_box(50.0, 40.0))
                    .position(SidebarPosition::Leading)
                    .visible(Signal::new(true))
                    .width(Dimension::Px(OUTER_W))
                    .resizable_width(Signal::new(INNER_W))
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            // OUTER structural box — driven by the inherited `Sizable::width`.
            let outer = bounds_of(&rt, root, "sidebar-outer");
            assert!(
                (outer.size.width - OUTER_W).abs() <= EPS,
                "p66 SWEEP-02 — inherited `Sizable::width({OUTER_W})` must set the \
                 Sidebar's OUTER structural box width to {OUTER_W}, not the {vw} px \
                 viewport-fill. A measured ~{vw} means `.width()` is a silent no-op \
                 (the pre-SWEEP-01 footgun regressed). rect = {outer:?}",
                vw = VIEW.width,
            );

            // INNER content panel — driven by `resizable_width`. Read the migrated
            // content child via the canonical `Widget::children` enumeration.
            let mut kids: Vec<WidgetId> = Vec::new();
            if let Some(w) = rt.arena().get(root) {
                w.children(&mut kids);
            }
            let inner_id = *kids.first().expect(
                "p66 SWEEP-02 — the Sidebar must expose its migrated content child \
                 via Widget::children() after layout (arena-reachability contract).",
            );
            let inner = bounds_of(&rt, inner_id, "sidebar-inner-content");
            assert!(
                (inner.size.width - INNER_W).abs() <= EPS,
                "p66 SWEEP-02 — `resizable_width({INNER_W})` must set the INNER \
                 content panel's target-width to {INNER_W}, a DISTINCT axis from \
                 the outer `.width()`. Got inner width {iw}. rect = {inner:?}",
                iw = inner.size.width,
            );

            // The two axes are GENUINELY DISTINCT — outer ≠ inner.
            assert!(
                (outer.size.width - inner.size.width).abs() > EPS,
                "p66 SWEEP-02 — the outer frame ({ow}) and inner content ({iw}) \
                 widths must be DISTINCT effective axes (the footgun-resolving \
                 contract). Equal widths would mean one builder is dead or they \
                 collapsed to one target.",
                ow = outer.size.width,
                iw = inner.size.width,
            );
        });
    });
}
