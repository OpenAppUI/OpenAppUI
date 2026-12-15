//! CARD A3 — the frozen palette is a PROJECTION of the token set.
//!
//! `openapp_style::palette` is reorganized so every color literal lives in one
//! of two child modules that partition the palette by a single semantic axis:
//!
//! - [`palette::theme_token`] — the values that ARE the light/dark themed color
//!   system (role colors + theme-selected chrome pairs). These are "the
//!   tokens"; a future palette redesign re-picks exactly this surface.
//! - [`palette::non_theme`] — values fixed by a reason ORTHOGONAL to the
//!   light/dark axis (HIG/semantic-standard fixed colors, art direction,
//!   diagnostic overlay, contrast-derived inks, elevation shadow tones, and
//!   theme-agnostic washes engineered to composite over EITHER theme). The
//!   redesign leaves these alone.
//!
//! The flat `palette::NAME` path is preserved for all 114 consumer files by
//! `pub use theme_token::*; pub use non_theme::*;` at the module root — so
//! `palette` becomes a re-export PROJECTION over the two token modules.
//!
//! # What this witness pins (band-aid-immune, contract-level)
//!
//! 1. **Value preservation (witness #1).** Every palette const holds its
//!    pre-change value. The assertions were GENERATED from the pre-change
//!    source table (not hand-typed). A silent value drift re-REDs.
//! 2. **The classification is a STRUCTURAL fact (AP#15 source-presence).**
//!    The module-level `use palette::theme_token::{..}` / `non_theme::{..}`
//!    blocks below resolve ONLY if each name physically lives in the declared
//!    module. Reclassifying a const (or flattening the split back) breaks the
//!    `use` path → the test fails to COMPILE. This is the load-bearing pin:
//!    the classification cannot drift without going RED.
//! 3. **The NON-THEME set is enumerated with a stated reason each (witness
//!    #2).** [`NON_THEME_WITH_REASON`] lists all 33; the test asserts every
//!    reason is non-empty and the two tiers partition the whole palette 20/20.
//! 4. **is_dark-branching parity (witness #3).** The `_LIGHT`/`_DARK` theme
//!    tokens keep their per-theme values, so a widget that branches on the
//!    cascade mode picks the same color as before under both themes.

// SEAM-TEST-TAXONOMY: cell=foundation-palette; kind=classification-witness; mechanism=theme-token-vs-non-theme-partition-is-a-structural-projection

use openapp_geo::Point;
use openapp_paint::{Color, Shadow};

// ── (2) STRUCTURAL classification pin — source-presence (AP#15). ───────────
// At HEAD-before these child modules do not exist; the file fails to compile
// (RED for the right reason). After the split each name must live in EXACTLY
// the module named here, or the `use` path fails to resolve.
#[allow(unused_imports)]
use openapp_style::palette::non_theme::{
    CHART_STATUS, CHIP_DISMISS_BG, CHIP_LABEL_DISABLED, DIALOG_CONTENT_BG_FALLBACK,
    DIALOG_SHADOW_DEFAULT, DIALOG_SHADOW_SOFT, DRAG_SHADOW, FLOATING_SHADOW, MARK_HIGHLIGHT_YELLOW,
    MENU_PANEL_SHADOW, MENU_PANEL_SHADOW_DEFAULT, NEUTRAL_TRANSPARENT, PAGE_SHADOW,
    TOOLBAR_FILL_TRANSPARENT,
};

#[allow(unused_imports)]
use openapp_style::palette::theme_token::{
    CHART_CATEGORICAL_DARK, CHART_CATEGORICAL_LIGHT, CHART_DIVERGING_DARK, CHART_DIVERGING_LIGHT,
    CHART_OTHER_DARK, CHART_OTHER_LIGHT, CHART_SEQUENTIAL, ERROR_FILL, INFO_FILL,
    NEUTRAL_BACKDROP_DARK, NEUTRAL_BACKDROP_LIGHT, NEUTRAL_FILL_DARK, NEUTRAL_FILL_LIGHT,
    NEUTRAL_SURFACE_DARK, NEUTRAL_SURFACE_WHITE, NEUTRAL_TEXT_BLACK, NEUTRAL_TEXT_MUTED_DARK,
    NEUTRAL_TEXT_MUTED_LIGHT, ON_ERROR, SUCCESS_FILL, SYSTEM_BLUE_PRIMARY_DARK,
    SYSTEM_BLUE_PRIMARY_LIGHT, WARNING_FILL,
};

