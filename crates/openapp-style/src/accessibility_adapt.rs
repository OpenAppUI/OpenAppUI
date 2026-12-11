//! [`Theme::adapted_for_accessibility`] — the rendering consumer for the
//! OS `increase_contrast` / `reduce_transparency` accessibility
//! preferences (the deferral-audit closure: the two flags were plumbed
//! end-to-end into [`crate::AccessibilityPreferences`] but nothing
//! rendered differently).
//!
//! # Where it runs (ingestion edge)
//!
//! The production caller is the widget runtime's `subscribe_theme`
//! ingestion effect: every incoming app [`Theme`] is passed through
//! this transform (with the live
//! [`AccessibilityPreferences::signal`] value) BEFORE the
//! per-window cascade write. Since CARD B1 a [`Theme`] is TOKENS ONLY, so
//! the transform mutates the token ROLES; every widget's default
//! appearance is a pure function of those roles, resolved on read by
//! [`crate::defaults`], so the adaptation reaches the widgets by
//! construction.
//!
//! # What the two flags do
//!
//! - **`increase_contrast`** — when `chosen_system_colors` is present,
//!   honor its window, button, and highlight RGB pairs without further color
//!   strengthening. With no chosen palette, use portable role strengthening:
//!   `background`/`surface` snap to the mode's extreme (light → white,
//!   dark → black), `on_background` and every fill role's `on_*` ink snap
//!   to their nearest pole, and every FILL role (`primary`, `secondary`,
//!   `error`, `success`, `warning`, `info`) is strengthened toward the pole
//!   OPPOSITE its OWN `on_*` ink until that ink reaches AAA (≥ 7.0) on it.
//!   `on_background_muted` (no fill of its own) is strengthened against the
//!   snapped backdrop to the enhanced level (≥ 7.0; AA alone would
//!   leave the stock light muted ink at 5.07:1). The two LINE inks move
//!   one WCAG bar up: the rule (a line between things) to 3:1,
//!   the border / handle (a control's silhouette, a part of a control) to
//!   4.5:1 — each the smallest `on_background` alpha clearing its bar on every
//!   adapted ground (`Theme::lines`). The focus ring is at least 3 logical
//!   pixels wide (one wider than stock; a floor, so the transform stays
//!   idempotent), and its colour is derived against the adapted grounds. The
//!   default packs
//!   then read the strengthened roles: the button packs derive their
//!   accent fill from `primary`/`error`/`on_primary`, and the text field
//!   reads `surface`/`on_background` — so both reach the AAA bar by
//!   construction. The two EDITOR reading surfaces
//!   ([`crate::defaults::code_area`] / `rich_doc_area`) read the same
//!   `surface`/`on_background`, so they reach the poles
//!   by construction as well — the two surfaces where
//!   the app's text actually lives, with no prefs argument.
//! - **`reduce_transparency`** — every partially-transparent (`0 < alpha
//!   < 255`) role color becomes fully opaque, so every RESTING widget
//!   surface (which derives from a role or from an already-opaque baked
//!   constant) is opaque too. Two deliberate exclusions: `alpha == 0`
//!   colors are "no fill at all" (untouched), and the pseudo-state
//!   overlay washes (hover/active/disabled, highlighted menu rows) are
//!   compositing AFFORDANCES resolved from a separate slot — macOS
//!   "Reduce transparency" makes vibrant surfaces opaque; it does not
//!   remove state feedback.
//!
//! # Totality (defensive contract)
//!
//! The transform is total: no panics, no unbounded loops (the accent
//! strengthening is a bounded blend with a guaranteed-terminating
//! snap-to-pole fallback), and hostile role colors (e.g. accent ==
//! label) still produce a readable ≥ 7.0 result in the portable fallback,
//! because `on_primary` snaps to a pole first. Chosen OS colors are preserved
//! exactly; their contrast is the user's choice. Identity when both flags are off, and
//! idempotent on already-adapted themes.

