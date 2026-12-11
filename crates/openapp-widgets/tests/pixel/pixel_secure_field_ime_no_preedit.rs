//! VISUAL (framedump) witness — a `password(true)` field mid-IME-composition
//! renders NO preedit on screen (point 1 defense + point 2 fix).
//!
//! ## What this pins
//!
//! A secure (`password(true)`) `TextField` must never paint the raw characters
//! of an in-flight IME composition. On this branch the on-screen glyphs are
//! already bullet-masked (`password_substitute` (deleted in tt-3, now DisplayMap)), so the SCREEN never shows raw
//! preedit glyphs. The security fix goes further: a secure field is not an IME
//! model target at all, so an `ImeComposition` is INERT — nothing (masked or
//! not) is stored, and the field paints exactly as it did before the composition.
//!
//! Through the REAL `HeadlessHarness` partial-repaint lifecycle this captures
//! three frames of the SAME focused secure field, identically laid out:
//!
//!   * **BASELINE** — focused, empty, NO composition.
//!   * **COMPOSED** — focused, then `UiEvent::ImeComposition { "abcdef" }`.
//!   * **COMMITTED-BULLETS** (non-vacuity oracle) — a secure field BUILT with
//!     content "abcdef", focused: paints six redaction bullets.
//!
//! and asserts, over the field's inner text band:
//!
//!   1. `changed(COMPOSED, BASELINE)` is ~0 — composing into a secure field
//!      leaves NOTHING on screen (no preedit, masked or raw). RED at HEAD /
//!      under AP#18: the composition lands in the model → six bullets appear in
//!      the COMPOSED frame → the band changes by dozens of pixels.
//!   2. `changed(COMMITTED-BULLETS, BASELINE)` is large — six bullets DO change
//!      the band, so assertion (1) is not trivially true over a dead band (the
//!      band genuinely renders content when content exists).
//!
//! Both non-baseline PNGs are dumped for review (LOOK: the composed frame is
//! blank like the baseline; the committed frame shows bullets — and NEITHER
//! ever shows raw `abcdef` glyphs).
//!
//! ## AP#18 revert-replay
//!
//! Restore the secure field as an IME model target (remove
//! `&& !w.secure_text_input()` from `Runtime::focused_is_ime_model_target`) →
//! the COMPOSED frame stores + paints six bullets → `changed(COMPOSED, BASELINE)`
//! jumps from ~0 into the INK_MIN band → assertion (1) re-REDs.
//!
//! ## DO NOT widen to a forced full clear, `#[ignore]`, delete, or weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 400.0,
};

/// Per-channel delta above which a pixel counts as changed (AA / re-clear noise
/// is under ~16).
const DELTA: u8 = 40;

/// A secure composition leaves the band UNTOUCHED — allow only a few pixels of
/// caret-AA / re-clear noise. Six painted bullets change many dozens; this sits
/// comfortably below that.
const MAX_QUIET: u32 = 12;

/// Six redaction bullets paint at least this many band pixels — the non-vacuity
/// floor proving the band renders content when content exists.
const INK_MIN: u32 = 25;

fn install_defaults() {
    openapp_text::caret::install_default_text_model_registry_factory();
}

type AppUnderTest = (WidgetApp, Box<dyn Fn() -> Option<WidgetId>>);

/// A secure field seeded with `content` (empty for the composed/baseline arms).
fn secure_field_app(content: &'static str) -> AppUnderTest {
    let b = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        content.to_string(),
    )))
    .password(true);
    let handle = b.handle();
    let w = b.build();
    let app = WidgetApp::new_once(move || WidgetApp::root(w));
    (app, Box::new(move || handle.widget_id()))
}

fn changed_in_band(
    fb_a: &[u8],
    fb_b: &[u8],
    pw: u32,
    px0: u32,
    px1: u32,
    py0: u32,
    py1: u32,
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
            if d > DELTA as i32 {
                n += 1;
            }
        }
    }
    n
}

