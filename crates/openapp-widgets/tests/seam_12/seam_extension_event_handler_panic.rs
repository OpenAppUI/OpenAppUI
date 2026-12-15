//! Seam — Custom event handler panic recovery (P1.10.5 E3, re-based on the
//! 2026-09 callback sweep).
//!
//! **Producer:** user code subscribed to a widget's one-shot `Event<T>` —
//! canonically `button.clicked().subscribe(..)` and
//! `container.clicked().subscribe(..)` (owner ruling #1: no widget builder
//! takes a callback; the subscriber runs in the effect phase of the flush).
//! **Consumer:** the widget runtime's effect-panic recovery boundary —
//! `Runtime::flush_for_guarded` in `crates/openapp-widget/src/runtime.rs`,
//! the ONE choke point frame step 4 (`flush_signals`), the timer drive and
//! `App::clear_color` route their `SignalRuntime::flush_for` through.
//!
//! ## Contract (BINDING — ARCH extension-contract seam #55)
//!
//! A user-supplied handler that panics MUST NOT hard-crash the framework.
//! The signals crate deliberately does NOT catch (ARCH §14.2, pinned
//! `event::panic`: a panicking subscriber propagates out of
//! `SignalRuntime::flush`); the WIDGET RUNTIME is the recovery boundary. At
//! the delivering flush it `catch_unwind`s, `log::error!`s, emits exactly
//! ONE structured `signal::effect_panic` trace event (`panic_msg` +
//! `origin` / `computation_id` / `event_id`), restores the trace parent
//! stack, and keeps the frame alive: the next flush delivers normally.
//!
//! ## What the tests assert (and why they are not vacuous)
//!
//! The panic arms drive the REAL path: a synthetic click through
//! `Runtime::dispatch_event` (the fire), then `Runtime::tick` — the frame
//! whose step 4 is the runtime's own guarded flush. They never call
//! `SignalRuntime::flush()` directly (that is the signals-level contract
//! other witnesses pin) — a direct flush would bypass the boundary under
//! test and the panic would simply unwind the test thread. Asserted:
//!
//! 1. `dispatch_event` reports `Handled` and the delivering `tick` RETURNS
//!    (no unwind out of the frame).
//! 2. The trace ring holds exactly ONE `signal::effect_panic` record whose
//!    `panic_msg` carries the user's message and whose `origin` / `event_id`
//!    name the delivering event.
//! 3. A healthy subscriber on the same event was delivered (registration
//!    order) and the NEXT click is delivered too — the runtime is not
//!    poisoned.
//!
//! AP#18: deleting the `catch_unwind` in `Runtime::flush_for_guarded` makes
//! both panic arms RED with the synthetic panic unwinding out of `tick`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Point;
use openapp_platform::event::{EventResult, Modifiers, MouseButton};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{button, container};
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_signals::Signal;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};

const SURFACE: Size = Size {
    width: 100.0,
    height: 40.0,
};

/// Every `signal::effect_panic` event in `records`, in emission order.
fn effect_panic_records(records: &[TraceRecord]) -> Vec<TraceRecord> {
    records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "signal::effect_panic")
        .cloned()
        .collect()
}

fn str_field(rec: &TraceRecord, key: &str) -> Option<String> {
    rec.fields.iter().find_map(|(k, v)| match v {
        OwnedFieldValue::Str(s) if k == key => Some(s.clone()),
        _ => None,
    })
}

fn u64_field(rec: &TraceRecord, key: &str) -> Option<u64> {
    rec.fields.iter().find_map(|(k, v)| match v {
        OwnedFieldValue::U64(n) if k == key => Some(*n),
        _ => None,
    })
}

/// The boundary's documented field shape: `panic_msg` carries the user's
/// message, `origin == "event"` (an `Event` subscriber IS an effect), and
/// `event_id` is the delivering event's `id().as_u64()` — the join key that
/// replaced the pre-sweep `widget_kind`.
fn assert_effect_panic_shape(rec: &TraceRecord, expected_msg: &str, expected_event_id: u64) {
    let msg =
        str_field(rec, "panic_msg").expect("`signal::effect_panic` carries `panic_msg` (Str)");
    assert!(
        msg.contains(expected_msg),
        "panic_msg must carry the user's panic message; got {msg:?}"
    );
    assert_eq!(
        str_field(rec, "origin").as_deref(),
        Some("event"),
        "a `clicked()` subscriber panic is reported with origin=\"event\""
    );
    assert_eq!(
        u64_field(rec, "event_id"),
        Some(expected_event_id),
        "event_id must be the delivering event's `Event::id().as_u64()`"
    );
    assert!(
        u64_field(rec, "computation_id").is_some_and(|id| id != 0),
        "computation_id names the dispatcher effect (non-zero when known)"
    );
}

