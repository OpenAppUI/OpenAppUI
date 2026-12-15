//! **Selection-highlight PIXEL witness: a drag-selection actually paints the
//! translucent highlight — real rendered pixels, not just damage/model state.**
//!
//! ## The defect class this pins
//!
//! The C7 caret campaign landed the selection MODEL (drag / shift-click set
//! `Caret::set_selection`) and the `damage_selection` repaint channel — and
//! `behav_caret_selection_damage.rs` pins that the damage COVERS the region.
//! But damage coverage says nothing about INK: no editable widget painted the
//! highlight fill (only the read-only `Text::selectable` did), so the user saw
//! no blue selection. These arms sample REAL rendered pixels (the Skia
//! headless surface) inside the selection span.
//!
//! ## Why the sample point is the SPACE between words
//!
//! "hello world" byte 5..6 is the space glyph: no ink, so the pixel there is
//! pure field background before selection and pure highlight-over-background
//! after. Sampling glyph-free ground avoids anti-aliasing confounds; the
//! before/after comparison (not an absolute color pin) keeps the witness
//! robust to theme changes — the CONTRACT is "selecting visibly tints the
//! selected span and deselecting restores it", with a blue-leaning sanity
//! check (`b > r`) matching the system-blue-derived overlay.
//!
//! ## DO NOT WEAKEN
//!
//! Do not replace the pixel reads with damage/selection-state asserts (that is
//! the exact false-green this witness exists to prevent); do not sample inside
//! glyph ink; do not pin absolute RGBA values (theme-coupled); keep the
//! per-move ticks (live repaint cadence); keep the deselect arm (pins that the
//! highlight CLEARS, not just that some pixels changed once).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_area, text_field};

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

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

/// Window-x of `byte`: park the caret there, read the painted caret rect,
/// restore to byte 0. Inverts the runtime's own geometry — no hardcoded px.
fn x_of_byte(h: &mut HeadlessHarness<WidgetApp>, caret: &openapp_text::Caret, byte: usize) -> f32 {
    caret.set_position(CaretPos(byte));
    h.tick();
    let x = caret_window_rect(h).origin.x;
    caret.set_position(CaretPos(0));
    h.tick();
    x
}

/// `true` when `after` visibly differs from `before` AND leans blue
/// (`b > r` by a margin) — the system-blue-derived overlay over any
/// non-blue field background.
fn tinted_blue(before: [u8; 4], after: [u8; 4]) -> bool {
    let changed = before[0].abs_diff(after[0]) as u16
        + before[1].abs_diff(after[1]) as u16
        + before[2].abs_diff(after[2]) as u16
        > 24;
    changed && after[2] > after[0].saturating_add(10)
}

