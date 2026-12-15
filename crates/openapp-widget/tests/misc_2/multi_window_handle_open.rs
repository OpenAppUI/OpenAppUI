//! Integration tests for the P1.13 multi-window orchestrator.
//!
//! Per `docs/build/phase1/p1-13-multi-window.md` AC #4 + #17, this binary
//! exercises:
//!
//! - `WindowHandle::open(config)` returns a fresh non-`MAIN` `WindowId`
//!   when the orchestrator is bound on the current thread.
//! - `WidgetApp::create_window` allocates monotonically from `2`.
//! - `App::on_window_close` returning `false` keeps the runtime
//!   registered.
//! - `App::on_window_close` returning `true` drops the per-window runtime
//!   (firing the slotmap drop unregister path inside `Runtime`).
//!
//! # Singleton-worker thread routing
//!
//! `openapp-signals` uses a process-global `OnceLock<ThreadId>` to
//! enforce single-threaded access (the P0.3-pattern thread-affinity
//! sentinel). `cargo test` spawns a fresh OS thread per `#[test]`, so
//! without serialization the second test's thread would fail the
//! debug-assert. This file routes every test body through a singleton
//! worker thread, mirroring P1.1 / P1.12 / P1.6.
//!
//! # Test-support feature gates
//!
//! Each `#[test]` is wrapped in `#[path = "../"] mod multi_window_handle_open`
//! so cargo's `--list` output reports `multi_window_handle_open::<test_name>`
//! per the AC #4 verbatim list. The `#[path = "../"]` attribute keeps the
//! inner module mapped to the same file.

// ---------------------------------------------------------------------------
// Singleton worker thread routing.
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

// ---------------------------------------------------------------------------
// Test bodies — wrapped in a `#[path = "../"] mod` so the test names land at
// `multi_window_handle_open::<name>` per the card's AC #4 verbatim list.
// ---------------------------------------------------------------------------

#[allow(clippy::module_inception)]
#[path = "../"]
mod multi_window_handle_open {
    use super::on_main;

    use openapp_geo::{Size, WidgetId};
    use openapp_paint::Painter;
    use openapp_platform::window::install_window_open_dispatcher_for_test_support;
    use openapp_platform::{
        App, EventResult, PlatformError, UiEvent, WindowConfig, WindowHandle, WindowId,
    };
    use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

    /// Minimal leaf widget for tests. No children, no signals, no paint.
    /// Used as a placeholder body for `WidgetApp::new`.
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

