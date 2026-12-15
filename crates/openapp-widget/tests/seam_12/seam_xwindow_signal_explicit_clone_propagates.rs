//! **P1.10.14 / SA67 — M1.b (cross-window signal explicit-clone propagation).**
//!
//! **Producer:** a [`openapp_signals::Signal<i32>`] constructed OUTSIDE
//! any per-window scope (lives in the thread-local default scope per
//! P1.5.3). A `Signal::clone()` is captured into BOTH per-window body
//! factories.
//!
//! **Consumer:** the same `Signal::clone()` read inside window B's
//! body factory. Per `crates/openapp-signals/src/signal.rs:64` Signal
//! is `Clone, Copy` — clones share the same underlying SignalKey +
//! ScopeKey, so writes through clone-A are visible to clone-B.
//!
//! **Production code cited (BINDING per AP#11):**
//!
//! - `crates/openapp-signals/src/signal.rs:64-74` — `#[derive(Clone, Copy)]`
//!   on `Signal<T>`; clones share the underlying graph entry (same
//!   SignalKey, same ScopeKey).
//! - `crates/openapp-widget/src/app.rs:593-610` — `window_created`
//!   invokes the per-window body factory; closures captured by the
//!   factory (e.g., an outer Signal clone) are reused across windows.
//! - `docs/ARCHITECTURE.md` §11.2: "Global signals (signals declared
//!   outside any window's scope) are visible across windows."
//!
//! **v0.1 contract pin — Phase-3 todo-app shape.** This is the shape
//! Phase 3's todo app uses: a single outer `Signal<Vec<Todo>>` (or
//! similar) cloned into each per-window body factory; writes in
//! window A are observed by window B on the next frame's flush. M1.b
//! pins THIS contract — explicit-clone sharing IS supported and IS
//! cross-window-visible.
//!
//! **Mutation-resistance witness.** Reverting `Signal<T>`'s `Copy`
//! impl (e.g., removing the `#[derive(Clone, Copy)]` and replacing
//! with a "per-clone fresh value" impl) would make B's clone read its
//! own initial value rather than A's writes. M1.b FAILS RED under
//! that mutation because B's reader observes 0, not A's set value.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{
    App, EventResult, Modifiers, MouseButton, UiEvent, WindowConfig, WindowHandle, WindowId,
};
use openapp_signals::Signal;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

use openapp_test_worker::on_main;

/// Leaf widget that captures a shared (cloned) `Signal<i32>` and
/// increments it on every `MouseUp`.
struct SharedCounterRoot {
    /// Clone of the OUTER signal — points to the same underlying
    /// SignalCell as the test's outer `shared_counter` handle. Per
    /// `signal.rs:64-74` Signal is Copy; clones share the graph entry.
    shared_count: Signal<i32>,
}

impl Renderable for SharedCounterRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for SharedCounterRoot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 200.0,
            height: 200.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::MouseUp { .. } => {
                self.shared_count.update(|c| *c += 1);
                EventResult::Handled
            }
            UiEvent::MouseDown { .. } => EventResult::Handled,
            _ => EventResult::Ignored,
        }
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "SharedCounterRoot"
    }
}

