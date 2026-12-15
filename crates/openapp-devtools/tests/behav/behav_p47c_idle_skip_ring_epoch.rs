//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║  phase4.7c PART 1 — behavioral witness for the repaint-STORM fix:      ║
//! ║  the seven non-EventLog panes retired `wants_continuous_repaint`, and  ║
//! ║  refresh is now COALESCED on ring growth via a single-sourced epoch.   ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # Why this exists
//!
//! Before the fix, seven DevTools panes declared
//! `wants_continuous_repaint() -> true`. That kept the DevTools window from EVER
//! idle-skipping, which kept the process-global paint wake hot and
//! force-repainted the INSPECTED window at ~60fps into a trace storm (the
//! screenshot's wall of `accesskit::publish` with a marching `frame_no`).
//!
//! The fix retires those overrides (so they default to `false` → an idle
//! DevTools window can idle-skip → ZERO frames) and drives refresh reactively
//! off a process-global "ring changed" epoch that
//! [`DevToolsSubscriber::on_trace`] bumps on every ingested record. The
//! widget-runtime bridge (`openapp_widget::poll_devtools_ring_wake`, installed
//! by `install_devtools`) compares that epoch to a last-seen snapshot in
//! `WidgetApp::about_to_wait` and wakes the DevTools window for EXACTLY ONE
//! coalesced frame when it advances.
//!
//! The LIVE acceptance gate (idle DevTools paints zero frames; a real inspected
//! change refreshes once) is measured end-to-end elsewhere. THIS witness pins
//! the two band-aid-immune mechanism contracts that gate is built on:
//!
//! 1. **Retirement** — each of the seven panes' `wants_continuous_repaint()`
//!    now returns `false` (so the DevTools window is no longer forced to repaint
//!    every frame). A regression that re-adds `-> true` on any pane fails here.
//! 2. **Coalescing trigger** — `DevToolsSubscriber::on_trace` advances the
//!    process-global activity epoch by exactly 1 for a GENUINE inspected-app
//!    record (the SOLE signal the wake bridge keys on), and a no-`on_trace`
//!    interval leaves it unchanged (the IDLE → zero-wake property at the source).
//! 3. **Loop-breaker (fixer round 1)** — per-frame render-pipeline
//!    INSTRUMENTATION records (`signal::flush` / `frame` / `widget::paint` /
//!    `accesskit::publish` / …) are RECORDED in the ring but do NOT advance the
//!    epoch. This is the band-aid-immune mechanism that closes the
//!    self-sustaining feedback loop: the DevTools-driven repaint manufactures
//!    only these instrumentation records, so the epoch stays frozen while idle
//!    (zero wake, zero frames) and advances only on real activity. A regression
//!    that re-bumps the epoch on instrumentation reopens the ~150fps storm and
//!    fails here.

