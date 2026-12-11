//! **Reactive `Container::border` + `Container::corner_radius` — mechanism witness.**
//!
//! The sibling of `seam_d5_l3_container_signal_flip_cascade` (reactive
//! `background`). Pins that `Container::border` and `Container::corner_radius`
//! accept a `Signal<_>` via `MaybeSignal<_>` and that the paint body re-reads
//! the value on EVERY paint through a SUBSCRIBING `.get()` — so a `set()` on the
//! underlying signal flips this widget's paint-dirty bit (the
//! `(widget_id, PaintOnly)` auto-tracking edge), exactly like `background`.
//!
//! Before this change `border`/`corner_radius` took a plain `Border`/`f32`, so a
//! focus ring ("a border that changes color/width on focus") had no clean signal
//! path even though the composer could observe its own focus
//! (`TextAreaBuilder::handle().has_focus_signal()`). This closes the
//! reactive-surface asymmetry: every pure-paint visual property of `Container`
//! (`background`, `border`, `corner_radius`) is now a `MaybeSignal`.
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
    Color, Paint,
};
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_style::Border;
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

/// The color of the first `StrokeRrect` (the border stroke) the container
/// recorded, or panic if none was emitted.
fn first_stroke_rrect_color(painter: &MockPainter) -> Color {
    for call in &painter.calls {
        if let PaintCall::StrokeRrect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            return *c;
        }
    }
    panic!(
        "expected at least one StrokeRrect call with Paint::Solid; got {:?}",
        painter.calls
    );
}

/// Count the `StrokeRrect` calls the container recorded.
fn stroke_rrect_count(painter: &MockPainter) -> usize {
    painter
        .calls
        .iter()
        .filter(|c| matches!(c, PaintCall::StrokeRrect { .. }))
        .count()
}

/// The corner radius of the first `FillRrect` (the background fill) the
/// container recorded, or panic if none was emitted.
fn first_fill_rrect_radius(painter: &MockPainter) -> f32 {
    for call in &painter.calls {
        if let PaintCall::FillRrect { radius, .. } = call {
            return *radius;
        }
    }
    panic!(
        "expected at least one FillRrect call; got {:?}",
        painter.calls
    );
}

/// A visible solid border of the given color + width.
fn solid_border(color: Color, width: f32) -> Border {
    Border::solid(width, color)
}

// ─────────────────────────────────────────────────────────────────────────
// Reactive border
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn reactive_border_signal_flip_tracks_stroke_across_frames() {
    // Drive a single `Signal<Border>` through three flips. After each flip +
    // repaint the recorded border stroke color must reflect the latest value —
    // pinning that `MaybeSignal::<Border>::get()` re-reads on every paint, NOT a
    // one-shot cache. Orthogonal RGB values so a per-frame failure is
    // unambiguous.
    let (c1, c2, c3, c4, edge_witnessed) = on_main(|| {
        let border: Signal<Border> = Signal::new(solid_border(Color::rgb(0xFF, 0x00, 0x00), 1.0));
        let container_widget = container().border(border.clone());

        let p1 = paint_into_mock(&container_widget, BOUNDS);
        let c1 = first_stroke_rrect_color(&p1);

        border.set(solid_border(Color::rgb(0x00, 0xFF, 0x00), 2.0));
        let p2 = paint_into_mock(&container_widget, BOUNDS);
        let c2 = first_stroke_rrect_color(&p2);

        border.set(solid_border(Color::rgb(0x00, 0x00, 0xFF), 3.0));
        let p3 = paint_into_mock(&container_widget, BOUNDS);
        let c3 = first_stroke_rrect_color(&p3);

        border.set(solid_border(Color::rgb(0x12, 0x34, 0x56), 4.0));
        let p4 = paint_into_mock(&container_widget, BOUNDS);
        let c4 = first_stroke_rrect_color(&p4);

        // ── Subscription-edge witness (`.get()` NOT `.peek()`) ──
        // Paint under a P3.6 widget-tracking scope so the border `.get()`
        // registers a (container_id, PaintOnly) edge; a subsequent set() must
        // enqueue (container_id, PaintOnly). Under `.peek()` no edge exists →
        // empty queue → this witness fails.
        let container_id = WidgetId::from_raw(NonZeroU64::new(0xB0_4D).unwrap());
        SignalRuntime::clear_pending_widget_dirty();
        {
            let _guard = SignalRuntime::push_widget_tracking(container_id, FieldTag::PaintOnly);
            let _ = paint_into_mock(&container_widget, BOUNDS);
        }
        SignalRuntime::clear_pending_widget_dirty();
        border.set(solid_border(Color::rgb(0x77, 0x88, 0x99), 5.0));
        let edge_witnessed = SignalRuntime::peek_pending_widget_dirty()
            .into_iter()
            .any(|(wid, tag)| wid == container_id && tag == FieldTag::PaintOnly);
        SignalRuntime::clear_pending_widget_dirty();

        (c1, c2, c3, c4, edge_witnessed)
    });

    assert_eq!(
        c1,
        Color::rgb(0xFF, 0x00, 0x00),
        "frame 1: initial border color"
    );
    assert_eq!(
        c2,
        Color::rgb(0x00, 0xFF, 0x00),
        "frame 2: first border.set"
    );
    assert_eq!(
        c3,
        Color::rgb(0x00, 0x00, 0xFF),
        "frame 3: second border.set"
    );
    assert_eq!(
        c4,
        Color::rgb(0x12, 0x34, 0x56),
        "frame 4: third border.set"
    );
    assert!(
        edge_witnessed,
        "subscription edge: painting the container under a P3.6 widget-tracking \
         scope must register a (container_id, PaintOnly) edge via the border \
         `.get()`, so a subsequent border.set() enqueues (container_id, \
         PaintOnly) onto the pending-widget-dirty queue. This is what `.get()` \
         provides and `.peek()` does NOT — the color assertions above pass \
         under either read, so THIS is the load-bearing paint-dirty witness."
    );
}

