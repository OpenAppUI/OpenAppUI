//! **P4.2.0c Sub-B / Phase 4.3 TC.3a — MenuBar paint-body pixel probe
//! (the real D2.5 / D9 paint-body witness).**
//!
//! # Why this probe exists
//!
//! `p4-theme-fix4` Sub-E.2 made `paint_menu_bar_strip` read
//! `theme.surface` for the strip backdrop instead of the pre-fix4
//! hardcoded `FALLBACK_MENU_BAR_BACKDROP` literal. The fix4 sibling
//! (`seam_p4_theme_fix4_menubar_meets_wcag_aa.rs`) asserts only a
//! palette differential and stays GREEN under a paint-body revert (the
//! D2.5 overclaim the cold verifier `af43b53e1bf7521fc` caught).
//!
//! This probe is the paint-body witness. It mounts a `MenuBar` as the
//! arena root through the production runtime path (`WidgetApp::new` →
//! `window_created` default-flip → `HeadlessHarness::tick`), samples the
//! rendered framebuffer at the strip-backdrop center via `pixel_at`, and
//! asserts the sampled pixel is the cascaded dark-theme `theme.surface`
//! (`NEUTRAL_SURFACE_DARK = #2C2C2E`), NOT the pre-fix4
//! `FALLBACK_MENU_BAR_BACKDROP` (`#ECECECFF`, light grey).
//!
//! # AP#18 revert-replay arm (load-bearing)
//!
//! Revert `crates/openapp-widgets/src/menu_bar.rs`'s
//! `let backdrop_color = solid_or_fallback(&theme.surface, FALLBACK_MENU_BAR_BACKDROP);`
//! to the bare literal `let backdrop_color = FALLBACK_MENU_BAR_BACKDROP;`
//! → the sampled pixel reads light grey (`#ECECEC`) and the assertion
//! below fires RED with the sampled-pixel diagnostic. Restore → GREEN.
//!
//! # Production caller (AP#11)
//!
//! `MenuBar::new(def)` is mounted as the arena root and painted by
//! `Runtime::paint`'s `paint_subtree` walk →
//! `<MenuBar as Renderable>::paint` → `paint_menu_bar_strip` — the same
//! strip helper the runtime-overlay path
//! and `examples/*` menu bars use through the arena root. No
//! synthetic widget copy.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{palette, Theme};
use openapp_widget::WidgetApp;
use openapp_widgets::MenuBar;

/// Per-channel tolerance for the strip-backdrop sample. The backdrop is
/// an OPAQUE solid fill of `theme.surface`, so only Skia's
/// Premul/RGBA8888 readback ±1 applies. `8` matches the P4.2.0c spec and
/// is far below the ~145/channel gap between `NEUTRAL_SURFACE_DARK`
/// (#2C2C2E) and `FALLBACK_MENU_BAR_BACKDROP` (#ECECEC).
const TOLERANCE: u8 = 8;

fn within(a: u8, b: u8, tol: u8) -> bool {
    a.abs_diff(b) <= tol
}

// SEAM-TEST-TAXONOMY: kind=paint-body-pixel-witness; cell=D2 × L4; mechanism=menubar_paint_body_reads_ctx_theme_in_dark_mode
/// **TC.3a AC5 / P4.2.0c AC5 — MenuBar strip paint body samples the
/// dark cascade `theme.surface` at the strip-backdrop center.**
#[test]
fn seam_p4_2_0c_menubar_paint_body_samples_dark_theme() {
    common::on_main(|| {
        // Force a dark host appearance. Ghost-let bound as `dark_guard`
        // (AP#20) so audit-ap11 counts the production caller.
        #[allow(unused_variables)]
        let dark_guard = force_system_theme_for_test(Theme::dark());

        // Minimal `MenuDef` with one top-level submenu item — captured
        // at construction via `MenuBar::new(def)` so the paint body does
        // NOT consult the per-window registry (deterministic framing per
        // P4.2.0c Sub-B maker note).
        let def = MenuDef::new("App", vec![MenuItem::submenu(MenuDef::new("File", vec![]))]);
        let menu_bar = || WidgetApp::root(MenuBar::new(def));

        // Production runtime path; NO theme chain → default-flip
        // auto-installs the system signal resolved to dark.
        let mut app = WidgetApp::new_once(menu_bar);
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("p4-2-0c-menubar-dark");
        app.window_created(WindowId::MAIN, &cfg, &main_handle);

        let viewport = Size {
            width: 600.0,
            height: 400.0,
        };
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = viewport;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Two ticks: first settles the theme-signal effect flush; second
        // paints with the dark cascade fully resolved.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // The MenuBar root is laid out at origin (0,0); its strip fills
        // the painted bounds top-down. The 28px-high strip's backdrop
        // center is (300, 14).
        let [r, g, b, _a] = harness.pixel_at(300, 14);
        let expected: Color = palette::NEUTRAL_SURFACE_DARK; // #2C2C2E

        let backdrop_matches = within(r, expected.r(), TOLERANCE)
            && within(g, expected.g(), TOLERANCE)
            && within(b, expected.b(), TOLERANCE);

        assert!(
            backdrop_matches,
            "[P4.2.0c Sub-B / TC.3a] MenuBar strip paint body MUST sample \
             the dark-cascade `theme.surface` (NEUTRAL_SURFACE_DARK = \
             #{:02X}{:02X}{:02X}) at the strip-backdrop center (300, 14). \
             Got sampled pixel #{r:02X}{g:02X}{b:02X} (tolerance \
             {TOLERANCE}/channel). AP#18 mutation target: revert \
             `menu_bar.rs`'s `let backdrop_color = \
             solid_or_fallback(&theme.surface, FALLBACK_MENU_BAR_BACKDROP);` \
             to the bare literal `FALLBACK_MENU_BAR_BACKDROP` (#ECECECFF) \
             → the strip paints light grey and this assertion fires RED \
             with the light-grey-fallback sampled-pixel diagnostic. The \
             fix4 palette-differential sibling does NOT catch that revert \
             — this pixel probe does.",
            expected.r(),
            expected.g(),
            expected.b(),
        );

        // Discrimination guard — the sample must NOT be the light-grey
        // pre-fix4 fallback (#ECECEC).
        let light_grey = r > 0xD0 && g > 0xD0 && b > 0xD0;
        assert!(
            !light_grey,
            "[P4.2.0c Sub-B / TC.3a] MenuBar strip sampled light-grey \
             #{r:02X}{g:02X}{b:02X} — the pre-fix4 FALLBACK_MENU_BAR_BACKDROP \
             (#ECECEC) reached the pixel. The strip paint body did NOT read \
             the dark-cascade `theme.surface`. This is the D2.5 regression \
             the probe witnesses (AP#18 revert observed)."
        );
    });
}
