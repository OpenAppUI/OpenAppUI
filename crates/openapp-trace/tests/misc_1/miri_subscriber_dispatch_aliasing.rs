//! **P5.0H-02 — miri model of the `subscriber.rs` dispatch/set_subscriber
//! `unsafe` (raw-pointer aliasing under Stacked/Tree Borrows).**
//!
//! ## Status: RUNNABLE under miri (nightly); the test BODY runs green under a
//! normal `cargo test` too, but only miri exercises the UB-detection that is
//! the POINT of this witness.
//!
//! ## What this exercises (the only `unsafe` in openapp-trace)
//!
//! `subscriber.rs` owns the crate's sole `unsafe` (module doc-comment
//! `subscriber.rs:1-40`):
//!
//!   - `set_subscriber` (subscriber.rs:235-253): `Box::into_raw(Box::new(s))`
//!     to publish, `Box::from_raw(old_raw)` to reclaim the prior subscriber.
//!   - `dispatch` (subscriber.rs:277-306): `let bx: &mut Box<dyn Subscriber +
//!     Send> = unsafe { &mut *raw };` then `bx.on_trace(trace)`.
//!
//! The soundness argument (subscriber.rs:2-40) rests on TWO invariants:
//!   (I1) single-threaded access — set + dispatch on one thread (the §15.2
//!        main-thread contract; the `IN_DISPATCH` reentrancy guard keeps the
//!        `&mut *raw` UNIQUE against same-thread reentry);
//!   (I2) the raw pointer is always either null or a live `Box::into_raw`
//!        product, reclaimed exactly once.
//!
//! miri's Stacked/Tree Borrows + leak detector are the rigorous check of BOTH:
//!
//!   - a SECOND `&mut *raw` formed while the first is live (the reentrancy bug
//!     the `IN_DISPATCH` guard prevents) is a Stacked-Borrows violation miri
//!     traps — this test drives a re-entrant emit so miri sees the guard hold;
//!   - a double-`Box::from_raw` / use-after-free / missing-reclaim is a miri
//!     UB-or-leak — this test installs/replaces/clears subscribers so miri
//!     audits the `into_raw`/`from_raw` accounting;
//!   - a `bx.on_trace` that retains `&mut` state across the call is checked by
//!     miri's aliasing model on every field access.
//!
//! ## Observable (band-aid-immune)
//!
//! Under miri the OBSERVABLE is miri's own UB verdict: the process exits
//! non-zero with a Stacked/Tree-Borrows or leak diagnostic on ANY aliasing /
//! double-free / leak. The in-test `assert`s additionally pin the FUNCTIONAL
//! effect (the re-entrant emit is suppressed to depth 1; every install round-
//! trips its prior box) so the test is meaningful under plain `cargo test`
//! too — but the band-aid-immune teeth are miri's pointer model, which no
//! return-value tweak can satisfy.
//!
//! ## Invocation (card §"Invocation")
//!
//! ```text
//! rustup toolchain install nightly --component miri
//! cd $WORKTREE
//! export CARGO_TARGET_DIR=$REPO/.claude/p50h-cache-miri  # SEPARATE miri target dir
//! MIRIFLAGS="-Zmiri-strict-provenance -Zmiri-tree-borrows" \
//!   cargo +nightly miri test -p openapp-trace \
//!   --test miri_subscriber_dispatch_aliasing -- --test-threads=1
//! ```
//!
//! NOTE the SEPARATE target dir — miri rebuilds std and must not poison the
//! normal cache (avoids the stale-`.rmeta` E0599 class). `--test-threads=1`
//! keeps the process-global `SUBSCRIBER` slot single-threaded (invariant I1).
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]`. DO NOT weaken the depth/round-trip asserts. The witness
//! is meaningless without the `IN_DISPATCH` re-entrancy guard AND the
//! into_raw/from_raw accounting being genuinely sound — that is what miri
//! audits.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_trace::{event, set_subscriber, Subscriber, Trace};

/// Re-entrant subscriber: its `on_trace` (a) tracks live recursion depth, and
/// (b) RE-EMITS once. Under the `IN_DISPATCH` guard the nested `dispatch`
/// short-circuits BEFORE forming a second `&mut *raw` — which is exactly the
/// Stacked-Borrows-safe path miri must confirm. Without the guard, miri would
/// trap the second `&mut *raw` as aliasing UB (not merely fail an assert).
struct ReentrantSub {
    depth: Arc<AtomicUsize>,
    max_depth: Arc<AtomicUsize>,
    reentered: Arc<AtomicUsize>,
}

impl Subscriber for ReentrantSub {
    fn on_trace(&mut self, trace: Trace<'_>) {
        let d = self.depth.fetch_add(1, Ordering::SeqCst) + 1;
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
        if let Trace::Event { name, .. } = trace {
            if name == "miri::top" && self.reentered.fetch_add(1, Ordering::SeqCst) == 0 {
                // Re-emit from INSIDE on_trace. The nested dispatch loads the
                // SAME raw pointer; the guard MUST short-circuit before
                // `&mut *raw` — miri traps a second &mut otherwise.
                event!("miri::reentrant");
            }
        }
        self.depth.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Counts its own drops via a shared atomic — the functional witness that the
/// prior box returned by `set_subscriber` is reclaimed exactly once (miri's
/// leak detector is the band-aid-immune backstop).
struct DropCounter {
    drops: Arc<AtomicUsize>,
}
impl Subscriber for DropCounter {
    fn on_trace(&mut self, _t: Trace<'_>) {}
}
impl Drop for DropCounter {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

/// SINGLE `#[test]` for the whole binary — deliberate. `subscriber.rs`'s
/// (now unconditional, debug-AND-release) `assert_main_thread()` captures the
/// FIRST caller's `ThreadId` in a process-global `OnceLock<ThreadId>` and
/// asserts every later `set_subscriber`/`dispatch` runs on that SAME thread.
/// cargo's
/// libtest runs each `#[test]` on its OWN worker thread (even under
/// `--test-threads=1`), so two test fns in one binary would trip that
/// assert on the second fn's thread. Both sub-checks therefore live in
/// ONE test fn (one thread). The existing `dispatch_reentrancy_guard.rs`
/// witness is single-fn for the same reason.
#[test]
fn dispatch_and_set_subscriber_unsafe_is_sound() {
    // ── Sub-check 1: the `&mut *raw` dispatch unsafe stays UNIQUE under a
    // re-entrant emit (the `IN_DISPATCH` guard). miri traps a second `&mut`
    // as Stacked/Tree-Borrows UB; the depth assert is the functional witness.
    let depth = Arc::new(AtomicUsize::new(0));
    let max_depth = Arc::new(AtomicUsize::new(0));
    let reentered = Arc::new(AtomicUsize::new(0));

    let prior = set_subscriber(Box::new(ReentrantSub {
        depth: Arc::clone(&depth),
        max_depth: Arc::clone(&max_depth),
        reentered: Arc::clone(&reentered),
    }));

    event!("miri::top"); // one top-level emit; on_trace re-emits once

    assert!(
        max_depth.load(Ordering::SeqCst) <= 1,
        "IN_DISPATCH guard must hold the &mut *raw unique (depth <= 1); \
         miri additionally traps a second &mut as Stacked/Tree-Borrows UB"
    );
    assert_eq!(
        depth.load(Ordering::SeqCst),
        0,
        "every dispatch entry pairs with an exit"
    );

    // ── Sub-check 2: the `Box::into_raw` / `Box::from_raw` accounting reclaims
    // every installed subscriber EXACTLY once (no double-free, no leak). miri's
    // leak detector + Stacked/Tree Borrows are the band-aid-immune backstop;
    // the drop-count asserts are the functional witness. Note `prior` (the
    // ReentrantSub we just displaced) is the running slot occupant — we install
    // OVER it with DropCounters, then restore it at the end.
    let drops = Arc::new(AtomicUsize::new(0));

    // Install A over the ReentrantSub. `set_subscriber` returns the
    // ReentrantSub box (Box::from_raw of its pointer) — drop it now.
    let displaced_reentrant = set_subscriber(Box::new(DropCounter {
        drops: Arc::clone(&drops),
    }));
    drop(displaced_reentrant);

    // Replace A with B — returns A (Box::from_raw of the old pointer). Dropping
    // it must fire DropCounter::drop EXACTLY once.
    let returned_a = set_subscriber(Box::new(DropCounter {
        drops: Arc::clone(&drops),
    }));
    assert!(
        returned_a.is_some(),
        "replacing an installed subscriber returns Some(prior) (the Box::from_raw reclaim)"
    );
    drop(returned_a); // reclaim A
    assert_eq!(
        drops.load(Ordering::SeqCst),
        1,
        "the reclaimed prior subscriber (A) must drop exactly once — no double-free, no leak"
    );

    // Restore the original slot occupant captured at the very top (or a fresh
    // inert subscriber if the slot was empty), reclaiming B in the swap.
    let returned_b = if let Some(orig) = prior {
        set_subscriber(orig)
    } else {
        struct Inert;
        impl Subscriber for Inert {
            fn on_trace(&mut self, _t: Trace<'_>) {}
        }
        set_subscriber(Box::new(Inert))
    };
    drop(returned_b); // reclaim B
    assert_eq!(
        drops.load(Ordering::SeqCst),
        2,
        "both installed DropCounters reclaimed exactly once each (into_raw/from_raw balanced)"
    );
}