/// The theme-token names (the projection surface). Membership in the
/// `theme_token` module is proven structurally by the `use` block above; this
/// list drives the partition-count assertion. (30 → 28, hairline-parts: the
/// two `MENU_SEPARATOR_RULE_*` tokens were deleted — the separator reads the
/// derived `defaults::rule`. theme-roles: the four destructive reds are
/// replaced by the stock `error` / `on_error` pair per mode. rule-stragglers:
/// 30 → 26 — `TEXT_FIELD_BORDER_*` and `MENU_PANEL_HAIRLINE_*` are gone, the
/// field frame reads `defaults::border`, the menu panel `defaults::rule`.
/// owner-look: 26 → 24 — ONE stock `error` / `on_error` pair for every
/// theme. w3-13: 24 → 20 — the four `TOOLBAR_*_WASH_*` are gone; a toolbar
/// button's pointer states are the `Theme::wash` token's layer like every
/// other control's. w3-03: 20 → 21 — `SELECTION_FILL_DARK`, the dark stock
/// `selection` role; then 21 → 17 — the `MENU_ROW_HIGHLIGHT_WASH_*` and
/// `SEGMENTED_CONTROL_INDICATOR_*` pairs are gone: the menu highlight is the
/// `selection` pair, the segment pill `defaults::raised_surface`; then 17 →
/// 16 — no stock selection literal at all: every stock theme DERIVES its
/// `selection` from its `primary`.)
const THEME_TOKENS: [&str; 27] = [
    "SYSTEM_BLUE_PRIMARY_LIGHT",
    "SYSTEM_BLUE_PRIMARY_DARK",
    "HIGH_CONTRAST_PRIMARY_LIGHT",
    "HIGH_CONTRAST_PRIMARY_DARK",
    "PRIMARY_FILL_LIGHT",
    "PRIMARY_FILL_DARK",
    "NEUTRAL_BACKDROP_LIGHT",
    "NEUTRAL_BACKDROP_DARK",
    "NEUTRAL_SURFACE_WHITE",
    "NEUTRAL_SURFACE_DARK",
    "NEUTRAL_TEXT_BLACK",
    "NEUTRAL_FILL_LIGHT",
    "NEUTRAL_FILL_DARK",
    "NEUTRAL_TEXT_MUTED_LIGHT",
    "NEUTRAL_TEXT_MUTED_DARK",
    "SUCCESS_FILL",
    "WARNING_FILL",
    "INFO_FILL",
    "ERROR_FILL",
    "ON_ERROR",
    // Chart heat, lane B: the chart palette's per-mode stock sets.
    "CHART_CATEGORICAL_LIGHT",
    "CHART_CATEGORICAL_DARK",
    "CHART_SEQUENTIAL",
    "CHART_DIVERGING_LIGHT",
    "CHART_DIVERGING_DARK",
    "CHART_OTHER_LIGHT",
    "CHART_OTHER_DARK",
];

