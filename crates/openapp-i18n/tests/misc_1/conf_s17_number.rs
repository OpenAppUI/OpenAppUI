//! CONFORMANCE — `openapp-i18n :: format/number.rs` CLDR number formatting +
//! cardinal plural selection (I18N.md §7 "Number & Date Formatting" :195-216;
//! ARCHITECTURE.md §17; CRATES.md Crate-18). ICU4X 2.2 `DecimalFormatter` /
//! `icu_plurals::PluralRules` over the committed `.postcard` `BlobDataProvider`.
//!
//! This is the SPEC-REFERENCE proof: one GREEN `#[test]` per discrete contract
//! the existing C4 tables (`spec_c4_number_format_cldr_table` +
//! `spec_c4_number_plural_category_arabic_six_form`) do NOT already pin. Those
//! tables only carry FINITE values across the basic grouping/rounding/padding
//! axes; this file adds the non-finite fallbacks, the half-away-from-zero
//! ROUNDING-MODE proof (ties where half-even DISAGREES, incl. negatives), the
//! `u8::MAX` no-cap sentinel boundary, the `min_fraction_digits` padding edge
//! cases, the grouping cache-key flush, `-0.0`, and the D2 anti-vapor surface
//! check.
//!
//! Idiom (openapp-model `conf_s3_3_6_selection.rs` / PR#14 "assert the
//! behavioral consequence"): each test carries a `/// DOC:` citing the exact
//! spec/code anchor, then GREEN-asserts the contract THROUGH THE PUBLIC SURFACE
//! (`format` / `plural_category` / `NumberOptions` / `PluralCategory`) — exact
//! strings (every separator byte + digit codepoint), exact categories. Never a
//! substring / "is One-or-Other" weakening (those are the band-aids the seam
//! forbids).
//!
//! This module does NOT touch the openapp-signals runtime, so NO `on_main()`
//! serializer is needed (the formatters are main-thread-by-construction only via
//! ICU4X `!Send`, which a per-test OS thread satisfies fine).
//!
//! GROUND TRUTH: every `expected` below was derived empirically against the
//! committed `crates/openapp-i18n/data/openapp_i18n_v01.postcard` blob (run, not
//! guessed) — e.g. `-0.0` formats to `"-0"` (ICU4X PRESERVES the negative sign
//! of negative-zero), `max=N<u8::MAX` pads the fraction to EXACTLY N digits
//! (round_with_mode is fixed-width), non-finite `f64` falls back to the Rust
//! `Display` form (`"NaN"`/`"inf"`/`"-inf"`).

use door::number::{format, plural_category, NumberOptions, PluralCategory};
use openapp_geo::Locale;

fn loc(tag: &str) -> Locale {
    tag.parse().expect("canonical locale tag parses")
}

// ════════════════════════════════════════════════════════════════════════════
// C-NUM-13 — non-finite `format()` fallback: the Rust Display form, verbatim.
// ════════════════════════════════════════════════════════════════════════════

/// DOC: number.rs:42-44 + number.rs:307-311 — `format` returns `String` (not
/// `Result`); for a non-finite input the locale formatter is BYPASSED and the
/// Rust `f64` debug/Display form is returned verbatim: `"NaN"` / `"inf"` /
/// `"-inf"`, a deterministic locale-INDEPENDENT sentinel. Code: number.rs:313-316
/// (`let Some(..) = to_decimal(..) else { return format!("{value}"); }`) over the
/// number.rs:267-269 `!is_finite -> None` early-return. NOT covered by the C4
/// table (all WITNESSED_ROWS are finite).
#[test]
fn conf_nonfinite_format_returns_rust_debug_string_verbatim() {
    // NaN — exact "NaN", returns WITHOUT panic, NOT a localized sentinel, NOT empty.
    assert_eq!(
        format(f64::NAN, &loc("en"), NumberOptions::defaults()),
        "NaN",
        "NaN must bypass the formatter and return the Rust Display form \"NaN\"",
    );
    // +inf — exact "inf".
    assert_eq!(
        format(f64::INFINITY, &loc("en"), NumberOptions::defaults()),
        "inf",
        "+inf must return \"inf\"",
    );
    // -inf — exact "-inf".
    assert_eq!(
        format(f64::NEG_INFINITY, &loc("en"), NumberOptions::defaults()),
        "-inf",
        "-inf must return \"-inf\"",
    );
}

/// DOC: number.rs:42-44 — the non-finite fallback is locale-INDEPENDENT (it
/// short-circuits before `decimal_formatter_for`), so the SAME sentinel is
/// returned for every locale incl. Arabic (which would otherwise emit
/// Arabic-Indic digits). Pins that the fallback is the Rust form, never a
/// localized "ليس رقمًا".
#[test]
fn conf_nonfinite_fallback_is_locale_independent() {
    for tag in ["en", "de", "fr", "ja", "ar-u-nu-arab"] {
        assert_eq!(
            format(f64::NAN, &loc(tag), NumberOptions::defaults()),
            "NaN",
            "non-finite fallback must be locale-independent (\"NaN\") for {tag:?}",
        );
        assert_eq!(
            format(f64::INFINITY, &loc(tag), NumberOptions::defaults()),
            "inf",
            "non-finite fallback must be locale-independent (\"inf\") for {tag:?}",
        );
    }
}

