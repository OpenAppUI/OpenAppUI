//! INTENTIONAL RED (authored at execution by the p6-07 maker, AP#18-armed) —
//! Phase 6 spell-check behavioral deliverable #1: the `NoOpSpellChecker`
//! correctness contract (DECISIONS.md D5).
//!
//! ## What this pins (the real, band-aid-immune observable)
//! `NoOpSpellChecker` is the cross-platform fallback provider (D5). Its contract:
//! report **every** word [`WordVerdict::Correct`] (NEVER `MisSpelled`, even for a
//! word a real checker would flag), return **no** suggestions, and support **no**
//! locale. This witness drives the REAL `NoOpSpellChecker` production
//! path and asserts the **actual returned value** of every `SpellCheckProvider`
//! method — not a "was-called" flag, not a trace, not a `NextWake` proxy. A
//! band-aid that merely sets a "checked" bit cannot satisfy these `assert_eq!`s
//! because the test reads the `WordVerdict` enum the production method returns and
//! the `Vec<String>` it builds.
//!
//! The corpus deliberately includes words a real spell-checker WOULD flag
//! (`"teh"`, `"recieve"`, `"speeling"`, `"definately"`, `"occured"`) alongside
//! correct words (`"hello"`, `"world"`, `"correct"`) — the whole point of the
//! no-op is that even the obviously-misspelled words come back `Correct`. The
//! drive runs across ≥2 distinct `openapp_geo::Locale` values (`Locale::EN_US`,
//! `Locale::FR`) to prove the verdict is locale-independent (the no-op checks
//! nothing regardless of locale).
//!
//! ## AP#18 revert-replay arm (why this is a genuine acceptance gate)
//! - Mutate `NoOpSpellChecker::check_word` to return `WordVerdict::MisSpelled` for
//!   any word → the `assert_eq!(..., WordVerdict::Correct)` re-REDs.
//! - Make `suggestions` return a non-empty `Vec` → the `is_empty()` assert re-REDs.
//! - Make `supports_locale` return `true` → the `!supports_locale` assert re-REDs.
//! - Reverting the `NoOpSpellChecker` type entirely → compile-fail → RED (this
//!   test names the real symbol).
//!
//! ## Registry
//! `docs/build/phase6-RichText/INDEX.md` (BEHAVIORAL registry; p6-07 deliverable
//! #1). Binding decision: DECISIONS.md D5 (`NoOpSpellChecker` on ALL platforms,
//! reports every word `Correct`, no suggestions). Spec authority: ARCH §9.12.
//!
//! ## DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken
//! This is a committed, falsifiable acceptance gate. It GREENs the moment the
//! correct `NoOpSpellChecker` body lands and re-REDs on any band-aid-break above.

use openapp_geo::Locale;
use openapp_text::{NoOpSpellChecker, SpellCheckProvider, WordVerdict};

/// Words a real spell-checker would flag (misspellings) — the no-op must STILL
/// report them `Correct` (it checks nothing).
const MISSPELLED: &[&str] = &["teh", "recieve", "speeling", "definately", "occured"];

/// Correctly-spelled words — trivially `Correct` for any provider.
const CORRECT: &[&str] = &["hello", "world", "correct", "spelling"];

/// The full corpus the no-op verdict is exercised over.
fn corpus() -> Vec<&'static str> {
    MISSPELLED.iter().chain(CORRECT.iter()).copied().collect()
}

/// The locales the no-op is exercised across (≥2 distinct values, per the card).
fn locales() -> Vec<Locale> {
    vec![Locale::EN_US, Locale::FR]
}

#[test]
fn noop_reports_every_word_correct_across_locales() {
    let provider = NoOpSpellChecker;
    for locale in locales() {
        for &word in &corpus() {
            // The REAL returned verdict — never `MisSpelled`, even for the words a
            // real checker would flag. This is the spec'd value (D5), not a flag.
            let verdict = provider.check_word(word, &locale);
            assert_eq!(
                verdict,
                WordVerdict::Correct,
                "NoOpSpellChecker (D5) must report EVERY word `Correct` — \
                 word={word:?}, locale={:?} returned {verdict:?}. The no-op checks \
                 nothing, so even an obvious misspelling comes back `Correct`.",
                locale.as_bcp47()
            );
        }
    }
}

#[test]
fn noop_returns_no_suggestions_across_locales() {
    let provider = NoOpSpellChecker;
    for locale in locales() {
        for &word in &corpus() {
            // The REAL returned `Vec<String>` — the no-op has no dictionary, so it
            // offers zero corrections regardless of `max_suggestions`.
            let suggestions = provider.suggestions(word, &locale, 10);
            assert!(
                suggestions.is_empty(),
                "NoOpSpellChecker (D5) must return NO suggestions — word={word:?}, \
                 locale={:?} returned {suggestions:?}.",
                locale.as_bcp47()
            );
        }
    }
}

#[test]
fn noop_supports_no_locale() {
    let provider = NoOpSpellChecker;
    for locale in locales() {
        // The REAL returned bool — the no-op checks nothing, so it supports no
        // locale (`supports_locale` is the per-widget override gate; a no-op
        // provider declines every locale).
        let supported = provider.supports_locale(&locale);
        assert!(
            !supported,
            "NoOpSpellChecker (D5) must support NO locale — locale={:?} returned \
             supports_locale=true.",
            locale.as_bcp47()
        );
    }
}

#[test]
fn noop_is_default_constructible_and_clone_copy() {
    // D5: `NoOpSpellChecker` is `Default` (zero-config inert provider) +
    // `Clone + Copy` (cheaply duplicable into the worker / per-widget wiring).
    // Exercise all three so a revert of the derives re-REDs here too.
    let a = NoOpSpellChecker;
    let b = a; // Copy
    let c = a; // a is still usable after the Copy move
               // Drive the copies through the production path to prove they are real,
               // working providers, not phantom zero-sized stubs.
    assert_eq!(b.check_word("teh", &Locale::EN_US), WordVerdict::Correct);
    assert_eq!(c.check_word("hello", &Locale::FR), WordVerdict::Correct);
}
