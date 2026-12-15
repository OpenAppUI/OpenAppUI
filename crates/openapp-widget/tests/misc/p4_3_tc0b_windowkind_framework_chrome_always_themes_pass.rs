//! **Phase 4.3 TC.0b — `trybuild` future-API RED `pass` case:
//! `WindowKind::FrameworkChrome` ALWAYS THEMES.**
//!
//! INTENTIONAL RED on disk now (compile-RED). This file references the
//! §8.5 target API name `WindowKind` (with its two variants `AppContent` /
//! `FrameworkChrome`) plus a `WindowConfig::kind(...)` builder threading it
//! through `WindowConfig` — none of which exist yet. `WindowKind` lands in
//! **`openapp-platform`** at **TC.1b** (the D5 home crate; ARCHITECTURE.md
//! §8.5 "`WindowKind` — app content vs framework chrome"). Because the type
//! is missing, this `pass` case **fails to compile today**, so `trybuild`
//! reports it as a failure and the harness `#[test]`
//! (`tests/ui_p4_3_tc0b_future_api_red.rs`) is **RED** — the intended state.
//!
//! **It greens ONLY at TC.1b, and ONLY if the behavior is correct.** The
//! `pass` case is compiled AND RUN with its `assert!`s live, so it greens
//! only when TC.1b makes a `WindowKind::FrameworkChrome` window theme
//! regardless of the app's `.no_theme()` (keyed on KIND, not title). If
//! TC.1b lands the type but keys theming on something else (or leaves the
//! title band-aid), the runtime `assert!` fails and this case stays RED.
//! "Red-until-implemented-CORRECTLY" (D4).
//!
//! DO NOT make this compile by adding a stub `WindowKind` — TC.0b's scope
//! boundary forbids any production type. It MUST stay compile-RED until
//! TC.1b lands the real enum in `openapp-platform`. DO NOT `#[ignore]` the
//! harness or delete this file: it is a TRACKED intentional RED.
//! Registry: docs/compaction_temp.md § "Intentional RED diagnostics on main".
//!
//! # The behavior this pins (D2 — `WindowKind`; the principled C2 counterpart)
//!
//! §8.5 (TC.0a amendment): "App-content windows honor the app's `.no_theme()`
//! (`ThemeIntent::Disabled` keeps them at `root_default`). Framework-chrome
//! windows **always** theme — `.no_theme()` is a statement about the app's
//! own content, never about the framework's own inspector chrome over it."
//! Today this is keyed on the TITLE STRING (`config.title ==
//! DEVTOOLS_WINDOW_TITLE`, app.rs:1784) — the band-aid the C2 RED
//! (`seam_p4_3_red_no_theme_app_window_titled_devtools_is_overmatched`) pins
//! as over-matching. C2 is the NEGATIVE case (an app-content window titled
//! "DevTools" must NOT theme under `.no_theme()`); THIS case is the principled
//! POSITIVE counterpart keyed on KIND: a `FrameworkChrome` window MUST theme
//! under `.no_theme()` regardless of its title. Both green at TC.1b when the
//! gate keys on `WindowKind` instead of the title string.
//!
//! # AP#18 revert-replay arm (armed at TC.1b)
//!
//! Once TC.1b keys the `window_created` gate on `WindowKind::FrameworkChrome`,
//! reverting that read (back to the title-string band-aid, or dropping the
//! always-theme arm) drives this case RED: a `FrameworkChrome` window NOT
//! titled "DevTools" would stop theming under `.no_theme()`, tripping the
//! `assert!`. The differential is across two windows of DIFFERENT KIND in the
//! SAME `.no_theme()` app (chrome themes ∧ app-content does not) — the kind
//! discriminator, not a title proxy.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{
    App as _,
    WindowConfig,
    WindowId,
    // FUTURE API (TC.1b) — does NOT exist yet; this import is what makes the
    // case compile-RED today. `WindowKind` is the D2 discriminator named in
    // ARCHITECTURE.md §8.5; D5 places it in `openapp-platform` (next to
    // `WindowChrome` / `WindowConfig`), threaded through `WindowConfig`.
    WindowKind,
};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton main-thread worker (P1.1 thread-affinity pattern). ────────

use openapp_test_worker::on_main;

// ── Stub widget (canonical no-children, no-signal shape). ────────────────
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

