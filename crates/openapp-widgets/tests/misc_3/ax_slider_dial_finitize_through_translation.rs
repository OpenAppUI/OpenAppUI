//! **a11y-airtight (widget-role-state) — Slider/Dial numeric FINITIZE.**
//!
//! `Slider`/`Dial` publish their bound value's `f32` into `AxNumeric.value` as
//! `f64`. `range()` finitizes the BOUNDS, but the caller-owned value SIGNAL is
//! never finitized — a programmatic `value.set(NaN/±Inf)` (or a NaN seed) would
//! forward a non-finite `as f64` straight into
//! `accesskit::Node::set_numeric_value` (and render "NaN"/"inf" in the spoken
//! readout). This witness rounds the producer node through the REAL translator
//! (`openapp_a11y::ax_node_to_accesskit`) and asserts the resulting
//! `accesskit::Node::numeric_value()` is FINITE and clamped into `[min, max]`.
//!
//! AP#18: reverting the `is_finite`-guarded clamp in
//! `Slider::accessibility` / `Dial::accessibility` back to a bare
//! `self.value.peek()` re-introduces the non-finite `numeric_value()` and the
//! "NaN" readout → this re-REDs.

#![forbid(unsafe_code)]

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::{dial, Dial, Slider};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Translate a widget's production `accessibility()` node through the
/// production translator and return the resulting real `accesskit::Node`.
fn round_trip<W: Widget>(w: &W) -> accesskit::Node {
    let node = w
        .accessibility()
        .expect("widget published an AccessibilityNode (producer must return Some)");
    ax_node_to_accesskit(&node)
}

/// A non-finite `numeric_value()` (NaN / ±Inf) must never survive translation;
/// the readout string must not spell a non-finite either.
fn assert_finite_clamped(ak: &accesskit::Node, lo: f64, hi: f64, label: &str) {
    let nv = ak
        .numeric_value()
        .unwrap_or_else(|| panic!("{label}: numeric_value must be published"));
    assert!(
        nv.is_finite(),
        "{label}: a non-finite value leaked into accesskit numeric_value \
         ({nv}) — the Slider/Dial finitize guard was reverted (AP#18)."
    );
    assert!(
        (lo..=hi).contains(&nv),
        "{label}: the finitized value must be clamped into [{lo}, {hi}]; got {nv}."
    );
    let readout = ak.value().unwrap_or_default().to_lowercase();
    assert!(
        !readout.contains("nan") && !readout.contains("inf"),
        "{label}: the spoken readout must not announce a non-finite value; got {readout:?}."
    );
}

#[test]
fn slider_nan_value_finitizes_through_translation() {
    on_main(|| {
        // NaN maps to the domain minimum (the Progress RTP-2 precedent).
        let sl: Slider = Slider::new(Signal::new(f32::NAN)).range(0.0, 1.0);
        let ak = round_trip(&sl);
        assert_finite_clamped(&ak, 0.0, 1.0, "slider NaN");
        assert_eq!(
            ak.numeric_value(),
            Some(0.0),
            "slider NaN must finitize to the domain minimum (0.0)"
        );
    });
}

#[test]
fn slider_infinities_finitize_to_bounds_through_translation() {
    on_main(|| {
        let hi: Slider = Slider::new(Signal::new(f32::INFINITY)).range(0.0, 1.0);
        assert_eq!(
            round_trip(&hi).numeric_value(),
            Some(1.0),
            "slider +Inf must clamp to max"
        );
        let lo: Slider = Slider::new(Signal::new(f32::NEG_INFINITY)).range(0.0, 1.0);
        assert_eq!(
            round_trip(&lo).numeric_value(),
            Some(0.0),
            "slider -Inf must clamp to min"
        );
    });
}

#[test]
fn dial_nan_value_finitizes_through_translation() {
    on_main(|| {
        let d: Dial = dial(Signal::new(f32::NAN)).range(0.0, 1.0);
        let ak = round_trip(&d);
        assert_finite_clamped(&ak, 0.0, 1.0, "dial NaN");
        assert_eq!(
            ak.numeric_value(),
            Some(0.0),
            "dial NaN must finitize to the domain minimum (0.0)"
        );
    });
}

#[test]
fn dial_infinities_finitize_to_bounds_through_translation() {
    on_main(|| {
        let hi: Dial = dial(Signal::new(f32::INFINITY)).range(-5.0, 5.0);
        assert_eq!(
            round_trip(&hi).numeric_value(),
            Some(5.0),
            "dial +Inf must clamp to max"
        );
        let lo: Dial = dial(Signal::new(f32::NEG_INFINITY)).range(-5.0, 5.0);
        assert_eq!(
            round_trip(&lo).numeric_value(),
            Some(-5.0),
            "dial -Inf must clamp to min"
        );
    });
}
