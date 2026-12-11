//! BiDi base-direction inference — UAX #9 rules **P2** (isolate-aware
//! first-strong scan) + **P3** (resolution).
//!
//! Per ruling **R4** the inference fn is HOMED here, in `openapp-text` (Layer 4,
//! where the sole consumer — `crate::layout`'s `build_skia_paragraph` — lives),
//! and `openapp-i18n` (Layer 3) *re-exports* it as
//! `openapp_i18n::bidi::paragraph_direction` to satisfy the `docs/CRATES.md`
//! surface WITHOUT a forbidden Layer-4 → Layer-3 dependency edge (the legal edge
//! is the downward i18n → text re-export). The *implementation* never depends on
//! `openapp-i18n`.
//!
//! # The algorithm (UAX #9 P2/P3)
//!
//! [`paragraph_direction`] resolves the base direction of a paragraph by scanning
//! its codepoints to the **first STRONG** character (`L` / `R` / `AL`), skipping
//! every weak / neutral codepoint (European/Arabic numbers, whitespace, neutral
//! punctuation, the explicit embedding/override format controls) — and skipping
//! the entire contents of any directional isolate (`LRI`/`RLI`/`FSI` … matching
//! `PDI`). This is **rule P2**. **Rule P3** then resolves: a found `AL` or `R`
//! ⇒ `Direction::Rtl`; a found `L`, or NO strong character at all ⇒
//! `Direction::Ltr` (the UAX-9 default).
//!
//! The scan reads each character's **original** `Bidi_Class` — the explicit
//! override controls (`U+202A`..`U+202E` LRE/RLE/PDF/LRO/RLO) are NON-strong and
//! do NOT change how P2 views a following character (the override flips the
//! *resolved level* during reordering, not P2's first-strong determination). So
//! `RLO + 'A'` resolves **Ltr** (`'A'` is plain `L`). This is the key
//! band-aid-immunity property: a naive "RLO ⇒ everything after is RTL" scanner is
//! wrong.
//!
//! # Strong-class data source
//!
//! The strong-class lookup (`bidi_class`) projects each character's genuine
//! Unicode `Bidi_Class` — read from the vetted [`unicode_bidi`] crate's
//! `hardcoded-data` property tables — onto the five distinctions P2/P3 act on
//! (strong `L`, strong `R`, strong `AL`, isolate initiator, `PDI`; everything
//! else is non-strong / scan-continuing). This covers EVERY strong script
//! (Cyrillic, Greek, CJK, Devanagari, Latin-1, Armenian, … = `L`; all
//! Arabic-script incl. Persian/Urdu + presentation forms, Hebrew, Thaana, NKo,
//! Syriac, astral RTL = `R`/`AL`), superseding the former in-crate ASCII-L /
//! basic-Hebrew / core-Arabic toy range table. `unicode-bidi` is
//! a `#![no_std]` + `alloc` crate with NO icu provider / CLDR blob, so
//! `openapp-text`'s RD1b no-data fence and wasm compile-parity (the bidi logic
//! stays in the feature-free half) are preserved. The classification is gated
//! both by the inline strong-script witnesses + the `unicode-bidi`-reference
//! proptest below AND by the 30-case UAX-9 conformance table
//! (`crates/openapp-i18n/tests/misc_4/spec_uax9_paragraph_direction_table.rs`),
//! which drives the re-exported production fn.
//!
//! # One public direction type (audit A36)
//!
//! Every public face here takes and returns [`openapp_geo::LayoutDirection`],
//! the framework's one reading direction. A RESOLVED direction (the output of
//! P3, [`paragraph_direction`], [`first_strong`], [`resolve_direction`]) is
//! always `Ltr` or `Rtl`, never `Auto`. Inside this crate the resolved value
//! keeps its own two-variant shape, the `pub(crate)` `Direction`, so the engine
//! cannot carry an
//! unresolved `Auto` past this module; the two convert at the public boundary,
//! a residual `Auto` reading as `Ltr` as geo documents for it.

