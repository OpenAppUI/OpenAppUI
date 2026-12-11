//! **Native parity PIXEL witness: the insertion caret HIDES while a non-empty
//! selection is active.**
//!
//! On every native text surface the blinking insertion point is suppressed
//! while text is selected — the highlight *is* the cursor. Pre-fix the four
//! editable widgets painted the caret bar at the selection's active end even
//! with a live selection.
//!
//! ## How it's observed (real pixels, no false-green)
//!
//! The caret is a 1px-wide bar in the text color (a DESATURATED near-black —
//! `R≈G≈B`); the selection highlight is BLUE-biased (`B ≫ R`); clean field
//! background is white. So a caret bar is detectable by COLOR, not luminance
//! (a 1px anti-aliased caret is actually *lighter* than the solid highlight):
//! a pixel is "the caret bar" when it is dark-ish (`max channel < 240`) AND
//! not blue-tinted (`B − R < 25`). Placed at the END of the text the caret sits
//! on clean background, away from glyph ink.
//!
//! With the caret at the end and NO selection, the caret bar is present; with
//! select-all (active end at the SAME x) the caret must be GONE — only the
//! blue highlight edge + white remain, neither of which is a gray bar.
//!
//! ## DO NOT WEAKEN
//!
//! Keep BOTH frames (present-then-absent; a bare "absent" arm would pass if the
//! caret never painted at all); keep the color discriminator (luminance alone
//! is ambiguous here); keep the select-all active end AT the caret x; do not
//! swap the pixel reads for a `caret.selection().is_some()` model assert (the
//! exact false-green this exists to prevent).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_area, text_field};

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};
const END: usize = 11; // "hello world"

fn rect_of(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) -> Rect {
    h.widget_bounds(id)
        .expect("widget must be laid out in its receiving window")
}

fn caret_window_rect(h: &HeadlessHarness<WidgetApp>) -> Rect {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_window_rect_for_test()
        .expect("focused field must report a caret window rect")
}

/// True when a pixel around `xc` reads as the caret bar: dark-ish (`max < 240`)
/// AND not blue-tinted (`B − R < 25`), so it excludes both the white background
/// and the blue selection highlight. Scans a small sub-pixel window so the 1px
/// (possibly fractional-x) bar is caught regardless of rounding.
fn has_caret_bar(h: &mut HeadlessHarness<WidgetApp>, xc: f32, y: f32) -> bool {
    [-1.0_f32, -0.5, 0.0, 0.5, 1.0].into_iter().any(|dx| {
        let p = h.pixel_at_logical(xc + dx, y);
        let maxc = p[0].max(p[1]).max(p[2]);
        let blue_bias = p[2] as i32 - p[0] as i32;
        maxc < 240 && blue_bias < 25
    })
}

// The per-widget bodies are inlined (TextFieldHandle / TextAreaHandle are
// distinct types), sharing `has_caret_bar` + the assert shape.

#[test]
fn behav_textfield_caret_hides_during_selection() {
    let (with_caret, with_selection) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let b = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = b.handle();
        let body = || WidgetApp::root(column().child(text("label")).child(b.build()));
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(body);
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let wid = handle.widget_id().expect("id");
        let wr = rect_of(&mut h, wid);
        let midy = wr.origin.y + wr.size.height / 2.0;
        let p0 = openapp_geo::space::Point::new(wr.origin.x + 3.0, midy);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        let caret = handle.caret().expect("caret");

        caret.set_position(CaretPos(END));
        h.tick();
        let cr = caret_window_rect(&h);
        let sx = cr.origin.x;
        let sy = cr.origin.y + cr.size.height / 2.0;
        let with_caret = has_caret_bar(&mut h, sx, sy);

        caret.set_selection(CaretPos(0)..CaretPos(END));
        h.tick();
        let with_selection = has_caret_bar(&mut h, sx, sy);
        (with_caret, with_selection)
    });
    assert!(
        with_caret,
        "precondition: with no selection the caret bar paints at the caret x"
    );
    assert!(
        !with_selection,
        "CARET-HIDE (TextField): with an active selection the insertion caret \
         MUST hide — no gray caret bar may remain at the selection's active end"
    );
}

#[test]
fn behav_textarea_caret_hides_during_selection() {
    let (with_caret, with_selection) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let b = text_area(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = b.handle();
        let body = || WidgetApp::root(column().child(text("label")).child(b.build()));
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(body);
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let wid = handle.widget_id().expect("id");
        let wr = rect_of(&mut h, wid);
        let p0 = openapp_geo::space::Point::new(wr.origin.x + 3.0, wr.origin.y + 10.0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        let caret = handle.caret().expect("caret");

        caret.set_position(CaretPos(END));
        h.tick();
        let cr = caret_window_rect(&h);
        let sx = cr.origin.x;
        let sy = cr.origin.y + cr.size.height / 2.0;
        let with_caret = has_caret_bar(&mut h, sx, sy);

        caret.set_selection(CaretPos(0)..CaretPos(END));
        h.tick();
        let with_selection = has_caret_bar(&mut h, sx, sy);
        (with_caret, with_selection)
    });
    assert!(
        with_caret,
        "precondition: with no selection the caret bar paints at the caret x"
    );
    assert!(
        !with_selection,
        "CARET-HIDE (TextArea): with an active selection the insertion caret \
         MUST hide — no gray caret bar may remain at the selection's active end"
    );
}
