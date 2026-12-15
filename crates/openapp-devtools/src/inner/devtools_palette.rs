//! LIVE-UI (Graphite refresh) — the DevTools self-contained dark "instrument"
//! palette.
//!
//! DevTools uses its OWN cohesive dark tool palette (the Chrome / Figma-devtools
//! model), independent of the inspected app's theme, so the inspector reads as
//! one instrument rather than "the app window, but grey". Depth comes from
//! SURFACE-LIGHTNESS LAYERING (BG → SURFACE → SURFACE_ELEVATED) plus crisp
//! white-alpha HAIRLINES — NOT drop shadows (the painter's `draw_shadow` is a
//! no-op here, `Path` has no public builder) and NOT gradients (a no-op in the
//! non-Skia/null painter). A single system-blue accent (the host framework's
//! own focus color) marks the active selection.
//!
//! All tokens are packed `0xRRGGBBAA` opaque colors except the white-alpha
//! HAIRLINE tokens (which composite over whatever surface they sit on). WCAG AA
//! is verified for every text-on-surface pair (TEXT_PRIMARY on SURFACE ≈ 14:1).

use openapp_paint::Color;
use openapp_style::palette;

/// Window ground — the deepest layer, behind the panes (near-black so the
/// lighter pane surfaces pop).
pub const BG: Color = Color::from_rgba_u32(0x07080BFF);

/// Pane body / band fill — a clear lightness step above [`BG`]; this step (plus
/// the [`BORDER`]) IS the pane depth (no shadow needed).
pub const SURFACE: Color = Color::from_rgba_u32(0x1A1E26FF);

/// Elevated chrome (status bar, selector strip, active cell, pane headers,
/// chips) — a further step above [`SURFACE`].
pub const SURFACE_ELEVATED: Color = Color::from_rgba_u32(0x272D38FF);

/// Row-hover / odd-row wash base.
pub const SURFACE_HOVER: Color = Color::from_rgba_u32(0x323948FF);

/// Pane border / chip outline — a clearly-visible ~24% white edge that
/// crisply delineates each pane from the ground.
pub const BORDER: Color = Color::from_rgba_u32(0xFFFFFF3D);

/// ~11% white — subtle 1px dividers that composite over any surface.
pub const HAIRLINE: Color = Color::from_rgba_u32(0xFFFFFF1C);

/// ~28% white — stronger 1px rules (status underline, header rule, band border).
pub const HAIRLINE_STRONG: Color = Color::from_rgba_u32(0xFFFFFF48);

/// Primary text (body rows, headers, status) — bright for high contrast.
pub const TEXT_PRIMARY: Color = Color::from_rgba_u32(0xF3F4F6FF);

/// Secondary text (inactive labels, empty-state hints).
pub const TEXT_SECONDARY: Color = Color::from_rgba_u32(0xAEB6C2FF);

/// Tertiary text (timestamps / units) — lower-emphasis but still AA on the
/// surfaces it is used on.
pub const TEXT_TERTIARY: Color = Color::from_rgba_u32(0x808896FF);

/// Accent — the host framework's native system-blue focus color (#0A84FF),
/// reused so DevTools' active state matches the rest of the framework. Used for
/// the active-selection underline + the dragging grip (non-text affordances).
pub const ACCENT: Color = palette::SYSTEM_BLUE_PRIMARY_DARK;

/// Accent at ~16% — the active-cell wash that sits UNDER primary-color text
/// (keeps the active label at AA contrast while still reading as selected).
pub const ACCENT_MUTED: Color = Color::from_rgba_u32(0x0A84FF29);

/// Danger — over-budget / destructive (#FF453A), a TEXT / dot red on the dark
/// chrome surfaces. Deliberately its own token, not the framework's `error`
/// FILL role (`palette::ERROR_FILL`, tuned as a fill under white ink):
/// the chrome's red text keeps its established value and its own AA pins.
pub const DANGER: Color = Color::from_rgba_u32(0xFF453AFF);

/// Warning — caution accent for near-budget / advisory states.
pub const WARN: Color = Color::from_rgba_u32(0xF5B14CFF);

// ─── du-02 (Graphite Rail + Inspector) — five kit/chrome tokens ───────────
//
// Added for the DevTools-upgrade `pane_kit` + left rail. Every text/surface
// pair below clears WCAG AA (measured in `graphite_contrast_lockstep`); the
// pinned rules (TERTIARY off ELEVATED, DANGER text off ELEVATED, ACCENT never
// text) are asserted there too.

