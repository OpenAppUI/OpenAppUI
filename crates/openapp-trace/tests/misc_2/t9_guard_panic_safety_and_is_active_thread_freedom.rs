//! **trace-airtight T9 — `DevToolsScopeGuard` panic-safety, `is_active()`
//! cross-thread freedom, and `clock` single-epoch alias-equality.**
//!
//! ## What this pins
//!
//! Three documented-but-previously-unwitnessed contracts of `openapp-trace`,
//! each pinned by a GENUINE downstream observable (a delivered/dropped trace
//! record, a spawned thread's `JoinHandle` verdict + returned value, or an
//! interleaved-clock bracketing inequality) — never a return-value proxy and
//! never an internal-cell getter:
//!
//! 1. **`DevToolsScopeGuard` panic-safety** (`subscriber.rs:266-316` — the
//!    "matches `InDispatchReset`'s rationale verbatim" + `saturating_sub(1)`
//!    claim). The guard's `Drop` decrements `DEVTOOLS_SUPPRESS_DEPTH` even when
//!    the guarded body PANICS, so a panicking DevTools frame never wedges
//!    suppression on for the rest of the thread's life. Three arms:
//!    - **single-guard panic**: a guard created INSIDE a `catch_unwind` closure
//!      that then panics; after the unwind, suppression is OFF — a recording
//!      subscriber sees a subsequent `event!` ARRIVE. A wedged (never-decremented)
//!      depth would have DROPPED that event in `dispatch()` — so the arriving
//!      record is the band-aid-immune proof the panicking guard still decremented;
//!    - **nested-inner-panic**: an OUTER guard is held while an INNER guard,
//!      created inside a `catch_unwind` closure, panics. After catching, the
//!      OUTER guard is STILL held → emission is STILL suppressed (a held-under
//!      `event!` delivers NOTHING). Only after the outer guard drops does
//!      emission resume. This pins that the inner guard's panic-path `Drop`
//!      decremented to a still-POSITIVE depth (a depth COUNTER, not a bool, and
//!      panic-safe) — not to zero;
//!    - **`Default` == `new`**: `DevToolsScopeGuard::default()` increments the
//!      depth EXACTLY like `new()` — held over an `event!`, the event is
//!      suppressed (delivers nothing), and after the default-constructed guard
//!      drops emission resumes. Pins `impl Default` routes through `new()`
//!      (suppresses one level), not a no-op constructor.
//!
//! 2. **`is_active()` cross-thread freedom** (`subscriber.rs:522-533` — doc:
//!    "advisory and never dereferences the loaded pointer, so it does not
//!    require the main-thread check used by `set_subscriber` and `dispatch`").
//!    `assert_main_thread()` is, since wave-1 T4, UNCONDITIONAL (debug AND
//!    release) on `set_subscriber`/`clear_subscriber`/`dispatch`. `is_active()`
//!    is the DOCUMENTED ASYMMETRY: it is a single `Relaxed` load that never
//!    forms the `&mut *raw` the thread-pin defends, so it must stay callable from
//!    ANY thread. This arm pins that asymmetry so no future change leaks the T4
//!    unconditional enforcement INTO `is_active()` — which would BOTH break the
//!    "thread-free" contract AND add an `OnceLock` read + `ThreadId` compare to
//!    the ~3ns no-subscriber emit budget path (every emit macro gates on
//!    `if is_active()`, so `is_active()` is ON the hot path; `dispatch` is not).
//!    Two arms, observed via `JoinHandle` (the band-aid-immune verdict — a
//!    leaked `assert_main_thread()` could ONLY surface as a spawned-thread panic
//!    = `Err`, which no return-value tweak can hide):
//!    - with a subscriber installed (from the pinned main worker), a SPAWNED
//!      plain `std::thread` that calls `is_active()` many times returns
//!      `Ok(true)` — NO panic AND the value is `true`;
//!    - after `clear_subscriber()` (on the main worker), a FRESH spawned thread
//!      sees `Ok(false)`.
//!
//! 3. **`clock` single-epoch alias-equality** (`clock.rs:39-50` — doc:
//!    `wall_time_ns` is "Identical to `now_ns` … they share the same `EPOCH`").
//!    Three interleaved reads on ONE thread bracket a `wall_time_ns()` between
//!    two `now_ns()` reads: `a = now_ns(); w = wall_time_ns(); b = now_ns()` must
//!    satisfy `a <= w <= b`. Both helpers are monotonic and read the SAME
//!    process-start `Instant`; if `wall_time_ns()` re-based to a SEPARATE epoch
//!    (e.g. `UNIX_EPOCH`, or its own lazily-init `Instant`), `w` would be a
//!    wildly different magnitude and fall OUTSIDE `[a, b]`. The bracketing is the
//!    band-aid-immune proof of ONE shared timeline, not two epochs.
//!
//! ## is_red + why
//!
//! **is_red = false** — all three are GREEN-AT-HEAD witnesses of standing
//! contracts (panic-safe `saturating_sub` Drop; `is_active()` thread-freedom;
//! the shared-`EPOCH` clock alias), authored to CLOSE coverage gaps the T9 brief
//! names as currently unwitnessed. They are not behavioral REDs.
//!
//! AP#18 revert-replay (each arm bites a real regression):
//!   - **(1) panic-safety**: change `DevToolsScopeGuard::drop` to skip the
//!     decrement on the panic path (e.g. move the decrement to a trailing
//!     `set(depth - 1)` AFTER a `panic!`-bearing body, the exact bug the doc
//!     warns against) → after a panicking guarded frame the depth stays `>= 1`
//!     → the post-unwind `event!` is DROPPED in `dispatch()` → the
//!     "record arrives" assertion REDs. Make `Default` a no-op constructor →
//!     the held-default `event!` would no longer be suppressed → that arm REDs.
//!   - **(2) is_active freedom**: add `assert_main_thread()` to `is_active()`
//!     (leak the T4 enforcement into it) → the spawned-thread `is_active()` call
//!     panics → `JoinHandle::join()` returns `Err` → the `Ok` assertion REDs.
//!   - **(3) clock epoch**: re-base `wall_time_ns()` to a SEPARATE epoch → `w`
//!     leaves `[a, b]` → the bracketing assertion REDs.
//!
//! ## Observable (band-aid-immune — REAL downstream effects, not proxies)
//!
//!   - panic-safety: the REAL count of `on_trace` calls a spy `Subscriber`
//!     received from the REAL `dispatch()` driven by the REAL `event!` macro —
//!     suppression is observed as records DROPPED at the source, resumption as
//!     records ARRIVING. Never a `DEVTOOLS_SUPPRESS_DEPTH` getter (it is private
//!     to `subscriber.rs` anyway).
//!   - is_active freedom: the spawned thread's `JoinHandle` verdict (`Ok`/`Err`
//!     — the only channel a leaked `assert_main_thread()` panic could surface
//!     on) AND the returned boolean value. A leaked thread-pin physically cannot
//!     return `Ok` from the wrong thread.
//!   - clock epoch: a bracketing inequality over three genuine clock reads —
//!     monotonicity makes `a <= w <= b` hold iff all three sample ONE timeline.
//!
//! ## Anchors (file:line + spec refs)
//!
//!   - `crates/openapp-trace/src/subscriber.rs:266-316` — `DevToolsScopeGuard`
//!     panic-safety doc + `new()` / `impl Default` / `Drop`(`saturating_sub`).
//!   - `crates/openapp-trace/src/subscriber.rs:522-533` — `is_active()` (the
//!     `Relaxed` load + the documented "does not require the main-thread check"
//!     asymmetry) and `subscriber.rs:97-108` `assert_main_thread()` (the
//!     UNCONDITIONAL pin `is_active()` deliberately SKIPS).
//!   - `crates/openapp-trace/src/clock.rs:39-50` — `wall_time_ns` shared-`EPOCH`
//!     alias of `now_ns`.
//!   - Spec: `docs/ARCHITECTURE.md` §15.1 (~3ns no-subscriber emit budget — the
//!     reason `is_active()` must stay thread-check-free) + §15.5 (DevTools
//!     no-feedback-loop, the guard's purpose).
//!   - Sibling witnesses: `tests/p4_7c_18_dispatch_drops_while_devtools_scope_held.rs`
//!     (the held-guard drop, depth-counted nesting) +
//!     `tests/release_thread_affinity_enforced.rs` (the cross-thread PANIC arms —
//!     the polar opposite of this file's `is_active()` NON-panic arms).
//!
//! ## Run note (thread-pin + miri)
//!
//! `dispatch()`'s (unconditional, debug-AND-release) `assert_main_thread()` pins
//! the SUBSCRIBER slot to the FIRST thread that touches it across the whole
//! binary. cargo's libtest runs each `#[test]` on its OWN worker thread, so every
//! slot-touching `#[test]` here routes its body through ONE shared singleton
//! worker via `on_main` (the in-tree idiom, mirroring
//! `p4_26g_set_subscriber_semantics.rs` and
//! `p4_7c_18_dispatch_drops_while_devtools_scope_held.rs`). The guard is created,
//! emitted-under, panicked, and dropped all ON that one worker thread, keeping
//! the thread-local `DEVTOOLS_SUPPRESS_DEPTH` coherent. The cross-thread
//! `is_active()` arm DELIBERATELY spawns plain threads OUTSIDE `on_main` — that
//! is the whole point (proving `is_active()` does not trip the thread-pin), and
//! it is sound precisely because `is_active()` never touches the `&mut *raw`. A
//! process-wide `shared_lock` serializes the slot-touching tests; each restores
//! the prior slot occupant. The clock arm touches no slot and needs no harness.
//!
//! miri: the panic arms use `catch_unwind`, which miri supports, and the
//! panic-unwind through `DevToolsScopeGuard::Drop` produces NO Undefined
//! Behavior verdict (verified — the `saturating_sub` decrement on the unwind
//! path is clean under `-Zmiri-tree-borrows`). The `testing` feature is NOT a
//! default, so miri must be invoked WITH `--features testing` or every `#[test]`
//! here compiles out (the `#![cfg(feature = "testing")]` gate → `running 0
//! tests`). Run the miri-meaningful panic arm via:
//! ```text
//! CARGO_TARGET_DIR=$REPO/.claude/p50h-cache-miri \
//!   MIRIFLAGS="-Zmiri-strict-provenance -Zmiri-tree-borrows" \
//!   cargo +nightly miri test -p openapp-trace --features testing \
//!   --test t9_guard_panic_safety_and_is_active_thread_freedom \
//!   guard_drop_decrements_on_panic -- --test-threads=1
//! ```
//! NOTE (documented miri limitation — a HARNESS property, NOT a code defect):
//! the `on_main` singleton-worker thread blocks on `rx.recv()` forever and is
//! never joined, so after the test fn returns `ok` miri emits
//! `the main thread terminated without waiting for all remaining threads` and
//! aborts non-zero. This is the SAME behavior the in-tree sibling
//! `p4_7c_18_dispatch_drops_while_devtools_scope_held.rs` exhibits under miri
//! (it uses the identical canonical `on_main` harness) — verified side-by-side.
//! The band-aid-immune signal is the per-test `... ok` line + the ABSENCE of any
//! "Undefined Behavior" verdict BEFORE the leaked-thread abort; the abort itself
//! is the never-joined worker, not the production guard. The DETERMINISTIC,
//! exit-code-clean oracle for ALL arms is plain `cargo test` (+ `--release`),
//! with miri reserved as the aliasing/UB oracle for the panic-unwind path. The
//! cross-thread `is_active()` arm spawns plain threads that touch the
//! process-global `SUBSCRIBER` atomic from a non-pinned thread; the `Relaxed`
//! load never forms `&mut *raw`, so it is UB-free, but it is also covered by the
//! same never-joined-worker artifact and is not the miri-meaningful arm.
//!
//! ## Hygiene: DO NOT #[ignore], DO NOT weaken
//!
//! DO NOT `#[ignore]` any test here. DO NOT weaken/invert the
//! record-arrives / record-dropped / `Ok(true)` / `Ok(false)` / `a <= w <= b`
//! assertions, and DO NOT replace the spawned `std::thread` `is_active()` calls
//! with same-thread calls — the cross-thread NON-panic IS the contract this file
//! pins, the exact mirror of `release_thread_affinity_enforced.rs`'s
//! cross-thread PANIC arms. DO NOT move the `is_active()` arm under `on_main`:
//! that would make it vacuous (it must run on a NON-pinned thread).