    /// AC #4 + #17: `WindowHandle::open` returns a fresh `WindowId` that
    /// is NOT `WindowId::MAIN` when the orchestrator is bound.
    #[test]
    fn open_returns_fresh_non_main_window_id() {
        on_main(|| {
            // Arrange: orchestrator + dispatcher installed on this
            // (singleton-worker) thread.
            let app = WidgetApp::new(|| WidgetApp::root(StubWidget));
            let (_cell, dispatcher) = app.install_for_test_support();
            install_window_open_dispatcher_for_test_support(dispatcher);

            // Act.
            let handle: WindowHandle =
                WindowHandle::open(WindowConfig::default()).expect("open succeeded");

            // Assert. AC #17 verbatim regex: `assert_ne!\(.*WindowId::MAIN\)`.
            assert_ne!(handle.id(), WindowId::MAIN);
            // Stronger: the first allocated id is exactly 2 (the
            // monotonic counter starts at 2).
            assert_eq!(handle.id().raw().get(), 2);

            // Cleanup so subsequent tests on this worker don't see a
            // stale dispatcher.
            // The installed closure owns the app cell; close its real runtimes
            // before resetting that retained dispatcher registration.
            assert!(_cell.borrow_mut().on_window_close(handle.id()));
            assert!(_cell.borrow_mut().on_window_close(WindowId::MAIN));
            drop(_cell);
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform::window::open_dispatcher"])
                    .expect("reset after fixture teardown")
            };
        });
    }

    /// AC #4: `WidgetApp::create_window` allocates fresh ids
    /// monotonically starting from 2.
    #[test]
    fn create_window_allocates_monotonically_from_two() {
        on_main(|| {
            let mut app = WidgetApp::new(|| WidgetApp::root(StubWidget));
            let id1 = app.create_window(WindowConfig::default());
            let id2 = app.create_window(WindowConfig::default());
            let id3 = app.create_window(WindowConfig::default());

            assert_eq!(id1.raw().get(), 2);
            assert_eq!(id2.raw().get(), 3);
            assert_eq!(id3.raw().get(), 4);

            // Each new id corresponds to a fresh per-window runtime.
            assert!(app.has_runtime(WindowId::MAIN));
            assert!(app.has_runtime(id1));
            assert!(app.has_runtime(id2));
            assert!(app.has_runtime(id3));
            // MAIN + three fresh windows = 4 runtimes.
            assert_eq!(app.runtime_count(), 4);
        });
    }

    /// AC #4: `App::on_window_close` returning `false` keeps the runtime
    /// registered.
    ///
    /// The default `WidgetApp::on_window_close` returns `true`, so we
    /// override via a wrapper `App` that delegates everything but
    /// `on_window_close`. (Per ARCH §11.2:2467, returning `false` is the
    /// "save before close" veto path.)
    #[test]
    fn on_window_close_false_keeps_runtime_registered() {
        on_main(|| {
            // Use a wrapper `App` that vetoes close on every window.
            // The wrapper holds the inner `WidgetApp` and forwards all
            // other methods.
            struct VetoWrapper {
                inner: WidgetApp,
            }
            impl App for VetoWrapper {
                fn primary_window(&self) -> WindowId {
                    self.inner.primary_window()
                }
                fn on_event(&mut self, window: WindowId, event: &UiEvent) -> EventResult {
                    self.inner.on_event(window, event)
                }
                fn draw(&mut self, window: WindowId, painter: &mut dyn Painter, size: Size) {
                    self.inner.draw(window, painter, size);
                }
                fn create_window(&mut self, config: WindowConfig) -> WindowId {
                    self.inner.create_window(config)
                }
                fn on_window_close(&mut self, _window: WindowId) -> bool {
                    // Veto every close request.
                    false
                }
            }

            let mut wrapper = VetoWrapper {
                inner: WidgetApp::new(|| WidgetApp::root(StubWidget)),
            };
            // Allocate one fresh window so we have a non-MAIN runtime to
            // attempt to close.
            let new_id = wrapper.create_window(WindowConfig::default());
            assert!(wrapper.inner.has_runtime(new_id));
            assert_eq!(wrapper.inner.runtime_count(), 2);

            // Act: signal close on the new window. The wrapper vetoes it.
            let close_decision = wrapper.on_window_close(new_id);
            assert!(!close_decision, "veto wrapper must return false");

            // Assert: the runtime is still registered. The framework's
            // contract (ARCH §11.2:2467) says callers honoring a `false`
            // return must NOT drop the per-window runtime; this
            // assertion confirms our wrapper preserved the entry.
            assert!(
                wrapper.inner.has_runtime(new_id),
                "veto must not drop the per-window runtime"
            );
            assert_eq!(wrapper.inner.runtime_count(), 2);
        });
    }

    /// AC #4: `App::on_window_close` returning `true` (the default
    /// `WidgetApp` policy) drops the per-window runtime.
    ///
    /// This exercises the load-bearing slotmap-drop unregister path:
    /// dropping a `Runtime` fires `SignalScope::drop` which walks the
    /// Q40 trampolines for every widget in that window's arena.
    #[test]
    fn on_window_close_true_drops_runtime() {
        on_main(|| {
            let mut app = WidgetApp::new(|| WidgetApp::root(StubWidget));
            let new_id = app.create_window(WindowConfig::default());
            assert!(app.has_runtime(new_id));
            assert_eq!(app.runtime_count(), 2);

            // Act: default `on_window_close` returns true.
            let close_decision = app.on_window_close(new_id);
            assert!(close_decision, "default on_window_close must return true");

            // Assert: the runtime entry is gone. Calling `on_event` on
            // the dropped id is a silent no-op (returns `Ignored`).
            assert!(
                !app.has_runtime(new_id),
                "default close must drop the per-window runtime"
            );
            assert_eq!(app.runtime_count(), 1);
            assert_eq!(
                app.on_event(
                    new_id,
                    &UiEvent::Resize {
                        new_size: Size::default()
                    }
                ),
                EventResult::Ignored,
                "on_event on a dropped window must return Ignored"
            );

            // Sanity: WindowId::MAIN is still around.
            assert!(app.has_runtime(WindowId::MAIN));
        });
    }

    /// Sanity (not in AC #4 list, but useful): with no dispatcher
    /// installed, `WindowHandle::open` returns `RuntimeNotStarted` —
    /// confirms the typed-error path required by AC #15.
    #[test]
    fn open_without_dispatcher_returns_runtime_not_started() {
        on_main(|| {
            // Make sure no dispatcher leaked from another test.
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform::window::open_dispatcher"])
                    .expect("reset after fixture teardown")
            };
            match WindowHandle::open(WindowConfig::default()) {
                Err(PlatformError::RuntimeNotStarted { message }) => {
                    assert!(
                        message.contains("multi-window dispatcher"),
                        "expected descriptive message, got {message}"
                    );
                }
                Err(other) => panic!("expected RuntimeNotStarted, got {other}"),
                Ok(_) => panic!("expected RuntimeNotStarted, got Ok"),
            }
        });
    }
}
