//! P4.14 PLAN §8.5 test #29 — NumberField scroll-wheel increment by step.
//!
//! Per `docs/build/phase4/p4-14-numberfield-segmented-chip.md`
//! § Sub-deliverable F:
//!
//! > NumberField scroll-wheel increment by step; `Signal<f32>`,
//! > step=0.25, scroll up 4× → +1.0, at max scroll up no-ops.
//!
//! The widget exposes `apply_scroll_tick(dy: f32)` for direct
//! test-harness drive (the production path routes through
//! `Widget::handle`'s `UiEvent::Scroll` arm).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;
use openapp_widgets_testkit::NumberFieldProbe as _;

use openapp_signals::Signal;
use openapp_widgets::{number_field, NumberField};

use common::on_main;

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-scroll-up-4x-step-0p25
#[test]
fn scroll_up_four_times_increments_by_one() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(0.0));
        let field: NumberField<f32> = number_field(value.clone()).min(0.0).max(10.0).step(0.25);
        for _ in 0..4 {
            field.probe_scroll_tick(1.0);
        }
        let got = value.peek().unwrap();
        assert!(
            (got - 1.0).abs() < 1e-5,
            "after 4× scroll-up of step 0.25 expected ~1.0, got {}",
            got
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-scroll-at-max-noops
#[test]
fn scroll_up_at_max_is_noop() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(10.0));
        let field: NumberField<f32> = number_field(value.clone()).min(0.0).max(10.0).step(0.25);
        // Already at max — additional scroll-up must not change value
        // (clamp_to keeps it at max; if no change, on_change does not
        // fire, but `value` remains at max).
        for _ in 0..10 {
            field.probe_scroll_tick(1.0);
        }
        let got = value.peek().unwrap();
        assert!(
            (got - 10.0).abs() < 1e-5,
            "scroll-up at max must no-op; got {} (expected 10.0)",
            got
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-scroll-on-change-fires
#[test]
fn scroll_writes_bound_value_signal() {
    on_main(|| {
        // Owner ruling #1: the bound Signal IS the change channel — every
        // scroll tick writes the post-step value straight into it.
        let value: Signal<Option<f32>> = Signal::new(Some(0.0));
        let (observed, _watch) = openapp_widgets_testkit::watch_changes(&value);
        let field: NumberField<f32> = number_field(value.clone()).min(0.0).max(10.0).step(0.25);
        field.probe_scroll_tick(1.0);
        openapp_signals::SignalRuntime::flush();
        assert!((value.peek().unwrap() - 0.25).abs() < 1e-5);
        assert_eq!(observed.borrow().len(), 1, "one tick, one Signal write");
        field.probe_scroll_tick(1.0);
        openapp_signals::SignalRuntime::flush();
        assert!((value.peek().unwrap() - 0.5).abs() < 1e-5);
        assert_eq!(observed.borrow().len(), 2, "two ticks, two Signal writes");
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-disabled-blocks-scroll
#[test]
fn disabled_field_blocks_scroll() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(2.5));
        let field: NumberField<f32> = number_field(value.clone())
            .min(0.0)
            .max(10.0)
            .step(0.25)
            .disabled(true);
        field.probe_scroll_tick(1.0);
        assert!(
            (value.peek().unwrap() - 2.5).abs() < 1e-5,
            "disabled field must ignore scroll; got {}",
            value.peek().unwrap()
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-scroll-to-step-false-blocks
#[test]
fn scroll_to_step_false_blocks_scroll() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(2.5));
        let field: NumberField<f32> = number_field(value.clone())
            .min(0.0)
            .max(10.0)
            .step(0.25)
            .scroll_to_step(false);
        field.probe_scroll_tick(1.0);
        assert!(
            (value.peek().unwrap() - 2.5).abs() < 1e-5,
            "scroll_to_step(false) must ignore scroll; got {}",
            value.peek().unwrap()
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-stepper-up-button
#[test]
fn stepper_up_increments() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(0));
        let field: NumberField<i32> = number_field(value.clone()).min(0).max(100).step(5);
        field.probe_step_up();
        assert_eq!(value.peek().unwrap(), 5);
        field.probe_step_up();
        assert_eq!(value.peek().unwrap(), 10);
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-stepper-clamp-at-max
#[test]
fn stepper_up_clamps_at_max() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(98));
        let field: NumberField<i32> = number_field(value.clone()).min(0).max(100).step(5);
        field.probe_step_up();
        // 98 + 5 = 103 → clamps to 100.
        assert_eq!(value.peek().unwrap(), 100);
        // Further stepper-up at max is a no-op.
        field.probe_step_up();
        assert_eq!(value.peek().unwrap(), 100);
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-number-field-value-signal-round-trips-construction-arg
// P4.14-fix1 AP#11 wiring witness — exercises `NumberField::value_signal`
// per audit-ap11 doctrine. The accessor returns a clone of the
// construction-time-bound Signal; writes via the clone observe through
// the original, and the widget itself reflects post-commit values
// through the same Signal.
#[test]
fn value_signal_round_trips_construction_arg() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(7));
        let field: NumberField<i32> = number_field(value.clone()).min(0).max(100).step(1);
        // The widget's bound Signal is the SAME Signal we constructed
        // it with (Signal is Clone + ref-counted). Reading via
        // value_signal returns a handle that observes the original.
        let bound = field.value_signal();
        assert_eq!(bound.peek(), Some(7));
        // Driving the widget's commit path (step_up) updates `value`
        // AND observes through the value_signal accessor.
        field.probe_step_up();
        assert_eq!(bound.peek(), Some(8));
        assert_eq!(value.peek().unwrap(), 8);
    });
}