/// Left-rail column fill — one lightness step ABOVE [`BG`] and BELOW
/// [`SURFACE`], so the rail reads as distinct chrome between the ground and the
/// workspace panes. `TEXT_PRIMARY` on `RAIL` ≈ 15:1, `TEXT_SECONDARY` ≈ 9.5:1
/// (clear AA). Consumed by the shell rail.
pub const RAIL: Color = Color::from_rgba_u32(0x12161DFF);

/// Recessed well BELOW [`SURFACE`] — the Frame-row expanded detail band, the AX
/// inspector value column, and any code / backtrace well, so dense data reads
/// deeper than the pane. `TEXT_PRIMARY` ≈ 16:1, `TEXT_SECONDARY` ≈ 9:1,
/// `TEXT_TERTIARY` ≈ 5.0:1 — all AA (TERTIARY is legible on SUNKEN, unlike on
/// ELEVATED).
pub const SURFACE_SUNKEN: Color = Color::from_rgba_u32(0x0E1116FF);

/// Health / live-synced / armed-clean dot (Apple system-green dark, #30D158) —
/// Environment running/visible/focused, LeakSentinel 0, Fault disarmed. Used as
/// a NON-text dot (≈ 8.2:1 on `SURFACE`), so AA is comfortable regardless.
pub const SUCCESS: Color = Color::from_rgba_u32(0x30D158FF);

/// 2px keyboard focus-visible ring (WCAG 2.4.7), drawn via `stroke_rrect`;
/// deliberately DISTINCT from the softer [`ACCENT_MUTED`] selection wash so
/// focus ≠ selection. A ~80%-alpha accent over whatever surface it rings.
pub const FOCUS_RING: Color = Color::from_rgba_u32(0x0A84FFCC);

/// ~3% white odd-row wash for the Frame / AX tables; composites over [`SURFACE`]
/// to ≈ `#1F232B` where `TEXT_PRIMARY` still ≈ 13:1. Off by default on dense
/// log / flame panes.
///
/// The kit passes this (and the other alpha washes) straight to
/// `Painter::fill_rect`, which composites over whatever surface it sits on; the
/// resulting opaque value is measured against AA in `graphite_contrast_lockstep`.
pub const ROW_ZEBRA: Color = Color::from_rgba_u32(0xFFFFFF08);

#[cfg(test)]
mod graphite_theme_lockstep {
    //! The DevTools cascade root.
    //!
    //! Every `WindowKind::FrameworkChrome` window (the DevTools inspector)
    //! resolves its cascade-root `ComputedStyle` from
    //! [`openapp_style::Theme::devtools_graphite`] (installed in
    //! `openapp_widget::App::window_created`). The GROUND fields that flow
    //! from that theme into every descendant — including the SHARED widgets
    //! nested in the chrome (`TabPanel`, `SplitView`, `Splitter`) — MUST
    //! equal the DevTools Graphite tokens, so the shared widgets render
    //! coherent dark chrome that matches the fixed-dark panes. The FILL roles
    //! (`error`, `primary`) are the stock ones (they must clear AA under their
    //! `on_*` ink); their chrome job is pinned as contrast, not identity.
    //!
    //! These tests pin the lockstep: a drift in EITHER the `dp` tokens here OR
    //! the `Theme::devtools_graphite` role colors is caught at build time.

    use crate::inner::devtools_palette as dp;
    use openapp_paint::Paint;
    use openapp_style::{ComputedStyle, Theme};

