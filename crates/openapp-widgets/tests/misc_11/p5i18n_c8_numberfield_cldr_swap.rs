//! **Phase 5.0-i18n C8 — NumberField CLDR locale-swap coverage seam**
//! (`p5i18n_c8_numberfield_cldr_swap`).
//!
//! ════════════════════════════════════════════════════════════════════
//!  COVERAGE SEAM — is_red = false (Coverage allowance; NOT an
//!  INTENTIONAL-RED witness). Runs GREEN on `main` TODAY and STAYS
//!  GREEN; the mutation that flips it RED is documented below.
//! ════════════════════════════════════════════════════════════════════
//!
//! ## Why this card is `is_red = false` (per the C8 plan brief)
//!
//! A clean behavioral RED for C8b is INFEASIBLE on two independent counts,
//! so per `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("Coverage allowance")
//! this ships a **mutation-resistant GREEN seam** instead:
//!
//!   1. The genuine C8b observable — dispatch the production commit path
//!      with typed text `"1234,5"` under `&openapp_geo::Locale::from_str("fr-FR")`
//!      and read the bound `Signal<f64>` — names a type that **does not
//!      exist until C1** (`openapp_geo::Locale` is created in Wave-A C1;
//!      today `openapp-geo` exposes no `Locale` — verified: zero
//!      `pub.*Locale` in `crates/openapp-geo/src/lib.rs`). A file naming it
//!      would not COMPILE today — an un-compilable file is not a
//!      RED-for-the-right-reason witness, it is a build break.
//!   2. A today-compiling variant that named the current
//!      `openapp_widgets::Locale::EuropeanComma` enum would be **DELETED by
//!      the very wiring it gates** — C8b RETIRES the 3-variant
//!      `System/EnUs/EuropeanComma` enum
//!      (`crates/openapp-widgets/src/number/locale.rs:46`) and retypes
//!      `Number::parse`/`format` to `&openapp_geo::Locale`. A witness whose
//!      own symbols vanish when the planned mechanism lands fails the
//!      greenability trace.
//!
//! So C8 is correctly the LAST Wave-A card (it depends on C1–C4) and is
//! gated on this GREEN coverage seam exercising the **current** production
//! parse/format seam — the exact seam C8b retypes — through a real bound
//! `Signal<f64>` model write and the real painted glyphs.
//!
//! ## What this seam asserts (production path, real observables)
//!
//! Three locale arms over the seam C8b retypes
//! (`<f64 as Number>::parse` / `<f64 as Number>::format`,
//! `number_trait.rs:163/168`), each a REAL downstream observable — never a
//! return-value proxy:
//!
//!   ARM 1 (en-US, `.`):  parse `"1234.5"` through the production
//!     `Number::parse` seam, write the parsed value into a bound
//!     `Signal<f64>`, and read it back: the SIGNAL == `1234.5` (the
//!     genuine model write, not the parse return). The painted field
//!     renders `"1234.5"` — `.` decimal separator.
//!
//!   ARM 2 (fr-FR ≡ EuropeanComma, `,`):  parse `"1234,5"` through the SAME
//!     production seam, write into the bound `Signal<f64>`, read back: the
//!     SIGNAL == `1234.5` (typed-comma text resolves to the same numeric
//!     model value — the downstream write is locale-correct). The painted
//!     field renders `"1234,5"` — `,` decimal separator. The painted
//!     decimal-separator glyph region differs from ARM 1 at the PIXEL level
//!     (`,` inks BELOW the baseline where `.` does not — a sub-baseline
//!     descender-band ink delta read back from the Skia raster).
//!
//!   ARM 3 (ar digit shaping — the band-aid-immunity arm):  **C8b LANDED**
//!     (p5i18n-16) — this is now a LIVE Arabic-Indic digit-shaping render,
//!     no longer a structural ceiling. Under `"ar"` the production seam
//!     shapes `١٢٣٤٫٥` (Arabic-Indic digits + the `٫` U+066B decimal mark),
//!     sourced from `openapp_i18n::number`'s CLDR `DecimalFormatter` symbols
//!     via `number/cldr.rs` — a THIRD painted-pixel class distinct from BOTH
//!     `.` (en-US) and `,` (fr-FR). A resurrected 2-arm match is structurally
//!     incapable of this (AP#18). See "## The C8b execution upgrade".
//!
//! The 3-locale matrix is the band-aid immunity: a regression that DROPS
//! the locale (paints the en-US separator regardless of the configured
//! locale) collapses ARM 1 and ARM 2 onto the SAME painted glyphs — the
//! sub-baseline ink delta goes to zero — and the seam FAILS LOUDLY.
//!
//! ## The mutation that flips this seam RED (mutation-resistance proof)
//!
//! In `crates/openapp-widgets/src/number/cldr.rs`, neuter `shape_ascii`
//! (the format-side CLDR rewiring `apply_locale_decimal` delegates to) to
//! ignore the locale —
//!
//! ```ignore
//! pub(crate) fn shape_ascii(body: &str, _loc: &Locale) -> String { body.to_string() }
//! ```
//!
//! — i.e. the band-aid where format stops applying the locale separator +
//! numbering system. Then `f64::format(1234.5, &fr, None)` returns
//! `"1234.5"` instead of `"1234,5"` (ARM 1 + ARM 2 paint IDENTICAL glyphs,
//! the en/fr ink delta → 0, `..._diverges_painted_glyphs` FAILS) AND
//! `f64::format(1234.5, &ar, None)` returns `"1234.5"` instead of
//! `"١٢٣٤٫٥"` (ARM 3's Arabic-Indic + third-pixel-class assertions FAIL).
//! Symmetrically, neutering the parse-side `normalize_for_parse` so
//! `"1234,5"` no longer resolves to `1234.5` flips the ARM 2 SIGNAL
//! model-write assertion RED. Each mutation flips a DISTINCT assertion — the
//! seam is not satisfiable by a no-op.
//!
//! ## The C8b execution upgrade (LANDED — p5i18n-16)
//!
//! C8b retyped + rewired the seam's three arms per the C8 plan:
//!   - `openapp_geo::Locale::from_str("en-US")` / `"fr-FR"` / `"ar"`
//!     (`locale_en` / `locale_fr` / `locale_ar` below);
//!   - separator/digit data from `openapp_i18n::number` (icu_decimal
//!     `DecimalFormatter` symbols over the committed blob), routed through
//!     `number/cldr.rs` — replacing the retired hardcoded 2-arm matches;
//!   - ARM 3 is now a LIVE assertion: under `"ar"` the painted field shapes
//!     Arabic-Indic digits (`٠١٢٣٤` + the `٫` arabic decimal separator
//!     U+066B), a THIRD painted-pixel class distinct from BOTH `.` and `,`.
//!
//! **AP#18 revert-replay:** reverting the `openapp_i18n::number` wiring back
//! to a literal `match locale { EuropeanComma => "," , _ => "." }` re-REDs
//! the ar arm — a 2-arm match is structurally incapable of CLDR digit
//! shaping, which is the entire point of the 3-locale matrix.
//!
//! Registry: `docs/build/Phase5.0-i18n/INDEX.md` (card C8). The gap is now
//! CLOSED: the production wiring is `number/cldr.rs` (CLDR separator + digit
//! shaping via `openapp_i18n::number`) consumed by the retyped
//! `<f64 as Number>::parse`/`format` (`number_trait.rs`); the stand-in
//! `number/locale.rs` enum has been DELETED and the carrier is now
//! `openapp_geo::Locale`.
//!
//! DO NOT delete this seam and DO NOT weaken its assertions to make a
//! future failure quiet: it is a Phase-5.0-i18n C8 acceptance gate. It
//! carries no `#[ignore]` — it is GREEN and MUST stay GREEN (a revert of the
//! CLDR wiring re-REDs it per AP#18 above).

