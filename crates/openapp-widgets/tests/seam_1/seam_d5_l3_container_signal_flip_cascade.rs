//! **P3.5.3 mechanism witness — signal-flip cascade pin (direct `Signal<Paint>` source).**
//!
//! Maps to `docs/build/phase3.5/p3-5-3-container-background-reactive.md`
//! §5 "NEW T2." Cell sub-axis: **D5 × L3 — reactive-surface** + **D7 × L5 — cascade**.
//!
//! Distinct from the (top-level) `seam_p3_5_3_container_background_reactive`
//! flipped diagnostic: that one drives ONE flip per `Signal<Paint>`;
//! this one drives MULTIPLE flips through the same signal across
//! three frames, asserting the auto-tracking edge persists across
//! repaints (i.e. the subscription doesn't drop after the first
//! `.get()`).
//!
//! **Load-bearing per AP#18.** A hypothetical implementation that
//! cached the first `.get()` result in a per-widget `RefCell<Paint>`
//! and only re-read when an explicit `invalidate()` method was called
//! would pass frame-1+frame-2 but FAIL frame-3 (the cache would
//! return the frame-2 value forever). The 3-frame cascade pin
//! exercises the per-paint `.get()` discipline explicitly.

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{
    test_support::mock::{MockPainter, PaintCall},
    Color, Paint,
};
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_widgets::container;

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_into_mock};

fn first_fill_rrect_color(painter: &MockPainter) -> Color {
    for call in &painter.calls {
        if let PaintCall::FillRrect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            return *c;
        }
    }
    panic!(
        "expected at least one FillRrect call with Paint::Solid; \
         got {:?}",
        painter.calls
    )
}

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 100.0,
        height: 60.0,
    },
};

// SEAM-TEST-TAXONOMY: cell=D5×L3; kind=mechanism-witness; mechanism=container-background-signal-flip-cascade-persists-across-multiple-paints
#[test]
fn seam_d5_l3_container_signal_flip_cascade_three_frames() {
    // Drive a single `Signal<Paint>` through three flips. After each
    // flip + repaint, the recorded backdrop pixel must reflect the
    // latest value. Pins that the `MaybeSignal::signal(..).get()` path
    // re-reads on every paint — NOT a one-shot cache.
    //
    // Color sequence (orthogonal RGB values so per-frame failures are
    // unambiguous): #FFFFFF → #2C2C2E → #1E1E1E → #F5F5F7.
    let (c1, c2, c3, c4, edge_witnessed) = on_main(|| {
        let bg: Signal<Paint> = Signal::new(Paint::Solid(Color::rgb(0xFF, 0xFF, 0xFF)));
        let container_widget = container().background(bg.clone());

        let p1 = paint_into_mock(&container_widget, BOUNDS);
        let c1 = first_fill_rrect_color(&p1);

        bg.set(Paint::Solid(Color::rgb(0x2C, 0x2C, 0x2E)));
        let p2 = paint_into_mock(&container_widget, BOUNDS);
        let c2 = first_fill_rrect_color(&p2);

        bg.set(Paint::Solid(Color::rgb(0x1E, 0x1E, 0x1E)));
        let p3 = paint_into_mock(&container_widget, BOUNDS);
        let c3 = first_fill_rrect_color(&p3);

        bg.set(Paint::Solid(Color::rgb(0xF5, 0xF5, 0xF7)));
        let p4 = paint_into_mock(&container_widget, BOUNDS);
        let c4 = first_fill_rrect_color(&p4);

        // ── Subscription-edge witness (Pitfall 4: .get() NOT .peek()) ──
        //
        // The four color assertions above pass under BOTH `.get()` and
        // `.peek()` at container.rs:311, because each manual repaint
        // re-reads the freshly-set value either way. They witness only
        // the VALUE re-read, not the auto-tracking SUBSCRIPTION that
        // `.get()` uniquely registers (ARCH §8.4.1 L2711-2719).
        //
        // To pin the subscription edge: paint the container UNDER a
        // P3.6 widget-tracking scope (mirroring how the runtime's
        // `paint_subtree` pushes `(widget_id, PaintOnly)` before the
        // widget body runs). The `self.background.get()` at
        // container.rs:311 then calls `record_widget_read`, registering
        // a (container_id, sig, PaintOnly) edge. After clearing the
        // pending-widget-dirty queue, a `bg.set(...)` must enqueue
        // (container_id, PaintOnly) via
        // `propagate_signal_write_to_widget_dirty`. Under `.peek()` NO
        // edge is registered → the set() finds no widget subscriber →
        // the dirty set is empty for this widget → witness fails.
        let container_id = WidgetId::from_raw(NonZeroU64::new(0x5D33).unwrap());
        SignalRuntime::clear_pending_widget_dirty();
        {
            let _guard = SignalRuntime::push_widget_tracking(container_id, FieldTag::PaintOnly);
            let _ = paint_into_mock(&container_widget, BOUNDS);
        }
        SignalRuntime::clear_pending_widget_dirty();
        bg.set(Paint::Solid(Color::rgb(0x33, 0x44, 0x55)));
        let edge_witnessed = SignalRuntime::peek_pending_widget_dirty()
            .into_iter()
            .any(|(wid, tag)| wid == container_id && tag == FieldTag::PaintOnly);
        SignalRuntime::clear_pending_widget_dirty();

        (c1, c2, c3, c4, edge_witnessed)
    });

    assert_eq!(
        c1,
        Color::rgb(0xFF, 0xFF, 0xFF),
        "frame 1: initial signal value"
    );
    assert_eq!(
        c2,
        Color::rgb(0x2C, 0x2C, 0x2E),
        "frame 2: first signal.set"
    );
    assert_eq!(
        c3,
        Color::rgb(0x1E, 0x1E, 0x1E),
        "frame 3: second signal.set"
    );
    assert_eq!(
        c4,
        Color::rgb(0xF5, 0xF5, 0xF7),
        "frame 4: third signal.set"
    );
    assert!(
        edge_witnessed,
        "subscription edge: painting the container under a P3.6 \
         widget-tracking scope must register a (container_id, PaintOnly) \
         auto-tracking edge via `self.background.get()` \
         (container.rs:311), so a subsequent bg.set() enqueues \
         (container_id, PaintOnly) onto the pending-widget-dirty queue. \
         This is what `.get()` provides and `.peek()` does NOT — under \
         `.peek()` no edge is registered, the set() finds no widget \
         subscriber, and the dirty set stays empty for this widget. The \
         four color assertions above pass under either, so THIS is the \
         load-bearing witness of ARCH §8.4.1 paint-dirty propagation."
    );
}

