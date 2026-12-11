//! **hscroll-D1 acceptance witness — 2D WHEEL INPUT (both axes advance,
//! clamped per axis).**
//!
//! RED-FIRST witness for the reshaped-D1 §3.9 input contract: "Mouse wheel →
//! `controller.scroll_by(Point { x: delta_x, y: delta_y })`, clamped per
//! axis." At HEAD the `UiEvent::Scroll` arm in `ScrollArea::handle`
//! (`scroll.rs` ~771) is vertical-only — it pattern-binds `delta_x: _` and
//! advances ONLY `offset.y` via `set_offset_y` (which forces `offset.x =
//! cur.x`, leaving X untouched). So a wheel event carrying BOTH a +x and a +y
//! delta advances Y but NEVER X.
//!
//! # What it pins (real input path, band-aid-immune)
//!
//! Drive the full production loop through `Runtime::tick(&[scroll], viewport,
//! painter)`: tick hit-tests the scroll position into the registered
//! ScrollArea and dispatches the wheel to its `handle`. The content is wider
//! AND taller than the viewport (so both axes have range — guarded by the
//! layout fix, mirrored by the LAYOUT-RANGE witness). After one wheel notch
//! with `delta_x = +120, delta_y = +120`, BOTH `offset.x` and `offset.y`
//! must be positive. A second, deliberately HUGE notch must clamp each axis
//! independently to its own `max` (proving per-axis clamping, not a shared
//! scalar).
//!
//! # Fixture note — this witness isolates the INPUT arm
//!
//! `BigLeaf` reports a fixed wide+tall natural extent (it ignores its width
//! constraint), so `max_x > 0` even at HEAD — i.e. the X axis already HAS
//! layout range here. The only variable this witness exercises is whether the
//! WHEEL arm advances `offset.x`. The layout-level X-range unblock (the
//! cross-axis-pin retirement) is pinned separately + behaviorally by
//! `hscroll_d1_layout_range`.
//!
//! # Why this is RED at the pre-change HEAD (for the RIGHT reason)
//!
//! At HEAD the `UiEvent::Scroll` arm pattern-binds `delta_x: _` and advances
//! ONLY `offset.y` (via `set_offset_y`, which forces `offset.x = cur.x`). So a
//! wheel notch carrying `delta_x = +120` leaves `offset.x == 0`. ASSERT-X
//! fails. ASSERT-Y is vacuity-positive at HEAD (vertical already works) — it
//! guards against a "fix" that breaks vertical while adding horizontal. The
//! witness GREENS only when the wheel arm becomes
//! `controller.scroll_by(Point { x: delta_x, y: delta_y })`, clamped per
//! axis.
//!
//! # Mutation resistance
//!
//! - Drop the X wiring (revert to `delta_x: _` / `set_offset_y`) → ASSERT-X
//!   RED.
//! - Drop the Y wiring → ASSERT-Y RED (the vacuity/no-regression leg).
//! - Use a single shared clamp (clamp both axes by `max_y`, say) → the
//!   per-axis clamp assertions (offset.x lands at max_x, offset.y at max_y,
//!   max_x ≠ max_y by construction) RED.
//!
//! Run (single named target only):
//! ```text
//! CARGO_TARGET_DIR=/tmp/openapp-tgt-hscroll \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test hscroll_d1_wheel_2d_input
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, UiEvent, Widget};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Intrinsically wide+tall leaf (natural extent reported verbatim, NOT
/// constrained to the incoming max). Asymmetric on purpose so `max_x !=
/// max_y`, which lets the per-axis clamp be distinguished from a shared
/// scalar.
struct BigLeaf {
    natural: Size,
}

impl Renderable for BigLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}

impl Widget for BigLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.natural))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BigLeaf"
    }
}

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 300.0,
};
// Asymmetric natural extent → max_x = 1000-200 = 800, max_y = 900-300 = 600.
const NATURAL: Size = Size {
    width: 1000.0,
    height: 900.0,
};

/// A throwaway raster painter so `tick`'s paint pass has somewhere to draw
/// (we inspect the controller offset, not pixels, in this witness).
fn fresh_painter() -> openapp_paint::SkiaPainter<'static> {
    let info =
        skia_safe::ImageInfo::new_n32_premul((VIEWPORT.width as i32, VIEWPORT.height as i32), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    openapp_paint::test_support::build_test_painter(surface)
}

