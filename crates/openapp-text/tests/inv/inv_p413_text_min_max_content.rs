//! **Phase 4.13 invariant T-INV-CONTENT** — the CSS min-content /
//! max-content algebra of the openapp-text shaping ORACLE, over RANDOM
//! content. Three properties, one file:
//!
//!   (a) min-content <= max-content + EPS, UNIVERSALLY.
//!   (b) min-content(full phrase) == max-content(its longest single word)
//!       (the narrowest the column can be without breaking INSIDE a word
//!       is the widest whole word's advance) AND min-content < max-content
//!       for a genuine multi-word phrase (anti-vacuity: a single-word
//!       phrase has min==max, so we force >= 2 words).
//!   (c) TRAILING whitespace is TRIMMED from max-content:
//!       max("word") == max("word" + trailing spaces) +- EPS,
//!       AND interior whitespace is PRESERVED (anti-vacuity):
//!       max("a   b") > max("ab").
//!
//! SEAM (the openapp-text shaping ORACLE):
//!   `TextLayoutEngine::measure_intrinsic_min_width(text, &style)`
//!   (`layout.rs:225`, derived via `css_min_content_width` over
//!   whitespace-delimited words) and
//!   `TextLayoutEngine::measure_intrinsic_max_width(text, &style)`
//!   (`layout.rs:254`, trailing-ws-trimmed natural single-line advance).
//!
//! BRANCH EXPECTATION (design OQ2): RED-real-gap on `origin/main`
//! (Skia's `min_intrinsic_width` is a single-grapheme break-anywhere
//! floor, and `max_intrinsic_width` counts the trailing-space advance);
//! GREEN on `phase4.13` via `css_min_content_width` (layout.rs:389/149)
//! and `trim_end_matches(char::is_whitespace)` (layout.rs:267). This
//! suite is benchmarked on phase4.13 => expected GREEN here. If it comes
//! back RED on this branch it is an HONEST witness of a regression in
//! those two derivations — do NOT weaken / fake / ignore it.

use openapp_paint::Color;
use openapp_text::{TextLayoutEngine, TextStyle};
use proptest::prelude::*;

const CASES: u32 = 32;

/// Host-tolerance epsilon for the float-advance equalities. min/max are
/// both derived from real glyph advances; sub-pixel rounding (Skia's
/// `apply_rounding_hack`) jitters the two paths by a fraction of a px.
const EPS: f32 = 1.0;

/// A single visible Latin word with NO whitespace (>= 1 char, varying
/// length so words differ in width and a unique-longest is observable).
fn word() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop::sample::select("abcdefghijklmnopqrstuvwxyz".chars().collect::<Vec<_>>()),
        1..=12usize,
    )
    .prop_map(|cs| cs.into_iter().collect())
}

