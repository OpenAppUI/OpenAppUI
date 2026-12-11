//! **INBOUND numeric-adjust END-TO-END for the SLIDER FAMILY** — the
//! per-widget leg of the P0 "action-freeze" ship-gate.
//!
//! The action-surface fix made every adjustable numeric node DECLARE
//! `Increment`/`Decrement`/`SetValue` (`declare_inbound_actions` fires for a
//! `role_is_adjustable` + numeric node), so the macOS adapter exposes the
//! VoiceOver / Voice Control "adjust" gesture on `Slider`, `Dial`, and
//! `RangeSlider` — all three publish `AxRole::Slider` with an `AxNumeric`
//! range. But the abstract `DECLARED == HANDLED` invariant only proves the
//! runtime has a *dispatch arm* for each action; it does NOT prove each
//! production widget *implements the hook*. A widget that declares the action
//! but leaves `Widget::set_accessibility_value_action` at its default no-op is
//! the exact silently-inert gesture the campaign kills — and before this fix
//! `Slider`/`Dial`/`RangeSlider` did precisely that (only `NumberField`
//! overrode the hook).
//!
//! This file drives the full chain a real AT-adjust gesture takes, per widget:
//!
//! ```text
//!   AT enqueues Action::Increment/Decrement/SetValue → the published node id
//!     → router.at_thread_send            (AT-thread → main-thread channel)
//!     → Runtime::tick step-1a drain      (inbound dispatch)
//!     → Arena::set_accessibility_value_action funnel
//!     → <Widget>::set_accessibility_value_action
//!     → the bound value Signal changes (clamped/quantized)
//!     → next publish re-emits the updated AxNumeric
//! ```
//!
//! Band-aid-immune: assertions read the REAL bound `Signal` (`peek()`) and the
//! REAL republished `accesskit::Node::numeric_value()` getter — never a source
//! string, never the outbound producer in isolation. The declaration half is
//! pinned via `Node::supports_action(Increment)` on the published node (so a
//! real AT would in fact send it).
//!
//! AP#18 load-bearing reverts (each REDs this file):
//!   * remove `Slider::set_accessibility_value_action` → the declared adjust
//!     actions fall through to the default no-op, the value never moves → RED.
//!   * same for `Dial::set_accessibility_value_action` /
//!     `RangeSlider::set_accessibility_value_action`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::sync::Arc;
use std::time::Duration;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::WidgetApp;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::{dial, number_field, range_slider, Slider};

use common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 120.0,
};

/// No-op outbound backend — the inbound action path is what we exercise.
struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

/// Install an AT-thread router + no-op adapter handle on MAIN; return the
/// router clone the test drives with `at_thread_send`.
fn install_at(h: &mut HeadlessHarness<WidgetApp>) -> Arc<ActionRequestRouter> {
    let router = Arc::new(register_action_handler(|_req| {}));
    let router_for_test = Arc::clone(&router);
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
    router_for_test
}

/// A fresh full-tree publish (reflects the CURRENT widget state).
fn full_tree(h: &HeadlessHarness<WidgetApp>) -> accesskit::TreeUpdate {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree()
        .into_accesskit()
}

/// The (first) node of `role` in `update`: its id, published `numeric_value`,
/// and whether it declares `Increment` (so a real AT would send the adjust
/// gesture at all).
fn numeric_node(
    update: &accesskit::TreeUpdate,
    role: accesskit::Role,
) -> (accesskit::NodeId, Option<f64>, bool) {
    let (id, node) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == role)
        .unwrap_or_else(|| panic!("no {role:?} node published"));
    (
        *id,
        node.numeric_value(),
        node.supports_action(accesskit::Action::Increment),
    )
}

fn send(router: &ActionRequestRouter, action: accesskit::Action, target: accesskit::NodeId) {
    router.at_thread_send(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    });
}

