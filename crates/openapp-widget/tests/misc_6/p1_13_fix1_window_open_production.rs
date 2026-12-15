//! Integration tests for **P1.13-fix1** — `WindowHandle::open` production
//! wiring + deferred-creation queue.
//!
//! Per Staff Adjudication 8 (`docs/build/questions.md` Q42), P1.13's
//! original `WindowHandle::open` shipped only a test-support-gated
//! dispatcher install. P1.13-fix1 lands the production wiring:
//!
//! - `OpenAppHandler::resumed` installs the production `OPEN_DISPATCHER`
//!   via `make_production_dispatcher`.
//! - The production dispatcher pre-allocates a `WindowId` (so
//!   `WindowHandle::open` returns a handle whose `id()` resolves
//!   synchronously) and enqueues a `(WindowId, WindowConfig)` pair onto
//!   the per-thread deferred-creation queue.
//! - `OpenAppHandler::about_to_wait` drains the queue with
//!   `&ActiveEventLoop` in scope, materializes each winit window via
//!   `event_loop.create_window(...)`, and calls `App::window_created` so
//!   `WidgetApp` can allocate the per-window `Runtime`.
//!
//! The drain itself requires `&ActiveEventLoop`, which `cargo test` on
//! macOS is forbidden from constructing per Q29 ("real winit calls
//! prohibited in `cargo test`"). These tests therefore exercise the
//! pieces that DON'T require `&ActiveEventLoop`:
//!
//! - The dispatcher's pre-allocation + enqueue behavior.
//! - `WidgetApp::window_created` provisioning a fresh `Runtime` for the
//!   pre-allocated id (the same hook the production drain calls).
//!
//! `crates/openapp-widget/tests/multi_window_handle_open.rs` covers the
//! P1.13 in-process orchestrator surface; this binary covers the
//! production install path that P1.13 left to the staff Q42 follow-on.

// ---------------------------------------------------------------------------
// Singleton worker thread routing.
//
// Same pattern as `tests/multi_window_handle_open.rs`. `openapp-signals`
// uses a process-global `OnceLock<ThreadId>` to enforce single-threaded
// access; cargo's per-test fresh threads would trip it. Routing every
// test body through one worker satisfies the contract.
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

// ---------------------------------------------------------------------------
// Test bodies — wrapped in a `#[path = "../"] mod` so the test names land at
// `p1_13_fix1_window_open_production::<name>` per the maker contract.
// ---------------------------------------------------------------------------

#[path = "../"]
#[allow(clippy::module_inception)] // the file became a family module of the same name
mod p1_13_fix1_window_open_production {
    use super::on_main;

    use openapp_geo::WidgetId;
    use openapp_platform::window::{
        drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
        install_production_dispatcher_for_test_support,
    };
    use openapp_platform::{App, WindowConfig, WindowHandle, WindowId};
    use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

    /// Minimal leaf widget for tests. No children, no signals, no paint.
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
            Some(openapp_widget::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn children(&self, _out: &mut Vec<WidgetId>) {}
    }