    /// The Graphite theme and its cascade root (`ComputedStyle::from_theme`)
    /// map the shared-widget-visible values to the `dp` tokens: the `surface`
    /// role → `dp::SURFACE` (the value `TabPanel` blends its bar from),
    /// `background` → `dp::BG`, `color` → `dp::TEXT_PRIMARY`; the theme's
    /// `error` is the stock fill role and still reads as the flame graph's
    /// budget line (≥ 3:1 as a graphic on `dp::BG` and `dp::SURFACE`).
    #[test]
    fn graphite_cascade_root_matches_dp_tokens() {
        let cs = ComputedStyle::from_theme(&Theme::devtools_graphite());
        assert_eq!(
            Theme::devtools_graphite().surface,
            dp::SURFACE,
            "Graphite theme surface MUST equal dp::SURFACE — TabPanel derives \
             its bar from ctx.app_theme().surface; a drift makes the shared tab \
             bar clash with the dark panes"
        );
        // `Paint` is intentionally non-`PartialEq`; compare the inner solid.
        match cs.fill(&Theme::devtools_graphite()) {
            Paint::Solid(c) => assert_eq!(
                c,
                dp::BG,
                "Graphite theme background MUST equal dp::BG (the chrome ground)"
            ),
            other => panic!("Graphite background must be a solid color, got {other:?}"),
        }
        assert_eq!(
            cs.ink(&Theme::devtools_graphite()),
            dp::TEXT_PRIMARY,
            "Graphite theme text color MUST equal dp::TEXT_PRIMARY (shared \
             widgets read ctx.theme.color for labels)"
        );
        let graphite = Theme::devtools_graphite();
        for (name, ground) in [("dp::BG", dp::BG), ("dp::SURFACE", dp::SURFACE)] {
            let line = openapp_style::defaults::error_graphic(&graphite, ground);
            let ratio = (line).contrast_against(ground);
            assert!(
                ratio >= 3.0,
                "the flame graph's over-budget reference line is the Graphite \
                 `error` as a thin graphic (defaults::error_graphic): \
                 {ratio:.2}:1 on {name} is below the 3:1 graphic bar"
            );
        }
    }

    /// The Graphite chrome theme is DARK — its mode bit + role colors give the
    /// shared widgets a dark bar (NOT a light one): the resolved bar base
    /// `dp::SURFACE` is darker than the would-be-clashing light surface.
    #[test]
    fn graphite_theme_is_dark_instrument() {
        let t = Theme::devtools_graphite();
        assert!(
            t.is_dark(),
            "the Graphite instrument chrome is a dark theme"
        );
        // The surface (TabPanel bar base) is a near-black graphite, far from a
        // light theme's near-white surface — proving the bar reads DARK.
        assert_eq!(t.surface, dp::SURFACE);
        assert_ne!(
            t.surface,
            Theme::light().surface,
            "the chrome surface must NOT be the light-theme surface"
        );
    }
}

#[cfg(test)]
mod graphite_contrast_lockstep {
    //! The pane-kit COMPUTED-contrast gate.
    //!
    //! Every text/surface pair the `pane_kit` draws is COMPUTED here from the
    //! `dp` tokens (WCAG relative luminance, alpha washes composited over their
    //! surface) and asserted against the AA floor 4.5:1 — a drift in any token
    //! that would drop a real kit pairing below AA fails at build time. The
    //! three PINNED design rules are asserted as their NEGATIVE (the failing
    //! pairing the kit must avoid), so a regression that starts using the
    //! forbidden pairing is not silently "still AA".

    use crate::inner::devtools_palette as dp;
    use openapp_paint::Color;

    const AA: f64 = Color::AA_TEXT_CONTRAST;

    /// Composite a (possibly-translucent) `over` color onto an OPAQUE `base`
    /// using straight-alpha source-over (mirrors what `Painter::fill_rect`
    /// does when the kit passes a wash token), returning the opaque result.
    /// `over.a == 0` → `base`; `over.a == 255` → `over`.
    fn composite_over(over: Color, base: Color) -> Color {
        over.over(base)
    }

    /// The kit metrics/tokens the gate measures, as (label, text, surface)
    /// where `surface` is already the OPAQUE ground the text is drawn on
    /// (washes pre-composited via [`composite_over`]).
    fn aa_pairs() -> Vec<(&'static str, Color, Color)> {
        let zebra_over_surface = composite_over(dp::ROW_ZEBRA, dp::SURFACE);
        let accent_muted_over_surface = composite_over(dp::ACCENT_MUTED, dp::SURFACE);
        vec![
            // header title + row/kv text
            ("TEXT_PRIMARY on SURFACE", dp::TEXT_PRIMARY, dp::SURFACE),
            (
                "TEXT_PRIMARY on SURFACE_ELEVATED (header band)",
                dp::TEXT_PRIMARY,
                dp::SURFACE_ELEVATED,
            ),
            (
                "TEXT_PRIMARY on SURFACE_SUNKEN (well)",
                dp::TEXT_PRIMARY,
                dp::SURFACE_SUNKEN,
            ),
            ("TEXT_PRIMARY on RAIL", dp::TEXT_PRIMARY, dp::RAIL),
            (
                "TEXT_PRIMARY on ROW_ZEBRA-over-SURFACE",
                dp::TEXT_PRIMARY,
                zebra_over_surface,
            ),
            (
                "TEXT_PRIMARY on selected-row wash (ACCENT_MUTED over SURFACE)",
                dp::TEXT_PRIMARY,
                accent_muted_over_surface,
            ),
            // section labels + kv keys use SECONDARY (not TERTIARY) on SURFACE
            (
                "TEXT_SECONDARY on SURFACE (section label / kv key)",
                dp::TEXT_SECONDARY,
                dp::SURFACE,
            ),
            (
                "TEXT_SECONDARY on SURFACE_ELEVATED",
                dp::TEXT_SECONDARY,
                dp::SURFACE_ELEVATED,
            ),
            ("TEXT_SECONDARY on RAIL", dp::TEXT_SECONDARY, dp::RAIL),
            // empty-state hint TERTIARY only on SURFACE / SUNKEN
            (
                "TEXT_TERTIARY on SURFACE (hint)",
                dp::TEXT_TERTIARY,
                dp::SURFACE,
            ),
            (
                "TEXT_TERTIARY on SURFACE_SUNKEN (units in well)",
                dp::TEXT_TERTIARY,
                dp::SURFACE_SUNKEN,
            ),
            // DANGER as text only on SURFACE / SUNKEN (over-budget ms)
            ("DANGER text on SURFACE", dp::DANGER, dp::SURFACE),
            (
                "DANGER text on SURFACE_SUNKEN",
                dp::DANGER,
                dp::SURFACE_SUNKEN,
            ),
            // WARN as ARMED-banner text on SURFACE
            ("WARN text on SURFACE", dp::WARN, dp::SURFACE),
        ]
    }

