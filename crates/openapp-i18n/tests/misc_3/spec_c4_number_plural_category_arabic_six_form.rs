//! SPEC (COVERAGE SEAM — GREEN BY DESIGN) — Phase 5.0-i18n entry **C4** (number +
//! date formatters, greened by production card **p5i18n-10**). Pins the CLDR
//! cardinal plural-category contract that `format::number::plural_category(value,
//! &Locale) -> PluralCategory` MUST satisfy across the 5 shipped locales — with
//! Arabic exercising **all six** CLDR forms (zero/one/two/few/many/other) and
//! fr/en/ja/de pinning the cross-locale table — over a value sweep
//! (0, 1, 2, 3..=10, 11..=99, 100, 102, plus fractional values).
//!
//! ## Why this seam is GREEN, not RED (is_red = false — greenfield)
//!
//! The witnessed production surface does NOT exist yet on `main`:
//! `crates/openapp-i18n/src/format/{mod.rs,number.rs}` is unwritten, `openapp-i18n`
//! re-exports no `format` module (`lib.rs` is the 8-line Phase-0 placeholder; its
//! `[dependencies]`/`[dev-dependencies]` are empty — no `icu_plurals`, no
//! `openapp-geo`), and `openapp_geo::Locale` (Q1, card p5i18n-02) does not exist.
//! An integration test that `use`d `openapp_i18n::format::number::plural_category`
//! / `openapp_i18n::format::number::PluralCategory` / `openapp_geo::Locale` would
//! fail to **COMPILE** — a setup error, never a band-aid-immune behavioral RED.
//! Per `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("Coverage allowance") this
//! greenfield gap is therefore gated by a **mutation-resistant GREEN coverage
//! seam** that encodes the exact CLDR spec the card must satisfy, runs GREEN today
//! (this crate has zero deps; this file adds none — pure `std`), and carries the
//! documented mutations below that flip it RED the moment a maker deviates from the
//! published CLDR table.
//!
//! The seam reifies the contract as a local oracle (`cldr_category`) that mirrors,
//! operand-for-operand, the CLDR cardinal rules `format::number::plural_category`
//! MUST reproduce by constructing `icu_plurals::PluralRules` over the SAME committed
//! Q2/Q5 blob (DECISIONS.md Q5: "one CLDR source of truth with the formatters" — NO
//! direct `intl-pluralrules` edge; the rules are driven from the same datagen blob
//! as `DecimalFormatter`). The CLDR cardinal rules pinned here are the published
//! CLDR-47 expressions:
//!
//!   ar:  zero  n = 0
//!        one   n = 1
//!        two   n = 2
//!        few   n % 100 = 3..10
//!        many  n % 100 = 11..99
//!        other (everything else, incl. all fractional values)
//!   fr:  one   i = 0,1                          (so 0 -> one, AND 0.x / 1.x -> one)
//!        many  e = 0 and i != 0 and i % 1000000 = 0 and v = 0   (compact -> other in our sweep)
//!        other (everything else)
//!   en:  one   i = 1 and v = 0                  (exactly the integer 1)
//!        other (everything else)
//!   de:  one   i = 1 and v = 0                  (identical shape to en)
//!        other (everything else)
//!   ja:  other (single form — no category distinctions at all)
//!
//! where the CLDR operands are: `n` = absolute value, `i` = integer digits,
//! `v` = count of visible fraction digits (with trailing zeros), `e` = compact
//! decimal exponent (0 for the plain, non-compact values this sweep formats).
//!
//! ## The mutation this seam catches (how it flips RED — AP#18 revert-replay)
//!
//! When **p5i18n-10** lands, a maker MUST retarget the assertion column of
//! `CASES` (and the oracle) onto the real production path:
//!
//! ```ignore
//! // p5i18n-10 retarget (replaces the local oracle):
//! use openapp_i18n::format::number::{plural_category, PluralCategory};
//! use openapp_geo::Locale;
//! let loc: Locale = case.locale_tag.parse().expect("shipped locale tag parses");
//! assert_eq!(
//!     plural_category(case.value, &loc),          // production: icu_plurals over the Q2/Q5 blob
//!     case.expected,                               // the CLDR-published category for this value
//! );
//! ```
//!
//! That retarget makes the seam a live behavioral assertion against
//! `format::number::plural_category` — which constructs `icu_plurals::PluralRules`
//! (`try_new_cardinal_with_buffer_provider`) from the committed CLDR blob and maps
//! the icu category onto the public `PluralCategory`. The MUTATIONS it then kills:
//!
//! 1. **`n == 1` band-aid (the headline).** A naive `if n == 1 { One } else { Other }`
//!    formatter — or any implementation that hard-codes en-style one/other for ALL
//!    locales — FAILS Arabic's `two`/`few`/`many` bands (count 2 -> `Two`, count 5 ->
//!    `Few`, count 11 -> `Many`, count 0 -> `Zero`) AND fails French's `0 -> one`
//!    (a band-aid returns `Other` for 0; CLDR fr returns `One`). The seam asserts six
//!    DISTINCT Arabic categories AND the fr-0 case, so a one/other collapse is
//!    undetectable to neither.
//! 2. **Locale-blind selection.** A formatter that uses ONE locale's rules for every
//!    locale (e.g. always Arabic, or always English) breaks the cross-locale table:
//!    Japanese must be `Other` for EVERY value (including 1 and 2), English/German
//!    must split ONLY at the integer 1, French must additionally fold `0 -> One`. A
//!    single ruleset cannot satisfy all five columns.
//! 3. **Integer-only / wrong-operand selection.** Arabic's `few`/`many` are `n % 100`
//!    bands, not exact-integer or `n < 10` checks: 100 and 102 must be `Other`
//!    (102 % 100 = 2, not in 3..10), 3 and 10 must be `Few`, 11 and 99 must be `Many`.
//!    A `% 10` mutant, an `<= 10 -> few` mutant, or one that mishandles 100/102
//!    flips RED. Fractional values further pin the operands: ar fractionals -> `Other`
//!    (n is not an integer in any band), but fr `1.5 -> One` (i = 1) and en/de
//!    `1.5 -> Other` (v != 0) — a formatter that ignores `v`/`i` and keys only on `n`
//!    cannot satisfy fr-vs-en on the same 1.5 input.
//!
//! Until p5i18n-10 lands, the oracle stands in for `format::number::plural_category`;
//! the mutation-resistance is in the **shape** of the contract (the published CLDR
//! cardinal table across five locales spanning every operand the rules touch — n, i,
//! v, the n%100 bands, the i=0,1 fold, the single-form column), not in any particular
//! implementation, so a maker who lands a wrong selector cannot green this seam without
//! also editing this file — and editing it to match a wrong implementation is the AP#18
//! revert-replay defect the verifier catches (reverting the maker's CLDR wiring must
//! re-RED the retargeted seam).
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken the per-value
//! category assertions to "is `One` or `Other`", collapse the six Arabic forms, drop
//! the fr `0 -> One` case, the ja single-form column, or the fractional rows — those
//! are exactly the band-aids the seam exists to forbid.
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md (entry C4 / card p5i18n-10; the INDEX
//! lands in planning phase 3 — this seam is authored in phase 2 ahead of it). Design
//! inputs DECISIONS.md Q2 (blob data story) + Q4 (`to_icu_locale` bridge carrying the
//! CLDR rules) + Q5 (`icu_plurals` single-CLDR-source). Gap at
//! crates/openapp-i18n/src/format/number.rs (unwritten) + crates/openapp-geo/src/locale.rs
//! (unwritten). CLDR ground truth: unicode.org CLDR-47 language_plural_rules (ar/fr/en/de/ja
//! cardinal).

use std::collections::BTreeSet;

// ─────────────────────────────────────────────────────────────────────────────
// p5i18n-10 RETARGET (header recipe :58-67): the local oracle the seam stood in
// for — the `cldr_category` CLDR reimplementation + its `Operands` derivation +
// the `is_fr_many`/`int_mod_100` helpers + the local `PluralCategory` enum — is
// DELETED. The PRODUCTION `PluralCategory` is imported, and the name-preserving
// `cldr_category(tag, value)` shim now PARSES the tag into a `Locale` and calls
// the live `openapp_i18n::format::number::plural_category(value, &loc)` (which
// constructs `icu_plurals::PluralRules` cardinal over the committed Q2/Q5 blob).
// The `CASES` sweep + all four `#[test]`s are UNCHANGED — they now assert the
// real production category (AP#15; AP#18: reverting the `PluralRules` wiring or
// swapping in the `n==1` band-aid re-REDs the Arabic six-form set).
// ─────────────────────────────────────────────────────────────────────────────
use openapp_geo::Locale;
use openapp_i18n::format::number::{plural_category, PluralCategory};

/// Name-preserving adapter onto the LIVE production path (the local CLDR oracle
/// it replaced is deleted — see the retarget banner). Parses the shipped tag and
/// returns `plural_category(value, &loc)`.
fn cldr_category(locale_tag: &str, value: f64) -> PluralCategory {
    let loc: Locale = locale_tag.parse().expect("shipped locale tag parses");
    plural_category(value, &loc)
}

/// One row of the cross-locale CLDR sweep: a locale tag, a numeric value, and the
/// CLDR-published cardinal category that `format::number::plural_category` MUST return.
struct Case {
    locale_tag: &'static str,
    value: f64,
    expected: PluralCategory,
}

use PluralCategory::*;

/// The witnessed sweep. Spans 0, 1, 2, the `3..=10` band, the `11..=99` band, 100, 102,
/// and fractional values — across all five shipped locales. Arabic exercises all six
/// forms; fr/en/de/ja pin the cross-locale table.
const CASES: &[Case] = &[
    // ── Arabic: all six categories over the value sweep. ─────────────────────
    Case {
        locale_tag: "ar",
        value: 0.0,
        expected: Zero,
    },
    Case {
        locale_tag: "ar",
        value: 1.0,
        expected: One,
    },
    Case {
        locale_tag: "ar",
        value: 2.0,
        expected: Two,
    },
    Case {
        locale_tag: "ar",
        value: 3.0,
        expected: Few,
    }, // n%100=3  → few (band start)
    Case {
        locale_tag: "ar",
        value: 5.0,
        expected: Few,
    },
    Case {
        locale_tag: "ar",
        value: 10.0,
        expected: Few,
    }, // n%100=10 → few (band end)
    Case {
        locale_tag: "ar",
        value: 11.0,
        expected: Many,
    }, // n%100=11 → many (band start)
    Case {
        locale_tag: "ar",
        value: 50.0,
        expected: Many,
    },
    Case {
        locale_tag: "ar",
        value: 99.0,
        expected: Many,
    }, // n%100=99 → many (band end)
    Case {
        locale_tag: "ar",
        value: 100.0,
        expected: Other,
    }, // n%100=0  → other
    Case {
        locale_tag: "ar",
        value: 102.0,
        expected: Other,
    }, // n%100=2  → other (NOT two: n=102≠2)
    Case {
        locale_tag: "ar",
        value: 103.0,
        expected: Few,
    }, // n%100=3  → few (wraps back)
    Case {
        locale_tag: "ar",
        value: 111.0,
        expected: Many,
    }, // n%100=11 → many (wraps back)
    Case {
        locale_tag: "ar",
        value: 2.5,
        expected: Other,
    }, // fractional → other (n not integer)
    Case {
        locale_tag: "ar",
        value: 0.5,
        expected: Other,
    }, // fractional → other (n≠0)
    // ── French: one = i∈{0,1}; everything else other for the plain sweep. ────
    Case {
        locale_tag: "fr",
        value: 0.0,
        expected: One,
    }, // 0 → one (the headline fr fold)
    Case {
        locale_tag: "fr",
        value: 1.0,
        expected: One,
    },
    Case {
        locale_tag: "fr",
        value: 0.5,
        expected: One,
    }, // i=0 → one
    Case {
        locale_tag: "fr",
        value: 1.5,
        expected: One,
    }, // i=1 → one (contrast en/de below)
    Case {
        locale_tag: "fr",
        value: 2.0,
        expected: Other,
    },
    Case {
        locale_tag: "fr",
        value: 5.0,
        expected: Other,
    },
    Case {
        locale_tag: "fr",
        value: 11.0,
        expected: Other,
    },
    Case {
        locale_tag: "fr",
        value: 100.0,
        expected: Other,
    },
    Case {
        locale_tag: "fr",
        value: 102.0,
        expected: Other,
    },
    Case {
        locale_tag: "fr",
        value: 1_000_000.0,
        expected: Many,
    }, // i%1e6=0, v=0 → many
    // ── English: one = exactly integer 1. ────────────────────────────────────
    Case {
        locale_tag: "en",
        value: 0.0,
        expected: Other,
    }, // 0 → other (NOT one — contrast fr)
    Case {
        locale_tag: "en",
        value: 1.0,
        expected: One,
    },
    Case {
        locale_tag: "en",
        value: 1.5,
        expected: Other,
    }, // v≠0 → other (contrast fr 1.5→one)
    Case {
        locale_tag: "en",
        value: 2.0,
        expected: Other,
    },
    Case {
        locale_tag: "en",
        value: 5.0,
        expected: Other,
    },
    Case {
        locale_tag: "en",
        value: 11.0,
        expected: Other,
    },
    Case {
        locale_tag: "en",
        value: 100.0,
        expected: Other,
    },
    Case {
        locale_tag: "en",
        value: 102.0,
        expected: Other,
    },
    // ── German: identical cardinal shape to English. ─────────────────────────
    Case {
        locale_tag: "de",
        value: 0.0,
        expected: Other,
    },
    Case {
        locale_tag: "de",
        value: 1.0,
        expected: One,
    },
    Case {
        locale_tag: "de",
        value: 1.5,
        expected: Other,
    },
    Case {
        locale_tag: "de",
        value: 2.0,
        expected: Other,
    },
    Case {
        locale_tag: "de",
        value: 100.0,
        expected: Other,
    },
    Case {
        locale_tag: "de",
        value: 102.0,
        expected: Other,
    },
    // ── Japanese: single form — every value is other. ────────────────────────
    Case {
        locale_tag: "ja",
        value: 0.0,
        expected: Other,
    },
    Case {
        locale_tag: "ja",
        value: 1.0,
        expected: Other,
    }, // even 1 → other (no `one` category)
    Case {
        locale_tag: "ja",
        value: 2.0,
        expected: Other,
    },
    Case {
        locale_tag: "ja",
        value: 5.0,
        expected: Other,
    },
    Case {
        locale_tag: "ja",
        value: 100.0,
        expected: Other,
    },
];

/// THE CROSS-LOCALE CLDR TABLE. Each value's category MUST equal the CLDR-published
/// cardinal category for its locale. This is the band-aid-immune core: a single `n==1`
/// formatter, or a locale-blind one, cannot satisfy all rows at once (header mutations
/// #1/#2/#3). Asserted here via the oracle; retargeted onto
/// `format::number::plural_category(value, &loc)` by p5i18n-10.
#[test]
fn cldr_cardinal_categories_match_published_table_across_five_locales() {
    for case in CASES {
        let got = cldr_category(case.locale_tag, case.value);
        assert_eq!(
            got, case.expected,
            "CLDR cardinal category for locale {:?} value {} must be {:?} (got {:?}) — \
             published CLDR-47 cardinal rule",
            case.locale_tag, case.value, case.expected, got,
        );
    }
}

/// ARABIC SIX-FORM — the C4 headline. Over the sweep, Arabic must produce ALL SIX
/// distinct CLDR categories. A formatter collapsing any pair (e.g. en-style one/other,
/// which loses zero/two/few/many) cannot. This pins band-aid immunity from the Arabic
/// side: the set of categories Arabic yields over the sweep has exactly six members.
#[test]
fn arabic_exercises_all_six_cldr_cardinal_forms() {
    let ar_categories: BTreeSet<PluralCategory> = CASES
        .iter()
        .filter(|c| c.locale_tag == "ar")
        .map(|c| cldr_category(c.locale_tag, c.value))
        .collect();
    let all_six: BTreeSet<PluralCategory> =
        [Zero, One, Two, Few, Many, Other].into_iter().collect();
    assert_eq!(
        ar_categories, all_six,
        "Arabic over the value sweep must exercise ALL SIX CLDR cardinal categories \
         (zero/one/two/few/many/other); got {:?}. A one/other (n==1 band-aid) collapse \
         loses zero/two/few/many and fails this.",
        ar_categories,
    );
}

/// LOCALE-AWARENESS DISCRIMINATORS — the rows where two locales DISAGREE on the SAME
/// value, proving the selector consults the locale's CLDR rules and the right operands,
/// not a single hard-coded ruleset (header mutation #2/#3).
#[test]
fn same_value_yields_locale_specific_categories() {
    // value 0: fr → One (i=0,1 fold), en/de/ja → Other, ar → Zero. THREE distinct
    // categories for the SAME input across locales — only a locale-aware selector passes.
    assert_eq!(cldr_category("fr", 0.0), One, "fr CLDR: 0 → one (i=0)");
    assert_eq!(cldr_category("en", 0.0), Other, "en CLDR: 0 → other");
    assert_eq!(cldr_category("de", 0.0), Other, "de CLDR: 0 → other");
    assert_eq!(cldr_category("ar", 0.0), Zero, "ar CLDR: 0 → zero");
    assert_eq!(
        cldr_category("ja", 0.0),
        Other,
        "ja CLDR: 0 → other (single form)"
    );

    // value 2: ar → Two (the dual), fr/en/de → Other, ja → Other. Arabic's dual is the
    // discriminating form absent from every other shipped locale.
    assert_eq!(cldr_category("ar", 2.0), Two, "ar CLDR: 2 → two (dual)");
    assert_eq!(cldr_category("fr", 2.0), Other, "fr CLDR: 2 → other");
    assert_eq!(cldr_category("en", 2.0), Other, "en CLDR: 2 → other");

    // value 1.5: fr → One (i=1), en/de → Other (v≠0). Same fractional input splits on the
    // `v` operand — a selector keying only on `n` cannot produce both.
    assert_eq!(cldr_category("fr", 1.5), One, "fr CLDR: 1.5 → one (i=1)");
    assert_eq!(
        cldr_category("en", 1.5),
        Other,
        "en CLDR: 1.5 → other (v=1)"
    );
    assert_eq!(
        cldr_category("de", 1.5),
        Other,
        "de CLDR: 1.5 → other (v=1)"
    );

    // value 1: ja → Other even though it is the integer one — Japanese has NO `one`
    // category. A formatter that special-cases n==1 globally wrongly returns One here.
    assert_eq!(
        cldr_category("ja", 1.0),
        Other,
        "ja CLDR: 1 → other (no `one` category)"
    );
    assert_eq!(cldr_category("en", 1.0), One, "en CLDR: 1 → one");
}

/// ARABIC n%100 BAND BOUNDARIES — the `few` (3..=10) and `many` (11..=99) bands are
/// modular, and 100/102 fall through to `other`. Pins header mutation #3 (an integer-only
/// or `n<10`/`% 10` mutant, or one mishandling 100/102, flips RED).
#[test]
fn arabic_few_many_bands_are_n_mod_100() {
    // few band edges (3 and 10) and a wrap (103 → n%100=3 → few).
    for &v in &[3.0, 4.0, 7.0, 10.0, 103.0, 110.0] {
        assert_eq!(
            cldr_category("ar", v),
            Few,
            "ar CLDR: {v} (n%100 ∈ 3..=10) → few",
        );
    }
    // many band edges (11 and 99) and a wrap (111 → n%100=11 → many).
    for &v in &[11.0, 25.0, 99.0, 111.0, 199.0] {
        assert_eq!(
            cldr_category("ar", v),
            Many,
            "ar CLDR: {v} (n%100 ∈ 11..=99) → many",
        );
    }
    // 100 (n%100=0) and 102 (n%100=2) fall through to other — NOT few/many/two.
    assert_eq!(
        cldr_category("ar", 100.0),
        Other,
        "ar CLDR: 100 (n%100=0) → other"
    );
    assert_eq!(
        cldr_category("ar", 102.0),
        Other,
        "ar CLDR: 102 (n%100=2, n≠2) → other"
    );
}
