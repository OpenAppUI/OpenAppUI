//! **BUG2 — the caret is framed to its own LINE, not a fixed 1.4em bar that
//! hangs into the next line (W4).**
//!
//! At HEAD both caret paint sites drew the caret as `DEFAULT_FONT_SIZE * 1.4`
//! (≈19.6px) tall, anchored at the glyph tight-box top. On a multi-line
//! `TextArea` whose per-line advance is ~14–17px, that fixed bar hangs ~3–7px
//! BELOW its line's text into the inter-line gap / the next line's band
//! (pixel-measured: a caret on line 2 spanned y=390..408 while line-2 ink was
//! y=390..401 and line-3 ink began y=411).
//!
//! This witness places the caret on a NON-LAST line of a real `TextArea` and
//! isolates its ink via a blink ON/OFF flip (the caret is the only thing that
//! changes between phases). It then asserts the caret's flipped-pixel vertical
//! span does NOT reach down into the NEXT line's text band — i.e. the caret is
//! framed to its own line's height, not hanging a fixed 1.4em into the gap.
//!
//! A control confirms the caret DOES flip on its own line (so the "no ink in the
//! next band" assertion is not vacuously true because the caret failed to draw).
//!
//! Band-aid-immune: reads real rendered pixels keyed off the widget bounds and
//! the shaped line advance; a flag/height-constant peek would not satisfy it.

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, Point, WindowId};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, text_area, TextArea, TextAreaHandle};

const WINDOW_SIZE: Size = Size {
    width: 640.0,
    height: 400.0,
};

/// The shaped per-line advance for the 14px default font: R15's normalised
/// line box (1.2 em), the same on every host and in every font.
const LINE_ADV: f32 = 14.0 * openapp_text::NORMALISED_LINE_HEIGHT;

/// `TextArea::PADDING`'s top inset (8) — the bare widget's internal content
/// padding: line 1's ink (and caret) starts `PAD_V` below the box top.
const PAD_V: f32 = 8.0;

