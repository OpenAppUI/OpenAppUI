//! **Phase 4.3 TC.1a (D1 / AC-8) — a window's painted theme follows
//! ITS OWN resolved per-window `ThemeIntent`.**
//!
//! AMENDED from the P3.1 "theme write fans out to ALL windows" contract
//! to the per-window-intent contract this card's foundation refactor
//! establishes. The original test (and the model it pinned) asserted
//! that ONE process-global `theme_signal` themes EVERY window
//! identically. TC.1a replaces the two process-global `App` fields with
//! a `window_id → ThemeIntent` map, so a window's theme follows its OWN
//! resolved intent — two windows of the SAME app may resolve to
//! DIFFERENT theme states (ARCHITECTURE.md §8.5 "Window scope — theme
//! intent is PER-WINDOW"; macOS `NSWindow.appearance` is per-window).
//!
//! # The per-window-intent contract this pins (AC-8)
//!
//! ONE `WidgetApp`, TWO windows, INDEPENDENT per-window intent assigned
//! via the TC.1a `.window_theme_intent(id, intent)` builder:
//!
//! - Window A → `ThemeIntent::Explicit(signal)`: themed. A theme write
//!   to `signal` reaches A's runtime within one frame (subscription
//!   installed).
//! - Window B → `ThemeIntent::Disabled`: NOT themed. B's runtime stays
//!   at `ComputedStyle::root_default` with NO subscription — the theme
//!   write to A's signal does NOT touch B.
//!
//! **Passes on the new model, FAILS on the old shared-signal model**
//! (AC-8 proof obligation): under the v0.1 process-global `theme_signal`,
//! `.theme(signal)` themed EVERY window, so window B would also be
//! subscribed and dirtied — the `!rt_b.has_theme_subscription()` +
//! "B not dirtied" assertions below would FAIL. Only the per-window
//! intent map lets A be themed while B (same app) is `Disabled`.
//!
//! **Producer:** `signal.set(Theme::dark())` on the signal window A
//! resolves via `ThemeIntent::Explicit(signal)`.
//!
//! **Consumer:** each per-window `Runtime`'s
//! `theme_paint_dirty: Rc<Cell<bool>>` flag (observable via the
//! __test-support `Runtime::has_pending_theme_repaint()` after
//! `SignalRuntime::flush()`) + `has_theme_subscription()`.
//!
//! **Production code cited (BINDING per AP#11):**
//!
//! - `crates/openapp-widget/src/app.rs` (`ThemeIntent`,
//!   `WidgetApp::window_theme_intent`, the per-window resolution in
//!   `App::window_created`) — the TC.1a foundation.
//! - `crates/openapp-widget/src/runtime.rs` (`Runtime::subscribe_theme`)
//!   — installs the effect that flips the dirty bit on signal write.
//!
//! **Mutation / AP#18 revert-replay witness.** Collapsing the per-window
//! resolution in `window_created` back to a process-global field read
//! merges A's and B's intent → B gains a subscription (or A loses one) →
//! the two-window differential (A themed ∧ B not) FAILS RED. This is the
//! two-window differential, not a single-window palette proxy (the
//! Entry 2 §D2.5 overclaim antidote).

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{App, WindowConfig, WindowHandle, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{PaintCtx, Renderable, ThemeIntent, Widget, WidgetApp};

// ── Singleton worker. ────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ── Stub widget. ─────────────────────────────────────────────────────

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

/// **AC-8 — a window's painted theme follows ITS OWN resolved
/// per-window `ThemeIntent` (themed A ∧ Disabled B, one app).**
///
/// ONE `WidgetApp`; window A given `ThemeIntent::Explicit(signal)` and
/// window B given `ThemeIntent::Disabled` via `.window_theme_intent(...)`.
/// A theme write to `signal` reaches A (subscription installed, dirtied
/// within one frame) but does NOT touch B (no subscription, never
/// dirtied). The per-window differential is what the old shared-signal
/// model could not express: under v0.1, `.theme(signal)` themed EVERY
/// window so B would also subscribe + dirty.
#[test]
fn seam_widgetapp_theme_write_reaches_all_windows() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        let _registry = install_production_dispatcher_for_test_support();

        // ── ONE app; TWO windows with INDEPENDENT per-window intent. ─────
        let signal: Signal<Theme> = Signal::new(Theme::light());
        let window_a = WindowId::MAIN;
        let window_b = WindowId::from_raw(std::num::NonZeroU64::new(0xB).unwrap());

        let mut app = WidgetApp::new(|| WidgetApp::root(StubWidget))
            // Window A: themed via an explicit signal. `Explicit` takes a
            // `ReadSignal<Theme>` — the window subscribes, it does not write —
            // so the handle is narrowed with the sanctioned `read_only()`. The
            // test keeps `signal` (the write privilege), which is precisely
            // what the theme write below exercises.
            .window_theme_intent(window_a, ThemeIntent::Explicit(signal.read_only()))
            // Window B: opted out — `ThemeIntent::Disabled` in the SAME app.
            .window_theme_intent(window_b, ThemeIntent::Disabled);

        // Create both windows from the ONE app through the real
        // `window_created` path (the per-window resolution fires here).
        let handle_a = empty_window_handle_for_test_support(window_a);
        app.window_created(
            window_a,
            &WindowConfig::default().title("window-a-themed"),
            &handle_a,
        );
        let handle_b = empty_window_handle_for_test_support(window_b);
        app.window_created(
            window_b,
            &WindowConfig::default().title("window-b-no-theme"),
            &handle_b,
        );

        // ── PER-WINDOW INTENT readback (the `window_id → ThemeIntent` map). ─
        assert!(
            matches!(app.theme_intent(window_a), ThemeIntent::Explicit(_)),
            "AC-8: window A's RESOLVED intent must be Explicit — the \
             per-window map keeps A's intent distinct from B's."
        );
        assert!(
            matches!(app.theme_intent(window_b), ThemeIntent::Disabled),
            "AC-8: window B's RESOLVED intent must be Disabled — in the SAME \
             app where A is Explicit. The old process-global model could not \
             express a per-window Disabled while a sibling is Explicit."
        );

        // ── THE PER-WINDOW SUBSCRIPTION DIFFERENTIAL. ────────────────────
        //
        // A themed (subscription installed); B not. Under the OLD
        // shared-signal model `.theme(signal)` subscribed every window, so
        // B's `!has_theme_subscription()` assertion would FAIL — the AC-8
        // "fails against the old model" proof obligation.
        assert!(
            app.runtime(window_a).unwrap().has_theme_subscription(),
            "AC-8: window A (ThemeIntent::Explicit) MUST resolve to a themed \
             runtime (theme subscription installed)."
        );
        assert!(
            !app.runtime(window_b).unwrap().has_theme_subscription(),
            "AC-8: window B (ThemeIntent::Disabled) MUST resolve to an \
             UN-themed runtime (no theme subscription) — in the SAME app \
             where window A is themed. AP#18 revert-replay: collapse the \
             per-window resolution in `window_created` back to a \
             process-global field read → A's and B's intent merge → B gains \
             a subscription → RED."
        );

        // Consume A's initial-fire dirt to start clean.
        app.runtime(window_a).unwrap().consume_theme_paint_dirty();
        assert!(!app.runtime(window_a).unwrap().has_pending_theme_repaint());
        // B was never subscribed, so it has no theme dirt to consume.
        assert!(!app.runtime(window_b).unwrap().has_pending_theme_repaint());

        // ── Drive the theme write into A's signal; flush within one frame. ─
        signal.set(Theme::dark());
        SignalRuntime::flush();

        // POST: A dirtied (its own intent's signal fired); B untouched (it
        // resolved Disabled — no subscription bound it to A's signal).
        assert!(
            app.runtime(window_a).unwrap().has_pending_theme_repaint(),
            "AC-8: window A MUST have theme_paint_dirty set within one frame \
             of `signal.set(Theme::dark())` (A resolves ThemeIntent::Explicit \
             on this signal). Mutation target: revert \
             `Runtime::subscribe_theme` to a no-op body — RED for A."
        );
        assert!(
            !app.runtime(window_b).unwrap().has_pending_theme_repaint(),
            "AC-8: window B MUST NOT be dirtied by a write to window A's \
             signal — B resolved ThemeIntent::Disabled, so no subscription \
             couples it to A's signal. Under the OLD shared-signal model B \
             would be subscribed to the same signal and WOULD dirty here — \
             this assertion is the per-window-intent contract that fails \
             against the old model."
        );

        assert!(
            signal.peek().is_dark(),
            "Window A's signal value is Theme::dark post-write."
        );

        drop(app);
        drop(_registry);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
    });
}

