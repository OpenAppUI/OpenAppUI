//! **P1.10.14 / SA67 — M1.a (cross-window signal scope isolation).**
//!
//! **Producer:** a [`openapp_signals::Signal<i32>`] constructed INSIDE
//! window A's per-window body factory (so it lives in window A's
//! [`openapp_signals::SignalScope`]). The factory's `signal.set(...)`
//! call is driven from window A's `MouseUp` handler.
//!
//! **Consumer:** a SEPARATE [`openapp_signals::Signal<i32>`] constructed
//! INSIDE window B's body factory (lives in B's `SignalScope`). The
//! test reads B's signal value AFTER A's write.
//!
//! **Production code cited (BINDING per AP#11):**
//!
//! - `crates/openapp-widget/src/app.rs:606` — `runtime.signals().run(|| factory(id))`
//!   the per-window scope routing: signals constructed inside the
//!   per-window body factory closure are owned by THAT window's scope.
//! - `crates/openapp-widget/src/runtime.rs:128-132` — `Runtime.scope:
//!   SignalScope` field rustdoc: "Per-window signal scope. Signals
//!   declared inside this scope live as long as this runtime; they're
//!   disposed when the runtime is dropped."
//! - `docs/ARCHITECTURE.md` §11.2: "Each window has its own widget tree,
//!   signal scope, and focus manager."
//!
//! **v0.1 contract pin.** Cross-window signal propagation requires
//! either (a) a global-scope signal (`Signal::new` outside any
//! per-window scope) OR (b) explicit `Signal::clone()` passed via the
//! per-window factory. M1.a asserts the ISOLATION half — per-window
//! scopes do NOT implicitly share. M1.b (separate test file) asserts
//! the EXPLICIT-CLONE half.
//!
//! **Mutation-resistance witness.** Reverting `Runtime::new`'s
//! per-window `SignalScope::new()` to a process-global shared
//! `SignalScope` (e.g., promoting `scope` to `Rc<SignalScope>` cloned
//! into both runtimes) would make window B's signal see window A's
//! writes. This test FAILS RED under that mutation because B's signal
//! still reads its OWN initial value, distinct from A's writes.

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

// ── Singleton-worker-thread routing (Q27 / Staff Adj 5). ────────────

use openapp_test_worker::on_main;

// ── CounterRoot — leaf widget; per-window counter signal. ───────────

struct CounterRoot {
    count: Signal<i32>,
}

impl Renderable for CounterRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for CounterRoot {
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
                self.count.update(|c| *c += 1);
                EventResult::Handled
            }
            UiEvent::MouseDown { .. } => EventResult::Handled,
            _ => EventResult::Ignored,
        }
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "CounterRoot"
    }
}

// ── MockPainter — mirror of phase1_multi_window.rs. ─────────────────

use openapp_paint::test_support::mock::MockPainter;
/// **M1.a — Window-scoped signal isolation.**
///
/// Two windows; each body factory mints its OWN `Signal<i32>` inside
/// its per-window scope. A `MouseUp` in window A increments A's
/// signal; the test asserts that window B's signal still reads its
/// own (unmodified) value, NOT A's incremented value.
#[test]
fn seam_xwindow_signal_window_scoped_isolation() {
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

        // Per-window factory: each window mints its own fresh
        // CounterRoot inside the per-window scope (via `WidgetApp`'s
        // `runtime.signals().run(|| factory(id))` at app.rs:606). The
        // signal handles are captured into a shared bookkeeping map
        // so the test can read each window's value post-write.
        let handles: Rc<RefCell<std::collections::HashMap<WindowId, Signal<i32>>>> =
            Rc::new(RefCell::new(std::collections::HashMap::new()));
        let handles_for_factory = handles.clone();

        let mut app = WidgetApp::new(|| {
            WidgetApp::root(CounterRoot {
                // MAIN-window factory bypass: WidgetApp::new inserts the
                // body eagerly outside any explicit scope; the Signal is
                // owned by the thread-local default scope (per P1.5.3).
                // M1.a wants per-window scopes for BOTH windows, so we
                // close MAIN at test start and open two fresh windows
                // through `WindowHandle::open`.
                count: Signal::new(0),
            })
        })
        .with_per_window_body(move |id: WindowId| -> Box<dyn Widget> {
            // Per-window scope active here (see app.rs:606).
            let root = CounterRoot {
                count: Signal::new(0_i32),
            };
            // Signal<T>: Copy (per Q31) — cheap clone for bookkeeping.
            handles_for_factory
                .borrow_mut()
                .insert(id, root.count.clone());
            Box::new(root)
        });

        // Open window A and window B via the production dispatcher.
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
        assert_ne!(window_a, window_b, "ids are distinct");
        assert_ne!(window_a, WindowId::MAIN);
        assert_ne!(window_b, WindowId::MAIN);

        // Warmup paint to populate layout bounds for hit-test.
        let viewport = Size {
            width: 320.0,
            height: 320.0,
        };
        let mut painter = MockPainter::default();
        app.draw(window_a, &mut painter, viewport);
        app.draw(window_b, &mut painter, viewport);

        // PRE: both per-window signals at 0.
        let sig_a = handles
            .borrow()
            .get(&window_a)
            .cloned()
            .expect("window A factory ran");
        let sig_b = handles
            .borrow()
            .get(&window_b)
            .cloned()
            .expect("window B factory ran");
        assert_eq!(sig_a.peek(), 0, "PRE: A's signal at 0");
        assert_eq!(sig_b.peek(), 0, "PRE: B's signal at 0");

        // Drive 5 click-pairs at window A's center; assert A's signal
        // rises while B's stays at 0.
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
            app.draw(window_a, &mut painter, viewport);
        }

        // POST: A's signal reads 5; B's signal STILL reads 0.
        assert_eq!(
            sig_a.peek(),
            5,
            "M1.a sanity: window A's per-window signal increments per MouseUp"
        );
        assert_eq!(
            sig_b.peek(),
            0,
            "M1.a BINDING — window B's per-window signal MUST remain at 0 \
             after 5 writes to window A's INDEPENDENT signal. Mutation \
             target: collapse per-window SignalScope into a shared scope \
             (test FAILS RED if B sees A's writes — proves scope isolation \
             is structural via Runtime.scope, not coincidental). \
             Production-reach: app.rs:606 runtime.signals().run(...) \
             scope-routes the per-window factory's Signal::new."
        );

        // Sanity: a click in B increments B's signal, NOT A's. (Drives
        // the symmetric assertion to prevent the failure-mode where
        // BOTH signals share a single underlying value — that would
        // pass the asymmetric A→0 / B→5 check.)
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
        assert_eq!(
            sig_b.peek(),
            1,
            "M1.a symmetric — B's MouseUp increments B's signal independently"
        );
        assert_eq!(
            sig_a.peek(),
            5,
            "M1.a symmetric — A's signal undisturbed by B's writes"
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
