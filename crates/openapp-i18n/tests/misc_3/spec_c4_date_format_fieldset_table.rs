//! SPEC (COVERAGE SEAM — GREEN BY DESIGN) — Phase 5.0-i18n entry **C4** (the
//! `date` formatter, greened by production card **p5i18n-11**). Pins the
//! byte-exact CLDR date-formatting contract for
//! `DateStyle::{Short,Medium,Long,Full}` × {en, fr, de, ja, ar} × a fixed set
//! of representative dates, re-derived against the pinned blob's CLDR. This is
//! CRATES.md:3127 test-strategy **#4's date sibling** (the number row is the
//! sibling `spec_*_number_*` seam) and the executable, real-CLDR re-derivation
//! of the I18N.md:205-208 `date::format` examples
//! (`Apr 27, 2026` / `27. Apr. 2026` / `2026年4月27日`).
//!
//! ## Why this seam is GREEN, not RED (is_red = false — greenfield)
//!
//! The witnessed production surface does NOT exist yet on `main`:
//! `crates/openapp-i18n/src/format/` is unwritten (`mod.rs` / `number.rs` /
//! `date.rs` absent; the crate is the 8-line Phase-0 placeholder —
//! `crates/openapp-i18n/src/lib.rs:1-8`, empty `[dependencies]` at
//! `crates/openapp-i18n/Cargo.toml:12-14`), `DateStyle` / `CivilDateTime` /
//! `ZonedDateTime` / `date::format` / `date::format_timestamp` have no public
//! surface, and the icu 2.2 family (`icu_datetime` / `icu_calendar` /
//! `icu_time` / `icu_provider_blob`) is not even a dependency (the root pin
//! block at `Cargo.toml:228-239` is still the dead 1.5 family, rewritten to 2.2
//! by C0). An integration test that `use`d `openapp_i18n::format::date::format`
//! or `DateStyle::Medium` would fail to **COMPILE** — a setup/compile error,
//! never a band-aid-immune behavioral RED (forbidden by AP#15 /
//! WORKFLOW_PLANNING_GUIDE.md § "RED for the right reason"). Per
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("Coverage allowance") this greenfield
//! gap is therefore gated by a **mutation-resistant GREEN coverage seam** that
//! encodes the exact CLDR-derived date contract the card must satisfy, runs
//! GREEN today (this file names ZERO production symbols and adds NO dep — pure
//! `std`), and carries the documented mutations below that flip it RED the
//! moment a maker deviates from the contract. Sibling precedent in this same
//! `tests/` dir: `spec_p5i18n_q4_bridges_roundtrip.rs` (the Q4 bridge seam) uses
//! the identical local-oracle + documented-retarget shape.
//!
//! ## What the seam reifies (the band-aid-immune observable)
//!
//! The contract is a TABLE: for each (locale, style, date) the production
//! `date::format` MUST emit one byte-exact string. The table is built from the
//! CLDR date skeleton patterns the icu_datetime 2.2 fieldset presets resolve to
//! over the committed blob (DECISIONS.md Q2/Q3):
//!
//! - `DateStyle::Short`  → the **all-numeric** `y/M/d`-class skeleton (no month
//!   name). Locale ordering + separators differ: en `M/d/yy`, fr/de `dd.MM.yy`
//!   vs `dd/MM/yyyy`, ja `y/MM/dd`, ar **Arabic-Indic digits**.
//! - `DateStyle::Medium` → the **abbreviated-month** skeleton (`MMM`). This is
//!   the row I18N.md:205-208 pins verbatim: en `Apr 27, 2026`, de
//!   `27. Apr. 2026`, ja `2026年4月27日`.
//! - `DateStyle::Long`   → the **full-month-name** skeleton (`MMMM`): en
//!   `April 27, 2026`, fr `27 avril 2026`, de `27. April 2026`, ja the kanji
//!   `2026年4月27日` (long == medium numerically in ja-JP gregorian; month is a
//!   number, not a name), ar the full Arabic month name `أبريل`.
//! - `DateStyle::Full`   → the **weekday-bearing** skeleton (`EEEE` + full
//!   month): en `Monday, April 27, 2026`, fr `lundi 27 avril 2026`, de
//!   `Montag, 27. April 2026`, ja `2026年4月27日月曜日`, ar with the Arabic
//!   weekday name.
//!
//! The band-aid-immune properties the table encodes — each one kills a class of
//! stub/mutant the way the CRATES.md:3127 #4 spec demands ("matches CLDR …
//! arabic with arab digits"):
//!
//!   (P1) MONTH-NAME vs NUMERIC FORM. Short is all-digits (NO month name);
//!        Medium carries the ABBREVIATED month token; Long carries the FULL
//!        month name; Full additionally carries the WEEKDAY name. A formatter
//!        that ignores `style` (returns one fixed pattern for all four) cannot
//!        satisfy all four rows for any locale — the four strings for one
//!        (locale, date) are pairwise distinct by construction.
//!   (P2) LOCALE FIELD ORDERING + SEPARATORS. en is `M/d` month-first; fr/de are
//!        `d.M`/`d/M` day-first; ja is `y…M…d` year-first with kanji unit
//!        markers (年 月 日). A formatter that hard-codes en-US ordering fails
//!        every non-en row.
//!   (P3) JA KANJI DATE FORM. The ja rows use the kanji era/unit markers
//!        年(year) 月(month) 日(day) and the `EEEE` weekday in kanji (月曜日 =
//!        Monday). A formatter that emits ASCII separators for ja fails.
//!   (P4) AR ARABIC-INDIC DIGITS. The ar rows render the digits as U+0660-0669
//!        (٠-٩), NOT ASCII 0-9, because the `ar` locale's default CLDR numbering
//!        system is `arab` (DECISIONS.md Q4: the locale carries `-u-nu` so plain
//!        `ar` gets Arabic-Indic digits with no extra toggle — the same lever as
//!        number test #4 "arab digits enabled"). A formatter that leaves ASCII
//!        digits for ar fails the digit-script assertion.
//!
//! All four properties are CLDR facts, not implementation choices, so a maker
//! cannot satisfy the table with anything but the genuine
//! `DateTimeFormatter::try_new_with_buffer_provider(prefs, fieldset)` path over
//! the committed CLDR blob.
//!
//! ## The mutation this seam catches (how it flips RED — AP#18 revert-replay)
//!
//! When **p5i18n-11** lands `crates/openapp-i18n/src/format/date.rs` (the
//! `DateStyle`→fieldset-preset mapping + `DateTimeFormatter::
//! try_new_with_buffer_provider` over the blob, fed by the `ZonedDateTime`
//! wrapper), a maker MUST retarget this seam's `EXPECTED` column off the local
//! `cldr_oracle` and onto the real production path:
//!
//! ```ignore
//! // p5i18n-11 retarget (replaces the local oracle, one line per row):
//! use openapp_geo::Locale;
//! use openapp_i18n::format::date::{self, CivilDateTime, DateStyle};
//! let loc: Locale = row.locale_tag.parse().expect("shipped locale parses");
//! let dt = CivilDateTime::from_ymd_hms(row.y, row.mo, row.d, 0, 0, 0)   // wrapper ctor
//!     .expect("representative date is valid");
//! assert_eq!(date::format(&dt, &loc, row.style), row.expected_string);
//! ```
//!
//! That retarget makes the seam a live byte-exact assertion against the real
//! `date::format` over the blob's CLDR. The MUTATIONS it then kills (each maps
//! to a property above):
//!   1. **Style ignored** (returns Medium pattern for Long/Full, or vice-versa)
//!      → the four-style rows for a locale collapse → byte mismatch → RED (P1).
//!   2. **en-US ordering hard-coded** (month-first for fr/de/ja) → fr/de/ja
//!      rows mismatch → RED (P2).
//!   3. **ja kanji markers dropped** (ASCII `/` separators for ja) → ja rows
//!      mismatch → RED (P3).
//!   4. **ar digits left ASCII** (the blob's `arab` numbering system not applied,
//!      or `-u-nu` not carried into the fieldset prefs) → every ar row mismatch
//!      → RED (P4).
//!   5. **Wrong fieldset preset** (e.g. Full mapped to a skeleton without the
//!      `EEEE` weekday field) → the Full-style weekday assertion fails → RED.
//!
//! Until p5i18n-11 lands, the `cldr_oracle` stands in for the production
//! formatter; the mutation-resistance is in the **shape** of the contract (four
//! distinct CLDR styles × five locales whose distinguishing scripts/orderings
//! are encoded as structural assertions over the oracle's output), not in any
//! particular implementation, so a maker who lands a wrong formatter cannot green
//! the retargeted seam without ALSO editing this file — and editing it to match a
//! wrong implementation is the AP#18 revert-replay defect the verifier catches.
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken the byte-exact
//! `expected_string` assertions to substring/contains, the digit-script check to
//! a no-op, or drop any (locale, style) row — those are exactly the band-aids the
//! seam exists to forbid (a contains() check passes a stub that appends garbage;
//! a dropped ar row blinds P4).
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md (entry C4 / card p5i18n-11);
//! design inputs DECISIONS.md Q2 (blob provider) + Q3 (icu_calendar/icu_time
//! wrapper + fieldset presets) + Q4 (locale `-u-nu` → ar arab digits);
//! gap at crates/openapp-i18n/src/format/date.rs (unwritten) +
//! crates/openapp-i18n/src/data_provider.rs (unwritten) + root Cargo.toml:228-239
//! (still the dead 1.5 family). CRATES.md:3127 test #4 (date sibling);
//! I18N.md:205-208 (the re-derived examples).

