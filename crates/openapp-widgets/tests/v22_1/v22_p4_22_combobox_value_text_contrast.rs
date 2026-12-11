//! **Phase 4.12 — Combobox VALUE-TEXT rendered-pixel contrast (GREEN
//! coverage seam / regression guard).**
//!
//! # What this witness covers
//!
//! Combobox's paint body draws the bound text value through a
//! NON-empty branch at `combobox.rs:886-903`:
//!
//! ```text
//! let (display_text, color) = if text_val.is_empty() {
//!     (self.placeholder.clone(), Color::rgba(fg.r, fg.g, fg.b, 128)) // placeholder grey
//! } else {
//!     (text_val.clone(), fg)                                         // OPAQUE value text
//! };
//! ```
//!
//! When the bound `text` Signal is NON-empty the value text paints at
//! the FULL-opacity cascade foreground (`fg = ctx.theme.color`) over
//! the field surface (`ctx.app_theme().surface`). Opaque on_background over
//! surface is the high-contrast pair (≈21:1 light, ≈13:1 dark), so this
//! is **GREEN-on-arrival** — it is a regression guard for the
//! value-text path AND the GREEN control that proves the sibling
//! placeholder witness's RED is a real palette/alpha defect rather than
//! a geometry artifact.
//!
//! # Coverage-shaped, NOT a truth-bomb (is_red=false)
//!
//! Per the Phase 4.12 plan this arm ships GREEN. To be a
//! MUTATION-RESISTANT seam (not a vacuous green) it pairs two arms that
//! a deliberate break splits apart:
//!
//! 1. **ENGAGED arm** — a Combobox with a non-empty `text` Signal.
//!    The sampled region fully inside the input field (the
//!    value-text band) MUST be a real 2-cluster region with rendered
//!    fg/bg contrast `>= 4.5:1` in BOTH light and dark.  This is the
//!    value-text draw asserted at its downstream PIXEL observable.
//!
//! 2. **NEGATIVE CONTROL arm (flag-OFF)** — the SAME geometry with an
//!    EMPTY `text` Signal and an empty placeholder.  The
//!    `if text_val.is_empty()` branch yields an empty `display_text`,
//!    so the `if !display_text.is_empty()` guard skips the paragraph
//!    draw entirely: the region renders the bare field surface and MUST
//!    be a SINGLE luminance cluster (no text rendered).  This proves
//!    the contrast signal in arm 1 comes from the VALUE-TEXT GLYPH, not
//!    from the chrome / border / focus-ring inside the sampled band.
//!
//! A deliberate break fails exactly one arm:
//!   - revert the opaque value-text `fg` to the alpha-128 placeholder
//!     grey, OR paint the value text onto its own field fill →
//!     ENGAGED arm collapses (sub-floor contrast / single cluster) →
//!     RED.
//!   - draw value text unconditionally (ignore the empty branch) →
//!     NEGATIVE-CONTROL arm gains a glyph → 2-cluster region → its
//!     single-cluster assertion → RED.
//!
//! AP#18 revert (the literal re-RED of the ENGAGED arm):
//! in `combobox.rs:892` replace the non-empty branch foreground
//! `(text_val.clone(), fg)` with `(text_val.clone(), Color::rgba(fg.r(),
//! fg.g(), fg.b(), 128))` (the placeholder alpha-128 grey).  Over the
//! white field surface that alpha-128 grey composites to ≈ #808080,
//! whose contrast with white is ≈ 3.95:1 — BELOW the 4.5 floor →
//! ENGAGED arm RED.
//!
//! Per §3.15 the Combobox is text-field-shape; this seam mirrors the
//! P4.9.8 rendered-pixel contrast doctrine (token tests are not pixel
//! witnesses).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::contrast::{region_contrast_ratio, ContrastError};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::Widget;
use openapp_widgets::Combobox;

#[allow(unused_imports)]
use crate::common;
use common::contrast_probe::surface_to_png_bytes;
use common::on_main;

// WCAG 2.1 AA contrast floor for normal text.
const WCAG_AA_NORMAL_TEXT: f64 = 4.5;

// Surface large enough that the field (height INPUT_HEIGHT=28) sits at
// y∈[8,36] with the sampled value-text band y∈[16,32] fully interior.
const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 60;

// Combobox input-field bounds: origin (10, 8), width 180. With
// INPUT_HEIGHT=28 the field spans y∈[8,36]; the value-text band
// y∈[16,32] is fully inside it. INPUT_HORIZ_PAD=8 → glyphs start at
// x=18; we sample x∈[18,150] to stay over the value text.
const FIELD_ORIGIN: Point = Point::new(10.0, 8.0);
const FIELD_W: f32 = 180.0;

/// The value-text sample region — fully interior to the field, over the
/// drawn glyph band, away from the rounded-rect corners + the field's
/// stroke edge.
fn value_text_region() -> Rect {
    Rect {
        origin: Point::new(18.0, 16.0),
        size: Size {
            width: 132.0,
            height: 16.0,
        },
    }
}

/// The fixture theme; both paint channels derive from it
/// (`openapp_widgets_testkit::themed_paint_ctx`).
fn theme_for(is_dark: bool) -> Theme {
    if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    }
}

