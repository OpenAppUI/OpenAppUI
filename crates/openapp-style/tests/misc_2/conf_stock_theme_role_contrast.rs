//! **theme-roles** — every colour role has a readable pair in EVERY stock
//! theme.
//!
//! The contract (owner-approved): each fill role and its `on_*` ink clear WCAG
//! 4.5:1, the body and muted inks clear 4.5:1 on both the background and the
//! surface, and `error` as a non-text graphic (the spell squiggle, the
//! flame-graph budget line — `defaults::error_graphic`) clears 3:1 on the
//! background AND the surface; the Error badge's derived fill
//! (`defaults::badge_fill`) clears the small-glyph bar under its ink. Pixels
//! move to meet it; the contract does not bend. (The rendered badge-glyph bar lives in the widgets'
//! `v22ld_badge_label_legible_each_theme_red`; the measured table behind the
//! stock `error` pairs is in `palette.rs` next to `ERROR_FILL`.)
//!
//! The constructor list is not trusted: a source scan of `theme.rs` finds
//! every `pub fn <name>() -> Self` inside `impl Theme`, and a stock theme that
//! is missing from [`STOCK`] fails here, so a future theme cannot skip the
//! contract.
//!
//! focus-outline adds the keyboard focus ring: it clears 3:1 as a graphic on
//! the background AND the surface (a ring inside a card or dialog is the
//! common case). The ring is `primary`, nudged by
//! `defaults::focus_outline` where `primary` alone falls short — the raw
//! stock dark `primary` is 2.98:1 on the dark surface.
//!
//! RED before theme-roles: the stock `error` red failed its white ink
//! (3.55 / 3.41) and the DevTools graphite accent failed its ink (3.31).
//! A dark white-ink red (#D70015) also failed as a graphic on the dark
//! surface (2.59), which is why theme-roles inked the dark `error` black;
//! owner-look replaced that with ONE white-ink red (#E5001C, then the
//! owner's #EB0014) whose thin graphic and small-glyph uses are derived.

use openapp_paint::Color;
use openapp_style::contrast::{
    disabled_text_nominal_target, min_opacity_clearing, selection_pair_nominal_target,
    SELECTION_GRAPHIC_TARGET,
};
use openapp_style::{defaults, AccessibilityPreferences, Theme, ThemeDiagnostic, ThemeSpec};
use openapp_style::{ColorRole, GroundRole, ThemeColor};

/// A stock theme's constructor.
type ThemeCtor = fn() -> Theme;

/// Every stock `Theme` constructor, by name.
const STOCK: &[(&str, ThemeCtor)] = &[
    ("light", Theme::light),
    ("dark", Theme::dark),
    ("devtools_graphite", Theme::devtools_graphite),
    ("system", Theme::system),
];

const TEXT: f64 = 4.5;
const GRAPHIC: f64 = 3.0;

fn pairs(t: &Theme) -> Vec<(&'static str, Color, Color, f64)> {
    vec![
        ("primary / on_primary", t.primary, t.on_primary, TEXT),
        (
            "secondary / on_secondary",
            t.secondary,
            t.on_secondary,
            TEXT,
        ),
        ("error / on_error", t.error, t.on_error, TEXT),
        ("success / on_success", t.success, t.on_success, TEXT),
        ("warning / on_warning", t.warning, t.on_warning, TEXT),
        ("info / on_info", t.info, t.on_info, TEXT),
        // The stock pair's RENDERED bar (its antialiased label at 4.5:1) is
        // the command-palette pixel probes' (card `w3-03`); the selection as
        // a GRAPHIC is `every_stock_selection_clears_the_graphic_bar_or_says_why`.
        (
            "selection / on_selection",
            t.selection,
            t.on_selection,
            TEXT,
        ),
        (
            "background / on_background",
            t.background,
            t.on_background,
            TEXT,
        ),
        ("surface / on_background", t.surface, t.on_background, TEXT),
        (
            "background / on_background_muted",
            t.background,
            t.on_background_muted,
            TEXT,
        ),
        (
            "surface / on_background_muted",
            t.surface,
            t.on_background_muted,
            TEXT,
        ),
        (
            "background / error_graphic",
            t.background,
            openapp_style::defaults::error_graphic(t, t.background),
            GRAPHIC,
        ),
        (
            "surface / error_graphic",
            t.surface,
            openapp_style::defaults::error_graphic(t, t.surface),
            GRAPHIC,
        ),
        (
            "badge_fill / on_error (11px glyph)",
            openapp_style::defaults::badge_fill(t),
            t.on_error,
            openapp_style::stock_literals::BADGE_GLYPH_CONTRAST,
        ),
        (
            "background / focus ring (graphic)",
            t.background,
            defaults::focus_outline(t).resolve(t).color,
            GRAPHIC,
        ),
        (
            "surface / focus ring (graphic)",
            t.surface,
            defaults::focus_outline(t).resolve(t).color,
            GRAPHIC,
        ),
    ]
}