fn send_set_value(
    router: &ActionRequestRouter,
    target: accesskit::NodeId,
    data: accesskit::ActionData,
) {
    router.at_thread_send(accesskit::ActionRequest {
        action: accesskit::Action::SetValue,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: Some(data),
    });
}

// ── Rooted single-value slider-family builders (min 0, max 10, step 1). ──

fn rooted_slider(start: f32) -> (HeadlessHarness<WidgetApp>, Signal<f32>) {
    let value: Signal<f32> = Signal::new(start);
    let root = {
        let value = value.clone();
        move || WidgetApp::root(Slider::new(value.clone()).range(0.0, 10.0).step(1.0))
    };
    let mut h = {
        let __w606_mount_app = WidgetApp::new(root);
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let _ = h.advance(Duration::from_millis(16));
    (h, value)
}

fn rooted_dial(start: f32) -> (HeadlessHarness<WidgetApp>, Signal<f32>) {
    let value: Signal<f32> = Signal::new(start);
    let root = {
        let value = value.clone();
        move || WidgetApp::root(dial(value.clone()).range(0.0, 10.0).step(1.0))
    };
    let mut h = {
        let __w606_mount_app = WidgetApp::new(root);
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let _ = h.advance(Duration::from_millis(16));
    (h, value)
}

/// RangeSlider(low, high) over [0, 100], step 5, min_distance 10.
fn rooted_range(low: f32, high: f32) -> (HeadlessHarness<WidgetApp>, Signal<(f32, f32)>) {
    let value: Signal<(f32, f32)> = Signal::new((low, high));
    let root = {
        let value = value.clone();
        move || {
            WidgetApp::root(
                range_slider(value.clone())
                    .range(0.0, 100.0)
                    .step(5.0)
                    .min_distance(10.0),
            )
        }
    };
    let mut h = {
        let __w606_mount_app = WidgetApp::new(root);
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let _ = h.advance(Duration::from_millis(16));
    (h, value)
}

// ════════════════════════════════════════════════════════════════════════
// SLIDER — inbound Increment on Slider(5, [0,10], step 1) → Signal 6,
// republished numeric_value 6; SetValue clamps into [min, max].
// ════════════════════════════════════════════════════════════════════════
#[test]
fn slider_inbound_increment_steps_signal_and_republishes() {
    on_main(|| {
        let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_slider(5.0));
        let router = install_at(&mut h);

        let (id, before, declares) = numeric_node(&full_tree(&h), accesskit::Role::Slider);
        assert_eq!(before, Some(5.0), "seed: Slider publishes numeric_value 5");
        assert!(
            declares,
            "the published Slider node must DECLARE Increment (else a real AT \
             never sends the adjust gesture)"
        );
        assert_eq!(value.peek(), 5.0);

        send(&router, accesskit::Action::Increment, id);
        let _ = h.advance(Duration::from_millis(16));

        assert_eq!(
            value.peek(),
            6.0,
            "inbound Increment must step the bound Slider Signal 5 -> 6 \
             (step 1) — NOT a silently-inert gesture"
        );
        let (_id, after, _) = numeric_node(&full_tree(&h), accesskit::Role::Slider);
        assert_eq!(
            after,
            Some(6.0),
            "the republished Slider node must carry numeric_value 6 after Increment"
        );
    });
}

#[test]
fn slider_inbound_setvalue_clamps_into_range() {
    on_main(|| {
        let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_slider(5.0));
        let router = install_at(&mut h);
        let (id, _, _) = numeric_node(&full_tree(&h), accesskit::Role::Slider);

        // In-range set.
        send_set_value(&router, id, accesskit::ActionData::NumericValue(3.0));
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(value.peek(), 3.0, "SetValue(3) sets the Slider to 3");

        // Over-range set clamps to max (10), never escapes the range.
        send_set_value(&router, id, accesskit::ActionData::NumericValue(99.0));
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            value.peek(),
            10.0,
            "SetValue(99) clamps the Slider to max 10"
        );
        assert_eq!(
            numeric_node(&full_tree(&h), accesskit::Role::Slider).1,
            Some(10.0)
        );
    });
}

