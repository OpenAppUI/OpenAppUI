//! phase5.3 p5-3-05 — **B5: stale-write FAIL-CLEAN (D2)** (PLAN §8 #5 / the D2
//! verbatim ruling).
//!
//! **V2 SEMANTIC CHANGE (signals-v2).** The v1 D2 fail-loud arm is retired:
//! under the token model a held handle co-owns its cell past any scope drop,
//! so the "stale" write now succeeds against the original, still-live cell
//! (no panic, structurally no slot reuse). The load-bearing anti-corruption
//! half — a stale write never reaches the live successor — is preserved
//! verbatim. See the rewritten assertions in the test body.
//!
//! ## What this pins (band-aid-immune)
//!
//! Drive a swap while the OLD subtree holds a captured `Signal` whose owning
//! `SignalScope` is dropped in the same step; then call `.set()` on that stale
//! signal from a deferred closure → assert the write lands in the handle's OWN
//! (still-live) cell, and crucially that it does **NOT** silently mutate a
//! REUSED slot: after later swaps recycle SlotMap indices, the stale `.set`
//! must never write the live successor's value.
//!
//! **D2 as ORIGINALLY RULED — V1, RETIRED by `8a19219ef`, quoted here only for
//! provenance; the assertions below pin the V2 form, not this one:** scope-drop
//! REMOVES owned signals from the SlotMap (`scope.rs` `g.signals.remove`);
//! `Signal::set` → `set_write` indexes `g.signals[id]` directly with NO liveness
//! guard → a stale set panics in BOTH debug and release. SlotMap keys are
//! VERSIONED so it FAILS CLEAN (panics, never aliases a reused slot / never
//! silently corrupts). No fail-soft guard.
//!
//! **What survives into V2:** the anti-corruption half, verbatim — a stale write
//! never reaches a live successor's cell. The fail-LOUD half cannot fire at HEAD
//! because its premise is gone: a `Signal<T>` handle co-owns its cell, no scope
//! owns a signal, and a cell is reclaimed only once its LAST handle drops — so a
//! held handle's write always has a live cell of its own to land in.
//!
//! ## Weak-capture contract, V2 form. Production code that captures a
//! subtree-owned `Signal` into a closure that may outlive the subtree (a
//! worker-thread `main_thread_post` closure, an external timer/channel) no
//! longer risks a panic or corruption — but the strong capture RETAINS the cell
//! for the closure's life and its writes land where nothing is watching. Prefer
//! `WeakSignal` + `upgrade()` there. This witness pins the
//! slot-reuse-no-aliasing half so no future change can reintroduce silent
//! cross-cell corruption without re-REDing it.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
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
fn behav_p5_3_stale_write_fail_clean() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
            let mut painter = MockPainter::new();
            let queue = rt.reactive_rebuild_queue_clone_for_test();

            let probe = RebuildProbe::new();
            let (probe_id, _h) = rt.arena_mut().insert_dyn(Box::new(probe));
            rt.set_root(probe_id);
            with_probe_ro(&rt, probe_id, |p| {
                p.capture_queue_and_request_initial_build(queue.clone())
            });
            pump(&mut rt, &mut painter, 2);

            // Arm the next swap so its build stashes the OLD (about-to-be-dropped)
            // signal, then swap: teardown drops the old scope. Under V1 that drop
            // REMOVED the old signal's SlotMap cell; at HEAD it does not — the
            // scope owns only the build's effect, and the stash below keeps the
            // one owning handle alive, so the cell survives the teardown. That is
            // precisely why the assertions further down pin "the write lands in
            // its own cell" rather than "the write panics".
            with_probe_ro(&rt, probe_id, |p| p.arm_stale_write());
            with_probe_ro(&rt, probe_id, |p| p.request_swap());
            pump(&mut rt, &mut painter, 2);

            // Grab the now-stale signal (its owning scope is gone).
            // w7-18a: the probe keeps the stale handle; the test reads it
            // read-only and writes through the probe's named test writer.
            let stale = with_probe_ro(&rt, probe_id, |p| p.stale_signal_for_test())
                .flatten()
                .expect("the armed swap must have stashed the old signal");

            // Drive MANY further swaps so the SlotMap churns and recycles indices
            // under the stale handle — the slot-aliasing trap. Keys are VERSIONED
            // and (at HEAD) the stale cell is not even freed while its handle
            // lives, so the stale key must NEVER resolve to the live successor.
            for _ in 0..40 {
                with_probe_ro(&rt, probe_id, |p| p.request_swap());
                pump(&mut rt, &mut painter, 2);
            }

            // Snapshot the LIVE successor's value (the slot-reuse victim).
            let live = with_probe_ro(&rt, probe_id, |p| p.current_signal())
                .flatten()
                .expect("the probe must have a live current signal");
            let live_before = live.get();

            // THE STALE WRITE: set the dropped-scope signal to a sentinel.
            //
            // V2 SEMANTIC CHANGE (signals-v2): the owning HANDLE keeps its cell
            // alive past any scope drop (scopes own computations only), so this
            // write now SUCCEEDS against the ORIGINAL, still-live cell — no
            // panic, and structurally no slot aliasing (the cell was never
            // freed, so its slot was never reused). The retired premise was
            // v1's D2 fail-loud (scope drop removed the cell; an un-guarded
            // stale set panicked on the versioned-SlotMap miss). The
            // load-bearing half of B5 — a stale write NEVER corrupts the live
            // successor — is preserved unchanged below.
            const SENTINEL: u64 = 0xDEAD_BEEF;
            let panicked = {
                let prev_hook = std::panic::take_hook();
                std::panic::set_hook(Box::new(|_| {}));
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    assert!(
                        with_probe_ro(&rt, probe_id, |p| p.set_stale_signal_for_test(SENTINEL))
                            .unwrap_or(false),
                        "the stale signal is still stashed"
                    );
                }));
                std::panic::set_hook(prev_hook);
                result.is_err()
            };

            assert!(
                !panicked,
                "B5 (signals-v2): a `Signal::set` through a still-held handle whose \
                 owning SignalScope was dropped must SUCCEED — the handle co-owns \
                 the cell under the V2 token model. A panic here means the write \
                 path regressed to keying cells off scope liveness."
            );
            assert_eq!(
                stale.peek(),
                SENTINEL,
                "B5 (signals-v2): the write must land in the handle's OWN cell — \
                 the sentinel must be observable through the same handle."
            );

            // Slot-reuse-no-aliasing: the live successor's value is UNCHANGED — the
            // stale write never reached it even though the freed index was reused.
            assert_eq!(
                live.get(),
                live_before,
                "B5 (D2): the live successor signal's value MUST be unchanged — the \
                 stale write must never alias a reused SlotMap slot (versioned keys \
                 guarantee fail-clean, no silent corruption). before={live_before}"
            );
            assert_ne!(
                live.get(),
                SENTINEL,
                "B5 (D2): the live successor MUST NOT hold the stale write's sentinel \
                 — that would be exactly the silent slot-aliasing corruption D2 rules out."
            );

            // The runtime stays usable after the stale write (V2: a plain,
            // harmless write into a handle-owned cell): one more swap settles.
            with_probe_ro(&rt, probe_id, |p| p.request_swap());
            pump(&mut rt, &mut painter, 3);
            assert!(
                with_probe_ro(&rt, probe_id, |p| p.current_child_id())
                    .flatten()
                    .is_some(),
                "B5: the runtime must remain usable after the stale write — a swap \
                 driven afterwards still produces a child."
            );
        });
    });
}