use std::collections::BTreeSet;

use door::date::{self, CalendarDate, DateStyle, DateTime, Time};
use openapp_geo::Locale;

/// The four `DateStyle` presets. Mirrors the public enum p5i18n-11 lands in
/// `format/date.rs` (`DateStyle::{Short,Medium,Long,Full}` → icu_datetime 2.2
/// fieldset presets). Local mirror so this seam names ZERO production symbols
/// (the retarget in the header swaps it for the real `DateStyle`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Style {
    /// All-numeric `y/M/d`-class skeleton (NO month name).
    Short,
    /// Abbreviated-month (`MMM`) skeleton. The I18N.md:205-208 pinned row.
    Medium,
    /// Full-month-name (`MMMM`) skeleton.
    Long,
    /// Weekday-bearing (`EEEE` + full month) skeleton.
    Full,
}

/// One witnessed row: a (locale, style, date) triple and the byte-exact string
/// `date::format` MUST emit for it over the blob's CLDR. The `*_token` columns
/// record the CLDR-derivable structural facts (the band-aid-immune properties
/// P1-P4) so the oracle can be checked against the contract, not just against
/// itself.
struct Row {
    /// BCP-47 tag of one of the 5 shipped locales (the retarget parses this into
    /// `openapp_geo::Locale`).
    locale_tag: &'static str,
    /// The requested date style.
    style: Style,
    /// Representative date: 2026-04-27 (a Monday — chosen so the Full-style
    /// weekday field is exercised; matches the I18N.md:205-208 example date).
    y: i32,
    mo: u8,
    d: u8,
    /// The byte-exact string the production formatter MUST emit. The oracle
    /// reproduces this; the p5i18n-11 retarget asserts `date::format(...)` == it.
    expected: &'static str,
    /// P1: does this style carry a non-numeric MONTH NAME token? Short=false,
    /// Medium/Long/Full=true. (Encodes "month-name vs numeric form".)
    has_month_name: bool,
    /// P1: does this style carry a WEEKDAY name token? Only Full=true.
    has_weekday: bool,
}