// ════════════════════════════════════════════════════════════════════════════
// C-NUM-14 — non-finite `plural_category()` -> Other (CLDR catch-all).
// ════════════════════════════════════════════════════════════════════════════

/// DOC: number.rs:47-48 + number.rs:329 — `plural_category` returns
/// `PluralCategory::Other` for a non-finite value, short-circuiting BEFORE
/// constructing the rules (number.rs:334-336: `let Some(decimal) = to_decimal(..)
/// else { return PluralCategory::Other; }`). Must NOT panic. NOT covered by the
/// C4 plural sweep (max value 199.0, fractionals 0.5/1.5/2.5).
#[test]
fn conf_nonfinite_plural_category_is_other_across_all_locales() {
    for tag in ["en", "de", "fr", "ja", "ar"] {
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                plural_category(v, &loc(tag)),
                PluralCategory::Other,
                "plural_category({v}, {tag:?}) must be Other (non-finite CLDR catch-all)",
            );
        }
    }
}

// ════════════════════════════════════════════════════════════════════════════
// C-NUM-04 — rounding is half-AWAY-from-zero (HalfExpand), NOT half-to-even.
// ════════════════════════════════════════════════════════════════════════════

/// DOC: number.rs:99-103 + number.rs:277-287 — `max_fraction_digits` rounding is
/// `UnsignedRoundingMode::HalfExpand` (CLDR's default tie rule), NOT
/// `Decimal::round`'s half-to-even. Code: number.rs:283-286. The discriminating
/// ties are the ones where half-even and half-away DISAGREE — `0.5 -> 1` (even
/// would give 0), `2.5 -> 3` (even would give 2), `0.125@max2 -> 0.13` (even
/// would give 0.12). The C4 table has `2.5@max0 -> 3` but NOT the half-even
/// counter-examples nor the `0.125` tie.
#[test]
fn conf_rounding_is_half_away_from_zero_not_half_even() {
    let en = loc("en");
    // 0.5 @ max=0: half-away -> 1 (half-even -> 0). DISCRIMINATING.
    assert_eq!(
        format(0.5, &en, NumberOptions::frac(0, 0)),
        "1",
        "0.5@max0 must be 1 (half-away); half-even would give 0",
    );
    // 1.5 @ max=0: half-away -> 2 (half-even ALSO -> 2; sanity, both agree).
    assert_eq!(format(1.5, &en, NumberOptions::frac(0, 0)), "2");
    // 2.5 @ max=0: half-away -> 3 (half-even -> 2). DISCRIMINATING.
    assert_eq!(
        format(2.5, &en, NumberOptions::frac(0, 0)),
        "3",
        "2.5@max0 must be 3 (half-away); half-even would give 2",
    );
    // 0.125 @ max=2: half-away -> 0.13 (half-even -> 0.12). DISCRIMINATING — and
    // also proves the shortest-round-trip path (0.125 is exactly representable).
    assert_eq!(
        format(0.125, &en, NumberOptions::frac(0, 2)),
        "0.13",
        "0.125@max2 must be 0.13 (half-away); half-even would give 0.12",
    );
}

/// DOC: number.rs:283-285 — `SignedRoundingMode::Unsigned(HalfExpand)` rounds the
/// MAGNITUDE away from zero regardless of sign, so negatives are symmetric with
/// positives: `-0.5@max0 -> -1`, `-2.5@max0 -> -3`, `-2.675@max2 -> -2.68`. A
/// toward-zero / floor mode would give an asymmetric `-2.67`. The C4 table has NO
/// negative-WITH-rounding row (its only negative is the integer -1234), so this
/// is a genuine gap + a bug-hypothesis guard (SIGN OF ROUNDING ON NEGATIVES).
#[test]
fn conf_negative_rounding_is_symmetric_away_from_zero() {
    let en = loc("en");
    let de = loc("de");
    assert_eq!(
        format(-0.5, &en, NumberOptions::frac(0, 0)),
        "-1",
        "-0.5@max0 must be -1 (away from zero, symmetric with +0.5->1)",
    );
    assert_eq!(
        format(-2.5, &en, NumberOptions::frac(0, 0)),
        "-3",
        "-2.5@max0 must be -3 (away from zero, symmetric with +2.5->3)",
    );
    assert_eq!(
        format(-2.675, &en, NumberOptions::frac(0, 2)),
        "-2.68",
        "-2.675@max2 must be -2.68 (away from zero, symmetric with +2.675->2.68)",
    );
    // Same magnitude, German separators — proves rounding is independent of the
    // locale symbol layer.
    assert_eq!(
        format(-2.675, &de, NumberOptions::frac(0, 2)),
        "-2,68",
        "-2.675@max2 (de) must be -2,68",
    );
}

