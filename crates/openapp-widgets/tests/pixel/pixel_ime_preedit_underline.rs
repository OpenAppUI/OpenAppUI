//! VISUAL (framedump) witness — Card **UL-preedit-underline-render** (P3).
//!
//! The bug is ON SCREEN: the four registered-model text widgets' paint bodies
//! never consult `TextModel::composition_range()`, so an in-flight IME
//! composition (marked pre-edit) renders PIXEL-IDENTICAL to already-committed
//! text — there is no native "composition in progress" underline under the
//! preedit run. `code_area` already draws one (`code_area.rs`); the four
//! registered widgets did not.
//!
//! ## What this pins (real partial-repaint path — NO forced full clear)
//!
//! For each covered widget, through the REAL `HeadlessHarness` partial-repaint
//! lifecycle, TWO frames of the SAME focused field are captured with IDENTICAL
//! setup + tick counts (so the caret-blink phase + glyph layout match exactly):
//!
//!   * **COMPOSED** — `UiEvent::ImeComposition { preedit }`: the text sits in the
//!     model with a MARKED composition range, so `composition_range()` is `Some`.
//!   * **TYPED** — `UiEvent::ImeCommit { text }` of the same string: identical
//!     glyphs at the identical caret, but the composition is COMMITTED, so
//!     `composition_range()` is `None`.
//!
//! Because the two frames share glyphs + caret pixel-for-pixel, the ONLY thing
//! that can differ is the composition underline. The witness counts physical
//! pixels in the field's text band that CHANGED between the two frames:
//!
//!   * Pre-fix: the composed frame draws NO underline → the two frames are
//!     pixel-identical over the band → ~0 changed → RED.
//!   * Post-fix: the composed frame draws the preedit underline spanning exactly
//!     the composition run → a wide horizontal ink run appears in the composed
//!     frame only → dozens of changed pixels → GREEN.
//!
//! The assertion reads the raw framebuffer delta (never a source string / op
//! count proxy) and both PNGs are dumped for review (LOOK at the underline).
//!
//! ## Adversarial payloads
//!
//! CJK (wide, high-coverage — the canonical composition) and plain ASCII "abc"
//! (the card's literal example). Each produces a wide underline run.
//!
//! ## AP#18 revert-replay (stated for the maker)
//!
//! Neuter `paint_preedit_underline` (empty its body) OR remove its call in a
//! widget's paint body → the composed frame draws no underline → the composed
//! and typed frames are again pixel-identical → the changed-pixel count drops
//! to ~0 → this witness re-REDs.
//!
//! ## DO NOT
//! Do NOT widen to a forced full clear (`resize` / full-window damage). Do NOT
//! `#[ignore]`, delete, or weaken / invert the assertions.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_text_area_bound, rich_text_field_bound, text_area, text_field};

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 400.0,
};

/// Per-channel delta above which a pixel counts as "changed" (AA / re-clear
/// rounding noise is under ~16).
const DELTA: u8 = 40;

/// Minimum changed-pixel count in the field's text band a real underline
/// produces. Both frames share glyphs + caret (matched setup + ticks), so the
/// ONLY difference is the underline — a wide horizontal ink run. Pre-fix the
/// count is ~0; the fixed underline changes many dozens. Comfortably between.
const INK_MIN: u32 = 25;

fn install_defaults() {
    openapp_text::caret::install_default_text_model_registry_factory();
}

/// A freshly-built app rooted at one registered text widget, paired with a
/// deferred reader for the field's `WidgetId` (minted only once the harness
/// mounts + ticks).
type AppUnderTest = (WidgetApp, Box<dyn Fn() -> Option<WidgetId>>);

/// Count physical pixels in the band whose max per-channel delta between the two
/// framebuffers exceeds `DELTA`.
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

/// Mount `build`'s app, tick to mint the id + lay out, focus the field, and run
/// `drive` (the IME event) then capture the framebuffer + the field rect.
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

