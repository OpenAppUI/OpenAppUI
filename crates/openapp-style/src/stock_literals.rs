//! **The stock pack's literal knobs.**
//!
//! Every constant here is a VALUE the stock [`crate::defaults`] packs are written
//! against — an alpha, a contrast target, a hairline width, a row height, an
//! opacity — that no theme token carries yet. They used to be `pub const`s inside
//! `defaults`, and `openapp` re-exports that module whole, so each one was an
//! app-nameable number frozen outside the theme. This module is NOT re-exported
//! by the umbrella: `openapp_style::stock_literals::X` is a sub-crate path the
//! workspace's own crates and tests read, not API. Each entry is a value
//! meant to retire into a theme token or a resolved result.

use openapp_paint::Color;

/// Alpha of the Soft chip's muted fill over the page.
pub const CHIP_SOFT_ALPHA: u8 = 0x50;

/// **The closed-field row at Body**: the
/// stock height of every closed field — TextField, RichTextField, DatePicker,
/// TimePicker, Dropdown, Combobox, NumberField — when its text is the Body
/// line. A larger line grows the row by exactly the line's growth; a smaller
/// one never shrinks it (`openapp-widgets` `field_chrome::row_height`, the one
/// row function).
pub const CLOSED_FIELD_ROW: f32 = 28.0;

/// Default text-editor border reservation; palette colors do not change its width.
pub const TEXT_FIELD_BORDER_WIDTH: f32 = 1.0;

/// Alpha of THE modal scrim — [`crate::defaults::scrim`] is the dialog elevation's shadow tone
/// at this alpha (~50 %, the modal dialog's value: the most-seen scrim).
pub const SCRIM_ALPHA: u8 = 0x80;

/// Alpha of THE find band — [`crate::defaults::find_highlight`] is `warning` at this alpha.
/// ONE value in both modes: the hue is the role, so a per-mode alpha would be
/// a mode switch again. The glyph ink stays ≥ 4.5:1 over the composited band
/// on the stock surfaces (light ≈ 15:1, dark ≈ 5.7:1).
pub const FIND_HIGHLIGHT_ALPHA: u8 = 0x70;

/// The contrast [`crate::defaults::graphic_on`] reaches against its ground (WCAG 1.4.11).
pub const GRAPHIC_CONTRAST: f64 = Color::AA_GRAPHIC_CONTRAST;

/// The shared nominal pair target calibrated against the 11px count-5 gate.
/// The historical Windows DirectWrite/bundled-Noto probe rendered the previous
/// stock seek result (6.014 nominal) at 4.414; the next seeker step rendered at
/// 4.754. The common 6.1 target applies to every host, preserving one palette.
/// This is a count-5 calibration, not a guarantee for arbitrary glyphs or brands;
/// merged-source rendered checks and other-host goldens still need validation.
pub const BADGE_GLYPH_CONTRAST: f64 = 6.1;

/// The contrast a stock theme's disabled BODY INK keeps over its surface
/// (the `T = 3.0` column of the
/// disabled sheet — light 0.418, dark 0.344). NOMINAL, as the picked column
/// was solved. [`crate::Theme::derived_disabled_opacity`] solves the opacity for it.
pub const DISABLED_TARGET_CONTRAST: f64 = Color::AA_GRAPHIC_CONTRAST;

/// Increase-contrast FLOOR of [`crate::Theme::disabled_opacity`] —
/// DERIVED, not chosen: the smallest layer opacity at which EVERY stock
/// theme's disabled BODY INK, under increase contrast (the pole surface and
/// ink), RENDERS at 3:1 on its surface — the solver
/// [`crate::contrast::min_opacity_clearing`] at
/// [`crate::contrast::disabled_text_nominal_target`] (the rendered 3:1 bar,
/// calibrated per ink polarity). WCAG exempts disabled controls from 1.4.3;
/// 3:1 is the house bar under increase contrast. The control's FRAME is
/// EXCLUDED on purpose: a disabled border is a non-text graphic 1.4.11 also
/// exempts, and a frame bar (the border is `on_background` @ 0x73, 3.37:1)
/// would force ≈ 0.93 — "increase contrast" would mean "not disabled-looking",
/// which defeats the state. Re-derived by
/// `conf_stock_theme_role_contrast::every_increase_contrast_floor_is_its_derivation`.
///
/// Solved (2026-09-24): light 136 / 255 (a black label on white loses ~30 %
/// to antialiasing), dark and graphite 99 / 255 — the floor is the maximum,
/// `136 / 255 ≈ 0.533` (the guessed 0.7 dimmed less than compliance needs).
pub const HIGH_CONTRAST_DISABLED_OPACITY: f32 = 136.0 / 255.0;