/// DOC: number.rs:30-35 + number.rs:273-275 — f64->Decimal uses
/// `Decimal::try_from_f64(value, FloatPrecision::RoundTrip)` (shortest
/// round-tripping decimal), NOT scaled-f64 arithmetic, which dodges the binary
/// `2.67499…` trap. The classic FP rounding traps must round half-AWAY (the
/// shortest-decimal `2.675` rounds up to `2.68`), not down to `2.67` as a
/// `(v*100).round()/100` mutant would. C-NUM-03 + the SCALED-F64 TRAP hypothesis.
#[test]
fn conf_shortest_roundtrip_dodges_binary_rounding_trap() {
    let en = loc("en");
    // 2.675 — the headline trap: binary 2.67499… would round to 2.67; shortest
    // round-trip 2.675 rounds half-away to 2.68.
    assert_eq!(
        format(2.675, &en, NumberOptions::frac(0, 2)),
        "2.68",
        "2.675@max2 must be 2.68 (shortest-round-trip dodges the 2.67499 trap)",
    );
    // 1.005 — another classic: binary 1.00499… would round to 1.00.
    assert_eq!(
        format(1.005, &en, NumberOptions::frac(0, 2)),
        "1.01",
        "1.005@max2 must be 1.01",
    );
    // 8.575 — binary 8.5749… would round to 8.57.
    assert_eq!(
        format(8.575, &en, NumberOptions::frac(0, 2)),
        "8.58",
        "8.575@max2 must be 8.58",
    );
}

/// DOC: spec_c4 table Axis 7 (999_999.5@max0 -> 1,000,000) — fraction rounding
/// that CARRIES across the decimal point and into a new grouping boundary. This
/// adds the simple fraction-carry case (9.99@max1 -> 10.0) NOT in the table: the
/// `.99` rounds the integer up AND keeps a fixed-width single fraction zero.
#[test]
fn conf_rounding_carry_across_decimal_point() {
    let en = loc("en");
    // 9.99 @ max=1: .99 rounds up and carries into the integer; min 0 keeps no
    // trailing zero (ECMA-402 / CLDR — card w7-05 F1).
    assert_eq!(
        format(9.99, &en, NumberOptions::frac(0, 1)),
        "10",
        "9.99@max1 must carry to 10",
    );
    // 0.99 @ max=1: .99 -> 1.
    assert_eq!(
        format(0.99, &en, NumberOptions::frac(0, 1)),
        "1",
        "0.99@max1 must carry to 1",
    );
}

// ════════════════════════════════════════════════════════════════════════════
// C-NUM-06 — `max_fraction_digits == u8::MAX` is the "no cap" sentinel.
// ════════════════════════════════════════════════════════════════════════════

/// DOC: number.rs:101-103 + number.rs:280 — `max_fraction_digits == u8::MAX` is
/// the "no cap" sentinel: full f64 round-trip precision, the
/// `round_with_mode` branch is SKIPPED entirely (`if opts.max_fraction_digits !=
/// u8::MAX { .. }`). A many-fraction-digit value is emitted at full shortest-
/// round-trip precision, UNROUNDED — vs `max=2` which rounds to 2. Guards the
/// u8::MAX SENTINEL MISFIRE hypothesis (`>=`/`>`/off-by-one against u8::MAX).
#[test]
fn conf_max_u8max_is_no_cap_full_precision_unrounded() {
    let en = loc("en");
    // Full round-trip of 1/3 at the no-cap sentinel — many fraction digits, NOT
    // truncated/rounded to a short width.
    let third = format(1.0 / 3.0, &en, NumberOptions::defaults()); // max == u8::MAX
    assert_eq!(
        third, "0.3333333333333333",
        "max=u8::MAX must emit the full shortest-round-trip precision, unrounded",
    );
    // The no-cap value is NOT padded/rounded: 0.1 stays exactly "0.1".
    assert_eq!(
        format(0.1, &en, NumberOptions::defaults()),
        "0.1",
        "max=u8::MAX leaves 0.1 at its shortest form (no fixed-width pad)",
    );
}

/// DOC: number.rs:280 — the boundary: `max=255` (== u8::MAX, no cap, NO rounding)
/// vs `max=2` (< u8::MAX, rounding ON). For 2.675 the no-cap path yields the full
/// `"2.675"` while the capped path rounds to `"2.68"` — observably DIFFERENT, so
/// the `!= u8::MAX` guard is load-bearing. (A `>=`/`>` mutant or off-by-one that
/// treated 255 as a finite cap would round it to a 255-digit fraction or fail to
/// emit the full value.)
#[test]
fn conf_max_no_cap_vs_capped_observably_differ() {
    let en = loc("en");
    let no_cap = format(
        2.675,
        &en,
        NumberOptions::frac(0, u8::MAX), // 255 — no cap
    );
    let capped = format(2.675, &en, NumberOptions::frac(0, 2)); // max=2 — rounds
    assert_eq!(
        no_cap, "2.675",
        "no-cap (max=u8::MAX) emits full precision 2.675"
    );
    assert_eq!(capped, "2.68", "capped (max=2) rounds half-away to 2.68");
    assert_ne!(
        no_cap, capped,
        "the no-cap sentinel must be observably distinct from a finite cap",
    );
}

// ════════════════════════════════════════════════════════════════════════════
// C-NUM-07 — `min_fraction_digits` trailing-zero padding.
// ════════════════════════════════════════════════════════════════════════════