use openapp_paint::Color;

use crate::accessibility::AccessibilityPreferences;
use crate::contrast::seek_contrast;
use crate::theme::Theme;

/// WCAG 2.1 AAA normal-text contrast floor — the high-contrast mode's
/// target for on-accent labels and the pinned minimum for default text.
const HIGH_CONTRAST_TARGET: f64 = 7.0;

/// Forced backdrops use the complement of their most readable ink pole.
pub(crate) fn forced_backdrop(color: Color) -> Color {
    Color::from_rgba_u32(color.pole().to_rgba_u32() ^ 0xFFFF_FF00)
}

/// Strengthen an accent fill toward the pole opposite `label` until the
/// WCAG ratio of `label`-on-fill reaches [`HIGH_CONTRAST_TARGET`].
///
/// Bounded: at most 64 blend steps (comfortably past the ~21 steps the
/// worst legitimate start needs), then a guaranteed-terminating
/// snap-to-pole fallback. Because the production caller snaps `label`
/// to a pole FIRST, the fallback's pole-vs-pole ratio is 21:1 — the
/// target is always achievable.
pub(crate) fn strengthen_accent_for_label(fill: Color, label: Color) -> Color {
    strengthen_against(fill, label, HIGH_CONTRAST_TARGET)
}

/// Blend `color` toward the pole OPPOSITE `against` until their WCAG ratio
/// reaches `target`. Same bounded walk + terminal snap as
/// [`strengthen_accent_for_label`] (total on hostile input).
pub(crate) fn strengthen_against(color: Color, against: Color, target: f64) -> Color {
    seek_contrast(color, (against).pole(), &[against], target)
}

/// Floor for [`crate::WashScale::hover`] under increase-contrast (~16 %, the
/// stock PRESS strength — a hover has to be as legible as a press is normally).
const HIGH_CONTRAST_HOVER_WASH_ALPHA: u8 = 40;
/// Floor for [`crate::WashScale::pressed`] under increase-contrast (~25 %).
const HIGH_CONTRAST_PRESSED_WASH_ALPHA: u8 = 64;
// The disabled / muted floors are DERIVED constants in `crate::defaults`
// (`HIGH_CONTRAST_DISABLED_OPACITY`, `HIGH_CONTRAST_MUTED_OPACITY`, card
// `w3-03`) — the guessed 0.7 / 0.85 are gone.
use crate::stock_literals::{HIGH_CONTRAST_DISABLED_OPACITY, HIGH_CONTRAST_MUTED_OPACITY};

/// The increase-contrast focus-ring width floor: one logical pixel wider than
/// the stock ring ([`crate::FocusRing::baseline`]).
const HIGH_CONTRAST_FOCUS_RING_WIDTH: f32 = 3.0;

/// The enhanced text bar (WCAG 1.4.6) — the bar `on_background_muted` is
/// strengthened to against the snapped backdrop (under increase-contrast
/// every TEXT role reaches the enhanced level).
const MUTED_TEXT_TARGET: f64 = HIGH_CONTRAST_TARGET;

/// `reduce_transparency` color rule: a PARTIALLY transparent color
/// (`0 < alpha < 255`) becomes fully opaque; `alpha == 0` ("no fill at
/// all" — e.g. the toolbar's transparent resting fill) and already-
/// opaque colors pass through untouched.
pub(crate) fn opacify_color(c: Color) -> Color {
    if c.a() > 0 && c.a() < 0xFF {
        c.with_alpha(0xFF)
    } else {
        c
    }
}

// ── The bespoke increase-contrast rules the `theme_tokens!` table NAMES ────────
// (card w3-26). Each writes ONE token; a rule no line names never runs.

/// `background` — the forced-colour backdrop pole (by the authoritative mode).
pub(crate) fn pole_background(t: &mut Theme, backdrop: Color) {
    t.background = backdrop;
}

