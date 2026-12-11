//! **P4.9.8 (fc-1) — FrameworkChrome → legible RENDERED pixels
//! (installed ≠ legible), through the production HeadlessHarness path.**
//!
//! TC.1b (`openapp-widget/tests/seam_tc1b_frameworkchrome_window_themes_over_no_theme_app.rs`)
//! proves a `WindowKind::FrameworkChrome` window resolves the system
//! theme (subscription **installed**) — STRUCTURALLY, via
//! `Runtime::has_theme_subscription()` / `theme_for_test()`, never via a
//! pixel. This file pairs the **rendered-pixel legibility** complement:
//! in a forced-Dark `.no_theme()` host, the canonical FrameworkChrome
//! production caller — the DevTools window mounting `DevToolsRoot` — is
//! driven through `HeadlessHarness::tick` (the PRODUCTION paint path, not
//! a synthetic `PaintCtx::new` shortcut per D5), and the rendered chrome
//! text region is asserted ≥4.5:1.
//!
//! # Why this is THROUGH-RUNTIME (D5 — production reachability)
//!
//! The dt-contrast-1 arms paint `DevToolsRoot::paint` directly with a
//! `from_theme` cascade. fc-1 instead drives the FULL production stack:
//! `WidgetApp::new(DevToolsRoot).no_theme()` → `window_created` with
//! `WindowKind::FrameworkChrome` (the `|| is_framework_chrome` theme-gate
//! conjunct fires) → `HeadlessHarness::tick` → `Runtime::tick` →
//! `Runtime::paint`. The chrome text the user sees is what this samples.
//!
//! # AP#18 revert-replay (load-bearing) — HONEST SCOPE
//!
//! TC.1b's structural revert drops the `|| is_framework_chrome` conjunct
//! in `App::window_created` (`crates/openapp-widget/src/app.rs:1896`) →
//! the chrome window stops subscribing → its runtime stays at
//! `ComputedStyle::root_default`. For the STRUCTURAL TC.1b assertion
//! (`has_theme_subscription()`) that revert is decisive.
//!
//! For the PIXEL arm here, the maker verified the honest scope: dropping
//! the gate alone does NOT collapse `DevToolsRoot`'s rendered contrast,
//! because `DevToolsRoot::paint` routes a `root_default` cascade through
//! `chrome_fallback::resolve_chrome_paint`'s COHERENT fallback (`#333336`
//! bg + forced-WHITE text ≈ 12.6:1) — the legibility floor added
//! precisely so the un-themed path stays legible. So the load-bearing
//! pixel-collapse mutation for fc-1 is the COMBINED revert that the
//! dt-contrast-1 root_default arm names: drop the gate (→ root_default)
//! AND revert `resolve_chrome_paint`'s forced-WHITE → BLACK → the
//! literal 1.67:1 black-on-`#333336` pair → this arm goes RED. Restore
//! both → GREEN.
//!
//! This honest split is itself the witness fc-1 names: theming-installed
//! (TC.1b) is NECESSARY but, thanks to the fallback floor, the DevTools
//! chrome is legible in BOTH the themed and the un-themed-but-fallback
//! paths — so "installed ≠ legible" is only a real GAP when the fallback
//! ALSO regresses. This arm pins the through-runtime themed render legible
//! and documents the exact combined mutation that re-REDs it.

#![forbid(unsafe_code)]

use openapp_devtools::DevToolsRoot;
use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::contrast::{region_contrast_ratio, ContrastError};
use openapp_paint::test_support::text_visibility::assert_pixels_present_in_region;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId, WindowKind};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WCAG_AA: f64 = 4.5;

const VIEWPORT: Size = Size {
    width: 560.0,
    height: 400.0,
};

// DevToolsRoot chrome layout (window_widget.rs): OUTER_PADDING=4,
// STATUS_HEIGHT=22. Status text band: y ∈ [4, 26], starts at x = 4+6.
fn status_region() -> Rect {
    Rect {
        origin: Point::new(8.0, 4.0),
        size: Size {
            width: 260.0,
            height: 22.0,
        },
    }
}