/// DOC: number.rs:97-99 + number.rs:289-292 — `min_fraction_digits` pads the
/// fraction with trailing zeros up to that many digits (`dec.pad_end(-(min))`);
/// `0` = no padding (the false arm of `if opts.min_fraction_digits > 0`). The C4
/// table has 2.5@min2->2.50 and 3@min2->3.00; this adds the min=0 no-op + a large
/// min on an integer + min<existing-fraction (no-op when the value already has
/// more digits). Guards the MIN_FRACTION PADDING ON THE WRONG SIGN hypothesis
/// (pad_end(-min) pads the FRACTION, not the integer side).
#[test]
fn conf_min_fraction_padding_edge_cases() {
    let en = loc("en");
    // Baseline (C4 already pins, re-asserted as the contract anchor): 2.5@min2 -> 2.50.
    assert_eq!(
        format(2.5, &en, NumberOptions::frac(2, 6)),
        "2.50",
        "2.5@min2 pads ONE trailing fraction zero -> 2.50 (NOT 250, NOT 002.5)",
    );
    // min=0: NO padding (the false branch). Use the no-cap max (u8::MAX) so the
    // finite-max fixed-width pad does not interfere — 2.5 stays 2.5. (A finite
    // `max=6` would force a 6-digit fixed-width fraction "2.500000"; that is the
    // MAX path, not the MIN path under test here.)
    assert_eq!(
        format(2.5, &en, NumberOptions::frac(0, u8::MAX)),
        "2.5",
        "min=0 (no-cap max) must NOT pad — the false arm of `if min > 0`",
    );
    // Large min on an integer: 5 @ min=6 -> 5.000000 (six fraction zeros).
    assert_eq!(
        format(5.0, &en, NumberOptions::frac(6, u8::MAX)),
        "5.000000",
        "5@min6 pads exactly six trailing fraction zeros",
    );
    // min < existing fraction width: 2.567 @ min=1 (max=3) -> 2.567 (no truncation,
    // no spurious pad — min only pads UP, never trims).
    assert_eq!(
        format(2.567, &en, NumberOptions::frac(1, 3)),
        "2.567",
        "min=1 on a 3-digit fraction is a no-op (min pads up, never trims)",
    );
}

/// DOC: number.rs:289-292 — padding is on the FRACTION side (`pad_end` at the
/// negative position `-(min)`), NOT the integer side. A sign-flipped
/// `pad_end(min)` would pad integer zeros (left of the decimal). Assert the
/// padded zeros land AFTER the decimal mark for a multi-digit integer value.
#[test]
fn conf_min_padding_lands_on_fraction_side_not_integer() {
    let en = loc("en");
    let de = loc("de");
    // 1234.5 @ min=3 -> 1,234.500 — three fraction zeros, integer grouping intact.
    assert_eq!(
        format(1234.5, &en, NumberOptions::frac(3, u8::MAX)),
        "1,234.500",
        "min=3 pads the FRACTION (1,234.500), never the integer side",
    );
    // German: comma decimal, the pad still lands on the fraction.
    assert_eq!(
        format(1234.5, &de, NumberOptions::frac(3, u8::MAX)),
        "1.234,500",
        "de min=3 pads the fraction after the comma decimal mark",
    );
}

// ════════════════════════════════════════════════════════════════════════════
// C-NUM-09 / C-NUM-18 — grouping toggle + cache-key flush (both call orders).
// ════════════════════════════════════════════════════════════════════════════

/// DOC: number.rs:104-106 + number.rs:212-217 — `grouping=false`
/// (`GroupingStrategy::Never`) suppresses separators even past three integer
/// digits, vs `grouping=true` (`GroupingStrategy::Auto`). The C4 table has
/// no_group rows for en/de/ar but OMITS fr (U+202F) and ja — this adds them, so
/// the Never branch is asserted for the narrow-NBSP and the duplicate-glyph
/// locales too.
#[test]
fn conf_no_group_suppresses_separators_incl_fr_and_ja() {
    // fr no_group: NO U+202F narrow NBSP, plain digits.
    assert_eq!(
        format(1_234_567.0, &loc("fr"), NumberOptions::no_group()),
        "1234567",
        "fr no_group must drop the U+202F group separator",
    );
    // ja no_group: NO ASCII comma.
    assert_eq!(
        format(1_234_567.0, &loc("ja"), NumberOptions::no_group()),
        "1234567",
        "ja no_group must drop the comma group separator",
    );
    // ar no_group: Arabic-Indic digits, NO U+066C thousands mark.
    assert_eq!(
        format(1_234_567.0, &loc("ar-u-nu-arab"), NumberOptions::no_group()),
        "\u{661}\u{662}\u{663}\u{664}\u{665}\u{666}\u{667}",
        "ar no_group keeps Arabic-Indic digits but drops the U+066C mark",
    );
}

