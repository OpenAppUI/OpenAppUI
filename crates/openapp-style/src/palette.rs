//! Canonical palette — every production paint surface consumes
//! `palette::*` constants from this module instead of raw
//! [`openapp_paint::Color::rgb`] / [`openapp_paint::Color::rgba`]
//! literals.
//!
//! # Naming convention
//!
//! `<SEMANTIC_ROLE>_<INTENT>_<THEME>` where
//!
//! - `SEMANTIC_ROLE` is the design-token role (`SYSTEM_BLUE`, `NEUTRAL`,
//!   `SUCCESS_FILL`, `NEUTRAL_FILL`, …).
//! - `INTENT` is the layer-of-use (`PRIMARY` accent, `BACKDROP`, `SURFACE`,
//!   `FILL`, `OVERLAY`, …).
//! - `THEME` is one of `LIGHT` / `DARK` (omitted when the constant applies
//!   equally to both themes — e.g. text-on-primary white).
//!
//! # Source
//!
//! The constants below are the named form of the `Color::rgb(...)` /
//! `Color::rgba(...)` values `theme.rs`,
//! `openapp-widgets/src/*.rs`, and the platform default in
//! `openapp-platform::App::clear_color` use. Each constant has at least one
//! production caller.
//!
//! # Allowed exemptions
//!
//! Sites that re-pack a runtime `Color` with a new alpha
//! (`Color::rgba(c.r(), c.g(), c.b(), a)` and analogues for `fg`,
//! `accent`, `fg_color`) are NOT palette literals — they are channel
//! rebuilds that propagate a cascaded color through an alpha-only
//! modification. These sites stay as `Color::rgba(...)` calls and are
//! excluded by the post-promotion grep ship-gate (see
//! `tests/seam_palette_promotion_no_literals.rs`). Documented usage:
//! `button.rs:935`, `text_field.rs:1152`, `text_area.rs:776`,
//! `command_palette.rs:490, 530, 554`, `menu_widget.rs:95, 128, 156, 192`.
//!
//! The `avatar.rs:364` deterministic-color helper
//! (`Color::rgba(r, g, b, 255)` from hash-derived `r`, `g`, `b`) is also
//! channel-rebuild — `r`, `g`, `b` are non-literal computed bytes.
//!
//! The `#[cfg(test)]` block at the bottom of this module pins the
//! literal hex value of every palette entry — that is the canonical
//! source-of-truth assertion. Test
//! blocks elsewhere in the workspace also use raw `Color::rgb(...)`
//! literals to assert palette identity; they are excluded from the
//! ship-gate's grep.

// CARD A3 — `palette` is a PROJECTION of the token set. Every color
// literal lives in one of two child modules that partition the palette by
// a single semantic axis; the flat `palette::NAME` path is preserved for
// all consumers by the two glob re-exports below, so the module root is a
// re-export view over the tokens (`theme_token`) and the classified
// non-theme residue (`non_theme`).
pub use non_theme::*;
pub use theme_token::*;

/// The THEMED color token set — the values that ARE the light/dark surface
/// and role system (role colors + theme-selected chrome pairs). This is the
/// surface a future palette redesign re-picks; every entry here is selected
/// by the light/dark axis. Re-exported flat at the `palette` root.
pub mod theme_token {
    use openapp_paint::Color;

    /// macOS HIG system-blue light variant — `#007AFF`.
    ///
    /// The platform color fact; filled controls use [`PRIMARY_FILL_LIGHT`].
    pub const SYSTEM_BLUE_PRIMARY_LIGHT: Color = Color::rgb(0x00, 0x7A, 0xFF);

    /// macOS HIG system-blue dark variant — `#0A84FF`.
    ///
    /// The platform color fact; filled controls use [`PRIMARY_FILL_DARK`].
    pub const SYSTEM_BLUE_PRIMARY_DARK: Color = Color::rgb(0x0A, 0x84, 0xFF);

    /// GTK-style high-contrast selection over a white background (WCAG AA).
    pub const HIGH_CONTRAST_PRIMARY_LIGHT: Color = Color::rgb(0x00, 0x00, 0xB4);

