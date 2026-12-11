//! **Phase 4.9 — P4.9.2 Group E: paint-only subscription-edge witness
//! (p46m-5).**
//!
//! Maps to `docs/build/phase4.9/p4-9-2-controls-goldens-pseudo-matrix-
//! subscription.md` §"Group E". Mirrors the Container exemplar at
//! `seam_d5_l3_container_signal_flip_cascade.rs:110-120` (the P3.6
//! widget-tracking-scope pattern).
//!
//! # The gap this closes (p46m-5)
//!
//! Every 4.6 control ships a *fresh-read* differential — two separate
//! instances reading the new value (e.g.
//! `checkbox_behavior.rs::paint_reflects_bound_checked_signal`,
//! `progress_behavior.rs::progress_signal_write_reaches_next_paint`). That
//! differential passes under BOTH the subscribing `.get()` AND the
//! non-subscribing `.peek()` — because each manual repaint re-reads the
//! freshly-set value either way. It witnesses only the VALUE re-read, NOT
//! the auto-tracking SUBSCRIPTION that `.get()` uniquely registers
//! (ARCH §8.4.1 L2711-2719). A control that read its bound signal via
//! `.peek()` (no subscription) — or never read it in `paint()` at all —
//! would pass the fresh-read test yet NEVER repaint live on a bound-signal
//! write.
//!
//! # What each witness pins (real mechanism — never source presence)
//!
//! For each control with a bound reactive signal, paint it UNDER a P3.6
//! widget-tracking scope (`push_widget_tracking(control_id, PaintOnly)`),
//! so the control's `sig.get()` inside `paint()` calls `record_widget_read`
//! and registers a `(control_id, sig, PaintOnly)` edge. Then clear the
//! pending-widget-dirty queue, `sig.set(new_value)`, and assert
//! `peek_pending_widget_dirty()` contains `(control_id, PaintOnly)` — the
//! write propagated to the widget-dirty queue, the mechanism that triggers
//! a live repaint.
//!
//! # AP#19 kind — mechanism-witness
//!
//! Each test asserts on the observable mechanism output (the enqueued dirty
//! edge), never on source presence.
//!
//! # AP#15 / AP#18 load-bearing proof (the literal mutation that re-REDs it)
//!
//! Swap the control's paint-body `self.<field>.get()` to `self.<field>.peek()`
//! (the non-subscribing read) → no `(control_id, PaintOnly)` edge is
//! registered → the `set()` finds no widget subscriber → the dirty set is
//! empty for this control → the witness fails RED. The bound-field reads:
//! - Checkbox `self.checked.get()` (checkbox.rs:363)
//! - ToggleButton `self.state.get()` (button.rs:878)
//! - Switch `self.value.get()` (switch.rs:350)
//! - Slider `self.value.get()` (slider.rs:507)
//! - RadioGroup `self.selected.get()` (radio.rs:438)
//! - ProgressBar `self.progress.get()` (progress.rs:446)
//!
//! This is the literal mutation INDEX D6 names; it proves the witness
//! tracks the *subscription*, not just a value re-read.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_widgets::{
    checkbox, radio_group, switch, Checkbox, ProgressBar, RadioGroup, Slider, Switch, ToggleButton,
};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 220.0,
        height: 40.0,
    },
};