    /// The production dispatcher (the same closure
    /// `OpenAppHandler::resumed` installs in `run_app`) returns a handle
    /// whose `id()` resolves synchronously, even though the OS window is
    /// deferred to the next event-loop tick.
    #[test]
    fn production_dispatcher_open_returns_handle_with_synchronous_id() {
        on_main(|| {
            // Setup: clean per-thread state, install the production
            // dispatcher (the SAME closure the platform's `resumed`
            // callback installs).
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

            // Act: call `WindowHandle::open(config)` from the same thread
            // (mirrors user code calling it from inside `App::on_event`).
            let handle: WindowHandle =
                WindowHandle::open(WindowConfig::default()).expect("dispatcher returned Ok");

            // Assert: the handle's id resolves synchronously.
            assert_ne!(handle.id(), WindowId::MAIN);
            // The first allocated id is exactly 2 (the per-thread counter
            // starts at 2 after `reset_deferred_creation_for_test_support`).
            assert_eq!(handle.id().raw().get(), 2);

            // Cleanup so later tests on this worker see a fresh state.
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

    /// The production dispatcher enqueues a pending request onto the
    /// per-thread deferred-creation queue rather than materializing the
    /// OS window inline. The platform's `OpenAppHandler::about_to_wait`
    /// drains this queue against the live `&ActiveEventLoop`.
    #[test]
    fn production_dispatcher_enqueues_pending_window_for_drain() {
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

            // Act: pre-allocate two ids by opening two handles. The OS
            // windows are NOT materialized (no `&ActiveEventLoop` here);
            // both go onto the queue.
            let h1 = WindowHandle::open(WindowConfig::default().title("first"))
                .expect("first open succeeded");
            let h2 = WindowHandle::open(WindowConfig::default().title("second"))
                .expect("second open succeeded");

            // Assert: both ids resolved synchronously and are monotonic.
            assert_eq!(h1.id().raw().get(), 2);
            assert_eq!(h2.id().raw().get(), 3);

            // Drain the queue (__test-support helper that returns the
            // `(WindowId, WindowConfig)` pairs without going through
            // winit). Production drain happens inside
            // `OpenAppHandler::about_to_wait`.
            let pending = drain_deferred_queue_for_test_support();
            assert_eq!(pending.len(), 2, "two opens enqueue two requests");
            assert_eq!(pending[0].0, h1.id(), "queued id matches handle id");
            assert_eq!(pending[0].1.title, "first");
            assert_eq!(pending[1].0, h2.id(), "queued id matches handle id");
            assert_eq!(pending[1].1.title, "second");

            // Subsequent drain returns empty — the queue was consumed.
            let pending_after = drain_deferred_queue_for_test_support();
            assert!(
                pending_after.is_empty(),
                "queue empty after drain, got {} entries",
                pending_after.len()
            );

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

    /// `WidgetApp::window_created` (the `App` trait hook the platform's
    /// drain loop calls per item #4 of SA8) provisions a fresh per-window
    /// `Runtime` for the pre-allocated id. Idempotent: calling it twice
    /// for the same id does not double-allocate.
    #[test]
    fn widget_app_window_created_hook_allocates_per_window_runtime() {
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

            let mut app = WidgetApp::new(|| WidgetApp::root(StubWidget));
            assert_eq!(
                app.runtime_count(),
                1,
                "MAIN runtime exists at construction"
            );
            assert!(app.has_runtime(WindowId::MAIN));

            // Act: synthesize the production drain by calling
            // `WindowHandle::open` (pre-allocates id, enqueues request)
            // and then invoking the `App::window_created` hook directly
            // (mirrors `OpenAppHandler::drain_pending_windows` calling
            // `self.app.window_created(id, &config)`).
            let handle = WindowHandle::open(WindowConfig::default()).expect("open succeeded");
            assert!(
                !app.has_runtime(handle.id()),
                "no runtime allocated until window_created fires"
            );

            // Drain queue + invoke hook. SA21: the hook now requires a
            // `&WindowHandle`; synthesize one per id via the
            // __test-support helper (registry-empty handle).
            let pending = drain_deferred_queue_for_test_support();
            for (id, config) in &pending {
                let h = empty_window_handle_for_test_support(*id);
                app.window_created(*id, config, &h);
            }

            // Assert: the per-window runtime now exists for the id the
            // dispatcher pre-allocated and the user code holds in the
            // handle. The orchestrator's invariant — `WindowId ↔
            // Runtime` — is preserved end-to-end.
            assert!(
                app.has_runtime(handle.id()),
                "WidgetApp::window_created allocated the per-window runtime"
            );
            assert_eq!(app.runtime_count(), 2, "MAIN + the new window");

            // Idempotency: re-firing the hook for the same id is a
            // no-op.
            for (id, config) in &pending {
                let h = empty_window_handle_for_test_support(*id);
                app.window_created(*id, config, &h);
            }
            assert_eq!(app.runtime_count(), 2, "re-fire is idempotent");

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

    /// End-to-end synthesis: install the production dispatcher, open two
    /// windows from "user code", drain the queue, fire `window_created`
    /// for each — assert the orchestrator now has runtimes for both
    /// pre-allocated ids and the handles route to those ids.
    #[test]
    fn end_to_end_production_install_drains_to_widget_app_runtimes() {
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

            let mut app = WidgetApp::new(|| WidgetApp::root(StubWidget));

            // User code: open two windows from inside an event handler.
            // The handle ids are synchronously available.
            let h1 =
                WindowHandle::open(WindowConfig::default().title("alpha")).expect("first open");
            let h2 =
                WindowHandle::open(WindowConfig::default().title("beta")).expect("second open");

            // Platform side: drain on next tick.
            let pending = drain_deferred_queue_for_test_support();
            assert_eq!(pending.len(), 2);
            for (id, config) in &pending {
                // In production, this happens INSIDE
                // `OpenAppHandler::drain_pending_windows` AFTER the OS
                // window is materialized via
                // `event_loop.create_window(...)`. SA21: the hook now
                // accepts a `&WindowHandle` so the orchestrator can
                // wire the per-window IME cursor-area callback.
                let h = empty_window_handle_for_test_support(*id);
                app.window_created(*id, config, &h);
            }

            // Assert: orchestrator has runtimes for both pre-allocated
            // ids; the handle ids match.
            assert!(app.has_runtime(h1.id()));
            assert!(app.has_runtime(h2.id()));
            assert_eq!(app.runtime_count(), 3, "MAIN + alpha + beta");
            assert_ne!(h1.id(), h2.id(), "ids are distinct");
            assert_ne!(h1.id(), WindowId::MAIN);
            assert_ne!(h2.id(), WindowId::MAIN);

            // Closing the alpha window via the default `WidgetApp::on_window_close`
            // policy drops the per-window runtime, exercising the
            // slotmap-drop unregister path on the production-allocated
            // runtime (proves the production install integrates with the
            // existing close-path).
            assert!(app.on_window_close(h1.id()), "default close returns true");
            assert!(!app.has_runtime(h1.id()), "alpha runtime dropped");
            assert!(app.has_runtime(h2.id()), "beta runtime preserved");
            assert_eq!(app.runtime_count(), 2, "MAIN + beta");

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
}
