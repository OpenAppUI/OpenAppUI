//! **INVARIANT B — BEHAVIORAL witness: a focused caret's blink toggle reaches
//! the caret's COMPUTED draw x.**
//!
//! ## What this pins (the complement of Invariant A)
//!
//! Invariant A (sibling witness `behav_caret_blink_damage_covers_caret_x`) pins
//! "every changed pixel ⊆ damage". Invariant B pins the *positive* presence: at
//! the caret's COMPUTED window-local draw position (`__ime_caret_rect_local()`
//! composed to window space, exposed via
//! `Runtime::focused_caret_window_rect_for_test()`) there must be a caret-colored
//! pixel that TOGGLES with the blink — present when the caret's `visible` phase
//! is on, cleared when it is off. That computed x is exactly the geometry the
//! blink damages (`caret_blink_hint`) and, after the caret-x fix, the geometry
//! the painter draws the caret into. So a toggle AT that x proves the damage and
//! the ink are co-located.
//!
//! ## Why it is RED when the caret-x hook is wrong (the bug)
//!
//! On the unfixed hook, `__ime_caret_rect_local()` returns `Rect::new(PADDING
//! .left, …)` — x pinned at the field's left padding — so
//! `focused_caret_window_rect_for_test()` reports the LEFT-EDGE x. But the caret
//! is DRAWN at its real (non-zero) x. At the reported left-edge x sits only the
//! STATIC leading text glyph (or background), which does NOT toggle between two
//! blink frames. So the on/off delta at the computed x is ~0 → the
//! "caret toggles here" assertion goes RED. (Equivalently: under partial repaint
//! the OFF frame only repaints the left-edge sliver, so the real caret ink never
//! clears — the toggle never reaches the computed x. Either way: no toggle at
//! the computed x.)
//!
//! ## What GREEN means (after the fix)
//!
//! `__ime_caret_rect_local()` returns the caret's REAL x (the same `caret_rect`
//! / `password_caret_x` (deleted in tt-3, now DisplayMap) the paint path uses), so the computed x coincides with
//! the drawn caret. The blink clears + redraws there, so the pixel at the
//! computed x flips strongly between ON and OFF → GREEN. Checked at scale 1.0
//! AND 2.0.
//!
//! ## DO NOT WEAKEN
//!
//! Do not widen the band, drop the `visible`-state correspondence, accept a
//! caret pinned at x≈PADDING.left as a pass, `#[ignore]`, or measure a non-blink
//! frame. The witness requires `partial_repaint_engaged()`, requires the
//! computed caret x to be strictly RIGHT of the left padding (the caret really
//! moved), and asserts the ON↔OFF darkness flip happens AT the computed x.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, rich_text_area, row, text, text_field};

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

/// SA31 light theme: the caret ink is near-black on a near-white pill. A strong
/// channel delta from the caret toggling on/off is ~250; AA / re-clear rounding
/// noise is < 16. 60 is comfortably above the noise floor and below the caret.
const CARET_FLIP_MIN: i32 = 60;

/// The COMPUTED caret window-local draw rect (logical px) of the focused field.
fn computed_caret_rect(h: &HeadlessHarness<WidgetApp>) -> Rect {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_window_rect_for_test()
        .expect("a caret-bearing field is focused + laid out")
}

/// The focused caret's `visible` blink phase this frame.
fn caret_visible(h: &HeadlessHarness<WidgetApp>) -> bool {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_visible_for_test()
        .expect("a caret-bearing field is focused")
}

/// Physical-pixel bounds of a logical band, clamped to the framebuffer.
fn band_bounds(
    h: &HeadlessHarness<WidgetApp>,
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    scale: f32,
) -> (u32, u32, u32, u32) {
    let (pw, ph) = h.physical_size();
    let px0 = ((x0 * scale).floor() as i32).max(0) as u32;
    let px1 = (((x1 * scale).ceil() as i32).max(0) as u32).min(pw);
    let py0 = ((y0 * scale).floor() as i32).max(0) as u32;
    let py1 = (((y1 * scale).ceil() as i32).max(0) as u32).min(ph);
    (px0, px1, py0, py1)
}

