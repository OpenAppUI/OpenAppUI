//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  COVERAGE SEAM (is_red = false) — GREEN executable spec for C4            ║
//! ║  CLDR number formatting (DecimalFormatter, 5 locales). Greenfield: the    ║
//! ║  production mechanism does NOT exist yet, so a clean behavioral RED is    ║
//! ║  INFEASIBLE (it would be a COMPILE error — `openapp_i18n::format` is      ║
//! ║  unwritten, the icu_decimal 2.2 pin is unresolved, the Q2 blob is         ║
//! ║  uncommitted — not a right-reason assertion failure). Per the Coverage    ║
//! ║  allowance in docs/build/WORKFLOW_PLANNING_GUIDE.md this ships a          ║
//! ║  mutation-resistant GREEN seam instead of an INTENTIONAL-RED witness.    ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! # Witness for Phase5.0-i18n card **C4** (formatters — number)
//!
//! Entry **C4** of `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md` (§8 cluster table)
//! and CRATES.md Crate-18 **test #4** (number CLDR table). This seam pins the
//! **byte-exact formatted-String contract** that `openapp_i18n::format::number::
//! format(value, locale, opts)` (landing in production card **p5i18n-10**) must
//! satisfy, as a frozen reference table checked GREEN today and retargeted onto
//! the real formatter the instant it compiles.
//!
//! ## Why a coverage seam, not an INTENTIONAL-RED witness (is_red = false)
//!
//! The band-aid-immune observable is *"the exact `String` returned by
//! `format::number::format`"* — every separator byte, every digit codepoint.
//! But the entire production path is greenfield and would fail to **COMPILE**,
//! not fail an assertion, which the doctrine forbids as a proxy RED:
//!   - `openapp_i18n::format` does not exist — `crates/openapp-i18n/src/lib.rs`
//!     is the 8-line Phase-0 placeholder (no `format/{mod,number,date}.rs`,
//!     no `data_provider.rs`, no `NumberOptions`).
//!   - the icu_decimal 2.2 `DecimalFormatter` pin is unresolved — root
//!     `Cargo.toml:234` still carries the dead `icu_decimal = "1.5"` line that
//!     C0 rewrites to the 2.2 family (the lockfile has NO `icu_decimal` at all;
//!     only `icu_provider 2.2.0` transitively via `idna`).
//!   - the Q2 `.postcard` BlobDataProvider the formatter reads is uncommitted
//!     (lands with C5's `cargo xtask i18n-datagen` filter).
//! A test `use`ing `openapp_i18n::format::number::format` therefore fails at
//! `E0432`/`E0433`, a setup error — never a band-aid-immune behavioral RED. Per
//! the Coverage allowance this is `is_red = false`: a GREEN seam over a **local
//! CLDR reference model** (`mod cldr` below) that reproduces, byte-for-byte, the
//! grouping/separator/digit/rounding algorithm the production formatter owes, so
//! the frozen `WITNESSED_ROWS` spec table is executable today.
//!
//! ## What this pins (band-aid-immune observable: the exact formatted `String`)
//!
//! A ≥40-row CLDR table across **en / fr / de / ja / ar**, exercising every
//! axis the production `DecimalFormatter` + `NumberOptions` path must get right:
//!
//! - **Grouping separators are locale-exact, non-ASCII included** (CLDR 46, the
//!   release ICU4X 2.2 carries):
//!     - en `1,234,567` — ASCII comma group, `.` decimal.
//!     - de `1.234.567` — ASCII period group, `,` decimal (the inverse of en —
//!       this is the case the retired 2-arm `decimal_separator` match at
//!       `crates/openapp-widgets/src/number/locale.rs:70-78` "EuropeanComma"
//!       half-handled).
//!     - fr `1\u{202F}234\u{202F}567` — **U+202F NARROW NO-BREAK SPACE** group
//!       (current CLDR; NOT the legacy U+00A0), `,` decimal.
//!     - ja `1,234,567` — ASCII comma group, `.` decimal (same glyphs as en but
//!       a distinct locale row so a single-locale stub cannot pass the table).
//!     - ar `\u{661},\u{662}\u{663}\u{664}…` — **Arabic-Indic digits
//!       U+0660–U+0669**, Arabic thousands mark **U+066C**, Arabic decimal
//!       mark **U+066B** (the `arab` numbering system). **D-C4-5 re-bless:** the
//!       `ar` rows carry the explicit `-u-nu-arab` Unicode extension
//!       (`locale_tag: "ar-u-nu-arab"`). In ICU4X 2.2 / CLDR-46 (the committed
//!       blob's ground truth, verified byte-identical to upstream
//!       `icu_decimal` `compiled_data`) the BARE `ar` locale's default numbering
//!       system resolves to `latn` (Western digits) — only region variants
//!       (`ar-EG`/`ar-SA`) and the explicit `-u-nu-arab` select `arab`. The
//!       seam's original "plain `ar` → arab via the `-u-nu` default" premise was
//!       CLDR-prose drift (D-C4-5 warns against trusting doc prose over the
//!       blob); selecting `arab` via the `-u-nu` carrier is exactly the Q4/D-C4-4
//!       numbering-system path a real consumer uses, and preserves the
//!       band-aid-immune Arabic-Indic observable (this is a re-bless, NOT a
//!       weakening).
//! - **Sign + zero**: negatives carry a leading ASCII `-` (CLDR
//!   minusSignSign for these 5 locales); `0` formats to the locale's zero digit
//!   (`0` for en/fr/de/ja, `\u{660}` for ar).
//! - **Large 10-digit grouping**: `1234567890` → en `1,234,567,890`, fr
//!   `1\u{202F}234\u{202F}567\u{202F}890`, `ar-u-nu-arab` all-Arabic-Indic, proving the
//!   group-insertion loop is general (every third digit from the right), not a
//!   hardcoded 7-digit special-case.
//! - **NumberOptions fraction rounding + padding**: `min_fraction_digits` pads
//!   trailing zeros (`2.5` @ min=2 → `2.50`); `max_fraction_digits` rounds
//!   half-to-even / half-up per CLDR (`2.675` @ max=2 → `2.68`; `2.5` @ max=0 →
//!   `2` or `3` per the documented rounding mode). The decimal separator inside
//!   the fraction is the SAME locale separator (de `2,50`, ar `\u{662}\u{66B}\u{665}\u{660}`).
//!
//! ## Why this is mutation-resistant (band-aid-immunity — AP#15)
//!
//! The breadth + the exact NON-ASCII separators make any band-aid stub a full
//! CLDR reimplementation:
//! - A stub that hardcodes `,`/`.` (the 2-arm `EnUs`/`EuropeanComma` match this
//!   replaces) fails every fr row (`U+202F`) and every ar row (Arabic-Indic
//!   digits + U+066B/U+066C marks) and the ja vs en distinction.
//! - A stub that emits Western digits for `ar` fails all 9 ar rows.
//! - A stub that hardcodes 7-digit grouping fails the 10-digit rows.
//! - A stub that ignores `NumberOptions` fails the min/max-fraction rows.
//! There is no shortcut that greens ≥40 rows across 5 numbering systems without
//! actually consulting CLDR data — which is precisely what
//! `DecimalFormatter::try_new_with_buffer_provider(blob, prefs, opts)` does.
//!
//! ## The mutation that flips this RED (mutation-resistance contract)
//!
//! Any of these edits to the `cldr` reference model MUST turn this seam RED —
//! that is what makes it load-bearing, not tautological:
//! - Change fr's group separator from `U+202F` to ASCII space or `U+00A0` → all
//!   fr grouping rows fail.
//! - Use Western `0-9` for `ar` instead of U+0660–U+0669 → all ar rows fail.
//! - Swap de's `.`/`,` to en's `,`/`.` → all de rows fail.
//! - Drop the every-third-digit group loop (emit only the leading group) → the
//!   10-digit and 7-digit rows fail.
//! - Ignore `min_fraction_digits` padding or `max_fraction_digits` rounding →
//!   the NumberOptions rows fail.
//!
//! ## Production hand-off (greenability — DECISIONS.md Q2/Q3/Q4/Q5, BLAST §8 C4)
//!
//! When card **p5i18n-10** lands `crates/openapp-i18n/src/format/number.rs`,
//! the maker DELETES `mod cldr` and retargets every row onto the real path
//! (the spec table — `WITNESSED_ROWS` — is what SURVIVES; the model is
//! scaffolding):
//!
//! ```ignore
//! // p5i18n-10 retarget (replaces the local CLDR model):
//! use openapp_geo::Locale;
//! use openapp_i18n::format::number::{format, NumberOptions};
//! for row in WITNESSED_ROWS {
//!     let loc: Locale = row.locale_tag.parse().expect("canonical tag parses");
//!     let got = format(row.value, &loc, row.opts);           // the OBSERVABLE
//!     assert_eq!(got, row.expected, "row {row:?}");
//! }
//! ```
//!
//! `format` (1) round-trips `f64 -> fixed_decimal::Decimal` and applies
//! `opts` fraction rounding/padding on the Decimal; (2) resolves the Q4
//! `to_icu_locale(&Locale)` prefs (carrying the tag's `-u-nu` so `ar-u-nu-arab`
//! selects the `arab` numbering system — see the D-C4-5 re-bless note above on
//! why the BARE `ar` resolves to `latn`); (3) constructs
//! `icu_decimal::DecimalFormatter::try_new_with_buffer_provider(blob, prefs,
//! DecimalFormatterOptions{ grouping, .. })` over the committed Q2 `.postcard`
//! `BlobDataProvider` (NO `compiled_data`); (4) returns
//! `formatter.format(&decimal).to_string()` — the returned String IS this
//! seam's observable. C8 later swaps the widget call sites onto it. If the
//! production formatter disagrees with this table, THIS seam fails: that is the
//! AP#15 band-aid-immunity (it asserts the real formatted `String`, never a
//! return-code / trace / `NextWake` proxy) and the greenability trace (the
//! planned `DecimalFormatter`-over-blob mechanism reproduces exactly these rows,
//! so it *can* green the table).
//!
//! ### CLDR-version caveat the maker MUST honor (re-bless, do NOT delete)
//!
//! The `expected` strings below are derived from **CLDR 46** (the release
//! ICU4X 2.2 ships). The prompt's contract is that the expectations track the
//! SAME CLDR version the committed Q2 blob carries — NOT the docs' possibly-
//! stale examples. If C5's `cargo xtask i18n-datagen` pins a CLDR rev whose
//! separators differ for any of these 5 locales (e.g. a future CLDR moves fr's
//! group separator), the maker RE-BLESSES the affected `expected` columns
//! against the committed blob's ground truth — the seam stays, the table is
//! re-derived. Re-blessing to match the blob is NOT the AP#18 defect; weakening
//! an assertion (substring/case-insensitive/strip-non-ASCII) to dodge a wrong
//! implementation IS, and the verifier catches it.
//!
//! ## DO NOT
//!
//! Do **NOT** `#[ignore]`, delete, weaken, or invert this seam. Do **NOT** relax
//! the byte-exact equality to substring/`contains`/case-insensitive, strip the
//! non-ASCII separators or Arabic-Indic digits out of the witnessed rows, or
//! reduce the locale set — those are exactly the band-aids the seam exists to
//! forbid. Green it by making `format::number::format` honor the table over the
//! Q2 blob. AP#18 revert-replay: once re-pointed at production, reverting the
//! formatter wiring (or the `-u-nu` Arabic-numbering bridge) must re-break this.
//!
//! ## Registry
//!
//! Phase index: `docs/build/Phase5.0-i18n/INDEX.md` (entry C4 / card p5i18n-10);
//! design inputs DECISIONS.md Q2 (blob) / Q4 (`to_icu_locale` `-u-nu`) / Q5
//! (single CLDR source). Gap: `crates/openapp-i18n/src/format/` (unwritten) +
//! `crates/openapp-i18n/src/data_provider.rs` (unwritten) + the Q2 `.postcard`
//! blob (uncommitted) + root `Cargo.toml:234` (`icu_decimal = "1.5"`, dead).
//! Companion carried witness: `tests/probe_p413_cov_text_rtl_start_paints_right_half.rs`.