#[test]
fn slider_inbound_decrement_steps_down() {
    on_main(|| {
        let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_slider(5.0));
        let router = install_at(&mut h);
        let (id, _, _) = numeric_node(&full_tree(&h), accesskit::Role::Slider);

        send(&router, accesskit::Action::Decrement, id);
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            value.peek(),
            4.0,
            "inbound Decrement must step the Slider down by one step (5 -> 4)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// DIAL — inbound Increment on Dial(5, [0,10], step 1) → Signal 6.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn dial_inbound_increment_steps_signal_and_republishes() {
    on_main(|| {
        let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_dial(5.0));
        let router = install_at(&mut h);

        let (id, before, declares) = numeric_node(&full_tree(&h), accesskit::Role::Slider);
        assert_eq!(before, Some(5.0), "seed: Dial publishes numeric_value 5");
        assert!(declares, "the published Dial node must DECLARE Increment");

        send(&router, accesskit::Action::Increment, id);
        let _ = h.advance(Duration::from_millis(16));

        assert_eq!(
            value.peek(),
            6.0,
            "inbound Increment must step the bound Dial Signal 5 -> 6 (step 1)"
        );
        assert_eq!(
            numeric_node(&full_tree(&h), accesskit::Role::Slider).1,
            Some(6.0),
            "the republished Dial node must carry numeric_value 6"
        );
    });
}

#[test]
fn dial_inbound_setvalue_clamps_into_range() {
    on_main(|| {
        let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_dial(5.0));
        let router = install_at(&mut h);
        let (id, _, _) = numeric_node(&full_tree(&h), accesskit::Role::Slider);

        send_set_value(&router, id, accesskit::ActionData::NumericValue(-4.0));
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(value.peek(), 0.0, "SetValue(-4) clamps the Dial to min 0");
    });
}

// ════════════════════════════════════════════════════════════════════════
// RANGE SLIDER — the single-thumb model: inbound adjust drives the LOW thumb
// coherently with the published low-bound AxNumeric, preserving lo <= hi.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn range_slider_inbound_increment_steps_low_thumb_and_preserves_high() {
    on_main(|| {
        let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_range(20.0, 80.0));
        let router = install_at(&mut h);

        let (id, before, declares) = numeric_node(&full_tree(&h), accesskit::Role::Slider);
        assert_eq!(
            before,
            Some(20.0),
            "seed: RangeSlider publishes the LOW bound (20) as numeric_value"
        );
        assert!(
            declares,
            "the published RangeSlider node must DECLARE Increment"
        );

        send(&router, accesskit::Action::Increment, id);
        let _ = h.advance(Duration::from_millis(16));

        assert_eq!(
            value.peek(),
            (25.0, 80.0),
            "inbound Increment must step the LOW thumb 20 -> 25 (step 5) and \
             preserve the HIGH thumb byte-for-byte"
        );
        assert_eq!(
            numeric_node(&full_tree(&h), accesskit::Role::Slider).1,
            Some(25.0),
            "the republished RangeSlider node carries the new LOW bound 25"
        );
    });
}

