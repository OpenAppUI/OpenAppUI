//! INTENTIONAL RED — Phase 4.3 AP#15 diagnostic (lands on main RED by design).
//!
//! EXPECTED TO FAIL on `main` until **TC.1b** lands (`WindowKind { AppContent,
//! FrameworkChrome }` in openapp-platform, which deletes the `is_devtools_window`
//! title band-aid at app.rs:1784 and keys the theme gate on window KIND). It pins
//! the title-string over-match: an app-content window titled exactly
//! `DEVTOOLS_WINDOW_TITLE` that opted out via `.no_theme()` is wrongly given a
//! `subscribe_theme` effect because the gate keys on `config.title`, not on kind.
//!
//! DO NOT "fix" this by deleting or #[ignore]-ing it — it is a TRACKED intentional
//! RED. It flips GREEN when TC.1b replaces the title check with a `WindowKind`
//! discriminator. AP#18 revert-replay arm: restore the `|| is_devtools_window`
//! conjunct → RED; key on `WindowKind` → GREEN.
//! Registry: docs/compaction_temp.md § "Intentional RED diagnostics on main".
//!
//! # The gap (D2.1 title band-aid consequence)
//!
//! Under `.no_theme()`, the `window_created` subscribe gate at
//! `crates/openapp-widget/src/app.rs:1785` reads:
//!
//! ```ignore
//! let is_devtools_window = config.title == openapp_platform::DEVTOOLS_WINDOW_TITLE; // :1784
//! if !self.theme_explicitly_disabled || is_devtools_window {                        // :1785
//!     // ... auto-install Theme::system_signal(), runtime.subscribe_theme(...) // :1820
//! }
//! ```
//!
//! The title STRING is the sole discriminator. Any window titled exactly
//! `"DevTools"` (the value of `openapp_platform::DEVTOOLS_WINDOW_TITLE`)
//! takes the override arm — INCLUDING legitimate app content that opted
//! out of theming via `WidgetApp::no_theme()`. The band-aid that fixes
//! the framework's own DevTools chrome (AP#15 Part A) over-matches any
//! app-content window that happens to share the title.
//!
//! # Why RED today
//!
//! With `theme_explicitly_disabled == true`, an app-content window
//! titled `DEVTOOLS_WINDOW_TITLE` still enters the `|| is_devtools_window`
//! arm. The arm finds `theme_signal == None`, auto-installs
//! `Theme::system_signal()`, and calls `runtime.subscribe_theme` (:1820)
//! — so `runtime.has_theme_subscription()` returns `TRUE` for a window
//! that explicitly opted out. The companion arm proves the user-visible
//! consequence: with the system theme forced to Dark, the over-matched
//! runtime's `clear_color()` flips to the dark backdrop instead of
//! staying at the legacy light backdrop the `.no_theme()` opt-out
//! promises.
//!
//! # Why it goes GREEN under TC.1b (no rewrite)
//!
//! Once `WindowKind {AppContent, FrameworkChrome}` lands and threads
//! through `WindowConfig`, `open_devtools_window` declares
//! `FrameworkChrome`, and the `is_devtools_window` title check
//! (app.rs:1784) is DELETED so the gate keys on kind: an app-content
//! window (default `WindowKind::AppContent`) titled `"DevTools"` then
//! honors `.no_theme()` -> `has_theme_subscription() == false` -> GREEN.
//! This test asserts only on existing accessors
//! (`theme_explicitly_disabled`, `runtime`, `has_theme_subscription`,
//! `clear_color`) and the existing `DEVTOOLS_WINDOW_TITLE` constant, so
//! it stays valid across TC.1b with no rewrite.
//!
//! # AP#18 revert-replay arm
//!
//! Revert-replay: re-introduce/retain the `|| is_devtools_window` title
//! conjunct in `window_created` -> the over-match assertion goes RED
//! (app-content DevTools-titled window subscribes again); replace with
//! the WindowKind discriminator -> GREEN. Mechanism proven: theming keys
//! on window kind, not the title string — not a palette proxy.
//!
//! # Today's-API-only discipline
//!
//! This test references NO not-yet-existent API. It does not name
//! `WindowKind` or `ThemeIntent` (both confirmed absent). The entire gap
//! is expressed on the existing public surface:
//! `WidgetApp::new`/`.no_theme()`/`.theme_explicitly_disabled()`/
//! `window_created`/`runtime()`/`has_theme_subscription()`/`clear_color()`
//! + public `openapp_platform::DEVTOOLS_WINDOW_TITLE` +
//!   `WindowConfig::title()` + `force_system_theme_for_test`.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId, DEVTOOLS_WINDOW_TITLE};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{palette, Theme};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton main-thread worker (P1.1 thread-affinity pattern). ────────
//
// Every `WidgetApp::new` call constructs a `Runtime` which transitively
// asserts main-thread via `SignalRuntime::assert_main_thread`. The
// singleton-worker pattern keeps each `#[test]` body on the same thread
// that allocated the static `OnceLock<Mutex<Sender<Job>>>` so the
// assertion stays satisfied for the lifetime of the test binary.
// Mirrors the canonical shape from
// `seam_no_theme_keeps_runtime_at_root_default.rs`.