/// Card `w5-58`: this was a trybuild compile-PASS fixture (a nested cargo
/// build per loop). It compiles with this family target and runs in-process,
/// so "it compiles and runs" is true by construction.
#[test]
fn p4_3_tc0b_windowkind_framework_chrome_always_themes_compiles_and_runs() {
    on_main(|| {
        // ── The FUTURE-API touch that makes this compile-RED today. ──────
        //
        // Name both `WindowKind` variants (the D2 contract, §8.5). Today
        // `WindowKind` is not a type, so these lines fail to compile — the
        // RED. The two windows below are one of each kind, both opened from
        // the SAME `.no_theme()` app, to assert the kind-keyed differential.
        let kind_chrome: WindowKind = WindowKind::FrameworkChrome;
        let kind_app: WindowKind = WindowKind::AppContent;

        // The app opts out of theming for its OWN content via `.no_theme()`.
        // Under §8.5 this is `ThemeIntent::Disabled` — but it governs only the
        // app's AppContent windows, never the framework's chrome.
        let body = || WidgetApp::root(StubWidget);
        let mut app = WidgetApp::new(body).no_theme();
        assert!(
            app.theme_explicitly_disabled(),
            "PRE: WidgetApp::new(body).no_theme() must flip the opt-out flag; \
             otherwise the test premise (.no_theme() app) is invalid."
        );

        // Force system theme to Dark so a themed chrome window is observably
        // different from an un-themed app-content window (clear_color flips).
        #[allow(unused_variables)]
        let dark_guard = force_system_theme_for_test(Theme::dark());

        // ── Window CHROME: a FrameworkChrome window NOT titled "DevTools". ─
        //
        // Title is deliberately a plain title — the point is that theming is
        // keyed on KIND, not on the DEVTOOLS_WINDOW_TITLE string. Under §8.5
        // this window ALWAYS themes despite the app's `.no_theme()`.
        let chrome_id = WindowId::from_raw(std::num::NonZeroU64::new(0xC0DE).unwrap());
        let cfg_chrome = WindowConfig::default()
            .title("framework-inspector") // NOT "DevTools" — kind, not title.
            .kind(kind_chrome);
        let handle_chrome = empty_window_handle_for_test_support(chrome_id);
        app.window_created(chrome_id, &cfg_chrome, &handle_chrome);

        // ── Window APP: an AppContent window under the same `.no_theme()`. ─
        let appwin_id = WindowId::from_raw(std::num::NonZeroU64::new(0xA99).unwrap());
        let cfg_app = WindowConfig::default()
            .title("ordinary-app-window")
            .kind(kind_app);
        let handle_app = empty_window_handle_for_test_support(appwin_id);
        app.window_created(appwin_id, &cfg_app, &handle_app);

        // Read both per-window runtimes AFTER both windows are created — each
        // `runtime(id)` holds an immutable borrow of `app`, so the reads must
        // come after the last `window_created` mutable borrow (same ordering
        // the per-window pass case uses).
        let rt_chrome = app
            .runtime(chrome_id)
            .expect("framework-chrome window runtime allocated by window_created");
        let rt_app = app
            .runtime(appwin_id)
            .expect("app-content window runtime allocated by window_created");

        // ── THE KIND-KEYED DIFFERENTIAL (D2). ────────────────────────────
        //
        // The framework-chrome window themes (subscription installed) EVEN
        // THOUGH the app called `.no_theme()`; the app-content window honors
        // `.no_theme()` (no subscription). The discriminator is KIND, not
        // title. Greens at TC.1b ONLY if the gate keys on
        // `WindowKind::FrameworkChrome`.
        assert!(
            rt_chrome.has_theme_subscription(),
            "FRAMEWORK CHROME ALWAYS THEMES: a WindowKind::FrameworkChrome \
             window MUST theme (theme subscription installed) regardless of \
             the app's `.no_theme()` and regardless of its title. RED until \
             TC.1b: today theming is keyed on `config.title == \
             DEVTOOLS_WINDOW_TITLE` (app.rs:1784), so a FrameworkChrome window \
             NOT titled \"DevTools\" does NOT theme under `.no_theme()`. GREEN \
             at TC.1b ONLY when the gate keys on WindowKind::FrameworkChrome. \
             AP#18 revert-replay: revert the kind gate to the title band-aid → \
             this RED (chrome stops theming)."
        );
        assert!(
            !rt_app.has_theme_subscription(),
            "APP CONTENT HONORS .no_theme(): a WindowKind::AppContent window in \
             a `.no_theme()` app MUST NOT theme — the opt-out is honored for \
             the app's own content."
        );

        // Defensive: the differential is across two windows of DIFFERENT KIND
        // in the SAME `.no_theme()` app (chrome themes ∧ app-content does not)
        // — the kind discriminator, not a title or palette proxy.
        assert_ne!(
            rt_chrome.has_theme_subscription(),
            rt_app.has_theme_subscription(),
            "the WindowKind differential MUST be a real difference between a \
             FrameworkChrome window (themed) and an AppContent window \
             (not themed) in the same `.no_theme()` app."
        );

        // Pin the variant identities so the case names the full two-variant
        // enum shape §8.5 specifies (not just one arm).
        assert!(matches!(kind_app, WindowKind::AppContent));
        assert!(matches!(kind_chrome, WindowKind::FrameworkChrome));
    });
}