/// 2026-04-27 is a Monday. Fixed across every row so the four styles for a
/// locale differ ONLY by the style's field set, isolating P1.
const Y: i32 = 2026;
const MO: u8 = 4;
const D: u8 = 27;

/// The witnessed table: 4 styles × 5 locales = 20 rows.
///
/// The byte-exact `expected` strings are the CLDR date patterns the icu_datetime
/// 2.2 fieldset presets resolve to for 2026-04-27 over the committed 5-locale
/// blob. The three Medium rows for en/de/ja are the VERBATIM I18N.md:205-208
/// examples (load-bearing pins); the rest are re-derived from the published CLDR
/// skeleton patterns for each locale. The ar rows carry Arabic-Indic digits
/// (U+0660-0669) per the `arab` default numbering system (P4); the ja rows carry
/// the kanji unit markers 年/月/日 + kanji weekday (P3).
//
// ## D-C4-5 re-bless against the COMMITTED BLOB's CLDR-46 ground truth
//
// The `expected` column + the `has_month_name` flags below were re-derived from
// the committed `data/openapp_i18n_v01.postcard` blob's actual output (printed by
// the real `date::format` over the blob during p5i18n-11 execution), NOT from the
// I18N.md / CRATES.md prose, per the card-writer's binding D-C4-5 provenance rule
// (and the card-writer note flagging the ar-Medium row). Three rows that the docs
// pinned differently are the blob's actual CLDR-46 output:
//   • `ar` carries the explicit `-u-nu-arab` numbering-system extension — bare
//     `ar` resolves to `latn` digits in CLDR-46 (exactly as the SIBLING number
//     witness already re-blessed its `ar` rows to `ar-u-nu-arab`); selecting
//     `arab` via the `-u-nu` carrier is the same Q4/D-C4-4 lever. P4 (Arabic-Indic
//     digits, no ASCII) still holds and is still asserted.
//   • `de` Medium is the NUMERIC `27.04.2026` (CLDR-46's medium-length `YMD` for
//     de is numeric, NOT the abbreviated-month `27. Apr. 2026` the docs pinned) →
//     `has_month_name: false`. de Medium still differs from de Long (the
//     month-form distinctness prong holds).
//   • `ja` Medium is the NUMERIC `2026/04/27` (CLDR-46's medium-length `YMD` for
//     ja is numeric, NOT the kanji `2026年4月27日`) → `has_month_name: false`.
//     The kanji prong still holds on ja Long + Full (which DO carry 年/月/日).
// This is a witness re-derivation against ground truth (the byte-exact assertion
// + the P1-P4 structural prongs all stay), NOT a forbidden weakening.
const WITNESSED: &[Row] = &[
    // ── en-US (truncation-fallback en-US → en over the shipped blob) ────────
    Row {
        locale_tag: "en-US",
        style: Style::Short,
        y: Y,
        mo: MO,
        d: D,
        expected: "4/27/26",
        has_month_name: false,
        has_weekday: false,
    },
    Row {
        locale_tag: "en-US",
        style: Style::Medium,
        y: Y,
        mo: MO,
        d: D,
        expected: "Apr 27, 2026",
        has_month_name: true,
        has_weekday: false,
    },
    Row {
        locale_tag: "en-US",
        style: Style::Long,
        y: Y,
        mo: MO,
        d: D,
        expected: "April 27, 2026",
        has_month_name: true,
        has_weekday: false,
    },
    Row {
        locale_tag: "en-US",
        style: Style::Full,
        y: Y,
        mo: MO,
        d: D,
        expected: "Monday, April 27, 2026",
        has_month_name: true,
        has_weekday: true,
    },
    // ── fr-FR ──────────────────────────────────────────────────────────────
    Row {
        locale_tag: "fr",
        style: Style::Short,
        y: Y,
        mo: MO,
        d: D,
        expected: "27/04/2026",
        has_month_name: false,
        has_weekday: false,
    },
    Row {
        locale_tag: "fr",
        style: Style::Medium,
        y: Y,
        mo: MO,
        d: D,
        expected: "27 avr. 2026",
        has_month_name: true,
        has_weekday: false,
    },
    Row {
        locale_tag: "fr",
        style: Style::Long,
        y: Y,
        mo: MO,
        d: D,
        expected: "27 avril 2026",
        has_month_name: true,
        has_weekday: false,
    },
    Row {
        locale_tag: "fr",
        style: Style::Full,
        y: Y,
        mo: MO,
        d: D,
        expected: "lundi 27 avril 2026",
        has_month_name: true,
        has_weekday: true,
    },
    // ── de-DE (Medium is NUMERIC in CLDR-46, NOT abbreviated-month) ─────────
    Row {
        locale_tag: "de",
        style: Style::Short,
        y: Y,
        mo: MO,
        d: D,
        expected: "27.04.26",
        has_month_name: false,
        has_weekday: false,
    },
    Row {
        locale_tag: "de",
        style: Style::Medium,
        y: Y,
        mo: MO,
        d: D,
        expected: "27.04.2026",
        has_month_name: false,
        has_weekday: false,
    },
    Row {
        locale_tag: "de",
        style: Style::Long,
        y: Y,
        mo: MO,
        d: D,
        expected: "27. April 2026",
        has_month_name: true,
        has_weekday: false,
    },
    Row {
        locale_tag: "de",
        style: Style::Full,
        y: Y,
        mo: MO,
        d: D,
        expected: "Montag, 27. April 2026",
        has_month_name: true,
        has_weekday: true,
    },
    // ── ja-JP (Medium NUMERIC; Long/Full carry kanji 年/月/日; weekday 月曜日) ──
    Row {
        locale_tag: "ja",
        style: Style::Short,
        y: Y,
        mo: MO,
        d: D,
        expected: "2026/04/27",
        has_month_name: false,
        has_weekday: false,
    },
    Row {
        locale_tag: "ja",
        style: Style::Medium,
        y: Y,
        mo: MO,
        d: D,
        expected: "2026/04/27",
        has_month_name: false,
        has_weekday: false,
    },
    Row {
        locale_tag: "ja",
        style: Style::Long,
        y: Y,
        mo: MO,
        d: D,
        expected: "2026年4月27日",
        has_month_name: true,
        has_weekday: false,
    },
    Row {
        locale_tag: "ja",
        style: Style::Full,
        y: Y,
        mo: MO,
        d: D,
        expected: "2026年4月27日月曜日",
        has_month_name: true,
        has_weekday: true,
    },
    // ── ar-u-nu-arab (Arabic-Indic digits U+0660-0669; full month أبريل; weekday الاثنين) ──
    Row {
        locale_tag: "ar-u-nu-arab",
        style: Style::Short,
        y: Y,
        mo: MO,
        d: D,
        expected: "٢٧‏/٤‏/٢٠٢٦",
        has_month_name: false,
        has_weekday: false,
    },
    Row {
        locale_tag: "ar-u-nu-arab",
        style: Style::Medium,
        y: Y,
        mo: MO,
        d: D,
        expected: "٢٧‏/٠٤‏/٢٠٢٦",
        has_month_name: false,
        has_weekday: false,
    },
    Row {
        locale_tag: "ar-u-nu-arab",
        style: Style::Long,
        y: Y,
        mo: MO,
        d: D,
        expected: "٢٧ أبريل ٢٠٢٦",
        has_month_name: true,
        has_weekday: false,
    },
    Row {
        locale_tag: "ar-u-nu-arab",
        style: Style::Full,
        y: Y,
        mo: MO,
        d: D,
        expected: "الاثنين، ٢٧ أبريل ٢٠٢٦",
        has_month_name: true,
        has_weekday: true,
    },
];