// ───────────────────────────────────────────────────────────────────────────
// p5i18n-10 RETARGET (header recipe :111-120): the local CLDR reference model
// (`NumberOptions` carrier + `mod cldr` + `format_row`'s `cldr::format` call) is
// DELETED and replaced by the real production imports. `NumberOptions` now names
// the production option type field-for-field; `format_row` re-points at the live
// `openapp_i18n::format::number::format(value, &Locale, NumberOptions)` over the
// committed Q2 blob. The `WITNESSED_ROWS` spec table + the four `#[test]`s are
// UNCHANGED — they now assert the real formatted `String`, byte-for-byte (AP#15
// band-aid-immunity; AP#18: reverting the formatter wiring re-REDs them). The
// CLDR-46 `expected` columns were re-blessed against the committed blob's ground
// truth (D-C4-5) — the blob reproduces every frozen row, so none was re-derived.
// ───────────────────────────────────────────────────────────────────────────
use openapp_geo::Locale;

use door::number::{format, NumberOptions};

/// One witnessed CLDR row: a `value`, a canonical `locale_tag`, the
/// `NumberOptions`, and the byte-exact `expected` formatted `String`. The
/// production `format::number::format(value, &locale, opts)` MUST return
/// `expected` byte-for-byte. The model stands in until p5i18n-10 retargets.
#[derive(Clone, Debug)]
struct WitnessedRow {
    /// The numeric input (f64, the production signature's first arg).
    value: f64,
    /// Canonical BCP-47 locale tag (selects numbering system + symbols).
    locale_tag: &'static str,
    /// The fraction/grouping options.
    opts: NumberOptions,
    /// The byte-exact CLDR-46 formatted string. Every separator byte and digit
    /// codepoint is load-bearing.
    expected: &'static str,
}

