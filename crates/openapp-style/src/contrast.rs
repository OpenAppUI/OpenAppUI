//! **P4-theme-fix3 Sub-B — WCAG 2.1 contrast ratio computation.**
//!
//! Pins the user-visible defect closure for the theme-cascade-
//! stabilization mini-wave. The pre-fix3 mechanism witness was a
//! 1.53:1 contrast ratio (BLACK text on dark grey window background)
//! — well below the WCAG 2.1 AA floor of 4.5:1 for normal text. The
//! Sub-B WCAG-AA ship-gate tests use [`Color::contrast_against`] to
//! pin the post-fix3 contrast at >= 4.5:1.
//!
//! # Formula (WCAG 2.1 success criterion 1.4.3)
//!
//! ```text
//!     relative_luminance(srgb) =
//!         0.2126 * linearize(R) + 0.7152 * linearize(G) + 0.0722 * linearize(B)
//!
//!     where linearize(c8) =
//!         let c = c8 as f64 / 255.0;
//!         if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
//!
//!     contrast_ratio(L1, L2) =
//!         (max(L1, L2) + 0.05) / (min(L1, L2) + 0.05)
//! ```
//!
//! Result range: [1.0, 21.0]. WCAG AA normal text requires >= 4.5;
//! large text >= 3.0; UI components + graphical objects >= 3.0.
//! WCAG AAA normal text requires >= 7.0.
//!
//! # Production callers
//!
//! - `crates/openapp-widget/tests/seam_14/seam_p4_theme_fix3_widget_app_default_meets_wcag_aa_in_dark_mode.rs`
//!   — the load-bearing WCAG-AA ship-gate test (Sub-B). Asserts
//!   `text_color.contrast_against(bg_color) >= 4.5` after the
//!   default-flip lands.
//! - `crates/openapp-widget/tests/seam_14/seam_p4_theme_fix3_widget_app_default_meets_wcag_aa_in_dark_mode.rs`
//!   (light-mode arm) — symmetric pin that guards against the fix
//!   overcorrecting.
//!
//! Alpha channels are ignored (WCAG is defined over opaque foreground
//! over opaque background — the ship-gate's text+bg sampling uses
//! pre-composited pixels, so any alpha contribution is already
//! resolved into the RGB values).

use openapp_paint::Color;

/// **THE contrast-seeking walk** — the smallest step of `color` toward
/// `toward` that reaches `target` against EVERY color in `grounds`.
///
/// The walk blends `color` 5% of the remaining distance toward `toward` per
/// step (per channel, rounded; each step is OPAQUE), and stops at the first
/// color whose [`Color::contrast_against`] against every ground is `>= target`.
/// An input that already clears is returned UNCHANGED (alpha included) — the
/// walk only moves a color that needs it.
///
/// Total on any input (NaN target, empty or hostile grounds, a `toward` that
/// cannot reach the bar): at most 64 steps, then `toward` itself if the walk
/// fell short. Callers pass a POLE (black / white) or a max-contrast ink as
/// `toward`, so the fallback is the best available answer.
///
/// **Alpha is IGNORED** in the ratio, as everywhere in this module: a caller
/// whose `color` or grounds are translucent must COMPOSITE them onto their
/// actual ground FIRST and pass the opaque result, or the walk measures a
/// color that is never painted.
///
/// Callers: the focus ring (`defaults::focus_outline`, toward the
/// `on_background` pole against background AND surface) and the
/// increase-contrast role strengthening (toward the pole opposite a fill's
/// ink).
///
/// ```
/// use openapp_paint::Color;
/// use openapp_style::contrast::{seek_contrast};
/// let (bg, surface) = (Color::rgb(0x1E, 0x1E, 0x1E), Color::rgb(0x2C, 0x2C, 0x2E));
/// let blue = Color::rgb(0x00, 0x70, 0xE8);
/// let ring = seek_contrast(blue, Color::rgb(0xFF, 0xFF, 0xFF), &[bg, surface], 3.0);
/// assert!(surface.contrast_against(ring) >= Color::AA_GRAPHIC_CONTRAST);
/// assert_eq!(seek_contrast(ring, Color::rgb(0xFF, 0xFF, 0xFF), &[bg, surface], 3.0), ring);
/// ```
pub fn seek_contrast(mut color: Color, toward: Color, grounds: &[Color], target: f64) -> Color {
    let clears = |c: Color| grounds.iter().all(|g| (*g).contrast_against(c) >= target);
    for _ in 0..64 {
        if clears(color) {
            return color;
        }
        color = color.mix(toward, 0.05).with_alpha(255);
    }
    // Defensive terminal: whatever the (hostile) inputs, land on `toward`
    // rather than looping or under-delivering silently.
    if clears(color) {
        color
    } else {
        toward
    }
}