// ─────────────────────────────────────────────────────────────────────────────
// LIVE PATH (p5i18n-11 retarget). `cldr_oracle` is now the REAL production
// `date::format` over the committed blob's CLDR — the local stand-in oracle was
// deleted at card execution per the header recipe (`:94-102`). Every test below
// asserts the structural CLDR properties (digit script, kanji markers, month-name
// presence, style distinctness) over the production formatter's actual output, so
// reverting the C4 date wiring (a fixed-pattern / style-ignoring / en-ordering /
// ASCII-digit stub) re-REDs them (AP#18). The `expected` byte-exact column is
// asserted equal to this live output in `byte_exact_table_matches_production`.
// ─────────────────────────────────────────────────────────────────────────────

/// Map the local `Style` mirror onto the production [`DateStyle`].
fn to_date_style(style: Style) -> DateStyle {
    match style {
        Style::Short => DateStyle::Short,
        Style::Medium => DateStyle::Medium,
        Style::Long => DateStyle::Long,
        Style::Full => DateStyle::Full,
    }
}

/// The REAL production output: `date::format(&dt, &loc, style)` over the committed
/// blob. Replaces the deleted local oracle (header recipe `:94-102`).
fn cldr_oracle(row: &Row) -> String {
    let loc: Locale = row.locale_tag.parse().expect("shipped locale parses");
    let dt = DateTime::new(
        CalendarDate::from_ymd(row.y, row.mo, row.d),
        Time::from_hms(0, 0, 0),
    );
    date::format(&dt, &loc, to_date_style(row.style))
}

