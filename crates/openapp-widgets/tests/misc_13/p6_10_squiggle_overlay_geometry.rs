//! **INTENTIONAL RED — Phase 6 p6-10 (squiggle paint-overlay, D8) BEHAVIORAL
//! acceptance witness: the misspelled-word squiggle covers EXACTLY the word's
//! layout band and NOTHING else.**
//!
//! Authored AT EXECUTION (a behavioral RED cannot pre-compile against the absent
//! overlay helper), so it lands GREEN on the same commit as the p6-10 overlay
//! wiring. The INDEX BEHAVIORAL registry (card p6-10) specifies it:
//! "given a model with a known misspelled word range, the paint pass emits a
//! wavy-underline primitive whose painted rect(s) cover EXACTLY that word's
//! layout rect(s) and nothing else (assert the recorded paint-primitive geometry
//! against the word's `selection_rects` rects — squiggle-range correctness)."
//!
//! # Band-aid-immune observable (AP#15)
//!
//! The observable is the REAL recorded `FillRect` rect geometry the production
//! paint body emitted into a [`MockPainter`] — the literal rectangles, compared
//! against the independently-computed `selection_rects(6..11)` ground truth from
//! the SAME shaped paragraph the paint body lays out. There is NO return value,
//! NO trace, NO count to spoof: the squiggle either painted bristle rects inside
//! (and only inside) the word's layout band, or it did not, and the recorded rect
//! coordinates report the truth.
//!
//! The model is `"hello wrold ok"` with the single misspelled word `"wrold"` at
//! bytes `6..11`, a CORRECTLY-spelled word before (`"hello"`, 0..5) and after
//! (`"ok"`, 12..14). The misspelled range is injected DETERMINISTICALLY via a
//! scripted test-double `SpellCheckProvider` (flags only `"wrold"`) round-tripped
//! through the production §13.3 worker path (noop spawner → drain → apply), so the
//! squiggle `Signal` holds exactly `[6..11]` — NO real `NSSpellChecker`.
//!
//! Squiggle bristles are identified among the recorded fills by their color (the
//! theme ERROR color, `Theme::light().error`), which is
//! distinct from the caret/text color (black) and the background `fill_rrect`
//! (transparent), so the caret + bg are excluded by construction.
//!
//! Three assertions:
//!
//! 1. **COVERAGE** — the squiggle bristle union spans the word's full horizontal
//!    extent within the word band. A "paint nothing" cheat → empty squiggle set →
//!    fails the span assertion → RED.
//! 2. **CONFINEMENT (D8's crux)** — NO squiggle bristle falls outside the
//!    misspelled word's `selection_rects` band; none over `"hello"` or `"ok"`. A
//!    "underline the whole line" cheat (ignoring the range) → bristles over the
//!    correct words → fails → RED.
//! 3. **EMPTY-SET** — a field with an EMPTY misspelled set paints ZERO
//!    squiggle-colored rects (only caret + bg). Pins that the overlay does not
//!    paint when there is nothing to mark.
//!
//! # AP#18 revert-replay (stated for the maker)
//!
//! Reverting `paint_misspelled_squiggles` or its call in `TextField::paint` makes
//! the paint body draw bg + paragraph (+ caret) only — the `FillRect` set then
//! contains NO error-colored rect inside the word band → the COVERAGE assertion
//! fails → the witness re-REDs. A witness pinning an OLD shape is RE-POINTED with
//! an honest note, never satisfied by reverting correct production code.
//!
//! is_red = false — GREEN acceptance test authored AT EXECUTION against the landed
//! squiggle overlay (the `fill_rect` bristle realization, `-a` scope).
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.
//!
//! Registry: docs/build/phase6-RichText/INDEX.md § Behavioral witnesses, card
//! p6-10. Spec: p6-10-squiggle-paint-overlay.md (Acceptance gate, Behavioral
//! witness). Gated `#[cfg(all(feature = "__test-support", feature = "spellcheck"))]`
//! (the MockPainter import needs `__test-support`; the counting double crosses the
//! worker boundary so the squiggle round-trip needs `spellcheck`). Run:
//! `cargo test -p openapp-widgets --features __test-support,spellcheck --test p6_10_squiggle_overlay_geometry`.

use openapp_async::{install_spawner, noop_spawner};
use openapp_geo::{Insets, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_text::{
    EditHistory, LaidOutParagraph, MisspelledSpan, SpellCheckProvider, WordVerdict,
};
use openapp_widgets::text_field;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter, PaintCall};

// ──────────────────────────────────────────────────────────────────────────
// Fixture: one misspelled word with a correct neighbor on each side.
// ──────────────────────────────────────────────────────────────────────────

const MODEL_TEXT: &str = "hello wrold ok";
const MISSPELLED_WORD: &str = "wrold";
/// The misspelled word's byte range in `MODEL_TEXT` ("hello "=0..6, "wrold"=6..11).
const MISSPELLED_START: usize = 6;
const MISSPELLED_END: usize = 11;

