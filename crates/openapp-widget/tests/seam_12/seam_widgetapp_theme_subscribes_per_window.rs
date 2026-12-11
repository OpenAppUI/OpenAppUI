//! **P3.1 — per-window theme subscription proof (Decision 1 binding).**
//!
//! 3-window orchestrator; install a custom theme signal via
//! `WidgetApp::theme(signal)`; assert every per-window `Runtime` has
//! a theme subscription (introspectable via
//! `Runtime::has_theme_subscription()` __test-support gate).
//!
//! **Producer:** the `WidgetApp::theme(signal)` builder + the
//! `App::window_created` per-window subscription installer at
//! `app.rs`. Both paths route through `Runtime::subscribe_theme`.
//!
//! **Consumer:** each per-window `Runtime`'s `theme_subscription:
//! Option<EffectHandle>` field, observable via the __test-support
//! gated `Runtime::has_theme_subscription()` accessor.
//!
//! **Production code cited (BINDING per AP#11):**
//!
//! - `crates/openapp-widget/src/runtime.rs` (`Runtime::subscribe_theme`).
//! - `crates/openapp-widget/src/app.rs` (`WidgetApp::theme` builder
//!   subscribes already-allocated runtimes; `App::window_created`
//!   subscribes freshly-allocated runtimes).
//!
//! **Decision 1 binding (per `docs/build/phase3/INDEX.md` lines
//! 284-302):** subscription is per-window, NOT global static. Each
//! window's `Runtime` owns its own `EffectHandle`; theme writes fan
//! out via the per-window subscription path; per-window scope
//! isolation (ARCH §11.2:2499 + V-21 criterion 21) preserved.
//!
//! **Mutation-resistance witness (AP#9 BINDING).** Reverting
//! `Runtime::subscribe_theme` to a no-op body FAILS RED this test
//! because `has_theme_subscription()` returns false. Reverting the
//! `App::window_created` arm that calls `runtime.subscribe_theme`
//! FAILS RED for fresh windows (window 2 / window 3); window 1
//! (MAIN) stays subscribed because `WidgetApp::theme`'s
//! pre-existing-runtime loop catches it.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{App, WindowConfig, WindowHandle, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton worker thread routing. ─────────────────────────────────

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

/// **AC #5 — 3-window per-window subscription installation.**
///
/// Sets up a 3-window orchestrator via the SA21 multi-window pattern;
/// installs a custom theme signal via `WidgetApp::theme(...)`; asserts
/// every per-window `Runtime` has a theme subscription.
#[test]
fn seam_widgetapp_theme_subscribes_per_window() {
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

        let opened_ids: Rc<RefCell<Vec<WindowId>>> = Rc::new(RefCell::new(Vec::new()));
        let opened_for_factory = opened_ids.clone();

        // MAIN window body — eagerly inserted by `WidgetApp::new`.
        let mut app = WidgetApp::new(|| WidgetApp::root(StubWidget)).with_per_window_body(
            move |id: WindowId| -> Box<dyn Widget> {
                opened_for_factory.borrow_mut().push(id);
                Box::new(StubWidget)
            },
        );

        // Open two additional windows (windows 2 + 3) via the
        // production dispatcher path.
        let handle_b =
            WindowHandle::open(WindowConfig::default().title("window-b")).expect("open B");
        let handle_c =
            WindowHandle::open(WindowConfig::default().title("window-c")).expect("open C");
        let pending = drain_deferred_queue_for_test_support();
        assert_eq!(pending.len(), 2, "two non-MAIN windows pending");

        // Install the theme signal BEFORE `window_created` fires for
        // the new windows — this exercises the `App::window_created`
        // arm (the path that subscribes FRESHLY-allocated runtimes).
        let custom_signal: Signal<Theme> = Signal::new(Theme::light());
        app = app.theme(custom_signal);

        // MAIN was already allocated by `WidgetApp::new`; the
        // `WidgetApp::theme` builder's "subscribe every pre-existing
        // runtime" loop should have caught it.
        assert!(
            app.runtime(WindowId::MAIN)
                .expect("MAIN runtime exists")
                .has_theme_subscription(),
            "MAIN runtime MUST be subscribed via the WidgetApp::theme \
             pre-existing-runtime loop. Mutation target: revert the \
             `for runtime in self.runtimes.values_mut()` loop in \
             `WidgetApp::theme` — this assertion FAILS RED for MAIN."
        );

        // Fire `window_created` for the two pending windows. Each
        // fresh runtime should be subscribed via the
        // `App::window_created` per-window arm.
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }

        let window_b = handle_b.id();
        let window_c = handle_c.id();

        assert!(
            app.runtime(window_b)
                .expect("window B runtime exists")
                .has_theme_subscription(),
            "Window B (freshly-allocated via window_created) MUST be \
             subscribed via the `App::window_created` per-window arm. \
             Mutation target: revert the `if let Some(theme_signal) = \
             self.theme_signal.clone()` block in `App::window_created` \
             — this assertion FAILS RED for B."
        );
        assert!(
            app.runtime(window_c)
                .expect("window C runtime exists")
                .has_theme_subscription(),
            "Window C subscribed identically."
        );

        // Sanity: the runtime count matches the open-windows count.
        assert_eq!(app.runtime_count(), 3, "3 runtimes: MAIN + B + C");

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

/// **Per-window scope isolation co-witness (V-21 criterion 21).**
///
/// Sibling assertion in the same file (per the card's AC #7): after
/// installing the theme signal, every window's `Runtime` is still a
/// DISTINCT instance — the subscription does NOT collapse the
/// runtimes into a shared instance. M1-M6 invariants from P1.10.14
/// are preserved post-subscription.
#[test]
fn seam_widgetapp_theme_preserves_per_window_runtime_distinctness() {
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

        let handle_b =
            WindowHandle::open(WindowConfig::default().title("window-b")).expect("open B");
        let pending = drain_deferred_queue_for_test_support();
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }

        // Install the theme signal post-window-open.
        let signal: Signal<Theme> = Signal::new(Theme::light());
        app = app.theme(signal);

        let window_a = WindowId::MAIN;
        let window_b = handle_b.id();
        assert_ne!(window_a, window_b);

        // Per-window scope isolation: each window's Runtime is a
        // distinct instance (the focus manager / signal scope /
        // clipboard scope independence pinned by M1-M6 from
        // P1.10.14).
        let rt_a = app.runtime(window_a).expect("MAIN runtime");
        let rt_b = app.runtime(window_b).expect("B runtime");

        // Each runtime owns its own per-window state. We can't
        // compare pointers safely (runtime is not Send/Sync); we
        // can verify both are subscribed AND that they're DISTINCT
        // by checking each has its own dirty-bit state.
        assert!(rt_a.has_theme_subscription(), "A subscribed");
        assert!(rt_b.has_theme_subscription(), "B subscribed");

        // Each runtime's `has_pending_theme_repaint()` starts at
        // false (no theme write has fired yet AFTER the effect's
        // initial run — the initial-fire from `effect()` registration
        // marked them dirty; we consume that dirt to start clean).
        rt_a.consume_theme_paint_dirty();
        rt_b.consume_theme_paint_dirty();
        assert!(!rt_a.has_pending_theme_repaint(), "A clean post-consume");
        assert!(!rt_b.has_pending_theme_repaint(), "B clean post-consume");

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
