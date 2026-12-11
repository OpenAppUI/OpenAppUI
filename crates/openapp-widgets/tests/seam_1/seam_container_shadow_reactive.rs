//! **Reactive `Container::shadow` — mechanism witness.**
//!
//! The third sibling of `seam_d5_l3_container_signal_flip_cascade` (reactive
//! `background`) and `seam_container_border_corner_reactive` (reactive `border` /
//! `corner_radius`). Pins that `Container::shadow` accepts a `Signal<Shadow>` via
//! `MaybeSignal<Shadow>` and that the paint body re-reads it on EVERY paint
//! through a SUBSCRIBING `.get()` — so a `set()` flips this widget's paint-dirty
//! bit (the `(widget_id, PaintOnly)` auto-tracking edge), exactly like the other
//! three pure-paint visual props.
//!
//! `Shadow::NONE` (zero offset/blur/spread, transparent color) is the reactive
//! on/off sentinel — the mirror of `Border::NONE` / `Paint::TRANSPARENT`. This
//! is the elevation-on-hover / elevation-on-focus path: a card that lifts
//! (bigger, softer shadow) on hover and drops back to `Shadow::NONE`, driven off
//! a `HoverReporter` / `has_focus_signal()`, WITHOUT rebuilding the wrapped
//! widget.
//!
//! **Load-bearing per AP#18.** Each test drives MULTIPLE flips through the same
//! signal across frames (a one-shot cache would pass frame-1 but fail frame-3),
//! AND pins the subscription edge (`.get()` NOT `.peek()`): under a P3.6
//! widget-tracking scope, painting must register a `(container_id, PaintOnly)`
//! edge so a subsequent `set()` enqueues onto the pending-widget-dirty queue.
//! Under a non-subscribing read the queue stays empty and the edge witness fails.

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{
    test_support::mock::{MockPainter, PaintCall},
    Color, Shadow,
};
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_widgets::container;

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_into_mock};

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 100.0,
        height: 60.0,
    },
};

/// The first `DrawShadow` the container recorded, or panic if none was emitted.
fn first_draw_shadow(painter: &MockPainter) -> Shadow {
    for call in &painter.calls {
        if let PaintCall::DrawShadow { shadow } = call {
            return *shadow;
        }
    }
    panic!(
        "expected at least one DrawShadow call; got {:?}",
        painter.calls
    );
}

/// Count the `DrawShadow` calls the container recorded.
fn draw_shadow_count(painter: &MockPainter) -> usize {
    painter
        .calls
        .iter()
        .filter(|c| matches!(c, PaintCall::DrawShadow { .. }))
        .count()
}

/// A visible drop shadow with the given blur (opaque-black, small down-offset).
fn shadow_with_blur(blur: f32) -> Shadow {
    Shadow::new(
        openapp_geo::space::Point::new(0.0, 2.0),
        blur,
        Color::rgb(0x00, 0x00, 0x00),
    )
}

#[test]
fn reactive_shadow_signal_flip_tracks_across_frames() {
    // Drive a single `Signal<Shadow>` through three flips. After each flip +
    // repaint the recorded shadow's blur must reflect the latest value —
    // pinning that `MaybeSignal::<Shadow>::get()` re-reads on every paint, NOT a
    // one-shot cache.
    let (b1, b2, b3, b4, edge_witnessed) = on_main(|| {
        let shadow: Signal<Shadow> = Signal::new(shadow_with_blur(4.0));
        let container_widget = container().shadow(shadow.clone());

        let p1 = paint_into_mock(&container_widget, BOUNDS);
        let b1 = first_draw_shadow(&p1).blur;

        shadow.set(shadow_with_blur(8.0));
        let p2 = paint_into_mock(&container_widget, BOUNDS);
        let b2 = first_draw_shadow(&p2).blur;

        shadow.set(shadow_with_blur(12.0));
        let p3 = paint_into_mock(&container_widget, BOUNDS);
        let b3 = first_draw_shadow(&p3).blur;

        shadow.set(shadow_with_blur(16.0));
        let p4 = paint_into_mock(&container_widget, BOUNDS);
        let b4 = first_draw_shadow(&p4).blur;

        // ── Subscription-edge witness (`.get()` NOT `.peek()`) ──
        let container_id = WidgetId::from_raw(NonZeroU64::new(0x5AD0).unwrap());
        SignalRuntime::clear_pending_widget_dirty();
        {
            let _guard = SignalRuntime::push_widget_tracking(container_id, FieldTag::PaintOnly);
            let _ = paint_into_mock(&container_widget, BOUNDS);
        }
        SignalRuntime::clear_pending_widget_dirty();
        shadow.set(shadow_with_blur(20.0));
        let edge_witnessed = SignalRuntime::peek_pending_widget_dirty()
            .into_iter()
            .any(|(wid, tag)| wid == container_id && tag == FieldTag::PaintOnly);
        SignalRuntime::clear_pending_widget_dirty();

        (b1, b2, b3, b4, edge_witnessed)
    });

    assert_eq!(b1, 4.0, "frame 1: initial shadow blur");
    assert_eq!(b2, 8.0, "frame 2: first shadow.set");
    assert_eq!(b3, 12.0, "frame 3: second shadow.set");
    assert_eq!(b4, 16.0, "frame 4: third shadow.set");
    assert!(
        edge_witnessed,
        "subscription edge: painting the container under a P3.6 widget-tracking \
         scope must register a (container_id, PaintOnly) edge via the shadow \
         `.get()`, so a subsequent shadow.set() enqueues (container_id, \
         PaintOnly) onto the pending-widget-dirty queue. This is what `.get()` \
         provides and `.peek()` does NOT — the blur assertions above pass under \
         either read, so THIS is the load-bearing paint-dirty witness."
    );
}

