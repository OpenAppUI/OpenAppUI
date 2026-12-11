//! **P4.9.8 (dt-contrast-1) — the COMPOSITED DevTools chrome contrast
//! witness (the original 1.67:1 defect site).**
//!
//! The existing `seam_d9_devtools_root_png_goldens.rs` applies the
//! contrast helper only to the **status line + tab strip** of a
//! `DevToolsRoot` rendered at a **96×64 placeholder size** on an
//! **empty/idle** chrome (no active-tab highlight, no pane data). The
//! composited site that actually exhibited the user-found 2026-05-20
//! dark-on-dark defect — the **active-tab highlight + underline + the
//! pane body** — was never sampled.
//!
//! This file is the **full-size, data-bearing** composited arm: a
//! `DevToolsRoot` at 560×400. It asserts `region_contrast_ratio >= 4.5:1`
//! in EACH theme for the SURVIVING composited sub-regions.
//!
//! # P4.7-COMPLETION (D8 tab-strip-inert CUT) — IN-LOCKSTEP MIGRATION
//!
//! This was a GREEN ship-gate that asserted FOUR composited sub-regions:
//! (1) status text band, (2) active-tab label-on-highlight, (3) active-tab
//! underline band, (4) pane-body text. The D8 active-tab-emphasis CUT
//! scheduled by the redx witness `p4_7_redx_tab_strip_inert.rs`
//! (`tab_strip_paints_no_active_emphasis_after_cut`, per-column-outlier
//! `dist < 4`) REMOVES the active-tab highlight + 2px underline paint from
//! `DevToolsRoot`. After the CUT, sub-regions (2) and (3) have NO painted
//! target, so their contrast sub-assertions are DROPPED here in lockstep
//! (asserting contrast on emphasis pixels the cut deletes would spuriously
//! RED against the correct cut code). The surviving coverage:
//!   • (1) the status text band — the strip's status text is preserved by
//!     the cut, so this sub-assertion stays and still greens; AND
//!   • (4) the pane-body text — already witnessed through the PRODUCTION
//!     runtime by `assert_pane_body_legible_through_runtime` (the only path
//!     that composites the SplitView body), unaffected by the emphasis cut.
//! The original 1.67:1 dark-on-dark defect class stays covered via (1)+(4).
//! is_red = FALSE: this is an edit of an existing GREEN gate to match the
//! cut end-state, gated on the SURVIVING legibility seam — NOT a new
//! behavioral RED (a clean behavioral RED here is infeasible; the redx
//! `p4_7_redx_tab_strip_inert.rs` IS the authoritative behavioral
//! end-state for the cut and stays untouched).
//! Registry pointer: docs/build/phase4.7-completion/INDEX.md.
//!
//! # The capture seam (D3 application pattern)
//!
//! Mirrors the canonical `seam_d9_devtools_root_png_goldens.rs:113-151`
//! direct-paint seam: build a Skia raster surface, `from_theme` cascade,
//! `DevToolsRoot::paint(...)` directly, encode to PNG, run
//! `region_contrast_ratio`. Identical to the shared contrast-probe
//! application pattern in `openapp-widgets/tests/common/contrast_probe.rs`
//! (kept local here because `openapp-devtools` cannot `#[path]`-include a
//! sibling crate's test module).
//!
//! # AP#15 diagnostic-first / AP#18 revert-replay (load-bearing)
//!
//! The themed (light/dark) renders are legible today (white-on-dark in
//! dark mode, ≈8–14:1 across all four sub-regions). The
//! **diagnostic-first RED** is produced by the **`root_default` render
//! variant** (the `.no_theme()` shape), which drives `DevToolsRoot::paint`
//! through `chrome_fallback::resolve_chrome_paint`'s FALLBACK branch
//! (`#333336` dark-grey bg + forced-WHITE text). With the
//! forced-light coherence fix in place that path is legible (≈6.5–10:1);
//! the literal **1.67:1** user-found pair is reproduced — and this arm
//! goes RED — by the AP#18 mutation:
//!
//! ```text
//! // crates/openapp-devtools/src/inner/chrome_fallback.rs::resolve_chrome_paint
//! _ => (Paint::Solid(DEVTOOLS_FALLBACK_BG), palette::NEUTRAL_SURFACE_WHITE)
//! // revert the forced-WHITE → BLACK (the pre-fix shape):
//! _ => (Paint::Solid(DEVTOOLS_FALLBACK_BG), Color::rgb(0,0,0))
//! ```
//!
//! Under that revert the four `root_default` sub-regions collapse to
//! **1.39–1.54:1** (verified by the P4.9.8 maker's mutation experiment)
//! — the literal black-on-`#333336` defect — and this arm fires RED.
//! Restore → GREEN. Load-bearing because it samples the PAINTED
//! pane/highlight/underline pixels, not a token or a SHA.
//!
//! Each sub-region is paired with `assert_pixels_present_in_region` so a
//! `SingleClusterRegion` (no text rendered at all) cannot masquerade as a
//! pass — the same defense the existing DevTools tests use.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_devtools::DevToolsRoot;
use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::test_support::contrast::{region_contrast_ratio, ContrastError};
use openapp_paint::test_support::text_visibility::assert_pixels_present_in_region;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{Renderable, WidgetArena};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// WCAG 2.1 AA contrast floor for normal text.
const WCAG_AA: f64 = 4.5;