/// Mount, tick to lay out, focus the field, run `drive`, tick, capture the RGBA
/// framebuffer + the field rect.
fn render_frame(
    build: &dyn Fn() -> AppUnderTest,
    drive: &dyn Fn(&mut HeadlessHarness<WidgetApp>),
) -> (Vec<u8>, Rect, HeadlessHarness<WidgetApp>) {
    let (app, id_reader) = build();
    let mut h = HeadlessHarness::new(app, WIN);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let id = id_reader().expect("field must have minted a WidgetId after mount");
    let rect = {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = id;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let field_id: WidgetId = __w606_input_1;

        let rect = h.widget_bounds(field_id).expect("field must be laid out");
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
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    drive(&mut h);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let fb = h.framebuffer_rgba();
    (fb, rect, h)
}

#[test]
fn secure_field_composition_renders_nothing() {
    on_main(|| {
        set_reduce_motion_for_test(true);
        install_defaults();
        assert!(
            openapp_paint::partial_repaint_engaged(),
            "partial repaint must be engaged (production default)"
        );

        // BASELINE — focused, empty, no composition.
        let (fb_baseline, rect, _hb) = render_frame(&|| secure_field_app(""), &|_h| {});

        // COMPOSED — focused, then an IME composition of six ASCII chars. With the
        // fix this is inert (secure field is not an IME model target).
        let (fb_composed, rect_c, mut hc) = render_frame(&|| secure_field_app(""), &|h| {
            let _ = h.dispatch_event(&UiEvent::ImeComposition {
                preedit: "abcdef".to_string(),
                cursor: Some((6, 6)),
            });
        });

        // COMMITTED-BULLETS — a secure field BUILT with "abcdef": six bullets.
        let (fb_bullets, rect_b, mut hbul) = render_frame(&|| secure_field_app("abcdef"), &|_h| {});

        assert_eq!(
            rect, rect_c,
            "composed frame must lay the field out identically"
        );
        assert_eq!(
            rect, rect_b,
            "bullets frame must lay the field out identically"
        );

        // Dump for review (LOOK: composed == blank baseline; bullets shows dots).
        let dir = openapp_widgets_testkit::dump::dump_dir("ime-pixel");
        openapp_widgets_testkit::dump(&mut hc, "ime-pixel/secure_ime_composed")
            .expect("scenario dump");
        openapp_widgets_testkit::dump(&mut hbul, "ime-pixel/secure_ime_committed_bullets")
            .expect("scenario dump");

        let (pw, ph) = hc.physical_size();
        let px0 = ((rect.origin.x + 3.0) as i32).max(0) as u32;
        let px1 = (((rect.origin.x + rect.size.width - 3.0) as i32).max(0) as u32).min(pw);
        let py0 = ((rect.origin.y + 2.0) as i32).max(0) as u32;
        let py1 = (((rect.origin.y + rect.size.height - 2.0) as i32).max(0) as u32).min(ph);

        // (2) Non-vacuity: six bullets DO change the band vs the empty baseline.
        let bullets_changed = changed_in_band(&fb_bullets, &fb_baseline, pw, px0, px1, py0, py1);
        assert!(
            bullets_changed >= INK_MIN,
            "non-vacuity: a secure field with committed 'abcdef' must paint >= \
             {INK_MIN} band pixels of bullets vs the empty baseline (got \
             {bullets_changed}); otherwise assertion (1) would be trivially true \
             over a dead band"
        );

        // (1) The security property: composing leaves the band UNCHANGED.
        let composed_changed = changed_in_band(&fb_composed, &fb_baseline, pw, px0, px1, py0, py1);
        assert!(
            composed_changed <= MAX_QUIET,
            "composing 'abcdef' into a password(true) field changed {composed_changed} \
             band pixels vs the empty baseline (allowed <= {MAX_QUIET}). A secure \
             field must be INERT to IME composition: nothing — neither raw glyphs \
             nor bullets — may appear on screen. A large delta = the preedit \
             entered the model + painted (the leak). PNGs dumped to {dir:?}."
        );
    });
}
