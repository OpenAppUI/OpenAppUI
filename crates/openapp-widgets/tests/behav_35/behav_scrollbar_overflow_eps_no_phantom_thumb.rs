#![allow(clippy::assertions_on_constants)] // intentional compile-time precondition guards on test constants
//! **Scrollbar overflow-eps BEHAVIORAL witness — sub-whole-pixel "overflow"
//! must not manufacture a scrollbar (phantom-thumb fix).**
//!
//! The measure path commits a fitting max-content leaf's width CEILED to the
//! next whole pixel (`measure_node`, `openapp-widget/src/shadow.rs` — the
//! P4.15.13 "fits" reconciliation; the ceil is load-bearing for the G1
//! round-boundary family and is NOT under test here). Under a FRACTIONAL
//! viewport width (hi-DPI scale factors, flex-distributed odd pixels,
//! centered proportional layouts) that ceil pushes the committed
//! `content_size.width` strictly past the viewport even though the TRUE
//! content extent fits — and the strict `content > viewport` overflow gates
//! in `scroll.rs` then paint a stray bottom X-thumb on content that fits
//! ("in every dump", per the original field report).
//!
//! The fix introduces `SCROLLBAR_OVERFLOW_EPS = 1.0` (exactly the ceil
//! granularity) and gates per-axis overflow on
//! `content - viewport > SCROLLBAR_OVERFLOW_EPS`, shared by the overlay
//! paint gates, the thumb drag-entry gates, and `ScrollExtent::from_content`
//! (so paint, input, and thumb geometry agree).
//!
//! # What it pins (real paint + input path, via `Runtime::tick`)
//!
//! 1. **Phantom-X suppressed:** content whose width exceeds a fractional
//!    viewport by LESS than one whole pixel (the only inflation the measure
//!    ceil can produce) paints NO bottom X-strip — while the genuinely
//!    overflowing Y axis still paints its right-edge strip (per-axis scope +
//!    non-vacuity control).
//! 2. **Real overflow untouched:** content overflowing X by ≫ 1px still
//!    paints the bottom X-strip (the eps must not mask real overflow).
//! 3. **Input agrees with paint:** a press-and-drag in the bottom track
//!    band under phantom-only X overflow starts NO X drag (offset.x stays
//!    0) — a suppressed thumb must not remain secretly draggable.
//! 4. **Y symmetry:** sub-whole-pixel Y overflow paints no right Y-strip.
//!
//! # Why this is band-aid-immune
//!
//! The strip predicates key on recorded fill GEOMETRY (bottom band spanning
//! the width / right band spanning the height) driven through the real
//! arena paint path — a getter or flag cannot satisfy them. Arms 1+2 pin
//! the eps from BOTH sides (suppresses < 1px, passes > 1px), so neither
//! `false`-ing the gate nor fattening the eps can green the file. Arm 3
//! pins the drag-entry gate independently of the paint gate.
//!
//! # AP#18 revert-replay
//!
//! Revert the eps (restore strict `content > viewport` at the paint gates)
//! → arms 1 and 4 RE-RED (phantom strips paint). Revert only the
//! drag-entry gate → arm 3 RE-REDs (offset.x advances). Set the eps larger
//! than 8px → arm 2 REDs (real overflow masked). GREEN ⇔ all three
//! predicate families use the 1px eps.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_scrollbar_overflow_eps_no_phantom_thumb
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, UiEvent, Widget};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The 12px edge-strip thickness the scrollbar overlay uses
/// (`scroll.rs` `SCROLLBAR_WIDTH`). Mirrored here so the strip predicates
/// can locate the edge bands without reaching into private constants.
const SCROLLBAR_WIDTH: f32 = 12.0;

/// The whole-pixel overflow tolerance under test (`scroll.rs`
/// `SCROLLBAR_OVERFLOW_EPS`). The phantom fixtures overflow by LESS than
/// this (the most the measure ceil can inflate); the real-overflow fixture
/// overflows by MUCH more.
const OVERFLOW_EPS: f32 = 1.0;

/// FRACTIONAL viewport — the trigger for the field bug: an integer
/// viewport lands on/under the measure ceil and never strays.
const VIEWPORT: Size = Size {
    width: 200.5,
    height: 300.5,
};

/// Intrinsically sized leaf (reports its natural extent verbatim so the
/// committed content extent is exactly the fixture's). Mirrors the
/// `behav_p62_scrollarea_horizontal_gate` fixture.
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

