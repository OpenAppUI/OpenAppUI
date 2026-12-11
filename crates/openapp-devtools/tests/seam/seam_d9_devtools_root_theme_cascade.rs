//! D9 chrome-base witness — `DevToolsRoot`'s paint body grounds the window
//! in the **fixed Graphite Rail chrome base** (`devtools_palette::BG`).
//!
//! # du-03 SUPERSEDES the original P4.27a `ctx.theme.background` cascade
//!
//! The original P4.27a D9 contract had `DevToolsRoot` read
//! `ctx.theme.background` per paint so the window chrome tracked the inspected
//! app's light/dark theme. The **du-02 palette migration + du-03 Graphite Rail
//! shell** replace that with a DELIBERATELY theme-INDEPENDENT graphite chrome:
//! the DevTools window is a distinctive fixed-dark inspector surface (design
//! SSOT `docs/build/devtools-upgrade/SPEC.md`, tokens in
//! `inner/devtools_palette.rs`), NOT a mirror of the inspected theme. The paint
//! body's first solid fill is now `fill_rrect(bounds, 0.0, Solid(dp::BG))`
//! (`window_widget.rs` ~L801) — a fixed `#07080B` graphite ground — and every
//! chrome layer above it (status bar, rail, chips) is a fixed `dp::*` token.
//!
//! So the two paint-body witnesses below are re-homed onto the NEW intentional
//! invariant: the chrome base is the FIXED `dp::BG`, identical under light and
//! dark theme (theme-independent), NOT `ctx.theme.background`. VISUAL CHANGE
//! (noted in the du-03 commit): the DevTools window ground is now graphite
//! `#07080B` in both themes rather than the ~`#1E1E1E` dark / light theme
//! background. Band-aid-immune: if the paint reverted to reading
//! `ctx.theme.background`, the first fill would differ between light and dark
//! and would not equal `dp::BG`, re-REDing both witnesses.
//!
//! The P4.29 theme-palette contrast assertions further down are UNAFFECTED by
//! du-03 (they read `openapp_style::Theme` palettes directly, not the DevTools
//! chrome) and are left exactly as-is.
//!
//! # Witness shape — MockPainter call recording
//!
//! `DevToolsRoot::paint` records its `FillRrect` / `FillRect` calls into a
//! `MockPainter`; the first recorded solid fill is the window-ground
//! `fill_rrect(bounds, dp::BG)`. Asserting that ARGB is the canonical
//! structural witness for the chrome base.

use std::num::NonZeroU64;

use openapp_devtools::{devtools_palette as dp, DevToolsRoot};
use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::contrast::contrast_ratio;
use openapp_paint::test_support::MockPainter;
use openapp_paint::Paint;
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{Renderable, WidgetArena};

// P4.29 — WCAG AA threshold for normal text (4.5:1). Used by the
// theme-palette contrast assertions below.
const WCAG_AA_NORMAL_TEXT: f64 = 4.5;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn paint_with_theme(theme: &Theme) -> MockPainter {
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(
            openapp_platform::WindowId::MAIN,
            openapp_platform::WindowId::MAIN,
        )
    });
    let cs = ComputedStyle::from_theme(theme);
    let arena = WidgetArena::new();
    let mut painter = MockPainter::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).expect("non-zero"));
    let ctx = openapp_widget::PaintCtx::new(&mut painter, cs.clone(), 1.0, widget_id, &arena);
    let mut ctx = openapp_devtools::in_instrument_palette(ctx);
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 600.0,
            height: 400.0,
        },
    };
    root.paint(&mut ctx, bounds);
    painter
}

fn extract_solid_color_argb(p: &Paint) -> Option<(u8, u8, u8, u8)> {
    match p {
        Paint::Solid(c) => Some((c.a(), c.r(), c.g(), c.b())),
        _ => None,
    }
}