use openapp_geo::LayoutDirection;

/// The resolved paragraph base direction — the output of UAX-9 P2/P3, this
/// crate's internal shape (audit A36: the public faces speak
/// [`LayoutDirection`]).
///
/// A resolved direction is always concrete (`Ltr` or `Rtl`); the deferred
/// [`LayoutDirection::Auto`] is an *input* that [`resolve_direction`] resolves
/// AWAY. Maps onto the concrete arms of [`LayoutDirection`] (R3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Direction {
    /// UAX-9 P3: the first strong character is `L`, or there is no strong
    /// character at all (the default).
    Ltr,
    /// UAX-9 P3: the first strong character is `AL` (Arabic) or `R` (Hebrew /
    /// other right-to-left).
    Rtl,
}

impl From<Direction> for openapp_geo::LayoutDirection {
    /// Map the resolved BiDi [`Direction`] onto the concrete arms of the geo
    /// [`LayoutDirection`] carrier (R3) — a resolved direction is never `Auto`.
    ///
    /// [`LayoutDirection`]: openapp_geo::LayoutDirection
    #[inline]
    fn from(d: Direction) -> Self {
        match d {
            Direction::Ltr => openapp_geo::LayoutDirection::Ltr,
            Direction::Rtl => openapp_geo::LayoutDirection::Rtl,
        }
    }
}

impl From<openapp_geo::LayoutDirection> for Direction {
    /// The window's layout direction as the fallback of a text
    /// with no strong character — how a caller that HAS a window hands it to
    /// the fast path's `fallback`. A residual `Auto` behaves as `Ltr`, as geo
    /// documents for it.
    #[inline]
    fn from(d: openapp_geo::LayoutDirection) -> Self {
        if d.is_rtl() {
            Direction::Rtl
        } else {
            Direction::Ltr
        }
    }
}

/// Resolve a [`TextStyle`]'s direction against the run `text` to a concrete
/// direction (`Ltr` or `Rtl`, never `Auto`).
///
/// [`LayoutDirection::Ltr`] / [`LayoutDirection::Rtl`] are explicit and pass
/// through; [`LayoutDirection::Auto`] takes the first strong character's
/// direction ([`first_strong`]) and, for a text with none ("1 – 2", "12:30"),
/// the caller's `fallback` (this crate knows no window, so the
/// direction a neutral text falls back to is a REQUIRED argument — the caller
/// that lays the text out in a window passes that window's direction; no
/// default). A `fallback` of `Auto` reads as `Ltr`.
///
/// [`TextStyle`]: crate::TextStyle
#[inline]
pub fn resolve_direction(
    direction: LayoutDirection,
    text: &str,
    fallback: LayoutDirection,
) -> LayoutDirection {
    resolved(direction, text, fallback.into()).into()
}

/// [`resolve_direction`] in this crate's resolved shape.
#[inline]
pub(crate) fn resolved(direction: LayoutDirection, text: &str, fallback: Direction) -> Direction {
    match direction {
        LayoutDirection::Ltr => Direction::Ltr,
        LayoutDirection::Rtl => Direction::Rtl,
        LayoutDirection::Auto => strong(text).unwrap_or(fallback),
    }
}

/// **The direction a paragraph BUILDER reads.** Every public layout
/// entry of [`crate::TextLayoutEngine`] resolves `Auto` against its own
/// `fallback` before it builds (its builders see an explicit direction), so a
/// builder below an entry passes the style's direction through. The one other
/// reader is a width MEASUREMENT (`measure_*`, the min-content probes), whose
/// result does not depend on the paragraph's base direction; it reads `Auto`
/// as P3's left-to-right ([`paragraph_direction`]).
#[cfg(feature = "skia")]
#[inline]
pub(crate) fn built_direction(direction: LayoutDirection, text: &str) -> Direction {
    match direction {
        LayoutDirection::Ltr => Direction::Ltr,
        LayoutDirection::Rtl => Direction::Rtl,
        LayoutDirection::Auto => paragraph(text),
    }
}