/// `surface` — the backdrop pole too (an elevated pane reads as the page).
pub(crate) fn pole_surface(t: &mut Theme, backdrop: Color) {
    t.surface = backdrop;
}

/// `on_background` — the opposite pole of the backdrop.
pub(crate) fn pole_on_background(t: &mut Theme, backdrop: Color) {
    t.on_background = (backdrop).pole();
}

/// `selection` — ALSO a state graphic: re-checked against the
/// pole backdrop by the same walk `ThemeSpec` derives it with; the pair it
/// reached (its `pair` rule ran first) keeps winning if no colour clears both
/// bars.
pub(crate) fn derive_selection_graphic(t: &mut Theme, backdrop: Color) {
    t.selection = crate::contrast::derive_selection_fill(
        t.selection,
        t.on_selection,
        t.on_background,
        backdrop,
        backdrop,
        HIGH_CONTRAST_TARGET,
    );
}

/// `on_background_muted` — strengthened against the pole backdrop.
pub(crate) fn derive_muted_ink(t: &mut Theme, backdrop: Color) {
    t.on_background_muted = strengthen_against(t.on_background_muted, backdrop, MUTED_TEXT_TARGET);
}

// ── The VALUE rules the `theme_tokens!` table NAMES (card w3-26) ────────────
// Increase-contrast FLOORS and the reduce-motion collapse. Each writes ONE
// token; a rule no line names never runs. A floor is idempotent: a theme that
// already sits above it keeps its own value.

/// `focus_ring` — a heavier ring: at least `HIGH_CONTRAST_FOCUS_RING_WIDTH`
/// (the ring colour already follows the strengthened `primary`). A non-finite
/// width is left for the ring to harden to "none".
pub(crate) fn floor_focus_ring_width(t: &mut Theme) {
    if t.focus_ring.width.is_finite() {
        t.focus_ring.width = t.focus_ring.width.max(HIGH_CONTRAST_FOCUS_RING_WIDTH);
    }
}

/// `wash` — heavier STATE LAYERS: a 9 % hover wash is a
/// deliberately quiet cue, and under increase-contrast a quiet cue is the
/// wrong answer, so each alpha takes a floor.
pub(crate) fn floor_wash(t: &mut Theme) {
    t.wash.hover = t.wash.hover.max(HIGH_CONTRAST_HOVER_WASH_ALPHA);
    t.wash.pressed = t.wash.pressed.max(HIGH_CONTRAST_PRESSED_WASH_ALPHA);
}

/// `disabled_opacity` — a LEGIBLE disabled dim. (`f32::max`
/// also replaces a NaN token.)
pub(crate) fn floor_disabled_opacity(t: &mut Theme) {
    t.disabled_opacity = t.disabled_opacity.max(HIGH_CONTRAST_DISABLED_OPACITY);
}

/// `muted_opacity` — a secondary ink on a brand ground reads stronger too.
pub(crate) fn floor_muted_opacity(t: &mut Theme) {
    t.muted_opacity = t.muted_opacity.max(HIGH_CONTRAST_MUTED_OPACITY);
}

/// The WCAG 1.4.11 bar the RULE ink reaches under increase-contrast:
/// a separator moves one bar up, to the graphic bar.
const HIGH_CONTRAST_RULE_TARGET: f64 = 3.0;
/// The bar the BORDER (and handle) ink reaches under increase-contrast: one bar
/// up from the 1.4.11 graphic bar, to the body-text bar.
const HIGH_CONTRAST_BORDER_TARGET: f64 = Color::AA_TEXT_CONTRAST;

/// The smallest alpha at which `ink` composited over EVERY ground clears
/// `target` against it (the painter's blend, a byte); opaque when no alpha
/// does on some ground.
fn min_alpha_clearing(ink: Color, grounds: &[Color], target: f64) -> u8 {
    grounds
        .iter()
        .map(|&g| {
            crate::contrast::min_opacity_clearing(ink, g, target)
                .map_or(0xFF, |o| (o * 255.0).round() as u8)
        })
        .max()
        .unwrap_or(0xFF)
}

