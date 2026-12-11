//! **P5.0.4 Witness 2 — `__dispatch` one-shot reentrancy guard.**
//!
//! ## What this seam-witness pins
//!
//! `dispatch` forms a unique `&mut Box<dyn Subscriber + Send>` and calls
//! `bx.on_trace(trace)`. The §15.2 single-threaded contract makes that `&mut`
//! sound against CONCURRENT access, but says nothing about REENTRANT access: if
//! a subscriber's `on_trace` body itself emits (directly or transitively), a
//! nested `dispatch` would load-acquire the SAME raw pointer and form a SECOND
//! `&mut` to the box already uniquely borrowed up the stack — aliasing UB on
//! one thread, plus unbounded recursion.
//!
//! The `IN_DISPATCH` one-shot guard short-circuits the nested entry so the
//! subscriber's `on_trace` runs at most once per top-level emit. This witness
//! pins that the re-entrant emit's recorded recursion DEPTH never exceeds 1.
//!
//! ## is_red
//!
//! **is_red = true** (RED today against the unguarded crate). Authorable now —
//! the gap is live on this tree: without the guard the re-emit re-enters
//! `dispatch`, the subscriber's `on_trace` runs nested, and the depth counter
//! reaches 2 (`max_depth <= 1` FAILS). With the guard the nested entry
//! short-circuits at the guard `return`, `on_trace` runs exactly once per
//! top-level emit, and max depth stays 1 (GREEN). AP#18 revert-replay: revert
//! the guard → depth 2 → RED; re-apply → depth 1 → GREEN.
//!
//! ## Observable (band-aid-immune)
//!
//! The REAL recursion depth the subscriber witnesses from inside its OWN
//! re-entrant call stack — a shared `AtomicUsize` it `fetch_add(1)`s on entry /
//! `fetch_sub(1)`s on exit, recording the running max. Assert `max_depth <= 1`.
//! NOT a return value, NOT a "did dispatch get called" trace-count proxy: a
//! band-aid that merely suppressed the second trace EVENT (without stopping the
//! nested `dispatch`/`&mut`) would still let the depth counter reach 2, so it
//! cannot pass.
//!
//! ## Anchors
//!
//! - Spec: `docs/ARCHITECTURE.md` §15.2 (main-thread emission contract) +
//!   `crates/openapp-trace/src/subscriber.rs:243-267` (the dispatch path).
//! - Gap (pre-card): unguarded reentry into `dispatch` (second `&mut`).
//! - Registry: `docs/build/phase5.0/INDEX.md` (card P5.0.4).
//!
//! ## Run note
//!
//! Single-threaded by construction (one thread emits, the subscriber re-emits
//! on the SAME thread), so the debug `assert_main_thread()` check stays
//! satisfied. Run in DEBUG.
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]` this test. DO NOT edit the `max_depth <= 1` assertion to
//! make it pass — it asserts the genuine spec-mandated recursion-depth bound.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY (its
// re-emit must reach `on_trace`), so it requires the emit macros to expand to
// real work — gated on `instrumentation`. Under `--no-default-features` the
// no-op `event!` would never dispatch and the "subscriber DID run" sanity assert
// would (correctly) fire; that no-op contract is pinned by
// `noop_macro_forms_contract.rs` instead.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_trace::{event, set_subscriber, Subscriber, Trace};

/// A subscriber whose `on_trace` (a) records the live recursion depth via a
/// shared `AtomicUsize` (entry = `fetch_add(1)`, exit = `fetch_sub(1)`,
/// tracking the running max), and (b) RE-EMITS one event from inside its own
/// `on_trace` body. Under an unguarded `dispatch` the re-emit re-enters
/// `dispatch` → nested `on_trace` → `depth` reaches 2. Under the guard the
/// nested entry short-circuits → `depth` stays 1.
struct ReentrantSub {
    /// Current dispatch-stack depth as witnessed by this subscriber.
    depth: Arc<AtomicUsize>,
    /// Running max of `depth` ever observed.
    max_depth: Arc<AtomicUsize>,
    /// Guards against infinite re-emit if the production guard is broken in a
    /// way that still lets re-entry through: re-emit at most once per top-level
    /// trace so a failing run still terminates and reports depth 2 rather than
    /// hanging. This is a TEST-SIDE safety latch, NOT the thing under test —
    /// the assertion is on `max_depth`, which a single nested entry already
    /// drives to 2 under a broken guard.
    reentered: Arc<AtomicUsize>,
}

impl Subscriber for ReentrantSub {
    fn on_trace(&mut self, trace: Trace<'_>) {
        // Entry: bump depth, record running max.
        let d = self.depth.fetch_add(1, Ordering::SeqCst) + 1;
        // record-max via a CAS loop on max_depth.
        let mut cur = self.max_depth.load(Ordering::SeqCst);
        while d > cur {
            match self
                .max_depth
                .compare_exchange(cur, d, Ordering::SeqCst, Ordering::SeqCst)
            {
                Ok(_) => break,
                Err(observed) => cur = observed,
            }
        }

        // Re-emit ONCE per top-level event. The latch caps re-entry so a
        // broken (absent) guard does not recurse unbounded — it still reaches
        // depth 2, which is what the assertion catches.
        if let Trace::Event { name, .. } = trace {
            if name == "p504::top" && self.reentered.fetch_add(1, Ordering::SeqCst) == 0 {
                // This emit, with the production guard ABSENT, re-enters
                // `dispatch` and calls this very `on_trace` again nested →
                // depth 2. With the guard, the nested `dispatch` short-circuits
                // at the guard `return` and this re-emit is a no-op as far as
                // the subscriber is concerned (depth stays 1).
                event!("p504::reentrant");
            }
        }

        // Exit: decrement depth.
        self.depth.fetch_sub(1, Ordering::SeqCst);
    }
}

#[test]
fn reentrant_emit_depth_never_exceeds_one() {
    let depth = Arc::new(AtomicUsize::new(0));
    let max_depth = Arc::new(AtomicUsize::new(0));
    let reentered = Arc::new(AtomicUsize::new(0));

    let prior = set_subscriber(Box::new(ReentrantSub {
        depth: Arc::clone(&depth),
        max_depth: Arc::clone(&max_depth),
        reentered: Arc::clone(&reentered),
    }));

    // One top-level emit. Its `on_trace` re-emits once from inside its body.
    event!("p504::top");

    // OBSERVABLE: the real recursion depth witnessed from inside the
    // subscriber's own (possibly re-entrant) call stack.
    let observed_max = max_depth.load(Ordering::SeqCst);
    assert!(
        observed_max <= 1,
        "the __dispatch reentrancy guard MUST short-circuit a re-entrant emit so the \
         subscriber's on_trace recursion depth never exceeds 1 (ARCH §15.2); observed \
         max depth = {observed_max} (a depth of 2 means the nested dispatch formed a \
         second &mut to the box already uniquely borrowed up the stack)"
    );

    // depth must net back to zero (every entry paired with an exit).
    assert_eq!(
        depth.load(Ordering::SeqCst),
        0,
        "every dispatch entry must be paired with an exit (depth nets to 0)"
    );

    // Sanity: the subscriber DID run at least once (guards against a vacuous
    // pass where no emit reached the subscriber at all and max stayed 0).
    assert!(
        observed_max >= 1,
        "the subscriber's on_trace must have run at least once for the top-level emit; \
         observed max depth = {observed_max} suggests the emit never dispatched"
    );

    // Restore the prior slot occupant so we leave the shared process slot as we
    // found it for sibling tests in the same binary.
    if let Some(prev) = prior {
        let _ = set_subscriber(prev);
    }
}