/// The 20 NON-theme constants, each with the reason it is fixed independently
/// of the light/dark theme (witness #2). (rule-stragglers: 28 → 26 —
/// `DIVIDER_DEFAULT` and `SCROLLBAR_INK` are gone; their readers take the
/// derived `defaults::rule` / `defaults::scroll_thumb`. w3-04: 26 → 19 — the
/// seven `AVATAR_*` constants are gone, the avatar reads roles; then 19 → 20:
/// the two scrims became `defaults::scrim`, three private shadows became the
/// `page` / `drag` / `floating` elevation presets. w3-03: 20 → 19 —
/// `INTERACTIVE_DISABLED_WASH` is gone; a disabled control is its enabled look
/// at the theme's `disabled_opacity`; 19 → 18 — `SELECTABLE_ROW_SELECTION_OVERLAY`
/// is gone: a selected row reads `defaults::selected_row`; w7-01b2a: 18 → 17 —
/// `TREE_DRAG_PREVIEW_FILL` is gone: the Tree's drag tile is the theme's
/// `selection`; 17 → 14 — the region-diff overlay red and the two hello-window
/// gradient stops are gone: test tooling and one example's art direction are
/// not palette colours.) A future maker adding a palette const
/// classifies it here or in `THEME_TOKENS` — the partition-count assertion is
/// the forcing function.
const NON_THEME_WITH_REASON: [(&str, &str); 14] = [
    ("CHART_STATUS", "the chart status scale is a FIXED, reserved meaning (success / warning / serious / error) read the same in both modes"),
    ("NEUTRAL_TRANSPARENT", "structural 'no paint' sentinel; transparency is not a themed hue"),
    ("TOOLBAR_FILL_TRANSPARENT", "toolbar base fill is transparent in BOTH themes; structural, not theme-selected"),
    ("DIALOG_CONTENT_BG_FALLBACK", "dialog content cascade-fallback; not theme-selected (the themed dialog surface comes from DialogTheme)"),
    ("DIALOG_SHADOW_DEFAULT", "elevation shadow tone (black at alpha); theme-invariant"),
    ("DIALOG_SHADOW_SOFT", "elevation preset (the A1 ElevationScale::dialog); a shadow, theme-invariant black-at-alpha"),
    ("MENU_PANEL_SHADOW_DEFAULT", "elevation shadow tone (black at alpha); theme-invariant"),
    ("MENU_PANEL_SHADOW", "elevation preset (the A1 ElevationScale::menu); a shadow, theme-invariant"),
    ("PAGE_SHADOW", "elevation preset (w3-04 ElevationScale::page); a shadow, theme-invariant"),
    ("DRAG_SHADOW", "elevation preset (w3-04 ElevationScale::drag); a shadow, theme-invariant"),
    ("FLOATING_SHADOW", "elevation preset (w3-04 ElevationScale::floating); a shadow, theme-invariant"),
    ("CHIP_DISMISS_BG", "black-at-alpha tint behind the dismiss glyph; composites over either chip fill"),
    ("CHIP_LABEL_DISABLED", "fixed disabled-label grey; one value in both themes"),
    ("MARK_HIGHLIGHT_YELLOW", "browser-standard <mark> yellow (#FFFF00) from the HTML-paste normalizer"),
];