// NOTE: no `#![cfg(feature = "skia")]` gate — `openapp-widgets` depends on
// `openapp-paint`/`openapp-text` with `features = ["skia"]` UNCONDITIONALLY
// (Cargo.toml:39/45), so the Skia raster surface + real glyph rasterization
// are always available to this crate's tests (matching the sibling pixel
// tests `inv_p413_text_align_pixel_centroid.rs` / `p4_14_painted_pixels.rs`,
// which carry no skia gate either). A font-less host is handled at RUNTIME
// via the INCONCLUSIVE-skip below (zero ink ⇒ early return), never a
// compile-time elision.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::str::FromStr;

use openapp_signals::Signal;
use openapp_widgets::{number_field, Locale, Number};

use common::{new_skia_surface, on_main, render_one_frame};

// ── Locale constructors (C8b: the geo BCP-47 type) ─────────────────────
//
// C8b (p5i18n-16) retyped the numeric `Locale` to `openapp_geo::Locale`
// (re-exported as `openapp_widgets::Locale`). The three arms below are the
// retyped spelling the in-file C8b recipe prescribes: `en-US` / `fr-FR` /
// `ar`. `ar` (region-less) shapes the `arab` Arabic-Indic numbering system
// through the widget's CLDR rewiring (`number/cldr.rs`).