use openapp_test_worker::on_main;

// ── Stub widget. No children, no signals; identical shape to the
// canonical sibling test `seam_no_theme_keeps_runtime_at_root_default.rs`. ──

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

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=RED-diagnostic-overmatch;
// mechanism=`App::window_created`'s `|| is_devtools_window` title
// conjunct (app.rs:1785, keyed on config.title == DEVTOOLS_WINDOW_TITLE
// at :1784) over-matches an app-content window titled 'DevTools' under
// `.no_theme()`, auto-installing `Theme::system_signal()` and calling
// `runtime.subscribe_theme` (:1820) so the opt-out window subscribes.
/// **C2_BAND_AID_OVER_MATCH — an app-content window titled exactly
/// `DEVTOOLS_WINDOW_TITLE` must HONOR `.no_theme()` regardless of title.**
///
/// RED today: the title-string discriminator over-matches the
/// app-content window, so `has_theme_subscription()` returns `true` and
/// (under forced Dark) `clear_color()` flips to the dark backdrop.
/// GREEN under TC.1b: keying the gate on `WindowKind::AppContent` (with
/// the title check deleted) lets the opt-out hold.
#[test]
fn no_theme_app_window_titled_devtools_is_overmatched() {
    on_main(|| {
        // ── Build the app with an explicit `.no_theme()` opt-out. ──────
        let body = || WidgetApp::root(StubWidget);
        let mut app = WidgetApp::new(body).no_theme();

        // Orchestrator-side witness: the opt-out flag flipped at
        // builder-chain time. This is the precondition that makes the
        // `!self.theme_explicitly_disabled` conjunct in the gate FALSE
        // — so the ONLY way the override arm executes for our window is
        // the `|| is_devtools_window` title conjunct over-matching.
        assert!(
            app.theme_explicitly_disabled(),
            "PRE-window_created: WidgetApp::new(body).no_theme() MUST flip \
             the `theme_explicitly_disabled` orchestrator-side opt-out flag. \
             If false here, the test premise is invalid (the window would \
             subscribe through the legitimate `!theme_explicitly_disabled` \
             arm, not the over-matching title arm)."
        );

        // ── Force the system theme to Dark for the whole test body. ────
        //
        // Bound as `dark_guard` (not `_dark_guard`) so the audit-ap11
        // AST-walker counts this as a production caller of
        // `force_system_theme_for_test` (the `let _<name>` shape is a
        // ghost-token reach per the P4.20 #AUDIT-2 ghost-let convention).
        // The guard is held for RAII; its NAME is unused but the BINDING
        // is load-bearing — dropping it early reverts the forced reader.
        #[allow(unused_variables)]
        let dark_guard = force_system_theme_for_test(Theme::dark());

        // ── Open an APP-CONTENT second window titled exactly
        // `DEVTOOLS_WINDOW_TITLE`. ─────────────────────────────────────
        //
        // We use a FRESH (non-MAIN) WindowId so MAIN's eager-allocated
        // runtime is irrelevant: this window's subscription state is
        // driven solely by the `window_created` gate evaluated against
        // THIS config's title. The window is ordinary app content — there
        // is no WindowKind to distinguish it today (TC.1b adds one); the
        // ONLY thing tying it to the override arm is the title string.
        let app_content_id = WindowId::from_raw(std::num::NonZeroU64::new(4242).unwrap());
        let handle = empty_window_handle_for_test_support(app_content_id);
        let cfg = WindowConfig::default().title(DEVTOOLS_WINDOW_TITLE);
        app.window_created(app_content_id, &cfg, &handle);

        let runtime = app
            .runtime(app_content_id)
            .expect("app-content window runtime allocated by window_created");

        // ── PRIMARY over-match assertion. ──────────────────────────────
        //
        // An app-content window that opted out via `.no_theme()` must NOT
        // be subscribed to a theme signal — regardless of its title. RED
        // today: the `|| is_devtools_window` title conjunct (app.rs:1785,
        // keyed on config.title == DEVTOOLS_WINDOW_TITLE at :1784)
        // over-matches, auto-installs `Theme::system_signal()`, and calls
        // `runtime.subscribe_theme` (:1820) — so this returns `true`.
        assert!(
            !runtime.has_theme_subscription(),
            "C2_BAND_AID_OVER_MATCH (PRIMARY): an app-content window titled \
             exactly DEVTOOLS_WINDOW_TITLE ({DEVTOOLS_WINDOW_TITLE:?}) that \
             opted out via `.no_theme()` MUST NOT have a `subscribe_theme` \
             effect installed. The window's title is NOT a statement about \
             whether it is framework chrome. RED today: the title-STRING \
             discriminator (`is_devtools_window = config.title == \
             DEVTOOLS_WINDOW_TITLE` at app.rs:1784, consumed by the `|| \
             is_devtools_window` conjunct at :1785) over-matches this \
             app-content window, so `App::window_created` auto-installs \
             `Theme::system_signal()` and calls `runtime.subscribe_theme` \
             (:1820), making `has_theme_subscription()` return TRUE for a \
             window that explicitly opted out. GREEN under TC.1b: once the \
             gate keys on WindowKind::AppContent and the title check at \
             :1784 is DELETED, the opt-out holds and this returns false. \
             AP#18 revert-replay: retain the `|| is_devtools_window` title \
             conjunct -> RED here; replace with the WindowKind \
             discriminator -> GREEN. Mechanism: theming keys on window \
             kind, not the title string."
        );

        // ── COMPANION user-visible consequence assertion. ──────────────
        //
        // With the system theme forced to Dark, an honored `.no_theme()`
        // opt-out keeps the per-window theme cell at
        // `ComputedStyle::root_default` (transparent background), so
        // `Runtime::clear_color()` falls back to the legacy LIGHT backdrop
        // (`palette::NEUTRAL_BACKDROP_LIGHT`, the pre-fix `#F5F5F7`). The
        // over-match instead cascades `Theme::dark()` into the cell, so
        // `clear_color()` flips to the dark backdrop. We assert the
        // backdrop STAYS at the legacy light value — the user-visible
        // proof that the opt-out window was NOT silently re-themed.
        let legacy_light = palette::NEUTRAL_BACKDROP_LIGHT;
        let observed = runtime.clear_color();
        assert_eq!(
            observed, legacy_light,
            "C2_BAND_AID_OVER_MATCH (COMPANION): under \
             force_system_theme_for_test(Theme::dark()), an app-content \
             window titled DEVTOOLS_WINDOW_TITLE that opted out via \
             `.no_theme()` MUST keep its window-clear backdrop at the \
             legacy light value NEUTRAL_BACKDROP_LIGHT ({legacy_light:?}) \
             — the `.no_theme()` opt-out promises root_default rendering, \
             NOT a dark flip. RED today: the title over-match subscribes \
             the runtime to `Theme::system_signal()`, the subscribe_theme \
             effect cascades `Theme::dark()` into the per-window theme \
             cell, and `Runtime::clear_color()` (runtime.rs:2649) then \
             returns the DARK backdrop instead of the legacy light \
             fallback. Got {observed:?}. GREEN under TC.1b: with the gate \
             keyed on WindowKind::AppContent (title check at app.rs:1784 \
             DELETED), no subscription is installed, the cell stays at \
             root_default (transparent), and clear_color() falls back to \
             NEUTRAL_BACKDROP_LIGHT."
        );
    });
}