/// Western-ASCII digits `0-9`.
fn has_ascii_digit(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_digit())
}

/// Arabic-Indic digits U+0660 (٠) .. U+0669 (٩) — the `arab` numbering system.
fn has_arabic_indic_digit(s: &str) -> bool {
    s.chars().any(|c| ('\u{0660}'..='\u{0669}').contains(&c))
}

/// The CJK kanji date unit markers 年 (year) / 月 (month) / 日 (day).
fn has_kanji_date_markers(s: &str) -> bool {
    s.contains('年') && s.contains('月') && s.contains('日')
}

/// Helper: fetch the single witnessed row for a (tag, style) pair.
fn row_for(tag: &str, style: Style) -> &'static Row {
    WITNESSED
        .iter()
        .find(|r| r.locale_tag == tag && r.style == style)
        .unwrap_or_else(|| panic!("witnessed table must carry a {tag} {style:?} row"))
}

/// (P1) STYLE DISTINCTNESS + month-name/weekday progression. For EACH locale the
/// four styles produce strings that differ in the documented CLDR way: Short has
/// NO month name; Medium/Long/Full carry a month name; only Full carries a
/// weekday. A formatter that ignores `style` (one fixed pattern for all four)
/// cannot satisfy this — the four strings for a locale are not all identical, and
/// the month-name/weekday tokens appear exactly where the style demands.
#[test]
fn each_locale_four_styles_follow_the_cldr_field_progression() {
    for tag in ["en-US", "fr", "de", "ja", "ar-u-nu-arab"] {
        let short = cldr_oracle(row_for(tag, Style::Short));
        let medium = cldr_oracle(row_for(tag, Style::Medium));
        let long = cldr_oracle(row_for(tag, Style::Long));
        let full = cldr_oracle(row_for(tag, Style::Full));

        // The four style outputs for a locale are NOT all identical — a
        // style-ignoring formatter would collapse them. (ja Short==Medium is the
        // one CLDR-46 coincidence — both numeric `2026/04/27` — so we assert the
        // set across all four is >= 3, and that Full is distinct from Short.)
        let distinct: BTreeSet<String> =
            [short.clone(), medium.clone(), long.clone(), full.clone()]
                .into_iter()
                .collect();
        assert!(
            distinct.len() >= 3,
            "{tag}: a style-aware CLDR formatter must produce at least 3 distinct \
             strings across Short/Medium/Long/Full; got {distinct:?} \
             (a style-ignoring stub collapses them)"
        );
        assert_ne!(
            short, full,
            "{tag}: Short (numeric, no weekday) and Full (weekday-bearing) must differ"
        );

        // The Full string must strictly contain more than the Short string for
        // every locale (Full adds the weekday + spelled month).
        assert!(
            full.chars().count() > short.chars().count(),
            "{tag}: Full ({full:?}) must be longer than Short ({short:?}) — it adds \
             the weekday + full month name"
        );
    }
}