/// `lines` — the line inks move one WCAG bar up:
/// the rule to 3:1, the border / handle to 4.5:1, each the SMALLEST alpha of
/// `on_background` that clears its bar on every adapted ground (the window, a
/// surface, a neutral panel) — derived, never a constant. A floor: a theme whose
/// line already sits above it keeps its own weight, so the transform stays
/// idempotent. Each ground counts as it is AND opaque: `reduce_transparency`
/// opacifies the roles AFTER this floor runs, so a translucent ground must not
/// leave a second pass a heavier line to find.
pub(crate) fn floor_lines(t: &mut Theme) {
    let as_is = [t.background, t.surface, t.secondary];
    let grounds: Vec<Color> = as_is
        .iter()
        .copied()
        .chain(as_is.iter().map(|g| g.with_alpha(0xFF)))
        .collect();
    let rule = min_alpha_clearing(t.on_background, &grounds, HIGH_CONTRAST_RULE_TARGET);
    let border = min_alpha_clearing(t.on_background, &grounds, HIGH_CONTRAST_BORDER_TARGET);
    t.lines.rule = t.lines.rule.max(rule);
    t.lines.border = t.lines.border.max(border);
}

/// `motion` — reduce motion collapses the scale to `instant`:
/// every role reads `0`, so every transition ends in the frame it starts. (A
/// dwell — a wait, not a transition — is not on the scale and is not touched.)
pub(crate) fn instant_motion(t: &mut Theme) {
    t.motion = crate::MotionScale::instant();
}

impl Theme {
    /// Return this theme adapted to the given OS accessibility
    /// preferences (`increase_contrast` / `reduce_transparency` — the
    /// other two fields are consumed elsewhere: `text_scale` by the
    /// font cascade, `reduce_motion` by `Animated<T>`).
    ///
    /// Identity (a plain clone) when both flags are off. See the
    /// module rustdoc for the exact per-flag semantics, the
    /// re-derivation guarantee, and the totality contract.
    #[must_use = "returns the adapted theme; the receiver is unchanged"]
    pub fn adapted_for_accessibility(&self, prefs: &AccessibilityPreferences) -> Theme {
        let mut t = self.clone();

        if prefs.increase_contrast {
            if let Some(colors) = prefs.chosen_system_colors {
                // The OS palette is authoritative: do not replace these colors
                // with generic black/white poles or re-derived selection colors.
                crate::theme_tokens::adapt_roles_for_system_colors(&mut t, &colors);
            } else {
                // PALETTE-EXEMPT: portable forced-color poles (spec-fixed black/white).
                let backdrop = if t.is_dark {
                    Color::rgb(0x00, 0x00, 0x00)
                } else {
                    Color::rgb(0xFF, 0xFF, 0xFF)
                };
                crate::theme_tokens::adapt_roles_for_contrast(&mut t, backdrop);
            }
            // Then the VALUE floors their lines name (focus-ring width, wash,
            // disabled dim, muted ink — the functions above this impl).
            crate::theme_tokens::adapt_values_for_contrast(&mut t);

            // CARD B1 — `Theme` is TOKENS ONLY. Adapting the ROLES above is all
            // this transform does now; every widget's default appearance is a
            // pure function of those roles, resolved on read by `crate::defaults`:
            //   * the text field reads the strengthened `surface`/`on_background`
            //     (`defaults::text_field_slots`), preserving chosen window colors
            //     or the portable AAA poles — the `text_field_editor_parity` witness;
            //   * the button packs read the strengthened `primary`/`error`/
            //     `on_primary` (`defaults::button_slots`), so every button surface
            //     reflects the strengthened accent;
            //   * the EDITOR reading surfaces (A2-06 — `defaults::code_area` /
            //     `rich_doc_area`) read the same strengthened `surface` /
            //     `on_background` since card w3-04, preserving the same chosen
            //     window colors or portable poles (no private preference adapter).
        }

        if prefs.reduce_transparency {
            // Role colors (window/panel surfaces + inks). Every RESTING widget
            // surface derives from these (or from an already-opaque baked
            // constant), so opacifying the roles is what reaches the packs —
            // the state-overlay washes (hover / active / disabled / highlight)
            // are affordances and are deliberately left translucent.
            // Card w3-26 — each role line's `transparency` rule (`opacify` for
            // every role today).
            crate::theme_tokens::adapt_roles_for_transparency(&mut t);
        }

        // Card `w3-25` — reduce motion collapses the motion scale to
        // `instant` HERE, the ONE place — by the rule the `motion` line of the
        // `theme_tokens!` table names (card w3-26; was written out here).
        if prefs.reduce_motion {
            crate::theme_tokens::adapt_values_for_motion(&mut t);
        }

        t
    }
}

