//! **AP#15 diagnostic — DevTools window dark-mode contrast defect.**
//!
//! Investigates the user-reported "Contrast is still very bad on
//! DevTools" (2026-05-29), surfaced after the phase4 merge made DevTools
//! functional for the first time (P4.27 second-window open). DevTools
//! now opens a real second winit window with 8 working panes; the user
//! ran it on a macOS Dark host and the text is barely legible.
//!
//! # Confirmed mechanism (this test is the witness)
//!
//! The defect is NOT a theme-blind paint body and NOT a "second window
//! misses the theme-cascade install" gap. `App::window_created`'s
//! theme-subscription arm
//! (`crates/openapp-widget/src/app.rs:1746-1775`) is window-id-agnostic
//! — it fires for ANY window id (MAIN or the DevTools second window),
//! gated only on `!self.theme_explicitly_disabled` +
//! `!runtime.has_theme_subscription()`.
//!
//! The REAL mechanism is the production caller's explicit theme opt-out:
//!
//! - `examples/counter/src/lib.rs:268-270` builds the inspected app as
//!   `WidgetApp::new(body).with_menu_bar(..).no_theme()`. The counter
//!   binary is the canonical DevTools host (`cargo run -p counter
//!   --features devtools`).
//! - `.no_theme()` sets `theme_explicitly_disabled = true`
//!   (`crates/openapp-widget/src/app.rs:596`).
//! - That flag is ORCHESTRATOR-WIDE, not per-window. When the DevTools
//!   window opens as the SECOND window, `App::window_created` fires for
//!   it, but the `if !self.theme_explicitly_disabled` gate at
//!   `crates/openapp-widget/src/app.rs:1746` is FALSE → `subscribe_theme`
//!   is never installed on the DevTools window's runtime.
//! - The DevTools window's `Runtime.theme` cell therefore stays at its
//!   `Runtime::new` initial value `ComputedStyle::root_default()`
//!   (`crates/openapp-widget/src/runtime.rs:1051`):
//!   `color = NEUTRAL_TEXT_BLACK (#000000)`,
//!   `background = Paint::TRANSPARENT (alpha 0)`.
//!
//! When `DevToolsRoot::paint` then renders
//! (`crates/openapp-devtools/src/inner/window_widget.rs:450-456`):
//!
//! ```text
//! let bg = match &ctx.theme.background {
//!     Paint::Solid(c) if c.a() > 0 => Paint::Solid(*c),
//!     _ => Paint::Solid(Color::rgb(0x33, 0x33, 0x36)),   // <- hit: TRANSPARENT has alpha 0
//! };
//! ...
//! let text_color = ctx.theme.color;                       // = NEUTRAL_TEXT_BLACK (#000000)
//! ```
//!
//! The TRANSPARENT background (alpha 0) FAILS the `c.a() > 0` guard and
//! falls to the hard-coded `#333336` dark-grey fallback, while the text
//! color resolves to BLACK `#000000`. The status line + tab labels are
//! drawn BLACK on `#333336` dark grey.
//!
//! # Measured dark-mode contrast
//!
//! `wcag_contrast_ratio(#000000, #333336)` = 1.67:1 (measured by this
//! test at HEAD `38856ff`) — far below the WCAG 2.1 AA 4.5:1 floor for
//! normal text. This quantifies "contrast is very bad." (Post-fix, the
//! dark theme pairs white text `#FFFFFF` on the dark backdrop `#1E1E1E`
//! = 16.67:1.)
//!
//! # Why the existing P4.29 contrast tests stay GREEN
//!
//! `crates/openapp-devtools/tests/seam_d9_devtools_root_png_goldens.rs`
//! + `seam_d9_devtools_root_theme_cascade.rs` build the paint context
//!   via `ComputedStyle::from_theme(theme)` DIRECTLY
//!   (`seam_d9_devtools_root_png_goldens.rs:131`). They hand `DevToolsRoot`
//!   a correctly-themed `ComputedStyle` and so never exercise the
//!   `.no_theme()` → `root_default` → `#333336`-fallback production path.
//!   They are GREEN precisely because they bypass the divergence point.
//!
//! # DIVERGENCE POINT
//!
//! `crates/openapp-widget/src/app.rs:1746` — the
//! `if !self.theme_explicitly_disabled` gate. Under the counter binary's
//! `.no_theme()` opt-out this is FALSE for the DevTools window, so its
//! runtime never subscribes to `Theme::system_signal()` and stays at
//! `ComputedStyle::root_default()`. The main window has the identical
//! gap, but the counter's MAIN body paints with literal colors / its own
//! chrome and tolerates `root_default`; `DevToolsRoot` reads `ctx.theme`
//! and degrades to the `#333336` fallback + BLACK text.
//!
//! # What this test asserts
//!
//! Drives the PRODUCTION-FAITHFUL path the P4.29 tests bypass:
//!
//! 1. Build `WidgetApp::new(body).no_theme()` (matching
//!    `examples/counter::build_app`).
//! 2. Fire `App::window_created` for a second window (the DevTools
//!    window) under a forced Dark host theme.
//! 3. Read the DevTools window runtime's resolved `ComputedStyle`
//!    (`Runtime::theme_for_test`) — the EXACT `ctx.theme` the
//!    `DevToolsRoot::paint` body sees.
//! 4. Reproduce `DevToolsRoot::paint`'s background-resolution match arm
//!    on that `ctx.theme.background` and assert the resulting
//!    text-on-background contrast meets WCAG AA.
//!
//! The post-fix invariant (assertion below): a DevTools window opened by
//! a Dark-mode host MUST render its chrome text at >= 4.5:1 contrast
//! against its painted background. This was RED at HEAD `38856ff`
//! (1.67:1) and is GREEN once the fix routes the DevTools window's runtime
//! to the system theme regardless of the inspected app's `.no_theme()`
//! opt-out.
//!
//! # Phase 4.3 TC.1b re-pin (M-8) — keyed on KIND, not title
//!
//! This diagnostic now identifies the DevTools window via
//! `WindowKind::FrameworkChrome` (the structural discriminator
//! `open_devtools_window` declares), NOT via the title string. The
//! `WindowConfig` built below carries a deliberately PLAIN title
//! (`"framework-inspector"`, not `"DevTools"`) so the test proves the
//! `window_created` theme gate routes on `config.kind`, not on
//! `config.title == DEVTOOLS_WINDOW_TITLE` (the deleted band-aid). AP#18
//! revert-replay: dropping `.kind(WindowKind::FrameworkChrome)` drops the
//! DevTools window back to the inspected app's `.no_theme()` (no
//! `subscribe_theme`), turning this diagnostic RED again.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_devtools::DevToolsRoot;
use openapp_paint::{Color, Paint};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId, WindowKind};

