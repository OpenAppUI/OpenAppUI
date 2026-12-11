//! VISUAL (framedump) witness — Card **CF-caret-nav-scroll-repaint-freeze**
//! (P1) — the TextArea (VERTICAL) mirror.
//!
//! The bug is ON SCREEN, and shared with the single-line `TextField` horizontal
//! case. A `.max_rows(n)`-capped `TextArea` whose content is TALLER than its box
//! keeps the caret visible by VERTICALLY scrolling the text
//! (`TextArea::vscroll_offset` re-homes its `ScrollController` offset during
//! paint). When keyboard navigation pushes the caret past a scroll edge the
//! whole visible text band SHIFTS — but the nav only raised
//! `EventCtx::damage_caret`, a thin sliver over the caret's own (edge-pinned)
//! screen position. Under production PARTIAL repaint that sliver is the entire
//! damage clip, so `paint_subtree` repaints only the caret line and the text
//! BODY freezes: the scrolled-out lines stay frozen on screen.
//!
//! ## What this pins (real partial-repaint path — NO forced full clear)
//!
//! A capped (`.max_rows(3)`) area, overflowing with 10 distinct rows, focused
//! via a production click:
//!   1. Insert the whole body (a version-bumping edit → full-field repaint), so
//!      the caret lands at the END, scrolled to reveal the BOTTOM rows —
//!      correctly rendered. Capture the framebuffer (`bottom`).
//!   2. Walk the caret UP one line per partial frame to the TOP. Correct
//!      behavior scrolls the body back to reveal the HEAD rows; capture the
//!      framebuffer (`top`).
//!   3. Count physical pixels in the viewport's MIDDLE ROW band (row 1 of 3, so
//!      NEITHER the top-line caret nor the bottom-line caret sits in it) that
//!      changed between `bottom` and `top`.
//!
//! The middle row shows a BOTTOM-window line before the walk and a HEAD-window
//! line after — different glyphs across the whole row — so a correct body
//! repaint changes many pixels there. Pre-fix the caret-sliver-only damage never
//! reaches the middle row, so the frozen body leaves it byte-identical (~zero
//! changed) → RED. Post-fix the nav that scrolls the area escalates to a
//! whole-content-band repaint → the body scrolls → many changed pixels → GREEN.
//! A positive control asserts the `bottom` middle row has ink.
//!
//! Band-aid-immune: REAL rendered pixels moving to the scrolled position in a
//! region no caret occupies. Adversarial CJK arm exercises the vscroll
//! predictor's model-byte / paragraph-byte line-box mapping.
//!
//! ## DO NOT
//! Do NOT widen to a forced full clear — that masks the freeze. Do NOT
//! `#[ignore]`, delete, or weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, Point, WindowId};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, text_area, TextArea, TextAreaHandle};

// ── on_main singleton-worker serializer (proven pixel-witness idiom). ──────────

use openapp_widgets_testkit::on_main;

const WINDOW_SIZE: Size = Size {
    width: 400.0,
    height: 320.0,
};

/// Field-well width (logical) — wide enough that each short row fits on ONE
/// visual line (no soft wrap), so the paragraph has exactly one line per `\n`.
const FIELD_WELL: f32 = 300.0;

/// The row cap — 3 rows. 10 rows of body overflow it by ~7 rows.
const MAX_ROWS: usize = 3;

/// Per-channel delta above which a pixel counts as "changed".
const DELTA: u8 = 40;

/// The body-scroll must change at LEAST this many physical pixels in the middle
/// row. The fixed path (a bottom-window row vs a head-window row — entirely
/// different glyphs) changes many; the frozen (pre-fix) body changes ~zero.
const SCROLL_MIN: u32 = 60;

fn install_defaults() {
    install_default_text_model_registry_factory();
}

/// Count physical pixels in `[px0,px1) × [py0,py1)` whose max per-channel delta
/// between the two framebuffers exceeds [`DELTA`].
#[allow(clippy::too_many_arguments)]
fn changed_in_band(a: &[u8], b: &[u8], pw: u32, px0: u32, px1: u32, py0: u32, py1: u32) -> u32 {
    let row = (pw as usize) * 4;
    let mut n = 0u32;
    for y in py0..py1 {
        for x in px0..px1 {
            let o = (y as usize) * row + (x as usize) * 4;
            let d = (0..3)
                .map(|c| (a[o + c] as i32 - b[o + c] as i32).abs())
                .max()
                .unwrap_or(0);
            if d > DELTA as i32 {
                n += 1;
            }
        }
    }
    n
}

/// Count non-background (dark) pixels in `[px0,px1) × [py0,py1)` of `fb`.
#[allow(clippy::too_many_arguments)]
fn ink_in_band(fb: &[u8], pw: u32, px0: u32, px1: u32, py0: u32, py1: u32) -> u32 {
    let row = (pw as usize) * 4;
    let mut n = 0u32;
    for y in py0..py1 {
        for x in px0..px1 {
            let o = (y as usize) * row + (x as usize) * 4;
            if fb[o] < 0xC0 || fb[o + 1] < 0xC0 || fb[o + 2] < 0xC0 {
                n += 1;
            }
        }
    }
    n
}