#[test]
fn wheel_with_x_and_y_deltas_advances_both_axes_clamped_per_axis() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();
            // scroll opt-in flip (§3.9): the wheel-X gate + X range now
            // require opt-in — this 2D wheel witness requests it explicitly.
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0xD1_00_02).unwrap()));
            let area = runtime.scope_run(|| {
                scroll_area(BigLeaf { natural: NATURAL })
                    .with_controller(controller)
                    .horizontal(true)
            });

            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);

            // Warmup tick — layout + paint populate viewport_size,
            // content_size, and last_bounds so the hit-test + offset clamp are
            // live for the next event.
            {
                let mut p = fresh_painter();
                runtime.tick(&[], VIEWPORT, &mut p);
            }

            // PRE: both offsets at 0.
            let pre = observer.offset_signal().get();
            assert_eq!(
                (pre.x, pre.y),
                (0.0, 0.0),
                "PRE: offset must be (0,0) before any wheel event; got {:?}",
                pre
            );

            // One modest 2D wheel notch at the viewport centroid (deep inside
            // the registered ScrollArea so the hit-test routes it there).
            // Positive delta_x = right, positive delta_y = down (per
            // openapp-platform/src/event.rs Scroll doc).
            {
                let mut p = fresh_painter();
                runtime.tick(
                    &[UiEvent::Scroll {
                        phase: openapp_platform::ScrollPhase::Moved,
                        pos: Point::new(VIEWPORT.width / 2.0, VIEWPORT.height / 2.0),
                        delta_x: 120.0,
                        delta_y: 120.0,
                        modifiers: Default::default(),
                    }],
                    VIEWPORT,
                    &mut p,
                );
            }

            let after_one = observer.offset_signal().get();

            // ── ASSERT-Y — vertical advanced (vacuity / no-regression). ──
            assert!(
                after_one.y > 0.0,
                "hscroll-D1 2D-WHEEL (ASSERT-Y, no-regression): a +120 delta_y \
                 wheel notch must advance offset.y. Got offset {:?}. (If this is \
                 RED, the fix broke pre-existing vertical scroll.)",
                after_one,
            );

            // ── ASSERT-X — horizontal advanced (the headline). ──
            // At HEAD the wheel arm binds `delta_x: _` and never touches
            // offset.x (and max_x == 0 anyway). RED.
            assert!(
                after_one.x > 0.0,
                "hscroll-D1 2D-WHEEL (ASSERT-X): a +120 delta_x wheel notch must \
                 advance offset.x via controller.scroll_by(Point {{ x: delta_x, \
                 y: delta_y }}). At HEAD the Scroll arm ignores delta_x \
                 (`delta_x: _` + set_offset_y forces offset.x = cur.x), so \
                 offset.x stays 0 even though this fixture has X range. Got \
                 offset {:?}.",
                after_one,
            );

            // Now a HUGE notch on both axes to saturate each axis' clamp.
            {
                let mut p = fresh_painter();
                runtime.tick(
                    &[UiEvent::Scroll {
                        phase: openapp_platform::ScrollPhase::Moved,
                        pos: Point::new(VIEWPORT.width / 2.0, VIEWPORT.height / 2.0),
                        delta_x: 100_000.0,
                        delta_y: 100_000.0,
                        modifiers: Default::default(),
                    }],
                    VIEWPORT,
                    &mut p,
                );
            }

            let content = observer.content_size_signal().get();
            let vp = observer.viewport_size_signal().get();
            let max_x = (content.width - vp.width).max(0.0);
            let max_y = (content.height - vp.height).max(0.0);
            let saturated = observer.offset_signal().get();

            // Construction guard: the two axes have DISTINCT, positive maxima
            // so a per-axis clamp is distinguishable from a shared scalar.
            assert!(
                max_x > 1.0 && max_y > 1.0 && (max_x - max_y).abs() > 100.0,
                "fixture: the asymmetric content must give distinct positive \
                 maxima (max_x={}, max_y={}) so the per-axis clamp is \
                 observable. (If max_x == 0 here, the layout cross-axis pin is \
                 still in place — see the LAYOUT-RANGE witness.)",
                max_x,
                max_y,
            );

            // ── ASSERT-CLAMP — each axis saturates at its OWN max. ──
            assert!(
                (saturated.x - max_x).abs() < 1.0,
                "hscroll-D1 2D-WHEEL (PER-AXIS CLAMP, X): after a huge wheel \
                 delta_x, offset.x must clamp to max_x = {} (NOT to max_y, NOT \
                 unbounded). Got offset {:?}.",
                max_x,
                saturated,
            );
            assert!(
                (saturated.y - max_y).abs() < 1.0,
                "hscroll-D1 2D-WHEEL (PER-AXIS CLAMP, Y): after a huge wheel \
                 delta_y, offset.y must clamp to max_y = {}. Got offset {:?}.",
                max_y,
                saturated,
            );
        });
    });
}
