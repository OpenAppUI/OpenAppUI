#![allow(clippy::assertions_on_constants)] // intentional compile-time precondition guards on test constants
//! **p62-11 / scroll opt-in BEHAVIORAL witness — `ScrollArea::.horizontal(
//! enabled)` gates the X-axis input + paint (default OFF, opt-in per §3.9).**
//!
//! Band-aid-immune downstream observable for the horizontal-scroll GATE the
//! source-presence guard `c44_scroll_area_horizontal_builder_present`
//! (`spec_red_widgets-catalog-layout-containers.rs`) pins as PRESENT. This
//! file drives the REAL production paint/input loop through `Runtime::tick`
//! (the `WidgetApp` arena → hit-test → dispatch → `paint_subtree` path) and
//! asserts on TWO real observables — the controller's scroll offset and the
//! recorded scrollbar-overlay paint op-stream — NOT on a getter / return
//! value / inert flag.
//!
//! # What it pins (real input + paint path)
//!
//! Content is `BigLeaf`: an intrinsically-wide-and-tall leaf so BOTH axes
//! overflow the viewport (`max_x > 0` AND `max_y > 0`). The ScrollArea is
//! mounted into a live `Runtime`, and a 2D wheel notch (`delta_x = +120,
//! delta_y = +120`) is dispatched through `Runtime::tick` into a recording
//! `MockPainter`.
//!
//! - **OPT-IN (`.horizontal(true)`):** the wheel-X delta advances
//!   `controller.offset.get().x > 0` AND the bottom X-overlay strip is
//!   recorded (a fill op anchored to the viewport's BOTTOM edge spanning the
//!   viewport width). Under the scroll opt-in flip (§3.9) this is requested
//!   explicitly — it was the pre-flip DEFAULT arm.
//! - **`.horizontal(false)`:** the SAME wheel notch leaves
//!   `controller.offset.get().x == 0` (the X delta is dropped) AND NO bottom
//!   X-strip is recorded — WHILE `controller.offset.get().y` still advances
//!   (the gate is X-only; Y scroll + the right-edge Y-strip are unaffected).
//!
//! # Why this is band-aid-immune
//!
//! The X-strip predicate keys on the strip GEOMETRY (top edge near
//! `bottom - SCROLLBAR_WIDTH`, width ≈ viewport width), which only the
//! horizontal track produces (the vertical track is a 12px-wide right-edge
//! strip). A getter `fn horizontal(&self) -> bool`, an inert field, or a
//! "return-the-flag" stub cannot satisfy BOTH the real offset.x advance AND
//! the real recorded X-strip op — only the three live gate edits do. The
//! Y-axis assertions are the no-regression / X-only-scope leg (a fix that
//! disabled Y too would RED them).
//!
//! # AP#18 revert-replay
//!
//! - Delete `fn horizontal` → the builder no longer compiles (this file +
//!   c44 both fail; the source-presence assert RE-REDs).
//! - Revert the three gate edits (always-on) → the `.horizontal(false)`
//!   assertions RE-RED: offset.x advances + the X-strip is painted despite
//!   the disable. GREEN ⇔ the builder is live AND the three X sites honor the
//!   flag.
//!
//! Run (single named target only):
//! ```text
//! CARGO_TARGET_DIR=$WORKTREE \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test behav_p62_scrollarea_horizontal_gate
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, UiEvent, Widget};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The 12px edge-strip thickness the scrollbar overlay uses
/// (`scroll.rs` `SCROLLBAR_WIDTH`). Mirrored here so the X-strip predicate
/// can locate the bottom band without reaching into private constants.
const SCROLLBAR_WIDTH: f32 = 12.0;

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 300.0,
};
// Asymmetric natural extent → both axes overflow (max_x = 800, max_y = 600),
// and max_x != max_y so a per-axis gate is distinguishable from a shared one.
const NATURAL: Size = Size {
    width: 1000.0,
    height: 900.0,
};

/// Intrinsically wide+tall leaf (reports its natural extent verbatim so both
/// axes have scroll range regardless of the cross-axis layout). Mirrors the
/// `hscroll_d1_wheel_2d_input` fixture.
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

/// Returns `true` if `calls` contains a fill op that is the bottom X-overlay
/// strip: a horizontal band whose TOP edge sits near `viewport_bottom -
/// SCROLLBAR_WIDTH` and whose width spans most of the viewport width. The
/// vertical (right-edge) strip is only `SCROLLBAR_WIDTH` wide, so it can never
/// satisfy the width test — this isolates the X strip specifically.
fn recorded_bottom_x_strip(calls: &[PaintCall], viewport: Size) -> bool {
    let bottom = viewport.height;
    let strip_top = bottom - SCROLLBAR_WIDTH;
    calls.iter().any(|c| match c.rect() {
        Some(r) => {
            let r_top = r.origin.y;
            let r_bottom = r.origin.y + r.size.height;
            // Anchored to the bottom band (top edge near strip_top; bottom
            // edge near the viewport bottom).
            let in_bottom_band = (r_top - strip_top).abs() < 2.0 && (r_bottom - bottom).abs() < 2.0;
            // Spans most of the viewport width (the horizontal track / thumb
            // run along the X axis; the vertical strip is only 12px wide).
            let spans_width = r.size.width > viewport.width * 0.5;
            in_bottom_band && spans_width
        }
        None => false,
    })
}