/// The minimal slice of the Unicode `Bidi_Class` property the first-strong scan
/// consumes. Only the distinctions P2/P3 act on are modeled; everything
/// non-strong, non-isolate, non-format collapses to [`BidiClass::Other`] (a
/// scan-continuing class).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BidiClass {
    /// Strong Left-to-Right (Latin letters, …). P3 → [`Direction::Ltr`].
    L,
    /// Strong Right-to-Left (Hebrew, …). P3 → [`Direction::Rtl`].
    R,
    /// Strong Arabic Letter. P3 → [`Direction::Rtl`] (same outcome as `R`).
    Al,
    /// Isolate initiator — `LRI` / `RLI` / `FSI`. P2 skips to the matching `PDI`.
    IsolateInitiator,
    /// Pop Directional Isolate (`PDI`). Closes the nearest open isolate.
    Pdi,
    /// Any non-strong, non-isolate class the scan steps over: neutrals (`WS`,
    /// `ON`), numbers (`EN`, `AN` — NOT strong for P2), the explicit
    /// embedding/override controls (`LRE`/`RLE`/`LRO`/`RLO`/`PDF` — non-strong,
    /// and they do NOT change a character's class for P2), combining marks, etc.
    Other,
}

/// Classify a single `char` into the modeled [`BidiClass`] by projecting its
/// genuine Unicode `Bidi_Class` (read from the vetted `unicode-bidi` property
/// tables — see the module-level *Strong-class data source* note) onto the five
/// distinctions P2/P3 act on.
///
/// Every strong-L script (Latin incl. Latin-1/Extended, Cyrillic, Greek, CJK,
/// Devanagari, Armenian, Georgian, astral L, …) maps to [`BidiClass::L`]; every
/// right-to-left script (Hebrew, ALL Arabic-script incl. Persian/Urdu letters
/// and the Arabic presentation forms, Thaana, NKo, Syriac, astral R such as
/// Cypriot/Kharoshthi) maps to [`BidiClass::R`]/[`BidiClass::Al`] (P3 treats
/// both as RTL). The override/embedding controls (`U+202A`..`U+202E`,
/// `LRE`/`RLE`/`PDF`/`LRO`/`RLO`) fold to [`BidiClass::Other`] (non-strong) so
/// `RLO + 'A'` resolves on `'A' = L`; the isolate controls
/// (`LRI`/`RLI`/`FSI`/`PDI`) are tracked separately so their contents are
/// skipped. All weak/neutral classes (`EN`/`AN`/`ES`/`ET`/`CS`/`NSM`/`BN`/`B`/
/// `S`/`WS`/`ON`) are non-strong scan-continuing [`BidiClass::Other`].
fn bidi_class(c: char) -> BidiClass {
    match unicode_bidi::bidi_class(c) {
        // Strong L (P3 -> Ltr).
        unicode_bidi::BidiClass::L => BidiClass::L,
        // Strong R (P3 -> Rtl).
        unicode_bidi::BidiClass::R => BidiClass::R,
        // Strong Arabic Letter (P3 -> Rtl, same outcome as R).
        unicode_bidi::BidiClass::AL => BidiClass::Al,
        // Isolate initiators (LRI / RLI / FSI): P2 skips to the matching PDI.
        unicode_bidi::BidiClass::LRI
        | unicode_bidi::BidiClass::RLI
        | unicode_bidi::BidiClass::FSI => BidiClass::IsolateInitiator,
        // Pop Directional Isolate.
        unicode_bidi::BidiClass::PDI => BidiClass::Pdi,
        // Every other class is non-strong and NOT an isolate control: the
        // explicit embedding/override controls (LRE/RLE/PDF/LRO/RLO — NON-strong,
        // and they do NOT change a character's class for P2), numbers
        // (EN/AN/ES/ET/CS), and neutrals/marks (NSM/BN/B/S/WS/ON). The scan
        // steps over all of them.
        _ => BidiClass::Other,
    }
}

