//! **P1.10.14 / SA67 — M6 (cross-window lifecycle: open → close → reopen with fresh state).**
//!
//! **Producer:** `WindowHandle::open` + `App::window_created` + the
//! per-window factory; `App::on_window_close` for the close half.
//!
//! **Consumer:** the orchestrator's per-window `Runtime` slot — observable
//! via [`WidgetApp::has_runtime`] / [`WidgetApp::runtime_count`] /
//! [`WidgetApp::runtime`]; and the `runtime::dropped` trace event
//! emission (SA67 Amendment 3 — added to production atomic per AP#7).
//!
//! **Production code cited (BINDING per AP#11):**
//!
//! - `crates/openapp-widget/src/app.rs:522-535` — `App::on_window_close`
//!   default impl: `self.runtimes.remove(&window).is_some()` — the
//!   entry is REMOVED from the HashMap; the per-window `Runtime` is
//!   dropped, firing its `impl Drop` (which since SA67 emits a
//!   `runtime::dropped` event).
//! - `crates/openapp-widget/src/app.rs:537-611` — `App::window_created`:
//!   `runtime_was_present` boolean gates factory invocation; if a
//!   window is closed (removed from `runtimes`) and reopened (new
//!   WindowId — IDs are monotonic, never reused), the factory is
//!   invoked AGAIN with FRESH state.
//! - `crates/openapp-widget/src/app.rs:391-398` + `:555-558` —
//!   `next_id` only increments; WindowIds are NEVER reused.
//! - `crates/openapp-widget/src/runtime.rs:1568-1597` — `impl Drop for
//!   Runtime` (SA67 emits `runtime::dropped` here).
//!
//! **v0.1 contract pin.** Closed windows DROP their state. Reopening
//! (with a fresh WindowId) yields a fresh runtime with the factory
//! re-invoked.
//!
//! **Three sub-assertions (M6.a / M6.b / M6.c).**
//! - M6.a — Close window A; A's runtime slot is FREED (`has_runtime`
//!   returns false; `runtime_count` decreases by 1). Mutation target:
//!   replace `self.runtimes.remove` with `is_some()` only — under
//!   that mutation A's slot persists, test FAILS RED.
//! - M6.b — Open a fresh window (new monotonic WindowId); factory
//!   re-invoked with fresh state. NEW window's counter signal reads 0,
//!   NOT the stale value from the prior pre-close window.
//! - M6.c — `runtime::dropped` event observed after close. Distinguishes
//!   "Runtime correctly dropped" from "Runtime leaked across reopen"
//!   — a defect the RSS bound alone could mask (allocator may not
//!   release pages even on Drop).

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
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

use openapp_test_worker::on_main;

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