/// Longest whole word (by SHAPED max-content width) of a phrase.
fn widest_word_by_advance<'a>(
    engine: &TextLayoutEngine,
    style: &TextStyle,
    phrase: &'a str,
) -> &'a str {
    phrase
        .split_whitespace()
        .max_by(|a, b| {
            let wa = engine.measure_intrinsic_max_width(a, style);
            let wb = engine.measure_intrinsic_max_width(b, style);
            wa.partial_cmp(&wb).unwrap()
        })
        .unwrap_or("")
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, ..ProptestConfig::default() })]

    /// (a) min-content <= max-content, universally, over arbitrary phrases.
    #[test]
    fn min_content_never_exceeds_max_content(
        words in proptest::collection::vec(word(), 1..=6usize),
        font_size in 10.0_f32..40.0,
    ) {
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(font_size, Color::rgb(0, 0, 0));
        let phrase = words.join(" ");

        let min = engine.measure_intrinsic_min_width(&phrase, &style);
        let max = engine.measure_intrinsic_max_width(&phrase, &style);

        // Font-availability guard.
        if min == 0.0 && max == 0.0 {
            return Ok(());
        }

        prop_assert!(
            min <= max + EPS,
            "min-content ({}) exceeded max-content ({}) for phrase {:?}",
            min, max, phrase
        );
    }

    /// (b) min-content(phrase) == max-content(its widest whole word),
    /// and min < max for a genuine multi-word phrase (anti-vacuity).
    #[test]
    fn min_content_equals_widest_word_and_is_below_max(
        // >= 2 distinct words so the phrase genuinely has a soft-break
        // opportunity (min < max) and a longest-word to match against.
        words in proptest::collection::vec(word(), 2..=6usize),
        font_size in 10.0_f32..40.0,
    ) {
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(font_size, Color::rgb(0, 0, 0));
        let phrase = words.join(" ");

        let min = engine.measure_intrinsic_min_width(&phrase, &style);
        let max = engine.measure_intrinsic_max_width(&phrase, &style);

        if min == 0.0 && max == 0.0 {
            return Ok(());
        }

        // The widest whole word's own max-content advance is the CSS
        // min-content of the whole phrase.
        let widest = widest_word_by_advance(&engine, &style, &phrase);
        let widest_advance = engine.measure_intrinsic_max_width(widest, &style);

        prop_assert!(
            (min - widest_advance).abs() <= EPS,
            "min-content of phrase ({}) != max-content of its widest word \
             {:?} ({}); phrase={:?}. On origin/main this is the Skia \
             single-grapheme break-anywhere floor (RED); on phase4.13 \
             css_min_content_width derives the longest-word floor (GREEN).",
            min, widest, widest_advance, phrase
        );

        // Anti-vacuity: a genuine multi-word phrase wraps, so its
        // min-content (longest word) is STRICTLY below its max-content
        // (the whole single-line advance) — UNLESS the random draw
        // collapsed to a single distinct word after de-dup; assume that
        // degenerate case away.
        let distinct_words: std::collections::HashSet<&str> =
            phrase.split_whitespace().collect();
        if distinct_words.len() >= 2 {
            prop_assert!(
                min < max - EPS,
                "multi-word phrase min-content ({}) not strictly below \
                 max-content ({}); phrase={:?} — column should collapse \
                 to the longest word, well below the full single-line width",
                min, max, phrase
            );
        }
    }

    /// (c) TRAILING whitespace trimmed from max-content, INTERIOR
    /// whitespace preserved (anti-vacuity).
    #[test]
    fn trailing_ws_trimmed_interior_ws_preserved(
        w in word(),
        a in word(),
        b in word(),
        trailing in 1..=5usize,
        interior in 1..=5usize,
        font_size in 10.0_f32..40.0,
    ) {
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(font_size, Color::rgb(0, 0, 0));

        let bare_max = engine.measure_intrinsic_max_width(&w, &style);
        if bare_max == 0.0 {
            return Ok(());
        }

        // TRAILING-WS half: appending N trailing spaces must NOT widen
        // max-content (CSS max-content trims the trailing-whitespace run).
        // On origin/main Skia counts the trailing-space advance => RED;
        // on phase4.13 trim_end_matches strips it => GREEN.
        let with_trailing = format!("{}{}", w, " ".repeat(trailing));
        let trailing_max = engine.measure_intrinsic_max_width(&with_trailing, &style);
        prop_assert!(
            (trailing_max - bare_max).abs() <= EPS,
            "trailing whitespace WIDENED max-content: {:?} ({}) vs bare \
             {:?} ({}); trailing run should be trimmed (CSS max-content)",
            with_trailing, trailing_max, w, bare_max
        );

        // INTERIOR-WS half (anti-vacuity): interior spaces carry real
        // advance, so "a   b" must be STRICTLY wider than "ab". This
        // proves the trimming above is a trailing-only trim, not a
        // blanket whitespace strip that would also fake-pass.
        let glued = format!("{}{}", a, b);
        let spaced = format!("{}{}{}", a, " ".repeat(interior), b);
        let glued_max = engine.measure_intrinsic_max_width(&glued, &style);
        let spaced_max = engine.measure_intrinsic_max_width(&spaced, &style);
        prop_assert!(
            spaced_max > glued_max + EPS,
            "interior whitespace did NOT widen max-content: spaced {:?} \
             ({}) not strictly above glued {:?} ({}); interior spaces \
             must contribute advance (anti-vacuity for the trailing trim)",
            spaced, spaced_max, glued, glued_max
        );
    }
}