    /// GTK-style high-contrast selection over a black background (WCAG AA).
    pub const HIGH_CONTRAST_PRIMARY_DARK: Color = Color::rgb(0xFF, 0xFF, 0x00);

    /// Blue primary fill paired with white text in the light theme (5.19:1).
    pub const PRIMARY_FILL_LIGHT: Color = Color::rgb(0x00, 0x69, 0xDB);

    /// Blue primary fill paired with white text in the dark theme (4.68:1).
    pub const PRIMARY_FILL_DARK: Color = Color::rgb(0x00, 0x70, 0xE8);

    /// macOS NSWindowBackgroundColor light — `#F5F5F7`.
    ///
    /// Used by [`Theme::light().background`][crate::Theme::light] and the
    /// platform default clear color in `openapp-platform::App::clear_color()`.
    pub const NEUTRAL_BACKDROP_LIGHT: Color = Color::rgb(0xF5, 0xF5, 0xF7);

    /// macOS NSWindowBackgroundColor dark — `#1E1E1E`.
    ///
    /// Used by [`Theme::dark().background`][crate::Theme::dark].
    pub const NEUTRAL_BACKDROP_DARK: Color = Color::rgb(0x1E, 0x1E, 0x1E);

    /// Pure white surface — `#FFFFFF`.
    ///
    /// Used by [`Theme::light().surface`][crate::Theme::light],
    /// [`Theme::light().on_primary`][crate::Theme::light],
    /// [`Theme::dark().on_primary`][crate::Theme::dark],
    /// `TextFieldTheme::light().base.background`,
    /// `DialogTheme::light().base.background`,
    /// and the white text rendered on Button variant fills.
    pub const NEUTRAL_SURFACE_WHITE: Color = Color::rgb(0xFF, 0xFF, 0xFF);

    /// macOS dark surface — `#2C2C2E`.
    ///
    /// Used by [`Theme::dark().surface`][crate::Theme::dark],
    /// `TextFieldTheme::dark().base.background`,
    /// `DialogTheme::dark().base.background`.
    pub const NEUTRAL_SURFACE_DARK: Color = Color::rgb(0x2C, 0x2C, 0x2E);

    /// Pure black text — `#000000`.
    ///
    /// Used by [`Theme::light().on_background`][crate::Theme::light],
    /// `TextFieldTheme::light().base.color`,
    /// Toolbar-light base text, Secondary-light text, Toast-warning text,
    /// and the default `TextStyle::plain` text color in `text_area.rs`.
    pub const NEUTRAL_TEXT_BLACK: Color = Color::rgb(0x00, 0x00, 0x00);

    /// THE neutral control fill (light) — `#EFEFF0`: the stock
    /// [`Theme::light().secondary`][crate::Theme::light]. Design pass B9: ONE
    /// neutral fill family for every resting neutral control surface —
    /// secondary button, chip, segmented-control track, sidebar, number-field
    /// stepper cluster (they used to carry four near-identical greys).
    ///
    /// Used by `ButtonTheme::secondary_light().base.background`.
    pub const NEUTRAL_FILL_LIGHT: Color = Color::rgb(0xEF, 0xEF, 0xF0);

    /// THE neutral control fill (dark) — `#3A3A3C`: the stock
    /// [`Theme::dark().secondary`][crate::Theme::dark]. See [`NEUTRAL_FILL_LIGHT`].
    ///
    /// Used by `ButtonTheme::secondary_dark().base.background`.
    pub const NEUTRAL_FILL_DARK: Color = Color::rgb(0x3A, 0x3A, 0x3C);