/// Render one COMPOSED frame + one TYPED frame of the SAME field and assert the
/// composed frame carries underline ink the typed frame lacks.
fn assert_underline_only_when_composing(label: &str, text: &str, build: impl Fn() -> AppUnderTest) {
    set_reduce_motion_for_test(true);
    install_defaults();
    assert!(
        openapp_paint::partial_repaint_engaged(),
        "[{label}] partial repaint must be engaged (production default)"
    );

    let preedit = text.to_string();
    let commit = text.to_string();

    // COMPOSED — the text is marked as an in-flight composition.
    let (fb_composed, rect, mut hc) = render_frame(&build, &move |h| {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: preedit.clone(),
            cursor: Some((preedit.len(), preedit.len())),
        });
    });

    // TYPED — the SAME string COMMITTED (no marked range).
    let (fb_typed, rect_t, mut ht) = render_frame(&build, &move |h| {
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: commit.clone(),
        });
    });

    assert_eq!(
        rect, rect_t,
        "[{label}] both harnesses must lay the field out identically so the \
         framebuffer bands align"
    );

    // Dump both frames for review (LOOK at the underline).
    let dir = openapp_widgets_testkit::dump::dump_dir("ime-pixel");
    openapp_widgets_testkit::dump(
        &mut hc,
        &format!("ime-pixel/ime_underline_{label}_composed"),
    )
    .expect("scenario dump");
    openapp_widgets_testkit::dump(&mut ht, &format!("ime-pixel/ime_underline_{label}_typed"))
        .expect("scenario dump");

    // The field's inner text band (physical px, scale 1.0), inset a couple px off
    // each edge so the pill border / focus ring do not dominate.
    let (pw, ph) = hc.physical_size();
    let px0 = ((rect.origin.x + 3.0) as i32).max(0) as u32;
    let px1 = (((rect.origin.x + rect.size.width - 3.0) as i32).max(0) as u32).min(pw);
    let py0 = ((rect.origin.y + 2.0) as i32).max(0) as u32;
    let py1 = (((rect.origin.y + rect.size.height - 2.0) as i32).max(0) as u32).min(ph);

    let changed = changed_in_band(&fb_composed, &fb_typed, pw, px0, px1, py0, py1);
    assert!(
        changed >= INK_MIN,
        "[{label}] composing '{text}' produced only {changed} changed pixels vs \
         the committed frame (need >= {INK_MIN}). The marked preedit must draw a \
         composition underline the committed text lacks — the ONLY difference \
         between the two frames. ~0 changed = the paint body ignores \
         composition_range() (the bug). PNGs dumped to {dir:?}."
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// TextField
// ═══════════════════════════════════════════════════════════════════════════

fn text_field_app() -> AppUnderTest {
    let b = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
    let handle = b.handle();
    let w = b.build();
    let app = WidgetApp::new_once(move || WidgetApp::root(w));
    (app, Box::new(move || handle.widget_id()))
}

#[test]
fn text_field_composition_underlines_cjk() {
    on_main(|| {
        assert_underline_only_when_composing("text_field_cjk", "こんにちは", text_field_app)
    });
}

#[test]
fn text_field_composition_underlines_ascii() {
    on_main(|| assert_underline_only_when_composing("text_field_abc", "abc", text_field_app));
}

// ═══════════════════════════════════════════════════════════════════════════
// TextArea
// ═══════════════════════════════════════════════════════════════════════════

fn text_area_app() -> AppUnderTest {
    let b = text_area(EditHistory::new(openapp_text::GapBuffer::new()));
    let handle = b.handle();
    let w = b.build();
    let app = WidgetApp::new_once(move || WidgetApp::root(w));
    (app, Box::new(move || handle.widget_id()))
}

#[test]
fn text_area_composition_underlines_cjk() {
    on_main(|| assert_underline_only_when_composing("text_area_cjk", "こんにちは", text_area_app));
}

#[test]
fn text_area_composition_underlines_ascii() {
    on_main(|| assert_underline_only_when_composing("text_area_abc", "abc", text_area_app));
}

// ═══════════════════════════════════════════════════════════════════════════
// RichTextField / RichTextArea
// ═══════════════════════════════════════════════════════════════════════════

fn rich_text_field_app() -> AppUnderTest {
    let sig = Signal::new(String::new());
    let b = rich_text_field_bound(sig);
    let handle = b.handle();
    let w = b.build();
    let app = WidgetApp::new_once(move || WidgetApp::root(w));
    (app, Box::new(move || handle.widget_id()))
}

fn rich_text_area_app() -> AppUnderTest {
    let sig = Signal::new(String::new());
    let b = rich_text_area_bound(sig);
    let handle = b.handle();
    let w = b.build();
    let app = WidgetApp::new_once(move || WidgetApp::root(w));
    (app, Box::new(move || handle.widget_id()))
}

#[test]
fn rich_text_field_composition_underlines() {
    on_main(|| {
        assert_underline_only_when_composing(
            "rich_text_field_cjk",
            "こんにちは",
            rich_text_field_app,
        )
    });
}

#[test]
fn rich_text_area_composition_underlines() {
    on_main(|| {
        assert_underline_only_when_composing("rich_text_area_cjk", "こんにちは", rich_text_area_app)
    });
}