/// DOC: number.rs:186-198 + number.rs:204 — the `DecimalFormatter` cache is keyed
/// by `(normalized tag, grouping)`; `grouping` is part of the key. If a mutant
/// dropped `grouping` from the key, the FIRST call for a tag would seed the cache
/// with one strategy and a later opposite-grouping call would get the stale
/// formatter. Drive BOTH orders within the SAME thread (defaults-then-no_group
/// AND no_group-then-defaults) for a >3-digit value; both must keep grouping and
/// no-grouping distinct. Guards the CACHE KEY DROPS grouping hypothesis.
#[test]
fn conf_grouping_cache_key_holds_both_call_orders() {
    // Order A: grouped first, then ungrouped (same thread, same locale).
    {
        let en = loc("en");
        let grouped = format(1_234_567.0, &en, NumberOptions::defaults());
        let ungrouped = format(1_234_567.0, &en, NumberOptions::no_group());
        assert_eq!(grouped, "1,234,567", "grouped-first: grouped is correct");
        assert_eq!(
            ungrouped, "1234567",
            "grouped-first: a later no_group call must NOT return the cached grouped formatter",
        );
    }
    // Order B: ungrouped first, then grouped (a DIFFERENT locale to avoid the
    // first block's cache, proving the order-B seeding too).
    {
        let de = loc("de");
        let ungrouped = format(1_234_567.0, &de, NumberOptions::no_group());
        let grouped = format(1_234_567.0, &de, NumberOptions::defaults());
        assert_eq!(
            ungrouped, "1234567",
            "ungrouped-first: ungrouped is correct"
        );
        assert_eq!(
            grouped, "1.234.567",
            "ungrouped-first: a later defaults call must NOT return the cached Never formatter",
        );
    }
}

// ════════════════════════════════════════════════════════════════════════════
// C-NUM-12 — a ZERO-MAGNITUDE result NEVER shows a sign (ECMA-402 signDisplay:auto).
// ════════════════════════════════════════════════════════════════════════════

/// DOC: number.rs:266-301 (the `if dec.absolute.is_zero() { set_sign(None) }`
/// strip) — USER RULING #12: a zero-magnitude result must NEVER render a minus
/// (ECMA-402 `signDisplay:auto`). `-0.0`, a negative value that ROUNDS to zero,
/// and the Arabic ALM+minus case all drop the sign: `format(-0.0, en) == "0"`,
/// NOT `"-0"`. (This DELIBERATELY changes the previously-blessed behavior that
/// ratified ICU's faithful "-0" — a contract change per explicit user ruling, NOT
/// a weakened test; the assertion is exact and band-aid-immune.)
#[test]
fn conf_zero_magnitude_never_shows_sign() {
    let en = loc("en");
    // -0.0: zero magnitude, no sign.
    assert_eq!(
        format(-0.0, &en, NumberOptions::defaults()),
        "0",
        "-0.0 -> \"0\" (zero magnitude never shows a sign, ECMA-402 signDisplay:auto)",
    );
    // With fraction padding the zero-magnitude result is still unsigned: -0.0 @
    // min2 -> 0.00, NOT -0.00.
    assert_eq!(
        format(-0.0, &en, NumberOptions::frac(2, 6)),
        "0.00",
        "-0.0@min2 -> 0.00 (no sign through padding)",
    );
    // Positive zero is also unsigned (parity — both zeros render identically).
    assert_eq!(
        format(0.0, &en, NumberOptions::defaults()),
        "0",
        "+0.0 -> \"0\" — identical to -0.0 (both zero magnitude, no sign)",
    );
    // ar-u-nu-arab: the Arabic minus pattern would emit a U+061C ALM + minus
    // before the magnitude; for a zero magnitude that whole sign affix is dropped
    // — bare Arabic-Indic zero, no ALM, no minus.
    let ar = loc("ar-u-nu-arab");
    assert_eq!(
        format(-0.0, &ar, NumberOptions::defaults()),
        "\u{660}",
        "ar -0.0 -> bare Arabic-Indic zero U+0660 (no ALM, no minus on zero magnitude)",
    );
}

/// DOC: number.rs:266-301 — a NEGATIVE value that ROUNDS to zero drops its sign
/// too (the strip is on the rounded `Decimal`'s magnitude, AFTER round + pad).
/// `-0.001 @ frac(0,2)` rounds half-away to a magnitude-zero `0.00` — and a
/// zero-magnitude result never shows a minus, so it is `"0.00"`, NOT `"-0.00"`.
#[test]
fn conf_negative_rounds_to_zero_drops_sign() {
    let en = loc("en");
    assert_eq!(
        format(-0.001, &en, NumberOptions::frac(0, 2)),
        "0",
        "-0.001@frac(0,2) rounds to zero magnitude -> \"0\" (no spurious minus)",
    );
    // The same magnitude on the integer side: -0.4 @ max0 rounds to 0 -> "0".
    assert_eq!(
        format(-0.4, &en, NumberOptions::frac(0, 0)),
        "0",
        "-0.4@max0 rounds to 0 -> \"0\" (no minus)",
    );
}

/// DOC: number.rs:266-301 — the sign strip is GATED on zero magnitude; a
/// genuinely non-zero negative KEEPS its minus. Guards against an over-broad
/// strip that would drop ALL signs. `-5 -> "-5"`, `-2.675@frac(0,2) -> "-2.68"`.
#[test]
fn conf_nonzero_negative_keeps_its_sign() {
    let en = loc("en");
    assert_eq!(
        format(-5.0, &en, NumberOptions::defaults()),
        "-5",
        "a non-zero negative keeps its sign (the strip is zero-magnitude-gated)",
    );
    assert_eq!(
        format(-2.675, &en, NumberOptions::frac(0, 2)),
        "-2.68",
        "-2.675@frac(0,2) is non-zero -> keeps the minus -> \"-2.68\"",
    );
    // A negative that rounds to a non-zero magnitude also keeps the sign.
    assert_eq!(
        format(-0.006, &en, NumberOptions::frac(0, 2)),
        "-0.01",
        "-0.006@frac(0,2) rounds to a NON-zero -0.01 -> keeps the minus",
    );
}