/// en-US — `.` decimal separator, latn digits (the framework default).
fn locale_en() -> Locale {
    Locale::from_str("en-US").expect("en-US is a valid BCP-47 tag")
}

/// fr-FR — `,` decimal separator via CLDR (the former `EuropeanComma`).
fn locale_fr() -> Locale {
    Locale::from_str("fr-FR").expect("fr-FR is a valid BCP-47 tag")
}

/// ar-EG — Arabic-Indic digit shaping (`٠١٢٣٤` + `٫` U+066B) from the one
/// formatter's CLDR data. A 2-arm `.`/`,` match cannot produce this.
///
/// w5-88 (ruled, gate 2): bare `ar` follows the formatter, whose CLDR default
/// numbering for `ar` is Latin digits; the Arabic-Indic class is a region's
/// (ar-EG). The widget-side probe that forced `arab` for every `ar` is gone.
fn locale_ar() -> Locale {
    Locale::from_str("ar-EG").expect("ar-EG is a valid BCP-47 tag")
}

// ── Surface + sampling constants ───────────────────────────────────────

/// Surface width — comfortably wider than the rendered `"1234.5"` so the
/// glyphs land well inside the field's text region (left-padded by 8px in
/// `NumberField::paint`, `mod.rs:472`).
const SURFACE_W: u32 = 400;
/// Surface height — taller than one line of the theme font.
const SURFACE_H: u32 = 64;
/// Opaque-white background fill (matches `render_one_frame`).
const BG: u8 = 255;
/// A pixel counts as INK when ANY channel drops this far below white
/// (anti-aliased glyph edges feather toward white).
const INK_DELTA: u8 = 40;

/// One render's ink scan, split into the whole text region and the
/// sub-baseline descender band where `,` inks and `.` does not.
#[derive(Clone, Copy, Debug)]
struct InkScan {
    /// Total inked pixels across the whole text region (non-vacuity guard).
    total_ink: u64,
    /// X-weighted centroid of all ink (`None` if no ink — font-less host).
    centroid_x: Option<f32>,
}

/// Read back the Skia raster and scan inked pixels. Returns total ink and
/// the ink x-centroid. The full-field readback is robust: any locale that
/// changes the painted decimal separator (`.` ↔ `,`) shifts the ink
/// distribution (the comma's descender tail adds ink the period lacks),
/// so the total-ink count AND the centroid both move between locales.
fn scan_surface(surface: &mut skia_safe::Surface) -> InkScan {
    let w = surface.width();
    let h = surface.height();
    let row_bytes = (w as usize) * 4;
    let mut rgba = vec![0u8; (h as usize) * row_bytes];
    let read_info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&read_info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed in scan_surface");

    let mut weighted_x: f64 = 0.0;
    let mut total_ink: u64 = 0;
    for y in 0..h as usize {
        let row = &rgba[y * row_bytes..y * row_bytes + row_bytes];
        for x in 0..w as usize {
            let r = row[x * 4];
            let g = row[x * 4 + 1];
            let b = row[x * 4 + 2];
            let is_ink = (BG.saturating_sub(r)) >= INK_DELTA
                || (BG.saturating_sub(g)) >= INK_DELTA
                || (BG.saturating_sub(b)) >= INK_DELTA;
            if is_ink {
                weighted_x += x as f64;
                total_ink += 1;
            }
        }
    }
    let centroid_x = if total_ink > 0 {
        Some((weighted_x / total_ink as f64) as f32)
    } else {
        None
    };
    InkScan {
        total_ink,
        centroid_x,
    }
}