/// **AC #7 — per-window scope-isolation co-witness.**
///
/// After the theme write reaches all 3 windows, each window's
/// `Runtime` still has its OWN dirty-bit state (consuming A's does
/// NOT consume B's or C's). This is the M1-M6 co-witness — the
/// actual M7 seam test ships in P3.4.
///
/// Mutation: if the dirty bit were stored in a shared global rather
/// than per-window, consuming A's would zero out B + C's. This
/// assertion FAILS RED under that mutation.
#[test]
fn seam_widgetapp_theme_preserves_per_window_scope_isolation() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        let _registry = install_production_dispatcher_for_test_support();

        let mut app = WidgetApp::new(|| WidgetApp::root(StubWidget))
            .with_per_window_body(|_id: WindowId| Box::new(StubWidget) as Box<dyn Widget>);

        let signal: Signal<Theme> = Signal::new(Theme::light());
        app = app.theme(signal.clone());

        let handle_b = WindowHandle::open(WindowConfig::default().title("b")).expect("open B");
        let handle_c = WindowHandle::open(WindowConfig::default().title("c")).expect("open C");
        let pending = drain_deferred_queue_for_test_support();
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }

        let window_a = WindowId::MAIN;
        let window_b = handle_b.id();
        let window_c = handle_c.id();

        // Consume the initial-fire dirt.
        app.runtime(window_a).unwrap().consume_theme_paint_dirty();
        app.runtime(window_b).unwrap().consume_theme_paint_dirty();
        app.runtime(window_c).unwrap().consume_theme_paint_dirty();

        // Drive the theme write + flush.
        signal.set(Theme::dark());
        SignalRuntime::flush();

        // All three windows dirty.
        assert!(app.runtime(window_a).unwrap().has_pending_theme_repaint());
        assert!(app.runtime(window_b).unwrap().has_pending_theme_repaint());
        assert!(app.runtime(window_c).unwrap().has_pending_theme_repaint());

        // Consume A's dirty bit. B + C must remain dirty —
        // per-window state independence.
        let a_was_dirty = app.runtime(window_a).unwrap().consume_theme_paint_dirty();
        assert!(a_was_dirty, "A's dirty bit returns true on consume");

        assert!(
            !app.runtime(window_a).unwrap().has_pending_theme_repaint(),
            "A post-consume is clean."
        );
        assert!(
            app.runtime(window_b).unwrap().has_pending_theme_repaint(),
            "M1-M6 co-witness: consuming A's dirty bit does NOT consume B's. \
             Mutation target: collapse `Runtime.theme_paint_dirty` into a \
             shared global `Rc<Cell<bool>>` across all runtimes — this \
             assertion FAILS RED because B's dirty state becomes coupled \
             to A's consume call."
        );
        assert!(
            app.runtime(window_c).unwrap().has_pending_theme_repaint(),
            "Same as B: per-window dirty isolation preserved."
        );

        drop(app);
        drop(_registry);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
    });
}
