//! Cross-window isolation (P2 #6–#8) — DevTools ring queries filter by
//! ORIGIN window.
//!
//! The trace ring is process-global by design (§15.5); every record is
//! origin-stamped (`TraceOriginScope`). Pre-fix three consumers ignored
//! the stamp:
//!
//! - `HitTestOverlay::most_recent_path` took the globally most-recent
//!   pointer dispatch — window A's dispatch resolved against window B's
//!   bounds sidecar (colliding per-arena `WidgetId`s stroked unrelated
//!   widgets, labeled with A's event data);
//! - `FrameFlameGraph::collect` / `FpsPane::frame_durations` collected
//!   BOTH windows' interleaved `frame` streams as one sequence (wrong
//!   pacing/attribution in a multi-window app).
//!
//! Fix: `_for(sub, origin)` variants (`origin == 0` admits everything —
//! the `EventLog::entries` convention; the plain methods delegate with
//! `0`, preserving every single-window caller), plus the per-window
//! overlay paint passing `ctx.window_id()`. This witness synthesizes a
//! two-origin ring (`TraceOriginScope`-wrapped `on_trace`, the
//! p4_16 harness idiom) and pins the partition.

use openapp_devtools::overlays::HitTestOverlay;
use openapp_devtools::panes::{FpsPane, FrameFlameGraph};
use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{Field, FieldValue, Subscriber, Trace, TraceOriginScope};

fn alloc_id() -> openapp_trace::SpanId {
    openapp_trace::__alloc_span_id()
}

/// Synthesize one full frame span (enter + exit) plus one pointer
/// dispatch (widget::handle → event::dispatch) into `sub`, all
/// origin-stamped as `origin`. Returns the frame's span id.
fn push_window_activity(
    sub: &mut DevToolsSubscriber,
    origin: u64,
    t0: u64,
) -> openapp_trace::SpanId {
    let _scope = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(origin));
    let frame = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: frame,
        parent: None,
        name: "frame",
        fields: &[],
        wall_time_ns: t0,
    });
    sub.on_trace(Trace::SpanExit {
        id: frame,
        duration_ns: 1_000_000,
    });
    // Production topology (dispatch.rs): the `event::dispatch` SPAN
    // (kind=PointerDown) is the PARENT; `widget::handle` opens inside.
    let dispatch = alloc_id();
    let dispatch_fields: [Field<'_>; 1] = [("kind", FieldValue::Str("mouse_down"))];
    sub.on_trace(Trace::SpanEnter {
        id: dispatch,
        parent: None,
        name: "event::dispatch",
        fields: &dispatch_fields,
        wall_time_ns: t0 + 10,
    });
    let handle = alloc_id();
    sub.on_trace(Trace::SpanEnter {
        id: handle,
        parent: Some(dispatch),
        name: "widget::handle",
        fields: &[],
        wall_time_ns: t0 + 20,
    });
    frame
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=xwin-ring-queries-partition-by-origin-window-zero-admits-all
#[test]
fn ring_queries_partition_by_origin_window() {
    let mut sub = DevToolsSubscriber::with_capacity(100);
    // Window 1 activity first, window 2 second (so "globally most
    // recent" is window 2's — the pre-fix cross-window bleed).
    let _f1 = push_window_activity(&mut sub, 1, 1_000);
    let _f2 = push_window_activity(&mut sub, 2, 2_000_000_000);

    // ── FrameFlameGraph (#8a): per-origin collect sees ONE frame;
    // origin 0 sees both.
    let flame = FrameFlameGraph { frame_window: 10 };
    let for_w1 = flame.collect_for(&sub, 1);
    let for_w2 = flame.collect_for(&sub, 2);
    let for_all = flame.collect(&sub);
    assert_eq!(
        (
            for_w1.iter().filter(|b| b.name == "frame").count(),
            for_w2.iter().filter(|b| b.name == "frame").count(),
            for_all.iter().filter(|b| b.name == "frame").count(),
        ),
        (1, 1, 2),
        "collect_for must partition frames by origin window; the plain \
         collect (origin 0) admits every frame"
    );

    // ── FpsPane (#8b): durations partition identically.
    let fps = FpsPane { history_len: 10 };
    assert_eq!(fps.frame_durations_for(&sub, 1).len(), 1);
    assert_eq!(fps.frame_durations_for(&sub, 2).len(), 1);
    assert_eq!(fps.frame_durations(&sub).len(), 2);

    // ── HitTestOverlay (#6): window 1's overlay must get window 1's
    // dispatch — NOT the globally most recent (window 2's), which is
    // exactly what the pre-fix overlay resolved against window 1's
    // bounds sidecar.
    let overlay = HitTestOverlay::default();
    let d1 = overlay
        .most_recent_path_for(&sub, 1)
        .expect("window 1 has a dispatch");
    assert_eq!(
        d1.origin_window, 1,
        "window 1's overlay must see window 1's dispatch, not the \
         globally most recent"
    );
    let d2 = overlay
        .most_recent_path_for(&sub, 2)
        .expect("window 2 has a dispatch");
    assert_eq!(d2.origin_window, 2);
    // The unfiltered query still returns the globally most recent
    // (window 2's) — the single-window compatibility surface.
    let latest = overlay.most_recent_path(&sub).expect("ring has dispatches");
    assert_eq!(latest.origin_window, 2);
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=xwin-unattributed-origin-zero-records-are-admitted-everywhere
#[test]
fn unattributed_records_are_admitted_by_every_window_filter() {
    // The attribution convention (the EventLog `UserEventsOnly` shape):
    // only ATTRIBUTED records (`origin_window != 0`) partition by
    // window; unattributed ones — producers/harnesses outside any
    // `TraceOriginScope` — are admitted EVERYWHERE. Pre-convention the
    // first cut of these filters dropped origin-0 records for any
    // non-zero painting window, blanking the BoundsOverlay in
    // unstamped harnesses (caught by
    // `p4_7_8_overlays_bounds_dirty_region`).
    let mut sub = DevToolsSubscriber::with_capacity(100);
    let _f1 = push_window_activity(&mut sub, 1, 1_000);
    // Unattributed activity: origin scope 0.
    let _f0 = push_window_activity(&mut sub, 0, 2_000_000_000);

    let flame = FrameFlameGraph { frame_window: 10 };
    assert_eq!(
        flame
            .collect_for(&sub, 1)
            .iter()
            .filter(|b| b.name == "frame")
            .count(),
        2,
        "window 1 must see its own frame AND the unattributed one"
    );
    assert_eq!(
        flame
            .collect_for(&sub, 7)
            .iter()
            .filter(|b| b.name == "frame")
            .count(),
        1,
        "an unrelated window sees ONLY the unattributed frame"
    );

    let fps = FpsPane { history_len: 10 };
    assert_eq!(fps.frame_durations_for(&sub, 1).len(), 2);
    assert_eq!(fps.frame_durations_for(&sub, 7).len(), 1);

    let overlay = HitTestOverlay::default();
    assert_eq!(
        overlay
            .most_recent_path_for(&sub, 7)
            .expect("the unattributed dispatch is admitted everywhere")
            .origin_window,
        0
    );
}