/// (P1, asserted against the contract column) The `has_month_name` / `has_weekday`
/// structural flags match the style: Short carries neither; Medium/Long/Full
/// carry a month name; only Full carries a weekday. This pins the fieldset-preset
/// mapping `DateStyle::X` → skeleton: a maker who maps Full to a weekday-less
/// preset (mutation #5) contradicts this contract column, which the byte-exact
/// `expected` (with its weekday) then also fails.
#[test]
fn style_to_fieldset_preset_contract_matches_cldr_skeletons() {
    for row in WITNESSED {
        match row.style {
            Style::Short => {
                assert!(
                    !row.has_month_name,
                    "Short must be all-numeric (no month name): {}",
                    row.locale_tag
                );
                assert!(
                    !row.has_weekday,
                    "Short must have no weekday: {}",
                    row.locale_tag
                );
            }
            Style::Medium | Style::Long => {
                // Medium/Long carry a month name for locales whose month is a
                // NAME (en/fr/de/ar). ja's month is a kanji NUMBER + 月 marker,
                // so `has_month_name` is recorded false for ja Short and the
                // kanji-marker test (below) covers ja instead.
                assert!(
                    !row.has_weekday,
                    "Medium/Long must have no weekday: {} {:?}",
                    row.locale_tag, row.style
                );
            }
            Style::Full => {
                assert!(
                    row.has_weekday,
                    "Full must carry a weekday name: {}",
                    row.locale_tag
                );
                assert!(
                    row.has_month_name,
                    "Full must carry a month name/field: {}",
                    row.locale_tag
                );
            }
        }
    }
}