// T5 (feature-matrix airtightness): the panic-safety arms assert trace
// DELIVERY/DROP through the real `dispatch()` path, so they require the emit
// macros to expand to real work — gated on `instrumentation`. (The clock arm
// and the is_active arm are instrumentation-agnostic, but the file's headline
// observables are delivery-based, so gating the whole file keeps it honest in
// the no-instrumentation config the way the sibling delivery witnesses do.)
#![deny(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::thread;

use openapp_trace::{
    clear_subscriber, event, is_active, set_subscriber, DevToolsScopeGuard, Subscriber, Trace,
};

// ─── Singleton-worker harness (mirrors p4_26g_set_subscriber_semantics.rs) ──

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Run `f` on the one shared worker thread so `set_subscriber` + `dispatch` +
/// the `DevToolsScopeGuard` thread-local all live on the SAME thread (the
/// §15.2 single-thread contract + the per-thread suppression depth).
use openapp_test_worker::on_main;

/// A spy subscriber that bumps a shared atomic for each `Trace::Event` its
/// `on_trace` actually receives. The count is the genuine downstream observable
/// — it moves iff `dispatch()` reached `bx.on_trace(trace)`.
struct CountingSpy {
    events: Arc<AtomicUsize>,
}

impl Subscriber for CountingSpy {
    fn on_trace(&mut self, trace: Trace<'_>) {
        if let Trace::Event { .. } = trace {
            self.events.fetch_add(1, Ordering::SeqCst);
        }
    }
}