/// Increase-contrast FLOOR of [`crate::Theme::muted_opacity`] —
/// DERIVED: the smallest opacity at which [`crate::defaults::muted_ink`] on EVERY ground it can
/// sit on (each brand, status and selection fill of every stock theme under
/// increase contrast) RENDERS at 4.5:1 — the solver at
/// [`crate::contrast::selection_pair_nominal_target`] (the rendered 4.5:1 bar,
/// calibrated per ink polarity). On the page grounds the muted ROLE itself
/// carries the bar (pinned by the same arm). Re-derived by
/// `conf_stock_theme_role_contrast::every_increase_contrast_floor_is_its_derivation`.
///
/// Solved (2026-09-24), the maximum over light / dark / graphite × every
/// ground: the `error` ground, `216 / 255 ≈ 0.847` (Primary / Selection
/// ≈ 0.82, Success 0.76, Warning 0.74, Secondary 0.60–0.65, Info 0.57) — the
/// guessed 0.85 was one byte high. Linux's rasterizer compensation raises
/// the pair target; re-derived on 2026-10-06, its maximum is the success
/// ground at `242 / 255 ≈ 0.949`. Historical Windows-only targets derived
/// `228 / 255`, but do not lower the shared floor. The exact derivation witness
/// continues to pin the opacity against the shared pair targets.
pub const HIGH_CONTRAST_MUTED_OPACITY: f32 = 242.0 / 255.0;

/// The stock text caret width in logical px:
/// the light and dark themes' [`crate::Theme::caret_width`] — the macOS insertion
/// point at 1×.
pub const STOCK_CARET_WIDTH: f32 = 1.0;

/// The stock value of [`crate::Theme::muted_opacity`] — `0.65`, the
/// owner's pick from sheet 2 (2026-09-24; the proposal was 0.55, the strength
/// the `on_background_muted` role has against its own grounds, with 0.45 and
/// 0.65 beside it).
pub const STOCK_MUTED_OPACITY: f32 = 0.65;

/// The contrast an [`crate::defaults::accent_ink`] clears against its ground — WCAG AA body
/// text.
pub const ACCENT_INK_TARGET: f64 = Color::AA_TEXT_CONTRAST;

/// Alpha of the quiet (inactive) selection fill — `on_background` at this
/// strength over the collection's ground (light #DEDEDF on the page, 1.23:1;
/// dark #333333, 1.32:1; a `secondary` fill would be 1.06:1 in light).
pub const SELECTION_INACTIVE_ALPHA: u8 = 0x18;

// Heat 3 / U5-11 B — The row hover is
// `defaults::row_hover_alpha(theme)`: half the theme's hover wash, guarded
// below the quiet selection (pinned rendered by
// `a_hovered_row_is_fainter_than_a_quietly_selected_row` and conf_8's
// `conf_h3_u511b_row_hover_follows_the_wash`).

/// The maximum fraction of its indicator alpha a stock progress track shows
/// a whisper of the fill that stays legible on any surface
/// (a track in the page's background vanished on a same-coloured panel)
/// without competing with the fill.
pub const PROGRESS_TRACK_FRACTION: f32 = 0.18;

/// Alpha of a `CalendarView`'s today mark — the `primary` role
/// at ≈ 10 %: a faint, distinct identity under the opaque selection mark.
pub const CALENDAR_TODAY_FILL_ALPHA: u8 = 0x1A;