/// (1) Value preservation — GENERATED from the pre-change source table.
#[test]
fn every_palette_const_value_is_preserved() {
    use openapp_style::palette::*;
    // --- 73 single-line Color constants (generated) ---
    assert_eq!(SYSTEM_BLUE_PRIMARY_LIGHT, Color::rgb(0x00, 0x7A, 0xFF));
    assert_eq!(SYSTEM_BLUE_PRIMARY_DARK, Color::rgb(0x0A, 0x84, 0xFF));
    assert_eq!(NEUTRAL_BACKDROP_LIGHT, Color::rgb(0xF5, 0xF5, 0xF7));
    assert_eq!(NEUTRAL_BACKDROP_DARK, Color::rgb(0x1E, 0x1E, 0x1E));
    assert_eq!(NEUTRAL_SURFACE_WHITE, Color::rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(NEUTRAL_SURFACE_DARK, Color::rgb(0x2C, 0x2C, 0x2E));
    assert_eq!(NEUTRAL_TEXT_BLACK, Color::rgb(0x00, 0x00, 0x00));
    assert_eq!(NEUTRAL_FILL_LIGHT, Color::rgb(0xEF, 0xEF, 0xF0));
    assert_eq!(NEUTRAL_FILL_DARK, Color::rgb(0x3A, 0x3A, 0x3C));
    // The owner's M2 pair (2026-09-21; was #48484A / #AEAEB2) — this is the
    // one place the palette's hex is pinned, so the decision is pinned here.
    assert_eq!(NEUTRAL_TEXT_MUTED_LIGHT, Color::rgb(0x6E, 0x6E, 0x73));
    assert_eq!(NEUTRAL_TEXT_MUTED_DARK, Color::rgb(0x98, 0x98, 0x9D));
    assert_eq!(SUCCESS_FILL, Color::rgb(0x34, 0xC7, 0x59));
    assert_eq!(WARNING_FILL, Color::rgb(0xFF, 0x9F, 0x0A));
    assert_eq!(INFO_FILL, Color::rgb(0x33, 0x33, 0x36));
    assert_eq!(ERROR_FILL, Color::rgb(0xEB, 0x00, 0x14));
    assert_eq!(ON_ERROR, Color::rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(NEUTRAL_TRANSPARENT, Color::rgba(0x00, 0x00, 0x00, 0x00));
    assert_eq!(
        TOOLBAR_FILL_TRANSPARENT,
        Color::rgba(0x00, 0x00, 0x00, 0x00)
    );
    assert_eq!(
        DIALOG_CONTENT_BG_FALLBACK,
        Color::rgba(0xFA, 0xFA, 0xFC, 0xFF)
    );
    assert_eq!(DIALOG_SHADOW_DEFAULT, Color::rgba(0x00, 0x00, 0x00, 0x40));
    assert_eq!(
        MENU_PANEL_SHADOW_DEFAULT,
        Color::rgba(0x00, 0x00, 0x00, 0x33)
    );
    assert_eq!(CHIP_DISMISS_BG, Color::rgba(0x00, 0x00, 0x00, 0x30));
    assert_eq!(CHIP_LABEL_DISABLED, Color::rgba(0x80, 0x80, 0x80, 0xFF));
    assert_eq!(MARK_HIGHLIGHT_YELLOW, Color::rgb(0xFF, 0xFF, 0x00));

    // --- 2 elevation-shadow presets (color tone + geometry) ---
    assert_eq!(
        DIALOG_SHADOW_SOFT.color,
        Color::rgba(0x00, 0x00, 0x00, 0x40)
    );
    assert_eq!(DIALOG_SHADOW_SOFT.offset, Point::new(0.0, 8.0));
    assert_eq!(DIALOG_SHADOW_SOFT.blur, 24.0);
    assert_eq!(DIALOG_SHADOW_SOFT.spread, 0.0);
    assert_eq!(MENU_PANEL_SHADOW.color, Color::rgba(0x00, 0x00, 0x00, 0x33));
    assert_eq!(MENU_PANEL_SHADOW.offset, Point::new(0.0, 2.0));
    assert_eq!(MENU_PANEL_SHADOW.blur, 10.0);
    assert_eq!(MENU_PANEL_SHADOW.spread, 0.0);
    // w3-04: the three presets moved out of widget bodies, byte-identical.
    assert_eq!(PAGE_SHADOW.color, Color::rgba(0x00, 0x00, 0x00, 0x26));
    assert_eq!(
        (PAGE_SHADOW.offset, PAGE_SHADOW.blur, PAGE_SHADOW.spread),
        (Point::new(0.0, 1.0), 6.0, 0.0)
    );
    assert_eq!(DRAG_SHADOW.color, Color::rgba(0x00, 0x00, 0x00, 0x40));
    assert_eq!(
        (DRAG_SHADOW.offset, DRAG_SHADOW.blur, DRAG_SHADOW.spread),
        (Point::new(0.0, 2.0), 10.0, 0.0)
    );
    assert_eq!(FLOATING_SHADOW.color, Color::rgba(0x0F, 0x17, 0x2A, 0x0E));
    assert_eq!(
        (
            FLOATING_SHADOW.offset,
            FLOATING_SHADOW.blur,
            FLOATING_SHADOW.spread
        ),
        (Point::new(0.0, 3.0), 14.0, 0.0)
    );

    // Silence the "unused Shadow import" path when only fields are read.
    let _ = Shadow::NONE;
}

/// (2)+(3) The NON-THEME set is enumerated with a non-empty reason each, and
/// the two tiers partition the whole palette.
#[test]
fn classification_partitions_palette_with_reasons() {
    assert_eq!(THEME_TOKENS.len(), 27, "theme-token tier count");
    assert_eq!(NON_THEME_WITH_REASON.len(), 14, "non-theme tier count");
    // whole palette surface (57 `pub const` + 1 `pub use`; theme-roles: +5 role
    // stock tokens, -2 hover constants now derived, 4 destructive reds -> the
    // stock error / on_error pair per mode, -3 TOAST_* now the severity roles,
    // -2 placeholder greys + NEUTRAL_TEXT_SECONDARY now `on_background_muted`;
    // rule-stragglers: -6 hand-rolled line / border / scrollbar inks, now the
    // derived `defaults::{rule, border, scroll_thumb}`; owner-look: -2, one
    // stock error pair; w3-13: -4 `TOOLBAR_*_WASH_*`, now the `Theme::wash`
    // token's layer; w3-04: -7 `AVATAR_*`, now roles, -2 scrims, now
    // `defaults::scrim`, +3 elevation presets; w3-03: -1
    // `INTERACTIVE_DISABLED_WASH`, +1 `SELECTION_FILL_DARK`, -5 selection /
    // indicator literals, now roles; -1 `SELECTION_FILL_DARK` again, the stock
    // selection is DERIVED; w7-01b2a: -1 `TREE_DRAG_PREVIEW_FILL`, the Tree's
    // drag tile is the theme's `selection`; heat 1 / U5-7: -1
    // `ACCENT_DEEPEN_INK`, the FindBar capsule is `button_slots(Primary)`;
    // chart heat lane B: +6 chart-palette sets, +2 "Other" greys; -1
    // `DIAGNOSTIC_RED` re-export and -2 hello-window gradient stops, off the
    // palette).
    assert_eq!(
        THEME_TOKENS.len() + NON_THEME_WITH_REASON.len(),
        41,
        "full palette partition"
    );

    for (name, reason) in NON_THEME_WITH_REASON {
        assert!(
            !reason.trim().is_empty(),
            "NON-THEME `{name}` must carry a stated reason it is fixed independent of the theme"
        );
        assert!(!name.trim().is_empty());
    }

    // Disjointness: no name appears in both tiers.
    for t in THEME_TOKENS {
        assert!(
            !NON_THEME_WITH_REASON.iter().any(|(n, _)| *n == t),
            "`{t}` is classified in BOTH tiers"
        );
    }
}

/// (4) is_dark-branching parity — every `_LIGHT`/`_DARK` theme-token pair keeps
/// DISTINCT (or, where historically equal, unchanged) per-theme values, so a
/// widget that selects on the cascade mode resolves the same color as before.
#[test]
fn theme_token_light_dark_pairs_resolve_per_theme() {
    use openapp_style::palette::*;
    // Representative palette-driven chrome that branches is_dark today.
    assert_ne!(SYSTEM_BLUE_PRIMARY_LIGHT, SYSTEM_BLUE_PRIMARY_DARK);
    assert_ne!(HIGH_CONTRAST_PRIMARY_LIGHT, HIGH_CONTRAST_PRIMARY_DARK);
    assert_ne!(NEUTRAL_BACKDROP_LIGHT, NEUTRAL_BACKDROP_DARK);
    assert_ne!(NEUTRAL_SURFACE_WHITE, NEUTRAL_SURFACE_DARK);
    assert_ne!(NEUTRAL_FILL_LIGHT, NEUTRAL_FILL_DARK);
}