fn framebuffer_png(harness: &mut HeadlessHarness<WidgetApp>) -> Vec<u8> {
    let (w, h) = harness.physical_size();
    let rgba = harness.framebuffer_rgba();
    let row_bytes = (w as usize) * 4;
    let mut buf = Vec::new();
    {
        let mut e = png::Encoder::new(&mut buf, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut writer = e.write_header().expect("png header");
        // The harness reads back Premul RGBA; the contrast helper only
        // needs the RGB clusters, which Premul preserves for the opaque
        // chrome fills/glyphs sampled here.
        let _ = row_bytes;
        writer.write_image_data(&rgba).expect("png write");
    }
    buf
}

// SEAM-TEST-TAXONOMY: cell=fc-1; kind=ship-gate; mechanism=a WindowKind::FrameworkChrome DevTools window in a forced-Dark .no_theme() app, driven through HeadlessHarness::tick (production paint path), renders its chrome status text at ≥4.5:1 — the rendered-pixel complement to TC.1b's structural subscription witness
#[test]
fn fc_framework_chrome_window_renders_legible_dark() {
    on_main(|| {
        // Forced-Dark host — the chrome window's resolved theme is dark,
        // so a themed chrome paints white-on-dark (legible) and an
        // un-themed one would stay at root_default.
        #[allow(unused_variables)]
        let dark_guard = force_system_theme_for_test(Theme::dark());

        // The inspected app opts OUT of theming for its own content
        // (`.no_theme()`), EXACTLY like the counter binary that hosts
        // DevTools (`examples/counter/src/lib.rs:268-270`). The DevTools
        // window themes ONLY via the FrameworkChrome KIND gate.
        let body = || {
            WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            }))
        };
        let mut app = WidgetApp::new(body).no_theme();
        assert!(
            app.theme_explicitly_disabled(),
            "precondition: .no_theme() flips the opt-out so the chrome \
             window themes ONLY via the `|| is_framework_chrome` gate."
        );

        // Create the MAIN window (the one the harness paints) AS
        // FrameworkChrome — the production DevTools window kind
        // (`open_devtools_window` declares `WindowKind::FrameworkChrome`).
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default()
            .title("framework-inspector")
            .kind(WindowKind::FrameworkChrome);
        app.window_created(WindowId::MAIN, &cfg, &main_handle);

        // Sanity: the FrameworkChrome MAIN window themed despite the
        // app's `.no_theme()` (the structural TC.1b claim) — its resolved
        // ctx.theme background is opaque (NOT root_default's TRANSPARENT).
        {
            let rt = app
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime allocated by window_created");
            assert!(
                rt.has_theme_subscription(),
                "precondition (TC.1b structural): the FrameworkChrome MAIN \
                 window must theme via the kind gate even under .no_theme()."
            );
        }

        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // Two ticks: first settles the theme-signal effect flush + the
        // active-pane registration; second paints the chrome with the
        // dark cascade fully resolved.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let png = framebuffer_png(&mut harness);
        let region = status_region();

        // In dark mode the chrome text is WHITE (the LIGHT side of the
        // midpoint). Pair with text-presence so a misplaced region fails
        // as "no text", not a silent single-cluster pass.
        if let Err(e) = assert_pixels_present_in_region(&png, region, /*fg_dark*/ false, 20) {
            panic!(
                "[P4.9.8 fc-1] FrameworkChrome DevTools window (forced-Dark, \
                 through HeadlessHarness): status text not structurally present \
                 — {e}. The chrome rendered no legible text."
            );
        }
        match region_contrast_ratio(&png, region) {
            Ok(ratio) => assert!(
                ratio >= WCAG_AA,
                "[P4.9.8 fc-1] FrameworkChrome DevTools window driven through \
                 HeadlessHarness::tick in a forced-Dark .no_theme() host must \
                 render chrome text at >= {WCAG_AA}:1 (themed ⇒ LEGIBLE, not \
                 merely subscription-installed); got {ratio:.2}:1. AP#18: drop \
                 `|| is_framework_chrome` in app.rs (→ root_default) AND revert \
                 chrome_fallback's forced-WHITE → BLACK → the literal 1.67:1 \
                 user-found pair → RED."
            ),
            Err(ContrastError::SingleClusterRegion { mean_luminance }) => panic!(
                "[P4.9.8 fc-1] status region is a SINGLE luminance cluster \
                 (mean L={mean_luminance:.3}) — the chrome rendered no text / \
                 dark-on-dark. A single cluster is a FAIL."
            ),
            Err(e) => panic!("[P4.9.8 fc-1] contrast helper failed: {e}"),
        }
    });
}