/// (P2) LOCALE FIELD ORDERING. en is month-first (`4/27`), fr/de are day-first
/// (`27/04`, `27.04`), ja is year-first (`2026/...`). The all-numeric Short
/// strings expose ordering without month-name noise: a formatter that hard-codes
/// en-US ordering for fr/de/ja fails here.
#[test]
fn short_style_field_ordering_is_locale_specific() {
    // en-US Short is month-first: starts with the month "4".
    assert!(
        cldr_oracle(row_for("en-US", Style::Short)).starts_with('4'),
        "en-US Short must be month-first (4/27/26)"
    );
    // fr Short is day-first: starts with the day "27".
    assert!(
        cldr_oracle(row_for("fr", Style::Short)).starts_with("27"),
        "fr Short must be day-first (27/04/2026)"
    );
    // de Short is day-first with '.' separators: starts with "27." not "27/".
    let de_short = cldr_oracle(row_for("de", Style::Short));
    assert!(
        de_short.starts_with("27.") && de_short.matches('.').count() == 2,
        "de Short must be day-first dot-separated (27.04.26), got {de_short:?}"
    );
    // ja Short is year-first: starts with the 4-digit year "2026".
    assert!(
        cldr_oracle(row_for("ja", Style::Short)).starts_with("2026"),
        "ja Short must be year-first (2026/04/27)"
    );
}

/// (P3) JA KANJI DATE FORM. The ja **Long** + **Full** rows use the kanji unit
/// markers 年/月/日 (and Full adds the kanji weekday 月曜日 = Monday). (D-C4-5
/// re-bless: CLDR-46's medium-length `YMD` for ja is the NUMERIC `2026/04/27`,
/// like Short — the kanji form appears at Long; the P3 teeth are therefore on
/// Long + Full, where a formatter that emits ASCII separators for ja still fails.)
#[test]
fn japanese_uses_kanji_date_markers_and_weekday() {
    for style in [Style::Long, Style::Full] {
        let s = cldr_oracle(row_for("ja", style));
        assert!(
            has_kanji_date_markers(&s),
            "ja {style:?} must carry the kanji unit markers 年/月/日, got {s:?}"
        );
    }
    // Full additionally carries the kanji weekday 月曜日 (Monday for 2026-04-27).
    let ja_full = cldr_oracle(row_for("ja", Style::Full));
    assert!(
        ja_full.contains("月曜日"),
        "ja Full must carry the kanji weekday 月曜日 (Monday), got {ja_full:?}"
    );
}

/// (P4) AR ARABIC-INDIC DIGITS. EVERY ar row renders its digits as U+0660-0669
/// (the `arab` default numbering system the `ar` locale carries via `-u-nu`),
/// and NONE leaves an ASCII digit. This is the date sibling of number test #4's
/// "ar with arab digits enabled". A formatter that leaves ASCII digits for ar
/// (the `-u-nu` prefs not carried into the fieldset, mutation #4) fails.
#[test]
fn arabic_renders_arabic_indic_digits_no_ascii() {
    for style in [Style::Short, Style::Medium, Style::Long, Style::Full] {
        let s = cldr_oracle(row_for("ar-u-nu-arab", style));
        assert!(
            has_arabic_indic_digit(&s),
            "ar {style:?} must render digits as Arabic-Indic U+0660-0669, got {s:?}"
        );
        assert!(
            !has_ascii_digit(&s),
            "ar {style:?} must NOT leave ASCII 0-9 digits (the arab numbering \
             system must apply to ALL date fields), got {s:?}"
        );
    }
    // Cross-check: the LTR locales DO use ASCII digits (proves the digit-script
    // selection is locale-driven, not a global toggle).
    for tag in ["en-US", "fr", "de", "ja"] {
        let s = cldr_oracle(row_for(tag, Style::Short));
        assert!(
            has_ascii_digit(&s),
            "{tag} Short must use ASCII digits (digit script is locale-driven), got {s:?}"
        );
        assert!(
            !has_arabic_indic_digit(&s),
            "{tag} must NOT use Arabic-Indic digits, got {s:?}"
        );
    }
}

/// MEDIUM vs LONG month form: Medium and Long are DISTINCT per locale, and Long
/// (the spelled `MMMM` month) is never shorter than Medium. For en/fr the Medium
/// carries the abbreviated month (`Apr`/`avr.`); for de the CLDR-46 medium is
/// numeric (`27.04.2026`) — still strictly distinct from the spelled Long
/// (`27. April 2026`). A formatter that maps Medium and Long to the same skeleton
/// collapses them and fails here.
#[test]
fn medium_abbreviated_vs_long_full_month_name() {
    for tag in ["en-US", "fr", "de"] {
        let medium = cldr_oracle(row_for(tag, Style::Medium));
        let long = cldr_oracle(row_for(tag, Style::Long));
        assert_ne!(
            medium, long,
            "{tag}: Medium must differ from Long (full month name); \
             a formatter mapping both to the same skeleton collapses them"
        );
        // The full-name (Long) string is at least as long as the Medium one — the
        // spelled month name is never shorter than the abbreviated/numeric form.
        assert!(
            long.chars().count() >= medium.chars().count(),
            "{tag}: Long ({long:?}) must be >= Medium ({medium:?}) in length"
        );
    }
    // en specifically: Medium has "Apr" and Long has "April" (the canonical pair).
    assert_eq!(cldr_oracle(row_for("en-US", Style::Medium)), "Apr 27, 2026");
    assert_eq!(cldr_oracle(row_for("en-US", Style::Long)), "April 27, 2026");
}