/// Paint `widget` under a P3.6 widget-tracking scope keyed on `control_id`,
/// clear the pending-widget-dirty queue, then return whether a
/// `(control_id, PaintOnly)` edge is enqueued by the supplied `write`
/// closure (the bound-signal `set`).
///
/// This is the EXACT Container-exemplar sequence
/// (`seam_d5_l3_container_signal_flip_cascade.rs:110-120`):
///   1. `clear_pending_widget_dirty()` — start from a clean queue.
///   2. paint under `push_widget_tracking(control_id, PaintOnly)` — the
///      control's bound `sig.get()` registers the auto-tracking edge.
///   3. `clear_pending_widget_dirty()` — drop any edge the paint itself
///      enqueued so only the post-write edge is observed.
///   4. run `write` (the bound `sig.set(...)`).
///   5. read `peek_pending_widget_dirty()` for the `(control_id, PaintOnly)`
///      edge.
fn edge_enqueued_on_write<W, F>(control_id: WidgetId, widget: &W, write: F) -> bool
where
    W: openapp_widget::Widget,
    F: FnOnce(),
{
    SignalRuntime::clear_pending_widget_dirty();
    {
        let _guard = SignalRuntime::push_widget_tracking(control_id, FieldTag::PaintOnly);
        let _ = paint_into_mock(widget, BOUNDS);
    }
    SignalRuntime::clear_pending_widget_dirty();
    write();
    let witnessed = SignalRuntime::peek_pending_widget_dirty()
        .into_iter()
        .any(|(wid, tag)| wid == control_id && tag == FieldTag::PaintOnly);
    SignalRuntime::clear_pending_widget_dirty();
    witnessed
}

fn cid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).unwrap())
}