#[test]
fn reactive_shadow_signal_flip_to_none_short_circuits_draw() {
    // A `Signal<Shadow>` starting VISIBLE, then flipped to `Shadow::NONE`, must
    // cause the next paint to skip `draw_shadow` (the same short-circuit the
    // constructor default exercises). This is the elevation on/off toggle — the
    // reactive mirror of the border→NONE / background→TRANSPARENT short-circuit.
    let (n1, n2, edge_witnessed) = on_main(|| {
        let shadow: Signal<Shadow> = Signal::new(shadow_with_blur(10.0));
        let container_widget = container().shadow(shadow.clone());

        let p1 = paint_into_mock(&container_widget, BOUNDS);
        let n1 = draw_shadow_count(&p1);

        let container_id = WidgetId::from_raw(NonZeroU64::new(0x5AD1).unwrap());
        SignalRuntime::clear_pending_widget_dirty();
        {
            let _guard = SignalRuntime::push_widget_tracking(container_id, FieldTag::PaintOnly);
            let _ = paint_into_mock(&container_widget, BOUNDS);
        }
        SignalRuntime::clear_pending_widget_dirty();

        shadow.set(Shadow::NONE);
        let edge_witnessed = SignalRuntime::peek_pending_widget_dirty()
            .into_iter()
            .any(|(wid, tag)| wid == container_id && tag == FieldTag::PaintOnly);
        SignalRuntime::clear_pending_widget_dirty();

        let p2 = paint_into_mock(&container_widget, BOUNDS);
        let n2 = draw_shadow_count(&p2);

        (n1, n2, edge_witnessed)
    });

    assert_eq!(
        n1, 1,
        "frame 1: visible shadow must emit exactly one draw_shadow"
    );
    assert_eq!(
        n2, 0,
        "frame 2: after shadow.set(Shadow::NONE) the short-circuit MUST skip draw_shadow"
    );
    assert!(
        edge_witnessed,
        "the shadow→NONE transition must be driven by the subscribing shadow \
         `.get()`: painting under a widget-tracking scope registers the edge so \
         shadow.set(Shadow::NONE) enqueues (container_id, PaintOnly)."
    );
}

#[test]
fn static_shadow_still_draws_and_default_none_short_circuits() {
    // Non-reactive parity: a static `.shadow(x)` (the 22 existing call sites)
    // still draws, and a Container with NO `.shadow()` call (default
    // `Shadow::NONE`) emits no draw_shadow.
    let (with_shadow, without_shadow) = on_main(|| {
        let with = paint_into_mock(&container().shadow(shadow_with_blur(6.0)), BOUNDS);
        let without = paint_into_mock(&container(), BOUNDS);
        (draw_shadow_count(&with), draw_shadow_count(&without))
    });
    assert_eq!(with_shadow, 1, "static .shadow(x) draws exactly one shadow");
    assert_eq!(
        without_shadow, 0,
        "default (no .shadow) is Shadow::NONE → short-circuited, no draw"
    );
}
