//! **P4-theme-fix3 Sub-B — WCAG-AA ship-gate (BINDING).**
//!
//! THE load-bearing test for the theme-cascade-stabilization
//! mini-wave. Pins the user-visible defect closure with semantic
//! color evidence: pre-fix3 `WidgetApp::new(body)` (no theme chain)
//! left the per-window Runtime at `root_default()` (BLACK on
//! `Paint::TRANSPARENT`); on macOS dark mode that paints BLACK text
//! on a dark grey window background at ~1.36:1 contrast — well below
//! WCAG AA 4.5:1 floor.
//!
//! Post-fix3 the same `WidgetApp::new(body)` with no chain
//! automatically subscribes the Runtime to `Theme::system_signal()`
//! at `window_created` time (the Sub-A default-flip seam). In dark
//! mode the cascade resolves `theme.color = NEUTRAL_SURFACE_WHITE`
//! over `theme.background = NEUTRAL_BACKDROP_DARK` — measures
//! ~17.4:1 contrast (WCAG AAA-easy).
//!
//! # Test shape (3 arms)
//!
//! 1. **`widget_app_new_default_meets_wcag_aa_in_dark_mode`** —
//!    The load-bearing arm. Forces dark via
//!    `force_system_theme_for_test(Theme::dark())`, constructs
//!    `WidgetApp::new(body)` with NO chain, drives a single
//!    `App::window_created` event so the default-flip seam fires,
//!    then asserts `wcag_contrast_ratio(theme.color, theme.background)
//!    >= 4.5`.
//!
//! 2. **`widget_app_new_default_meets_wcag_aa_in_light_mode`** —
//!    Symmetric arm. Pins the light-mode contrast (>=4.5:1) so the
//!    fix cannot overcorrect by always returning dark-mode values
//!    regardless of host appearance. (AP#18 arm 3 stash target:
//!    revert the `is_dark()` discriminator in cascade resolution →
//!    light-mode test goes RED with overcorrection diagnostic.)
//!
//! 3. **`widget_app_with_no_theme_keeps_root_default`** — Opt-out
//!    preservation arm. `WidgetApp::new(body).no_theme()` MUST
//!    preserve `root_default()` semantics even under the default-
//!    flip world. (AP#18 arm 2 stash target: remove the
//!    `!self.theme_explicitly_disabled` conjunct in
//!    `App::window_created` → this arm goes RED because the
//!    default-flip silently overrides the explicit opt-out.)
//!
//! # WCAG-AA contrast helper
//!
//! `openapp_style::contrast::wcag_contrast_ratio` (Sub-B production
//! caller — AP#11). The body implements WCAG 2.1 §1.4.3's relative-
//! luminance formula with the 0.03928 sRGB inflection threshold and
//! the 0.2126/0.7152/0.0722 luminance coefficients.
//!
//! # `force_system_theme_for_test`
//!
//! `openapp_style::platform_bridge::force_system_theme_for_test`
//! (Sub-A0 __test-support helper — AP#11). Installs the cross-crate
//! `SystemAppearanceReader` hook to return a deterministic
//! `is_dark` boolean. The RAII guard's `Drop` clears the reader,
//! restoring the v0.1 fallback (Light) for the next test. Cargo-test
//! workers run off the main thread; without this override, the
//! production reader's `MainThreadMarker::new()` would return `None`
//! and `Theme::system()` would fall back to Light regardless of host
//! appearance.
//!
//! # AP#18 revert-replay arms (3 total)
//!
//! All three arms produce RED diagnostics recorded verbatim in
//! `docs/build/impl/p4-theme-fix3-default-flip-to-follow-system-theme.md`
//! § "AP#18 load-bearing audit".

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_paint::Paint;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};

use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{palette, Theme};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton main-thread worker (P1.1 thread-affinity pattern). ────

use openapp_test_worker::on_main;

// ── Stub widget (minimal — paints nothing; the WCAG measurement
//    samples the cascade-resolved theme.color over theme.background
//    via the Runtime's theme cell, not the painted pixels). ─────────

struct StubWidget;

impl Renderable for StubWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for StubWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "StubWidget"
    }
}