/// UAX #9 rules **P2** + **P3** — the paragraph base direction of `text`.
///
/// **P2.** Find the first character of bidi type `L`, `AL`, or `R`, SKIPPING any
/// characters between an isolate initiator (`LRI`/`RLI`/`FSI`) and its matching
/// `PDI` (or, for an unmatched initiator, to the end of the paragraph). An
/// isolate-depth counter is tracked: an initiator increments it; a `PDI`
/// decrements it (saturating at 0 — a stray `PDI` is an inert neutral); a strong
/// character is considered ONLY at depth 0. Each character is read at its
/// *original* `Bidi_Class`, so the explicit override controls do not change the
/// determination.
///
/// **P3.** If the found character is `AL` or `R`, the paragraph direction is
/// [`LayoutDirection::Rtl`]; otherwise (a found `L`, or NO strong character at
/// all) it is [`LayoutDirection::Ltr`] (the UAX-9 default — the empty string, a
/// neutrals-only run, and a digits-only run all resolve `Ltr`). Never `Auto`.
///
/// This is the band-aid-immune surface re-exported as
/// `openapp_i18n::bidi::paragraph_direction` (R4) and gated by the 30-case
/// UAX-9 conformance table.
pub fn paragraph_direction(text: &str) -> LayoutDirection {
    paragraph(text).into()
}

/// [`paragraph_direction`] in this crate's resolved shape.
pub(crate) fn paragraph(text: &str) -> Direction {
    // P3 no-strong-char fallback: LTR.
    strong(text).unwrap_or(Direction::Ltr)
}

/// **The direction runs of `text` under a paragraph base**:
/// maximal byte ranges whose characters share a resolved UAX #9 level PARITY
/// (neutrals included, resolved the way the paint shaped them), in logical
/// order, each with `true` = right-to-left. `rtl_base` is the base the
/// paragraph was shaped with ([`crate::LaidOutParagraph::is_rtl_base`]) — the
/// same levels the caret's synthetic geometry reads, so a run here
/// IS a painted run. A hard break (`\n`, `\r`) carries the paragraph level
/// and joins the run before it, never opening one; the empty text has none.
pub fn bidi_runs(text: &str, rtl_base: bool) -> Vec<(core::ops::Range<usize>, bool)> {
    let mut runs: Vec<(core::ops::Range<usize>, bool)> = Vec::new();
    if text.is_empty() {
        return runs;
    }
    let base = if rtl_base {
        unicode_bidi::Level::rtl()
    } else {
        unicode_bidi::Level::ltr()
    };
    let levels = unicode_bidi::BidiInfo::new(text, Some(base)).levels;
    for (b, c) in text.char_indices() {
        let end = b + c.len_utf8();
        let rtl = levels.get(b).is_some_and(|l| l.is_rtl());
        match runs.last_mut() {
            // A break belongs to the run it ends; a same-direction character
            // extends the current run.
            Some((r, d)) if *d == rtl || c == '\n' || c == '\r' => r.end = end,
            _ => runs.push((b..end, rtl)),
        }
    }
    runs
}

/// **UAX-9 P2 alone**: the direction of the first strong
/// character outside any isolate, or `None` when the text has none (the empty
/// string, neutrals, digits, a text whose every strong character sits inside
/// an isolate).
///
/// [`paragraph_direction`] is this with P3's left-to-right fallback. A caller
/// that HAS a layout direction (a widget) falls back to that instead — the
/// widgets' text door decides it, not this crate. `Some` is `Ltr` or `Rtl`,
/// never `Auto`.
pub fn first_strong(text: &str) -> Option<LayoutDirection> {
    strong(text).map(LayoutDirection::from)
}