    // ── The stock `error` / `on_error` pair — ONE red for every stock theme
    // (owner ruling 2026-09-19, owner-look). The value lives here, once.
    //
    // History (measured against the rendered 11px badge-glyph probe
    // `v22ld_badge_label_legible_*`, floor 4.5, and the 3:1 graphic bar):
    //   #FF3B30 / #FF453A  the originals, white ink 3.55 / 3.41 — below AA;
    //   #D70015            white ink 5.38 math but 4.44 RENDERED on the badge,
    //                      2.59 as a graphic on the dark surface;
    //   #C80014 / #FF8A80  theme-roles' measured pair (white / BLACK ink) —
    //                      AA, but the owner disliked the deep red and the
    //                      salmon.
    //   #E5001C            owner-look's first pick, white ink 4.83 math.
    // Decision: the owner picked #EB0014 on 2026-09-19 after seeing #E5001C —
    // the brighter end of the white-ink AA band: 4.62:1 (math) in light AND
    // dark, the normal ≥ 4.5 contract, no exemption. The two needs one stock
    // red cannot meet are DERIVED, not a second stock colour:
    //   * thin graphics (squiggles, the DevTools budget line, ColorWell's
    //     slash) read `defaults::error_graphic(theme, ground)` — the red moved
    //     by the smallest step that clears 3:1 on its ground (at stock a no-op
    //     on every ground: the dark surface is the tightest, 3.01);
    //   * the 11px badge glyph reads `defaults::badge_fill(theme)` — the red
    //     darkened until white clears `stock_literals::BADGE_GLYPH_CONTRAST` (#C90011
    //     at stock).

    /// THE stock `error` — `#EB0014`, every stock theme (white [`ON_ERROR`]
    /// ink). See the decision above.
    pub const ERROR_FILL: Color = Color::rgb(0xEB, 0x00, 0x14);

    /// THE stock `on_error` — white.
    pub const ON_ERROR: Color = Color::rgb(0xFF, 0xFF, 0xFF);

    // ── The stock `on_background_muted` pair — OWNER DECISION (theme-roles
    // veto point, decided 2026-09-21: "M2"). Both values live here, together.
    //
    // Every placeholder, caption, form note and help line inks with this ONE
    // role. Its contract is the WCAG FORMULA: ≥ 4.5 on the background AND the
    // surface of every stock theme (`conf_stock_theme_role_contrast`).
    //
    // The owner chose the lighter M2 pair for a clearer placeholder / body
    // hierarchy, and with it DROPPED the in-house RENDERED floor for muted
    // text and placeholders (`v22_p4_22_combobox_placeholder_contrast` now
    // holds the formula contract, with that decision as its stated reason).
    // The rendered floor stays for the BADGE GLYPH only. Rendered dark-on-
    // light contrast SATURATES near 5.0 (even #3B3B3B reads 5.01), so any
    // light muted ink that cleared a rendered 4.5 sat close to body text.
    //
    //   candidate        rendered  math surface  math bg
    //   light #6E6E73    3.29      5.07          4.66     ← LIGHT (M2)
    //   light #48484A    4.93      9.12          8.38     (the previous stock)
    //   dark  #98989D    4.10      4.85          5.81     ← DARK (M2)
    //   dark  #AEAEB2    5.30      6.30          7.54     (the previous stock)
    //
    // DevTools graphite inherits the dark ink: #98989D is 5.82 on its surface
    // (#1A1E26) and 6.97 on its background (#07080B).

    /// Muted text ink, LIGHT — `#6E6E73` (M2): the stock
    /// [`Theme::light().on_background_muted`][crate::Theme::light]. See the
    /// measured table above (an owner decision).
    pub const NEUTRAL_TEXT_MUTED_LIGHT: Color = Color::rgb(0x6E, 0x6E, 0x73);

    /// Muted text ink, DARK — `#98989D` (M2): the stock
    /// [`Theme::dark().on_background_muted`][crate::Theme::dark] (and the
    /// DevTools graphite theme's, which inherits it). See the measured table
    /// above (an owner decision).
    pub const NEUTRAL_TEXT_MUTED_DARK: Color = Color::rgb(0x98, 0x98, 0x9D);

    /// Success severity fill — `#34C759` (system green): the stock
    /// [`Theme::success`][crate::Theme::success] in both modes (black ink, 9.46:1).
    pub const SUCCESS_FILL: Color = Color::rgb(0x34, 0xC7, 0x59);

    /// Warning severity fill — `#FF9F0A` (system orange): the stock
    /// [`Theme::warning`][crate::Theme::warning] in both modes (black ink, 10.22:1).
    pub const WARNING_FILL: Color = Color::rgb(0xFF, 0x9F, 0x0A);

    /// Info severity fill — `#333336` (the HIG dark blue-grey panel): the stock
    /// [`Theme::info`][crate::Theme::info] in both modes (white ink, 12.59:1).
    pub const INFO_FILL: Color = Color::rgb(0x33, 0x33, 0x36);