/// `true` if `calls` contains the bottom X-overlay strip: a horizontal band
/// whose top edge sits near `viewport.height - SCROLLBAR_WIDTH` and whose
/// width spans most of the viewport (the right-edge Y strip is only 12px
/// wide, so it can never satisfy the width test).
fn recorded_bottom_x_strip(calls: &[PaintCall], viewport: Size) -> bool {
    let bottom = viewport.height;
    let strip_top = bottom - SCROLLBAR_WIDTH;
    calls.iter().any(|c| match c.rect() {
        Some(r) => {
            let r_top = r.origin.y;
            let r_bottom = r.origin.y + r.size.height;
            let in_bottom_band = (r_top - strip_top).abs() < 2.0 && (r_bottom - bottom).abs() < 2.0;
            let spans_width = r.size.width > viewport.width * 0.5;
            in_bottom_band && spans_width
        }
        None => false,
    })
}

/// `true` if `calls` contains the right-edge Y-overlay strip: a vertical
/// band whose left edge sits near `viewport.width - SCROLLBAR_WIDTH` and
/// whose height spans most of the viewport (the bottom X strip is only
/// 12px tall, so it can never satisfy the height test).
fn recorded_right_y_strip(calls: &[PaintCall], viewport: Size) -> bool {
    let right = viewport.width;
    let strip_left = right - SCROLLBAR_WIDTH;
    calls.iter().any(|c| match c.rect() {
        Some(r) => {
            let r_left = r.origin.x;
            let r_right = r.origin.x + r.size.width;
            let in_right_band = (r_left - strip_left).abs() < 2.0 && (r_right - right).abs() < 2.0;
            let spans_height = r.size.height > viewport.height * 0.5;
            in_right_band && spans_height
        }
        None => false,
    })
}

/// Mount a 2D scroll area over a `BigLeaf` of `natural` extent into a live
/// Runtime, warm it up (layout + paint populate `content_size` /
/// `last_bounds`), then dispatch one wheel notch of `(delta_x, delta_y)`
/// (any in-bounds wheel event re-arms the auto-hiding overlay, so the
/// per-axis strip gates are evaluated on this frame) and return the
/// runtime, the controller, and the recorded overlay calls.
fn mount_and_paint(
    natural: Size,
    wheel: (f32, f32),
    window_tag: u64,
) -> (Runtime, ScrollController, Vec<PaintCall>) {
    let controller = ScrollController::new();
    let observer = controller.clone();
    // phase7.3 session-only construction: this harness inserts the tree into
    // its own runtime arena, so build under a pending-mode detached session.
    let area = openapp_widget::build_arena::paint_build(|| {
        scroll_area(BigLeaf { natural })
            .with_controller(controller)
            .horizontal(true)
    });

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_tag).unwrap()));
    let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    runtime.set_root(scroll_id);

    // Warmup tick — layout + paint commit content_size / viewport_size.
    {
        let mut warm = MockPainter::new();
        runtime.tick(&[], VIEWPORT, &mut warm);
    }
    // One wheel notch re-arms the overlay; record the resulting paint.
    let mut painter = MockPainter::new();
    runtime.tick(
        &[UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: Point::new(VIEWPORT.width / 2.0, VIEWPORT.height / 2.0),
            delta_x: wheel.0,
            delta_y: wheel.1,
            modifiers: Default::default(),
        }],
        VIEWPORT,
        &mut painter,
    );
    let calls = painter.calls.clone();
    (runtime, observer, calls)
}

/// ARM 1 — content whose width exceeds the fractional viewport by less
/// than one whole pixel (the ceil-inflation band) must paint NO bottom
/// X-strip, while the genuinely overflowing Y axis keeps its right strip.
#[test]
fn sub_pixel_x_overflow_paints_no_bottom_strip_but_keeps_y_strip() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // X: fits-after-ceil-slack (overflow 0.4 < EPS). Y: real range.
            let natural = Size {
                width: VIEWPORT.width + 0.4,
                height: 900.0,
            };
            assert!(
                natural.width - VIEWPORT.width < OVERFLOW_EPS,
                "fixture: X overflow must be sub-eps (phantom band)",
            );
            let (_rt, controller, calls) = mount_and_paint(natural, (0.0, 120.0), 0xE9_51_01);

            // Vacuity guard: the committed content width really does exceed
            // the viewport (this is exactly the state the ceil manufactures
            // for a fitting leaf under a fractional viewport).
            let committed = controller.content_size_signal().get();
            assert!(
                committed.width > VIEWPORT.width,
                "fixture: committed content width {} must exceed the viewport \
                 width {} for the phantom-overflow state to exist",
                committed.width,
                VIEWPORT.width,
            );

            assert!(
                !recorded_bottom_x_strip(&calls, VIEWPORT),
                "phantom-thumb fix: content that fits within one whole pixel \
                 (the measure-ceil inflation band) must NOT paint the bottom \
                 X-overlay strip. committed content {:?}, viewport {:?} — a \
                 stray X thumb was recorded.",
                committed,
                VIEWPORT,
            );
            // Per-axis scope + non-vacuity: overlay painting is live — the
            // genuinely overflowing Y axis still paints its right strip.
            assert!(
                recorded_right_y_strip(&calls, VIEWPORT),
                "per-axis scope: the genuinely overflowing Y axis (content \
                 height 900 vs viewport 300.5) must still paint the right \
                 Y-strip. (If RED, the eps over-reached or the harness never \
                 painted an overlay at all.)",
            );
        });
    });
}