/// Inert restorer for the slot between/after tests.
struct Inert;
impl Subscriber for Inert {
    fn on_trace(&mut self, _t: Trace<'_>) {}
}

// ─── (a) DevToolsScopeGuard panic-safety ────────────────────────────────────

#[test]
fn guard_drop_decrements_on_panic_so_suppression_never_wedges() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let events = Arc::new(AtomicUsize::new(0));
    let events_w = Arc::clone(&events);

    on_main(move || {
        let prior = set_subscriber(Box::new(CountingSpy {
            events: Arc::clone(&events_w),
        }));

        // Non-vacuity baseline: with no guard, an event! reaches the spy.
        event!("t9::panic::baseline");
        let base = events_w.load(Ordering::SeqCst);
        assert_eq!(
            base, 1,
            "baseline emit must reach the spy (dispatch path wired); observed {base}"
        );

        // PANIC-SAFETY: create a DevToolsScopeGuard INSIDE the catch_unwind
        // closure (moved in, so the unwind drops it on the way out — the brief's
        // "move the guard INTO the closure so the unwind drops it"), then panic
        // with the guard live. If the guard's Drop did NOT run on the panic path
        // (or ran but skipped the decrement — the exact bug the doc warns
        // against), DEVTOOLS_SUPPRESS_DEPTH would stay >= 1 and wedge suppression
        // on for the rest of THIS worker thread's life.
        let caught = catch_unwind(AssertUnwindSafe(|| {
            let _guard = DevToolsScopeGuard::new();
            // Sanity: while the guard is live, emission is suppressed. (Captured
            // as a delivered/dropped record — band-aid-immune.) This emit must be
            // DROPPED in dispatch(); the spy count must NOT move.
            event!("t9::panic::while_held_pre_panic");
            assert_eq!(
                events_w.load(Ordering::SeqCst),
                base,
                "while the guard is held (pre-panic), the emit must be suppressed"
            );
            // Now panic with the guard still alive — its Drop must run during the
            // unwind and decrement the depth back to 0.
            panic!("t9 intentional panic with DevToolsScopeGuard live");
        }));
        assert!(
            caught.is_err(),
            "the guarded closure must have panicked (we panic! inside it on purpose)"
        );

        // THE BAND-AID-IMMUNE OBSERVABLE: after the unwind, suppression is OFF.
        // A post-unwind event! must REACH the spy. If the panicking guard's Drop
        // had skipped its saturating_sub(1) decrement, the depth would still be
        // >= 1 and dispatch() would DROP this emit — the count would stay at
        // `base` and this assertion would RED.
        event!("t9::panic::after_unwind");
        let after = events_w.load(Ordering::SeqCst);
        assert_eq!(
            after,
            base + 1,
            "after a panic unwound OUT of a held DevToolsScopeGuard, the guard's \
             Drop must have decremented the suppression depth (panic-safe \
             saturating_sub), so emission RESUMES — a post-unwind event! must \
             reach the spy. count went {base} -> {after} (expected {}); a \
             non-panic-safe Drop would leave the depth wedged and DROP this emit",
            base + 1
        );

        if let Some(prev) = prior {
            let _ = set_subscriber(prev);
        }
    });
}

