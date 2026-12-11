//! Property sweep — `Theme::adapted_for_accessibility` over ARBITRARY
//! role colors (the deferral-audit consumer for `increase_contrast` /
//! `reduce_transparency`).
//!
//! The deterministic witnesses in `behav_theme_accessibility_adapt.rs`
//! pin the stock themes + hand-picked hostile cases; this sweep pins
//! the DEFENSIVE TOTALITY contract across the color space: whatever
//! roles an app ships (brand colors, user themes, corrupt values), the
//! adapted theme (a) never panics, (b) reaches the WCAG AAA floor on
//! the load-bearing pairs when high contrast is requested, (c) keeps
//! the D3 resolved-palettes-are-a-pure-function-of-roles invariant,
//! and (d) opacification changes ALPHA ONLY, on partially-transparent
//! values only, idempotently.

use openapp_paint::Color;

use openapp_style::{AccessibilityPreferences, Theme};
use proptest::prelude::*;

fn prefs(increase_contrast: bool, reduce_transparency: bool) -> AccessibilityPreferences {
    let mut p = AccessibilityPreferences::default();
    p.increase_contrast = increase_contrast;
    p.reduce_transparency = reduce_transparency;
    p
}

/// An arbitrary color across the full RGBA space.
fn any_color() -> impl Strategy<Value = Color> {
    any::<u32>().prop_map(Color::from_rgba_u32)
}