use openapp_paint::test_support::mock::MockPainter;
/// **M1.b — Explicit-clone shareability across windows.** The outer
/// signal is constructed BEFORE WidgetApp + factory; its `Signal::clone()`
/// is captured into both per-window factories. Writes in window A's
/// handler are visible to a peek through window B's clone.
#[test]
fn seam_xwindow_signal_explicit_clone_propagates() {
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

        // Outer signal — lives in the thread-local default scope (per
        // P1.5.3 — no explicit SignalScope::run wrapping this). Cloned
        // into both per-window factories.
        let outer_shared: Signal<i32> = Signal::new(0_i32);

        // Capture window-id-keyed per-window CLONES so the test can
        // assert that BOTH windows' factories observed the SAME outer
        // signal handle (same SignalKey).
        let window_clones: Rc<RefCell<std::collections::HashMap<WindowId, Signal<i32>>>> =
            Rc::new(RefCell::new(std::collections::HashMap::new()));
        let window_clones_for_factory = window_clones.clone();

        let mut app = WidgetApp::new({
            let outer_shared = outer_shared.clone();
            move || {
                WidgetApp::root(SharedCounterRoot {
                    shared_count: outer_shared.clone(),
                })
            }
        })
        .with_per_window_body({
            let outer_shared = outer_shared.clone();
            move |id: WindowId| -> Box<dyn Widget> {
                // Explicit-clone capture: `Signal::clone()` shares the
                // cell, so `outer_shared` is shared into each factory
                // invocation. The cloned-into-factory Signal points at
                // the SAME SignalCell as outer_shared (Q31 + signal.rs:64).
                let clone = outer_shared.clone();
                window_clones_for_factory
                    .borrow_mut()
                    .insert(id, clone.clone());
                Box::new(SharedCounterRoot {
                    shared_count: clone,
                })
            }
        });

        // Open A and B.
        let handle_a =
            WindowHandle::open(WindowConfig::default().title("window-a")).expect("open A");
        let handle_b =
            WindowHandle::open(WindowConfig::default().title("window-b")).expect("open B");
        let pending = drain_deferred_queue_for_test_support();
        assert_eq!(pending.len(), 2);
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }
        let window_a = handle_a.id();
        let window_b = handle_b.id();

        let viewport = Size {
            width: 320.0,
            height: 320.0,
        };
        let mut painter = MockPainter::default();
        app.draw(window_a, &mut painter, viewport);
        app.draw(window_b, &mut painter, viewport);

        // PRE: outer signal at 0; both window clones at 0.
        let clone_a = window_clones
            .borrow()
            .get(&window_a)
            .cloned()
            .expect("A factory ran");
        let clone_b = window_clones
            .borrow()
            .get(&window_b)
            .cloned()
            .expect("B factory ran");
        assert_eq!(outer_shared.peek(), 0, "PRE: outer signal at 0");
        assert_eq!(clone_a.peek(), 0, "PRE: A's clone reads 0");
        assert_eq!(clone_b.peek(), 0, "PRE: B's clone reads 0");

        // Drive 5 clicks at window A.
        let click_pos = Point::new(100.0, 100.0);
        for _ in 0..5 {
            let _ = app.on_event(
                window_a,
                &openapp_platform::input_recipe::MouseDown {
                    pos: click_pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = app.on_event(
                window_a,
                &openapp_platform::input_recipe::MouseUp {
                    pos: click_pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            // App::draw drives the per-window runtime's flush_signals.
            app.draw(window_a, &mut painter, viewport);
        }

        // POST: A's writes propagated to B's clone (same SignalCell).
        // Also need B's runtime to flush so any subscribed reads observe
        // the new value; peek() bypasses subscription and reads the
        // current cell value directly (per signal.rs:157).
        app.draw(window_b, &mut painter, viewport);

        assert_eq!(
            outer_shared.peek(),
            5,
            "M1.b sanity: outer signal at 5 after 5 writes via A's clone"
        );
        assert_eq!(
            clone_a.peek(),
            5,
            "M1.b sanity: A's clone reads 5 (it's the writer)"
        );
        assert_eq!(
            clone_b.peek(),
            5,
            "M1.b BINDING — window B's CLONE of the outer signal MUST \
             read 5 after window A's 5 writes. This is the Phase-3 todo \
             app shape: one outer Signal cloned into both windows; \
             writes propagate via shared underlying SignalCell. Mutation \
             target: revert Signal<T>: Copy + Clone (signal.rs:64) to \
             a per-clone value-copy impl; test FAILS RED because B's \
             clone reads 0 instead of 5. Production-reach: \
             signal.rs::Signal::update through the shared graph entry."
        );

        // Symmetric: a click in window B also propagates back to A.
        let _ = app.on_event(
            window_b,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            window_b,
            &openapp_platform::input_recipe::MouseUp {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        app.draw(window_b, &mut painter, viewport);
        app.draw(window_a, &mut painter, viewport);
        assert_eq!(
            clone_a.peek(),
            6,
            "M1.b symmetric — A's clone observes B's writes (cross-window \
             propagation is bidirectional via the shared SignalCell)"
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