// SEAM-WITNESS-DIAGNOSTIC: du-03 D9 chrome-base witness; band-aid-immune (a revert to reading ctx.theme.background makes the first fill differ light-vs-dark and not equal dp::BG)
// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=mechanism-witness; mechanism=DevToolsRoot::paint grounds the window in the FIXED Graphite Rail chrome base dp::BG, identical (theme-independent) under Theme::light() and Theme::dark()
#[test]
fn devtools_root_paints_fixed_graphite_chrome_independent_of_theme() {
    on_main(|| {
        let light_painter = paint_with_theme(&Theme::light());
        let dark_painter = paint_with_theme(&Theme::dark());

        let light_argbs: Vec<(u8, u8, u8, u8)> = light_painter
            .rect_fill_calls()
            .filter_map(|(_, p)| extract_solid_color_argb(p))
            .collect();
        let dark_argbs: Vec<(u8, u8, u8, u8)> = dark_painter
            .rect_fill_calls()
            .filter_map(|(_, p)| extract_solid_color_argb(p))
            .collect();

        assert!(
            !light_argbs.is_empty() && !dark_argbs.is_empty(),
            "DevToolsRoot::paint must emit at least one Solid-fill call (the chrome ground) under each theme"
        );

        // du-03: the Graphite Rail chrome is DELIBERATELY theme-independent —
        // the first solid fill is the fixed dp::BG ground under BOTH themes, so
        // the recorded fill sequences are identical. (The original P4.27a
        // contract asserted they DIFFER because the chrome then read
        // ctx.theme.background; du-02/du-03 supersede that — see the banner.)
        let bg = (dp::BG.a(), dp::BG.r(), dp::BG.g(), dp::BG.b());
        assert_eq!(
            light_argbs[0], bg,
            "du-03 D9: the DevTools chrome ground must be the FIXED Graphite Rail dp::BG under light theme (theme-independent inspector chrome); got {:?}, expected dp::BG={bg:?}",
            light_argbs[0]
        );
        assert_eq!(
            dark_argbs, light_argbs,
            "du-03 D9: the Graphite Rail chrome is theme-INDEPENDENT — the recorded Solid-fill sequence must be identical under Theme::light() and Theme::dark() (both grounded in the fixed dp::* tokens). If these differ, the paint is reading ctx.theme.* again; light={light_argbs:?} dark={dark_argbs:?}"
        );
    });
}

// SEAM-WITNESS-DIAGNOSTIC: du-03 D9 chrome-base structural witness — the FIRST recorded Solid fill is the fixed Graphite Rail dp::BG ground
// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=mechanism-witness; mechanism=DevToolsRoot paint's FIRST Solid-fill is Paint::Solid(dp::BG), the fixed graphite window ground the du-03 shell paints before the status bar + rail
//
// du-03 update: the DevToolsRoot paint body's FIRST Solid-fill is the
// window-ground `fill_rrect(bounds, 0.0, Solid(dp::BG))` (window_widget.rs
// ~L801); the status bar, rail, and chips paint fixed dp::* tokens on top of
// it. The original P4.27a/b contract expected this first fill to be
// `ctx.theme.background`; du-02/du-03 supersede that with the theme-independent
// Graphite Rail base (see the module banner). VISUAL CHANGE noted in the du-03
// commit.
#[test]
fn devtools_root_first_fill_is_the_graphite_chrome_base() {
    on_main(|| {
        let painter = paint_with_theme(&Theme::dark());
        let argbs: Vec<(u8, u8, u8, u8)> = painter
            .rect_fill_calls()
            .filter_map(|(_, p)| extract_solid_color_argb(p))
            .collect();
        assert!(
            !argbs.is_empty(),
            "DevToolsRoot::paint must emit at least one Solid-fill call (the chrome ground)"
        );
        let expected = (dp::BG.a(), dp::BG.r(), dp::BG.g(), dp::BG.b());
        assert_eq!(
            argbs[0], expected,
            "du-03 D9: DevToolsRoot paint's FIRST Solid-fill must be the fixed Graphite Rail chrome base dp::BG (#07080B) — the theme-independent window ground the du-03 shell paints before the status bar + rail. Got {:?}, expected dp::BG={expected:?}. (Superseding the P4.27a ctx.theme.background cascade — see the module banner.)",
            argbs[0]
        );
    });
}