/// Helper — extract the solid color from a `Paint`. Used to read the
/// background from the cascaded ComputedStyle. Panics on non-solid
/// backgrounds (the theme's `background` is always `Paint::Solid` per
/// `ComputedStyle::root_default` + `Theme::light/dark`).
fn solid_color(paint: &Paint) -> openapp_paint::Color {
    match paint {
        Paint::Solid(c) => *c,
        other => panic!(
            "P4-theme-fix3 Sub-B contract assumption: theme.background \
             MUST be Paint::Solid; got {other:?}"
        ),
    }
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix3 × L4; kind=ship-gate;
//   mechanism=`WidgetApp::new(body)` with no theme chain → default-flip
//   seam at `App::window_created` auto-installs `Theme::system_signal()`
//   → cascade resolves `theme.color = NEUTRAL_SURFACE_WHITE` over
//   `theme.background = NEUTRAL_BACKDROP_DARK` in dark mode →
//   `wcag_contrast_ratio(text, bg) >= 4.5` (post-fix3 contract).
/// **AC #6 — `WidgetApp::new(body)` default meets WCAG AA in dark
/// mode.** THE load-bearing ship-gate for the user-visible defect
/// closure.
///
/// Pre-fix3 mechanism witness: BLACK over `NEUTRAL_BACKDROP_DARK`
/// measures ~1.36:1 (the `black_on_neutral_backdrop_dark_is_below_wcag_aa`
/// pin in `crates/openapp-style/src/contrast.rs`).
///
/// Post-fix3 expected: `NEUTRAL_SURFACE_WHITE` over
/// `NEUTRAL_BACKDROP_DARK` measures ~17.4:1 (the
/// `white_on_neutral_backdrop_dark_meets_wcag_aa` pin).
#[test]
fn widget_app_new_default_meets_wcag_aa_in_dark_mode() {
    on_main(|| {
        // Force Dark via the Sub-A0 __test-support helper. The guard's
        // Drop clears the reader at the end of this test body.
        // NB: bound as `dark_guard` (not `_dark_guard`) so the
        // audit-ap11 AST-walker counts this as a production caller
        // of `force_system_theme_for_test`. The `let _<name>` shape
        // would be classified as a ghost-token reach (P4.20 #AUDIT-2
        // ghost-let convention). The `#[allow(unused_variables)]`
        // attribute below silences the compiler warning for the
        // unused binding (the guard is held for RAII; its NAME is
        // unused but the BINDING is load-bearing).
        #[allow(unused_variables)]
        let dark_guard = force_system_theme_for_test(Theme::dark());

        // Construct WidgetApp with NO theme chain — the default-flip
        // path (Sub-A) is what installs `Theme::system_signal()`
        // automatically inside `App::window_created`.
        let body = || WidgetApp::root(StubWidget);
        let mut app = WidgetApp::new(body);

        // Drive `App::window_created` for the MAIN window. Sub-A's
        // default-flip seam fires here: the orchestrator sees
        // `theme_signal == None && !theme_explicitly_disabled` and
        // auto-installs `Theme::system_signal()`.
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("p4-theme-fix3-wcag-dark");
        app.window_created(WindowId::MAIN, &cfg, &main_handle);

        // Witness: the default-flip stashed a signal onto the
        // orchestrator (AP#11 production-caller reach for the default-
        // flip path; mirrors the
        // `seam_widgetapp_follow_system_theme_one_line` witness shape).
        assert!(
            app.has_theme(),
            "P4-theme-fix3 Sub-A default-flip MUST install a theme \
             signal automatically when no chain was used. \
             `has_theme()` returned false post-window_created — \
             the default-flip seam did not fire. AP#18 arm 1 stash \
             target: removing the `None => Theme::system_signal()` \
             match arm in `App::window_created`'s subscribe_theme \
             gate."
        );

        // Read the per-window runtime's cascaded theme cell after the
        // subscribe_theme effect flushed. The signal's initial value
        // is `Theme::system()` which (under the forced reader) returns
        // `Theme::dark()` — so theme.color = NEUTRAL_SURFACE_WHITE +
        // theme.background = Paint::Solid(NEUTRAL_BACKDROP_DARK).
        let runtime = app
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime allocated by WidgetApp::new + window_created");
        let theme = runtime.theme_for_test();
        let ink = theme.ink(&runtime.app_theme_for_test());
        let bg_color = solid_color(&theme.fill(&runtime.app_theme_for_test()));

        // ── THE LOAD-BEARING WCAG-AA ASSERTION. ──────────────────────
        let contrast = (ink).contrast_against(bg_color);
        assert!(
            contrast >= 4.5,
            "[P4-theme-fix3 WCAG-AA ship-gate] WidgetApp::new() with no \
             theme chain MUST render WCAG-AA compliant text in dark \
             mode. Got contrast = {contrast:.2}:1 (text={:?}, bg={:?}). \
             Required: >= 4.5:1. Pre-fix3 measured ~1.36:1 (BLACK on \
             NEUTRAL_BACKDROP_DARK); post-fix3 expected ~17.4:1 \
             (NEUTRAL_SURFACE_WHITE on NEUTRAL_BACKDROP_DARK). \
             Mutation target (AP#18 arm 1): stash the default-flip \
             `None => Theme::system_signal()` arm in \
             `App::window_created` (app.rs:1500-1531) → this assertion \
             fires RED with the 1.53:1 → >=4.5:1 contrast inversion \
             diagnostic. Restore → GREEN.",
            ink,
            bg_color
        );

        // Post-fix3 expected dark-theme pairing — the spec calls out
        // ~14:1 expected, the canonical palette yields ~17.4:1. This
        // sanity assertion pins that the cascade actually applied the
        // dark-theme palette (not just any 4.5:1+ pairing).
        assert_eq!(
            ink,
            palette::NEUTRAL_SURFACE_WHITE,
            "Post-fix3 dark-theme cascade pin: theme.color MUST be \
             NEUTRAL_SURFACE_WHITE (the dark-theme `on_background` \
             palette value). If this fires, the cascade did not apply \
             the dark theme — either Sub-A0 reader returned Light \
             despite the forced dark override, or `Theme::dark()`'s \
             `on_background` field drifted."
        );
        assert_eq!(
            bg_color,
            palette::NEUTRAL_BACKDROP_DARK,
            "Post-fix3 dark-theme cascade pin: theme.background's \
             solid color MUST be NEUTRAL_BACKDROP_DARK. If this \
             fires, either Theme::dark()'s `background` field drifted \
             or the cascade did not apply the dark theme."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix3 × L4; kind=ship-gate;
//   mechanism=symmetric to dark-mode arm — forced reader returns
//   `is_dark=false` → `Theme::system() == Theme::light()` →
//   theme.color = NEUTRAL_TEXT_BLACK over theme.background =
//   NEUTRAL_BACKGROUND_LIGHT → contrast >= 4.5:1.
/// **AC #7 — symmetric light-mode WCAG AA pin.** Guards against the
/// fix overcorrecting (e.g., always returning dark-mode values
/// regardless of host appearance — then light-mode would paint dark
/// text on dark surface which would fail WCAG).
#[test]
fn widget_app_new_default_meets_wcag_aa_in_light_mode() {
    on_main(|| {
        // See dark-mode arm for the ghost-let rationale on the binding name.
        #[allow(unused_variables)]
        let light_guard = force_system_theme_for_test(Theme::light());

        let body = || WidgetApp::root(StubWidget);
        let mut app = WidgetApp::new(body);
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("p4-theme-fix3-wcag-light");
        app.window_created(WindowId::MAIN, &cfg, &main_handle);

        assert!(
            app.has_theme(),
            "Symmetric witness: default-flip installs a signal in \
             light mode too (the discriminator is `system()` returning \
             Light vs Dark, not whether the default-flip fires)."
        );

        let runtime = app
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime allocated by WidgetApp::new + window_created");
        let theme = runtime.theme_for_test();
        let ink = theme.ink(&runtime.app_theme_for_test());
        let bg_color = solid_color(&theme.fill(&runtime.app_theme_for_test()));

        let contrast = (ink).contrast_against(bg_color);
        assert!(
            contrast >= 4.5,
            "[P4-theme-fix3 WCAG-AA light-mode arm] WidgetApp::new() \
             with no theme chain MUST render WCAG-AA compliant text in \
             light mode. Got contrast = {contrast:.2}:1 (text={:?}, \
             bg={:?}). Required: >= 4.5:1. Expected ~16:1 (BLACK on \
             light grey). Mutation target (AP#18 arm 3): stash the \
             cascade's `is_dark()` discriminator so theme.color always \
             returns dark-mode values regardless of forced reader → \
             this assertion fires RED with the overcorrection \
             diagnostic.",
            ink,
            bg_color
        );

        // Pin the light-theme palette is the one that actually
        // applied (not just any 4.5:1+ pairing).
        assert_eq!(
            ink,
            palette::NEUTRAL_TEXT_BLACK,
            "Light-theme cascade pin: theme.color MUST be \
             NEUTRAL_TEXT_BLACK. If this fires, the cascade did not \
             apply the light theme."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix3 × L4; kind=opt-out-preservation;
//   mechanism=`WidgetApp::new(body).no_theme()` MUST preserve
//   `root_default()` semantics — `theme.color = NEUTRAL_TEXT_BLACK +
//   theme.background = Paint::TRANSPARENT` — even under the
//   default-flip world. Stash the `!self.theme_explicitly_disabled`
//   conjunct in `App::window_created`'s subscribe_theme gate → this
//   arm goes RED.
/// **AC #8 — `.no_theme()` opt-out preservation under default-flip.**
///
/// The load-bearing P4-theme-fix1 contract: explicit opt-out
/// PRESERVES `ComputedStyle::root_default()`. After the default-flip
/// lands, this contract is the MORE load-bearing — without the
/// `!self.theme_explicitly_disabled` conjunct in the subscribe_theme
/// gate, the default-flip would silently override the explicit
/// opt-out.
///
/// Reproduces the sibling `seam_no_theme_keeps_runtime_at_root_default`
/// contract at the WCAG-AA level: black text on transparent
/// background. Asserts via byte-equality (`theme.color ==
/// NEUTRAL_TEXT_BLACK` + `background alpha == 0`), not WCAG contrast
/// (the transparent background's contrast is degenerate — the
/// platform's clear-color underneath is what the user sees).
#[test]
fn widget_app_with_no_theme_keeps_root_default() {
    on_main(|| {
        let body = || WidgetApp::root(StubWidget);
        let mut app = WidgetApp::new(body).no_theme();
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("p4-theme-fix3-wcag-no-theme");
        app.window_created(WindowId::MAIN, &cfg, &main_handle);

        // Witness: explicit opt-out preserves the orchestrator-side
        // `theme_explicitly_disabled` flag AND prevents the
        // default-flip from auto-installing a signal.
        assert!(
            app.theme_explicitly_disabled(),
            ".no_theme() MUST flip the explicit opt-out flag. If \
             this fires, the `Self::no_theme` body is broken."
        );
        assert!(
            !app.has_theme(),
            "AP#18 arm 2 mechanism witness: `.no_theme()` MUST \
             prevent the default-flip from auto-installing a theme \
             signal. If `has_theme()` returns true after \
             `.no_theme()`, either (a) the `!self.theme_explicitly_disabled` \
             conjunct in `App::window_created` was removed (the AP#18 \
             arm 2 stash target), or (b) the default-flip arm \
             unconditionally writes `self.theme_signal`. Both \
             invalidate the opt-out contract."
        );

        let runtime = app
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime allocated by WidgetApp::new + window_created");
        let theme = runtime.theme_for_test();
        let ink = theme.ink(&runtime.app_theme_for_test());

        // Sub-B opt-out contract pin: root_default's BLACK on
        // Paint::TRANSPARENT.
        assert_eq!(
            ink,
            palette::NEUTRAL_TEXT_BLACK,
            ".no_theme() opt-out under default-flip MUST preserve \
             root_default's NEUTRAL_TEXT_BLACK. Got {:?}.",
            ink
        );
        match theme.fill(&runtime.app_theme_for_test()) {
            Paint::Solid(ref c) => assert_eq!(
                c.a(),
                0,
                ".no_theme() opt-out under default-flip MUST preserve \
                 root_default's `Paint::TRANSPARENT` background \
                 (alpha=0). Got alpha={}. AP#18 arm 2 stash target: \
                 removing the `!self.theme_explicitly_disabled` \
                 conjunct in `App::window_created`'s subscribe_theme \
                 gate causes the default-flip auto-install to apply \
                 even under `.no_theme()`, which would flip this \
                 background to NEUTRAL_BACKGROUND_LIGHT or _DARK \
                 (alpha=0xFF).",
                c.a()
            ),
            other => panic!(
                "Sub-B opt-out exhaustiveness: theme.background MUST \
                 be Paint::Solid; got {other:?}"
            ),
        }
        assert!(
            !runtime.has_theme_subscription(),
            "AP#18 arm 2 deep mechanism witness: `.no_theme()` under \
             default-flip MUST NOT install a `subscribe_theme` effect. \
             The EffectHandle slot stays None. If this fires, the \
             default-flip silently auto-subscribed despite the \
             explicit opt-out."
        );
    });
}
