//! VISUAL (framedump) witness — Card **CF-caret-nav-scroll-repaint-freeze** (P1).
//!
//! The bug is ON SCREEN. A single-line `TextField` whose content is WIDER than
//! its box keeps the caret visible by horizontally SCROLLING the text
//! (`TextField::caret_scroll_offset` re-homes `self.scroll_offset` during
//! paint). When keyboard caret navigation pushes the caret past a scroll edge,
//! the whole visible text band SHIFTS — but the only damage the nav raised is
//! `EventCtx::damage_caret`, a thin sliver over the caret's own (barely-moving)
//! screen position. Under production PARTIAL repaint that sliver is the entire
//! damage clip, so `paint_subtree` repaints only the caret column and the text
//! BODY freezes: the scrolled-out glyphs stay frozen on screen while the caret
//! walks over them.
//!
//! ## What this pins (real partial-repaint path — NO forced full clear)
//!
//! A narrow (`container().width(220)`) single-line field, overflowing with a
//! long sentence, focused via a production click:
//!   1. Type the sentence one char per partial frame — the caret ends at the
//!      END, scrolled to reveal the TAIL. Capture the framebuffer (`tail`).
//!   2. Walk the caret LEFT one grapheme per partial frame all the way to
//!      HOME. Correct behavior scrolls the body back to reveal the HEAD;
//!      capture the framebuffer (`home`).
//!   3. Count physical pixels in the field's INTERIOR MIDDLE stripe (well
//!      inside both scroll edges, so NEITHER caret position sits in it) that
//!      changed between `tail` and `home`.
//!
//! The middle stripe shows the sentence's TAIL window before the walk and its
//! HEAD window after — completely different glyphs — so a correct body repaint
//! changes many pixels there. Pre-fix the caret-sliver-only damage never
//! reaches the middle stripe, so the frozen body leaves it byte-identical
//! (~zero changed) → RED. Post-fix the nav that scrolls the field escalates to
//! a whole-content-band repaint → the body scrolls → hundreds of changed pixels
//! → GREEN. A positive control asserts the `tail` middle stripe actually has
//! ink (so the test cannot pass vacuously on an empty band). Both frames are
//! dumped for review.
//!
//! Band-aid-immune: asserts REAL rendered pixels moving to the scrolled
//! position in a region no caret ever occupies — not a flag, a scroll value, or
//! an op-stream shape. Adversarial CJK arm (full-width, multi-byte glyphs)
//! exercises the predictor's model-byte / paragraph-byte mapping.
//!
//! ## DO NOT
//! Do NOT widen to a forced full clear (`resize` / full-window damage) — that
//! masks the very freeze defect. Do NOT `#[ignore]`, delete, or weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, Point, WindowId};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, text_field, TextField, TextFieldHandle};

// ── on_main singleton-worker serializer (the proven pixel-witness idiom — a
//    fresh cargo OS thread would panic at the main-thread-pinned signals
//    runtime under nextest). ──────────────────────────────────────────────────

use openapp_widgets_testkit::on_main;

const WINDOW_SIZE: Size = Size {
    width: 640.0,
    height: 200.0,
};

/// Field-well width (logical). Its inner text box is ~208px, so both sentences
/// below overflow it and the field must scroll to keep the caret visible.
const FIELD_WELL: f32 = 220.0;

/// Per-channel delta above which a pixel counts as "changed" (AA / re-clear
/// rounding noise sits under ~16).
const DELTA: u8 = 40;

/// The body-scroll must change at LEAST this many physical pixels in the middle
/// stripe. The fixed path (head window vs tail window — entirely different
/// glyphs) changes many hundreds; the frozen (pre-fix) body changes ~zero,
/// since no caret ever sits in the middle stripe. Comfortably between the two.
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