    // ─── Chart palette (chart heat, lane B) ─────────────────────────────────
    // The data-viz method's eight categorical hue families in their fixed,
    // CVD-validated order, SELECTED per mode against the stock grounds (snap
    // to passing: each hue held, its lightness stepped until it clears 3:1 on
    // both grounds of its mode). Pinned by
    // `misc_4::conf_chart_palette_validates` (the ported palette validator).

    /// The light chart theme's eight categorical slots, in their fixed order:
    /// blue, orange, aqua, yellow, magenta, green, violet, red. Every slot
    /// clears 3:1 on `#F5F5F7` and `#FFFFFF`; worst adjacent CVD ΔE 8.89,
    /// normal-vision 17.39 (OKLab × 100).
    pub const CHART_CATEGORICAL_LIGHT: [Color; 8] = [
        Color::rgb(0x2A, 0x78, 0xD6),
        Color::rgb(0xE9, 0x66, 0x32),
        Color::rgb(0x06, 0xA2, 0x6F),
        Color::rgb(0xBE, 0x81, 0x09),
        Color::rgb(0xD6, 0x6B, 0x94),
        Color::rgb(0x00, 0x83, 0x00),
        Color::rgb(0x62, 0x50, 0xD6),
        Color::rgb(0xE3, 0x49, 0x48),
    ];

    /// The dark chart theme's eight categorical slots — the same hue families
    /// stepped for the dark grounds (each clears 3:1 on `#1E1E1E`, `#2C2C2E`
    /// and the graphite grounds); worst adjacent CVD ΔE 8.36, normal 19.27.
    pub const CHART_CATEGORICAL_DARK: [Color; 8] = [
        Color::rgb(0x39, 0x87, 0xE5),
        Color::rgb(0xD9, 0x59, 0x26),
        Color::rgb(0x19, 0x9E, 0x70),
        Color::rgb(0xC9, 0x85, 0x00),
        Color::rgb(0xD5, 0x51, 0x81),
        Color::rgb(0x0E, 0x88, 0x0C),
        Color::rgb(0x90, 0x85, 0xE9),
        Color::rgb(0xE6, 0x67, 0x67),
    ];

    /// The sequential ramp (one hue, blue), lightest to darkest — steps 100,
    /// 200, …, 700 of the method's blue. A light theme reads it in this order
    /// (low magnitude recedes to the light ground), a dark theme reversed.
    pub const CHART_SEQUENTIAL: [Color; 7] = [
        Color::rgb(0xCD, 0xE2, 0xFB),
        Color::rgb(0x9E, 0xC5, 0xF4),
        Color::rgb(0x6D, 0xA7, 0xEC),
        Color::rgb(0x39, 0x87, 0xE5),
        Color::rgb(0x25, 0x6A, 0xBF),
        Color::rgb(0x18, 0x4F, 0x95),
        Color::rgb(0x0D, 0x36, 0x6B),
    ];

    /// The light diverging pair `[negative, midpoint, positive]`: blue ↔ red
    /// (opposite temperatures) around a grey that reads as "nothing".
    pub const CHART_DIVERGING_LIGHT: [Color; 3] = [
        Color::rgb(0x2A, 0x78, 0xD6),
        Color::rgb(0xF0, 0xEF, 0xEC),
        Color::rgb(0xE3, 0x49, 0x48),
    ];

    /// The dark diverging pair `[negative, midpoint, positive]`.
    pub const CHART_DIVERGING_DARK: [Color; 3] = [
        Color::rgb(0x39, 0x87, 0xE5),
        Color::rgb(0x38, 0x38, 0x35),
        Color::rgb(0xE6, 0x67, 0x67),
    ];

    /// The chart palette's light "Other" grey: the one colour of every series
    /// past the eighth (owner ruling 2026-10-22: no hue is repeated or
    /// generated). A neutral at 7.4:1 on the light grounds, normal-vision
    /// ΔE ≥ 20.4 and CVD ΔE ≥ 11.1 (OKLab × 100) from every light slot.
    pub const CHART_OTHER_LIGHT: Color = Color::rgb(0x50, 0x50, 0x53);