use openapp_devtools::{
    current_ring_epoch, DirtyDiffPaneWidget, FrameFlameGraphPane, HitTestPaneWidget,
    HitTestReplayPaneWidget, RepaintChainPaneWidget, SignalBacktracePane, SignalGraphPaneWidget,
};
use openapp_trace::{Subscriber, Trace};
use openapp_widget::Widget;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ════════════════════════════════════════════════════════════════════════
//  (1) EPOCH-GATED REPAINT — the seven panes no longer force continuous
//  repaint. `wants_continuous_repaint()` is now `true` ONLY when the ring grew
//  since the pane last painted, so an idle DevTools window idle-skips (ZERO
//  frames) while a real inspected change still refreshes exactly once.
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=panes/storm × L4; kind=behavioral-witness;
//   mechanism=every immediate-mode DevTools pane gates wants_continuous_repaint
//   on the process-global ring epoch — false when the ring is steady (idle ⇒
//   idle-skip ⇒ zero frames, the storm cure), true exactly when the ring grew
//   since the pane last painted.
#[test]
fn all_seven_panes_repaint_only_when_ring_grows() {
    on_main(|| {
        // A subscriber whose on_trace bumps the process-global ring epoch (the
        // gate's input). Installed so its records reach the same epoch the panes
        // read.
        let mut sub = openapp_devtools::DevToolsSubscriber::with_capacity(64);

        // Construct AFTER any prior test noise: each pane's gate is seeded at
        // the current epoch. With no on_trace since construction the gate is
        // STEADY → wants_continuous_repaint() == false (idle ⇒ idle-skip).
        let panes: Vec<(&str, Box<dyn Widget>)> =
            openapp_widget::build_arena::paint_build(|| -> Vec<(&str, Box<dyn Widget>)> {
                vec![
                    ("DirtyDiffPaneWidget", Box::new(DirtyDiffPaneWidget::new())),
                    (
                        "RepaintChainPaneWidget",
                        Box::new(RepaintChainPaneWidget::new()),
                    ),
                    ("SignalBacktracePane", Box::new(SignalBacktracePane::new())),
                    ("HitTestPaneWidget", Box::new(HitTestPaneWidget::new())),
                    (
                        "HitTestReplayPaneWidget",
                        Box::new(HitTestReplayPaneWidget::new()),
                    ),
                    (
                        "SignalGraphPaneWidget",
                        Box::new(SignalGraphPaneWidget::new(
                            openapp_platform::WindowId::MAIN,
                            true,
                        )),
                    ),
                    ("FrameFlameGraphPane", Box::new(FrameFlameGraphPane::new())),
                ]
            });
        assert_eq!(
            panes.len(),
            7,
            "the storm fix gates exactly the seven panes"
        );

        // IDLE: ring steady since construction → no pane forces a repaint.
        for (name, pane) in &panes {
            assert!(
                !pane.wants_continuous_repaint(),
                "{name}: with the ring STEADY since construction the pane must NOT \
                 force a repaint (idle ⇒ idle-skip ⇒ ZERO frames — the storm cure). \
                 A regression that re-declares an unconditional `-> true` flips \
                 this RED."
            );
        }

        // GROW: one ingested record advances the epoch → EVERY pane now wants a
        // repaint (the real-inspected-change ⇒ refresh path).
        sub.on_trace(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &[],
            wall_time_ns: 1,
        });
        for (name, pane) in &panes {
            assert!(
                pane.wants_continuous_repaint(),
                "{name}: after the ring grew (epoch advanced) the pane MUST want a \
                 repaint so a real inspected change refreshes the view."
            );
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
//  (2) COALESCING TRIGGER — on_trace bumps the process-global activity epoch by
//  exactly 1 for a GENUINE inspected-app record; an idle interval (no on_trace)
//  leaves it unchanged.
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=subscriber/storm × L4; kind=behavioral-witness;
//   mechanism=DevToolsSubscriber::on_trace advances the process-global activity
//   epoch by exactly 1 per GENUINE inspected-app record (the sole coalescing
//   signal the wake bridge reads), and a no-on_trace interval leaves it
//   unchanged (idle => no wake).
#[test]
fn ring_epoch_advances_per_record_and_is_idle_stable() {
    on_main(|| {
        // The epoch is process-global + monotonic. We assert on DELTAS (not
        // absolute values) so the test is order-independent under the shared
        // test binary.
        let mut sub = openapp_devtools::DevToolsSubscriber::with_capacity(64);

        // IDLE: no on_trace between two reads → epoch must not move (this is the
        // property that lets an idle DevTools window paint ZERO frames).
        let before_idle = current_ring_epoch();
        let after_idle = current_ring_epoch();
        assert_eq!(
            before_idle, after_idle,
            "with no trace ingested the ring epoch must be stable (idle => no \
             coalesced wake)"
        );

        // GROWTH: each on_trace advances the epoch by exactly 1.
        let e0 = current_ring_epoch();
        sub.on_trace(Trace::Event {
            name: "popup::open",
            parent: None,
            fields: &[],
            wall_time_ns: 1,
        });
        let e1 = current_ring_epoch();
        assert_eq!(
            e1.wrapping_sub(e0),
            1,
            "one ingested record must advance the ring epoch by exactly 1 (the \
             coalescing trigger the DevTools wake bridge keys on)"
        );

        sub.on_trace(Trace::Event {
            name: "dialog::close",
            parent: None,
            fields: &[],
            wall_time_ns: 2,
        });
        let e2 = current_ring_epoch();
        assert_eq!(
            e2.wrapping_sub(e1),
            1,
            "a second ingested record advances the epoch by exactly 1 more"
        );

        // IDLE again: a read without an intervening on_trace leaves it pinned.
        let e3 = current_ring_epoch();
        assert_eq!(
            e2, e3,
            "no record between reads => epoch unchanged (idle stable)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  (3) LOOP-BREAKER (fixer round 1) — per-frame render-pipeline INSTRUMENTATION
//  records are recorded in the ring but do NOT advance the activity epoch, so
//  the DevTools-driven repaint (which manufactures only such records) cannot
//  re-arm its own wake. This is the band-aid-immune mechanism that closes the
//  self-sustaining feedback loop and lets an idle DevTools window paint ZERO
//  frames.
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=subscriber/storm × L4; kind=behavioral-witness;
//   mechanism=DevToolsSubscriber::on_trace does NOT advance the activity epoch
//   for per-frame render-pipeline instrumentation (signal::flush / frame /
//   widget::paint / accesskit::publish / paint / layout / effect / derived), so
//   the DevTools-driven repaint that emits only such records cannot re-arm the
//   wake — while a genuine app record (signal::set, real runtime::dispatch_event)
//   still advances it.
#[test]
fn instrumentation_does_not_advance_epoch_but_real_activity_does() {
    on_main(|| {
        let mut sub = openapp_devtools::DevToolsSubscriber::with_capacity(64);

        // Exactly the per-frame render-pipeline records the inspected window's
        // idle spurious frame emits (the loop fuel the first attempt re-armed
        // on). Each must be RECORDED but must NOT advance the epoch.
        // The COMPLETE set of per-frame render-pipeline names the DevTools-driven
        // repaint manufactures — every one confirmed LIVE by sampling on_trace
        // while the DevTools window was open + idle. `rebuild::pass` in
        // particular was the SOLE trigger that leaked through an earlier draft of
        // the exclusion list and re-armed the storm; it MUST stay non-triggering.
        let instrumentation = [
            "signal::flush",
            "signal::flush.counts",
            "frame",
            "frame::complete",
            "widget::paint",
            "accesskit::publish",
            "paint::pass",
            "layout::pass",
            "layout::solve",
            "layout::commit",
            "scroll_area::scroll",
            "effect::run",
            "derived::recompute",
            "rebuild::pass",
            "rebuild::dispatch",
        ];
        let before = current_ring_epoch();
        let len_before = sub.len();
        for (i, name) in instrumentation.iter().enumerate() {
            sub.on_trace(Trace::Event {
                name,
                parent: None,
                fields: &[],
                wall_time_ns: 100 + i as u64,
            });
        }
        let after = current_ring_epoch();
        assert_eq!(
            after, before,
            "per-frame render-pipeline instrumentation must NOT advance the \
             activity epoch (this is what breaks the self-sustaining wake loop — \
             the DevTools-driven repaint manufactures ONLY these records)"
        );
        assert_eq!(
            sub.len(),
            len_before + instrumentation.len(),
            "the instrumentation records are still RECORDED in the ring (the \
             flame/dirty/repaint panes render them); only the WAKE trigger is gated"
        );

        // A GENUINE inspected-app record interleaved with instrumentation still
        // advances the epoch by exactly 1 — real activity wakes DevTools once.
        let e0 = current_ring_epoch();
        sub.on_trace(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &[],
            wall_time_ns: 200,
        });
        assert_eq!(
            current_ring_epoch().wrapping_sub(e0),
            1,
            "a genuine signal::set advances the epoch (real change ⇒ wake)"
        );

        // A real input dispatch (runtime::dispatch_event) is genuine activity
        // too — it must wake the HitTest panes. (It never fires during an
        // input-less idle frame, so keeping it as a trigger does not reopen the
        // loop.)
        let e1 = current_ring_epoch();
        sub.on_trace(Trace::Event {
            name: "runtime::dispatch_event",
            parent: None,
            fields: &[],
            wall_time_ns: 201,
        });
        assert_eq!(
            current_ring_epoch().wrapping_sub(e1),
            1,
            "a real runtime::dispatch_event advances the epoch (input ⇒ HitTest \
             refresh) — runtime:: is a wake TRIGGER even though it is excluded \
             from the EventLog readability filter"
        );

        // A `frame` SPAN (not just the Event) is also instrumentation: the
        // per-frame `span_enter!(\"frame\")` must not advance the epoch either.
        let e2 = current_ring_epoch();
        let span_id = openapp_trace::__alloc_span_id();
        sub.on_trace(Trace::SpanEnter {
            id: span_id,
            parent: None,
            name: "frame",
            fields: &[],
            wall_time_ns: 202,
        });
        sub.on_trace(Trace::SpanExit {
            id: span_id,
            duration_ns: 50,
        });
        assert_eq!(
            current_ring_epoch(),
            e2,
            "neither the `frame` SpanEnter nor its SpanExit advances the epoch \
             (per-frame render-pipeline span)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  (4) STORM-CYCLE ACCEPTANCE PROXY — replay the EXACT idle traffic the fixer
//  measured live (the inspected window's per-frame paint emitting
//  signal::flush / frame / widget::paint / accesskit::publish at ~vsync) and
//  assert the activity epoch is FROZEN across the whole burst. A frozen epoch is
//  precisely the bridge's `current == last` condition → `poll_devtools_ring_wake`
//  returns `None` → no DevTools wake → `NextWake::Idle` → ZERO frames. This is
//  the deterministic stand-in for the LIVE "idle ⇒ 0 frames" acceptance gate:
//  the first attempt FAILED here because the epoch advanced ~3150×/s under this
//  same traffic and re-armed the wake at ~150fps.
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=subscriber/storm × L4; kind=behavioral-witness;
//   mechanism=replaying many frames of inspected-window per-frame render-pipeline
//   instrumentation leaves the activity epoch frozen, so the ring-wake bridge's
//   epoch-vs-snapshot compare stays equal and the DevTools window is never woken
//   (the LIVE idle ⇒ zero-frames acceptance gate, at the source).
#[test]
fn idle_storm_traffic_freezes_the_epoch() {
    on_main(|| {
        let mut sub = openapp_devtools::DevToolsSubscriber::with_capacity(256);

        // One "idle spurious frame" worth of records — what the inspected
        // window's per-frame paint emits when force-repainted with no input.
        let one_idle_frame: [&str; 6] = [
            "signal::flush",
            "frame",
            "widget::paint",
            "layout::commit",
            "paint::pass",
            "accesskit::publish",
        ];

        // The bridge snapshots the epoch and only wakes when it MOVES. Model
        // that here: capture the snapshot, replay 300 idle frames (~2s at
        // 150fps — the rate the first attempt spun at), and assert the epoch
        // never moved, so a bridge poll would return `None` (no wake) on every
        // one of those frames.
        let snapshot = current_ring_epoch();
        for frame in 0..300_u64 {
            for (i, name) in one_idle_frame.iter().enumerate() {
                sub.on_trace(Trace::Event {
                    name,
                    parent: None,
                    fields: &[],
                    wall_time_ns: frame * 16 + i as u64,
                });
            }
            assert_eq!(
                current_ring_epoch(),
                snapshot,
                "idle frame {frame}: replaying inspected-window per-frame \
                 instrumentation must NOT advance the activity epoch — a moving \
                 epoch is exactly what re-armed the ~150fps wake loop the fixer \
                 measured"
            );
        }

        // And the cure does not over-suppress: a single genuine interaction
        // AFTER the idle burst still moves the epoch (one wake, then quiet).
        sub.on_trace(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &[],
            wall_time_ns: 99_999,
        });
        assert_eq!(
            current_ring_epoch().wrapping_sub(snapshot),
            1,
            "after the idle burst a real signal::set advances the epoch exactly \
             once (real change ⇒ one coalesced wake) — the cure does not blind \
             the inspector to genuine activity"
        );
    });
}