/// Drive a one-glyph-at-a-time drag from `x_from` to the x's in `steps`,
/// ticking (= painting) after each move, exactly as the live loop repaints
/// between pointer moves.
fn drag(h: &mut HeadlessHarness<WidgetApp>, x_from: f32, steps: &[f32], midy: f32) {
    {
        let __w606_input_0 = &mut *(h);
        let __w606_input_1 = openapp_geo::space::Point::new(x_from, midy);
        let __w606_input_2 = Modifiers::NONE;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let p: Point = __w606_input_1;
        let mods: Modifiers = __w606_input_2;

        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: mods,
                click_count: 1,
            }
            .build(),
        );
    };
    h.tick();
    for &x in steps {
        {
            let __w606_input_0 = &mut *h;
            let __w606_input_1 = openapp_geo::space::Point::new(x, midy);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
    }
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 1 — TextField: drag-select paints the highlight; deselect clears it.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn behav_textfield_drag_selection_paints_highlight_pixels() {
    let (before, selected, sel, after_clear) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let body = || WidgetApp::root(column().child(text("label")).child(field));
        let app = WidgetApp::new_once(body);
        let mut h = {
            let __w606_mount_app = app;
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

        let field_id = handle.widget_id().expect("field minted a WidgetId");
        let fr = rect_of(&mut h, field_id);
        let midy = fr.origin.y + fr.size.height / 2.0;

        // Focus with a click at the far left, then recover glyph geometry.
        let p0 = openapp_geo::space::Point::new(fr.origin.x + 3.0, midy);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let mods: Modifiers = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: mods,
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
        let caret = handle.caret().expect("focused field has a caret");

        let x2 = x_of_byte(&mut h, &caret, 2);
        let x4 = x_of_byte(&mut h, &caret, 4);
        let x5 = x_of_byte(&mut h, &caret, 5);
        let x6 = x_of_byte(&mut h, &caret, 6);
        let x8 = x_of_byte(&mut h, &caret, 8);

        // The glyph-free sample point: the middle of the SPACE (bytes 5..6),
        // vertically centered in the line band.
        let sample = ((x5 + x6) / 2.0, midy);
        let before = h.pixel_at_logical(sample.0, sample.1);

        // Drag bytes 2 -> 8, one glyph at a time (live repaint cadence).
        drag(&mut h, x2, &[x4, x6, x8], midy);
        let sel = caret.selection();
        let selected = h.pixel_at_logical(sample.0, sample.1);

        // Deselect: release, then plain-click at x2 (collapses the caret).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x8, midy);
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
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x2, midy);
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let mods: Modifiers = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: mods,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x2, midy);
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
        let after_clear = h.pixel_at_logical(sample.0, sample.1);

        (before, selected, sel, after_clear)
    });

    eprintln!(
        "WITNESS textfield: before={before:?} selected={selected:?} after_clear={after_clear:?} sel={sel:?}"
    );
    assert_eq!(
        sel,
        Some(2..8),
        "precondition: drag established selection 2..8"
    );
    assert!(
        tinted_blue(before, selected),
        "SELECTION HIGHLIGHT: dragging bytes 2..8 must visibly tint the \
         glyph-free space between the words (before={before:?}, selected={selected:?}). \
         The model/damage layers pass without any paint — this pixel read is the \
         witness that the highlight INK exists.",
    );
    assert_eq!(
        after_clear, before,
        "DESELECT: a plain click must clear the highlight back to the \
         pre-selection background (got {after_clear:?}, expected {before:?})."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 2 — TextArea: same contract on the multi-line widget (origin-anchored
// paragraph, no padding inset).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn behav_textarea_drag_selection_paints_highlight_pixels() {
    let (before, selected, sel) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let area = builder.build();
        let body = || WidgetApp::root(column().child(text("label")).child(area));
        let app = WidgetApp::new_once(body);
        let mut h = {
            let __w606_mount_app = app;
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

        let area_id = handle.widget_id().expect("area minted a WidgetId");
        let ar = rect_of(&mut h, area_id);
        // Sample inside the FIRST line band (the caret rect gives the band).
        let p0 = openapp_geo::space::Point::new(ar.origin.x + 3.0, ar.origin.y + 10.0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let mods: Modifiers = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: mods,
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
        let caret = handle.caret().expect("focused area has a caret");

        caret.set_position(CaretPos(5));
        h.tick();
        let band = caret_window_rect(&h);
        let midy = band.origin.y + band.size.height / 2.0;
        caret.set_position(CaretPos(0));
        h.tick();

        let x2 = x_of_byte(&mut h, &caret, 2);
        let x4 = x_of_byte(&mut h, &caret, 4);
        let x5 = x_of_byte(&mut h, &caret, 5);
        let x6 = x_of_byte(&mut h, &caret, 6);
        let x8 = x_of_byte(&mut h, &caret, 8);

        let sample = ((x5 + x6) / 2.0, midy);
        let before = h.pixel_at_logical(sample.0, sample.1);

        drag(&mut h, x2, &[x4, x6, x8], midy);
        let sel = caret.selection();
        let selected = h.pixel_at_logical(sample.0, sample.1);
        (before, selected, sel)
    });

    eprintln!("WITNESS textarea: before={before:?} selected={selected:?} sel={sel:?}");
    assert_eq!(
        sel,
        Some(2..8),
        "precondition: drag established selection 2..8"
    );
    assert!(
        tinted_blue(before, selected),
        "SELECTION HIGHLIGHT (TextArea): dragging bytes 2..8 must visibly tint \
         the glyph-free space between the words (before={before:?}, selected={selected:?})."
    );
}