// ───────────────────────────────────────────────────────────────────
// Singleton worker thread (mirror of maybe_signal.rs pattern).
// ───────────────────────────────────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ───────────────────────────────────────────────────────────────────
// Sub-test 1: a panicking `clicked()` subscriber does NOT unwind out of
// the frame that delivers it. Driven through dispatch + the runtime's own
// `tick` (frame step 4 = `Runtime::flush_for_guarded`), with the trace ring
// installed so the ONE `signal::effect_panic` record is asserted, and a
// healthy subscriber + a second click proving the runtime is not poisoned.
// ───────────────────────────────────────────────────────────────────

#[test]
fn panicking_on_click_does_not_hard_crash_framework() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let trace = TestSubscriber::install();

            let btn = button("ouch");
            let clicked = btn.clicked();
            let event_id = clicked.id().as_u64();

            // Registration order is delivery order: the healthy listener first,
            // so its delivery on the SAME flush is observable before the
            // panicking one aborts the round.
            let delivered = Signal::new(0u32);
            let _healthy = {
                let delivered = delivered.clone();
                clicked.subscribe(move |_| delivered.set(delivered.get() + 1))
            };
            // Panics exactly once (the first click); the second click is the
            // "healthy handler after the fault" arm.
            let armed = Rc::new(Cell::new(true));
            let _bomb = {
                let armed = Rc::clone(&armed);
                clicked.subscribe(move |_| {
                    if armed.replace(false) {
                        panic!("user code bug — synthetic");
                    }
                })
            };

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(7).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(btn));
            runtime.set_root(root_id);
            let mut painter = MockPainter::new();
            runtime.tick(&[], SURFACE, &mut painter);

            // ── click 1: the bomb goes off at the runtime's OWN flush ──
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = 5.0;
                let __w606_input_1 = 5.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let result = runtime.dispatch_event(&{
                let __w606_input_0 = 5.0;
                let __w606_input_1 = 5.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            assert_eq!(
                result,
                EventResult::Handled,
                "the click must reach the button (its `clicked()` fire is the \
                 dispatch outcome); a routing miss would make the panic arm \
                 pass by accident."
            );
            // Frame step 4 is the delivering flush — through
            // `Runtime::flush_for_guarded`. Returning from here IS assertion 1.
            runtime.tick(&[], SURFACE, &mut painter);

            let faults = effect_panic_records(&trace.subscriber().records());
            assert_eq!(
                faults.len(),
                1,
                "exactly ONE `signal::effect_panic` record after the panicking \
                 delivery (got {}): the boundary reports the fault once, at the \
                 flush that delivered it.",
                faults.len()
            );
            assert_effect_panic_shape(&faults[0], "user code bug — synthetic", event_id);
            assert_eq!(
                delivered.get(),
                1,
                "the healthy subscriber registered BEFORE the bomb is delivered \
                 on the same flush (registration order); the abort only skips \
                 what comes after the panic."
            );

            // ── click 2: a healthy delivery after the fault ──
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = 5.0;
                let __w606_input_1 = 5.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let result2 = runtime.dispatch_event(&{
                let __w606_input_0 = 5.0;
                let __w606_input_1 = 5.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            assert_eq!(
                result2,
                EventResult::Handled,
                "second click must still route"
            );
            runtime.tick(&[], SURFACE, &mut painter);
            assert_eq!(
                delivered.get(),
                2,
                "the next click after a caught subscriber panic is delivered — \
                 the runtime is not poisoned (dispatcher effect still subscribed, \
                 inbox intact)."
            );
            assert_eq!(
                effect_panic_records(&trace.subscriber().records()).len(),
                1,
                "a healthy flush emits no further `signal::effect_panic`"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 2 (companion): the framework's dispatch path successfully
// invokes a NON-panicking on_click handler.
//
// This sub-test runs unconditionally (NOT `#[ignore]`d) as a structural
// smoke that the test's MouseDown→MouseUp synthesis correctly routes
// to the button's on_click slot. Without this companion, the
// `#[ignore]`d panic-recovery test could mask a "MouseUp never reaches
// on_click" regression — the test would pass-by-accident because the
// panic would not fire.
// ───────────────────────────────────────────────────────────────────

#[test]
fn non_panicking_on_click_fires_through_dispatch() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fired = std::rc::Rc::new(std::cell::Cell::new(false));
            let fired_clone = fired.clone();

            let btn = button("ok");
            let _sub_btn_clicked = btn.clicked().subscribe(move |_| fired_clone.set(true));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(11).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(btn));
            runtime.set_root(root_id);

            runtime.layout(openapp_geo::Size {
                width: 100.0,
                height: 40.0,
            });

            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(5.0, 5.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            let result = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(5.0, 5.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );

            assert_eq!(result, EventResult::Handled);
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert!(
                fired.get(),
                "non-panicking on_click should have fired through the \
                 dispatch path. If this assertion fails, the test \
                 synthesis is broken (the load-bearing companion check \
                 for the `#[ignore]`d panic-recovery test)."
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 3: Container's `clicked()` is delivered through the SAME
// boundary as Button's — there is no per-widget wrap any more, so this
// arm pins that a Container-fired event reaches the recovery boundary at
// all (an armed Container must claim MouseUp for the event to fire).
// ───────────────────────────────────────────────────────────────────

#[test]
fn panicking_container_on_click_does_not_hard_crash_framework() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let trace = TestSubscriber::install();

            let c = container();
            let clicked = c.clicked();
            let event_id = clicked.id().as_u64();

            let delivered = Signal::new(0u32);
            let _healthy = {
                let delivered = delivered.clone();
                clicked.subscribe(move |_| delivered.set(delivered.get() + 1))
            };
            let armed = Rc::new(Cell::new(true));
            let _bomb = {
                let armed = Rc::clone(&armed);
                clicked.subscribe(move |_| {
                    if armed.replace(false) {
                        panic!("container user-code bug — synthetic");
                    }
                })
            };

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(13).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(c));
            runtime.set_root(root_id);
            let mut painter = MockPainter::new();
            runtime.tick(&[], SURFACE, &mut painter);

            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = 5.0;
                let __w606_input_1 = 5.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let result = runtime.dispatch_event(&{
                let __w606_input_0 = 5.0;
                let __w606_input_1 = 5.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            assert_eq!(
                result,
                EventResult::Handled,
                "an armed (`clicked()` minted) Container claims MouseUp; a \
                 routing miss would make the panic arm pass by accident."
            );
            runtime.tick(&[], SURFACE, &mut painter);

            let faults = effect_panic_records(&trace.subscriber().records());
            assert_eq!(
                faults.len(),
                1,
                "exactly ONE `signal::effect_panic` record after the panicking \
                 Container delivery (got {}).",
                faults.len()
            );
            assert_effect_panic_shape(&faults[0], "container user-code bug — synthetic", event_id);
            assert_eq!(
                delivered.get(),
                1,
                "healthy subscriber delivered on the same flush"
            );

            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = 5.0;
                let __w606_input_1 = 5.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let result2 = runtime.dispatch_event(&{
                let __w606_input_0 = 5.0;
                let __w606_input_1 = 5.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            assert_eq!(
                result2,
                EventResult::Handled,
                "second click must still route"
            );
            runtime.tick(&[], SURFACE, &mut painter);
            assert_eq!(
                delivered.get(),
                2,
                "the next Container click after a caught subscriber panic is delivered"
            );
            assert_eq!(
                effect_panic_records(&trace.subscriber().records()).len(),
                1,
                "a healthy flush emits no further `signal::effect_panic`"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 4 (companion): Container's non-panicking on_click fires
// through dispatch. Without this, the Container panic-recovery test
// could pass-by-accident if MouseUp never reaches Container::handle.
// ───────────────────────────────────────────────────────────────────

#[test]
fn non_panicking_container_on_click_fires_through_dispatch() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fired = std::rc::Rc::new(std::cell::Cell::new(false));
            let fired_clone = fired.clone();

            let c = container();
            let _sub_c_clicked = c.clicked().subscribe(move |_| fired_clone.set(true));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(17).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(c));
            runtime.set_root(root_id);

            runtime.layout(openapp_geo::Size {
                width: 100.0,
                height: 40.0,
            });

            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(5.0, 5.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            let result = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(5.0, 5.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );

            assert_eq!(result, EventResult::Handled);
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert!(
                fired.get(),
                "non-panicking container on_click should have fired through the \
                 dispatch path. Companion check for the panic-recovery test."
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Compile-only structural check: `AssertUnwindSafe` + `catch_unwind`
// are reachable through `std::panic` — the production-side wrap will
// rely on these. This is a defensive witness that future Rust std
// reorganization doesn't break the deferral closure's expected fix
// shape.
// ───────────────────────────────────────────────────────────────────

#[test]
fn std_panic_catch_unwind_surface_is_reachable() {
    // The production-side wrap shape (target for the deferred fix):
    //   let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
    //       || (self.on_click)(&ClickEvent::default())
    //   ));
    // We witness the call-site shape here so a future maker rewriting
    // `std::panic::catch_unwind` does not break the deferral closure
    // contract.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| 42));
    assert_eq!(result.unwrap(), 42);

    let panicking = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        panic!("synthetic");
    }));
    assert!(
        panicking.is_err(),
        "std::panic::catch_unwind must capture the panic value"
    );
}

// Static use to satisfy unused-import lint when other symbols change.
#[allow(dead_code)]
fn _arena_witness() {
    let _: fn() -> WidgetArena = WidgetArena::new;
}