/// [`first_strong`] in this crate's resolved shape.
pub(crate) fn strong(text: &str) -> Option<Direction> {
    let mut isolate_depth: u32 = 0;
    for c in text.chars() {
        match bidi_class(c) {
            // Enter an isolate: everything up to the matching PDI is skipped.
            BidiClass::IsolateInitiator => {
                isolate_depth += 1;
            }
            // Close an isolate (only if one is open; a stray PDI is a no-op
            // neutral the scan steps over).
            BidiClass::Pdi => {
                isolate_depth = isolate_depth.saturating_sub(1);
            }
            // A strong char counts ONLY when not inside an open isolate.
            BidiClass::L if isolate_depth == 0 => return Some(Direction::Ltr),
            BidiClass::R | BidiClass::Al if isolate_depth == 0 => return Some(Direction::Rtl),
            // Strong char inside an open isolate, or a non-strong char: keep
            // scanning.
            _ => {}
        }
    }
    // No strong character outside an isolate.
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn pure_arabic_resolves_rtl() {
        // مرحبا — the carried witness's run (leading strong AL).
        assert_eq!(
            paragraph_direction("\u{0645}\u{0631}\u{062D}\u{0628}\u{0627}"),
            LayoutDirection::Rtl
        );
    }

    #[test]
    fn weak_prefix_skips_to_first_strong() {
        // "123 — مرحبا": EN digits + space + em-dash, then strong Arabic.
        // A first-CHARACTER check would read '1' (EN, non-strong) and wrongly
        // resolve Ltr; the genuine P2 scan skips to the Arabic AL → Rtl.
        assert_eq!(
            paragraph_direction("123 \u{2014} \u{0645}\u{0631}\u{062D}\u{0628}\u{0627}"),
            LayoutDirection::Rtl
        );
    }

    #[test]
    fn latin_resolves_ltr() {
        assert_eq!(paragraph_direction("HI"), LayoutDirection::Ltr);
    }

    #[test]
    fn empty_and_neutral_only_resolve_ltr() {
        assert_eq!(paragraph_direction(""), LayoutDirection::Ltr);
        assert_eq!(paragraph_direction("   "), LayoutDirection::Ltr);
        assert_eq!(paragraph_direction("12345"), LayoutDirection::Ltr);
    }

    #[test]
    fn override_controls_do_not_flip_p2() {
        // RLO + 'A' is Ltr (P2 reads the ORIGINAL class of 'A' = L).
        assert_eq!(paragraph_direction("\u{202E}A"), LayoutDirection::Ltr);
        // LRO + Hebrew is Rtl (override non-strong; R wins).
        assert_eq!(
            paragraph_direction("\u{202D}\u{05D0}"),
            LayoutDirection::Rtl
        );
    }

    #[test]
    fn isolate_contents_are_skipped() {
        // RLI A PDI then Hebrew → Rtl ('A' hidden in isolate).
        assert_eq!(
            paragraph_direction("\u{2067}A\u{2069}\u{05D0}"),
            LayoutDirection::Rtl
        );
        // LRI Hebrew PDI then 'A' → Ltr (Hebrew hidden).
        assert_eq!(
            paragraph_direction("\u{2066}\u{05D0}\u{2069}A"),
            LayoutDirection::Ltr
        );
    }

    #[test]
    fn resolve_direction_passes_explicit_and_infers_auto() {
        assert_eq!(
            resolve_direction(LayoutDirection::Ltr, "\u{05D0}", LayoutDirection::Rtl),
            LayoutDirection::Ltr
        );
        assert_eq!(
            resolve_direction(LayoutDirection::Rtl, "HI", LayoutDirection::Ltr),
            LayoutDirection::Rtl
        );
        assert_eq!(
            resolve_direction(LayoutDirection::Auto, "\u{05D0}", LayoutDirection::Ltr),
            LayoutDirection::Rtl
        );
        assert_eq!(
            resolve_direction(LayoutDirection::Auto, "HI", LayoutDirection::Rtl),
            LayoutDirection::Ltr
        );
        // w5-147: a text with no strong character takes the caller's fallback.
        assert_eq!(
            resolve_direction(LayoutDirection::Auto, "1 \u{2013} 2", LayoutDirection::Rtl),
            LayoutDirection::Rtl
        );
        assert_eq!(
            resolve_direction(LayoutDirection::Auto, "1 \u{2013} 2", LayoutDirection::Ltr),
            LayoutDirection::Ltr
        );
    }

    #[test]
    fn direction_maps_onto_geo_layout_direction() {
        assert_eq!(
            openapp_geo::LayoutDirection::from(Direction::Rtl),
            openapp_geo::LayoutDirection::Rtl
        );
        assert_eq!(
            openapp_geo::LayoutDirection::from(Direction::Ltr),
            openapp_geo::LayoutDirection::Ltr
        );
    }

    // ── A4-04: strong-class coverage beyond ASCII-L / basic-Hebrew / core-Arabic ─

    #[test]
    fn non_ascii_l_scripts_are_strong_l() {
        // Every string opens with a strong-L letter OUTSIDE ASCII A-Z/a-z. The
        // former toy range table classified these `Other` (non-strong); they
        // reached LTR only by the no-strong-char DEFAULT, which silently loses
        // to a following Hebrew/Arabic letter (see the mixed-prefix test). Pin
        // them as GENUINE strong-L so a lead-L paragraph is LTR on its own merit.
        assert_eq!(
            paragraph_direction("\u{041F}\u{0440}\u{0438}"),
            LayoutDirection::Ltr
        ); // Cyrillic "При"
        assert_eq!(
            paragraph_direction("\u{0395}\u{03BB}"),
            LayoutDirection::Ltr
        ); // Greek "Ελ"
        assert_eq!(
            paragraph_direction("\u{65E5}\u{672C}\u{8A9E}"),
            LayoutDirection::Ltr
        ); // CJK Han
        assert_eq!(
            paragraph_direction("\u{3053}\u{3093}"),
            LayoutDirection::Ltr
        ); // Hiragana
        assert_eq!(
            paragraph_direction("\u{D55C}\u{AD6D}"),
            LayoutDirection::Ltr
        ); // Hangul
        assert_eq!(
            paragraph_direction("\u{0928}\u{092E}"),
            LayoutDirection::Ltr
        ); // Devanagari
        assert_eq!(paragraph_direction("caf\u{00E9}"), LayoutDirection::Ltr); // Latin-1 "café"
        assert_eq!(
            paragraph_direction("\u{0540}\u{0561}"),
            LayoutDirection::Ltr
        ); // Armenian
        assert_eq!(paragraph_direction("\u{10400}"), LayoutDirection::Ltr); // Deseret (astral L)
    }

    #[test]
    fn non_ascii_l_prefix_before_rtl_letter_resolves_ltr() {
        // THE headline A4-04 defect: a non-ASCII-L word followed by a strong-R
        // letter. The FIRST strong char is the leading L, so the whole paragraph
        // is LTR (UAX-9 P2/P3). The toy table skipped the non-ASCII L and let the
        // Hebrew/Arabic letter win P2 -> wrong RTL.
        assert_eq!(
            paragraph_direction(
                "\u{041F}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442} \u{05E9}\u{05DC}\u{05D5}\u{05DD}"
            ),
            LayoutDirection::Ltr
        ); // "Привет שלום"
        assert_eq!(
            paragraph_direction("caf\u{00E9} \u{05E2}\u{05D1}\u{05E8}\u{05D9}\u{05EA}"),
            LayoutDirection::Ltr
        ); // "café עברית"
        assert_eq!(
            paragraph_direction(
                "\u{65E5}\u{672C}\u{8A9E} \u{05E2}\u{05D1}\u{05E8}\u{05D9}\u{05EA}"
            ),
            LayoutDirection::Ltr
        ); // "日本語 עברית"
    }

    #[test]
    fn rtl_letter_before_non_ascii_l_stays_rtl() {
        // Sibling guard: when the strong-R letter LEADS it wins -> RTL. Blocks a
        // band-aid that just declares "any non-ASCII-L char anywhere => LTR".
        assert_eq!(
            paragraph_direction("\u{05E9}\u{05DC}\u{05D5}\u{05DD} \u{041F}\u{0440}\u{0438}"),
            LayoutDirection::Rtl
        ); // "שלום При"
        assert_eq!(
            paragraph_direction(
                "\u{05E2}\u{05D1}\u{05E8}\u{05D9}\u{05EA} \u{65E5}\u{672C}\u{8A9E}"
            ),
            LayoutDirection::Rtl
        );
    }

    #[test]
    fn persian_urdu_and_extended_arabic_are_strong_rtl() {
        // Persian/Urdu letters sit OUTSIDE the toy U+0620-064A window
        // (پ U+067E, چ U+0686, ژ U+0698, ک U+06A9, گ U+06AF, ی U+06CC), so the
        // toy table skipped them and Persian-led paragraphs wrongly resolved LTR.
        assert_eq!(
            paragraph_direction("\u{06CC}\u{06A9}"),
            LayoutDirection::Rtl
        ); // "یک"
        assert_eq!(
            paragraph_direction("\u{067E}\u{0686}\u{0698}\u{06AF}"),
            LayoutDirection::Rtl
        );
        // "یک Python": the leading Persian ی wins P2 -> RTL.
        assert_eq!(
            paragraph_direction("\u{06CC}\u{06A9} Python"),
            LayoutDirection::Rtl
        );
    }

    #[test]
    fn other_rtl_scripts_are_strong_rtl() {
        assert_eq!(
            paragraph_direction("\u{0710}\u{0712}"),
            LayoutDirection::Rtl
        ); // Syriac (AL)
        assert_eq!(
            paragraph_direction("\u{0780}\u{0781}"),
            LayoutDirection::Rtl
        ); // Thaana (AL)
        assert_eq!(
            paragraph_direction("\u{07CA}\u{07CB}"),
            LayoutDirection::Rtl
        ); // NKo (R)
        assert_eq!(
            paragraph_direction("\u{FB2A}\u{FB2B}"),
            LayoutDirection::Rtl
        ); // Hebrew presentation forms (R)
        assert_eq!(
            paragraph_direction("\u{FE8D}\u{FE8E}"),
            LayoutDirection::Rtl
        ); // Arabic presentation forms-B (AL)
        assert_eq!(
            paragraph_direction("\u{10A00}\u{10A10}"),
            LayoutDirection::Rtl
        ); // Kharoshthi (astral R)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        /// Over random BMP+astral strings, our lightweight first-strong scanner
        /// agrees with `unicode-bidi`'s FULL, independent UAX-9 implementation on
        /// the base paragraph direction. This is the "classifier agrees
        /// with the reference property source" invariant: production and this
        /// oracle share the genuine `Bidi_Class` table, but the P2/P3 SCAN is
        /// hand-rolled here and full-algorithm there — so any regression to a
        /// toy/partial table OR a scan-logic slip diverges and fails.
        ///
        /// Paragraph-separator chars (`Bidi_Class` B) are filtered out so the
        /// input is a single paragraph on both sides: `paragraph_direction` is a
        /// single-paragraph contract, whereas `BidiInfo` would P1-split on B.
        #[test]
        fn agrees_with_unicode_bidi_reference(
            chars in proptest::collection::vec(any::<char>(), 0..48)
        ) {
            use unicode_bidi::{bidi_class, BidiClass, BidiInfo};
            let s: String = chars
                .into_iter()
                .filter(|&c| bidi_class(c) != BidiClass::B)
                .collect();
            let ours = paragraph_direction(&s);
            let info = BidiInfo::new(&s, None);
            let reference = match info.paragraphs.first() {
                Some(p) if p.level.is_rtl() => LayoutDirection::Rtl,
                _ => LayoutDirection::Ltr,
            };
            prop_assert_eq!(ours, reference, "text = {:?}", s);
        }
    }
}