#[test]
fn reactive_border_signal_flip_to_none_short_circuits_stroke() {
    // A `Signal<Border>` starting VISIBLE, then flipped to `Border::NONE`, must
    // cause the next paint to skip `stroke_rrect` (the same short-circuit the
    // constructor default exercises). Pins that `is_border_visible` runs AFTER
    // the `.get()` read — the reactive mirror of the background→TRANSPARENT
    // short-circuit, and exactly the focus-ring on/off toggle.
    let (n1, n2, edge_witnessed) = on_main(|| {
        let border: Signal<Border> = Signal::new(solid_border(Color::rgb(0x0A, 0x84, 0xFF), 2.0));
        let container_widget = container().border(border.clone());

        let p1 = paint_into_mock(&container_widget, BOUNDS);
        let n1 = stroke_rrect_count(&p1);

        let container_id = WidgetId::from_raw(NonZeroU64::new(0xB0_4E).unwrap());
        SignalRuntime::clear_pending_widget_dirty();
        {
            let _guard = SignalRuntime::push_widget_tracking(container_id, FieldTag::PaintOnly);
            let _ = paint_into_mock(&container_widget, BOUNDS);
        }
        SignalRuntime::clear_pending_widget_dirty();

        border.set(Border::NONE);
        let edge_witnessed = SignalRuntime::peek_pending_widget_dirty()
            .into_iter()
            .any(|(wid, tag)| wid == container_id && tag == FieldTag::PaintOnly);
        SignalRuntime::clear_pending_widget_dirty();

        let p2 = paint_into_mock(&container_widget, BOUNDS);
        let n2 = stroke_rrect_count(&p2);

        (n1, n2, edge_witnessed)
    });

    assert_eq!(
        n1, 1,
        "frame 1: visible border must emit exactly one stroke_rrect"
    );
    assert_eq!(
        n2, 0,
        "frame 2: after border.set(Border::NONE) the short-circuit MUST skip stroke_rrect"
    );
    assert!(
        edge_witnessed,
        "the border→NONE transition must be driven by the subscribing border \
         `.get()`: painting under a widget-tracking scope registers the edge so \
         border.set(Border::NONE) enqueues (container_id, PaintOnly)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Reactive corner_radius
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn reactive_corner_radius_signal_flip_tracks_fill_radius_across_frames() {
    // Drive a single `Signal<f32>` corner radius through three flips. The
    // container carries a VISIBLE background so `fill_rrect` is emitted; its
    // recorded `radius` must track the latest signal value on every repaint.
    let (r1, r2, r3, r4, edge_witnessed) = on_main(|| {
        let radius: Signal<f32> = Signal::new(4.0);
        let container_widget = container()
            .background(Paint::Solid(Color::rgb(0xEE, 0xEE, 0xEE)))
            .corner_radius(radius.clone());

        let p1 = paint_into_mock(&container_widget, BOUNDS);
        let r1 = first_fill_rrect_radius(&p1);

        radius.set(8.0);
        let p2 = paint_into_mock(&container_widget, BOUNDS);
        let r2 = first_fill_rrect_radius(&p2);

        radius.set(0.0);
        let p3 = paint_into_mock(&container_widget, BOUNDS);
        let r3 = first_fill_rrect_radius(&p3);

        radius.set(16.5);
        let p4 = paint_into_mock(&container_widget, BOUNDS);
        let r4 = first_fill_rrect_radius(&p4);

        // ── Subscription-edge witness (`.get()` NOT `.peek()`) ──
        let container_id = WidgetId::from_raw(NonZeroU64::new(0xC0_4D).unwrap());
        SignalRuntime::clear_pending_widget_dirty();
        {
            let _guard = SignalRuntime::push_widget_tracking(container_id, FieldTag::PaintOnly);
            let _ = paint_into_mock(&container_widget, BOUNDS);
        }
        SignalRuntime::clear_pending_widget_dirty();
        radius.set(2.0);
        let edge_witnessed = SignalRuntime::peek_pending_widget_dirty()
            .into_iter()
            .any(|(wid, tag)| wid == container_id && tag == FieldTag::PaintOnly);
        SignalRuntime::clear_pending_widget_dirty();

        (r1, r2, r3, r4, edge_witnessed)
    });

    assert_eq!(r1, 4.0, "frame 1: initial corner_radius");
    assert_eq!(r2, 8.0, "frame 2: first corner_radius.set");
    assert_eq!(r3, 0.0, "frame 3: second corner_radius.set");
    assert_eq!(r4, 16.5, "frame 4: third corner_radius.set");
    assert!(
        edge_witnessed,
        "subscription edge: painting under a P3.6 widget-tracking scope must \
         register a (container_id, PaintOnly) edge via the corner_radius \
         `.get()`, so a subsequent corner_radius.set() enqueues (container_id, \
         PaintOnly). The radius assertions pass under `.get()` OR `.peek()`, so \
         THIS pins the paint-dirty propagation."
    );
}