/// Full chrome render size — large enough that the pane-body region is
/// not cropped (the idle 96×64 test crops at HEIGHT=64, so the pane body
/// + active-tab underline never render there).
const W: i32 = 560;
const H: i32 = 400;

/// `active_tab` driven NON-DEFAULT. Post the D8 tab-strip-inert CUT this
/// no longer moves any painted emphasis (the highlight + underline paint is
/// removed); it is kept ONLY as a precondition exercising the SURVIVING
/// `active_tab` Signal/accessors (the redx confirms the accessors stay —
/// only the active-emphasis PAINT is cut), so a regression that removed the
/// whole `active_tab` API (over-cutting beyond the minimal emphasis cut)
/// would fail to compile here.
const ACTIVE_TAB: usize = 3;

// DevToolsRoot chrome layout (window_widget.rs): OUTER_PADDING=4,
// STATUS_HEIGHT=22.
//   status:        y ∈ [4, 26]
//   pane body:     y ∈ [54, ...]  (witnessed through the production runtime)
// The header-strip / active-underline geometry that the dropped
// active-tab-emphasis sub-regions used is intentionally GONE — the D8 CUT
// removes that paint, so this gate no longer samples it.
const OUTER_PADDING: f32 = 4.0;
const STATUS_HEIGHT: f32 = 22.0;

fn surface_to_png_bytes(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let width = surface.width() as u32;
    let height = surface.height() as u32;
    let row_bytes = (width as usize) * 4;
    let mut rgba = vec![0u8; (height as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (width as i32, height as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");
    let mut buf = Vec::new();
    {
        let mut e = png::Encoder::new(&mut buf, width, height);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().expect("png header");
        w.write_image_data(&rgba).expect("png write");
    }
    buf
}

/// Render `DevToolsRoot` at full size under the given cascade, returning
/// the composited PNG bytes. Pre-clears to mid-grey so unpainted regions
/// are distinguishable (mirrors the existing golden test's sentinel clear).
fn render_composited(theme: &ComputedStyle) -> Vec<u8> {
    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0xFF, 0x80, 0x80, 0x80));
    let mut painter = build_test_painter(surface);

    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(
            openapp_platform::WindowId::MAIN,
            openapp_platform::WindowId::MAIN,
        )
    });
    // Drive a NON-DEFAULT active tab. Post the D8 CUT this paints NO
    // emphasis (the highlight/underline block is removed); it only
    // exercises the SURVIVING `active_tab` accessors as a precondition (so
    // an over-cut that removed the whole API breaks compilation here).
    root.set_active_tab(ACTIVE_TAB);
    assert_eq!(
        root.active_tab(),
        ACTIVE_TAB,
        "precondition: surviving active_tab accessor still set/reads {ACTIVE_TAB} (non-default 0)"
    );

    let arena = WidgetArena::new();
    let ctx = openapp_widget::PaintCtx::new(
        &mut painter as &mut dyn openapp_paint::Painter,
        theme.clone(),
        1.0,
        WidgetId::from_raw(NonZeroU64::new(1).expect("non-zero")),
        &arena,
    );
    let mut ctx = openapp_devtools::in_instrument_palette(ctx);
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: W as f32,
            height: H as f32,
        },
    };
    root.paint(&mut ctx, bounds);

    let mut s = drain_test_painter(painter).expect("painter yields surface");
    surface_to_png_bytes(&mut s)
}