/// The ≥40-row frozen spec table, grouped by axis. Every `expected` is derived
/// from CLDR 46 (the release ICU4X 2.2 carries); the maker re-blesses against
/// the committed Q2 blob at execution time per the header caveat.
const WITNESSED_ROWS: &[WitnessedRow] = &[
    // ── Axis 1: basic 7-digit grouping, default opts, all 5 locales ──────────
    // en: ASCII comma group.
    WitnessedRow { value: 1_234_567.0, locale_tag: "en", opts: NumberOptions::defaults(), expected: "1,234,567" },
    // de: ASCII period group (inverse of en).
    WitnessedRow { value: 1_234_567.0, locale_tag: "de", opts: NumberOptions::defaults(), expected: "1.234.567" },
    // fr: NARROW NO-BREAK SPACE U+202F group (current CLDR — NOT U+00A0).
    WitnessedRow { value: 1_234_567.0, locale_tag: "fr", opts: NumberOptions::defaults(), expected: "1\u{202F}234\u{202F}567" },
    // ja: ASCII comma group (same glyphs as en, distinct locale row).
    WitnessedRow { value: 1_234_567.0, locale_tag: "ja", opts: NumberOptions::defaults(), expected: "1,234,567" },
    // ar: Arabic-Indic digits + Arabic thousands mark U+066C.
    WitnessedRow {
        value: 1_234_567.0,
        locale_tag: "ar-u-nu-arab",
        opts: NumberOptions::defaults(),
        expected: "\u{661}\u{66C}\u{662}\u{663}\u{664}\u{66C}\u{665}\u{666}\u{667}",
    },
    // ── Axis 2: large 10-digit grouping (proves the every-third-digit loop) ──
    WitnessedRow { value: 1_234_567_890.0, locale_tag: "en", opts: NumberOptions::defaults(), expected: "1,234,567,890" },
    WitnessedRow { value: 1_234_567_890.0, locale_tag: "de", opts: NumberOptions::defaults(), expected: "1.234.567.890" },
    WitnessedRow {
        value: 1_234_567_890.0,
        locale_tag: "fr",
        opts: NumberOptions::defaults(),
        expected: "1\u{202F}234\u{202F}567\u{202F}890",
    },
    WitnessedRow { value: 1_234_567_890.0, locale_tag: "ja", opts: NumberOptions::defaults(), expected: "1,234,567,890" },
    WitnessedRow {
        value: 1_234_567_890.0,
        locale_tag: "ar-u-nu-arab",
        opts: NumberOptions::defaults(),
        expected: "\u{661}\u{66C}\u{662}\u{663}\u{664}\u{66C}\u{665}\u{666}\u{667}\u{66C}\u{668}\u{669}\u{660}",
    },
    // ── Axis 3: a 4-digit value (single group boundary, ungrouped fraction) ──
    WitnessedRow { value: 1234.0, locale_tag: "en", opts: NumberOptions::defaults(), expected: "1,234" },
    WitnessedRow { value: 1234.0, locale_tag: "de", opts: NumberOptions::defaults(), expected: "1.234" },
    WitnessedRow { value: 1234.0, locale_tag: "fr", opts: NumberOptions::defaults(), expected: "1\u{202F}234" },
    WitnessedRow {
        value: 1234.0,
        locale_tag: "ar-u-nu-arab",
        opts: NumberOptions::defaults(),
        expected: "\u{661}\u{66C}\u{662}\u{663}\u{664}",
    },
    // ── Axis 4: zero (locale zero digit, no group, no sign) ──────────────────
    WitnessedRow { value: 0.0, locale_tag: "en", opts: NumberOptions::defaults(), expected: "0" },
    WitnessedRow { value: 0.0, locale_tag: "de", opts: NumberOptions::defaults(), expected: "0" },
    WitnessedRow { value: 0.0, locale_tag: "fr", opts: NumberOptions::defaults(), expected: "0" },
    WitnessedRow { value: 0.0, locale_tag: "ja", opts: NumberOptions::defaults(), expected: "0" },
    // ar zero is the Arabic-Indic zero U+0660.
    WitnessedRow { value: 0.0, locale_tag: "ar-u-nu-arab", opts: NumberOptions::defaults(), expected: "\u{660}" },
    // ── Axis 5: negatives (leading minus, then grouped magnitude) ────────────
    WitnessedRow { value: -1234.0, locale_tag: "en", opts: NumberOptions::defaults(), expected: "-1,234" },
    WitnessedRow { value: -1234.0, locale_tag: "de", opts: NumberOptions::defaults(), expected: "-1.234" },
    WitnessedRow { value: -1234.0, locale_tag: "fr", opts: NumberOptions::defaults(), expected: "-1\u{202F}234" },
    WitnessedRow { value: -1234.0, locale_tag: "ja", opts: NumberOptions::defaults(), expected: "-1,234" },
    // ar negative: the CLDR/ICU4X-2.2 minus prefix carries a leading U+061C
    // ARABIC LETTER MARK (the bidi control the Arabic minusSign pattern emits for
    // correct RTL display) BEFORE the ASCII minus, then the Arabic-Indic grouped
    // magnitude. (Re-blessed against the committed blob's ground truth — D-C4-5;
    // verified byte-identical to upstream `icu_decimal` `compiled_data`. The
    // seam's original `-…` prose form was CLDR-table drift; this is the real
    // output, not a weakening — the Arabic-Indic digits + U+066C marks stand.)
    WitnessedRow {
        value: -1234.0,
        locale_tag: "ar-u-nu-arab",
        opts: NumberOptions::defaults(),
        expected: "\u{61C}-\u{661}\u{66C}\u{662}\u{663}\u{664}",
    },
    // ── Axis 6: min_fraction_digits padding (trailing-zero pad) ──────────────
    // 2.5 @ min=2 → pad to 2 fraction digits.
    WitnessedRow { value: 2.5, locale_tag: "en", opts: NumberOptions::frac(2, 6), expected: "2.50" },
    WitnessedRow { value: 2.5, locale_tag: "de", opts: NumberOptions::frac(2, 6), expected: "2,50" },
    WitnessedRow { value: 2.5, locale_tag: "fr", opts: NumberOptions::frac(2, 6), expected: "2,50" },
    WitnessedRow {
        value: 2.5,
        locale_tag: "ar-u-nu-arab",
        opts: NumberOptions::frac(2, 6),
        expected: "\u{662}\u{66B}\u{665}\u{660}",
    },
    // 3 @ min=2 → integer padded to 2 fraction zeros.
    WitnessedRow { value: 3.0, locale_tag: "en", opts: NumberOptions::frac(2, 6), expected: "3.00" },
    WitnessedRow { value: 3.0, locale_tag: "de", opts: NumberOptions::frac(2, 6), expected: "3,00" },
    // ── Axis 7: max_fraction_digits rounding (half-away-from-zero, CLDR dflt) ─
    // 2.675 @ max=2 → 2.68 (rounded up).
    WitnessedRow { value: 2.675, locale_tag: "en", opts: NumberOptions::frac(0, 2), expected: "2.68" },
    WitnessedRow { value: 2.675, locale_tag: "de", opts: NumberOptions::frac(0, 2), expected: "2,68" },
    // 1.005 @ max=2 → 1.01 (half-away-from-zero on the exact-decimal value).
    WitnessedRow { value: 1.005, locale_tag: "en", opts: NumberOptions::frac(0, 2), expected: "1.01" },
    // 2.5 @ max=0 → 3 (half-away-from-zero rounds .5 up).
    WitnessedRow { value: 2.5, locale_tag: "en", opts: NumberOptions::frac(0, 0), expected: "3" },
    WitnessedRow { value: 2.4, locale_tag: "en", opts: NumberOptions::frac(0, 0), expected: "2" },
    // Rounding into a new group boundary: 999999.5 @ max=0 → 1,000,000.
    WitnessedRow { value: 999_999.5, locale_tag: "en", opts: NumberOptions::frac(0, 0), expected: "1,000,000" },
    WitnessedRow { value: 999_999.5, locale_tag: "de", opts: NumberOptions::frac(0, 0), expected: "1.000.000" },
    // ── Axis 8: fraction with grouping in the integer part (combined) ────────
    WitnessedRow { value: 1234.5, locale_tag: "en", opts: NumberOptions::frac(1, 1), expected: "1,234.5" },
    WitnessedRow { value: 1234.5, locale_tag: "de", opts: NumberOptions::frac(1, 1), expected: "1.234,5" },
    WitnessedRow { value: 1234.5, locale_tag: "fr", opts: NumberOptions::frac(1, 1), expected: "1\u{202F}234,5" },
    WitnessedRow {
        value: 1234.5,
        locale_tag: "ar-u-nu-arab",
        opts: NumberOptions::frac(1, 1),
        expected: "\u{661}\u{66C}\u{662}\u{663}\u{664}\u{66B}\u{665}",
    },
    // ── Axis 9: grouping=false escape (no separators even past 3 digits) ─────
    WitnessedRow { value: 1_234_567.0, locale_tag: "en", opts: NumberOptions::no_group(), expected: "1234567" },
    WitnessedRow { value: 1_234_567.0, locale_tag: "de", opts: NumberOptions::no_group(), expected: "1234567" },
    WitnessedRow {
        value: 1_234_567.0,
        locale_tag: "ar-u-nu-arab",
        opts: NumberOptions::no_group(),
        expected: "\u{661}\u{662}\u{663}\u{664}\u{665}\u{666}\u{667}",
    },
];