#[test]
fn every_stock_theme_pairs_clear_aa() {
    let mut failures = Vec::new();
    for (name, ctor) in STOCK {
        let theme = ctor();
        for (pair, a, b, min) in pairs(&theme) {
            let ratio = (a).contrast_against(b);
            if ratio < min {
                failures.push(format!("Theme::{name}(): {pair} is {ratio:.2}:1 (< {min})"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "stock role pairs below their contrast bar:\n  {}",
        failures.join("\n  ")
    );
}

/// Card `w3-03` (ruled): there is NO stock selection literal — every stock
/// theme's `selection` IS the derivation of its `primary` by the one rule a
/// brand theme gets through `ThemeSpec::with_primary`, under the stock ink
/// (`on_selection` = `on_primary`). A hand-set stock selection drifts from
/// the rule and fails here.
#[test]
fn every_stock_selection_is_the_derivation_of_its_primary() {
    let mut failures = Vec::new();
    for (name, ctor) in STOCK {
        let t = ctor();
        if t.on_selection != t.on_primary {
            failures.push(format!(
                "Theme::{name}(): on_selection is not the primary's ink"
            ));
        }
        let derived = ThemeSpec::from_roles(t.clone(), t.is_dark())
            .with_primary(t.primary)
            .resolve()
            .selection;
        if t.selection != derived {
            failures.push(format!(
                "Theme::{name}(): selection {:?} is not the derivation of its primary ({derived:?})",
                t.selection
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "a stock selection off the one derivation rule:\n  {}",
        failures.join("\n  ")
    );
}

/// Every ground a `muted_ink` can sit on, off the page: every ground of
/// [`GroundRole::all`] (complete by construction) except the two page grounds.
/// `GroundRole` is `#[non_exhaustive]`; the exhaustive page / brand split this
/// filter relies on is pinned at home, by `openapp-style`'s
/// `only_background_and_surface_are_page_grounds`, so a NEW ground is a
/// compile error there instead of a silent gap here.
fn brand_grounds() -> Vec<GroundRole> {
    GroundRole::all()
        .iter()
        .copied()
        .filter(|g| !matches!(g, GroundRole::Background | GroundRole::Surface))
        .collect()
}

fn role(t: &Theme, r: ColorRole) -> Color {
    ThemeColor::from(r).resolve(t)
}

/// The two increase-contrast floors, re-derived from the stock themes by the
/// one solver: `(disabled, muted)`.
fn derived_floors() -> (f32, f32) {
    let mut prefs = AccessibilityPreferences::default();
    prefs.increase_contrast = true;
    let mut disabled = 0.0_f32;
    let mut muted = 0.0_f32;
    for (name, ctor) in STOCK {
        let t = ctor().adapted_for_accessibility(&prefs);
        let d = min_opacity_clearing(
            t.on_background,
            t.surface,
            disabled_text_nominal_target(t.on_background),
        )
        .unwrap_or(1.0);
        eprintln!(
            "W303FLOOR disabled Theme::{name}() IC: {d:.4} ({})",
            (d * 255.0).round()
        );
        disabled = disabled.max(d);
        for g in brand_grounds() {
            let (ink, fill) = (role(&t, g.ink()), role(&t, g.role()));
            let m =
                min_opacity_clearing(ink, fill, selection_pair_nominal_target(ink)).unwrap_or(1.0);
            eprintln!(
                "W303FLOOR muted Theme::{name}() IC {g:?}: {m:.4} ({})",
                (m * 255.0).round()
            );
            muted = muted.max(m);
        }
    }
    (disabled, muted)
}

/// Card `w3-03` (owner: "as long as they are compliant"): the two
/// increase-contrast floors are the solver's answer, not a guess — a floor
/// LOWERED below its derivation (or raised above it) fails here. The page
/// grounds carry the muted ROLE, which must itself clear 4.5:1 there.
#[test]
fn every_increase_contrast_floor_is_its_derivation() {
    let (disabled, muted) = derived_floors();
    assert_eq!(
        openapp_style::stock_literals::HIGH_CONTRAST_DISABLED_OPACITY,
        disabled,
        "the disabled floor is the smallest opacity at which every stock theme's \
         disabled body ink renders at 3:1 on its surface under increase contrast"
    );
    assert_eq!(
        openapp_style::stock_literals::HIGH_CONTRAST_MUTED_OPACITY,
        muted,
        "the muted floor is the smallest opacity at which the muted ink renders at \
         4.5:1 on every brand / status / selection ground under increase contrast"
    );
    let mut prefs = AccessibilityPreferences::default();
    prefs.increase_contrast = true;
    for (name, ctor) in STOCK {
        for t in [ctor(), ctor().adapted_for_accessibility(&prefs)] {
            for ground in [t.background, t.surface] {
                let r = (t.on_background_muted).contrast_against(ground);
                assert!(
                    r >= TEXT,
                    "Theme::{name}(): the muted role is {r:.2}:1 on its page ground"
                );
            }
        }
    }
}

/// Card `w3-03`: every stock theme's disabled dim IS its derivation at the
/// owner's `T = 3.0` — the picked column (light 0.418, dark 0.344) by
/// construction, byte for byte as the layer composites.
#[test]
fn every_stock_disabled_opacity_is_its_derivation() {
    for (name, ctor) in STOCK {
        let t = ctor();
        assert_eq!(
            t.disabled_opacity,
            t.derived_disabled_opacity(),
            "Theme::{name}()"
        );
    }
    let byte = |o: f32| (o * 255.0).round() as u8;
    assert_eq!(
        byte(Theme::light().disabled_opacity),
        byte(0.418),
        "the picked light column"
    );
    assert_eq!(
        byte(Theme::dark().disabled_opacity),
        byte(0.344),
        "the picked dark column"
    );
}

/// The selection is a STATE graphic too: it clears 3:1 on the background AND
/// the surface of every stock theme — or, where no fill can clear that bar
/// while its pair holds (card `w3-03`, ruled: the pair beats the graphic bar),
/// the theme's `ThemeSpec::diagnostics` names exactly the bar it gave up, at
/// the ratio the fill reaches. A shortfall nothing reports fails.
#[test]
fn every_stock_selection_clears_the_graphic_bar_or_says_why() {
    let mut failures = Vec::new();
    for (name, ctor) in STOCK {
        let t = ctor();
        let vs_background = (t.selection).contrast_against(t.background);
        let vs_surface = (t.selection).contrast_against(t.surface);
        let diagnostics = ThemeSpec::from_roles(t.clone(), t.is_dark()).diagnostics();
        let clears =
            vs_background >= SELECTION_GRAPHIC_TARGET && vs_surface >= SELECTION_GRAPHIC_TARGET;
        let reported = diagnostics.iter().any(|d| {
            matches!(
                d,
                ThemeDiagnostic::SelectionGraphicBarUnmet { fill, vs_background: b, vs_surface: s, .. }
                    if *fill == t.selection && *b == vs_background && *s == vs_surface
            )
        });
        if clears != diagnostics.is_empty() || (!clears && !reported) {
            failures.push(format!(
                "Theme::{name}(): selection {vs_background:.2} / {vs_surface:.2}:1 on \
                 background / surface, diagnostics {diagnostics:?}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "a stock selection graphic shortfall nothing reports (or a report without one):\n  {}",
        failures.join("\n  ")
    );
}

/// `increase_contrast` strengthens the muted ink against the snapped backdrop
/// to the ENHANCED text level, 7:1 (card `w5-151`, plan gate R4) — and moves it
/// only where it falls short: an ink that already clears 7:1 on the pole stays.
#[test]
fn increase_contrast_strengthens_the_muted_ink_to_the_enhanced_level_only_where_short() {
    let mut prefs = AccessibilityPreferences::default();
    prefs.increase_contrast = true;
    for (name, ctor) in STOCK {
        let theme = ctor();
        let adapted = theme.adapted_for_accessibility(&prefs);
        let pole = adapted.background;
        let ratio = adapted.on_background_muted.contrast_against(pole);
        assert!(
            ratio >= 7.0,
            "Theme::{name}(): the adapted muted ink is {ratio:.2}:1 on the pole (< 7)"
        );
        if theme.on_background_muted.contrast_against(pole) >= 7.0 {
            assert_eq!(
                adapted.on_background_muted, theme.on_background_muted,
                "Theme::{name}(): a muted ink that already clears 7:1 on the pole is left alone"
            );
        }
    }
}

/// The constructor list above is complete: every `pub fn <name>() -> Self` in
/// an `impl Theme` block of `theme.rs` is in [`STOCK`].
#[test]
fn every_stock_constructor_is_checked() {
    let src = include_str!("../../src/theme.rs");
    let mut found = Vec::new();
    for block in src.split("\nimpl Theme {").skip(1) {
        let body = block.split("\nimpl ").next().unwrap_or(block);
        for line in body.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("pub fn ") {
                if let Some((name, sig)) = rest.split_once('(') {
                    if sig.starts_with(") -> Self") || sig.starts_with(") -> Theme") {
                        found.push(name.to_string());
                    }
                }
            }
        }
    }
    assert!(
        !found.is_empty(),
        "the scan found no Theme constructor: the parser rotted"
    );
    let missing: Vec<_> = found
        .iter()
        .filter(|n| !STOCK.iter().any(|(s, _)| s == n))
        .collect();
    assert!(
        missing.is_empty(),
        "stock Theme constructors not covered by the contrast contract: {missing:?}"
    );
}

/// `src` over the opaque `ground`, per sRGB channel (the painter's blend).
fn over(src: Color, ground: Color) -> Color {
    let a = f64::from(src.a()) / 255.0;
    let ch = |s: u8, g: u8| (f64::from(s) * a + f64::from(g) * (1.0 - a)).round() as u8;
    Color::rgb(
        ch(src.r(), ground.r()),
        ch(src.g(), ground.g()),
        ch(src.b(), ground.b()),
    )
}

/// The grounds a control sits on: the window, a card, a neutral panel.
fn grounds(t: &Theme) -> [(&'static str, Color); 3] {
    [
        ("background", t.background),
        ("surface", t.surface),
        ("secondary", t.secondary),
    ]
}

/// **rule-stragglers** — `defaults::border` is a control's only silhouette
/// (a field frame, a Switch track, a trigger), so WCAG 1.4.11 applies: once
/// composited, it clears 3:1 against every ground in every stock theme.
#[test]
fn the_border_ink_clears_3_to_1_on_every_ground() {
    let mut failures = Vec::new();
    for (name, ctor) in STOCK {
        let theme = ctor();
        let border = openapp_style::defaults::border(&theme);
        for (ground_name, ground) in grounds(&theme) {
            let ratio = (over(border, ground)).contrast_against(ground);
            if ratio < GRAPHIC {
                failures.push(format!(
                    "Theme::{name}(): border on the {ground_name} is {ratio:.2}:1 (< {GRAPHIC})"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "the derived border ink below 3:1:\n  {}",
        failures.join("\n  ")
    );
}

/// **rule-stragglers** — a scroll thumb is an interactive affordance: painted
/// over its `defaults::scroll_track` strip on every ground, it clears 3:1
/// against that strip in every stock theme.
#[test]
fn the_scroll_thumb_clears_3_to_1_over_its_track() {
    let mut failures = Vec::new();
    for (name, ctor) in STOCK {
        let theme = ctor();
        let thumb = openapp_style::defaults::scroll_thumb(&theme);
        let track = openapp_style::defaults::scroll_track(&theme);
        for (ground_name, ground) in grounds(&theme) {
            let base = over(track, ground);
            let ratio = (over(thumb, base)).contrast_against(base);
            if ratio < GRAPHIC {
                failures.push(format!(
                    "Theme::{name}(): thumb over the track on the {ground_name} is \
                     {ratio:.2}:1 (< {GRAPHIC})"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "the scroll thumb below 3:1 over its track:\n  {}",
        failures.join("\n  ")
    );
}

/// The ring clears its bar under increase-contrast too (the adapted roles are
/// what the window root actually paints with).
#[test]
fn the_focus_ring_clears_3_to_1_under_increase_contrast() {
    let mut prefs = AccessibilityPreferences::default();
    prefs.increase_contrast = true;
    let mut failures = Vec::new();
    for (name, ctor) in STOCK {
        let t = ctor().adapted_for_accessibility(&prefs);
        let ring = defaults::focus_outline(&t).resolve(&t).color;
        for (ground, c) in [("background", t.background), ("surface", t.surface)] {
            let ratio = (c).contrast_against(ring);
            if ratio < GRAPHIC {
                failures.push(format!(
                    "Theme::{name}() adapted: ring on {ground} {ratio:.2}:1"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Where the brand `primary` already clears both grounds the ring IS
/// `primary` (opaque): the derivation only moves a colour that needs it.
#[test]
fn the_focus_ring_is_primary_where_primary_already_clears() {
    let t = Theme::light();
    assert!((t.background).contrast_against(t.primary) >= GRAPHIC);
    assert!((t.surface).contrast_against(t.primary) >= GRAPHIC);
    assert_eq!(defaults::focus_outline(&t).resolve(&t).color, t.primary);
}

/// **owner-look (2026-09-19)** — ONE vivid stock red: every stock theme's
/// `error` is the SAME colour, inked WHITE, and the pair clears the normal
/// 4.5:1 contract (no owner exemption). The thin-graphic and small-glyph
/// needs are met by DERIVATIONS (`defaults::error_graphic`,
/// `defaults::badge_fill`), never by a second stock red per mode.
#[test]
fn the_stock_error_is_one_red_with_white_ink_in_every_theme() {
    let white = Color::rgb(0xFF, 0xFF, 0xFF);
    let one = Theme::light().error;
    let mut failures = Vec::new();
    for (name, ctor) in STOCK {
        let theme = ctor();
        if theme.error != one {
            failures.push(format!(
                "Theme::{name}(): error {:?} differs from the light theme's {one:?}",
                theme.error
            ));
        }
        if theme.on_error != white {
            failures.push(format!(
                "Theme::{name}(): on_error {:?} is not white",
                theme.on_error
            ));
        }
        let ratio = (theme.error).contrast_against(theme.on_error);
        if ratio < TEXT {
            failures.push(format!(
                "Theme::{name}(): error / on_error is {ratio:.2}:1 (< {TEXT})"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "owner-look: one red with white ink:\n  {}",
        failures.join("\n  ")
    );
}