// ─────────────────────────────────────────────────────────────────────────
// Checkbox — `self.checked.get()` (checkbox.rs:363) registers the edge.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=P4.9.2-E×Checkbox; kind=mechanism-witness; mechanism=Checkbox::paint reads self.checked.get() (checkbox.rs:363) under a P3.6 widget-tracking scope → registers (id, PaintOnly) edge → checked.set() enqueues (id, PaintOnly) onto pending-widget-dirty. AP#18: get()→peek() drops the edge → RED.
#[test]
fn checkbox_bound_signal_write_enqueues_paint_only_edge() {
    let witnessed = on_main(|| {
        let state = Signal::<bool>::new(false);
        let cb = checkbox("Notify me", state.clone());
        edge_enqueued_on_write(cid(0x9201), &cb, || state.set(true))
    });
    assert!(
        witnessed,
        "P4.9.2 Group E (p46m-5) — painting the Checkbox under a P3.6 \
         widget-tracking scope must register a (control_id, PaintOnly) \
         auto-tracking edge via `self.checked.get()` (checkbox.rs:363), so a \
         subsequent `checked.set(true)` enqueues (control_id, PaintOnly) onto \
         the pending-widget-dirty queue. This is the live-repaint subscription \
         the fresh-read differential CANNOT catch — under `.peek()` no edge is \
         registered, the set() finds no widget subscriber, and the dirty set \
         stays empty (AP#18 get()→peek() mutation re-REDs this)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ToggleButton — `self.state.get()` (button.rs:878) registers the edge.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=P4.9.2-E×ToggleButton; kind=mechanism-witness; mechanism=ToggleButton::paint reads self.state.get() (button.rs:878) under a widget-tracking scope → state.set() enqueues (id, PaintOnly). AP#18: get()→peek() drops the edge → RED.
#[test]
fn toggle_button_bound_signal_write_enqueues_paint_only_edge() {
    let witnessed = on_main(|| {
        let state = Signal::<bool>::new(false);
        let tb = ToggleButton::new("Bold", state.clone());
        edge_enqueued_on_write(cid(0x9202), &tb, || state.set(true))
    });
    assert!(
        witnessed,
        "P4.9.2 Group E (p46m-5) — painting the ToggleButton under a \
         widget-tracking scope must register a (control_id, PaintOnly) edge \
         via `self.state.get()` (button.rs:878), so `state.set(true)` enqueues \
         (control_id, PaintOnly). AP#18 get()→peek() mutation re-REDs this."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Switch — `self.value.get()` (switch.rs:350) registers the edge.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=P4.9.2-E×Switch; kind=mechanism-witness; mechanism=Switch::paint reads self.value.get() (switch.rs:350) under a widget-tracking scope → value.set() enqueues (id, PaintOnly). AP#18: get()→peek() drops the edge → RED.
#[test]
fn switch_bound_signal_write_enqueues_paint_only_edge() {
    let witnessed = on_main(|| {
        let value = Signal::<bool>::new(false);
        let sw = switch(value.clone());
        edge_enqueued_on_write(cid(0x9203), &sw, || value.set(true))
    });
    assert!(
        witnessed,
        "P4.9.2 Group E (p46m-5) — painting the Switch under a widget-tracking \
         scope must register a (control_id, PaintOnly) edge via \
         `self.value.get()` (switch.rs:350), so `value.set(true)` enqueues \
         (control_id, PaintOnly). AP#18 get()→peek() mutation re-REDs this."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Slider — `self.value.get()` (slider.rs:507) registers the edge.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=P4.9.2-E×Slider; kind=mechanism-witness; mechanism=Slider::paint reads self.value.get() (slider.rs:507) under a widget-tracking scope → value.set() enqueues (id, PaintOnly). AP#18: get()→peek() drops the edge → RED.
#[test]
fn slider_bound_signal_write_enqueues_paint_only_edge() {
    let witnessed = on_main(|| {
        let value = Signal::<f32>::new(0.25);
        let sl = Slider::new(value.clone()).range(0.0, 1.0);
        edge_enqueued_on_write(cid(0x9204), &sl, || value.set(0.75))
    });
    assert!(
        witnessed,
        "P4.9.2 Group E (p46m-5) — painting the Slider under a widget-tracking \
         scope must register a (control_id, PaintOnly) edge via \
         `self.value.get()` (slider.rs:507), so `value.set(0.75)` enqueues \
         (control_id, PaintOnly). AP#18 get()→peek() mutation re-REDs this."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// RadioGroup — `self.selected.get()` (radio.rs:438) registers the edge.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=P4.9.2-E×RadioGroup; kind=mechanism-witness; mechanism=RadioGroup::paint reads self.selected.get() (radio.rs:438) under a widget-tracking scope → selected.set() enqueues (id, PaintOnly). AP#18: get()→peek() drops the edge → RED.
#[test]
fn radio_group_bound_signal_write_enqueues_paint_only_edge() {
    let witnessed = on_main(|| {
        let selected = Signal::<u8>::new(1);
        let rg: RadioGroup<u8> = radio_group(selected.clone())
            .option(1, "One")
            .option(2, "Two");
        edge_enqueued_on_write(cid(0x9205), &rg, || selected.set(2))
    });
    assert!(
        witnessed,
        "P4.9.2 Group E (p46m-5) — painting the RadioGroup under a \
         widget-tracking scope must register a (control_id, PaintOnly) edge \
         via `self.selected.get()` (radio.rs:438), so `selected.set(2)` \
         enqueues (control_id, PaintOnly). AP#18 get()→peek() mutation re-REDs \
         this."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ProgressBar — `self.progress.get()` (progress.rs:446) registers the edge.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=P4.9.2-E×ProgressBar; kind=mechanism-witness; mechanism=ProgressBar::paint reads self.progress.get() (progress.rs:446, determinate branch) under a widget-tracking scope → progress.set() enqueues (id, PaintOnly). AP#18: get()→peek() drops the edge → RED.
#[test]
fn progress_bar_bound_signal_write_enqueues_paint_only_edge() {
    let witnessed = on_main(|| {
        let progress = Signal::<f32>::new(0.25);
        let bar = ProgressBar::new(progress.clone());
        edge_enqueued_on_write(cid(0x9206), &bar, || progress.set(0.75))
    });
    assert!(
        witnessed,
        "P4.9.2 Group E (p46m-5) — painting the (determinate) ProgressBar under \
         a widget-tracking scope must register a (control_id, PaintOnly) edge \
         via `self.progress.get()` (progress.rs:446), so `progress.set(0.75)` \
         enqueues (control_id, PaintOnly). AP#18 get()→peek() mutation re-REDs \
         this."
    );
}

// Reference the `Checkbox` / `Switch` / `RadioGroup` type imports so the
// import list stays pinned even though the tests construct via the free fns.
#[allow(dead_code)]
fn _import_pin(_: Option<Checkbox>, _: Option<Switch>) {}
