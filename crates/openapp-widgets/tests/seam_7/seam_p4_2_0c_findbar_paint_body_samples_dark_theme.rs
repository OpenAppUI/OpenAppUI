//! **P4.2.0c Sub-A / Phase 4.3 TC.3a — FindBar paint-body pixel probe
//! (the real D2.5 / D9 paint-body witness).**
//!
//! # Why this probe exists
//!
//! `p4-theme-fix4` shipped Sub-E widget-side theme adoption for FindBar
//! — its paint body now reads `ctx.app_theme().surface` for the chrome
//! backdrop instead of the pre-fix4 hardcoded `FALLBACK_BACKDROP_COLOR`
//! literal. The fix4 sibling test
//! (`seam_p4_theme_fix4_findbar_meets_wcag_aa.rs`) asserts only a
//! **palette differential** — `ComputedStyle::from_theme(&Theme::dark())`
//! ≠ the hardcoded literal — which the cold verifier
//! (`af43b53e1bf7521fc`) disproved as a paint-body witness: reverting the
//! paint-body `ctx.app_theme().surface` read leaves that test GREEN because it
//! never calls `FindBar::paint`.
//!
//! This probe is the antidote (Entry 2 §D2.5 close-condition #4). It
//! mounts a FindBar overlay through the **production runtime path**
//! (`WidgetApp::new` → `window_created` default-flip → `HeadlessHarness::tick`),
//! samples the rendered framebuffer at the bar-rect center via
//! `pixel_at`, and asserts the sampled pixel is the cascaded dark-theme
//! `theme.surface` (`NEUTRAL_SURFACE_DARK = #2C2C2E`), NOT the pre-fix4
//! `FALLBACK_BACKDROP_COLOR` (`#FFFFFFEE`, near-white).
//!
//! # AP#18 revert-replay arm (load-bearing)
//!
//! Revert `crates/openapp-widgets/src/find_bar.rs` paint body's
//! `let backdrop_color = solid_or_fallback(&ctx.app_theme().surface, FALLBACK_BACKDROP_COLOR);`
//! to the bare literal `let backdrop_color = FALLBACK_BACKDROP_COLOR;`
//! → the sampled pixel reads near-white (`#ECECEC`-ish, the `0xEE`-alpha
//! white composited over the dark clear) and the assertion below fires
//! RED with the sampled-pixel diagnostic. Restore → GREEN. Unlike the
//! fix4 palette-differential test, this probe DOES catch the revert
//! because it consumes the actual painted pixel.
//!
//! # Production caller (AP#11)
//!
//! The FindBar overlay is surfaced via the per-window
//! `FindBarController` (`WindowHandle::find_bar().show()`) — the same
//! controller path `examples/text-playground` uses for its Cmd+F find
//! bar — and painted by `Runtime::paint`'s overlay pass
//! (`runtime.rs:5375`, `bar.paint(&mut ctx, viewport)` →
//! `<FindBar as FindBarOverlay>::paint`). No synthetic widget copy.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, FindBarController, UiEvent, WindowConfig, WindowId};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{palette, Theme};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Stub root. The FindBar paints as a runtime OVERLAY (post-subtree),
//    so the root content is irrelevant to the sampled backdrop pixel; a
//    minimal leaf keeps the mount deterministic. ─────────────────────
struct StubRoot;

impl Renderable for StubRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for StubRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "StubRoot"
    }
}

/// Per-channel tolerance for the backdrop sample. The backdrop is an
/// OPAQUE solid fill of `theme.surface` over the dark clear, so there is
/// no alpha-composite rounding to absorb — only Skia's Premul/RGBA8888
/// readback ±1. `8` matches the P4.2.0c spec (region_diff defaults) and
/// is far below the ~190/channel discrimination gap between
/// `NEUTRAL_SURFACE_DARK` (#2C2C2E) and the near-white fallback.
const TOLERANCE: u8 = 8;

fn within(a: u8, b: u8, tol: u8) -> bool {
    a.abs_diff(b) <= tol
}

