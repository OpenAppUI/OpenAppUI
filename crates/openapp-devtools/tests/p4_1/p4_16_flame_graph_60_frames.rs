//! PLAN §8.5 #39 — Frame Flame Graph last-60-frames render.
//!
//! Asserts:
//! 1. `FrameFlameGraph::default().frame_window == 60` per ARCH §15.5.1.
//! 2. When the ring contains >60 frame spans, the flame graph returns
//!    bars covering ONLY the last 60.
//! 3. Nested spans (widget::paint under frame) appear as descendants.

use openapp_devtools::panes::FrameFlameGraph;
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Subscriber, Trace};

fn alloc_id() -> openapp_trace::SpanId {
    openapp_trace::__alloc_span_id()
}

fn emit_span_enter(
    sub: &mut DevToolsSubscriber,
    name: &'static str,
    id: openapp_trace::SpanId,
    parent: Option<openapp_trace::SpanId>,
    wall: u64,
) {
    sub.on_trace(Trace::SpanEnter {
        id,
        parent,
        name,
        fields: &[],
        wall_time_ns: wall,
    });
}

fn emit_span_exit(sub: &mut DevToolsSubscriber, id: openapp_trace::SpanId, duration_ns: u64) {
    sub.on_trace(Trace::SpanExit { id, duration_ns });
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_FLAME_WINDOW_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FrameFlameGraph::default().frame_window == 60 per ARCH §15.5.1 canonical window
#[test]
fn flame_graph_window_clamps_to_last_60_frames() {
    if std::env::var("OPENAPP_DEVTOOLS_FLAME_WINDOW_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_DEVTOOLS_FLAME_WINDOW_REVERT=1 — flame-window revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(2000);
    // Emit 80 frames; the flame graph should clamp to the last 60.
    let mut frame_ids = Vec::new();
    for i in 0_u64..80 {
        let id = alloc_id();
        frame_ids.push(id);
        emit_span_enter(&mut sub, "frame", id, None, i * 1000);
        emit_span_exit(&mut sub, id, 16_000_000); // 16ms each
    }

    let bars = FrameFlameGraph::default().collect(&sub);
    // Each frame contributes exactly one bar (the frame span itself);
    // 60 bars expected.
    let frame_bars: Vec<_> = bars.iter().filter(|b| b.name == "frame").collect();
    assert_eq!(
        frame_bars.len(),
        60,
        "flame graph clamps to last 60 frames (got {})",
        frame_bars.len()
    );

    // The OLDEST included frame should be frame #20 (0-indexed: 80 - 60 = 20).
    let oldest_included = frame_bars.first().expect("at least one frame bar");
    assert_eq!(oldest_included.id, frame_ids[20]);
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=ship-gate; mechanism=FrameFlameGraph::collect includes nested widget::paint spans as descendants of frame
#[test]
fn flame_graph_includes_nested_widget_paint_spans() {
    let mut sub = DevToolsSubscriber::with_capacity(100);
    // One frame containing two widget::paint children.
    let frame_id = alloc_id();
    emit_span_enter(&mut sub, "frame", frame_id, None, 1000);
    let paint_a = alloc_id();
    emit_span_enter(&mut sub, "widget::paint", paint_a, Some(frame_id), 1100);
    emit_span_exit(&mut sub, paint_a, 500_000);
    let paint_b = alloc_id();
    emit_span_enter(&mut sub, "widget::paint", paint_b, Some(frame_id), 1200);
    emit_span_exit(&mut sub, paint_b, 500_000);
    emit_span_exit(&mut sub, frame_id, 16_000_000);

    let bars = FrameFlameGraph::default().collect(&sub);
    assert_eq!(bars.len(), 3, "frame + 2 children = 3 bars");
    assert!(bars.iter().any(|b| b.id == frame_id && b.name == "frame"));
    assert!(bars
        .iter()
        .any(|b| b.id == paint_a && b.parent == Some(frame_id)));
    assert!(bars
        .iter()
        .any(|b| b.id == paint_b && b.parent == Some(frame_id)));
}