#[test]
fn range_slider_inbound_setvalue_cross_clamps_preserving_low_le_high() {
    on_main(|| {
        let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_range(20.0, 80.0));
        let router = install_at(&mut h);
        let (id, _, _) = numeric_node(&full_tree(&h), accesskit::Role::Slider);

        // An in-range set of the low thumb.
        send_set_value(&router, id, accesskit::ActionData::NumericValue(35.0));
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            value.peek(),
            (35.0, 80.0),
            "SetValue(35) sets the LOW thumb, high preserved"
        );

        // An over-range set: 99 quantizes to 100, but the low thumb cross-clamps
        // at hi - min_distance = 80 - 10 = 70, so lo <= hi is preserved.
        send_set_value(&router, id, accesskit::ActionData::NumericValue(99.0));
        let _ = h.advance(Duration::from_millis(16));
        let (lo, hi) = value.peek();
        assert!(
            lo <= hi,
            "the low <= high invariant must hold after an out-of-range SetValue; \
             got ({lo}, {hi})"
        );
        assert_eq!(
            (lo, hi),
            (70.0, 80.0),
            "SetValue(99) cross-clamps the LOW thumb at hi - min_distance (70)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// THE PER-WIDGET DECLARED == HANDLED LEG — for EVERY production widget whose
// published node declares Increment, an inbound Increment observably mutates
// the widget's value Signal (the leg the abstract invariant cannot reach).
// A widget that declared the action but left the hook a no-op would appear
// here as an unmoved Signal.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn every_declaring_numeric_widget_handles_inbound_increment() {
    on_main(|| {
        // (label, published role, seed, dispatch+read closure returning the
        // post-Increment value as f64). Each widget: assert the node DECLARES
        // Increment (real AT would send it) AND the Signal moved.
        //
        // Slider.
        {
            let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_slider(2.0));
            let router = install_at(&mut h);
            let (id, _, declares) = numeric_node(&full_tree(&h), accesskit::Role::Slider);
            assert!(declares, "Slider must declare Increment");
            send(&router, accesskit::Action::Increment, id);
            let _ = h.advance(Duration::from_millis(16));
            assert_eq!(
                value.peek(),
                3.0,
                "Slider: inbound Increment must mutate the Signal 2 -> 3"
            );
        }
        // Dial.
        {
            let (mut h, value) = openapp_widget::build_arena::paint_build(|| rooted_dial(2.0));
            let router = install_at(&mut h);
            let (id, _, declares) = numeric_node(&full_tree(&h), accesskit::Role::Slider);
            assert!(declares, "Dial must declare Increment");
            send(&router, accesskit::Action::Increment, id);
            let _ = h.advance(Duration::from_millis(16));
            assert_eq!(
                value.peek(),
                3.0,
                "Dial: inbound Increment must mutate the Signal 2 -> 3"
            );
        }
        // RangeSlider (LOW thumb, step 5).
        {
            let (mut h, value) =
                openapp_widget::build_arena::paint_build(|| rooted_range(20.0, 80.0));
            let router = install_at(&mut h);
            let (id, _, declares) = numeric_node(&full_tree(&h), accesskit::Role::Slider);
            assert!(declares, "RangeSlider must declare Increment");
            send(&router, accesskit::Action::Increment, id);
            let _ = h.advance(Duration::from_millis(16));
            assert_eq!(
                value.peek().0,
                25.0,
                "RangeSlider: inbound Increment must mutate the LOW bound 20 -> 25"
            );
        }
        // NumberField (SpinButton role) — the reference implementation; swept
        // here so the leg covers the whole declaring-numeric family.
        {
            let val: Signal<Option<f64>> = Signal::new(Some(2.0));
            let root = {
                let val = val.clone();
                move || WidgetApp::root(number_field(val.clone()).min(0.0).max(10.0).step(1.0))
            };
            let (mut h, value) = openapp_widget::build_arena::paint_build(|| {
                let mut h = {
                    let __w606_mount_app = WidgetApp::new(root);
                    let __w606_mount_size = WIN;
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                let _ = h.advance(Duration::from_millis(16));
                (h, val)
            });
            let router = install_at(&mut h);
            let (id, _, declares) = numeric_node(&full_tree(&h), accesskit::Role::SpinButton);
            assert!(declares, "NumberField must declare Increment");
            send(&router, accesskit::Action::Increment, id);
            let _ = h.advance(Duration::from_millis(16));
            assert_eq!(
                value.peek(),
                Some(3.0),
                "NumberField: inbound Increment must mutate the Signal 2 -> 3"
            );
        }
    });
}