use openapp_paint::test_support::mock::MockPainter;
/// **M6 — Lifecycle open → close → reopen (sub-assertions M6.a/b/c).**
#[test]
fn seam_xwindow_lifecycle_open_close_reopen() {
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

        // Install TestSubscriber BEFORE the orchestrator so we capture
        // the `runtime::dropped` event for M6.c.
        let mut trace_guard = TestSubscriber::install();

        let handles: Rc<RefCell<std::collections::HashMap<WindowId, Signal<i32>>>> =
            Rc::new(RefCell::new(std::collections::HashMap::new()));
        let handles_for_factory = handles.clone();

        let mut app = WidgetApp::new(|| {
            WidgetApp::root(CounterRoot {
                count: Signal::new(0_i32),
            })
        })
        .with_per_window_body(move |id: WindowId| -> Box<dyn Widget> {
            let root = CounterRoot {
                count: Signal::new(0_i32),
            };
            handles_for_factory
                .borrow_mut()
                .insert(id, root.count.clone());
            Box::new(root)
        });

        // ── Stage 1 — open window A; drive 5 clicks; signal reads 5. ──
        let handle_a =
            WindowHandle::open(WindowConfig::default().title("lifecycle-a")).expect("open A");
        let pending = drain_deferred_queue_for_test_support();
        assert_eq!(pending.len(), 1);
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }
        let window_a = handle_a.id();
        assert!(app.has_runtime(window_a), "stage 1 — A's runtime present");
        let runtime_count_after_open_a = app.runtime_count();
        assert_eq!(
            runtime_count_after_open_a, 2,
            "stage 1 — MAIN + A = 2 runtimes"
        );

        let viewport = Size {
            width: 320.0,
            height: 320.0,
        };
        let mut painter = MockPainter::default();
        app.draw(window_a, &mut painter, viewport);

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
        let sig_a = handles
            .borrow()
            .get(&window_a)
            .cloned()
            .expect("A's signal captured by factory");
        assert_eq!(
            sig_a.peek(),
            5,
            "stage 1 — A's per-window counter = 5 after 5 clicks"
        );

        // Drain the trace buffer so the `runtime::dropped` assertion
        // for M6.c isolates the close event.
        let _warmup = trace_guard.subscriber_mut().drain();

        // ── Stage 2 — close window A (M6.a). ─────────────────────
        let closed = app.on_window_close(window_a);
        assert!(closed, "M6.a — default close returns true");

        // ── M6.a LOAD-BEARING — A's runtime slot is FREED. ───────
        assert!(
            !app.has_runtime(window_a),
            "M6.a BINDING — after on_window_close(A), the orchestrator's \
             runtime slot for A's WindowId is FREED. has_runtime(A) MUST \
             be false. Mutation target: revert HashMap::remove in \
             app.rs:530 to a no-op (return true without remove); under \
             that mutation has_runtime(A) stays TRUE, test FAILS RED. \
             Production-reach: app.rs:522-535 on_window_close default \
             impl."
        );
        assert_eq!(
            app.runtime_count(),
            runtime_count_after_open_a - 1,
            "M6.a — runtime_count decreases by exactly 1 (only A's slot \
             freed)"
        );
        assert!(
            app.runtime(window_a).is_none(),
            "M6.a — runtime(A) returns None for closed window"
        );

        // ── M6.c LOAD-BEARING — `runtime::dropped` event observed. ──
        let after_close_records = trace_guard.subscriber_mut().drain();
        let dropped_events: Vec<_> = after_close_records
            .iter()
            .filter(|r| r.kind == openapp_trace::TraceKind::Event && r.name == "runtime::dropped")
            .collect();
        assert_eq!(
            dropped_events.len(),
            1,
            "M6.c BINDING (SA67 Amendment 3) — closing window A MUST \
             emit exactly ONE `runtime::dropped` trace event. Got {} \
             events. Mutation target: remove the openapp_trace::event! \
             emission in impl Drop for Runtime (runtime.rs:1568-1597); \
             under that mutation 0 events recorded, test FAILS RED. \
             Production-reach: runtime.rs Drop impl + app.rs \
             on_window_close → HashMap::remove → Runtime drop firing.",
            dropped_events.len()
        );
        let dropped_event = dropped_events[0];
        let mut saw_window_id_a = false;
        for (k, v) in &dropped_event.fields {
            if *k == "window_id" {
                if let OwnedFieldValue::U64(n) = v {
                    if *n == window_a.raw().get() {
                        saw_window_id_a = true;
                    }
                }
            }
        }
        assert!(
            saw_window_id_a,
            "M6.c BINDING — runtime::dropped event MUST carry \
             window_id={} (window A's raw id). The event is the \
             load-bearing structural witness that A's Runtime actually \
             dropped (not just was removed from the HashMap; the field \
             value comes from `self.window_id.raw().get()` inside the \
             Drop impl).",
            window_a.raw().get()
        );

        // Also check `runtime_lifetime_frames` is present + carries a
        // u64 (the count == 0 at this point because the orchestrator's
        // `Runtime::tick` isn't driven by `App::draw` directly — frame
        // counter increments inside Runtime::tick which isn't on the
        // WidgetApp draw path. We just assert FIELD presence + type.)
        let mut saw_lifetime_field = false;
        for (k, v) in &dropped_event.fields {
            if *k == "runtime_lifetime_frames" {
                if let OwnedFieldValue::U64(_) = v {
                    saw_lifetime_field = true;
                }
            }
        }
        assert!(
            saw_lifetime_field,
            "M6.c BINDING — runtime::dropped event MUST carry a \
             `runtime_lifetime_frames` u64 field. Production-reach: \
             runtime.rs Drop impl emission shape."
        );

        // ── Stage 3 — reopen (M6.b). New WindowId, fresh state. ──
        let handle_a2 =
            WindowHandle::open(WindowConfig::default().title("lifecycle-a2")).expect("reopen A2");
        let pending2 = drain_deferred_queue_for_test_support();
        assert_eq!(pending2.len(), 1);
        for (id, config) in &pending2 {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }
        let window_a2 = handle_a2.id();

        // M6.b sub-witness — WindowId monotonicity (never reused). The
        // new window's id MUST be different from the closed window's
        // id; the orchestrator's `next_id` field only increments per
        // app.rs:391-398.
        assert_ne!(
            window_a2, window_a,
            "M6.b sub-witness — WindowIds are NEVER reused (monotonic). \
             Closed window A had id={:?}; reopened window A2 has \
             id={:?}. The two are distinct.",
            window_a, window_a2
        );
        assert!(window_a2.raw().get() > window_a.raw().get());
        assert!(app.has_runtime(window_a2));

        // ── M6.b LOAD-BEARING — fresh counter signal starts at 0. ──
        let sig_a2 = handles
            .borrow()
            .get(&window_a2)
            .cloned()
            .expect("A2's signal captured by factory");
        assert_eq!(
            sig_a2.peek(),
            0,
            "M6.b BINDING — reopened window's per-window counter signal \
             starts at 0 (NOT 5 — A's state was DROPPED on close; the \
             factory was invoked AGAIN with fresh Signal::new(0_i32)). \
             Mutation target: change WidgetApp::on_window_close to skip \
             HashMap::remove + skip dropping pending_bodies — under that \
             mutation the prior runtime persists, window_created's \
             `runtime_was_present` check at app.rs:547-548 returns true, \
             the factory is NOT re-invoked, and the orphan-pre-existing \
             state's counter reads 5 instead of 0. Test FAILS RED. \
             Production-reach: app.rs:537-611 window_created factory \
             re-invocation path."
        );

        // Sanity: closed A's old signal handle still reads 5 (the
        // Signal's underlying SignalCell is owned by the dropped
        // Runtime's SignalScope, which has been disposed; but the
        // PEEK reads via `with_runtime` graph access which returns
        // the underlying value if the scope key is still valid in
        // the graph. SignalScope::Drop disposes via signal-key
        // unregister; calling peek on a disposed signal returns the
        // default OR panics in debug. We DON'T rely on this — just
        // demonstrate that sig_a2 is independent of sig_a.)

        // Drive a click on the reopened window; its counter should
        // increment to 1 (NOT 6, NOT 5+1 — independent state).
        app.draw(window_a2, &mut painter, viewport);
        let _ = app.on_event(
            window_a2,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            window_a2,
            &openapp_platform::input_recipe::MouseUp {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        app.draw(window_a2, &mut painter, viewport);
        assert_eq!(
            sig_a2.peek(),
            1,
            "M6.b — reopened window's counter increments independently; \
             one click → 1 (NOT 6)."
        );

        // ── Stage 4 — idempotent close on missing window. ────────
        let close_again = app.on_window_close(window_a);
        // The default `on_window_close` impl returns `true`
        // unconditionally (it just `is_some()`-checks the remove
        // result internally for the body drain). Per the card
        // M6.c idempotency note: HashMap::remove on missing key
        // returns None, harmless — no panic.
        assert!(
            close_again,
            "M6 idempotency — re-closing already-closed window returns \
             true and does NOT panic (HashMap::remove on missing key is \
             harmless)"
        );
        assert!(
            !app.has_runtime(window_a),
            "M6 idempotency — re-closing leaves A's slot still free"
        );

        drop(trace_guard);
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