    /// The dark mode's "Other" grey: 6.5:1 or more on every dark ground,
    /// normal-vision ΔE ≥ 16.8 and CVD ΔE ≥ 11.1 from every dark slot.
    pub const CHART_OTHER_DARK: Color = Color::rgb(0xB1, 0xB1, 0xB4);
}

/// Colors fixed by a reason ORTHOGONAL to the light/dark theme: HIG/
/// semantic-standard fixed colors (presence, severity), art direction, the
/// diagnostic overlay, contrast-derived inks, elevation shadow tones, and
/// theme-agnostic washes engineered to composite over EITHER theme. A
/// palette redesign leaves these alone. Re-exported flat at the `palette`
/// root. Each entry's classification reason is enumerated in the A3 witness
/// `behav_a3_palette_token_classification` (`NON_THEME_WITH_REASON`).
pub mod non_theme {
    use openapp_geo::Point;
    use openapp_paint::{Color, Shadow};

    /// Fully-transparent black — `rgba(0, 0, 0, 0)`.
    ///
    /// The canonical "no paint" color for places that need an explicit
    /// `Color` (not a [`openapp_paint::Paint::TRANSPARENT`]). Used by
    /// `openapp-widget::Runtime::paint` as the clear-color fallback when
    /// `Paint::Solid` is not the active background variant (gradient /
    /// image / etc.).
    pub const NEUTRAL_TRANSPARENT: Color = Color::rgba(0x00, 0x00, 0x00, 0x00);

    /// Toolbar transparent base fill — `(0, 0, 0, 0)`.
    ///
    /// Hex-identical to [`NEUTRAL_TRANSPARENT`]; kept as a separate name
    /// for grep traceability at the Toolbar paint sites (so a future
    /// reader sees the role at the call site). The
    /// `toolbar_light()` / `toolbar_dark()` constructors compose this
    /// as the base fill.
    pub const TOOLBAR_FILL_TRANSPARENT: Color = Color::rgba(0x00, 0x00, 0x00, 0x00);

    /// ColorWell "no colour" working-handle seed — `rgba(0x80, 0x80, 0x80, 0xFF)`
    /// (neutral mid-grey).
    ///
    /// **G114.** The HSV working handle (`bridge`) a `ColorWell` bound to an
    /// `Option<Color>` model starts at when the model is `None`, so opening the
    /// panel over a cleared attribute lands the thumb mid-field rather than at
    /// black or white. Fixed by a reason orthogonal to the theme (a picker
    /// starting position, never painted as chrome), so it is not a theme token.
    ///
    /// Used by `openapp_widgets::color_picker` (the `ColorWell` builder's
    /// `Option<Color>` binding).
    pub const COLOR_PICKER_NONE_SEED: Color = Color::rgba(0x80, 0x80, 0x80, 0xFF);

    /// Default Dialog content backdrop (cascade fallback) — `#FAFAFC`.
    pub const DIALOG_CONTENT_BG_FALLBACK: Color = Color::rgba(0xFA, 0xFA, 0xFC, 0xFF);

    /// Default Dialog shadow color — `rgba(0x00, 0x00, 0x00, 0x40)` (~25% black).
    /// The base tone reused by [`DIALOG_SHADOW_SOFT`].
    pub const DIALOG_SHADOW_DEFAULT: Color = Color::rgba(0x00, 0x00, 0x00, 0x40);

    /// Default dialog drop shadow — a soft, *blurred* elevation shadow for the
    /// `Dialog` / `ModalDialog` / `FormDialog` chrome.
    ///
    /// This is the [`Shadow`] the default `Theme::light()/dark().dialog.base.shadow`
    /// carries: a real Gaussian shadow (not a flat
    /// [`DIALOG_SHADOW_DEFAULT`] `fill_rrect` band offset a few pixels below the
    /// dialog — a hard grey slab with no falloff),
    /// rendered through `Painter::draw_shadow` — the SAME blurred primitive
    /// `Container::shadow` uses. The `y: 8` offset + `24` px blur read as a
    /// macOS-HIG elevated-pane shadow.
    ///
    /// Themeable: a consumer recolors, softens, or enlarges it via
    /// `Theme.dialog.base.shadow`; `Some(Shadow::NONE)` (or any zero-alpha color)
    /// disables it entirely.
    pub const DIALOG_SHADOW_SOFT: Shadow =
        Shadow::new(Point::new(0.0, 8.0), 24.0, DIALOG_SHADOW_DEFAULT);