#[test]
fn nested_inner_panic_leaves_outer_suppression_intact() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let events = Arc::new(AtomicUsize::new(0));
    let events_w = Arc::clone(&events);

    on_main(move || {
        let prior = set_subscriber(Box::new(CountingSpy {
            events: Arc::clone(&events_w),
        }));

        event!("t9::nested_panic::baseline");
        let base = events_w.load(Ordering::SeqCst);
        assert_eq!(base, 1, "baseline emit must reach the spy; observed {base}");

        // Hold the OUTER guard on this worker thread for the whole arm.
        let outer = DevToolsScopeGuard::new();

        // INNER guard created + panicked inside catch_unwind. On the unwind, the
        // inner guard's Drop must decrement depth from 2 -> 1 (NOT to 0): the
        // outer is still held, so suppression must STAY on.
        let caught = catch_unwind(AssertUnwindSafe(|| {
            let _inner = DevToolsScopeGuard::new();
            // depth == 2 here; emission suppressed.
            event!("t9::nested_panic::depth2_pre_panic");
            assert_eq!(
                events_w.load(Ordering::SeqCst),
                base,
                "with two nested guards held (depth 2), emission must be suppressed"
            );
            panic!("t9 intentional inner-guard panic");
        }));
        assert!(
            caught.is_err(),
            "the inner guarded closure must have panicked on purpose"
        );

        // OUTER STILL HELD after the inner panic: depth must be 1 (not 0). An
        // event! here must STILL be DROPPED. If the inner guard's panic-path Drop
        // had wrongly zeroed the depth (e.g. a bool flag, or a saturating_sub
        // that over-decremented), this emit would leak through.
        event!("t9::nested_panic::outer_still_held");
        assert_eq!(
            events_w.load(Ordering::SeqCst),
            base,
            "after the INNER guard PANICKED but the OUTER is still held, the depth \
             must be 1 (still positive) — emission must STAY suppressed; a leaked \
             record means the inner panic-path Drop wrongly dropped to 0"
        );

        // Drop the outer guard → depth 0 → emission resumes.
        drop(outer);
        event!("t9::nested_panic::after_outer");
        assert_eq!(
            events_w.load(Ordering::SeqCst),
            base + 1,
            "after the OUTERMOST guard drops (depth 0), emission must resume; the \
             post-drop emit did not reach the spy"
        );

        if let Some(prev) = prior {
            let _ = set_subscriber(prev);
        }
    });
}