/// ARM 2 — the eps must not mask REAL horizontal overflow: content wider
/// than the viewport by ≫ 1px still paints the bottom X-strip.
#[test]
fn real_x_overflow_still_paints_bottom_strip() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let natural = Size {
                width: VIEWPORT.width + 60.0,
                height: 900.0,
            };
            assert!(
                natural.width - VIEWPORT.width > OVERFLOW_EPS + 8.0,
                "fixture: X overflow must be far beyond the eps",
            );
            let (_rt, _controller, calls) = mount_and_paint(natural, (0.0, 120.0), 0xE9_51_02);
            assert!(
                recorded_bottom_x_strip(&calls, VIEWPORT),
                "no-mask guard: content overflowing X by 60px must still \
                 paint the bottom X-strip — the overflow eps may only absorb \
                 the sub-whole-pixel ceil band.",
            );
        });
    });
}

/// ARM 3 — input agrees with paint: under phantom-only X overflow, a press
/// and drag inside the bottom track band starts NO X drag (offset.x stays
/// 0). A suppressed thumb must not remain secretly draggable.
#[test]
fn sub_pixel_x_overflow_bottom_band_press_starts_no_drag() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let natural = Size {
                width: VIEWPORT.width + 0.4,
                height: 900.0,
            };
            let (mut runtime, controller, _calls) =
                mount_and_paint(natural, (0.0, 120.0), 0xE9_51_03);

            // Press in the bottom track band (where the phantom thumb was
            // painted at HEAD), then drag right.
            let press = Point::new(
                VIEWPORT.width / 2.0,
                VIEWPORT.height - SCROLLBAR_WIDTH / 2.0,
            );
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: press,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(press.x + 40.0, press.y),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );

            let after = controller.offset_signal().get();
            assert_eq!(
                after.x, 0.0,
                "drag-entry gate: under sub-whole-pixel X overflow no X drag \
                 may begin — offset.x must stay 0 after a bottom-band press + \
                 drag. Got offset {:?}. (If RED, the paint gate was fixed but \
                 the drag-entry gate still uses the strict predicate.)",
                after,
            );
        });
    });
}

/// ARM 4 — Y symmetry: sub-whole-pixel VERTICAL overflow paints no right
/// Y-strip, while genuinely overflowing X keeps its bottom strip. The X
/// overflow reserves its strip's band on the vertical axis (w5-115): the
/// vertical range is measured against the SCROLL viewport, the body less the
/// band — content within a pixel of it fits.
#[test]
fn sub_pixel_y_overflow_paints_no_right_strip_but_keeps_x_strip() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let scroll_viewport_h = VIEWPORT.height - SCROLLBAR_WIDTH;
            let natural = Size {
                width: 700.0,
                height: scroll_viewport_h + 0.4,
            };
            assert!(
                natural.height - scroll_viewport_h < OVERFLOW_EPS,
                "fixture: Y overflow over the scroll viewport must be sub-eps (phantom band)",
            );
            let (_rt, _controller, calls) = mount_and_paint(natural, (120.0, 0.0), 0xE9_51_04);

            assert!(
                !recorded_right_y_strip(&calls, VIEWPORT),
                "phantom-thumb fix (Y symmetry): content that fits vertically \
                 within one whole pixel must NOT paint the right Y-overlay \
                 strip.",
            );
            assert!(
                recorded_bottom_x_strip(&calls, VIEWPORT),
                "per-axis scope: the genuinely overflowing X axis (content \
                 width 700 vs viewport 200.5) must still paint the bottom \
                 X-strip.",
            );
        });
    });
}