use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// WCAG 2.1 AA contrast floor for normal text.
const WCAG_AA_NORMAL_TEXT: f64 = 4.5;

/// The hard-coded dark-grey fallback literal in `DevToolsRoot::paint`
/// (`crates/openapp-devtools/src/inner/window_widget.rs:452`). Mirrored
/// here so the test reproduces the paint body's background-resolution
/// match arm against the runtime-resolved `ctx.theme`.
const DEVTOOLS_FALLBACK_GREY: Color = Color::rgb(0x33, 0x33, 0x36);

/// Reproduce `DevToolsRoot::paint`'s background-resolution match arm
/// (window_widget.rs:450-453) on a given resolved `ComputedStyle`.
///
/// Returns the concrete `Color` the chrome background is filled with —
/// either the theme background (when opaque) or the `#333336` fallback.
fn resolve_painted_background(theme: &ComputedStyle, app_theme: &openapp_style::Theme) -> Color {
    match &theme.fill(app_theme) {
        Paint::Solid(c) if c.a() > 0 => *c,
        _ => DEVTOOLS_FALLBACK_GREY,
    }
}

// SEAM-WITNESS-DIAGNOSTIC: AP#15 — DevTools second window under the inspected app's `.no_theme()` opt-out never subscribes to the system theme; DevToolsRoot::paint falls to the #333336 fallback + BLACK text, producing sub-WCAG-AA contrast in dark mode. Runtime revert: the fix routes the DevTools window's runtime to the system theme regardless of `.no_theme()`.
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=window_created theme-subscribe arm is skipped under theme_explicitly_disabled → DevTools window runtime stays at ComputedStyle::root_default → DevToolsRoot paints BLACK on #333336 fallback
//
/// **RED at HEAD `38856ff`.** A DevTools window opened by a `.no_theme()`
/// inspected app on a Dark host renders chrome text below WCAG AA.
#[test]
fn devtools_window_under_no_theme_host_meets_wcag_aa_in_dark_mode() {
    on_main(|| {
        // Force the host appearance to Dark — the condition under which
        // the user reported the defect. The guard restores the prior
        // reader on drop.
        let _dark_guard = force_system_theme_for_test(Theme::dark());

        // ── Build the inspected app EXACTLY as the counter binary does
        // (`examples/counter/src/lib.rs:268-270`): `.no_theme()`. ──────
        let main_body = || {
            WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            }))
        };
        let mut app = WidgetApp::new(main_body).no_theme();

        // Sanity: the opt-out flag flipped orchestrator-wide. This is
        // the flag the `App::window_created` divergence-point gate reads.
        assert!(
            app.theme_explicitly_disabled(),
            "precondition: .no_theme() must flip the orchestrator-wide \
             theme_explicitly_disabled flag (the divergence-point gate \
             at app.rs:1746 reads it)."
        );

        // ── Open the DevTools window as a SECOND window via the real
        // `App::window_created` path. In production this is the
        // platform-deferred window the `with_per_window_body` factory
        // builds a `DevToolsRoot` for (counter/src/lib.rs:308-321). ────
        let devtools_window_id =
            WindowId::from_raw(NonZeroU64::new(0x0DE7_0015).expect("non-zero window id"));
        let devtools_handle = empty_window_handle_for_test_support(devtools_window_id);
        // Phase 4.3 TC.1b (M-8 re-pin) — identify the DevTools window via
        // `WindowKind::FrameworkChrome`, NOT via the title string. This is
        // exactly how `open_devtools_window` builds the config (M-3). The
        // window is framework chrome regardless of its title; the deliberately
        // PLAIN title below proves the gate keys on KIND, not on "DevTools".
        // AP#18 revert-replay: drop `.kind(FrameworkChrome)` → the DevTools
        // window falls back to the inspected app's `.no_theme()` (no
        // subscribe) and this diagnostic goes RED again.
        let cfg = WindowConfig::default()
            .title("framework-inspector")
            .kind(WindowKind::FrameworkChrome);
        app.window_created(devtools_window_id, &cfg, &devtools_handle);

        let devtools_runtime = app
            .runtime(devtools_window_id)
            .expect("DevTools window runtime allocated by window_created");

        // ── Read the EXACT `ctx.theme` the DevTools window's
        // `DevToolsRoot::paint` body sees. ────────────────────────────
        let ctx_theme = devtools_runtime.theme_for_test();
        let app_theme = devtools_runtime.app_theme_for_test();
        let text_color = ctx_theme.ink(&app_theme);
        let painted_bg = resolve_painted_background(&ctx_theme, &app_theme);

        let contrast = (text_color).contrast_against(painted_bg);

        // ── POST-FIX INVARIANT (RED at HEAD). ─────────────────────────
        //
        // At HEAD the DevTools window's runtime stays at
        // ComputedStyle::root_default (BLACK text on TRANSPARENT bg →
        // #333336 fallback) → contrast ~1.27:1. The fix routes the
        // DevTools window's runtime to the system (dark) theme so
        // text_color becomes NEUTRAL_SURFACE_WHITE on the dark backdrop
        // → >= 4.5:1.
        assert!(
            contrast >= WCAG_AA_NORMAL_TEXT,
            "AP#15 DevTools contrast defect (user-reported 2026-05-29). \
             The DevTools window opened by a `.no_theme()` inspected app \
             on a Dark host renders chrome text at {contrast:.2}:1 \
             contrast — below the WCAG AA {WCAG_AA_NORMAL_TEXT}:1 floor. \
             Mechanism: `.no_theme()` sets theme_explicitly_disabled, so \
             the `App::window_created` theme-subscribe gate (app.rs:1746) \
             is skipped for the DevTools window; its runtime stays at \
             ComputedStyle::root_default (color={text_color:?}, \
             background=TRANSPARENT). `DevToolsRoot::paint` \
             (window_widget.rs:450-456) then falls to the #333336 \
             fallback ({painted_bg:?}) with BLACK text. The fix routes \
             the DevTools window's runtime to the system theme."
        );
    });
}