// SEAM-TEST-TAXONOMY: kind=paint-body-pixel-witness; cell=D2 × L4; mechanism=findbar_paint_body_reads_ctx_theme_in_dark_mode
/// **TC.3a AC4 / P4.2.0c AC4 — FindBar paint body samples the dark
/// cascade `theme.surface` at the bar-rect center.**
#[test]
fn seam_p4_2_0c_findbar_paint_body_samples_dark_theme() {
    common::on_main(|| {
        // Force a dark host appearance for the whole test body. Bound
        // as `dark_guard` (NOT `_dark_guard`) per the AP#20 ghost-let
        // convention so the audit-ap11 walker counts this as a real
        // production caller of `force_system_theme_for_test`.
        #[allow(unused_variables)]
        let dark_guard = force_system_theme_for_test(Theme::dark());

        // The findable registry factory must be installed so
        // `Runtime::surface_find_bar` mints a concrete `FindBar`
        // (the no-target bar still paints the theme-sourced backdrop).
        // phase6.7 (p6-7-20) — the find bar now embeds a real search
        // `TextField`, which `surface_find_bar` drains into the arena
        // (`overlay_register_children` → `insert_dyn` → `register_text_model`
        // → live `Caret`). That registration needs openapp-text's text-model
        // factory installed (token `>= 1`, SA49). This raw `openapp_widget::
        // WidgetApp` test installs registry factories by hand (the umbrella
        // `openapp::WidgetApp::new` auto-installs BOTH in production via
        // `install_default_factories`); mirror that production contract so the
        // embedded field's caret allocates instead of hitting the
        // NoopTextModelRegistry. Observable (the dark-theme backdrop pixel
        // sample) is unchanged — this only provisions the harness for the
        // embed.
        openapp_text::caret::install_default_text_model_registry_factory();

        // Construct the app through the production runtime path. NO
        // theme chain → the `window_created` default-flip seam
        // (Phase 4.3 TC.1a `ThemeIntent::FollowSystem`) auto-installs
        // `Theme::system_signal()`, which the forced reader resolves to
        // `Theme::dark()`.
        let mut app = WidgetApp::new(|| WidgetApp::root(StubRoot))
            .with_find_bar(openapp_widgets::find_bar_surface);
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("p4-2-0c-findbar-dark");
        app.window_created(WindowId::MAIN, &cfg, &main_handle);

        // Surface the FindBar via its per-window controller — the same
        // path the Cmd+F keybinding and `examples/text-playground` use.
        // `show()` enqueues a `FindBarCommand::Show`; the next event
        // dispatch drains it through `surface_find_bar`, which installs
        // the bar into the runtime's overlay slot.
        let controller: FindBarController = main_handle.find_bar();
        controller.show();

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

        // Drain the Show command (a no-op-result FocusGained dispatch
        // routes through `Runtime::dispatch_event` →
        // `drain_find_bar_commands` → `surface_find_bar`), then paint.
        let _ = harness.dispatch_event(&UiEvent::FocusGained);
        // Two ticks: first frame settles theme-signal effect flush +
        // overlay registration; second frame paints with the dark
        // cascade fully resolved.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Bar-rect for a 600×400 viewport (find_bar.rs::compute_bar_rect):
        //   x = 600 - BAR_WIDTH(400) - MARGIN(12) = 188   (find_bar.rs:834/1019)
        //   y = MARGIN(12)
        //   size = 400 × BAR_HEIGHT(36)                    (find_bar.rs:839)
        // The bar-rect CENTER (388, 30) now lands on the INSET search-field box
        // (`compute_search_field_rect`: left=213, top=16, h=28 → the mixed
        // field-glass fill #555557, NOT the bare backdrop). So sample the BARE
        // dark backdrop in the top vertical-inset band ABOVE the search field:
        //   x = bar center = 188 + 400/2 = 388 (far from the radius-10 pill
        //       corners AND from the far-left disclosure chevron / magnifier),
        //   y = 14 = 2px below the bar top (12) and 2px above the search-field
        //       top (bar.y + SEARCH_FIELD_VERT_INSET(4) = 16) — inside the
        //       opaque pill, above the inset field, so the topmost paint op is
        //       the bar-backdrop `theme.surface` fill. (Empirically #2C2C2E.)
        let [r, g, b, _a] = harness.pixel_at(388, 14);
        let expected: Color = palette::NEUTRAL_SURFACE_DARK; // #2C2C2E

        let backdrop_matches = within(r, expected.r(), TOLERANCE)
            && within(g, expected.g(), TOLERANCE)
            && within(b, expected.b(), TOLERANCE);

        assert!(
            backdrop_matches,
            "[P4.2.0c Sub-A / TC.3a] FindBar paint body MUST sample the \
             dark-cascade `theme.surface` (NEUTRAL_SURFACE_DARK = \
             #{:02X}{:02X}{:02X}) on the bare backdrop above the search field \
             (388, 14). Got \
             sampled pixel #{r:02X}{g:02X}{b:02X} (tolerance {TOLERANCE}/channel). \
             AP#18 mutation target: revert `find_bar.rs`'s \
             `let backdrop_color = solid_or_fallback(&ctx.app_theme().surface, \
             FALLBACK_BACKDROP_COLOR);` to the bare literal \
             `FALLBACK_BACKDROP_COLOR` (#FFFFFFEE) → the FindBar paints a \
             near-white backdrop over the dark clear (~#ECECEC) and this \
             assertion fires RED with the white-ish-fallback sampled-pixel \
             diagnostic. The fix4 palette-differential sibling does NOT \
             catch that revert — this pixel probe does.",
            expected.r(),
            expected.g(),
            expected.b(),
        );

        // Discrimination guard — the sample must NOT be the near-white
        // pre-fix4 fallback. (Catches a future regression that paints
        // the fallback even when the dark surface looks coincidentally
        // close on one channel.)
        let near_white = r > 0xC0 && g > 0xC0 && b > 0xC0;
        assert!(
            !near_white,
            "[P4.2.0c Sub-A / TC.3a] FindBar backdrop sampled near-white \
             #{r:02X}{g:02X}{b:02X} — the pre-fix4 FALLBACK_BACKDROP_COLOR \
             (#FFFFFFEE) reached the pixel. The paint body did NOT read \
             the dark-cascade `theme.surface`. This is the exact D2.5 \
             regression the probe witnesses (AP#18 revert observed)."
        );
    });
}