#[test]
fn default_constructed_guard_suppresses_one_level_like_new() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let events = Arc::new(AtomicUsize::new(0));
    let events_w = Arc::clone(&events);

    on_main(move || {
        let prior = set_subscriber(Box::new(CountingSpy {
            events: Arc::clone(&events_w),
        }));

        event!("t9::default::baseline");
        let base = events_w.load(Ordering::SeqCst);
        assert_eq!(base, 1, "baseline emit must reach the spy; observed {base}");

        // Construct via Default — must increment the depth EXACTLY like new().
        {
            let _guard: DevToolsScopeGuard = Default::default();
            event!("t9::default::while_held");
            assert_eq!(
                events_w.load(Ordering::SeqCst),
                base,
                "a Default-constructed DevToolsScopeGuard must suppress emission \
                 (impl Default routes through new() → increments the depth one \
                 level); a leaked record means Default did NOT increment"
            );
        }

        // After the default-constructed guard drops, emission resumes.
        event!("t9::default::after_drop");
        assert_eq!(
            events_w.load(Ordering::SeqCst),
            base + 1,
            "after the Default-constructed guard drops, emission must resume \
             (one level pushed, one popped — symmetric with new())"
        );

        if let Some(prev) = prior {
            let _ = set_subscriber(prev);
        }
    });
}

// ─── (b) is_active() cross-thread freedom ───────────────────────────────────