fn status_region() -> openapp_geo::space::Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(OUTER_PADDING + 4.0, OUTER_PADDING),
        size: Size {
            width: 240.0,
            height: STATUS_HEIGHT,
        },
    }
}

// REMOVED in lockstep with the D8 tab-strip-inert CUT:
//   const N_TABS / fn tab_width / fn active_tab_x
//   fn active_tab_label_region   (the label-on-highlight emphasis region)
//   fn active_underline_region   (the 2px active-tab underline band)
// These located the active-tab EMPHASIS pixels (highlight bg + underline).
// The CUT removes that paint block, so the geometry has no painted target
// and the contrast sub-assertions that used it are dropped above.

/// Assert a composited sub-region clears WCAG AA, paired with a
/// text-presence check (a uniform region fails as "no text", not a
/// silent single-cluster pass).
fn assert_region_legible(png: &[u8], region: Rect, expected_fg_is_dark: bool, ctx: &str) {
    if let Err(e) = assert_pixels_present_in_region(png, region, expected_fg_is_dark, 20) {
        panic!(
            "[P4.9.8 dt-contrast-1] {ctx}: composited region has no text \
             structurally present — {e}. Either the highlight/underline/text \
             did not paint at the expected position, OR it blends into its \
             background (the user-found dark-on-dark class)."
        );
    }
    match region_contrast_ratio(png, region) {
        Ok(ratio) => assert!(
            ratio >= WCAG_AA,
            "[P4.9.8 dt-contrast-1] {ctx}: composited DevTools chrome contrast \
             must be >= {WCAG_AA}:1 (WCAG AA); got {ratio:.2}:1. This is the \
             original 1.67:1 user-found defect site (active-tab highlight + \
             underline + pane body). Per INDEX D8: do NOT lower the threshold \
             — spec a follow-on UX-fix card."
        ),
        Err(ContrastError::SingleClusterRegion { mean_luminance }) => panic!(
            "[P4.9.8 dt-contrast-1] {ctx}: composited region is a SINGLE \
             luminance cluster (mean L={mean_luminance:.3}) — no text rendered \
             OR fg == bg (the dark-on-dark defect). A single cluster is a FAIL."
        ),
        Err(e) => panic!("[P4.9.8 dt-contrast-1] {ctx}: contrast helper failed: {e}"),
    }
}