#[cfg(test)]
mod tests {
    //! Unit tests for the pure color/paint helpers. The behavioral
    //! theme-level witnesses live in
    //! `tests/behav_theme_accessibility_adapt.rs`; the ingestion-edge
    //! seam lives in openapp-widget.

    use super::*;

    #[test]
    fn snap_and_opposite_poles_partition_by_luminance() {
        let white = Color::rgb(0xFF, 0xFF, 0xFF);
        let black = Color::rgb(0x00, 0x00, 0x00);
        assert_eq!(forced_backdrop(white), white);
        assert_eq!(forced_backdrop(black), black);
        assert_eq!((white).pole(), black);
        assert_eq!((black).pole(), white);
        // A light pastel snaps light; a deep navy snaps dark.
        assert_eq!(forced_backdrop(Color::rgb(0xEE, 0xEE, 0xF5)), white);
        assert_eq!(forced_backdrop(Color::rgb(0x10, 0x20, 0x40)), black);
    }

    #[test]
    fn strengthen_accent_reaches_target_and_terminates_on_hostile_input() {
        let white = Color::rgb(0xFF, 0xFF, 0xFF);
        // The real light-mode case: system blue vs white label (~3.2:1
        // before; must reach >= 7.0 after).
        let strengthened = strengthen_accent_for_label(Color::rgb(0x00, 0x7A, 0xFF), white);
        assert!(
            (white).contrast_against(strengthened) >= HIGH_CONTRAST_TARGET,
            "system blue must strengthen to >= 7.0 vs its white label; got {:.2}",
            (white).contrast_against(strengthened)
        );
        // Hostile: fill == label (zero contrast start) still terminates
        // at the target.
        let hostile = strengthen_accent_for_label(white, white);
        assert!(
            (white).contrast_against(hostile) >= HIGH_CONTRAST_TARGET,
            "fill==label must still strengthen to >= 7.0; got {:.2}",
            (white).contrast_against(hostile)
        );
        // Already-strong fills pass through unchanged (no gratuitous
        // brand drift).
        let already = Color::rgb(0x00, 0x20, 0x60);
        assert_eq!(strengthen_accent_for_label(already, white), already);
    }

    #[test]
    fn opacify_rules_partial_alpha_only() {
        // Partial alpha → opaque.
        assert_eq!(opacify_color(Color::rgba(0x10, 0x20, 0x30, 0x80)).a(), 0xFF);
        // alpha == 0 is "no fill at all" — untouched.
        assert_eq!(opacify_color(Color::rgba(0x10, 0x20, 0x30, 0x00)).a(), 0x00);
        // Already opaque — untouched (bytes identical).
        let opaque = Color::rgba(0x10, 0x20, 0x30, 0xFF);
        assert_eq!(opacify_color(opaque), opaque);
    }
}