/// The selection graphic bar: the selected row must read as a state against
/// the ground it sits on (WCAG 1.4.11 non-text contrast).
pub const SELECTION_GRAPHIC_TARGET: f64 = Color::AA_GRAPHIC_CONTRAST;

/// The QUIET resting-fill bar: a
/// resting fill whose only separation from the page is the fill itself (a
/// Breadcrumb segment chip, the unfocused selection) must still read as a
/// shape, ≥ 1.15:1 against the ground it sits on. Not a WCAG bar (it marks
/// no state); the retired grey overlay composited to 1.15:1 on the light page.
pub const QUIET_FILL_TARGET: f64 = 1.15;
/// The NOMINAL ratio a derived selection pair aims at under a LIGHT ink.
/// `on_selection` on `selection` is body text, whose bar is
/// 4.5:1 — but the label is ANTIALIASED, and its rendered glyph pixels average
/// below the nominal ink / fill ratio. Measured on the command palette's
/// selected row (the repository's rendered cluster-mean probe, then 13 px), a
/// white label loses up to 13.5 % over ten hues (worst a neutral grey, ×0.865;
/// the retired dark `#0371E8`: 4.63:1 nominal, 4.05:1 rendered). 5.25 nominal
/// rendered at ≥ 4.57:1 on the original host sweep. Linux's bundled unhinted
/// face renders the stock row at 4.43:1 with that target; its 5.5 nominal
/// compensation retains the rendered 4.5:1 floor. The historical Windows
/// 14px label sweep required 5.65: its 317 stock/brand/hue renders cleared 4.5
/// with a light-ink minimum of 4.506; 5.60 left a red fill at 4.471. The shared
/// target uses the measured worst-host floor everywhere, without host branches.
pub const SELECTION_PAIR_NOMINAL_TARGET_LIGHT_INK: f64 = 5.65;

/// The NOMINAL ratio a derived selection pair aims at under a DARK ink:
/// a black label antialiased into a mid-luminance fill loses
/// far more — up to 33 % (re-measured on the bundled test
/// face every host renders with: ×0.674 near 6.5 nominal, where 29 of 96
/// swept pairs rendered below 4.5:1; ×0.708 on the macOS face it was first
/// calibrated on, 6.5). 6.8 nominal renders at ≥ 4.55:1 on all 144 swept
/// pairs (12 hues × 6 saturation / value rows × the light and dark bases),
/// ≥ 4.74:1 on the original host face. Linux's unhinted rasterizer renders
/// the amber selected row at 4.01:1 with 6.8 and 4.41:1 with 8.0;
/// 9.0 retains the rendered floor across the Linux hue sweep. The historical
/// Windows 14px sweep required 8.45 (minimum 4.506 across its 317 renders;
/// 8.40 left three cases below 4.5). That lower measured requirement does not
/// replace the stronger shared 9.0 target, which applies to every host.
pub const SELECTION_PAIR_NOMINAL_TARGET_DARK_INK: f64 = 9.0;

/// The nominal pair target for `ink` — [`SELECTION_PAIR_NOMINAL_TARGET_LIGHT_INK`]
/// for a light ink, [`SELECTION_PAIR_NOMINAL_TARGET_DARK_INK`] for a dark one
/// (the same pole split the derivation strengthens by) — so a derived
/// selection's RENDERED label clears 4.5:1, the bar the repository probes on
/// pixels.
pub fn selection_pair_nominal_target(ink: Color) -> f64 {
    if ink.pole() == crate::palette::theme_token::NEUTRAL_TEXT_BLACK {
        SELECTION_PAIR_NOMINAL_TARGET_LIGHT_INK
    } else {
        SELECTION_PAIR_NOMINAL_TARGET_DARK_INK
    }
}

