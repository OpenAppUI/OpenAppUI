//! **P4.26e Sub-deliverable F — V-23 user-binary "data is real":
//! panic-safety binary → DevTools captures `signal::effect_panic`
//! event with field-precise panic_msg.**
//!
//! Card spec: `docs/build/phase4/p4-26e-v23-user-binary-data-real-smoke.md`
//! § Sub-deliverable F.
//!
//! # Card spec correction (per dispatch context)
//!
//! The card-spec § Sub-F names an `examples/panic-safety` binary that
//! does NOT exist in v0.1 (no such workspace member). The "panic-
//! safety" concept refers to the framework's effect-panic recovery
//! boundary — since the 2026-09 callback sweep a click is an
//! `Event<ClickEvent>` fire whose subscriber runs at the flush, and
//! `Runtime::flush_for_guarded` (crates/openapp-widget/src/runtime.rs)
//! catches that unwind and emits `signal::effect_panic` (`panic_msg` +
//! `origin` / `computation_id` / `event_id`). The existing
//! `tests/v23_panic_safety_user_binaries.rs` exercises the
//! startup-to-first-frame path for the 4 production binaries
//! (todo / counter / multi-window-counter / text-playground).
//!
//! This card lands the click-handler-panic axis: a counter-shaped
//! WidgetApp whose Increment button's `clicked()` subscriber panics;
//! click; tick (the frame whose step 4 delivers it); assert DevTools
//! captures `signal::effect_panic` with field-precise `panic_msg`
//! matching the panicked string.
//!
//! Per the card-spec § F note "Mounts a counter variant where the
//! Increment handler panics", the test constructs a counter-shaped
//! WidgetApp inline (NOT through `counter::build_app` — the
//! production counter's subscriber doesn't panic). This is the
//! load-bearing exception: the V-23 BINDING for the framework
//! recovery contract requires a panicking handler, which the
//! production binary deliberately does not have. The test exercises
//! the SAME `button("...")` + `clicked().subscribe(..)` idiom the
//! production caller uses; the difference is the closure body. This
//! satisfies the AP#11 surface contract while enabling the panic-axis
//! assertion.
//!
//! # GREEN at HEAD
//!
//! `signal::effect_panic` is emitted from the widget runtime whenever a
//! flush it drives unwinds. No DevTools WINDOW open is required.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use openapp::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton};
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind};

const WINDOW_SIZE: Size = Size {
    width: 320.0,
    height: 200.0,
};

const INCREMENT_BUTTON_CENTER: openapp::Point = openapp::Point::new(60.0, 36.0);

/// V-23 BINDING factory for the panic-safety axis: a counter-shaped
/// WidgetApp whose Increment button's `on_click` panics with a
/// deterministic message.
///
/// The shape is byte-for-byte the production counter body
/// (`text(derived(...))` + `button("Increment").on_click(...)`) EXCEPT
/// the closure body is `panic!(PANIC_MSG)` instead of
/// `count.update(|c| *c += 1)`. This pins the framework's catch_unwind
/// wrap at `crates/openapp-widgets/src/button.rs:811-835` against a
/// real panic emerging from a production-shaped click closure.
fn build_panicking_counter() -> WidgetApp {
    let count = Signal::new(0_i32);
    let body = move || {
        // The body runs on every mount, so it clones the handle the label closure
        // takes; moving the captured signal itself would make the body FnOnce.
        let count = count.clone();
        let count_text = text(derived(move || format!("Count: {}", count.get())));
        // Owner ruling #1: the click is an Event; subscribe in the app's
        // scope (the body runs inside it) and persist for its lifetime.
        let panicking_button = button("Increment");
        panicking_button.clicked().listen(|_| {
            panic!("{PANIC_MSG}");
        });
        WidgetApp::root(column().child(count_text).child(panicking_button))
    };
    WidgetApp::new(body)
}

/// Deterministic panic message — asserted field-precisely below.
const PANIC_MSG: &str =
    "P4.26e Sub-F panic-safety witness — on_click handler intentionally panicked";

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26E_PANIC_SAFETY_DEVTOOLS_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L0; kind=v23-smoke; mechanism=counter-shaped WidgetApp with a panicking clicked() subscriber + install_devtools + synthetic Increment click + one harness tick drives the widget runtime's effect-panic recovery boundary (Runtime::flush_for_guarded) to emit signal::effect_panic with panic_msg + origin/event_id fields captured by the DevTools subscriber
#[test]
fn panicking_increment_click_captures_signal_effect_panic_with_panic_msg_field() {
    if std::env::var("OPENAPP_P4_26E_PANIC_SAFETY_DEVTOOLS_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26E_PANIC_SAFETY_DEVTOOLS_REVERT=1 — \
             panic-safety devtools revert active"
        );
    }
    on_main(|| {
        let app = build_panicking_counter();
        let mut harness = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // AP#11 production caller (via umbrella).
        let _ = openapp::install_devtools_with(openapp::DevToolsConfig::default());
        let installed = TestSubscriber::install();
        let _ = installed.subscriber().records();

        // V-23 input — real Increment click. The closure panics inside
        // the framework's catch_unwind wrap; the panic does NOT
        // propagate to the test caller (proves the catch_unwind
        // contract).
        let mods = Modifiers::default();
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: INCREMENT_BUTTON_CENTER,
                button: MouseButton::Left,
                modifiers: mods,
                click_count: 1,
            }
            .build(),
        );
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: INCREMENT_BUTTON_CENTER,
                button: MouseButton::Left,
                modifiers: mods,
            }
            .build(),
        );
        // The frame delivers the subscriber (step 4 = the runtime's guarded
        // flush); returning from `tick` is the "not hard-crashed" half.
        let _ = harness.tick();
        let records = installed.subscriber().records();

        let panic_events: Vec<_> = records
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "signal::effect_panic")
            .collect();
        assert_eq!(
            panic_events.len(),
            1,
            "[P4.26e Sub-F] exactly ONE signal::effect_panic event \
             captured after 1 panicking click + 1 tick; got {}. Production \
             emit site: Runtime::flush_for_guarded (crates/openapp-widget/src/runtime.rs) \
             event!(\"signal::effect_panic\", panic_msg=..., origin=..., \
             computation_id=..., event_id=...).",
            panic_events.len()
        );

        let event = panic_events[0];

        let origin = event
            .fields
            .iter()
            .find_map(|(k, v)| {
                if k == "origin" {
                    if let OwnedFieldValue::Str(s) = v {
                        return Some(s.clone());
                    }
                }
                None
            })
            .expect("signal::effect_panic MUST carry origin field");
        assert_eq!(
            origin, "event",
            "[P4.26e Sub-F] origin field MUST equal \"event\" — the fault \
             came out of an `Event` subscriber (the button's `clicked()`); \
             got {origin}"
        );

        let panic_msg = event
            .fields
            .iter()
            .find_map(|(k, v)| {
                if k == "panic_msg" {
                    if let OwnedFieldValue::Str(s) = v {
                        return Some(s.clone());
                    }
                }
                None
            })
            .expect("signal::effect_panic MUST carry panic_msg field");
        assert_eq!(
            panic_msg, PANIC_MSG,
            "[P4.26e Sub-F] panic_msg MUST round-trip the panicked \
             String byte-for-byte (the boundary downcasts the panic payload \
             to String then &'static str then \"<non-string panic>\"; our \
             closure panics with a format-string so the payload is String); \
             got panic_msg={panic_msg:?}, expected={PANIC_MSG:?}"
        );
    });
}
