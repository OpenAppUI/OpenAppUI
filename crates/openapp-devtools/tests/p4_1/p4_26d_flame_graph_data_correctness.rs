//! P4.26d Sub-deliverable B — `FrameFlameGraph` exhaustive data-correctness.
//!
//! Field-precise assertions on every `FrameFlameGraph::collect(&sub)`
//! return value. Pins:
//! 1. Window clamping at 60 / 0 / 1 (boundary windows).
//! 2. Nested ancestry — `widget::paint` under `frame` returns 3 bars
//!    with the right parent ids.
//! 3. Deep nesting (depth 5) — every bar's `parent` field walks the
//!    chain.
//! 4. Edge case: frame span with no children → exactly 1 bar.

use openapp_devtools::panes::FrameFlameGraph;
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{SpanId, Subscriber, Trace};

fn alloc_id() -> SpanId {
    openapp_trace::__alloc_span_id()
}

fn emit_span_enter(
    sub: &mut DevToolsSubscriber,
    name: &'static str,
    id: SpanId,
    parent: Option<SpanId>,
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

fn emit_span_exit(sub: &mut DevToolsSubscriber, id: SpanId, duration_ns: u64) {
    sub.on_trace(Trace::SpanExit { id, duration_ns });
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_FLAME_WINDOW_60_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FrameFlameGraph::collect with frame_window=60 returns exactly the last 60 frame spans when 300 frames are emitted (saturating_sub clamp at sub.records().filter(frame).len())
#[test]
fn window_clamps_to_frame_window_count() {
    if std::env::var("OPENAPP_P4_26D_FLAME_WINDOW_60_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_FLAME_WINDOW_60_REVERT=1 — flame window-60 revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(5000);
    let mut frame_ids = Vec::with_capacity(300);
    for i in 0_u64..300 {
        let id = alloc_id();
        frame_ids.push(id);
        emit_span_enter(&mut sub, "frame", id, None, i * 1000);
        emit_span_exit(&mut sub, id, 16_000_000);
    }
    let graph = FrameFlameGraph { frame_window: 60 };
    let bars = graph.collect(&sub);
    let frame_bars: Vec<_> = bars.iter().filter(|b| b.name == "frame").collect();
    assert_eq!(frame_bars.len(), 60, "60 frames in window");
    // Oldest included is frame index 240 (300 - 60 = 240).
    assert_eq!(frame_bars[0].id, frame_ids[240]);
    // Newest included is frame index 299.
    assert_eq!(frame_bars[59].id, frame_ids[299]);
    // Field-precise: wall_time_ns of oldest included is 240 * 1000.
    assert_eq!(frame_bars[0].start_wall_time_ns, 240_000);
    assert_eq!(frame_bars[59].start_wall_time_ns, 299_000);
    // Duration on every frame bar matches the emitted SpanExit's duration_ns.
    for b in &frame_bars {
        assert_eq!(b.duration_ns, Some(16_000_000));
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_FLAME_WINDOW_ZERO_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FrameFlameGraph::collect with frame_window=0 returns an empty Vec (saturating_sub yields start_idx == frame_enters.len())
#[test]
fn window_zero_returns_empty() {
    if std::env::var("OPENAPP_P4_26D_FLAME_WINDOW_ZERO_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_FLAME_WINDOW_ZERO_REVERT=1 — flame window-0 revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(100);
    for i in 0_u64..10 {
        let id = alloc_id();
        emit_span_enter(&mut sub, "frame", id, None, i * 1000);
        emit_span_exit(&mut sub, id, 16_000_000);
    }
    let bars = FrameFlameGraph { frame_window: 0 }.collect(&sub);
    assert_eq!(bars.len(), 0, "frame_window=0 → zero bars");
    assert!(bars.is_empty());
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_FLAME_WINDOW_ONE_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FrameFlameGraph::collect with frame_window=1 returns only the most-recent frame's bars and excludes earlier frames
#[test]
fn window_one_returns_only_most_recent_frame() {
    if std::env::var("OPENAPP_P4_26D_FLAME_WINDOW_ONE_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_FLAME_WINDOW_ONE_REVERT=1 — flame window-1 revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(100);
    let mut frame_ids = Vec::with_capacity(5);
    for i in 0_u64..5 {
        let id = alloc_id();
        frame_ids.push(id);
        emit_span_enter(&mut sub, "frame", id, None, i * 1000);
        emit_span_exit(&mut sub, id, 16_000_000);
    }
    let bars = FrameFlameGraph { frame_window: 1 }.collect(&sub);
    assert_eq!(bars.len(), 1, "exactly one bar (the most-recent frame)");
    assert_eq!(bars[0].id, frame_ids[4], "frame id 4 = most recent");
    assert_eq!(bars[0].name, "frame");
    assert_eq!(bars[0].start_wall_time_ns, 4000);
    assert_eq!(bars[0].duration_ns, Some(16_000_000));
    assert_eq!(bars[0].parent, None);
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_FLAME_NESTED_PAINT_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FrameFlameGraph::collect returns frame + widget + widget::paint as 3 bars with the parent field of each bar set to the immediate parent SpanId (frame > widget > paint ancestry preserved)
#[test]
fn nested_widget_paint_spans_appear_as_inner_bars() {
    if std::env::var("OPENAPP_P4_26D_FLAME_NESTED_PAINT_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_FLAME_NESTED_PAINT_REVERT=1 — flame nested-paint revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(100);
    let frame_id = alloc_id();
    let widget_id = alloc_id();
    let paint_id = alloc_id();
    emit_span_enter(&mut sub, "frame", frame_id, None, 1000);
    emit_span_enter(&mut sub, "widget", widget_id, Some(frame_id), 1100);
    emit_span_enter(&mut sub, "widget::paint", paint_id, Some(widget_id), 1200);
    emit_span_exit(&mut sub, paint_id, 500_000);
    emit_span_exit(&mut sub, widget_id, 1_000_000);
    emit_span_exit(&mut sub, frame_id, 16_000_000);

    let bars = FrameFlameGraph::default().collect(&sub);
    assert_eq!(bars.len(), 3, "frame + widget + widget::paint = 3 bars");
    // Bar 0 = frame
    assert_eq!(bars[0].id, frame_id);
    assert_eq!(bars[0].name, "frame");
    assert_eq!(bars[0].parent, None);
    assert_eq!(bars[0].start_wall_time_ns, 1000);
    assert_eq!(bars[0].duration_ns, Some(16_000_000));
    // Bar 1 = widget (parent = frame)
    assert_eq!(bars[1].id, widget_id);
    assert_eq!(bars[1].name, "widget");
    assert_eq!(bars[1].parent, Some(frame_id));
    assert_eq!(bars[1].start_wall_time_ns, 1100);
    assert_eq!(bars[1].duration_ns, Some(1_000_000));
    // Bar 2 = widget::paint (parent = widget)
    assert_eq!(bars[2].id, paint_id);
    assert_eq!(bars[2].name, "widget::paint");
    assert_eq!(bars[2].parent, Some(widget_id));
    assert_eq!(bars[2].start_wall_time_ns, 1200);
    assert_eq!(bars[2].duration_ns, Some(500_000));
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_FLAME_DEPTH5_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FrameFlameGraph::collect preserves a 5-deep nested span ancestry — each bar's parent field is the SpanId of the span one level up the chain
#[test]
fn nested_depth_5_preserves_ancestry() {
    if std::env::var("OPENAPP_P4_26D_FLAME_DEPTH5_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_FLAME_DEPTH5_REVERT=1 — flame depth-5 revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(100);
    // frame > A > B > C > D (5 levels)
    let frame = alloc_id();
    let a = alloc_id();
    let b = alloc_id();
    let c = alloc_id();
    let d = alloc_id();
    emit_span_enter(&mut sub, "frame", frame, None, 100);
    emit_span_enter(&mut sub, "level::a", a, Some(frame), 110);
    emit_span_enter(&mut sub, "level::b", b, Some(a), 120);
    emit_span_enter(&mut sub, "level::c", c, Some(b), 130);
    emit_span_enter(&mut sub, "level::d", d, Some(c), 140);
    emit_span_exit(&mut sub, d, 10);
    emit_span_exit(&mut sub, c, 20);
    emit_span_exit(&mut sub, b, 30);
    emit_span_exit(&mut sub, a, 40);
    emit_span_exit(&mut sub, frame, 50);

    let bars = FrameFlameGraph::default().collect(&sub);
    assert_eq!(bars.len(), 5, "5-level chain emits 5 bars");
    // Each bar's parent matches the previous bar's id (chain walk).
    assert_eq!(bars[0].id, frame);
    assert_eq!(bars[0].parent, None);
    assert_eq!(bars[1].id, a);
    assert_eq!(bars[1].parent, Some(frame));
    assert_eq!(bars[2].id, b);
    assert_eq!(bars[2].parent, Some(a));
    assert_eq!(bars[3].id, c);
    assert_eq!(bars[3].parent, Some(b));
    assert_eq!(bars[4].id, d);
    assert_eq!(bars[4].parent, Some(c));
    // Names exact at every level.
    assert_eq!(bars[0].name, "frame");
    assert_eq!(bars[1].name, "level::a");
    assert_eq!(bars[2].name, "level::b");
    assert_eq!(bars[3].name, "level::c");
    assert_eq!(bars[4].name, "level::d");
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26D_FLAME_BARE_FRAME_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FrameFlameGraph::collect returns exactly 1 bar for a frame span with no child spans (the frame itself, with parent=None and the recorded duration)
#[test]
fn frames_with_no_inner_spans_render_as_single_bar() {
    if std::env::var("OPENAPP_P4_26D_FLAME_BARE_FRAME_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26D_FLAME_BARE_FRAME_REVERT=1 — flame bare-frame revert active");
    }
    let mut sub = DevToolsSubscriber::with_capacity(100);
    let frame_id = alloc_id();
    emit_span_enter(&mut sub, "frame", frame_id, None, 5000);
    emit_span_exit(&mut sub, frame_id, 8_000_000);

    let bars = FrameFlameGraph::default().collect(&sub);
    assert_eq!(bars.len(), 1, "frame with no inner spans → exactly 1 bar");
    assert_eq!(bars[0].id, frame_id);
    assert_eq!(bars[0].name, "frame");
    assert_eq!(bars[0].parent, None);
    assert_eq!(bars[0].start_wall_time_ns, 5000);
    assert_eq!(bars[0].duration_ns, Some(8_000_000));
}