/// DOC: number.rs:330-338 — `plural_category` keys on the CLDR operands derived
/// from `|n|`/`i`/`v`, which are SIGN-INDEPENDENT (the operand `n` is the
/// absolute value). So `-0.0` classifies the SAME as `+0.0`: Arabic `Zero`
/// (n=0), English `Other`. Pins the -0.0 SPURIOUS MINUS hypothesis from the
/// plural side.
#[test]
fn conf_negative_zero_plural_category_is_sign_independent() {
    assert_eq!(
        plural_category(-0.0, &loc("ar")),
        PluralCategory::Zero,
        "ar plural_category(-0.0) -> Zero (n=0, sign-independent)",
    );
    assert_eq!(
        plural_category(0.0, &loc("ar")),
        PluralCategory::Zero,
        "ar plural_category(+0.0) -> Zero",
    );
    assert_eq!(
        plural_category(-0.0, &loc("en")),
        PluralCategory::Other,
        "en plural_category(-0.0) -> Other (0 is not the integer 1)",
    );
}

// ════════════════════════════════════════════════════════════════════════════
// C-NUM-15 — plural operands at FULL precision (the v-vs-i discriminator).
// ════════════════════════════════════════════════════════════════════════════

/// DOC: number.rs:321-329 + number.rs:334 — `plural_category` derives operands
/// from the shortest round-trip Decimal at FULL precision
/// (`NumberOptions::default()`, so `v` is preserved). Hence the SAME 1.5 input
/// classifies as fr `One` (i=1) but en/de `Other` (v≠0), and fr 0.5 `One` (i=0)
/// but en 0.5 `Other`. A mutant passing a fraction-capping opts would round 1.5
/// to 2 (fr -> Other) and lose v=1 (en -> One). Guards OPERAND PRECISION LOSS.
/// (The C4 sweep has these rows; this is the focused conf anchor for the
/// discriminator.)
#[test]
fn conf_plural_operands_preserve_v_for_fr_vs_en_discriminator() {
    let fr = loc("fr");
    let en = loc("en");
    let de = loc("de");
    // 1.5: fr One (i=1), en/de Other (v=1≠0) — same input, v-vs-i split.
    assert_eq!(
        plural_category(1.5, &fr),
        PluralCategory::One,
        "fr 1.5 -> One (i=1)"
    );
    assert_eq!(
        plural_category(1.5, &en),
        PluralCategory::Other,
        "en 1.5 -> Other (v=1, full precision preserved)",
    );
    assert_eq!(
        plural_category(1.5, &de),
        PluralCategory::Other,
        "de 1.5 -> Other (v=1)"
    );
    // 0.5: fr One (i=0), en Other.
    assert_eq!(
        plural_category(0.5, &fr),
        PluralCategory::One,
        "fr 0.5 -> One (i=0)"
    );
    assert_eq!(
        plural_category(0.5, &en),
        PluralCategory::Other,
        "en 0.5 -> Other"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// C-NUM-08 — `NumberOptions` constructors / Default field equality.
// ════════════════════════════════════════════════════════════════════════════

/// DOC: number.rs:109-148 — `defaults()` = {min:0, max:u8::MAX, grouping:true};
/// `frac(min,max)` = {min, max, grouping:true}; `no_group()` = {0, u8::MAX,
/// false}; `Default::default()` delegates to `defaults()`. All three are
/// `const fn`. Asserted field-by-field through the public `pub` fields (the
/// struct fields are public per number.rs:96-107) + a `const` evaluation proof.
#[test]
fn conf_number_options_constructors_field_equality() {
    // defaults()
    let d = NumberOptions::defaults();
    assert_eq!(d.min_fraction_digits, 0, "defaults min=0");
    assert_eq!(
        d.max_fraction_digits,
        u8::MAX,
        "defaults max=u8::MAX (no cap)"
    );
    assert!(d.grouping, "defaults grouping=true");
    // Default delegates to defaults().
    assert_eq!(
        NumberOptions::default(),
        d,
        "Default::default() == defaults()"
    );
    // frac(min,max): grouping stays on.
    let f = NumberOptions::frac(2, 4);
    assert_eq!(f.min_fraction_digits, 2);
    assert_eq!(f.max_fraction_digits, 4);
    assert!(f.grouping, "frac leaves grouping on");
    // no_group(): grouping off, full precision, no pad.
    let n = NumberOptions::no_group();
    assert_eq!(n.min_fraction_digits, 0);
    assert_eq!(n.max_fraction_digits, u8::MAX);
    assert!(!n.grouping, "no_group grouping=false");
    // const-evaluable (the doc claims `const fn`): force const contexts.
    const CD: NumberOptions = NumberOptions::defaults();
    const CF: NumberOptions = NumberOptions::frac(1, 3);
    const CN: NumberOptions = NumberOptions::no_group();
    assert_eq!(CD, d);
    assert_eq!(CF, NumberOptions::frac(1, 3));
    assert_eq!(CN, n);
}

// ════════════════════════════════════════════════════════════════════════════
// #8 — REGION-locale truncation fallback (en-US -> en, ar-EG -> ar) for BOTH the
// decimal formatter and the cardinal plural rules. The v0.1 blob ships only
// language-level locales; a region locale must FALL BACK, not panic.
// ════════════════════════════════════════════════════════════════════════════

/// DOC: number.rs:200-234 (`decimal_formatter_for` now routes through
/// `crate::format::fallback::construct_over_chain`) — a region-bearing locale
/// (`en-US`) truncation-falls-back to the shipped `en` blob data instead of
/// panicking on `Missing data`. Ground truth: `format(123456.0, en-US)` equals
/// `format(123456.0, en)` byte-for-byte (`"123,456"`), the same way the date path
/// already falls back. (Before the fix this PANICKED on the `DecimalFormatter`
/// construction.)
#[test]
fn conf_en_us_number_format_truncation_falls_back_to_en() {
    let en = loc("en");
    let en_us = loc("en-US");
    // Must not panic, and must equal the shipped `en` form.
    let got = format(123_456.0, &en_us, NumberOptions::defaults());
    assert_eq!(
        got, "123,456",
        "en-US falls back to en grouping (not a panic, not root)"
    );
    assert_eq!(
        got,
        format(123_456.0, &en, NumberOptions::defaults()),
        "format(en-US) is byte-identical to format(en)",
    );
    // de-DE / fr-FR region tags also fall back to their language data.
    assert_eq!(
        format(1234.5, &loc("de-DE"), NumberOptions::frac(2, 2)),
        "1.234,50",
        "de-DE falls back to de (group '.', comma decimal)",
    );
    assert_eq!(
        format(1234.5, &loc("fr-FR"), NumberOptions::frac(2, 2)),
        "1\u{202F}234,50",
        "fr-FR falls back to fr (U+202F group, comma decimal)",
    );
}

/// DOC: number.rs:236-265 (`cardinal_rules_for` now routes through the shared
/// fallback chain) — `plural_category` over a region locale (`en-US`, `ar-EG`)
/// reaches the shipped `en` / `ar` cardinal rules instead of panicking. Ground
/// truth: `en-US` matches `en` (1 -> One, 2 -> Other) and `ar-EG` matches `ar`
/// across the six-form bands. (Before the fix this PANICKED on the
/// `PluralRules` construction for the region tag.)
#[test]
fn conf_region_locale_plural_category_falls_back() {
    // en-US plural == en plural.
    let en = loc("en");
    let en_us = loc("en-US");
    assert_eq!(
        plural_category(1.0, &en_us),
        PluralCategory::One,
        "en-US 1 -> One (no panic)"
    );
    assert_eq!(
        plural_category(2.0, &en_us),
        PluralCategory::Other,
        "en-US 2 -> Other"
    );
    assert_eq!(
        plural_category(1.0, &en_us),
        plural_category(1.0, &en),
        "en-US plural matches en",
    );
    // ar-EG plural == ar plural across the six-form bands (3 -> Few, 11 -> Many).
    let ar = loc("ar");
    let ar_eg = loc("ar-EG");
    for n in [0.0, 1.0, 2.0, 3.0, 11.0, 100.0] {
        assert_eq!(
            plural_category(n, &ar_eg),
            plural_category(n, &ar),
            "ar-EG plural_category({n}) matches ar (region falls back, no panic)",
        );
    }
    // Spot-check the six-form bands are genuinely reached (not collapsed to Other).
    assert_eq!(
        plural_category(3.0, &ar_eg),
        PluralCategory::Few,
        "ar-EG 3 -> Few"
    );
    assert_eq!(
        plural_category(11.0, &ar_eg),
        PluralCategory::Many,
        "ar-EG 11 -> Many"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// #13 — `min > max` clamps the effective maximum UP to min (CLDR fidelity):
// round at max(min,max), THEN pad to min.
// ════════════════════════════════════════════════════════════════════════════

/// DOC: number.rs:266-301 (`effective_max = max(min, max)`) — USER RULING #13:
/// when `min > max`, CLDR clamps the effective maximum UP to `min`. So
/// `frac(5, 2)` on 2.675 rounds at FIVE fraction digits (not the smaller 2 →
/// which would give "2.68000"), leaving the full "2.675", then pads to min=5 →
/// `"2.67500"`. A naive round-at-`max=2`-then-pad-to-`min=5` would WRONGLY produce
/// "2.68000". The clamp-max-up rule pins the difference.
#[test]
fn conf_min_gt_max_rounds_at_min_not_max() {
    let en = loc("en");
    // frac(5,2): min=5 > max=2 → round at effective_max=5 (no rounding of 2.675),
    // then pad to 5 → "2.67500".
    assert_eq!(
        format(2.675, &en, NumberOptions::frac(5, 2)),
        "2.67500",
        "min(5)>max(2) rounds at 5 (keeps 2.675), pads to 5 -> 2.67500 (NOT 2.68000)",
    );
    // A value with MORE than min fraction digits, min>max: round at min, no pad
    // needed. 2.6789 @ frac(3,1) → round at 3 → 2.679, min=3 already satisfied.
    assert_eq!(
        format(2.6789, &en, NumberOptions::frac(3, 1)),
        "2.679",
        "min(3)>max(1) rounds at 3 -> 2.679 (NOT rounded at the smaller max=1)",
    );
    // Equal min==max is unaffected (the usual fixed-width path): frac(2,2) rounds
    // at 2 and the value 2.675 → 2.68.
    assert_eq!(
        format(2.675, &en, NumberOptions::frac(2, 2)),
        "2.68",
        "min==max(2) rounds at 2 -> 2.68 (the clamp is a no-op when min<=max)",
    );
}

// ════════════════════════════════════════════════════════════════════════════
// C-NUM-17 — MODULE BOUNDARY: `format::number`'s public surface is exactly the
// four number items. The sibling formatters live in their own modules.
// ════════════════════════════════════════════════════════════════════════════

/// DOC: number.rs:1-6 — `format::number` owns the NUMBER surface: `format`,
/// `plural_category`, `NumberOptions`, `PluralCategory`. That is all of it.
///
/// This was a D2 ANTI-VAPOR test, asserting that currency / unit / relative-time
/// had no surface anywhere (DECISIONS.md D2 deferred them to "v0.2"). D2 was ruled
/// invalid and the trio now SHIPS in its own modules, each with its own CLDR
/// conformance witness — so the absence framing is dead, but the underlying
/// MODULE-BOUNDARY contract it enforced is still real and still worth pinning: this
/// module exposes number items and nothing else.
///
/// This is the POSITIVE half (the four items are reachable and correctly typed).
/// The negative half — that no FOREIGN formatter item creeps into `number.rs` —
/// cannot be written as a `use` (naming an absent path is a compile error, not a
/// runtime assertion), so it is pinned by the source-text guard in
/// `cov_number_edges.rs::number_module_source_exposes_only_the_number_surface`.
#[test]
fn conf_number_module_public_surface_is_exactly_the_four_number_items() {
    // The full public surface — these four are ALL of it (number.rs module scope).
    let _f: fn(f64, &Locale, NumberOptions) -> String = format;
    let _p: fn(f64, &Locale) -> PluralCategory = plural_category;
    let _o: NumberOptions = NumberOptions::defaults();
    let _c: PluralCategory = PluralCategory::Other;
    assert_eq!(_o, NumberOptions::default());
    assert_eq!(_c, PluralCategory::Other);
}

/// Card `w7-05` — the per-kind formatters are private arms now; this test
/// reaches them through the ONE door (`openapp_i18n::format::value`), under
/// their old names so every assertion stays as it was.
#[allow(dead_code, unused_imports)]
mod door {
    pub mod number {
        pub use openapp_i18n::format::number::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, locale: &Locale, options: NumberOptions) -> String {
            value(&Value::number(v, options), locale)
        }
        pub fn format_integer(v: i128, locale: &Locale, grouping: bool) -> String {
            value(&Value::integer(v, grouping), locale)
        }
    }
    pub mod date {
        pub use openapp_i18n::format::date::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(dt: &DateTime, locale: &Locale, style: DateStyle) -> String {
            let (year, month, day) = (dt.date.year, dt.date.month, dt.date.day);
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_timestamp(
            unix: i64,
            tz: &str,
            locale: &Locale,
            style: DateStyle,
        ) -> Result<String, DateError> {
            zoned_date_time(unix, tz).map(|z| format(&z.date_time(), locale, style))
        }
        pub fn format_civil_date(
            year: i32,
            month: u8,
            day: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_year_month(year: i32, month: u8, locale: &Locale) -> String {
            value(
                &Value::year_month(CalendarDate {
                    year,
                    month,
                    day: 1,
                }),
                locale,
            )
        }
        pub fn format_time(hour: u8, minute: u8, second: Option<u8>, locale: &Locale) -> String {
            value(
                &Value::time(
                    Time::from_hms(hour, minute, second.unwrap_or(0)),
                    second.is_some(),
                ),
                locale,
            )
        }
        #[allow(clippy::too_many_arguments)]
        pub fn format_date_time(
            year: i32,
            month: u8,
            day: u8,
            hour: u8,
            minute: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date_time(
                    DateTime {
                        date: CalendarDate { year, month, day },
                        time: Time::from_hms(hour, minute, 0),
                    },
                    style,
                ),
                locale,
            )
        }
    }
    pub mod currency {
        pub use openapp_i18n::format::currency::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            code: CurrencyCode,
            locale: &Locale,
            options: CurrencyOptions,
        ) -> String {
            value(&Value::currency(v, code, options), locale)
        }
    }
    pub mod unit {
        pub use openapp_i18n::format::unit::*;
        use openapp_i18n::format::{try_value, value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, unit: &str, locale: &Locale, options: UnitOptions) -> String {
            value(&Value::unit(v, unit.to_owned(), options), locale)
        }
        pub fn try_format(
            v: f64,
            unit: &str,
            locale: &Locale,
            options: UnitOptions,
        ) -> Option<String> {
            try_value(&Value::unit(v, unit.to_owned(), options), locale)
        }
    }
    pub mod relative_time {
        pub use openapp_i18n::format::relative_time::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            unit: RelativeTimeUnit,
            locale: &Locale,
            options: RelativeTimeOptions,
        ) -> String {
            value(&Value::relative(v, unit, options), locale)
        }
    }
}