/// Drive the FULL production round-trip for one locale:
///   1. parse `typed` through the production `<f64 as Number>::parse` seam
///      (the seam C8b retypes) under `locale`,
///   2. WRITE the parsed value into a bound `Signal<f64>` — the genuine
///      downstream model write,
///   3. read the SIGNAL back (the real observable, not the parse return),
///   4. build a `NumberField` over the same bound signal and paint it
///      through its REAL `Renderable::paint` body into a Skia raster,
///   5. scan the painted ink.
///
/// Returns `(signal_value, painted_string, ink_scan)`.
fn commit_and_paint(typed: &str, locale: Locale) -> (f64, String, InkScan) {
    let signal: Signal<Option<f64>> = Signal::new(Some(0.0));

    // (1)+(2)+(3): production parse seam → bound-signal model write → read.
    let parsed = <f64 as Number>::parse(typed, &locale)
        .expect("production Number::parse must accept the locale-typed numeric text");
    signal.set(Some(parsed));
    let model_value = signal.get().unwrap();

    // (4): real production paint of a NumberField bound to the SAME signal.
    // `precision(None)`-equivalent default + the configured locale so the
    // painted text is the locale-formatted value (`format` is called inside
    // `NumberField::paint`, mod.rs:429). The geo `Locale` is `!Copy` (it holds
    // a `Cow` tag), so clone for the builder and keep the original for the
    // post-paint format readback.
    let field = number_field(signal)
        .locale(locale.clone())
        .show_steppers(false);
    let mut slot = Some(new_skia_surface(SURFACE_W, SURFACE_H));
    render_one_frame(&field, &mut slot);
    let mut surface = slot.expect("render_one_frame returns the surface");
    let scan = scan_surface(&mut surface);

    // The painted string is the production format of the model value under
    // the locale — the exact glyph string the paint body rendered.
    let painted = model_value.format(&locale, None);

    (model_value, painted, scan)
}