/// TextField's fixed paint font size + content padding (mirrors
/// `TextField::DEFAULT_FONT_SIZE` / `TextField::PADDING`). The paint body lays
/// out the paragraph at `DEFAULT_FONT_SIZE` (NOT the cascade size) and draws it
/// at `bounds.origin + PADDING`, so the ground-truth band must use the same.
const DEFAULT_FONT_SIZE: f32 = 14.0;
const PADDING: Insets = Insets {
    top: 4.0,
    right: 6.0,
    bottom: 4.0,
    left: 6.0,
};

/// The theme ERROR color the overlay paints with (`ctx.app_theme().error`
/// under `Theme::light()`, the app theme `PaintCtx::new` installs — the
/// stock `error` role). Squiggle bristles are identified by this color, so the
/// caret (black) + bg (transparent) are excluded.
fn error_color() -> Color {
    openapp_style::Theme::light().error
}

/// The bounds the widget is painted into. Wide enough that the single line of
/// text + its squiggle fit with room to spare on each side.
const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(20.0, 12.0),
    size: Size {
        width: 360.0,
        height: 28.0,
    },
};

// ──────────────────────────────────────────────────────────────────────────
// Scripted test-double provider: flags ONLY `MISSPELLED_WORD`. `Send + 'static`
// so it crosses to the (synchronous noop) worker for the squiggle round-trip.
// ──────────────────────────────────────────────────────────────────────────

struct ScriptedProvider;
impl SpellCheckProvider for ScriptedProvider {
    fn check_word(&self, word: &str, _locale: &openapp_geo::Locale) -> WordVerdict {
        if word == MISSPELLED_WORD {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, _word: &str, _locale: &openapp_geo::Locale, _max: usize) -> Vec<String> {
        Vec::new()
    }
    fn supports_locale(&self, _locale: &openapp_geo::Locale) -> bool {
        true
    }
}

// ──────────────────────────────────────────────────────────────────────────
// Geometry helpers (band-aid-immune: read the recorded FillRect rects).
// ──────────────────────────────────────────────────────────────────────────

/// The squiggle bristle rects: every `FillRect` painted in the ERROR color. The
/// background is a `FillRrect` and the caret is a `FillRect` in `computed.color`
/// (black), so filtering on the error color isolates the squiggle bristles.
fn squiggle_rects(mock: &MockPainter) -> Vec<Rect> {
    let target = error_color();
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect {
                rect,
                paint: Paint::Solid(color),
            } if *color == target => Some(*rect),
            _ => None,
        })
        .collect()
}

/// The misspelled word's ground-truth band in WIDGET coordinates: the
/// `selection_rects(6..11)` from the SAME paragraph the paint body lays out,
/// offset by the paint anchor (`bounds.origin + PADDING`).
fn word_band() -> Vec<Rect> {
    // The paint body builds `from_simple_string(text, DEFAULT_FONT_SIZE, color)`
    // — `selection_rects` geometry is color-independent, so any color works.
    let para = LaidOutParagraph::from_simple_string(
        MODEL_TEXT,
        DEFAULT_FONT_SIZE,
        Color::rgb(0, 0, 0),
        openapp_geo::LayoutDirection::Ltr,
    );
    let anchor = openapp_geo::space::Point::<openapp_geo::space::Committed>::new(
        BOUNDS.origin.x + PADDING.left,
        BOUNDS.origin.y + PADDING.top,
    );
    para.selection_rects(MISSPELLED_START..MISSPELLED_END)
        .into_iter()
        .map(|r| {
            openapp_geo::space::Rect::new(
                r.origin.x + anchor.x,
                r.origin.y + anchor.y,
                r.size.width,
                r.size.height,
            )
        })
        .collect()
}

fn min_x(rects: &[Rect]) -> f32 {
    rects
        .iter()
        .map(|r| r.origin.x)
        .fold(f32::INFINITY, f32::min)
}
fn max_x(rects: &[Rect]) -> f32 {
    rects
        .iter()
        .map(|r| r.origin.x + r.size.width)
        .fold(f32::NEG_INFINITY, f32::max)
}