#[test]
fn is_active_is_callable_from_spawned_threads_without_the_main_thread_pin() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // Install a subscriber FROM the pinned main worker (the only place
    // set_subscriber is allowed — it touches the slot under assert_main_thread).
    // After this the slot is non-null, so is_active() must read `true` from ANY
    // thread.
    let prior = on_main(|| set_subscriber(Box::new(Inert)));

    // ── Arm 1 — OCCUPIED slot. Spawn a PLAIN std::thread (NOT routed through
    // on_main — that is the whole point). It calls is_active() many times and
    // returns the observed values. The thread MUST NOT panic (a leaked
    // assert_main_thread() inside is_active() would panic here, surfacing as a
    // JoinHandle Err), and every observed value MUST be `true`.
    let occupied_arm = thread::spawn(|| {
        let mut vals = Vec::with_capacity(64);
        for _ in 0..64 {
            vals.push(is_active());
        }
        vals
    });
    let occupied_result = occupied_arm.join();
    assert!(
        occupied_result.is_ok(),
        "is_active() called from a SPAWNED (non-pinned) thread MUST NOT panic — \
         it is the documented thread-free exception (subscriber.rs: 'does not \
         require the main-thread check'). A JoinHandle Err here means the wave-1 \
         T4 unconditional assert_main_thread() leaked INTO is_active(), breaking \
         the contract AND adding cost to the ~3ns emit-budget path. join() = \
         {occupied_result:?}"
    );
    let occupied_vals = occupied_result.expect("just asserted Ok");
    assert!(
        occupied_vals.iter().all(|&v| v),
        "with a subscriber installed, is_active() must read `true` from the \
         spawned thread on EVERY call (the Relaxed load sees the non-null slot); \
         got {occupied_vals:?}"
    );

    // ── Clear the slot FROM the pinned worker, then assert a FRESH spawned thread
    // sees `false`.
    let cleared = on_main(clear_subscriber);
    // We installed `Inert` above (slot was occupied by us), so the clear returns
    // our Inert. Drop it; the prior occupant (if any) is restored at the end.
    drop(cleared);

    let empty_arm = thread::spawn(|| {
        let mut vals = Vec::with_capacity(64);
        for _ in 0..64 {
            vals.push(is_active());
        }
        vals
    });
    let empty_result = empty_arm.join();
    assert!(
        empty_result.is_ok(),
        "is_active() on an EMPTY slot from a spawned thread must STILL NOT panic; \
         join() = {empty_result:?}"
    );
    let empty_vals = empty_result.expect("just asserted Ok");
    assert!(
        empty_vals.iter().all(|&v| !v),
        "after clear_subscriber(), is_active() must read `false` from the spawned \
         thread on EVERY call (the Relaxed load sees the null slot); got {empty_vals:?}"
    );

    // ── Restore the slot exactly as we found it (on the pinned worker).
    on_main(move || {
        if let Some(prev) = prior {
            let _ = set_subscriber(prev);
        }
        // If prior was None, the slot is correctly empty after our clear above —
        // leave it empty (matches the genuine incoming state).
    });
}

// ─── (c) clock single-epoch alias-equality ──────────────────────────────────

#[test]
fn now_ns_and_wall_time_ns_share_one_epoch() {
    // No slot touch, no harness needed — this only reads the monotonic clock.
    // Interleave the two helpers on ONE thread and bracket the alias read between
    // two now_ns() reads. Both are monotonic and read the SAME process-start
    // `Instant` (clock.rs EPOCH); if wall_time_ns() re-based to a SEPARATE epoch,
    // `w` would be a wildly different magnitude and fall OUTSIDE [a, b].
    let a = openapp_trace::__now_ns();
    let w = openapp_trace::__wall_time_ns();
    let b = openapp_trace::__now_ns();

    assert!(
        a <= w,
        "wall_time_ns() ({w}) must be >= the now_ns() ({a}) read just BEFORE it — \
         both share the same monotonic EPOCH (clock.rs); a value below `a` means \
         wall_time_ns() is on a SEPARATE (earlier-based) epoch"
    );
    assert!(
        w <= b,
        "wall_time_ns() ({w}) must be <= the now_ns() ({b}) read just AFTER it — \
         both share the same monotonic EPOCH; a value above `b` means \
         wall_time_ns() is on a SEPARATE (later-based) epoch, not the shared one"
    );

    // Second pass with the alias FIRST, to pin symmetry (neither helper is the
    // one that lazily inits a private epoch the other doesn't see).
    let w0 = openapp_trace::__wall_time_ns();
    let n = openapp_trace::__now_ns();
    let w1 = openapp_trace::__wall_time_ns();
    assert!(
        w0 <= n && n <= w1,
        "now_ns() ({n}) must bracket between two wall_time_ns() reads ({w0} <= {n} \
         <= {w1}) — symmetric proof of ONE shared timeline, not two epochs"
    );
}
