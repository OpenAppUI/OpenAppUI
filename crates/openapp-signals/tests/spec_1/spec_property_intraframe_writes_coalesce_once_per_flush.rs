//! W-c (R3) — Intra-frame writes COALESCE to exactly one re-run per flush,
//! over a RANDOM partition of N writes into M frames. *(Highest novel
//! value: no existing test randomizes the write→frame partition.)*
//!
//! Property (ARCH §4.3:1601-1603; CRATES.md L884 "exactly once per A write
//! — never zero, never two"): for any sequence of N writes to an observed
//! source, partitioned into M frames by random flush points, the
//! subscribing effect fires EXACTLY `count(frames containing ≥1 write)`
//! times. Each fire observes the LAST write of its frame (coalescing keeps
//! last-write-wins).
//!
//! How this goes BEYOND the floor: `effect_dependency_change.rs` flushes
//! once per write (so it never exercises multi-write coalescing under a
//! random framing), and the harden coalesce tests use a fixed single batch
//! or a fixed M-write loop. This witness proptest-generates BOTH the write
//! values AND the frame boundaries (a flush-point bitmask), so it covers
//! the full lattice of "how many writes land in each frame."
//!
//! Band-aid immunity (AP#15): the observable is an ordered
//! `Rc<RefCell<Vec<i32>>>` of the values the effect actually read on each
//! re-run. We assert (a) `len() == nonempty_frame_count` — the exact
//! coalescing count, never a `has_pending` proxy — AND (b) each logged
//! value equals the last write of its frame (last-write-wins). A
//! once-per-write bug fails (a) high; a missed-fire bug fails (a) low; a
//! torn/stale read fails (b).
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};
use proptest::prelude::*;

use openapp_test_worker::on_main;

/// One step in the random program: a write of `value`, with `flush_after`
/// marking a frame boundary right after this write.
#[derive(Clone, Debug)]
struct Step {
    value: i32,
    flush_after: bool,
}

fn arb_step() -> impl Strategy<Value = Step> {
    (0i32..100, any::<bool>()).prop_map(|(value, flush_after)| Step { value, flush_after })
}

/// Pure reference: compute (number of non-empty frames, the last-write
/// value of each non-empty frame). A frame is the run of writes between two
/// flush points (a trailing implicit flush closes the final frame). Every
/// step here is a write, so every frame is non-empty; but we keep the
/// "non-empty" framing explicit so the model generalizes.
fn reference_frames(steps: &[Step]) -> Vec<i32> {
    let mut frames: Vec<i32> = Vec::new();
    let mut current_frame_last: Option<i32> = None;
    for s in steps {
        current_frame_last = Some(s.value);
        if s.flush_after {
            if let Some(v) = current_frame_last.take() {
                frames.push(v);
            }
        }
    }
    // Trailing implicit flush closes any open frame.
    if let Some(v) = current_frame_last {
        frames.push(v);
    }
    frames
}

/// Run the live program: apply each step's write, flush at marked frame
/// boundaries (and once at the end). The effect appends the value it reads
/// on each re-run into the ordered log. Returns that log.
fn run_partition_trial(steps: &[Step]) -> Vec<i32> {
    let scope = SignalScope::new();
    scope.run(|| {
        let src = Signal::new(-1_i32);

        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let log_eff = Rc::clone(&log);
        let _eff = guarded_effect({
            let src = src.clone();
            move || {
                let v = src.get();
                log_eff.borrow_mut().push(v);
            }
        });

        // Drop the registration-run push so we count only flush-driven
        // re-runs from the program below.
        log.borrow_mut().clear();

        for s in steps {
            src.set(s.value);
            if s.flush_after {
                SignalRuntime::flush();
            }
        }
        // Trailing flush closes the final (possibly open) frame.
        SignalRuntime::flush();

        log.borrow().clone()
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        ..ProptestConfig::default()
    })]

    #[test]
    fn intraframe_writes_coalesce_once_per_nonempty_frame(
        steps in proptest::collection::vec(arb_step(), 1..40),
    ) {
        let expected = reference_frames(&steps);
        let program = steps.clone();
        let observed = on_main(move || run_partition_trial(&program));

        // (a) Exactly one fire per non-empty frame — never once-per-write,
        // never zero for a non-empty frame.
        prop_assert_eq!(
            observed.len(),
            expected.len(),
            "effect fired {} times; expected one fire per non-empty frame \
             = {} (steps: {:?})",
            observed.len(),
            expected.len(),
            steps
        );

        // (b) Each fire observed the LAST write of its frame
        // (last-write-wins coalescing).
        prop_assert_eq!(
            observed.clone(),
            expected.clone(),
            "coalesced values must equal each frame's last write \
             (last-write-wins); observed {:?} expected {:?} (steps: {:?})",
            observed,
            expected,
            steps
        );
    }
}