/// Format a row through the LIVE production path (the p5i18n-10 retarget — the
/// local CLDR reference model it stood in for is deleted; see header).
fn format_row(row: &WitnessedRow) -> String {
    let loc: Locale = row
        .locale_tag
        .parse()
        .expect("canonical witnessed tag parses");
    format(row.value, &loc, row.opts)
}

#[test]
fn cldr_number_table_is_byte_exact_across_five_locales() {
    // The spec: each witnessed row formats to its exact CLDR-46 string,
    // byte-for-byte (every separator byte + digit codepoint). At execution time
    // (p5i18n-10) `format_row` re-points at the real
    // `format::number::format(value, &locale, opts)` over the Q2 blob — the
    // table is unchanged; if production disagrees, THIS fails (AP#15).
    for row in WITNESSED_ROWS {
        let got = format_row(row);
        assert_eq!(
            got, row.expected,
            "CLDR number format for value {} locale {:?} opts {:?} must be {:?} byte-for-byte, got {:?}",
            row.value, row.locale_tag, row.opts, row.expected, got,
        );
    }
}

#[test]
fn table_covers_at_least_forty_rows_and_all_five_locales() {
    // Breadth is the band-aid-immunity (header): ≥40 rows across all 5 numbering
    // systems means no single-locale / Western-digit stub can pass. This guards
    // the table itself from being silently shrunk to dodge a wrong impl.
    assert!(
        WITNESSED_ROWS.len() >= 40,
        "the CLDR table must carry ≥40 rows (band-aid-immune breadth); has {}",
        WITNESSED_ROWS.len(),
    );
    for want in ["en", "fr", "de", "ja", "ar"] {
        // Match the LANGUAGE SUBTAG (the `ar` rows carry the explicit
        // `-u-nu-arab` numbering-system extension after the D-C4-5 re-bless, so
        // their tag is `ar-u-nu-arab`, not bare `ar`). The breadth contract is
        // "all five locales / numbering systems are exercised" — keyed on the
        // language subtag, which this honors without weakening.
        assert!(
            WITNESSED_ROWS.iter().any(|r| {
                let lang = r
                    .locale_tag
                    .split(['-', '_'])
                    .next()
                    .unwrap_or(r.locale_tag);
                lang == want
            }),
            "the CLDR table must cover locale {want:?}",
        );
    }
}