// SEAM-WITNESS-DIAGNOSTIC: AP#15 — pins the exact root_default ctx.theme the DevTools window's paint body sees under the `.no_theme()` host, isolating the mechanism from the contrast arithmetic.
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=DevTools second window runtime theme cell stays at ComputedStyle::root_default (TRANSPARENT bg + BLACK text) when the inspected app opted out via .no_theme()
//
/// **Mechanism pin (also RED at HEAD).** Asserts the DevTools window's
/// resolved `ctx.theme.background` is OPAQUE (so `DevToolsRoot::paint`
/// does NOT fall to the `#333336` fallback) and its `ctx.theme.color` is
/// NOT the light-mode BLACK default. Separates the divergence mechanism
/// (theme cell stuck at `root_default`) from the WCAG arithmetic in the
/// sibling test so a fix that only tweaks the fallback literal (without
/// routing the real theme) still leaves this RED.
#[test]
fn devtools_window_ctx_theme_is_not_root_default_under_no_theme_host() {
    on_main(|| {
        let _dark_guard = force_system_theme_for_test(Theme::dark());

        let main_body = || {
            WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            }))
        };
        let mut app = WidgetApp::new(main_body).no_theme();

        let devtools_window_id =
            WindowId::from_raw(NonZeroU64::new(0x0DE7_0016).expect("non-zero window id"));
        let devtools_handle = empty_window_handle_for_test_support(devtools_window_id);
        // Phase 4.3 TC.1b (M-8 re-pin) — identify the DevTools window via
        // `WindowKind::FrameworkChrome`, NOT the title string (the plain title
        // proves the gate keys on KIND).
        let cfg = WindowConfig::default()
            .title("framework-inspector")
            .kind(WindowKind::FrameworkChrome);
        app.window_created(devtools_window_id, &cfg, &devtools_handle);

        let devtools_runtime = app
            .runtime(devtools_window_id)
            .expect("DevTools window runtime allocated by window_created");
        let ctx_theme = devtools_runtime.theme_for_test();
        let app_theme = devtools_runtime.app_theme_for_test();

        // (1) The background must be OPAQUE so DevToolsRoot::paint takes
        // the theme-background arm (NOT the #333336 fallback). At HEAD
        // the background is Paint::TRANSPARENT (alpha 0) → RED.
        let bg_alpha = match &ctx_theme.fill(&app_theme) {
            Paint::Solid(c) => c.a(),
            // Gradient/Image carry no single alpha; treat as "opaque
            // enough" — they would NOT hit the fallback arm. v0.1's
            // root_default + from_theme both produce Paint::Solid.
            _ => 0xFF,
        };
        assert_ne!(
            bg_alpha, 0,
            "AP#15 mechanism pin: the DevTools window's ctx.theme.background \
             is Paint::TRANSPARENT (alpha 0) → DevToolsRoot::paint falls to \
             the #333336 fallback. The DevTools window runtime is stuck at \
             ComputedStyle::root_default because `.no_theme()` skipped the \
             window_created theme-subscribe arm (app.rs:1746). The fix \
             routes the DevTools window's runtime to the (opaque) system \
             theme background."
        );

        // (2) On a Dark host the text color must NOT be the light-mode
        // BLACK default. At HEAD ctx.theme.color == NEUTRAL_TEXT_BLACK
        // (root_default) → RED.
        assert_ne!(
            ctx_theme.ink(&app_theme),
            Color::rgb(0x00, 0x00, 0x00),
            "AP#15 mechanism pin: on a Dark host the DevTools window's \
             ctx.theme.color is still BLACK (#000000 = NEUTRAL_TEXT_BLACK, \
             the ComputedStyle::root_default light-mode text default). The \
             DevTools window never picked up the dark theme's white \
             on_background text. The fix routes the DevTools window's \
             runtime to the system theme."
        );
    });
}