/// The NOMINAL ratio a DIMMED label needs under a LIGHT ink for its rendered
/// glyphs to clear 3:1 (the increase-contrast disabled floor).
/// Measured with the rendered cluster-mean probe, 13 px, a white label
/// composited over a black surface: rendered 2.93 at 3.24 nominal, 3.07 at
/// 3.39 (×0.906); 3.45 keeps a margin.
pub const DISABLED_TEXT_NOMINAL_TARGET_LIGHT_INK: f64 = 3.45;

/// The NOMINAL ratio a DIMMED label needs under a DARK ink for its rendered
/// glyphs to clear 3:1: a black label composited over a white surface loses
/// far more — rendered 2.93 at 4.12, 3.01 at 4.29, 3.13 at 4.48 (×0.70), and
/// not monotonically in between — so 4.45.
pub const DISABLED_TEXT_NOMINAL_TARGET_DARK_INK: f64 = 4.45;

/// The nominal target for a dimmed label under `ink` to render at 3:1 — by
/// the same pole split as [`selection_pair_nominal_target`].
pub fn disabled_text_nominal_target(ink: Color) -> f64 {
    if ink.pole() == crate::palette::theme_token::NEUTRAL_TEXT_BLACK {
        DISABLED_TEXT_NOMINAL_TARGET_LIGHT_INK
    } else {
        DISABLED_TEXT_NOMINAL_TARGET_DARK_INK
    }
}

/// **The opacity solver** — the smallest layer opacity
/// (`a / 255`, a byte as the painter composites) at which `ink` composited
/// over `ground` clears `target` against `ground`; `None` when even full
/// strength does not. The one shape behind the stock disabled token and both
/// increase-contrast floors.
pub fn min_opacity_clearing(ink: Color, ground: Color, target: f64) -> Option<f32> {
    (0..=255u8)
        .find(|&a| ((ink).with_alpha(a).over(ground)).contrast_against(ground) >= target)
        .map(|a| f32::from(a) / 255.0)
}

/// Derive the SELECTION fill from `primary`: the SMALLEST step
/// of `primary` toward `toward` (the ink of the grounds, `on_background`) that
/// clears 3:1 against `background` AND `surface` while `ink` still clears
/// `pair_target` on it. The walk is fine (1/256 of the distance per step),
/// because the window that clears both bars can be a few luminance hundredths
/// wide.
///
/// When no colour on the walk clears both, the PAIR wins (the row's own ink
/// change still marks the state) and the shortfall is reported: the fill is
/// `primary` itself when it clears the pair, else `primary` strengthened for
/// `ink` (the smallest step that does). Neither moves a fill that already
/// answers, which is what keeps the derivation idempotent.
///
/// `pair_target` is [`selection_pair_nominal_target`] for a theme and the
/// increase-contrast text target under that preference, so the re-check never
/// trades the strengthened pair back down. Idempotent: a fill this returned is
/// returned unchanged.
pub(crate) fn derive_selection_fill(
    primary: Color,
    ink: Color,
    toward: Color,
    background: Color,
    surface: Color,
    pair_target: f64,
) -> Color {
    let graphic = |c: Color| {
        (c).contrast_against(background)
            .min((c).contrast_against(surface))
    };
    let pair = |c: Color| (ink).contrast_against(c);
    let lerp = |t: f32| primary.mix(toward, t).with_alpha(255);
    for k in 0..=256u16 {
        let c = if k == 0 {
            primary
        } else {
            lerp(f32::from(k) / 256.0)
        };
        if pair(c) >= pair_target && graphic(c) >= SELECTION_GRAPHIC_TARGET {
            return c;
        }
    }
    let pole = ink.pole();
    // The graphic bar is given up here; `ThemeSpec::diagnostics` reports it
    // off the resolved fill.
    seek_contrast(primary, pole, &[ink], pair_target)
}

#[cfg(test)]
mod tests {
    #[test]
    fn selection_calibration_uses_shared_worst_host_targets_and_both_ink_poles() {
        // Historical measured requirements; the common contract takes the maximum.
        let measured: [(f64, f64); 3] = [(5.25, 6.8), (5.5, 9.0), (5.65, 8.45)];
        let light = measured.iter().map(|pair| pair.0).fold(0.0_f64, f64::max);
        let dark = measured.iter().map(|pair| pair.1).fold(0.0_f64, f64::max);
        assert_eq!(super::SELECTION_PAIR_NOMINAL_TARGET_LIGHT_INK, light);
        assert_eq!(super::SELECTION_PAIR_NOMINAL_TARGET_DARK_INK, dark);
        assert_eq!(
            super::selection_pair_nominal_target(Color::rgb(255, 255, 255)),
            light
        );
        assert_eq!(
            super::selection_pair_nominal_target(Color::rgb(0, 0, 0)),
            dark
        );
    }