// ─── P4.29 — Theme-palette contrast assertions (palette-level) ─────────────
//
// User-found 2026-05-20: DevTools text was rendered dark-on-dark. The
// SHA-difference D9 witness (above) passes as long as light/dark
// palettes produce different Paint values — even if BOTH palettes pair
// text against a near-identical background. This palette-level check
// asserts the WCAG ≥4.5:1 contrast contract for the canonical
// `on_background` text-on-background pair in BOTH themes.
//
// This complements the rendered-PNG sample-driven contrast assertions
// in `seam_d9_devtools_root_png_goldens.rs`. Palette-level: catches
// palette construction defects. PNG-level: catches paint-body defects
// (e.g., the body using a chrome-overlay color for text instead of
// `theme.on_background`).

// SEAM-WITNESS-DIAGNOSTIC: P4.29 — theme palette on_background-vs-background contrast must meet WCAG AA in both themes
// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=mechanism-witness; mechanism=Theme palette pairs on_background+background such that contrast(fg, bg) >= 4.5
#[test]
fn p4_29_theme_on_background_contrast_wcag_aa_light() {
    on_main(|| {
        let t = Theme::light();
        let ratio = contrast_ratio(t.on_background, t.background);
        assert!(
            ratio >= WCAG_AA_NORMAL_TEXT,
            "[P4.29] Theme::light(): on_background-on-background contrast must \
             be ≥{WCAG_AA_NORMAL_TEXT}:1 (WCAG AA); got {ratio:.2}. Palette \
             defect — choose a higher-contrast on_background color."
        );
    });
}

// SEAM-WITNESS-DIAGNOSTIC: P4.29 — theme palette on_background-vs-background contrast must meet WCAG AA in dark theme — guards the user-found defect class
// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=mechanism-witness; mechanism=Theme palette pairs on_background+background such that contrast(fg, bg) >= 4.5
#[test]
fn p4_29_theme_on_background_contrast_wcag_aa_dark() {
    on_main(|| {
        let t = Theme::dark();
        let ratio = contrast_ratio(t.on_background, t.background);
        assert!(
            ratio >= WCAG_AA_NORMAL_TEXT,
            "[P4.29] Theme::dark(): on_background-on-background contrast must \
             be ≥{WCAG_AA_NORMAL_TEXT}:1 (WCAG AA); got {ratio:.2}. \
             USER-FOUND DEFECT CLASS — guards against the 2026-05-20 \
             dark-on-dark text bug."
        );
    });
}

// SEAM-WITNESS-DIAGNOSTIC: P4.29 — on_primary-on-primary contrast must meet WCAG AA in both themes (button labels)
// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=mechanism-witness; mechanism=Theme palette pairs on_primary+primary such that contrast(fg, bg) >= 4.5
#[test]
fn p4_29_theme_on_primary_contrast_wcag_aa_light() {
    on_main(|| {
        let t = Theme::light();
        let ratio = contrast_ratio(t.on_primary, t.primary);
        assert!(
            ratio >= WCAG_AA_NORMAL_TEXT,
            "[P4.29] Theme::light(): on_primary-on-primary contrast must be \
             ≥{WCAG_AA_NORMAL_TEXT}:1 (WCAG AA — button labels); got {ratio:.2}."
        );
    });
}

// SEAM-WITNESS-DIAGNOSTIC: P4.29 — on_primary-on-primary contrast must meet WCAG AA in dark theme
// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=mechanism-witness; mechanism=Theme palette pairs on_primary+primary such that contrast(fg, bg) >= 4.5
#[test]
fn p4_29_theme_on_primary_contrast_wcag_aa_dark() {
    on_main(|| {
        let t = Theme::dark();
        let ratio = contrast_ratio(t.on_primary, t.primary);
        assert!(
            ratio >= WCAG_AA_NORMAL_TEXT,
            "[P4.29] Theme::dark(): on_primary-on-primary contrast must be \
             ≥{WCAG_AA_NORMAL_TEXT}:1 (WCAG AA — button labels); got {ratio:.2}."
        );
    });
}