/// Count non-background pixels in `[px0,px1) × [py0,py1)` of framebuffer `fb`
/// (the light-theme window/field is near-white; ink is dark).
#[allow(clippy::too_many_arguments)]
fn ink_in_band(fb: &[u8], pw: u32, px0: u32, px1: u32, py0: u32, py1: u32) -> u32 {
    // Field pill is white-ish; count any pixel meaningfully darker than 0xC0.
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

/// Build a `WidgetApp` whose root is a narrow single-line `TextField` pinned
/// top-left (a wide empty background lies to its right).
fn build_app() -> (
    WidgetApp,
    TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    let model = EditHistory::new(openapp_text::GapBuffer::new());
    let builder = text_field(model);
    let handle = builder.handle();
    let field: TextField<EditHistory<openapp_text::GapBuffer>> = builder.build();
    let well =
        openapp_widget::build_arena::paint_build(|| container().width(FIELD_WELL).body(field));
    let root = || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

/// The shared VISUAL assertion, parameterized on the overflowing `sentence`.
fn assert_caret_nav_scroll_repaints(label: &str, sentence: &str) {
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

    // Focus, then type the whole sentence one char per partial frame (each
    // insert bumps `version` → full-field repaint, so the tail renders
    // correctly here — the freeze is a NAV-only defect).
    let center = Point::new(
        field_rect.origin.x + field_rect.size.width * 0.5,
        field_rect.origin.y + field_rect.size.height * 0.5,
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
    for ch in sentence.chars() {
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
    h.tick();
    assert_eq!(
        handle.length(),
        sentence.len(),
        "[{label}] the full sentence must have been inserted"
    );

    // The caret now sits at END, scrolled to reveal the TAIL. Snapshot it.
    let tail = h.framebuffer_rgba();

    // Re-read the committed bounds (a resize is possible during typing).
    let field_rect = h
        .app_mut()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .bounds_for_test_support()
        .get(field_id)
        .expect("field still has bounds");

    // The INTERIOR MIDDLE stripe: inset ~34px from each edge so NEITHER the
    // END caret (right edge) nor the HOME caret (left edge) sits inside it —
    // the stripe therefore contains ONLY body glyphs in both frames.
    let (pw, ph) = h.physical_size();
    let px0 = ((field_rect.origin.x + 34.0) as i32).max(0) as u32;
    let px1 = (((field_rect.origin.x + field_rect.size.width - 34.0) as i32).max(0) as u32).min(pw);
    let py0 = ((field_rect.origin.y + 2.0) as i32).max(0) as u32;
    let py1 = (((field_rect.origin.y + field_rect.size.height - 2.0) as i32).max(0) as u32).min(ph);

    // Positive control: the tail window's middle stripe HAS ink (so a frozen
    // frame cannot pass by both frames being blank).
    let tail_ink = ink_in_band(&tail, pw, px0, px1, py0, py1);
    assert!(
        tail_ink >= 40,
        "[{label}] expected the overflowing tail to fill the middle stripe with \
         ink (got {tail_ink}); the test scenario is not overflowing as intended"
    );

    // Walk the caret LEFT one grapheme per partial frame to HOME. `chars().count()`
    // is an upper bound on graphemes; extra presses at HOME are no-ops.
    for _ in 0..sentence.chars().count() {
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::ArrowLeft,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };
    }

    // Prove we are asserting on a REAL steady partial frame, not a full clear
    // that would mask the freeze.
    assert!(
        !h.last_frame_was_full_clear(),
        "[{label}] the assertion frame must be a partial repaint, not a full clear"
    );

    let home = h.framebuffer_rgba();

    let changed = changed_in_band(&tail, &home, pw, px0, px1, py0, py1);
    openapp_widgets_testkit::dump(
        &mut // Dump the final (home) frame for LOOK-review of the scrolled body.
    h,
        &format!(
            "pixel_cf_caret_nav_scroll_repaint_freeze/cf_caret_nav_scroll_freeze_{label}_home"
        ),
    )
    .expect("scenario dump");

    assert!(
        changed >= SCROLL_MIN,
        "[{label}] caret nav to HOME scrolled the overflowing field back to its \
         head, but only {changed} physical pixels changed in the middle stripe \
         x=[{px0},{px1}] y=[{py0},{py1}] (need >= {SCROLL_MIN}). ~0 changed = the \
         text BODY froze: the nav raised only caret-sliver damage, so under \
         partial repaint the scrolled-out glyphs were never cleared. The nav \
         that changes the horizontal scroll must repaint the whole content band."
    );
}

#[test]
fn caret_nav_scroll_repaints_body_ascii() {
    on_main(|| {
        assert_caret_nav_scroll_repaints(
            "ascii",
            "is this a perf case? We should cap the frames at some point",
        );
    });
}

/// Adversarial arm: full-width, multi-byte CJK glyphs. Exercises the scroll
/// predictor's model-byte → paragraph-byte caret-x resolution on non-ASCII
/// content (the historical bug-trigger class).
#[test]
fn caret_nav_scroll_repaints_body_cjk() {
    on_main(|| {
        assert_caret_nav_scroll_repaints(
            "cjk",
            "これはとても長い日本語の文章でスクロールを確認します",
        );
    });
}