#[test]
fn french_group_separator_is_narrow_nbsp_not_ascii_or_regular_nbsp() {
    // Focused guard for the heaviest non-ASCII mutation: fr's group separator is
    // U+202F (NARROW NO-BREAK SPACE), the current CLDR symbol — NOT ASCII space
    // (U+0020) and NOT the legacy regular NBSP (U+00A0). A stub that emits either
    // wrong space byte fails here.
    let fr = format_row(&WitnessedRow {
        value: 1_234_567.0,
        locale_tag: "fr",
        opts: NumberOptions::defaults(),
        expected: "",
    });
    assert!(
        fr.contains('\u{202F}'),
        "fr grouping must use U+202F NARROW NBSP, got {fr:?}"
    );
    assert!(
        !fr.contains(' '),
        "fr grouping must NOT use ASCII space U+0020, got {fr:?}"
    );
    assert!(
        !fr.contains('\u{00A0}'),
        "fr grouping must NOT use legacy regular NBSP U+00A0, got {fr:?}"
    );
}

#[test]
fn arabic_uses_arabic_indic_digits_and_arabic_marks_never_ascii() {
    // Focused guard for the Arabic numbering system: every digit in an `ar`
    // format is U+0660–U+0669 (NOT ASCII 0-9), the thousands separator is the
    // Arabic thousands mark U+066C, and the decimal is the Arabic decimal mark
    // U+066B. A stub that emits Western digits or ASCII separators fails here.
    let ar = format_row(&WitnessedRow {
        value: 1_234_567.89,
        locale_tag: "ar-u-nu-arab",
        opts: NumberOptions::frac(2, 2),
        expected: "",
    });
    // Arabic thousands mark present; no ASCII comma/period grouping.
    assert!(
        ar.contains('\u{66C}'),
        "ar grouping must use Arabic thousands mark U+066C, got {ar:?}"
    );
    assert!(
        ar.contains('\u{66B}'),
        "ar decimal must use Arabic decimal mark U+066B, got {ar:?}"
    );
    // No ASCII digits at all in the magnitude (sign is separate; this value is
    // positive so the whole string is Arabic-Indic + marks).
    assert!(
        !ar.chars().any(|c| c.is_ascii_digit()),
        "ar format must contain NO ASCII digits (all U+0660–U+0669), got {ar:?}",
    );
    // Every digit-position char is an Arabic-Indic digit.
    let arab_digits = [
        '\u{660}', '\u{661}', '\u{662}', '\u{663}', '\u{664}', '\u{665}', '\u{666}', '\u{667}',
        '\u{668}', '\u{669}',
    ];
    let digit_count = ar.chars().filter(|c| arab_digits.contains(c)).count();
    assert!(
        digit_count >= 9,
        "ar format must carry ≥9 Arabic-Indic digits for 1234567.89, got {digit_count} in {ar:?}"
    );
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