/// Run the composited CHROME sub-region assertion(s) for a given cascade.
/// `text_is_dark` says whether the chrome text is the DARK side of the
/// luminance midpoint (light theme → dark text; dark theme + root_default
/// fallback → light text).
///
/// P4.7-COMPLETION (D8 tab-strip-inert CUT) — IN-LOCKSTEP MIGRATION:
/// ----------------------------------------------------------------------
/// This gate ORIGINALLY asserted FOUR composited sub-regions (status text
/// band, active-tab label-on-highlight, active-tab underline band, pane
/// body). The active-tab-emphasis CUT scheduled by the redx witness
/// `p4_7_redx_tab_strip_inert.rs` (`tab_strip_paints_no_active_emphasis_
/// after_cut`, requiring per-column-outlier `dist < 4`) REMOVES the
/// active-tab highlight + 2px underline paint block from `DevToolsRoot`
/// (window_widget.rs active-emphasis paint, the strip block the redx
/// docstring cites ~L752-805 / the active-tab fill+underline ~L771-794).
/// After the CUT those two painted targets NO LONGER EXIST, so the
/// `active_tab_label_region()` (the label-on-highlight emphasis) and
/// `active_underline_region()` (the 2px underline band) contrast
/// sub-assertions are DROPPED here in lockstep — they would otherwise
/// assert contrast on emphasis pixels the cut deletes (a uniform header
/// band → `assert_pixels_present_in_region` sees no text-vs-highlight
/// structure → spurious RED against the correct cut code).
///
/// SURVIVING (band-aid-immune) coverage — these stay and still GREEN:
///   • the STATUS-line legibility sub-assertion below (the status band the
///     cut does NOT touch — the strip's status text is preserved), AND
///   • the composited PANE-BODY legibility, witnessed through the
///     PRODUCTION runtime by `assert_pane_body_legible_through_runtime`
///     (called by the themed test). The pane body composites ONLY through
///     the runtime paint walk (a direct `root.paint()` with no arena
///     registration leaves `split_view_id == None`), so its legibility was
///     ALREADY migrated off direct-paint in P4.7.9a-1 and is unaffected by
///     the emphasis cut. Coverage of the original 1.67:1 dark-on-dark
///     defect class is PRESERVED via these two seams, not dropped.
fn assert_composited_chrome_legible(theme: &ComputedStyle, text_is_dark: bool, label: &str) {
    let png = render_composited(theme);
    assert_region_legible(
        &png,
        status_region(),
        text_is_dark,
        &format!("{label} — status text band"),
    );
    // DROPPED in lockstep with the D8 tab-strip-inert CUT — the
    // active-tab label-on-highlight + the 2px underline band are no
    // longer painted (the emphasis paint block is removed), so their
    // contrast sub-assertions have no painted target:
    //   assert_region_legible(&png, active_tab_label_region(), ...);
    //   assert_region_legible(&png, active_underline_region(), ...);
    // The status band (above) + the production-runtime pane body keep the
    // dt-contrast-1 defect class covered.
}

/// P4.7.9a-1 — witness the COMPOSITED PANE-BODY legibility through the
/// PRODUCTION runtime (the only path that composites the SplitView body).
/// Drives a real `DevToolsRoot` frame via `HeadlessHarness`
/// (`install_devtools` → `openapp_widget::WidgetApp::new(DevToolsRoot)` → `tick`), encodes
/// the framebuffer to PNG, and runs the SAME `assert_pixels_present_in_region`
/// + `region_contrast_ratio >= WCAG_AA` pair over a body sub-region of the
/// leading FrameFlameGraph pane (the left-half split region). The harness
/// renders with a real theme, so the pane text is the light side of the
/// midpoint (light-on-dark body fallback `#333336`). This replaces the
/// pre-9a-1 direct-paint pane-body arm, keeping the composited pane body
/// under the WCAG-AA contrast floor.
fn assert_pane_body_legible_through_runtime(label: &str) {
    use openapp_platform::headless::DEFAULT_SIZE;

    let _ = openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
    let app = openapp_devtools::in_instrument_palette(openapp_widget::WidgetApp::new(|| {
        openapp_widget::WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
            DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                openapp_platform::WindowId::MAIN,
            )
        }))
    }));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let _ = harness.tick();

    // Encode the framebuffer to PNG (the contrast/text-visibility helpers
    // consume PNG bytes).
    let (pw, ph) = harness.physical_size();
    let rgba = harness.framebuffer_rgba();
    let mut png = Vec::new();
    {
        let mut e = png::Encoder::new(&mut png, pw, ph);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().expect("png header");
        w.write_image_data(&rgba).expect("png write");
    }

    // Sample the leading FrameFlameGraph region: left third of the window,
    // a band below the chrome (status+tab strip ≈ 54px logical; scale 1.0).
    let region = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(16.0, 90.0),
        size: Size {
            width: (DEFAULT_SIZE.width / 3.0).min(pw as f32 - 16.0),
            height: 80.0,
        },
    };
    // Harness body text is the LIGHT side of the midpoint (light-on-dark).
    let ctx = format!("{label} — pane-body text (production runtime)");
    if let Err(e) = assert_pixels_present_in_region(&png, region, /*fg_is_dark*/ false, 20) {
        panic!(
            "[P4.9.8 dt-contrast-1] {ctx}: the SplitView pane body composited \
             through the production runtime has no text structurally present — \
             {e}. The five core panes must render legible content in their \
             SplitView regions."
        );
    }
    match region_contrast_ratio(&png, region) {
        Ok(ratio) => assert!(
            ratio >= WCAG_AA,
            "[P4.9.8 dt-contrast-1] {ctx}: composited pane-body contrast must \
             be >= {WCAG_AA}:1 (WCAG AA); got {ratio:.2}:1. Per INDEX D8: do \
             NOT lower the threshold — spec a follow-on UX-fix card."
        ),
        Err(ContrastError::SingleClusterRegion { mean_luminance }) => panic!(
            "[P4.9.8 dt-contrast-1] {ctx}: pane-body region is a SINGLE \
             luminance cluster (mean L={mean_luminance:.3}) — no text rendered \
             OR fg == bg. A single cluster is a FAIL."
        ),
        Err(e) => panic!("[P4.9.8 dt-contrast-1] {ctx}: contrast helper failed: {e}"),
    }
}

