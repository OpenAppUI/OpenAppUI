//! phase5.3 p5-3-05 — **B4: nested-orphan / G2 (descendant-skip FIRED)**
//! (PLAN §4.3 / RED_TEAM Gap 2).
//!
//! ## What this pins (band-aid-immune — NOT merely "no panic")
//!
//! An OUTER [`RebuildProbe`] whose child IS an INNER `RebuildProbe`. Enqueue BOTH
//! `self_id`s in the SAME frame (both "keyed"), pump ONE tick, then assert:
//!
//!   (a) **the descendant-skip ACTUALLY FIRED** — `reactive_descendant_skips_for_test()`
//!       incremented by EXACTLY 1. This is THE assertion G2 mandates beyond
//!       "no panic": the inner's queued entry was DROPPED by the same-pass guard
//!       (the inner is a descendant of the outer's just-removed child root —
//!       reflexively `is_descendant_of(inner, inner) == true`), NOT processed.
//!   (b) **the inner's subtree was NOT minted/leaked** — after ≥2 settle frames the
//!       inner id is GONE from the arena AND `effect_count()` (CELL count) returns
//!       to the pre-nest baseline (a leaked inert effect is invisible to flush /
//!       edge counts — `effect_count()` is load-bearing here exactly as for B1).
//!   (c) **no panic** — the pass completes (necessary-but-insufficient backstop).
//!   (d) **the outer's NEW subtree renders** — the outer's post-swap child id is
//!       present in the arena (the guard skipped ONLY the orphan, not the
//!       legitimate rebuild).
//!
//! ## AP#18 revert-replay
//!
//! Reverting the descendant-skip arm in `drain_reactive_rebuilds` step (d)
//! (process every queued target flat, no skip) re-REDs this: the skip-fired
//! counter stays 0 AND the orphaned inner re-mint leaks (`effect_count()` exceeds
//! baseline).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::{RebuildProbe, Runtime, WidgetId};

use openapp_test_worker::on_main;

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

fn with_probe_ro<R>(
    rt: &Runtime,
    probe_id: WidgetId,
    f: impl FnOnce(&RebuildProbe) -> R,
) -> Option<R> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(probe_id)?;
    let probe = (w as &dyn ::std::any::Any).downcast_ref::<RebuildProbe>()?;
    Some(f(probe))
}

fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}

#[test]
fn behav_p5_3_nested_orphan_descendant_skip_fired() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
            let mut painter = MockPainter::new();
            let queue = rt.reactive_rebuild_queue_clone_for_test();

            // Insert the OUTER probe, capture the queue, build its INITIAL (leaf)
            // child, settle. Snapshot the PRE-NEST baseline effect-cell count.
            let outer = RebuildProbe::new();
            let (outer_id, _h) = rt.arena_mut().insert_dyn(Box::new(outer));
            rt.set_root(outer_id);
            with_probe_ro(&rt, outer_id, |p| {
                p.capture_queue_and_request_initial_build(queue.clone())
            });
            pump(&mut rt, &mut painter, 2);
            let baseline_effect = SignalRuntime::effect_count();
            let baseline_arena = rt.arena().len();

            // Configure the outer so its NEXT build mints an INNER `RebuildProbe`
            // child (sharing the same window queue), then swap the outer once to
            // produce the nested shape. The inner enqueues its OWN initial build,
            // so pump enough frames for: outer-build (mints inner) → inner-build
            // (mints inner's leaf) → settle.
            with_probe_ro(&rt, outer_id, |p| p.set_nested_inner_queue(queue.clone()));
            with_probe_ro(&rt, outer_id, |p| p.request_swap());
            pump(&mut rt, &mut painter, 4);

            let inner_id = with_probe_ro(&rt, outer_id, |p| p.last_inner_child_id())
                .flatten()
                .expect("outer must have minted an inner RebuildProbe child");
            assert!(
                rt.arena().get(inner_id).is_some(),
                "B4 setup: the inner probe must be resident before the orphan swap"
            );

            // Stop nesting so the outer's TEAR-DOWN swap mints a plain LEAF child
            // (not yet-another inner probe), keeping the skip assertion clean.
            with_probe_ro(&rt, outer_id, |p| p.clear_nested_inner());

            // THE NESTED-ORPHAN FRAME: enqueue BOTH outer + inner in the SAME
            // frame. Ancestor-first sort processes the OUTER first (it tears the
            // inner subtree down), so when the INNER's queued entry is reached it
            // is a descendant of the just-removed root ⇒ the guard SKIPS it.
            let skips_before = rt.reactive_descendant_skips_for_test();
            with_probe_ro(&rt, outer_id, |p| p.request_swap());
            with_probe_ro(&rt, inner_id, |p| p.request_swap());

            // (c) no panic: the drain runs to completion.
            pump(&mut rt, &mut painter, 1);
            let skips_after = rt.reactive_descendant_skips_for_test();

            // Settle the deferred teardown of the orphaned inner subtree.
            pump(&mut rt, &mut painter, 3);

            // (a) the descendant-skip fired EXACTLY once.
            assert_eq!(
                skips_after - skips_before,
                1,
                "B4 (G2): the same-pass nested-orphan descendant-skip must fire \
                 EXACTLY once (the inner queued entry dropped, not processed). \
                 before={skips_before} after={skips_after}"
            );

            // (b) the inner's subtree was torn down, NOT re-minted/leaked.
            assert!(
                rt.arena().get(inner_id).is_none(),
                "B4 (G2): the orphaned inner probe must be GONE from the arena after \
                 settle (the outer tore it down; the skip prevented a re-mint)."
            );
            assert_eq!(
                SignalRuntime::effect_count(),
                baseline_effect,
                "B4 (G2): `effect_count()` must return to the pre-nest baseline — the \
                 inner subtree's effects were SWEPT, not leaked by an orphaned \
                 re-mint. baseline={baseline_effect}"
            );
            assert_eq!(
                rt.arena().len(),
                baseline_arena,
                "B4 (G2): arena length must return to the pre-nest baseline (outer + \
                 one leaf child); the inner subtree left no residue."
            );

            // (d) the outer's NEW subtree renders.
            let new_child = with_probe_ro(&rt, outer_id, |p| p.current_child_id())
                .flatten()
                .expect("outer must have a post-swap child");
            assert!(
                rt.arena().get(new_child).is_some(),
                "B4 (G2): the outer's NEW child must be resident — the guard skipped \
                 ONLY the orphan, never the legitimate outer rebuild."
            );
            assert_ne!(
                new_child, inner_id,
                "B4: the outer's new child must be a FRESH widget, not the torn-down inner"
            );
        });
    });
}