    #[test]
    fn every_kit_text_pair_clears_aa() {
        for (label, text, surface) in aa_pairs() {
            let ratio = (text).contrast_against(surface);
            assert!(
                ratio >= AA,
                "{label}: contrast {ratio:.2} < AA {AA} — a kit text/surface \
                 pairing regressed below WCAG AA"
            );
        }
    }

    /// PINNED RULE 1 — `TEXT_TERTIARY` is NEVER placed on `SURFACE_ELEVATED`
    /// (it fails AA there ≈ 3.9:1); section labels/kv keys use `TEXT_SECONDARY`
    /// on elevated. Asserting the NEGATIVE keeps the rule honest.
    #[test]
    fn tertiary_off_elevated_is_the_pinned_rule() {
        let ratio = (dp::TEXT_TERTIARY).contrast_against(dp::SURFACE_ELEVATED);
        assert!(
            ratio < AA,
            "TEXT_TERTIARY on SURFACE_ELEVATED is {ratio:.2} — if this ever \
             clears AA the pinned 'tertiary off elevated' rule is moot; the \
             kit still must not rely on it (use SECONDARY on elevated)"
        );
    }

    /// PINNED RULE 2 — `DANGER` is text ONLY on `SURFACE` / `SURFACE_SUNKEN`;
    /// on `SURFACE_ELEVATED` it fails AA (≈ 4.07:1) so it is used as a
    /// fill/dot there, never as text.
    #[test]
    fn danger_text_off_elevated_is_the_pinned_rule() {
        let ratio = (dp::DANGER).contrast_against(dp::SURFACE_ELEVATED);
        assert!(
            ratio < AA,
            "DANGER as TEXT on SURFACE_ELEVATED is {ratio:.2} — the kit must \
             use DANGER as fill/dot on elevated, not text"
        );
    }

    /// PINNED RULE 3 — `ACCENT` is NEVER text: `TEXT_PRIMARY` on solid
    /// `ACCENT` fails AA (≈ 3.3:1), so ACCENT is only ever a left-bar / ring /
    /// border / underline; active chips keep the `ACCENT_MUTED` wash +
    /// `TEXT_PRIMARY`.
    #[test]
    fn accent_never_text_is_the_pinned_rule() {
        let accent_opaque = dp::ACCENT.with_alpha(0xFF);
        let ratio = (dp::TEXT_PRIMARY).contrast_against(accent_opaque);
        assert!(
            ratio < AA,
            "TEXT_PRIMARY on solid ACCENT is {ratio:.2} — ACCENT must never be \
             a text background; use the ACCENT_MUTED wash instead"
        );
    }

    /// `composite_over` is straight-alpha source-over: a=0 → base, a=255 →
    /// over. Guards the helper the washes + the AA measurements depend on.
    #[test]
    fn composite_over_endpoints() {
        let base = dp::SURFACE;
        assert_eq!(composite_over(Color::from_rgba_u32(0x00000000), base), base);
        let opaque = Color::from_rgba_u32(0x30D158FF);
        assert_eq!(composite_over(opaque, base), Color::rgb(0x30, 0xD1, 0x58));
    }
}