/// Drive ONE spell-check pass on `field` against the scripted provider and apply
/// it to the squiggle `Signal`, so the signal holds exactly `[6..11]`. Mirrors
/// the p6-09 correction-menu witness round-trip (the noop spawner runs the scan
/// synchronously; the worker→main deposit is drained then applied).
fn seed_misspelling(field: &openapp_widgets::TextField<EditHistory<openapp_text::GapBuffer>>) {
    field.run_spellcheck_pass_for_test(ScriptedProvider, openapp_geo::Locale::EN_US);
    let spans = field.squiggle_spans_for_test();
    assert_eq!(
        spans,
        vec![MisspelledSpan {
            start: MISSPELLED_START,
            end: MISSPELLED_END
        }],
        "the scripted provider must seed exactly the `wrold` span [6..11]; got {spans:?}"
    );
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 1 + 2 — coverage + confinement.
// ──────────────────────────────────────────────────────────────────────────

#[test]
fn squiggle_covers_misspelled_word_and_nothing_else() {
    let (squiggles, band) = on_main(|| {
        install_spawner(noop_spawner());
        let mut field =
            text_field(EditHistory::new(openapp_text::GapBuffer::from(MODEL_TEXT))).build();
        seed_misspelling(&field);
        let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
        geometry_owner.prepare(&mut field, BOUNDS);
        let mock = geometry_owner.paint_into_mock(&field);
        (squiggle_rects(&mock), word_band())
    });

    assert!(
        !band.is_empty(),
        "ground-truth `selection_rects(6..11)` must be non-empty (the witness \
         self-check — a single non-wrapping line yields one rect)"
    );

    // The squiggle MUST have painted at least one bristle (else COVERAGE fails
    // and a 'paint nothing' band-aid is caught).
    assert!(
        !squiggles.is_empty(),
        "the squiggle overlay must paint at least one error-colored FillRect \
         bristle under the misspelled word — got ZERO. (Revert of \
         `paint_misspelled_squiggles` or its call site → this re-REDs.)"
    );

    let band_min = min_x(&band);
    let band_max = max_x(&band);
    let sq_min = min_x(&squiggles);
    let sq_max = max_x(&squiggles);
    let eps = 1.0_f32; // one bristle-stride of slack at each edge.

    // ── Observable 1 — COVERAGE: the bristle union spans the word's full
    //    horizontal extent within the word band. ──
    assert!(
        sq_min >= band_min - eps,
        "squiggle left edge {sq_min} must be within the word band left {band_min} \
         (- eps); a bristle starting before the word means it bleeds onto `hello`."
    );
    assert!(
        sq_max <= band_max + eps,
        "squiggle right edge {sq_max} must be within the word band right {band_max} \
         (+ eps); a bristle past the word means it bleeds onto `ok`."
    );
    let band_width = band_max - band_min;
    let sq_width = sq_max - sq_min;
    assert!(
        sq_width >= band_width - 2.0 * eps,
        "the squiggle must span the WHOLE word: bristle union width {sq_width} \
         must cover the word band width {band_width} (- 2*eps). A short stub fails."
    );

    // ── Observable 2 — CONFINEMENT (D8's crux): NO bristle falls outside the
    //    misspelled word's band. Construct the model so a CORRECT word sits on
    //    each side; assert every bristle's x-extent is within the word band. ──
    for r in &squiggles {
        let left = r.origin.x;
        let right = r.origin.x + r.size.width;
        assert!(
            left >= band_min - eps && right <= band_max + eps,
            "squiggle bristle {left}..{right} falls OUTSIDE the misspelled word's \
             band {band_min}..{band_max} (D8 confinement — it must NOT underline \
             the correctly-spelled `hello` / `ok`)."
        );
        // Each bristle must sit in the word rect's LOWER (underline) band, not
        // over the glyphs' top half. The word band's single line spans
        // [band_top, band_bottom]; assert the bristle is in the lower portion.
        let band_top = band
            .iter()
            .map(|b| b.origin.y)
            .fold(f32::INFINITY, f32::min);
        let band_bottom = band
            .iter()
            .map(|b| b.origin.y + b.size.height)
            .fold(f32::NEG_INFINITY, f32::max);
        let band_mid = (band_top + band_bottom) * 0.5;
        assert!(
            r.origin.y >= band_mid - eps,
            "squiggle bristle top {} must sit in the word's LOWER band \
             (>= mid {band_mid}); an underline rides the bottom edge, not the glyphs.",
            r.origin.y
        );
    }
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 3 — empty misspelled set → zero squiggle bristles.
// ──────────────────────────────────────────────────────────────────────────

#[test]
fn empty_misspelled_set_paints_no_squiggle() {
    let squiggles = on_main(|| {
        install_spawner(noop_spawner());
        // Same text, but NO spell-check pass is driven — the squiggle `Signal`
        // stays at its initial empty `Vec`. (Identical to every existing
        // TextField paint test, none of which install a provider.)
        let mut field =
            text_field(EditHistory::new(openapp_text::GapBuffer::from(MODEL_TEXT))).build();
        assert!(
            field.squiggle_spans_for_test().is_empty(),
            "a field with no spell-check pass must have an EMPTY squiggle set"
        );
        let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
        geometry_owner.prepare(&mut field, BOUNDS);
        let mock = geometry_owner.paint_into_mock(&field);
        squiggle_rects(&mock)
    });

    assert!(
        squiggles.is_empty(),
        "an EMPTY misspelled set must paint ZERO squiggle-colored bristles \
         (only the caret + bg); got {} error-colored FillRect(s): {squiggles:?}",
        squiggles.len()
    );
}