fn build_app() -> (
    WidgetApp,
    TextAreaHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    install_default_text_model_registry_factory();
    let model = EditHistory::new(openapp_text::GapBuffer::new());
    let builder = text_area(model).soft_wrap(true);
    let handle = builder.handle();
    let area: TextArea<EditHistory<openapp_text::GapBuffer>> = builder.build();
    let well = openapp_widget::build_arena::paint_build(|| {
        container().width(300.0).height(160.0).body(area)
    });
    let root = || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

fn bounds_of(
    h: &mut HeadlessHarness<WidgetApp>,
    id: openapp_widget::WidgetId,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    h.app_mut()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .bounds_for_test_support()
        .get(id)
        .expect("widget has committed bounds")
}

fn caret_rect(h: &HeadlessHarness<WidgetApp>) -> openapp_geo::Rect {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .focused_caret_window_rect_for_test()
        .expect("a caret-bearing area is focused + laid out")
}

fn caret_visible(h: &HeadlessHarness<WidgetApp>) -> bool {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .focused_caret_visible_for_test()
        .expect("a caret-bearing area is focused")
}

fn advance_to_visible(h: &mut HeadlessHarness<WidgetApp>, want: bool) {
    for _ in 0..8 {
        if caret_visible(h) == want {
            return;
        }
        let _ = h.advance(Duration::from_millis(600));
    }
    assert_eq!(caret_visible(h), want, "caret never reached visible={want}");
}

/// Count pixels in a physical band whose max per-channel delta between two
/// framebuffers exceeds `min_delta` (the isolated caret ink).
#[allow(clippy::too_many_arguments)]
fn flipped_in_band(
    fb_a: &[u8],
    fb_b: &[u8],
    pw: u32,
    px0: u32,
    px1: u32,
    py0: u32,
    py1: u32,
    min_delta: i32,
) -> u32 {
    let row = (pw as usize) * 4;
    let mut n = 0u32;
    for y in py0..py1 {
        for x in px0..px1 {
            let o = (y as usize) * row + (x as usize) * 4;
            let d = (0..3)
                .map(|c| (fb_a[o + c] as i32 - fb_b[o + c] as i32).abs())
                .max()
                .unwrap_or(0);
            if d > min_delta {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn w4_caret_on_line_one_does_not_hang_into_line_two_band() {
    common::on_main(|| {
        set_reduce_motion_for_test(false);
        let (app, handle) = openapp_widget::build_arena::paint_build(build_app);
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let id = handle.widget_id().expect("area id after first layout");
        let rect = bounds_of(&mut h, id);

        // Focus + seed a THREE-line body so line 1 is a genuine non-last line
        // with a populated line-2 band below it.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(rect.origin.x + 10.0, rect.origin.y + 6.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        handle.set_text("alpha\nbravo\ncharlie");
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Place the caret on LINE 1 (click near the top).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 =
                Point::new(rect.origin.x + 20.0, rect.origin.y + PAD_V + LINE_ADV * 0.4);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let scale = h.physical_size().0 as f32 / WINDOW_SIZE.width;
        let pw = h.physical_size().0;

        // The SSOT caret rect. It must be on line 1 (near the top).
        let caret = caret_rect(&h);
        assert!(
            caret.origin.y < PAD_V + LINE_ADV * 0.75,
            "internal: caret must be on line 1 (y={:.1} should be < {:.1})",
            caret.origin.y,
            PAD_V + LINE_ADV * 0.75
        );

        // The x band around the caret column.
        let band_half = caret.size.width.max(1.0) + 2.0;
        let px0 = (((caret.origin.x - band_half) * scale).floor().max(0.0)) as u32;
        let px1 = (((caret.origin.x + caret.size.width + band_half) * scale).ceil()) as u32;

        // Blink flip to isolate the caret ink.
        advance_to_visible(&mut h, true);
        let fb_on = h.framebuffer_rgba();
        advance_to_visible(&mut h, false);
        let fb_off = h.framebuffer_rgba();

        // (control) The caret DOES flip within its own line-1 band — the caret
        // truly painted, so the "no hang below" check below is meaningful.
        let own_py0 = ((caret.origin.y * scale).floor().max(0.0)) as u32;
        let own_py1 = (((caret.origin.y + caret.size.height) * scale).ceil()) as u32;
        let flip_own = flipped_in_band(&fb_on, &fb_off, pw, px0, px1, own_py0, own_py1, 60);
        assert!(
            flip_own > 0,
            "control: the caret did not paint on its own line-1 band \
             (physical y∈[{own_py0},{own_py1})) — {flip_own} flipped px; the \
             hang check would be vacuous."
        );

        // THE BUG2 ASSERTION. Line 2's text band begins one line advance below
        // line 1's top. The caret (on line 1) must NOT flip pixels DOWN inside
        // line 2's text band. At HEAD the fixed 1.4em (19.6px) caret hangs past
        // the ~14px line advance, so its bottom pixels flip inside the line-2
        // band. We sample the CORE of the line-2 text band (a slice safely below
        // the line-1/line-2 boundary and above line-2's own descenders) so a
        // 1px rounding at the boundary does not trip it, but a full ~5px hang
        // does.
        let l2_top = rect.origin.y + PAD_V + LINE_ADV; // line 2 begins here (below the pad)
        let l2_py0 = (((l2_top + LINE_ADV * 0.25) * scale).floor().max(0.0)) as u32;
        let l2_py1 = (((l2_top + LINE_ADV * 0.95) * scale).ceil()) as u32;
        let hang = flipped_in_band(&fb_on, &fb_off, pw, px0, px1, l2_py0, l2_py1, 60);

        assert_eq!(
            hang, 0,
            "W4 (BUG2): the line-1 caret flips {hang} px inside LINE 2's text \
             band (physical y∈[{l2_py0},{l2_py1}), x∈[{px0},{px1})) — the caret \
             hangs below its own line into the next line's band. It must be \
             framed to its line box (height ≈ line advance), not a fixed 1.4em \
             bar. Computed caret rect = {caret:?}."
        );
    });
}