/// Build a `WidgetApp` whose root is a `.max_rows(3)`-capped `TextArea` in a
/// fixed-width well, pinned top-left.
fn build_app() -> (
    WidgetApp,
    TextAreaHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    let model = EditHistory::new(openapp_text::GapBuffer::new());
    let builder = text_area(model).max_rows(Some(MAX_ROWS));
    let handle = builder.handle();
    let area: TextArea<EditHistory<openapp_text::GapBuffer>> = builder.build();
    let well =
        openapp_widget::build_arena::paint_build(|| container().width(FIELD_WELL).body(area));
    let root = || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

/// The shared VISUAL assertion, parameterized on the overflowing multi-line
/// `body` (each `\n`-separated row must have glyphs distinct from its
/// neighbours across the whole row).
fn assert_caret_nav_vscroll_repaints(label: &str, body: &str) {
    install_defaults();
    let (app, handle) = openapp_widget::build_arena::paint_build(build_app);
    let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert!(
        h.partial_repaint_engaged(),
        "[{label}] partial repaint must be engaged for the freeze to be observable"
    );

    let area_id = handle
        .widget_id()
        .expect("area widget id populated after first layout");
    let rect0 = h
        .app_mut()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .bounds_for_test_support()
        .get(area_id)
        .expect("area has committed bounds");

    // Focus, then insert the whole body in ONE version-bumping edit → full-field
    // repaint, so the caret lands at END scrolled to the BOTTOM, correctly
    // rendered (the freeze is a NAV-only defect).
    let center = Point::new(
        rect0.origin.x + rect0.size.width * 0.5,
        rect0.origin.y + rect0.size.height * 0.5,
    );
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = center;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    h.tick();
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: body.to_string(),
            }
            .build(),
        );
        h.tick()
    };
    h.tick();
    assert_eq!(
        handle.length(),
        body.len(),
        "[{label}] the full body must have been inserted"
    );

    let bottom = h.framebuffer_rgba();

    // Re-read committed bounds.
    let rect = h
        .app_mut()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .bounds_for_test_support()
        .get(area_id)
        .expect("area still has bounds");

    // The viewport MIDDLE-ROW band: the central ~20% of the box height (row 1 of
    // 3) so NEITHER the top-line caret (row 0) nor the bottom-line caret (row 2)
    // sits inside it. x spans the content width (small edge insets).
    let (pw, ph) = h.physical_size();
    let px0 = ((rect.origin.x + 4.0) as i32).max(0) as u32;
    let px1 = (((rect.origin.x + rect.size.width - 4.0) as i32).max(0) as u32).min(pw);
    let py0 = ((rect.origin.y + rect.size.height * 0.40) as i32).max(0) as u32;
    let py1 = (((rect.origin.y + rect.size.height * 0.60) as i32).max(0) as u32).min(ph);

    // Positive control: the bottom window's middle row HAS ink.
    let bottom_ink = ink_in_band(&bottom, pw, px0, px1, py0, py1);
    assert!(
        bottom_ink >= 20,
        "[{label}] expected the overflowing bottom window to fill the middle row \
         with ink (got {bottom_ink}); the scenario is not overflowing as intended"
    );

    // Walk the caret UP one line per partial frame to the TOP. Row count is an
    // upper bound on line moves; extra presses at the top are no-ops.
    let lines = body.split('\n').count();
    for _ in 0..(lines + 2) {
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::ArrowUp,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };
    }

    assert!(
        !h.last_frame_was_full_clear(),
        "[{label}] the assertion frame must be a partial repaint, not a full clear"
    );

    let top = h.framebuffer_rgba();

    let changed = changed_in_band(&bottom, &top, pw, px0, px1, py0, py1);
    openapp_widgets_testkit::dump(
        &mut h,
        &format!(
            "pixel_cf_caret_nav_vscroll_repaint_freeze/cf_caret_nav_vscroll_freeze_{label}_top"
        ),
    )
    .expect("scenario dump");

    assert!(
        changed >= SCROLL_MIN,
        "[{label}] caret nav UP scrolled the overflowing area back to its head, \
         but only {changed} physical pixels changed in the middle row \
         x=[{px0},{px1}] y=[{py0},{py1}] (need >= {SCROLL_MIN}). ~0 changed = the \
         text BODY froze: the nav raised only caret-sliver damage, so under \
         partial repaint the scrolled-out lines were never cleared. The nav that \
         changes the vertical scroll must repaint the whole content band."
    );
}

/// 10 rows, each a distinct letter repeated across the whole row (so any two
/// rows differ across their full width — a one-digit `lineN` delta would be too
/// small to read at the pixel level).
fn distinct_ascii_rows() -> String {
    (0..10)
        .map(|i| ((b'A' + i as u8) as char).to_string().repeat(9))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 10 rows of distinct full-width Hiragana (multi-byte; exercises the vscroll
/// predictor's model-byte → paragraph-byte line-box mapping).
fn distinct_cjk_rows() -> String {
    ['あ', 'い', 'う', 'え', 'お', 'か', 'き', 'く', 'け', 'こ']
        .iter()
        .map(|c| c.to_string().repeat(6))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn caret_nav_vscroll_repaints_body_ascii() {
    on_main(|| {
        assert_caret_nav_vscroll_repaints("ascii", &distinct_ascii_rows());
    });
}

#[test]
fn caret_nav_vscroll_repaints_body_cjk() {
    on_main(|| {
        assert_caret_nav_vscroll_repaints("cjk", &distinct_cjk_rows());
    });
}