/// Every colour role of a theme, by name — the transform's input surface.
fn roles(t: &Theme) -> [(&'static str, Color); 18] {
    [
        ("primary", t.primary),
        ("on_primary", t.on_primary),
        ("secondary", t.secondary),
        ("on_secondary", t.on_secondary),
        ("background", t.background),
        ("surface", t.surface),
        ("on_background", t.on_background),
        ("on_background_muted", t.on_background_muted),
        ("error", t.error),
        ("on_error", t.on_error),
        ("success", t.success),
        ("on_success", t.on_success),
        ("warning", t.warning),
        ("on_warning", t.on_warning),
        ("info", t.info),
        ("on_info", t.on_info),
        ("selection", t.selection),
        ("on_selection", t.on_selection),
    ]
}

/// A theme whose EIGHTEEN role colors are all arbitrary, over both mode
/// families (the roles are the transform's input surface).
fn any_role_theme() -> impl Strategy<Value = Theme> {
    (any::<bool>(), proptest::array::uniform18(any_color())).prop_map(|(dark, c)| {
        let mut t = if dark { Theme::dark() } else { Theme::light() };
        t.primary = c[0];
        t.on_primary = c[1];
        t.secondary = c[2];
        t.on_secondary = c[3];
        t.background = c[4];
        t.surface = c[5];
        t.on_background = c[6];
        t.on_background_muted = c[7];
        t.error = c[8];
        t.on_error = c[9];
        t.success = c[10];
        t.on_success = c[11];
        t.warning = c[12];
        t.on_warning = c[13];
        t.info = c[14];
        t.on_info = c[15];
        t.selection = c[16];
        t.on_selection = c[17];
        t
    })
}

proptest! {
    /// HIGH CONTRAST IS TOTAL AND DELIVERS AAA for arbitrary roles:
    /// default text vs window/surface AND every fill role vs its OWN `on_*`
    /// ink reach >= 7.0, the muted ink vs window/surface reaches >= 4.5, the
    /// authoritative mode bit survives, and no input panics the transform.
    #[test]
    fn high_contrast_reaches_aaa_for_arbitrary_roles(base in any_role_theme()) {
        let hc = base.adapted_for_accessibility(&prefs(true, false));
        prop_assert_eq!(hc.is_dark(), base.is_dark(), "mode bit must survive");
        prop_assert!(
            (hc.on_background).contrast_against(hc.background) >= 7.0,
            "default text vs background must reach AAA; got {:.2}",
            (hc.on_background).contrast_against(hc.background)
        );
        prop_assert!(
            (hc.on_background).contrast_against(hc.surface) >= 7.0,
            "default text vs surface must reach AAA; got {:.2}",
            (hc.on_background).contrast_against(hc.surface)
        );
        for (name, fill, ink) in [
            ("primary", hc.primary, hc.on_primary),
            ("secondary", hc.secondary, hc.on_secondary),
            ("error", hc.error, hc.on_error),
            ("success", hc.success, hc.on_success),
            ("warning", hc.warning, hc.on_warning),
            ("info", hc.info, hc.on_info),
        ] {
            prop_assert!(
                (ink).contrast_against(fill) >= 7.0,
                "{} vs its own ink must reach AAA; got {:.2}",
                name,
                (ink).contrast_against(fill)
            );
        }
        for backdrop in [hc.background, hc.surface] {
            prop_assert!(
                (hc.on_background_muted).contrast_against(backdrop) >= 4.5,
                "muted text vs the backdrop must reach AA; got {:.2}",
                (hc.on_background_muted).contrast_against(backdrop)
            );
        }
    }

    /// D3 UNDER ARBITRARY ROLES (CARD B1): the button packs are a PURE FUNCTION
    /// of the adapted roles — the accent packs' base fill follows the adapted
    /// `primary` / `error` roles. There is no stored second palette source at
    /// all now (the pack is resolved on read by `defaults::button_slots`), so a
    /// desync is structurally impossible whatever the input colors.
    #[test]
    fn high_contrast_keeps_d3_for_arbitrary_roles(base in any_role_theme()) {
        let hc = base.adapted_for_accessibility(&prefs(true, false));
        // `Paint` is deliberately non-`PartialEq` (C1), so extract the solid
        // Color from each accent pack's base fill and compare Colors.
        let solid = |slots: openapp_style::StyleSlots| -> Option<openapp_paint::Color> {
            match slots.base.and_then(|s| s.background).map(|b| b.resolve(&hc)) {
                Some(openapp_paint::Paint::Solid(c)) => Some(c),
                _ => None,
            }
        };
        let primary = solid(openapp_style::defaults::button_slots(&hc, openapp_style::ButtonVariantKind::Primary));
        let destructive = solid(openapp_style::defaults::button_slots(&hc, openapp_style::ButtonVariantKind::Destructive));
        prop_assert_eq!(
            primary,
            Some(hc.primary),
            "the Primary pack fill must follow the adapted primary role"
        );
        prop_assert_eq!(
            destructive,
            Some(hc.error),
            "the Destructive pack fill must follow the adapted error role"
        );
    }

    /// OPACIFY IS ALPHA-ONLY AND PARTIAL-ALPHA-ONLY on the role
    /// surface: RGB survives byte-for-byte; alpha maps 0→0 (no-fill
    /// stays no-fill), partial→255, 255→255.
    #[test]
    fn reduce_transparency_is_alpha_only_on_roles(base in any_role_theme()) {
        let rt = base.adapted_for_accessibility(&prefs(false, true));
        for ((name, before), (_, after)) in roles(&base).into_iter().zip(roles(&rt)) {
            prop_assert_eq!(
                (after.r(), after.g(), after.b()),
                (before.r(), before.g(), before.b()),
                "{} hue must survive opacification", name
            );
            let want_alpha = if before.a() == 0 { 0 } else { 0xFF };
            prop_assert_eq!(
                after.a(), want_alpha,
                "{} alpha must map 0→0 / nonzero→0xFF; got {} from {}",
                name, after.a(), before.a()
            );
        }
    }

    /// IDENTITY + IDEMPOTENCE over the whole flag square: all-off is
    /// byte-identical; every flag combination is a fixpoint on its own
    /// output (the ingestion edge may re-run the transform on adapted
    /// values without drift).
    #[test]
    fn identity_and_idempotence(
        base in any_role_theme(),
        contrast in any::<bool>(),
        transparency in any::<bool>(),
    ) {
        prop_assert_eq!(
            &base.adapted_for_accessibility(&prefs(false, false)),
            &base,
            "all-off prefs must be the identity"
        );
        let p = prefs(contrast, transparency);
        let once = base.adapted_for_accessibility(&p);
        prop_assert_eq!(
            &once.adapted_for_accessibility(&p),
            &once,
            "the transform must be idempotent for flags ({}, {})",
            contrast,
            transparency
        );
    }

    /// FLAG COMPOSITION: both flags together equal
    /// contrast-then-transparency applied sequentially — the documented
    /// composition order, pinned so a future refactor cannot silently
    /// reorder into a different result.
    #[test]
    fn both_flags_equal_sequential_composition(base in any_role_theme()) {
        let both = base.adapted_for_accessibility(&prefs(true, true));
        let sequential = base
            .adapted_for_accessibility(&prefs(true, false))
            .adapted_for_accessibility(&prefs(false, true));
        prop_assert_eq!(&both, &sequential);
    }
}