    /// Menu panel shadow tone — `rgba(0x00, 0x00, 0x00, 0x33)` (~20% black).
    /// The base tone reused by [`MENU_PANEL_SHADOW`].
    pub const MENU_PANEL_SHADOW_DEFAULT: Color = Color::rgba(0x00, 0x00, 0x00, 0x33);

    /// Default menu-panel drop shadow — a TIGHT elevation shadow for the
    /// `Popup<Menu>` panel chrome, rendered through `Painter::draw_shadow` (the
    /// same blurred primitive `Container::shadow` and the dialog use, and the
    /// one `openapp-paint`'s rasterized-shadow cache memoizes).
    ///
    /// Deliberately lighter than the sibling [`DIALOG_SHADOW_SOFT`] on all three
    /// axes — alpha `0x33` vs `0x40`, `y: 2` vs `y: 8`, `blur: 10` vs `blur: 24`.
    /// A dialog is a modal surface the user dwells on; a menu appears and dismisses
    /// constantly, and the dialog's weight reads as a heavy slab sliding in and
    /// out. Themeable via `Theme.menu.panel.shadow`; `Some(Shadow::NONE)` (or any
    /// zero-alpha color) disables it.
    pub const MENU_PANEL_SHADOW: Shadow =
        Shadow::new(Point::new(0.0, 2.0), 10.0, MENU_PANEL_SHADOW_DEFAULT);

    /// The stock `elevation.page` preset — the subtle lift of a document PAGE
    /// off its workspace (`RichDocArea`'s default page): ~15 % black,
    /// `y: 1`, `blur: 6`. Much lighter than [`MENU_PANEL_SHADOW`]: a page rests,
    /// it does not float.
    pub const PAGE_SHADOW: Shadow = Shadow::new(
        Point::new(0.0, 1.0),
        6.0,
        Color::rgba(0x00, 0x00, 0x00, 0x26),
    );

    /// The stock `elevation.drag` preset — the lift of an item PICKED UP by a
    /// drag (`ReorderableColumn`'s picked row): ~25 % black, `y: 2`,
    /// `blur: 10`.
    pub const DRAG_SHADOW: Shadow = Shadow::new(
        Point::new(0.0, 2.0),
        10.0,
        Color::rgba(0x00, 0x00, 0x00, 0x40),
    );

    /// The stock `elevation.floating` preset — a non-modal pane FLOATING over
    /// the content (the find bar's glass pane): a faint slate cast
    /// (`#0F172A` at ~5 %), `y: 3`, `blur: 14` — the depth cue that separates a
    /// near-transparent pane from a plain backdrop.
    pub const FLOATING_SHADOW: Shadow = Shadow::new(
        Point::new(0.0, 3.0),
        14.0,
        Color::rgba(0x0F, 0x17, 0x2A, 0x0E),
    );

    /// Chip dismiss `×` button background tint — `rgba(0, 0, 0, 0x30)`
    /// (semi-transparent black overlay). Painted as a small filled
    /// circle behind the `×` glyph; legible against either theme's
    /// chip body fill.
    pub const CHIP_DISMISS_BG: Color = Color::rgba(0x00, 0x00, 0x00, 0x30);

    /// Chip disabled-state label color — `#808080` (50% grey).
    pub const CHIP_LABEL_DISABLED: Color = Color::rgba(0x80, 0x80, 0x80, 0xFF);

    /// The default `<mark>` highlight wash the HTML-paste normalizer applies —
    /// standard browser yellow (`#FFFF00`). An explicit `background[-color]` on
    /// the same element overrides it (`openapp-text/src/normalize_html.rs`).
    pub const MARK_HIGHLIGHT_YELLOW: Color = Color::rgb(0xFF, 0xFF, 0x00);