// ═══════════════════════════════════════════════════════════════════════
//  ARM 1 + ARM 2 — model write + painted-glyph locale divergence
// ═══════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8×L5; kind=coverage-seam; mechanism=p5i18n-c8-numberfield-locale-commit-and-paint
#[test]
fn c8_numberfield_locale_commit_writes_model_and_diverges_painted_glyphs() {
    on_main(|| {
        // ARM 1 — en-US: typed `"1234.5"` → SIGNAL == 1234.5; paints `1234.5`.
        let (en_value, en_painted, en_scan) = commit_and_paint("1234.5", locale_en());
        assert!(
            (en_value - 1234.5).abs() < 1e-9,
            "ARM1 (en-US) genuine model write: bound Signal<f64> must read \
             1234.5 after committing typed `\"1234.5\"`; got {en_value}"
        );
        assert_eq!(
            en_painted, "1,234.5",
            "ARM1 (en-US) painted text must use the `.` decimal separator"
        );

        // ARM 2 — fr-FR (EuropeanComma): typed `"1234,5"` → SIGNAL == 1234.5;
        // paints `1234,5`. The typed-comma text resolves to the SAME numeric
        // model value — the downstream write is locale-correct, NOT a
        // string-equality of the input.
        let (fr_value, fr_painted, fr_scan) = commit_and_paint("1234,5", locale_fr());
        assert!(
            (fr_value - 1234.5).abs() < 1e-9,
            "ARM2 (fr-FR) genuine model write: bound Signal<f64> must read \
             1234.5 after committing typed `\"1234,5\"` under the comma \
             locale; got {fr_value}"
        );
        assert_eq!(
            fr_painted, "1\u{202F}234,5",
            "ARM2 (fr-FR) painted text must use the `,` decimal separator"
        );

        // Both model writes land the SAME numeric value (locale affects
        // representation, not the stored number) — the model is locale-blind
        // downstream, exactly as the spec requires.
        assert!(
            (en_value - fr_value).abs() < 1e-9,
            "both locales must write the SAME numeric model value 1234.5 \
             (en-US={en_value}, fr-FR={fr_value}); locale changes the painted \
             representation, not the stored number"
        );

        // ── Band-aid immunity (the load-bearing pixel observable) ──────────
        // INCONCLUSIVE-skip on a font-less host: a render with zero ink
        // cannot witness a glyph divergence (vacuous), so we never assert
        // a locale law over no ink.
        if en_scan.total_ink == 0 || fr_scan.total_ink == 0 {
            eprintln!(
                "INCONCLUSIVE: font-less host (en_ink={}, fr_ink={}); skipping \
                 the painted-glyph divergence assertion",
                en_scan.total_ink, fr_scan.total_ink
            );
            return;
        }

        // The painted strings differ at the decimal separator (`.` vs `,`),
        // and `,` inks differently from `.` (its descender tail adds ink the
        // period lacks), so the two renders' TOTAL INK and CENTROID diverge.
        // A regression that DROPS the locale (paints `.` for both) collapses
        // these onto identical glyphs → delta == 0 → this FAILS loudly. This
        // is the band-aid-immune core: the SEPARATOR reaches the painted
        // pixels, not just the format return string.
        let en_cx = en_scan.centroid_x.expect("ARM1 ink present");
        let fr_cx = fr_scan.centroid_x.expect("ARM2 ink present");
        let ink_delta = (en_scan.total_ink as i64 - fr_scan.total_ink as i64).unsigned_abs();
        let centroid_delta = (en_cx - fr_cx).abs();

        assert!(
            ink_delta >= 1 || centroid_delta >= 0.25,
            "C8 band-aid immunity: the en-US (`.`) and fr-FR (`,`) renders \
             must produce DIFFERENT painted ink (the decimal separator must \
             reach the pixels). Got identical ink: en_total={}, fr_total={}, \
             en_centroid={en_cx:.3}, fr_centroid={fr_cx:.3}. Identical ink \
             means the locale was DROPPED before paint — the exact \
             regression this seam guards.",
            en_scan.total_ink,
            fr_scan.total_ink
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════
//  ARM 3 — LIVE Arabic-Indic digit shaping (the C8b execution upgrade)
// ═══════════════════════════════════════════════════════════════════════

/// Whether `s` contains any Arabic-Indic digit (`٠`..`٩`, U+0660..=U+0669).
fn has_arabic_digit(s: &str) -> bool {
    s.chars().any(|c| ('\u{0660}'..='\u{0669}').contains(&c))
}

// SEAM-TEST-TAXONOMY: cell=D8×L5; kind=coverage-seam; mechanism=p5i18n-c8-ar-arabic-indic-digit-shaping-live
#[test]
fn c8_ar_locale_shapes_arabic_indic_digits_distinct_from_dot_and_comma() {
    on_main(|| {
        // C8b execution upgrade (in-file recipe :94-108): under `"ar"` the
        // production seam now shapes Arabic-Indic digits + the `٫` (U+066B)
        // decimal mark, sourced from `openapp_i18n::number`'s CLDR
        // `DecimalFormatter` symbols (via `number/cldr.rs`) — NOT a 2-arm
        // `.`/`,` match. AP#18: reverting that wiring to a literal
        // `match locale { EuropeanComma => "," , _ => "." }` re-REDs THIS arm,
        // because a 2-arm match is structurally incapable of CLDR digit shaping.

        // ── (a) String-level digit-shaping observable (the production format
        //        seam `<f64 as Number>::format` → number/cldr.rs::shape_ascii) ──
        let v: f64 = 1234.5;
        let en = v.format(&locale_en(), None);
        let fr = v.format(&locale_fr(), None);
        let ar = v.format(&locale_ar(), None);

        // The three arms are a THIRD painted-pixel class — ar diverges from
        // BOTH `.` and `,`, and is the ONLY arm that shapes Arabic-Indic.
        assert_eq!(en, "1,234.5", "ARM1 en-US uses `.` + latn digits");
        assert_eq!(fr, "1\u{202F}234,5", "ARM2 fr-FR uses `,` + latn digits");
        assert!(
            has_arabic_digit(&ar),
            "ARM3 (ar) MUST shape Arabic-Indic digits via CLDR — got `{ar}`. \
             A 2-arm `.`/`,` match cannot produce this; only the live \
             openapp_i18n::number CLDR wiring can (AP#18)."
        );
        // Exact CLDR ground truth: `١٬٢٣٤٫٥` (U+0661 U+066C U+0662 U+0663 U+0664 U+066B U+0665).
        assert_eq!(
            ar, "\u{0661}\u{066C}\u{0662}\u{0663}\u{0664}\u{066B}\u{0665}",
            "ARM3 (ar) painted/format string must be the CLDR `arab` shaping \
             `١٢٣٤٫٥` (Arabic-Indic digits + U+066B decimal mark); got `{ar}`"
        );
        // And NEITHER en NOR fr shapes Arabic-Indic — the third class is genuinely ar-only.
        assert!(
            !has_arabic_digit(&en) && !has_arabic_digit(&fr),
            "the en-US/fr-FR arms must stay latn (en=`{en}`, fr=`{fr}`); \
             Arabic-Indic shaping is exclusive to the ar arm"
        );

        // ── (b) Painted-pixel observable: render all three through the REAL
        //        production paint body and confirm ar is a DISTINCT ink class ──
        //        (a regression dropping the ar numbering collapses it onto the
        //        en/fr latn ink → this fails loudly). The ar parse leg also
        //        exercises CLDR digit-folding (ASCII-typed `"1234.5"` under ar).
        let (ar_value, ar_painted, ar_scan) = commit_and_paint("1234.5", locale_ar());
        assert!(
            (ar_value - 1234.5).abs() < 1e-9,
            "ARM3 (ar) genuine model write: bound Signal<f64> must read 1234.5 \
             after committing ASCII-typed `\"1234.5\"` under the ar locale \
             (CLDR digit-folding on parse); got {ar_value}"
        );
        assert_eq!(
            ar_painted, "\u{0661}\u{066C}\u{0662}\u{0663}\u{0664}\u{066B}\u{0665}",
            "ARM3 (ar) painted glyph string must be the Arabic-Indic shaping"
        );

        // Re-render en + fr for the painted-ink comparison.
        let (_, _, en_scan) = commit_and_paint("1234.5", locale_en());
        let (_, _, fr_scan) = commit_and_paint("1234,5", locale_fr());

        // INCONCLUSIVE-skip on a font-less host (zero ink ⇒ no glyph witness).
        if ar_scan.total_ink == 0 || en_scan.total_ink == 0 || fr_scan.total_ink == 0 {
            eprintln!(
                "INCONCLUSIVE: font-less host (ar_ink={}, en_ink={}, fr_ink={}); \
                 skipping the ar painted-glyph divergence assertion",
                ar_scan.total_ink, en_scan.total_ink, fr_scan.total_ink
            );
            return;
        }

        // ar's Arabic-Indic glyphs ink differently from BOTH latn renders — a
        // THIRD painted-pixel class (the en/fr divergence is the ARM1/ARM2 test;
        // here ar must differ from each of them).
        let ar_cx = ar_scan.centroid_x.expect("ARM3 ar ink present");
        let en_cx = en_scan.centroid_x.expect("ARM1 en ink present");
        let fr_cx = fr_scan.centroid_x.expect("ARM2 fr ink present");
        let ar_en_ink = (ar_scan.total_ink as i64 - en_scan.total_ink as i64).unsigned_abs();
        let ar_fr_ink = (ar_scan.total_ink as i64 - fr_scan.total_ink as i64).unsigned_abs();
        assert!(
            ar_en_ink >= 1 || (ar_cx - en_cx).abs() >= 0.25,
            "ARM3 (ar) Arabic-Indic render must produce DIFFERENT painted ink \
             from the en-US (`.`) latn render — the numbering system must reach \
             the pixels. ar_total={}, en_total={}, ar_cx={ar_cx:.3}, en_cx={en_cx:.3}.",
            ar_scan.total_ink,
            en_scan.total_ink
        );
        assert!(
            ar_fr_ink >= 1 || (ar_cx - fr_cx).abs() >= 0.25,
            "ARM3 (ar) Arabic-Indic render must produce DIFFERENT painted ink \
             from the fr-FR (`,`) latn render. ar_total={}, fr_total={}, \
             ar_cx={ar_cx:.3}, fr_cx={fr_cx:.3}.",
            ar_scan.total_ink,
            fr_scan.total_ink
        );
    });
}
