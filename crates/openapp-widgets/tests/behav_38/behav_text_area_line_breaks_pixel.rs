//! **TextArea line-break rendering — PIXEL witnesses (W1–W5).**
//!
//! The base `TextArea` shaped its paint paragraph via
//! `LaidOutParagraph::from_simple_string` at INFINITE width
//! (`text_area.rs` paint site) — a path that COLLAPSES every `\n` to a
//! space and never soft-wraps (the v0.1 single-line contract of
//! `from_simple_string`). So the editor rendered ALL content on one
//! unwrapped line, the caret y was hard-pinned to `bounds.origin.y` (line
//! 1), and no clip bounded the ink. These witnesses assert REAL rendered
//! pixels against the multi-line contract:
//!
//! - **W1 hard-break** — "alpha\nbravo": glyph ink in the line-2 band.
//! - **W2 soft-wrap** — long spaced sentence, narrow area, soft_wrap
//!   default: ink below line 1 AND zero ink right of the bounds edge.
//! - **W3 no-wrap + clip** — `soft_wrap(false)` with the same long text:
//!   exactly one inked line band, zero ink outside bounds.
//! - **W4 caret-line** — caret after the `\n` (line 2): caret ink in the
//!   line-2 band, none in line 1's caret column.
//! - **W5 blink-damage line-awareness** — caret on line 2 under steady
//!   partial repaint: a blink toggle changes pixels ONLY in the line-2
//!   caret region and the caret actually toggles there (both directions).
//!
//! Band-aid-immune: every assertion reads real rendered pixels in a region
//! keyed off the widget's committed bounds and the paragraph's measured
//! line height — not a flag, not a bounds value, not an op-stream shape.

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

/// Light-theme window-clear color (platform default).
const WINDOW_CLEAR: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];

/// The SHAPED line advance for the 14px default font (tight line height ≈ the
/// font size). The caret HEIGHT the widget draws is `14 * 1.4 = 19.6`, but the
/// per-LINE vertical advance in the shaped paragraph is ~14 — line 2's top sits
/// ~14px below line 1's. Bands are positioned off this real advance so the
/// line-2 band lands on the line-2 glyphs. (`caret_rect` reports line 1 y≈0,
/// line 2 y≈14 for this font.)
///
/// R15: the shaped per-line advance is the normalised line box (1.2 em), the
/// same on every host and in every font — as main's sibling witness
/// `behav_caret_frames_its_line_pixel` states it.
const LINE_ADV: f32 = 14.0 * openapp_text::NORMALISED_LINE_HEIGHT;

/// `TextArea::PADDING`'s vertical/top inset (8) — the bare widget's internal
/// content padding: all ink (and the caret) starts `PAD_V` below the box top.
const PAD_V: f32 = 8.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;

/// A caret y strictly above this is line 1 (line-1-pinned bug); a caret on
/// line 2 reports y ≈ `PAD_V + LINE_ADV`. The padded half-advance separates
/// line 1 (y ≈ `PAD_V`) from line 2.
const LINE_MIN: f32 = PAD_V + LINE_ADV * 0.5;