    /// The chart STATUS scale `[success, warning, serious, error]` — fixed,
    /// never themed (the same four in light and dark), and always shown with
    /// an icon + label (warning and serious sit below 3:1 on a light ground by
    /// design; the pairing is the mitigation). Deliberately distinct from the
    /// categorical slots so a status never impersonates a series.
    pub const CHART_STATUS: [Color; 4] = [
        Color::rgb(0x0C, 0xA3, 0x0C),
        Color::rgb(0xFA, 0xB2, 0x19),
        Color::rgb(0xEC, 0x83, 0x5A),
        Color::rgb(0xD0, 0x3B, 0x3B),
    ];
}

#[cfg(test)]
mod tests {
    //! Each constant pins its underlying hex tuple via a `Color::rgb` /
    //! `Color::rgba` literal on the right-hand side. Reverting any
    //! palette value (e.g. a hypothetical `SYSTEM_BLUE_PRIMARY_LIGHT`
    //! drift from `#007AFF` to `#0066CC`) flips the corresponding test
    //! RED — the load-bearing property.

    use super::*;
    use openapp_geo::Point;
    use openapp_paint::Color;

    // SEAM-TEST-TAXONOMY: cell=foundation-palette; kind=mechanism-witness; mechanism=system-blue-constants-pin-hex-tuple
    #[test]
    fn system_blue_constants_pin_hex() {
        assert_eq!(SYSTEM_BLUE_PRIMARY_LIGHT, Color::rgb(0x00, 0x7A, 0xFF));
        assert_eq!(SYSTEM_BLUE_PRIMARY_DARK, Color::rgb(0x0A, 0x84, 0xFF));
        assert_eq!(HIGH_CONTRAST_PRIMARY_LIGHT, Color::rgb(0x00, 0x00, 0xB4));
        assert_eq!(HIGH_CONTRAST_PRIMARY_DARK, Color::rgb(0xFF, 0xFF, 0x00));
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-palette; kind=mechanism-witness; mechanism=chart-palette-constants-pin-hex-tuple
    #[test]
    fn chart_palette_constants_pin_hex() {
        assert_eq!(
            CHART_CATEGORICAL_LIGHT,
            [
                Color::rgb(0x2A, 0x78, 0xD6),
                Color::rgb(0xE9, 0x66, 0x32),
                Color::rgb(0x06, 0xA2, 0x6F),
                Color::rgb(0xBE, 0x81, 0x09),
                Color::rgb(0xD6, 0x6B, 0x94),
                Color::rgb(0x00, 0x83, 0x00),
                Color::rgb(0x62, 0x50, 0xD6),
                Color::rgb(0xE3, 0x49, 0x48)
            ]
        );
        assert_eq!(
            CHART_CATEGORICAL_DARK,
            [
                Color::rgb(0x39, 0x87, 0xE5),
                Color::rgb(0xD9, 0x59, 0x26),
                Color::rgb(0x19, 0x9E, 0x70),
                Color::rgb(0xC9, 0x85, 0x00),
                Color::rgb(0xD5, 0x51, 0x81),
                Color::rgb(0x0E, 0x88, 0x0C),
                Color::rgb(0x90, 0x85, 0xE9),
                Color::rgb(0xE6, 0x67, 0x67)
            ]
        );
        assert_eq!(
            CHART_SEQUENTIAL,
            [
                Color::rgb(0xCD, 0xE2, 0xFB),
                Color::rgb(0x9E, 0xC5, 0xF4),
                Color::rgb(0x6D, 0xA7, 0xEC),
                Color::rgb(0x39, 0x87, 0xE5),
                Color::rgb(0x25, 0x6A, 0xBF),
                Color::rgb(0x18, 0x4F, 0x95),
                Color::rgb(0x0D, 0x36, 0x6B)
            ]
        );
        assert_eq!(
            CHART_DIVERGING_LIGHT,
            [
                Color::rgb(0x2A, 0x78, 0xD6),
                Color::rgb(0xF0, 0xEF, 0xEC),
                Color::rgb(0xE3, 0x49, 0x48)
            ]
        );
        assert_eq!(
            CHART_DIVERGING_DARK,
            [
                Color::rgb(0x39, 0x87, 0xE5),
                Color::rgb(0x38, 0x38, 0x35),
                Color::rgb(0xE6, 0x67, 0x67)
            ]
        );
        assert_eq!(CHART_OTHER_LIGHT, Color::rgb(0x50, 0x50, 0x53));
        assert_eq!(CHART_OTHER_DARK, Color::rgb(0xB1, 0xB1, 0xB4));
        assert_eq!(
            CHART_STATUS,
            [
                Color::rgb(0x0C, 0xA3, 0x0C),
                Color::rgb(0xFA, 0xB2, 0x19),
                Color::rgb(0xEC, 0x83, 0x5A),
                Color::rgb(0xD0, 0x3B, 0x3B)
            ]
        );
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-palette; kind=mechanism-witness; mechanism=neutral-constants-pin-hex-tuple
    #[test]
    fn neutral_constants_pin_hex() {
        assert_eq!(NEUTRAL_BACKDROP_LIGHT, Color::rgb(0xF5, 0xF5, 0xF7));
        assert_eq!(NEUTRAL_BACKDROP_DARK, Color::rgb(0x1E, 0x1E, 0x1E));
        assert_eq!(NEUTRAL_SURFACE_WHITE, Color::rgb(0xFF, 0xFF, 0xFF));
        assert_eq!(NEUTRAL_SURFACE_DARK, Color::rgb(0x2C, 0x2C, 0x2E));
        assert_eq!(NEUTRAL_TEXT_BLACK, Color::rgb(0x00, 0x00, 0x00));
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-palette; kind=mechanism-witness; mechanism=secondary-and-destructive-variant-constants-pin-hex-tuple
    #[test]
    fn secondary_and_destructive_constants_pin_hex() {
        assert_eq!(NEUTRAL_FILL_LIGHT, Color::rgb(0xEF, 0xEF, 0xF0));
        assert_eq!(NEUTRAL_FILL_DARK, Color::rgb(0x3A, 0x3A, 0x3C));
        assert_eq!(ERROR_FILL, Color::rgb(0xEB, 0x00, 0x14));
        assert_eq!(ON_ERROR, Color::rgb(0xFF, 0xFF, 0xFF));
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-palette; kind=mechanism-witness; mechanism=toolbar-variant-wash-constants-pin-hex-tuple
    #[test]
    fn toolbar_wash_constants_pin_hex() {
        assert_eq!(NEUTRAL_TRANSPARENT, Color::rgba(0x00, 0x00, 0x00, 0x00));
        assert_eq!(
            TOOLBAR_FILL_TRANSPARENT,
            Color::rgba(0x00, 0x00, 0x00, 0x00)
        );
        // Hex-identity: TOOLBAR_FILL_TRANSPARENT and NEUTRAL_TRANSPARENT
        // share the same Color value; the dual name is a grep convenience.
        assert_eq!(
            NEUTRAL_TRANSPARENT.to_rgba_u32(),
            TOOLBAR_FILL_TRANSPARENT.to_rgba_u32()
        );
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-palette; kind=mechanism-witness; mechanism=dialog-chrome-constants-pin-hex-tuple
    #[test]
    fn dialog_constants_pin_hex() {
        assert_eq!(
            DIALOG_CONTENT_BG_FALLBACK,
            Color::rgba(0xFA, 0xFA, 0xFC, 0xFF)
        );
        assert_eq!(DIALOG_SHADOW_DEFAULT, Color::rgba(0x00, 0x00, 0x00, 0x40));
        // The soft (blurred) dialog shadow reuses the base tone + pins its
        // geometry: `y: 8` offset, `24` px Gaussian blur, no spread.
        assert_eq!(DIALOG_SHADOW_SOFT.color, DIALOG_SHADOW_DEFAULT);
        assert_eq!(DIALOG_SHADOW_SOFT.offset, Point::new(0.0, 8.0));
        assert_eq!(DIALOG_SHADOW_SOFT.blur, 24.0);
        assert_eq!(DIALOG_SHADOW_SOFT.spread, 0.0);
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-palette; kind=mechanism-witness; mechanism=severity-role-constants-pin-hex-tuple
    #[test]
    fn severity_role_constants_pin_hex() {
        assert_eq!(INFO_FILL, Color::rgb(0x33, 0x33, 0x36));
        assert_eq!(SUCCESS_FILL, Color::rgb(0x34, 0xC7, 0x59));
        assert_eq!(WARNING_FILL, Color::rgb(0xFF, 0x9F, 0x0A));
    }
}