/// Mount a fresh ScrollArea (configured by `configure`) into a live Runtime,
/// dispatch one 2D wheel notch through `Runtime::tick` into a recording
/// MockPainter, and return `(offset_after, recorded_calls)`.
fn drive_wheel(
    configure: impl FnOnce(openapp_widgets::ScrollArea<BigLeaf>) -> openapp_widgets::ScrollArea<BigLeaf>,
    window_tag: u64,
) -> (
    openapp_geo::space::Point<openapp_geo::space::Content>,
    Vec<PaintCall>,
) {
    let controller = ScrollController::new();
    let observer = controller.clone();
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_tag).unwrap()));
    let builder =
        runtime.scope_run(|| scroll_area(BigLeaf { natural: NATURAL }).with_controller(controller));
    let area = configure(builder);

    let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    runtime.set_root(scroll_id);

    // Warmup tick — layout + paint populate viewport_size / content_size /
    // last_bounds so the hit-test + offset clamp are live for the wheel event.
    {
        let mut warm = MockPainter::new();
        runtime.tick(&[], VIEWPORT, &mut warm);
    }

    // PRE: both offsets at 0.
    let pre = observer.offset_signal().get();
    assert_eq!(
        (pre.x, pre.y),
        (0.0, 0.0),
        "PRE: offset must be (0,0) before any wheel event; got {:?}",
        pre
    );

    // One 2D wheel notch at the viewport centroid; record the overlay paint.
    let mut painter = MockPainter::new();
    runtime.tick(
        &[UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: Point::new(VIEWPORT.width / 2.0, VIEWPORT.height / 2.0),
            delta_x: 120.0,
            delta_y: 120.0,
            modifiers: Default::default(),
        }],
        VIEWPORT,
        &mut painter,
    );

    (observer.offset_signal().get(), painter.calls.clone())
}

/// OPT-IN (`.horizontal(true)`): wheel-X advances offset.x AND the bottom
/// X-strip paints. Under the scroll opt-in flip (§3.9) horizontal scroll is
/// opt-in, so 2D scroll is requested explicitly (this was the pre-flip DEFAULT
/// arm; the flag now also drives the content-root cross axis).
#[test]
fn horizontal_true_scroll_area_advances_x_and_paints_bottom_strip() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (after, calls) = drive_wheel(|b| b.horizontal(true), 0x62_11_01);

            // Fixture/vacuity: the asymmetric content gives both axes range.
            assert!(
                NATURAL.width > VIEWPORT.width + 1.0 && NATURAL.height > VIEWPORT.height + 1.0,
                "fixture: content must overflow on both axes (NATURAL {:?}, VIEWPORT {:?})",
                NATURAL,
                VIEWPORT,
            );

            // ── ASSERT-X — `.horizontal(true)` advances offset.x. ──
            assert!(
                after.x > 0.0,
                "scroll opt-in (§3.9): with `.horizontal(true)` the wheel-X \
                 delta must advance controller.offset.x. Got offset {:?}.",
                after,
            );
            // ── ASSERT-Y — Y still advances (no-regression). ──
            assert!(
                after.y > 0.0,
                "scroll opt-in (§3.9): the wheel-Y delta must advance offset.y. \
                 Got offset {:?}.",
                after,
            );

            // ── ASSERT-STRIP — the bottom X-overlay strip is recorded. ──
            assert!(
                recorded_bottom_x_strip(&calls, VIEWPORT),
                "scroll opt-in (§3.9): `paint_over_children` must record the \
                 bottom X-overlay strip (a fill anchored to the viewport bottom \
                 edge spanning the width) when content overflows horizontally \
                 and `.horizontal(true)` is set. Recorded {} ops; none matched \
                 the bottom X-strip geometry.",
                calls.len(),
            );
        });
    });
}

/// `.horizontal(false)`: the SAME wheel notch drops the X delta AND paints no
/// bottom X-strip — WHILE Y scroll + the right-edge Y-strip are unaffected.
#[test]
fn horizontal_false_drops_x_delta_and_omits_bottom_strip_but_keeps_y() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (after, calls) = drive_wheel(|b| b.horizontal(false), 0x62_11_02);

            // ── ASSERT-X-DROPPED — offset.x stays 0 (the X delta is gated). ──
            assert_eq!(
                after.x, 0.0,
                "p62-11 `.horizontal(false)`: the wheel-X delta must be DROPPED \
                 (offset.x stays 0). At an un-gated HEAD offset.x would advance. \
                 Got offset {:?}.",
                after,
            );

            // ── ASSERT-Y-KEPT — Y scroll is unaffected by the X gate. ──
            assert!(
                after.y > 0.0,
                "p62-11 `.horizontal(false)`: Y scroll must be UNAFFECTED by the \
                 X gate — the wheel-Y delta must still advance offset.y. Got \
                 offset {:?}. (If RED, the gate over-reached onto the Y axis.)",
                after,
            );

            // ── ASSERT-NO-X-STRIP — the bottom X-overlay strip is suppressed. ──
            assert!(
                !recorded_bottom_x_strip(&calls, VIEWPORT),
                "p62-11 `.horizontal(false)`: `paint_over_children` must NOT \
                 record the bottom X-overlay strip when horizontal scroll is \
                 disabled (overflowing X content is clipped, not scrollable). A \
                 bottom X-strip op was recorded despite the disable.",
            );
        });
    });
}