// SEAM-TEST-TAXONOMY: cell=dt-contrast-1; kind=ship-gate; mechanism=full-size DevTools chrome (status band + composited pane-body) rendered under each theme meets WCAG AA (≥4.5:1) — the surviving composited 1.67:1 defect-class sites after the D8 tab-strip-inert CUT dropped the active-tab label-on-highlight + underline-band sub-regions in lockstep, sampled at the rendered-pixel level
#[test]
fn dt_contrast_composited_chrome_active_tab_each_theme() {
    on_main(|| {
        // Light theme: dark text on light background.
        assert_composited_chrome_legible(
            &ComputedStyle::from_theme(&Theme::light()),
            /*text_is_dark*/ true,
            "DevTools light theme",
        );
        // Dark theme: light (white) text on dark background.
        assert_composited_chrome_legible(
            &ComputedStyle::from_theme(&Theme::dark()),
            /*text_is_dark*/ false,
            "DevTools dark theme",
        );
        // Composited PANE BODY (the SplitView region) through the
        // production runtime — the surviving dt-contrast-1 sub-region that
        // composites only through the runtime paint walk (unaffected by the
        // D8 active-tab-emphasis cut).
        assert_pane_body_legible_through_runtime("DevTools composited");
    });
}

// SEAM-TEST-TAXONOMY: cell=dt-contrast-1; kind=diagnostic; mechanism=the .no_theme()/root_default fallback path through chrome_fallback::resolve_chrome_paint (#333336 bg + forced-WHITE text) renders the composited chrome legibly (≥4.5:1) — the AP#18 forced-light-branch revert re-creates the literal 1.67:1 user-found pair
#[test]
fn dt_contrast_composited_chrome_root_default_fallback_legible() {
    on_main(|| {
        // The `root_default` cascade is the `.no_theme()` shape — it
        // drives DevToolsRoot::paint through resolve_chrome_paint's
        // FALLBACK branch (#333336 dark-grey bg + forced-WHITE text). The
        // forced-light coherence fix keeps this legible (≈6.5–10:1).
        //
        // AP#18 REVERT-REPLAY (verified by the maker, NOT a permanent
        // edit): revert resolve_chrome_paint's forced-WHITE → BLACK in
        // `chrome_fallback.rs` → the surviving status-band sub-region (and,
        // via the themed test, the pane body) collapses to 1.39–1.54:1 (the
        // literal black-on-#333336 user-found defect) and this arm fires
        // RED. Restore → GREEN. Load-bearing because it samples the PAINTED
        // fallback pixels, not a token. (The dropped active-tab emphasis
        // sub-regions are no longer painted post the D8 cut.)
        //
        // Text is the LIGHT side (forced-WHITE) of the midpoint.
        assert_composited_chrome_legible(
            &ComputedStyle::root_default(),
            /*text_is_dark*/ false,
            "DevTools root_default fallback path",
        );
    });
}
