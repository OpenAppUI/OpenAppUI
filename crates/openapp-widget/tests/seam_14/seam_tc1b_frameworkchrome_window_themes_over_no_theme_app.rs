//! **Phase 4.3 TC.1b (M-7 / DIAGNOSTIC, AP#15) — `WindowKind`-discriminated
//! 2-window theme test.**
//!
//! GREEN on the post-TC.1b tree. This is the principled, kind-keyed
//! diagnostic that replaces the band-aid era's title-keyed proxy: in ONE
//! `.no_theme()` app it opens a [`WindowKind::FrameworkChrome`] window AND a
//! [`WindowKind::AppContent`] window and asserts the kind-keyed differential:
//!
//! - the `FrameworkChrome` window's runtime resolves the system theme
//!   (theme subscription installed; under a forced-Dark host its
//!   `ctx.theme` is NOT `ComputedStyle::root_default`), and
//! - the `AppContent` `.no_theme()` window stays at `root_default`
//!   (no subscription; `Paint::TRANSPARENT` background, BLACK text).
//!
//! The discriminator is the structural [`WindowKind`], NOT the title string:
//! the `FrameworkChrome` window is deliberately titled
//! `"framework-inspector"` (NOT `"DevTools"`), so the test proves the
//! `window_created` theme gate keys on `config.kind`, not on
//! `config.title == DEVTOOLS_WINDOW_TITLE` (the band-aid this card deleted).
//!
//! # AP#18 revert-replay arm (V-1, BINDING)
//!
//! Reverting the `window_created` gate's read of
//! `WindowKind::FrameworkChrome` — routing the `FrameworkChrome` arm back to
//! the `Disabled` behavior (drop the `|| is_framework_chrome` conjunct in
//! `crates/openapp-widget/src/app.rs`) — makes the `framework_chrome_themes`
//! assertion go RED: the chrome window stops theming (its runtime stays at
//! `root_default`, no subscription). This pins the **mechanism**
//! (kind-routed always-theme), not a palette-differential proxy — the
//! antidote to the D2.5 overclaim class.
//!
//! # Today's-API discipline
//!
//! All assertions ride stable public accessors that survive TC.1b unchanged:
//! `WidgetApp::new` / `.no_theme()` / `theme_explicitly_disabled()` /
//! `window_created` / `runtime()` / `Runtime::has_theme_subscription()` /
//! `Runtime::theme_for_test()`, plus the `WindowKind` enum + the
//! `WindowConfig::kind(...)` builder this card lands.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_paint::Paint;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId, WindowKind};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{palette, Theme};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton main-thread worker (P1.1 thread-affinity pattern). ────────
//
// Every `WidgetApp::new` call constructs a `Runtime` which transitively
// asserts main-thread via `SignalRuntime::assert_main_thread`. The
// singleton-worker pattern keeps each `#[test]` body on the same thread
// that allocated the static `OnceLock<Mutex<Sender<Job>>>` so the assertion
// stays satisfied for the lifetime of the test binary. Mirrors the canonical
// shape from `seam_no_theme_keeps_runtime_at_root_default.rs`.

use openapp_test_worker::on_main;