/// Alpha of a removable chip's dismiss disc — the chip
/// ground's own ink at this strength: a RESTING tint behind the `×` (a wash is
/// a state; this is not).
pub const CHIP_DISMISS_FILL_ALPHA: u8 = 0x30;

/// Alpha of a `NotificationBanner`'s action pill fill — the
/// severity band's own ink at this strength reads as a tappable chip over the
/// band rather than a hard block.
pub const BANNER_ACTION_FILL_ALPHA: u8 = 0x22;

/// Alpha of [`crate::defaults::text_selection`] — the `selection` role at ≈ 30 %, light enough
/// that the text ink (drawn OVER it, unchanged) keeps its contrast.
pub const TEXT_SELECTION_ALPHA: u8 = 0x4D;

/// Alpha of a selected sheet cell's fill ([`crate::defaults::sheet_cell_slots`]'s `selected`
/// rung) — SheetView's own lighter selection (owner ruling 2026-08-03: a cell
/// range reads heavier than a text run, so each cell is lighter).
pub const CELL_SELECTION_ALPHA: u8 = 0x22;

/// How far [`crate::defaults::raised_surface`] lifts a surface that is not already lighter
/// than the track it sits on — toward the ink pole, one fixed step.
pub const RAISED_SURFACE_LIFT: f32 = 0.261;

/// Alpha of the scroll TRACK ink — [`crate::defaults::scroll_track`] is `on_background` at this
/// alpha: a faint strip that shows the scroll extent.
pub const SCROLL_TRACK_ALPHA: u8 = 0x0F;

/// Alpha of THE scroll THUMB ink — [`crate::defaults::scroll_thumb`] is `on_background` at this
/// alpha. **Do not lighten it:** a thumb is an interactive affordance, so it
/// clears 3:1 against what it is painted over — the [`crate::defaults::scroll_track`] strip on
/// the background / surface / secondary. Over the track at the stock themes:
///
/// | alpha | light | dark | devtools_graphite |
/// |---|---|---|---|
/// | `0x66` (the retired ScrollArea thumb) | 2.76 / 2.80 / 2.75 | 3.59 / 3.30 / 2.96 | 3.60 / 3.35 / 2.81 |
/// | `0x6E` | ≥ 3.00 | ≥ 3.00 | ≥ 3.00 |
/// | **`0x78`** | **3.47 / 3.51 / 3.42** | **4.38 / 3.96 / 3.48** | **4.46 / 4.10 / 3.28** |
///
/// `0x6E` is the floor over the track, `0x78` the margin. Pinned (over the
/// track) by `conf_stock_theme_role_contrast`.
pub const SCROLL_THUMB_ALPHA: u8 = 0x78;

/// Alpha of the tooltip bubble fill — [`crate::defaults::tooltip_fill`] is `on_background` at
/// this alpha: near-opaque, so the bubble reads as one solid chip.
pub const TOOLTIP_FILL_ALPHA: u8 = 0xF2;

/// The token-driven default menu-panel [`crate::Style`] — the [`crate::defaults::rule`] ink border (a
/// shadowed panel's frame is decorative), the [`crate::RadiusScale::lg`]
/// corner, and the drop shadow read from the `elevation.menu` TOKEN. `background` stays `None` so the panel keeps
/// routing the cascaded surface through the opaque legibility floor. Byte-
/// identical to the retired `MenuTheme::{light,dark}` `panel` slot at the stock
/// token set (`elevation.menu == MENU_PANEL_SHADOW`).
pub const MENU_PANEL_BORDER_WIDTH: f32 = 1.0;

/// The minimum contrast (WCAG ratio) of the focus ring against EVERY ground a
/// control sits on or against — the WCAG 1.4.11 non-text-contrast bar for a
/// graphic.
pub const FOCUS_RING_MIN_CONTRAST: f64 = Color::AA_GRAPHIC_CONTRAST;

/// The form-field band in body ems: a comfortable single-line entry ≈ 24
/// average characters of body text.
pub const FORM_FIELD_BAND_EM: f32 = 16.0;
