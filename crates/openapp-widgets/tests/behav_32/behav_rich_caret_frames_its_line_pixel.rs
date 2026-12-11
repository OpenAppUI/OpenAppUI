//! **RichTextArea caret is framed to its own LINE, not a fixed 1.4em bar that
//! hangs into the next line (RichTextArea clone-drift of BUG2/W4).**
//!
//! A recent campaign fixed `TextArea`'s caret to frame its visual line box, but
//! `RichTextArea` was left on the OLD geometry: its caret paint derived the y
//! from `caret_rect(byte).origin.y` (the glyph tight-box TOP) with a FIXED
//! `DEFAULT_FONT_SIZE * 1.4` (≈19.6px) height, never consulting
//! `LaidOutParagraph::line_box_for_byte`. On a multi-line `RichTextArea` whose
//! per-line advance is ~14–17px, that fixed bar hangs ~3–7px BELOW its line's
//! text into the inter-line gap / the next line's band.
//!
//! This witness mounts a REAL `RichTextArea` in a `HeadlessHarness`, seeds a
//! multi-line body (including a soft-wrapping line and a CJK line), places the
//! caret on a NON-LAST line, and isolates the caret ink via a blink ON/OFF flip
//! (the caret is the only thing that changes between phases). It asserts the
//! caret's flipped-pixel vertical span does NOT reach down into the NEXT line's
//! text band — i.e. the caret is framed to its own line's height, not hanging a
//! fixed 1.4em into the gap.
//!
//! A control confirms the caret DOES flip on its own line (so the "no ink in the
//! next band" assertion is not vacuously true because the caret failed to draw).
//! A second assertion confirms the SSOT caret rect (the blink-damage sliver,
//! which must stay coherent with the paint) is ALSO framed to the line advance,
//! not the fixed 1.4em bar.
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
use openapp_text::{RichStyle, StyledString};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, rich_text_area, RichTextArea, RichTextAreaHandle};

const WINDOW_SIZE: Size = Size {
    width: 640.0,
    height: 400.0,
};

/// The shaped per-line advance for the 14px default font: the multi-line
/// editors DECLARE their line height (card `w5-172`, ruling Q2(b): one
/// editor-kind default in the cascade), so a line is that line box as the
/// engine shapes it.
fn line_adv() -> f32 {
    openapp_widgets_testkit::line_box_at(
        14.0,
        openapp_widgets_testkit::editor_line_height(
            openapp_style::defaults::LineBoxRole::ProseEditor,
        ),
    )
}

fn build_app() -> (WidgetApp, RichTextAreaHandle<StyledString>) {
    install_default_text_model_registry_factory();
    let model = StyledString::with_text("", RichStyle::default());
    let builder = rich_text_area(model);
    let handle = builder.handle();
    let area: RichTextArea<StyledString> = builder.build();
    // A narrow well so the seeded long line soft-wraps (exercises the
    // wrapped-row path) while the short lines stay one row each.
    let well = openapp_widget::build_arena::paint_build(|| {
        container().width(220.0).height(200.0).body(area)
    });
    let root = || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

fn bounds_of(
    h: &mut HeadlessHarness<WidgetApp>,
    id: openapp_widget::WidgetId,
) -> openapp_geo::Rect {
    h.widget_bounds(id)
        .expect("widget must be laid out in its receiving window")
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
fn rich_caret_on_line_one_does_not_hang_into_line_two_band() {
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

        // Focus + seed a multi-line body: line 1 is a short Latin line (a
        // genuine non-last line), followed by a CJK line and a long line that
        // soft-wraps in the narrow well — so line 1 has a populated band below
        // it and the row-resolution paths are exercised.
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
        handle.set_text("alpha\n日本語のテキスト\nlong wrapping line of latin text here");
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
            let __w606_input_1 = Point::new(rect.origin.x + 20.0, rect.origin.y + line_adv() * 0.4);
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

        // The SSOT caret rect (the blink-damage sliver + IME anchor). It must be
        // on line 1 (near the top).
        let caret = caret_rect(&h);
        assert!(
            caret.origin.y < line_adv() * 0.75,
            "internal: caret must be on line 1 (y={:.1} should be < {:.1})",
            caret.origin.y,
            line_adv() * 0.75
        );

        // SSOT-COHERENCE ASSERTION: the sliver height must be framed to the line
        // advance (~line_adv()), not the fixed 1.4em (≈19.6px) bar. At HEAD the
        // sliver used `DEFAULT_FONT_SIZE * 1.4`, so this is RED there.
        assert!(
            caret.size.height < line_adv() * 1.25,
            "SSOT caret/blink-sliver height {:.1} exceeds the line advance \
             (~{:.1}) — it is still the fixed 1.4em bar (≈19.6px), not framed \
             to the line box. Full sliver rect = {caret:?}.",
            caret.size.height,
            line_adv()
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

        // THE HANG ASSERTION. Line 2's text band begins one line advance below
        // line 1's top. Line 1's top itself sits at `PADDING.top` below the
        // widget bounds origin (RichTextArea draws text at `bounds.origin +
        // PADDING`, unlike TextArea which draws at `bounds.origin`), so line 2's
        // top is `bounds.origin.y + PADDING.top + line_adv()`. The caret (on line
        // 1) must NOT flip pixels DOWN inside line 2's text band. At HEAD the
        // fixed 1.4em (19.6px) caret hangs ~7px past the ~14px line advance, so
        // its bottom pixels flip inside the line-2 band. We sample the CORE of
        // the line-2 text band (a slice safely below the line-1/line-2 boundary
        // and above line-2's own descenders) so a 1px rounding at the boundary
        // does not trip it, but a full ~5-7px hang does.
        const PADDING_TOP: f32 = 4.0; // RichTextArea::PADDING.top
        let l2_top = rect.origin.y + PADDING_TOP + line_adv(); // line 2 begins here
        let l2_py0 = (((l2_top + line_adv() * 0.25) * scale).floor().max(0.0)) as u32;
        let l2_py1 = (((l2_top + line_adv() * 0.95) * scale).ceil()) as u32;
        let hang = flipped_in_band(&fb_on, &fb_off, pw, px0, px1, l2_py0, l2_py1, 60);

        assert_eq!(
            hang, 0,
            "RichTextArea: the line-1 caret flips {hang} px inside LINE 2's text \
             band (physical y∈[{l2_py0},{l2_py1}), x∈[{px0},{px1})) — the caret \
             hangs below its own line into the next line's band. It must be \
             framed to its line box (height ≈ line advance), not a fixed 1.4em \
             bar. Computed caret rect = {caret:?}."
        );
    });
}