// ── Stub widget. No children, no signals; identical shape to the canonical
// sibling test `seam_no_theme_keeps_runtime_at_root_default.rs`. ──────────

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

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=mechanism-witness;
// mechanism=`App::window_created`'s `|| is_framework_chrome` conjunct
// (keyed on `config.kind == WindowKind::FrameworkChrome`) themes a
// framework-chrome window regardless of the app's `.no_theme()`, while an
// AppContent `.no_theme()` window stays at ComputedStyle::root_default.
/// **M-7 — a `FrameworkChrome` window themes over a `.no_theme()` app; an
/// `AppContent` `.no_theme()` window stays at `root_default`.**
///
/// The kind-keyed differential in one `.no_theme()` app: chrome themes
/// (subscription installed + non-root_default ctx.theme), app content
/// honors the opt-out. AP#18: revert the kind gate → the chrome assertion
/// goes RED.
#[test]
fn frameworkchrome_window_themes_over_no_theme_app_content() {
    on_main(|| {
        // ── ONE app, opted out of theming for its OWN content. ──────────
        let body = || WidgetApp::root(StubWidget);
        let mut app = WidgetApp::new(body).no_theme();
        assert!(
            app.theme_explicitly_disabled(),
            "PRE: WidgetApp::new(body).no_theme() must flip the opt-out flag; \
             otherwise the test premise (a `.no_theme()` app) is invalid and \
             the AppContent window would subscribe through the default arm, \
             not be silenced by the opt-out."
        );

        // Force the system theme to Dark so a themed chrome window is
        // observably distinct from an un-themed app-content window (the
        // chrome window's resolved ctx.theme stops being root_default).
        #[allow(unused_variables)]
        let dark_guard = force_system_theme_for_test(Theme::dark());

        // ── FrameworkChrome window — title is deliberately NOT "DevTools".
        // The discriminator is the KIND, not the title string. ──────────
        let chrome_id = WindowId::from_raw(std::num::NonZeroU64::new(0xC0DE).unwrap());
        let cfg_chrome = WindowConfig::default()
            .title("framework-inspector")
            .kind(WindowKind::FrameworkChrome);
        let handle_chrome = empty_window_handle_for_test_support(chrome_id);
        app.window_created(chrome_id, &cfg_chrome, &handle_chrome);

        // ── AppContent window under the SAME `.no_theme()` app. ─────────
        let appwin_id = WindowId::from_raw(std::num::NonZeroU64::new(0xA99).unwrap());
        let cfg_app = WindowConfig::default()
            .title("ordinary-app-window")
            .kind(WindowKind::AppContent);
        let handle_app = empty_window_handle_for_test_support(appwin_id);
        app.window_created(appwin_id, &cfg_app, &handle_app);

        // Read both per-window runtimes AFTER both windows are created
        // (each `runtime(id)` holds an immutable borrow of `app`).
        let rt_chrome = app
            .runtime(chrome_id)
            .expect("framework-chrome window runtime allocated by window_created");
        let rt_app = app
            .runtime(appwin_id)
            .expect("app-content window runtime allocated by window_created");

        // ── (1) FrameworkChrome ALWAYS THEMES — subscription installed. ──
        assert!(
            rt_chrome.has_theme_subscription(),
            "M-7 FRAMEWORK CHROME ALWAYS THEMES: a WindowKind::FrameworkChrome \
             window MUST theme (theme subscription installed) regardless of \
             the app's `.no_theme()` and regardless of its title. The gate \
             keys on `config.kind == WindowKind::FrameworkChrome`. AP#18 \
             revert-replay: drop the `|| is_framework_chrome` conjunct in \
             `App::window_created` (route FrameworkChrome back to the \
             Disabled behavior) → this RED (chrome stops theming)."
        );

        // ── (2) FrameworkChrome ctx.theme is NOT root_default — the real
        // system (dark) theme cascaded in (the mechanism, not a proxy). ──
        let chrome_theme = rt_chrome.theme_for_test();
        let chrome_bg_alpha = match chrome_theme.fill(&rt_chrome.app_theme_for_test()) {
            Paint::Solid(c) => c.a(),
            _ => 0xFF,
        };
        assert_ne!(
            chrome_bg_alpha, 0,
            "M-7 FRAMEWORK CHROME mechanism pin: the chrome window's resolved \
             ctx.theme.background MUST be OPAQUE (the system theme cascaded \
             in), NOT the root_default `Paint::TRANSPARENT` (alpha 0). If this \
             fires, the chrome window stayed at root_default — the kind-routed \
             subscription did not install."
        );
        assert_ne!(
            chrome_theme.ink(&rt_chrome.app_theme_for_test()),
            palette::NEUTRAL_TEXT_BLACK,
            "M-7 FRAMEWORK CHROME mechanism pin: on a forced-Dark host the \
             chrome window's ctx.theme.color MUST NOT be the light-mode \
             root_default BLACK — the dark theme's on-background text must \
             have cascaded in. BLACK here means the chrome window never \
             picked up the system theme."
        );

        // ── (3) AppContent HONORS `.no_theme()` — stays at root_default. ─
        assert!(
            !rt_app.has_theme_subscription(),
            "M-7 APP CONTENT HONORS .no_theme(): a WindowKind::AppContent \
             window in a `.no_theme()` app MUST NOT theme — the opt-out is \
             honored for the app's own content (no subscription installed)."
        );
        match rt_app.theme_for_test().fill(&rt_app.app_theme_for_test()) {
            Paint::Solid(ref c) => assert_eq!(
                c.a(),
                0,
                "M-7 APP CONTENT contract pin: the app-content window's \
                 ctx.theme.background MUST be the root_default \
                 `Paint::TRANSPARENT` (alpha 0) — no subscription wrote a \
                 cascaded background. Got alpha={}.",
                c.a()
            ),
            other => panic!(
                "M-7 APP CONTENT contract pin exhaustiveness guard: the \
                 app-content window's ctx.theme.background MUST be \
                 `Paint::Solid(transparent)`. Got {other:?}."
            ),
        }

        // ── (4) The differential is REAL — two windows of DIFFERENT KIND
        // in the SAME `.no_theme()` app (chrome themed ∧ app content not).
        assert_ne!(
            rt_chrome.has_theme_subscription(),
            rt_app.has_theme_subscription(),
            "M-7 the WindowKind differential MUST be a real difference between \
             a FrameworkChrome window (themed) and an AppContent window (not \
             themed) in the SAME `.no_theme()` app — the kind discriminator, \
             not a title or single-window palette proxy (Entry 2 §D2.5 \
             antidote)."
        );
    });
}