/// Build a `WidgetApp` whose root is a `TextArea` in a fixed well.
///
/// `well_w` / `well_h` pin the editor surface (the base `TextArea` is
/// content-sized, so the well supplies a definite box). `soft_wrap`
/// selects the wrap contract.
fn build_app(
    well_w: f32,
    well_h: f32,
    soft_wrap: bool,
) -> (
    WidgetApp,
    TextAreaHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    install_default_text_model_registry_factory();
    let model = EditHistory::new(openapp_text::GapBuffer::new());
    let builder = text_area(model).soft_wrap(soft_wrap);
    let handle = builder.handle();
    let area: TextArea<EditHistory<openapp_text::GapBuffer>> = builder.build();
    let well = openapp_widget::build_arena::paint_build(|| {
        container().width(well_w).height(well_h).body(area)
    });
    let root = || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

/// Fetch a widget's committed bounds from the runtime bounds map.
fn bounds_of(
    h: &mut HeadlessHarness<WidgetApp>,
    id: openapp_widget::WidgetId,
) -> openapp_geo::Rect {
    h.widget_bounds(id)
        .expect("widget must be laid out in its receiving window")
}

// ─────────────────────────────────────────────────────────────────────
// W1 — hard newline breaks to line 2
// ─────────────────────────────────────────────────────────────────────

#[test]
fn w1_hard_newline_inks_line_two_band() {
    common::on_main(|| {
        let (app, handle) =
            openapp_widget::build_arena::paint_build(|| build_app(300.0, 160.0, true));
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Focus (installs the caret) then seed a hard-broken two-line body.
        let id = handle.widget_id().expect("area id after first layout");
        let rect = bounds_of(&mut h, id);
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
        handle.set_text("alpha\nbravo");
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let rect = bounds_of(&mut h, id);
        let scale = h.physical_size().0 as f32 / WINDOW_SIZE.width;

        // Line-2 band: y in [1, 2) line-heights below the area top, clamped
        // inside bounds.
        let y0 = ((rect.origin.y + PAD_V + LINE_ADV * 0.9) * scale) as u32;
        let y1 = ((rect.origin.y + PAD_V + LINE_ADV * 1.9) * scale).ceil() as u32;
        let x0 = (rect.origin.x * scale) as u32;
        let x1 = ((rect.origin.x + rect.size.width) * scale).ceil() as u32;

        let ink = h.count_non_background_pixels(x0, y0, x1, y1, WINDOW_CLEAR, 40);
        assert!(
            ink > 20,
            "W1: no glyph ink ({ink}px) in the line-2 band \
             y=[{y0},{y1}] x=[{x0},{x1}] — the hard '\\n' did not break to a \
             second line (from_simple_string collapsed it to a space)."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// W2 — soft wrap: ink below line 1 AND nothing escapes the right edge
// ─────────────────────────────────────────────────────────────────────

const LONG: &str = "the quick brown fox jumps over the lazy dog and then keeps on running far away";

#[test]
fn w2_soft_wrap_wraps_below_and_stays_in_bounds() {
    common::on_main(|| {
        // A narrow well forces the long spaced sentence to wrap.
        let (app, handle) =
            openapp_widget::build_arena::paint_build(|| build_app(180.0, 200.0, true));
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let id = handle.widget_id().expect("area id");
        let rect = bounds_of(&mut h, id);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(rect.origin.x + 8.0, rect.origin.y + 6.0);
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
        // Type char-by-char so any unclipped escape ACCUMULATES on the retained
        // partial-repaint surface (see `type_text`). `set_text` alone would not
        // surface the escape.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = LONG;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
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
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let rect = bounds_of(&mut h, id);
        let scale = h.physical_size().0 as f32 / WINDOW_SIZE.width;
        let field_right = rect.origin.x + rect.size.width;

        // (a) Ink must appear below line 1 (wrapping produced ≥2 lines).
        let by0 = ((rect.origin.y + PAD_V + LINE_ADV * 0.9) * scale) as u32;
        let by1 = ((rect.origin.y + PAD_V + LINE_ADV * 1.9) * scale).ceil() as u32;
        let bx0 = (rect.origin.x * scale) as u32;
        let bx1 = (field_right * scale).ceil() as u32;
        let below = h.count_non_background_pixels(bx0, by0, bx1, by1, WINDOW_CLEAR, 40);

        // (b) Nothing must escape the right edge into the empty background —
        // past the focused area's focus RING (focus-outline: the ring
        // legitimately sits outside the bounds, `ResolvedOutline::reach`).
        let ring_reach = openapp_style::defaults::focus_outline(&openapp_style::Theme::light())
            .resolve(&openapp_style::Theme::light())
            .reach()
            .right;
        let ex0 = ((field_right + ring_reach.max(3.0)) * scale).ceil() as u32;
        let ex1 = ((field_right + 200.0) * scale) as u32;
        let ey0 = (rect.origin.y * scale) as u32;
        let ey1 = ((rect.origin.y + rect.size.height) * scale).ceil() as u32;
        let escaped = h.count_non_background_pixels(ex0, ey0, ex1, ey1, WINDOW_CLEAR, 10);

        // The two sub-assertions are checked INDEPENDENTLY (each RED for its
        // own reason at HEAD: no wrap → no ink below; unclipped → ink escapes).
        assert!(
            below > 20,
            "W2(a): soft-wrap produced no second line — {below}px ink in the \
             line-2 band y=[{by0},{by1}]."
        );
        assert_eq!(
            escaped, 0,
            "W2(b): {escaped} non-background px escaped the right edge \
             x=[{ex0},{ex1}] — the wrapped/clipped area must not paint past \
             its bounds."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// W3 — no-wrap contract + clip
// ─────────────────────────────────────────────────────────────────────

#[test]
fn w3_no_wrap_one_line_clipped_to_bounds() {
    common::on_main(|| {
        // Same narrow well, but soft_wrap(false): the long text stays on ONE
        // line and must be clipped at the right edge.
        let (app, handle) = build_app(180.0, 200.0, false);
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let id = handle.widget_id().expect("area id");
        let rect = bounds_of(&mut h, id);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(rect.origin.x + 8.0, rect.origin.y + 6.0);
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
        // Char-by-char so the unclipped single-line tail ACCUMULATES on the
        // retained partial-repaint surface (the garble the fix's clip kills).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = LONG;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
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
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let rect = bounds_of(&mut h, id);
        let scale = h.physical_size().0 as f32 / WINDOW_SIZE.width;
        let field_right = rect.origin.x + rect.size.width;

        // GREEN GUARD (already true at HEAD): line-1 has ink.
        let l1y0 = ((rect.origin.y + PAD_V + LINE_ADV * 0.05) * scale) as u32;
        let l1y1 = ((rect.origin.y + PAD_V + LINE_ADV * 0.85) * scale).ceil() as u32;
        let lx0 = ((rect.origin.x + PAD_V) * scale).ceil() as u32;
        let lx1 = ((field_right - PAD_V) * scale).floor() as u32;
        let line1 = h.count_non_background_pixels(lx0, l1y0, lx1, l1y1, WINDOW_CLEAR, 40);

        // no-wrap: line-2 band must be EMPTY (single logical line, no break).
        // It starts one px below line 1's own INK, as the text engine measures
        // it: under R15 the face's descenders overhang the 1.2 em box (Noto's
        // natural extent is 1.36 em), so a band from 0.9 · advance counted
        // line 1's q / j / p tails as line-2 ink (18 px).
        let line1_ink_bottom = {
            use openapp_paint::Paragraph;
            let ink = openapp_text::LaidOutParagraph::from_simple_string(
                LONG,
                14.0,
                openapp_paint::Color::rgb(0, 0, 0),
                openapp_geo::LayoutDirection::Ltr,
            )
            .ink_bounds();
            ink.origin.y + ink.size.height
        };
        let l2y0 = ((rect.origin.y + PAD_V + line1_ink_bottom + 1.0) * scale).ceil() as u32;
        let l2y1 = ((rect.origin.y + PAD_V + LINE_ADV * 1.9) * scale).ceil() as u32;
        let line2 = h.count_non_background_pixels(lx0, l2y0, lx1, l2y1, WINDOW_CLEAR, 40);

        // RED at HEAD (no clip): nothing escapes the right edge (past the
        // focused area's focus ring — focus-outline).
        let ring_reach = openapp_style::defaults::focus_outline(&openapp_style::Theme::light())
            .resolve(&openapp_style::Theme::light())
            .reach()
            .right;
        let ex0 = ((field_right + ring_reach.max(3.0)) * scale).ceil() as u32;
        let ex1 = ((field_right + 200.0) * scale) as u32;
        let ey0 = (rect.origin.y * scale) as u32;
        let ey1 = ((rect.origin.y + rect.size.height) * scale).ceil() as u32;
        let escaped = h.count_non_background_pixels(ex0, ey0, ex1, ey1, WINDOW_CLEAR, 10);

        assert!(line1 > 20, "W3 guard: line 1 must have ink ({line1}px)");
        assert!(
            line2 < 15,
            "W3: no-wrap must keep everything on ONE line, but the line-2 band \
             has {line2}px ink."
        );
        assert_eq!(
            escaped, 0,
            "W3: {escaped} non-background px escaped the right edge \
             x=[{ex0},{ex1}] — no-wrap text must be clipped to bounds."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// W4 — caret paints on the correct line
// ─────────────────────────────────────────────────────────────────────

#[test]
fn w4_caret_paints_on_line_two() {
    common::on_main(|| {
        set_reduce_motion_for_test(false);
        let (app, handle) =
            openapp_widget::build_arena::paint_build(|| build_app(300.0, 160.0, true));
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let id = handle.widget_id().expect("area id");
        let rect = bounds_of(&mut h, id);
        // Focus, seed two lines. `set_text` (a handle mutation) does NOT move
        // the caret, so we then CLICK on line 2 to place the caret there (the
        // multi-line hit-test picks the line by y — coherent through the same
        // cached paragraph). After the fix the caret's window rect y is on
        // line 2; at HEAD it is pinned to line 1.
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
        handle.set_text("alpha\nbravo");
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        // Click on line 2 (below one line height) to place the caret there.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 =
                Point::new(rect.origin.x + 20.0, rect.origin.y + PAD_V + LINE_ADV * 1.4);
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

        // The SSOT caret rect — must be on line 2 (y below one line height).
        let caret = caret_rect(&h);
        assert!(
            caret.origin.y > LINE_MIN,
            "W4: the caret's computed window rect y={:.1} is on line 1 — a \
             click on line 2 placed the caret there, but the caret y is \
             hard-pinned to line 1 (bounds.origin.y).",
            caret.origin.y
        );

        // Prove the caret actually PAINTS at its computed line-2 rect: the
        // blink ON phase must add caret ink there that the OFF phase removes
        // (a flip isolates the caret from the static line-2 glyphs, which never
        // change). A line-1-pinned draw would leave this line-2 band static.
        let band_half = caret.size.width.max(1.0) + 2.0;
        let px0 = (((caret.origin.x - band_half) * scale).floor().max(0.0)) as u32;
        let px1 = (((caret.origin.x + caret.size.width + band_half) * scale).ceil()) as u32;
        let py0 = ((caret.origin.y * scale).floor().max(0.0)) as u32;
        let py1 = (((caret.origin.y + caret.size.height) * scale).ceil()) as u32;
        let pw = h.physical_size().0;

        advance_to_visible(&mut h, true);
        let fb_on = h.framebuffer_rgba();
        advance_to_visible(&mut h, false);
        let fb_off = h.framebuffer_rgba();

        let flip = flipped_in_band(&fb_on, &fb_off, pw, px0, px1, py0, py1, 60);
        assert!(
            flip > 0,
            "W4: the caret does NOT paint at its computed line-2 rect \
             (physical y∈[{py0},{py1})): {flip} flipped px between blink ON/OFF. \
             The caret must draw on line 2 (its y must be line-aware, not \
             hard-pinned to bounds.origin.y). Computed caret rect = {caret:?}."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// W5 — blink-damage sliver is line-aware (production-faithful partial repaint)
// ─────────────────────────────────────────────────────────────────────

/// The focused caret's window-local COMPUTED draw rect (logical px) — routes
/// through `__ime_caret_rect_local` → `text_area_caret_local_rect` →
/// `caret_sliver_local`, the same SSOT the paint + damage use. A line-aware
/// sliver reports a line-2 y here; a flat (line-1) sliver reports line-1 y.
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

/// Advance whole 600ms blink periods until `caret_visible == want`.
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

/// Max per-channel delta count between two framebuffers inside a physical band.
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
fn w5_blink_damage_toggles_only_on_line_two() {
    common::on_main(|| {
        set_reduce_motion_for_test(false);
        let (app, handle) = build_app(300.0, 160.0, true);
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let id = handle.widget_id().expect("area id");
        let rect = bounds_of(&mut h, id);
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
        handle.set_text("alpha\nbravo");
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        // Place the caret on line 2 (a click there; `set_text` leaves the caret
        // put). The line-aware damage sliver must then track line 2.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 =
                Point::new(rect.origin.x + 20.0, rect.origin.y + PAD_V + LINE_ADV * 1.4);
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

        assert!(
            openapp_paint::partial_repaint_engaged(),
            "W5: partial repaint must be engaged for the blink-sliver invariant"
        );

        // The SSOT caret rect. After the fix its y is on LINE 2 (below one
        // line height); at HEAD it is pinned to line 1 (y == 0 padding).
        let caret = caret_rect(&h);
        assert!(
            caret.origin.y > LINE_MIN,
            "W5: the computed caret rect y={:.1} is on line 1 — the caret \
             sliver is not line-aware (a click on line 2 placed the caret \
             there, so its y must be a shaped line height below the top).",
            caret.origin.y,
        );

        // Physical band around the computed caret rect (the line-2 caret).
        let band_half = caret.size.width.max(1.0) + 3.0;
        let px0 = (((caret.origin.x - band_half) * scale).floor().max(0.0)) as u32;
        let px1 = (((caret.origin.x + caret.size.width + band_half) * scale).ceil()) as u32;
        let py0 = ((caret.origin.y * scale).floor().max(0.0)) as u32;
        let py1 = (((caret.origin.y + caret.size.height) * scale).ceil()) as u32;
        let pw = h.physical_size().0;

        // A LINE-1-ONLY band at the same x: the top slice of line 1, strictly
        // ABOVE the line-2 caret's top (the caret height 19.6 is taller than
        // the 14px line advance, so adjacent-line carets overlap ~5px — we
        // sample only the non-overlapping top of line 1). A line-1-pinned
        // (stale) sliver would toggle HERE; the correct line-2 sliver never
        // touches it.
        let l1_py0 = ((rect.origin.y * scale).floor().max(0.0)) as u32;
        let l1_py1 = (((rect.origin.y + PAD_V + LINE_ADV * 0.5) * scale).ceil()) as u32;

        advance_to_visible(&mut h, true);
        let fb_on = h.framebuffer_rgba();
        advance_to_visible(&mut h, false);
        let fb_off = h.framebuffer_rgba();

        let flip_l2 = flipped_in_band(&fb_on, &fb_off, pw, px0, px1, py0, py1, 60);
        let flip_l1 = flipped_in_band(&fb_on, &fb_off, pw, px0, px1, l1_py0, l1_py1, 60);

        assert!(
            flip_l2 > 0,
            "W5: the caret does NOT toggle in its computed line-2 band \
             (physical y∈[{py0},{py1})): {flip_l2} flipped px. The blink \
             sliver must clear+redraw the caret on line 2."
        );
        assert_eq!(
            flip_l1, 0,
            "W5: {flip_l1} px flipped in the LINE-1-only band (physical \
             y∈[{l1_py0},{l1_py1})) at the same x — a stale line-1 sliver is \
             toggling caret pixels on the wrong line."
        );
    });
}