    use super::*;

    /// WCAG-canonical anchor: black-on-white = exactly 21:1.
    #[test]
    fn black_on_white_is_21_to_1() {
        let r = (Color::rgb(0, 0, 0)).contrast_against(Color::rgb(255, 255, 255));
        assert!(
            (r - 21.0).abs() < 0.001,
            "WCAG canonical: black-on-white MUST = 21.0:1. Got {r}."
        );
    }

    /// Symmetry pin: contrast(a, b) == contrast(b, a).
    #[test]
    fn contrast_is_symmetric() {
        let a = Color::rgb(0x44, 0x55, 0x66);
        let b = Color::rgb(0xAA, 0xBB, 0xCC);
        let ab = (a).contrast_against(b);
        let ba = (b).contrast_against(a);
        assert!(
            (ab - ba).abs() < 1e-9,
            "WCAG contrast MUST be symmetric. {ab} vs {ba}."
        );
    }

    /// Self-contrast = 1.0 (the minimum).
    #[test]
    fn same_color_is_1_to_1() {
        let r = (Color::rgb(0x77, 0x88, 0x99)).contrast_against(Color::rgb(0x77, 0x88, 0x99));
        assert!(
            (r - 1.0).abs() < 1e-9,
            "WCAG self-contrast MUST = 1.0. Got {r}."
        );
    }

    /// **Pre-fix3 mechanism witness (BINDING).** BLACK
    /// (`#000000FF`) on macOS-dark window background
    /// `NEUTRAL_BACKDROP_DARK` (`#1E1E1E`) measures ~1.36:1 — below
    /// the WCAG AA 4.5:1 floor. This pins the pre-fix3 user-visible
    /// defect quantitatively.
    ///
    /// (The 1.53:1 number from an earlier audit was measured against
    /// a slightly different "window grey" approximation; the
    /// canonical `NEUTRAL_BACKDROP_DARK` palette pin lands at ~1.36:1
    /// here. Both numbers are well below WCAG AA — the user-visible
    /// defect closure is the >=4.5:1 threshold, not the exact
    /// pre-fix3 number.)
    #[test]
    fn black_on_neutral_backdrop_dark_is_below_wcag_aa() {
        use crate::palette::{NEUTRAL_BACKDROP_DARK, NEUTRAL_TEXT_BLACK};
        let r = (NEUTRAL_TEXT_BLACK).contrast_against(NEUTRAL_BACKDROP_DARK);
        assert!(
            r < 4.5,
            "Pre-fix3 mechanism witness: BLACK on NEUTRAL_BACKDROP_DARK \
             MUST measure below WCAG AA (4.5:1). Got {r:.2}:1. If this \
             fires GREEN unexpectedly, either (a) the palette pins \
             drifted (NEUTRAL_TEXT_BLACK or NEUTRAL_BACKDROP_DARK \
             changed value), or (b) the WCAG formula implementation \
             is buggy. Both invalidate the user-visible defect \
             quantitative pin."
        );
    }

    /// **Post-fix3 expected contrast (theme-cascade).** WHITE
    /// (`NEUTRAL_SURFACE_WHITE`) on `NEUTRAL_BACKDROP_DARK` — the
    /// dark-theme `on_background` over `background` pairing —
    /// measures >= 4.5:1.
    #[test]
    fn white_on_neutral_backdrop_dark_meets_wcag_aa() {
        use crate::palette::{NEUTRAL_BACKDROP_DARK, NEUTRAL_SURFACE_WHITE};
        let r = (NEUTRAL_SURFACE_WHITE).contrast_against(NEUTRAL_BACKDROP_DARK);
        assert!(
            r >= 4.5,
            "Post-fix3 dark-theme pairing: WHITE on NEUTRAL_BACKDROP_DARK \
             MUST meet WCAG AA (>=4.5:1). Got {r:.2}:1."
        );
    }
}