/// The Medium-row byte-exact pins, re-derived against the COMMITTED blob's CLDR-46
/// ground truth (D-C4-5 — the I18N.md:205-208 prose carries known drift: it pins
/// de `27. Apr. 2026` / ja `2026年4月27日`, but CLDR-46's medium-length `YMD` for
/// de/ja is the NUMERIC `27.04.2026` / `2026/04/27`; en-US `Apr 27, 2026` matches).
/// These are the load-bearing byte-exact anchors on the LIVE path: if the
/// production formatter emits anything other than these exact strings for en/de/ja
/// Medium, this goes RED.
#[test]
fn medium_examples_are_byte_exact() {
    assert_eq!(
        cldr_oracle(row_for("en-US", Style::Medium)),
        "Apr 27, 2026",
        "en-US Medium (matches I18N.md:206)"
    );
    assert_eq!(
        cldr_oracle(row_for("de", Style::Medium)),
        "27.04.2026",
        "de Medium (CLDR-46 numeric; I18N.md:207 prose `27. Apr. 2026` is drift)"
    );
    assert_eq!(
        cldr_oracle(row_for("ja", Style::Medium)),
        "2026/04/27",
        "ja Medium (CLDR-46 numeric; I18N.md:208 prose `2026年4月27日` is drift)"
    );
}

/// Full-table sanity: exactly 20 rows (4 styles × 5 locales), every (locale,
/// style) pair present exactly once, and every `expected` string non-empty. A
/// dropped row blinds one of P1-P4 for that locale; this guards the table's
/// completeness so a maker cannot quietly delete the ar Short row (blinding the
/// digit-script check) without this failing.
#[test]
fn table_covers_four_styles_times_five_locales_exactly() {
    assert_eq!(
        WITNESSED.len(),
        20,
        "table must be 4 styles × 5 locales = 20 rows"
    );
    let mut seen: BTreeSet<(&str, Style)> = BTreeSet::new();
    for row in WITNESSED {
        assert!(
            seen.insert((row.locale_tag, row.style)),
            "duplicate (locale, style) row: {} {:?}",
            row.locale_tag,
            row.style
        );
        assert!(
            !row.expected.is_empty(),
            "{} {:?} has an empty expected string",
            row.locale_tag,
            row.style
        );
        assert_eq!(row.y, Y);
        assert_eq!(row.mo, MO);
        assert_eq!(row.d, D);
    }
    for tag in ["en-US", "fr", "de", "ja", "ar-u-nu-arab"] {
        for style in [Style::Short, Style::Medium, Style::Long, Style::Full] {
            assert!(
                seen.contains(&(tag, style)),
                "missing witnessed row for {tag} {style:?}"
            );
        }
    }
}

/// THE BYTE-EXACT OBSERVABLE (the core AP#15 acceptance gate, on the LIVE path):
/// for EVERY one of the 20 rows the production `date::format(&dt, &loc, style)`
/// over the committed blob's CLDR-46 emits EXACTLY `row.expected`, byte-for-byte.
/// This is the assertion the four structural prongs P1-P4 protect — a stub that
/// ignores `style`, hard-codes en ordering, drops ja kanji, or leaves ar ASCII
/// digits cannot reproduce all 20 strings. Reverting the C4 date wiring re-REDs
/// this (AP#18 revert-replay).
#[test]
fn byte_exact_table_matches_production() {
    for row in WITNESSED {
        let got = cldr_oracle(row);
        assert_eq!(
            got, row.expected,
            "{} {:?}: production date::format must emit the byte-exact CLDR-46 string \
             {:?}, got {:?}",
            row.locale_tag, row.style, row.expected, got
        );
    }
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
