//! **Paint-damage garble fix — single-line TextField overflow clip (PIXEL witness).**
//!
//! User live symptom (release+Metal smoke): typing a sentence LONGER than the
//! single-line `TextField`'s committed width garbled the tail into overlapping
//! glyphs ("...at so||ie poi||it"). Root cause (pixel-proven on the
//! production-faithful headless harness): the field lays its paragraph out at
//! INFINITE width and draws it from a fixed origin with NO horizontal scroll
//! and — pre-fix — NO clip, so the tail glyphs paint UNCLIPPED past the field's
//! right edge. That escaped region lies OUTSIDE the field's bounds, so it is
//! never inside the per-keystroke damage clip (a content edit damages the
//! field's widget-dirty bounds + the caret sliver, both bounded by `bounds`).
//! Under engaged partial repaint the escaped tail glyphs are therefore never
//! cleared: each keystroke redraws the whole (unclipped) paragraph but only the
//! in-bounds columns reach the surface, leaving the out-of-bounds tail as an
//! accumulating smear of overlapping glyphs.
//!
//! # Witness (real pixels, partial repaint)
//!
//! A narrow (`container().width(220)`) single-line `TextField` sits at the top-
//! left of a wide (640px) window, so a wide empty background region lies to the
//! RIGHT of the field. The test types a long sentence ONE character per
//! `dispatch_and_tick` — i.e. one partial-repaint frame per keystroke, exactly
//! the production live-typing cadence (Card B made the headless harness model
//! this faithfully). It then reads the field's COMMITTED right edge from the
//! runtime bounds map and asserts that the empty-background band just to the
//! RIGHT of the field contains NO glyph ink.
//!
//! Pre-fix (unclipped) this band is full of escaped/garbled tail glyphs -> RED.
//! Post-fix (the paint body clips the text/caret to `bounds`) no ink escapes
//! the field -> GREEN. This is the clear==repaint invariant scoped to the
//! field: a partial-repaint frame paints byte-identically to a full repaint,
//! because ALL of the field's ink is inside the damage-tracked bounds.
//!
//! Band-aid-immune: asserts REAL rendered pixels in a region the field must
//! never paint into — not a flag, not a bounds value, not an op-stream shape.

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, Point, WindowId};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, text_field, TextField, TextFieldHandle};

const WINDOW_SIZE: Size = Size {
    width: 640.0,
    height: 200.0,
};

/// A sentence guaranteed to exceed the 220px field's inner text width at the
/// 14px default font, so its tail overflows the field's right edge.
const SENTENCE: &str = "is this a perf case? We should cap the frames at some point";

/// Light-theme window-clear color (platform default) — the empty background
/// to the right of the field.
const WINDOW_CLEAR: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];

/// Build a `WidgetApp` whose root is a narrow (220px) single-line `TextField`
/// pinned top-left, leaving a wide empty background to its right.
fn build_app() -> (
    WidgetApp,
    TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    install_default_text_model_registry_factory();
    let model = EditHistory::new(openapp_text::GapBuffer::new());
    let builder = text_field(model);
    let handle = builder.handle();
    let field: TextField<EditHistory<openapp_text::GapBuffer>> = builder.build();
    // A fixed 220px-wide well forces the field narrow; the column left-aligns it
    // at the top of the 640px window, so x >= 220 (roughly) is empty background.
    let well = openapp_widget::build_arena::paint_build(|| container().width(220.0).body(field));
    let root = || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

#[test]
fn single_line_field_tail_does_not_escape_field_bounds() {
    common::on_main(|| {
        let (app, handle) = openapp_widget::build_arena::paint_build(build_app);
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let field_id = handle
            .widget_id()
            .expect("field widget id populated after first layout");
        let field_rect = h
            .app_mut()
            .runtime(WindowId::MAIN)
            .expect("main runtime")
            .bounds_for_test_support()
            .get(field_id)
            .expect("field has committed bounds");

        // Focus the field, then type the whole sentence one char per tick
        // (one partial-repaint frame per keystroke — the live typing cadence).
        let center = Point::new(
            field_rect.origin.x + field_rect.size.width * 0.5,
            field_rect.origin.y + field_rect.size.height * 0.5,
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = center;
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
        for ch in SENTENCE.chars() {
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
                h.tick()
            };
        }
        assert_eq!(
            handle.length(),
            SENTENCE.len(),
            "the full sentence must have been inserted"
        );

        // Re-read the field's committed right edge (it may have re-solved).
        let field_rect = h
            .app_mut()
            .runtime(WindowId::MAIN)
            .expect("main runtime")
            .bounds_for_test_support()
            .get(field_id)
            .expect("field still has bounds");
        let field_right = field_rect.origin.x + field_rect.size.width;

        // The overflow band: a strip just to the RIGHT of the field, over empty
        // window background, spanning the field's vertical extent. It starts
        // past the focused field's focus RING (focus-outline: the ring
        // legitimately sits outside the bounds, `ResolvedOutline::reach`), which also
        // clears the right-border AA fringe. Pre-fix the unclipped tail glyphs
        // land here; post-fix nothing does.
        let scale = h.physical_size().0 as f32 / WINDOW_SIZE.width;
        let ring_reach = openapp_style::defaults::focus_outline(&openapp_style::Theme::light())
            .resolve(&openapp_style::Theme::light())
            .reach()
            .right;
        let band_x_min = ((field_right + ring_reach.max(3.0)) * scale).ceil() as u32;
        let band_x_max = ((field_right + 130.0) * scale) as u32;
        let band_y_min = (field_rect.origin.y * scale) as u32;
        let band_y_max = ((field_rect.origin.y + field_rect.size.height) * scale).ceil() as u32;

        let escaped = h.count_non_background_pixels(
            band_x_min,
            band_y_min,
            band_x_max,
            band_y_max,
            WINDOW_CLEAR,
            10,
        );

        assert_eq!(
            escaped, 0,
            "single-line TextField tail glyphs escaped the field's right edge \
             (field_right={field_right}): {escaped} non-background pixels in the \
             overflow band x=[{band_x_min},{band_x_max}] y=[{band_y_min},{band_y_max}]. \
             The field's text must be clipped to its bounds so a sentence wider \
             than the field cannot paint (and garble) past the edge."
        );
    });
}