/// Paint `widget` at the canonical field bounds under `theme` through
/// its REAL paint body (no pseudo-state bits → idle palette) and return
/// the composited surface as PNG bytes.
fn render_combobox_png<W>(widget: W, theme: &Theme) -> Vec<u8>
where
    W: Widget + 'static,
{
    // Card `w3-33` — the value text is the trigger's own `TextField`, a child
    // the combobox's own paint body does not draw: paint it MOUNTED, over the
    // theme background (any stray sample outside the field reads a defined
    // pixel; the field fill overwrites the band we measure).
    let mut surface = crate::v22_mounted_raster::mounted_surface(
        theme,
        (SURFACE_W, SURFACE_H),
        FIELD_ORIGIN,
        Size {
            width: FIELD_W,
            height: 40.0,
        },
        theme.background,
        move || Box::new(widget),
    );
    surface_to_png_bytes(&mut surface)
}

fn build_combobox(value: &str) -> Combobox<&'static str> {
    let text: Signal<String> = Signal::new(value.to_string());
    let options: Signal<Vec<&'static str>> = Signal::new(vec!["alpha", "beta"]);
    Combobox::new(text)
        .options(options)
        .option_label(|s: &&'static str| (*s).to_string())
}

// SEAM-TEST-TAXONOMY: cell=P4.12×Combobox×value-text-contrast; kind=rendered-pixel-contrast-seam; mechanism=Combobox::paint draws the non-empty bound text at opaque fg (ctx.theme.color) over ctx.app_theme().surface; SEAM-WITNESS-REVERT-ENV=combobox.rs:892-non-empty-fg→alpha-128-placeholder-grey
#[test]
fn p4_22_combobox_value_text_contrast_light_and_dark() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                let theme = theme_for(theme_dark);
                let region = value_text_region();

                // ── ENGAGED arm: non-empty value text → opaque fg ──
                // The value-text band must be a real 2-cluster region
                // (glyph over field surface) clearing WCAG AA. This is
                // GREEN-on-arrival (opaque on_background over surface)
                // and RE-REDs under the AP#18 alpha-128 revert.
                let engaged_png = render_combobox_png(build_combobox("Priority"), &theme);
                match region_contrast_ratio(&engaged_png, region) {
                    Ok(ratio) => assert!(
                        ratio >= WCAG_AA_NORMAL_TEXT,
                        "[P4.12 Combobox value-text / {tname}] ENGAGED: opaque \
                         value text (combobox.rs:892 fg=ctx.theme.color) over \
                         the field surface must render >= {WCAG_AA_NORMAL_TEXT}:1 \
                         (WCAG AA, rendered-pixel — NOT a token proxy); got \
                         {ratio:.2}:1. AP#18 re-RED: revert combobox.rs:892 \
                         non-empty fg to the alpha-128 placeholder grey \
                         (Color::rgba(fg.r,fg.g,fg.b,128)) → composites to \
                         ≈#808080 over white → ≈3.95:1 → below floor."
                    ),
                    Err(ContrastError::SingleClusterRegion { mean_luminance }) => panic!(
                        "[P4.12 Combobox value-text / {tname}] ENGAGED: the \
                         value-text band is a SINGLE luminance cluster \
                         (mean L={mean_luminance:.3}) — no opaque glyph rendered \
                         where the non-empty bound text should paint. The \
                         value-text draw (combobox.rs:894-903) did not reach the \
                         sampled region: a glyph-on-fill collapse or a geometry \
                         miss, not a pass."
                    ),
                    Err(e) => panic!(
                        "[P4.12 Combobox value-text / {tname}] ENGAGED: contrast \
                         helper failed unexpectedly: {e}"
                    ),
                }

                // ── NEGATIVE CONTROL arm: empty value, empty placeholder ──
                // The `if text_val.is_empty()` branch yields empty
                // display_text → the `if !display_text.is_empty()` guard
                // skips the paragraph draw → the SAME band is the bare
                // field surface → MUST be a single luminance cluster.
                // This proves the ENGAGED contrast comes from the
                // VALUE-TEXT GLYPH, not chrome/border in the band. If a
                // break drew value text unconditionally, this arm gains a
                // glyph → 2-cluster → fails here.
                let empty_png = render_combobox_png(build_combobox(""), &theme);
                match region_contrast_ratio(&empty_png, region) {
                    Err(ContrastError::SingleClusterRegion { .. }) => {
                        // Expected: no glyph in the empty/no-placeholder field.
                    }
                    Ok(ratio) => panic!(
                        "[P4.12 Combobox value-text / {tname}] NEGATIVE CONTROL: \
                         an EMPTY-text + empty-placeholder Combobox rendered a \
                         2-cluster value-text band (contrast {ratio:.2}:1) where \
                         NO glyph should paint. Either the empty-branch guard \
                         (combobox.rs:894 `if !display_text.is_empty()`) was \
                         bypassed, or the band samples chrome/border rather than \
                         the value-text glyph — which would make the ENGAGED \
                         arm's contrast a non-witness."
                    ),
                    Err(e) => panic!(
                        "[P4.12 Combobox value-text / {tname}] NEGATIVE CONTROL: \
                         contrast helper failed unexpectedly: {e}"
                    ),
                }
            }
        });
    });
}