// SEAM-TEST-TAXONOMY: cell=D5×L3; kind=mechanism-witness; mechanism=container-background-signal-to-transparent-short-circuits-fill-rrect
#[test]
fn seam_d5_l3_container_signal_to_transparent_short_circuits() {
    // The signal-to-transparent transition pin. A `Signal<Paint>`
    // starting at an opaque color, then flipped to
    // `Paint::TRANSPARENT`, MUST cause the next paint to skip
    // `fill_rrect` (the same short-circuit the constructor default
    // exercises). Pins that the `is_fully_transparent` check runs
    // AFTER the `.get()` read — not as a construction-time gate.
    let (frame_1_count, frame_2_count, edge_witnessed) = on_main(|| {
        let bg: Signal<Paint> = Signal::new(Paint::Solid(Color::rgb(0xAA, 0xBB, 0xCC)));
        let container_widget = container().background(bg.clone());

        let p1 = paint_into_mock(&container_widget, BOUNDS);
        let n1 = p1
            .calls
            .iter()
            .filter(|c| matches!(c, PaintCall::FillRrect { .. }))
            .count();

        // Paint once under a P3.6 widget-tracking scope so the opaque
        // `self.background.get()` (container.rs:311) registers the
        // (container_id, PaintOnly) auto-tracking edge BEFORE the
        // transparent transition. (The bare `paint_into_mock` above
        // pushes no tracking scope, so it registers no edge.)
        let container_id = WidgetId::from_raw(NonZeroU64::new(0x5D34).unwrap());
        SignalRuntime::clear_pending_widget_dirty();
        {
            let _guard = SignalRuntime::push_widget_tracking(container_id, FieldTag::PaintOnly);
            let _ = paint_into_mock(&container_widget, BOUNDS);
        }
        SignalRuntime::clear_pending_widget_dirty();

        bg.set(Paint::TRANSPARENT);
        // The transparent transition must be DRIVEN by the subscribing
        // get(): the set() enqueues (container_id, PaintOnly) onto the
        // pending-widget-dirty queue. Under `.peek()` no edge exists →
        // empty queue for this widget → witness fails.
        let edge_witnessed = SignalRuntime::peek_pending_widget_dirty()
            .into_iter()
            .any(|(wid, tag)| wid == container_id && tag == FieldTag::PaintOnly);
        SignalRuntime::clear_pending_widget_dirty();

        let p2 = paint_into_mock(&container_widget, BOUNDS);
        let n2 = p2
            .calls
            .iter()
            .filter(|c| matches!(c, PaintCall::FillRrect { .. }))
            .count();

        (n1, n2, edge_witnessed)
    });

    assert_eq!(
        frame_1_count, 1,
        "frame 1: opaque paint must emit exactly one fill_rrect call"
    );
    assert_eq!(
        frame_2_count, 0,
        "frame 2: after signal.set(Paint::TRANSPARENT) the short-circuit MUST skip fill_rrect"
    );
    assert!(
        edge_witnessed,
        "subscription edge: the transparent transition must be driven by \
         the subscribing `self.background.get()` (container.rs:311), not \
         a bare value read. Painting under a P3.6 widget-tracking scope \
         registers a (container_id, PaintOnly) edge, so bg.set(\
         Paint::TRANSPARENT) enqueues (container_id, PaintOnly) onto the \
         pending-widget-dirty queue. Under `.peek()` no edge is \
         registered and the queue is empty for this widget — the \
         count-drop assertion alone passes under either, so THIS pins \
         ARCH §8.4.1 paint-dirty propagation for the transparent case."
    );
}