/// Count pixels inside the physical band whose max per-channel delta between
/// `fb_a` and `fb_b` exceeds `min_delta`. The caret toggling on↔off adds/removes
/// dark ink → strong delta; the STATIC leading text glyphs do not change → zero
/// delta (this is the key fix over a static-darkness metric, which saturates on
/// the always-black text). A non-zero count AT the computed x ⇒ the caret toggles
/// THERE.
#[allow(clippy::too_many_arguments)]
fn flipped_pixels_in_band(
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

/// Drive the blink to a known phase: advance whole 600 ms periods until the
/// caret's `visible` flag equals `want`. Returns once aligned (bounded to a few
/// periods so a stuck flag fails loudly instead of looping forever).
fn advance_to_visible(h: &mut HeadlessHarness<WidgetApp>, want: bool) {
    for _ in 0..8 {
        if caret_visible(h) == want {
            return;
        }
        let _ = h.advance(Duration::from_millis(600));
    }
    assert_eq!(
        caret_visible(h),
        want,
        "caret blink never reached visible={want} within 8 periods"
    );
}

/// INVARIANT B core: at the caret's COMPUTED draw x, the on↔off blink must add /
/// remove caret ink (pixels flip strongly between the two phases). And the
/// computed x must be strictly RIGHT of the field's left edge (the caret moved
/// off position 0). We measure the FLIP (frame-to-frame delta), not static
/// darkness, so the always-black leading text glyphs do not mask the toggle.
fn assert_caret_toggles_at_computed_x(
    label: &str,
    h: &mut HeadlessHarness<WidgetApp>,
    field: Rect,
    scale: f32,
) {
    assert!(
        openapp_paint::partial_repaint_engaged(),
        "[{label}] partial repaint must be engaged for this invariant to be meaningful"
    );

    let caret = computed_caret_rect(h);
    let cx = caret.origin.x;
    // The caret must have moved off the field's left padding. On the BUGGY hook
    // `focused_caret_window_rect` reports x ≈ field.left + PADDING.left (caret-x
    // pinned at 0); after the fix it is the real, non-trivial caret x. Require it
    // strictly right of the field's left edge by a comfortable margin so a 1px
    // shaping wobble cannot false-RED, yet a left-edge-pinned hook is caught.
    assert!(
        cx > field.origin.x + 20.0,
        "[{label}] INVARIANT B: the computed caret x={cx:.1} is at/near the field's \
         left edge ({:.1}) — the hook reports a left-edge-pinned caret while the \
         field holds non-empty text. __ime_caret_rect_local must track the real \
         caret x. Computed caret rect = {caret:?}.",
        field.origin.x,
    );

    let band_half = caret.size.width.max(1.0) + 3.0;
    let x0 = cx - band_half;
    let x1 = cx + caret.size.width + band_half;
    let y0 = caret.origin.y;
    let y1 = caret.origin.y + caret.size.height;
    let (px0, px1, py0, py1) = band_bounds(h, x0, x1, y0, y1, scale);
    let (pw, _ph) = h.physical_size();

    // Capture the ON phase, then the OFF phase, at the SAME computed band.
    advance_to_visible(h, true);
    assert!(caret_visible(h), "[{label}] expected visible=true phase");
    let fb_on = h.framebuffer_rgba();

    advance_to_visible(h, false);
    assert!(!caret_visible(h), "[{label}] expected visible=false phase");
    let fb_off = h.framebuffer_rgba();

    let flipped = flipped_pixels_in_band(&fb_on, &fb_off, pw, px0, px1, py0, py1, CARET_FLIP_MIN);
    assert!(
        flipped > 0,
        "[{label}] INVARIANT B VIOLATION (caret-x bug): the caret does NOT toggle \
         at its computed draw x={cx:.1}. ZERO pixels in the computed-x band \
         (physical x∈[{px0},{px1}) y∈[{py0},{py1})) flipped by >{CARET_FLIP_MIN}/ch \
         between the ON and OFF blink phases. The blink must clear+redraw the caret \
         AT the position __ime_caret_rect_local() reports; a stale or left-edge-\
         pinned hook leaves the real caret ink untouched (no flip here) while the \
         wrong sliver toggles elsewhere. Computed caret rect = {caret:?}, scale=\
         {scale}.",
    );
}

#[test]
fn textfield_caret_blink_toggles_at_real_x_scale1() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let field = builder.build();
        let body = || {
            WidgetApp::root(
                column().child(text("label")).child(
                    row()
                        .child(field)
                        .child(text("                                   ")),
                ),
            )
        };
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
        let field_rect = {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let rect = h
                .widget_bounds(field_id)
                .expect("field must be laid out in its receiving window");
            let c = openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
            rect
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "hello world";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
            }
            h.tick();
        };

        assert_caret_toggles_at_computed_x("textfield/scale1", &mut h, field_rect, 1.0);
    });
}

#[test]
fn textfield_caret_blink_toggles_at_real_x_scale2() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let field = builder.build();
        let body = || {
            WidgetApp::root(
                column().child(text("label")).child(
                    row()
                        .child(field)
                        .child(text("                                   ")),
                ),
            )
        };
        let app = WidgetApp::new_once(body);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            let __w606_mount_scale = 2.0;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .scale_factor(__w606_mount_scale)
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
        let field_rect = {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let rect = h
                .widget_bounds(field_id)
                .expect("field must be laid out in its receiving window");
            let c = openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
            rect
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "hello world";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
            }
            h.tick();
        };

        assert_caret_toggles_at_computed_x("textfield/scale2", &mut h, field_rect, 2.0);
    });
}

#[test]
fn rich_text_area_caret_blink_toggles_at_real_x() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();

        // rich_text_area composes BOTH a caret-relative x AND y — the strongest
        // coverage of the hook fix.
        let builder = rich_text_area(StyledString::with_text("hello world", RichStyle::default()));
        let handle = builder.handle();
        let field = builder.build();
        let body = || {
            WidgetApp::root(
                column().child(text("label")).child(
                    row()
                        .child(field)
                        .child(text("                                   ")),
                ),
            )
        };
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
        let field_rect = {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let rect = h
                .widget_bounds(field_id)
                .expect("field must be laid out in its receiving window");
            let c = openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
            rect
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = " more";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
            }
            h.tick();
        };

        assert_caret_toggles_at_computed_x("rich_text_area/scale1", &mut h, field_rect, 1.0);
    });
}
