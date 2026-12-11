//! **P4.7c Option-B (E6/E7) RED witness — `TraceOriginScope` stamps every
//! `TraceRecord` with the emitting window's id; drop-at-source is PRESERVED.**
//!
//! ## What this leaf-crate witness pins
//!
//! Option B retires the fragile namespace denylist the DevTools EventLog uses
//! to guess which records are "framework instrumentation" and replaces it with
//! PRINCIPLED ORIGIN attribution: each window's `Runtime::tick` /
//! `dispatch_event` enters a [`TraceOriginScope`] so EVERY trace any window
//! emits carries that window's raw id, and the EventLog filters by origin (the
//! complement of the DevTools window) rather than by name-prefix guessing.
//!
//! This file pins the `openapp-trace` half of that mechanism — the ambient
//! origin scope + the `TraceRecord.origin_window` capture — in the leaf crate
//! that owns it. The cross-crate EventLog projection witness lives in
//! `openapp-devtools` (`tests/p4_7c_b_eventlog_origin_complement_projection.rs`).
//!
//! Concretely it asserts, against the REAL `dispatch()` path driven by the REAL
//! `event!` / `span_enter!` macros and recorded by the REAL `TestSubscriber`:
//!
//! 1. **Attribution.** An event emitted inside `TraceOriginScope::enter(7)`
//!    produces a `TraceRecord` whose `origin_window == 7`. Span enter/exit
//!    records carry it too (the EventLog reads spans + events from one ring).
//! 2. **N-window generality.** Events emitted under DIFFERENT window scopes
//!    carry DIFFERENT `origin_window` values (W1=7, W2=9, W3=11) — the
//!    attribution keys on the opaque per-window u64, not a hardcoded MAIN.
//! 3. **Nesting composes (restore-prev, not zero).** `enter(7)` wrapping
//!    `enter(9)`: an event in the inner scope is stamped 9; after the inner
//!    guard drops, an event in the still-live outer scope is stamped 7 again
//!    (the inner `Drop` restores the PREVIOUS origin, not 0). A band-aid that
//!    zeroed on drop would stamp the post-inner event 0 and fail.
//! 4. **Unattributed sentinel.** An event emitted OUTSIDE any scope carries
//!    `origin_window == 0`. `WindowId` raw is `NonZeroU64`, so 0 never collides
//!    with a real window and safely means "unattributed" (the EventLog
//!    complement filter excludes both `origin == devtools_id` AND `origin == 0`).
//! 5. **`current_trace_origin()` reads the live cell.** It returns 0 outside
//!    any scope, the entered value inside, and the restored value after an inner
//!    drop — the same value `from_borrowed` / the DevTools converter read at
//!    capture time.
//! 6. **DROP-AT-SOURCE PRESERVED (the contract-flip REJECTION).** A record
//!    emitted while a [`DevToolsScopeGuard`] is held is STILL ABSENT from the
//!    ring — Option B adds ONLY origin attribution + denylist retirement; it
//!    does NOT re-open DevTools self-capture. The frozen contract REJECTS the
//!    tag-not-drop change (it would revert the landed `dispatch()` drop and flip
//!    `p4_7c_18_dispatch_drops_while_devtools_scope_held` +
//!    `p4_7c_redx_devtools_dispatch_self_capture` red). This sub-test pins that
//!    the two mechanisms are INDEPENDENT: a `DevToolsScopeGuard` held INSIDE a
//!    `TraceOriginScope(7)` still drops the record — origin attribution does not
//!    smuggle a suppressed record into the ring.
//!
//! ## is_red (compile-red until E6/E7 land)
//!
//! **is_red = true.** At HEAD `openapp_trace::TraceOriginScope`,
//! `openapp_trace::current_trace_origin`, and `TraceRecord::origin_window` do
//! NOT exist — this file fails to COMPILE (a stronger RED than a runtime
//! assertion). E6 adds `TRACE_ORIGIN_WINDOW` + `TraceOriginScope` +
//! `current_trace_origin()` in `subscriber.rs` (re-exported from `lib.rs`); E7
//! adds `pub origin_window: u64` to `TraceRecord` and sets it in all three
//! `from_borrowed` arms via `current_trace_origin()`. Once both land this file
//! compiles and every assertion is a genuine downstream observable (the
//! recorded `origin_window` on real `TraceRecord`s, never a getter proxy).
//!
//! ## Band-aid immunity
//!
//! Attribution is read off the RECORDED `TraceRecord.origin_window` captured by
//! the real `TestSubscriber` from the real `dispatch()` path — not from a return
//! value, not from a re-read of `current_trace_origin()` (that is asserted
//! SEPARATELY in sub-test 5). A stamp that read a constant, or that captured
//! lazily after the scope had exited, would mis-stamp and fail sub-tests 1–4.
//! The drop-at-source sub-test reads the REAL ring length and asserts the
//! suppressed name is genuinely ABSENT (not present-with-a-tag).
//!
//! ## Anchors (file:line + spec refs)
//!
//! - Spec: `docs/ARCHITECTURE.md` §15.5 (DevTools no-feedback-loop) + the
//!   Phase-4.7c frozen contract (Option B: origin attribution adopted,
//!   tag-not-drop REJECTED).
//! - Production (post-E6/E7): `crates/openapp-trace/src/subscriber.rs`
//!   (`TraceOriginScope` / `current_trace_origin` / `TRACE_ORIGIN_WINDOW`,
//!   beside `DEVTOOLS_SUPPRESS_DEPTH`) + `crates/openapp-trace/src/
//!   test_subscriber.rs` (`TraceRecord.origin_window`, set in `from_borrowed`).
//! - Sibling (drop-at-source, STAYS green):
//!   `crates/openapp-trace/tests/p4_7c_18_dispatch_drops_while_devtools_scope_held.rs`.
//! - Cross-crate EventLog projection:
//!   `crates/openapp-devtools/tests/p4_7/p4_7c_b_eventlog_origin_complement_projection.rs`.
//!
//! ## Thread-pin
//!
//! `subscriber.rs::assert_main_thread()` pins the FIRST slot-touching thread in
//! a process-global `OnceLock<ThreadId>`, and `TRACE_ORIGIN_WINDOW` /
//! `DEVTOOLS_SUPPRESS_DEPTH` are thread-locals — so install, emit, scope-enter,
//! and scope-drop must all run on ONE thread. This file routes every body
//! through the singleton `on_main` worker (the in-tree idiom, copied from
//! `p4_7c_18_dispatch_drops_while_devtools_scope_held.rs` /
//! `infra_test_subscriber_selftest.rs`), and a process-wide `shared_lock`
//! serializes the tests on the shared slot.
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]` this file. DO NOT weaken/invert the assertions to make it
//! pass — they pin the genuine origin-attribution effect AND the drop-at-source
//! preservation. In particular DO NOT change sub-test 6 to expect a
//! `from_devtools_self`-tagged record IN the ring: the frozen contract REJECTS
//! tag-not-drop; the suppressed record must remain ABSENT.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY +
// per-record attribution, so it requires the emit macros to expand to real work
// — gated on `instrumentation`.
#![deny(unsafe_code)]

use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_trace::{
    current_trace_origin, event, span_enter, span_exit, DevToolsScopeGuard, TestSubscriber,
    TraceKind, TraceOriginScope,
};

// ─── Singleton-worker harness (verbatim idiom: p4_7c_18 / infra_selftest) ────
//
// Routes every closure onto ONE persistent worker thread so the process-global
// `assert_main_thread()` ThreadId pin + the `TRACE_ORIGIN_WINDOW` thread-local
// are coherent across every slot-touch / scope-enter regardless of which libtest
// worker thread called `on_main`.

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Run `f` on the one shared worker thread so `set_subscriber` + `dispatch` +
/// the `TraceOriginScope` / `DevToolsScopeGuard` thread-locals all live on the
/// SAME thread (the §15.2 single-thread contract + the per-thread origin cell).
use openapp_test_worker::on_main;

// Window raw ids used across the file. NonZeroU64 in production — pick small
// distinct non-zero constants so the 0 sentinel (sub-test 4) is unambiguous.
const W1: u64 = 7;
const W2: u64 = 9;
const W3: u64 = 11;

// ─── Sub-test 1: a single scope stamps every record's origin_window ─────────

#[test]
fn scope_stamps_origin_on_events_and_spans() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    on_main(|| {
        let guard = TestSubscriber::install();

        {
            let _origin = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(W1));
            // An event AND a span pair — the EventLog reads both kinds from one
            // ring, so both must carry the origin.
            event!("origin::scope1::ev");
            let s = span_enter!("origin::scope1::span");
            span_exit!(s);
        }

        let sub = guard.subscriber();
        let recs = sub.records();

        let ev = recs
            .iter()
            .find(|r| r.kind == TraceKind::Event && r.name == "origin::scope1::ev")
            .expect("the scoped event was recorded");
        assert_eq!(
            ev.origin_window.raw(),
            W1,
            "an Event emitted inside TraceOriginScope::enter({W1}) must carry \
             origin_window == {W1}; got {}",
            ev.origin_window.raw()
        );

        let span_enter_rec = recs
            .iter()
            .find(|r| r.kind == TraceKind::SpanEnter && r.name == "origin::scope1::span")
            .expect("the scoped span-enter was recorded");
        assert_eq!(
            span_enter_rec.origin_window.raw(),
            W1,
            "a SpanEnter emitted inside TraceOriginScope::enter({W1}) must carry \
             origin_window == {W1}; got {}",
            span_enter_rec.origin_window.raw()
        );
    });
}

// ─── Sub-test 2: different window scopes => different origin_window (N>2) ─────

#[test]
fn distinct_window_scopes_carry_distinct_origins() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    on_main(|| {
        let mut guard = TestSubscriber::install();
        let _ = guard.subscriber_mut().drain();

        // Three SEQUENTIAL (non-nested) window scopes — the multi-window draw
        // loop enters/exits one window's scope per tick, so emits attribute to
        // whichever window is currently ticking.
        {
            let _o = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(W1));
            event!("origin::multi::a");
        }
        {
            let _o = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(W2));
            event!("origin::multi::b");
        }
        {
            let _o = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(W3));
            event!("origin::multi::c");
        }

        let sub = guard.subscriber();
        let recs = sub.records();
        let origin_of = |name: &str| -> u64 {
            recs.iter()
                .find(|r| r.kind == TraceKind::Event && r.name == name)
                .unwrap_or_else(|| panic!("event {name} recorded"))
                .origin_window
                .raw()
        };

        assert_eq!(origin_of("origin::multi::a"), W1, "W1 event stamped {W1}");
        assert_eq!(origin_of("origin::multi::b"), W2, "W2 event stamped {W2}");
        assert_eq!(origin_of("origin::multi::c"), W3, "W3 event stamped {W3}");

        // The whole point of Option B: the three are DISTINCT (no global
        // collision), so the EventLog complement filter can separate them.
        assert_ne!(
            origin_of("origin::multi::a"),
            origin_of("origin::multi::b"),
            "distinct window scopes must produce distinct origins (N-window \
             general — not a hardcoded MAIN)"
        );
        assert_ne!(
            origin_of("origin::multi::b"),
            origin_of("origin::multi::c"),
            "distinct window scopes must produce distinct origins"
        );
    });
}

// ─── Sub-test 3: nested scopes compose — inner drop RESTORES the outer origin ─

#[test]
fn nested_scopes_restore_prev_origin_on_inner_drop() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    on_main(|| {
        let mut guard = TestSubscriber::install();
        let _ = guard.subscriber_mut().drain();

        let outer = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(W1));
        {
            let inner = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(W2));
            event!("origin::nested::inner");
            drop(inner);

            // INNER dropped, OUTER still held → origin must be RESTORED to W1,
            // NOT zeroed. A band-aid that set the cell to 0 on drop would stamp
            // this event 0 and fail.
            event!("origin::nested::after_inner");
        }
        drop(outer);

        let sub = guard.subscriber();
        let recs = sub.records();
        let origin_of = |name: &str| -> u64 {
            recs.iter()
                .find(|r| r.kind == TraceKind::Event && r.name == name)
                .unwrap_or_else(|| panic!("event {name} recorded"))
                .origin_window
                .raw()
        };

        assert_eq!(
            origin_of("origin::nested::inner"),
            W2,
            "an event inside the INNER scope carries the inner window {W2}"
        );
        assert_eq!(
            origin_of("origin::nested::after_inner"),
            W1,
            "after the INNER guard drops but the OUTER ({W1}) is still held, the \
             origin must be RESTORED to {W1} (Drop restores the PREVIOUS origin, \
             not 0 — nested scopes compose)"
        );
    });
}

// ─── Sub-test 4: emit OUTSIDE any scope carries the 0 unattributed sentinel ──

#[test]
fn unscoped_emit_carries_zero_origin_sentinel() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    on_main(|| {
        let mut guard = TestSubscriber::install();
        // Drain any sibling-left records so we read only OUR emit. (We do NOT
        // re-install — installing while quiescent is fine; the point is there is
        // NO TraceOriginScope active when we emit.)
        let _ = guard.subscriber_mut().drain();

        event!("origin::unscoped::ev");

        let sub = guard.subscriber();
        let rec = sub
            .records()
            .into_iter()
            .find(|r| r.kind == TraceKind::Event && r.name == "origin::unscoped::ev")
            .expect("the unscoped event was recorded");
        assert_eq!(
            rec.origin_window.raw(),
            0,
            "an event emitted with NO TraceOriginScope active must carry \
             origin_window == 0 (the unattributed sentinel; WindowId raw is \
             NonZeroU64 so 0 never collides with a real window); got {}",
            rec.origin_window.raw()
        );
    });
}

// ─── Sub-test 5: current_trace_origin() reads the live cell across scopes ─────

#[test]
fn current_trace_origin_tracks_the_live_scope() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    on_main(|| {
        // No subscriber needed: current_trace_origin() reads the thread-local
        // directly. Outside any scope it must be 0.
        assert_eq!(
            current_trace_origin().raw(),
            0,
            "current_trace_origin() is 0 outside any TraceOriginScope"
        );

        let outer = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(W1));
        assert_eq!(
            current_trace_origin().raw(),
            W1,
            "inside enter({W1}), current_trace_origin() == {W1}"
        );
        {
            let inner = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(W2));
            assert_eq!(
                current_trace_origin().raw(),
                W2,
                "inside the nested enter({W2}), current_trace_origin() == {W2}"
            );
            drop(inner);
            assert_eq!(
                current_trace_origin().raw(),
                W1,
                "after the inner guard drops, current_trace_origin() restores to \
                 the outer {W1}"
            );
        }
        drop(outer);
        assert_eq!(
            current_trace_origin().raw(),
            0,
            "after the outermost guard drops, current_trace_origin() returns to 0"
        );
    });
}

// ─── Sub-test 6: DROP-AT-SOURCE PRESERVED — DevToolsScopeGuard still drops ───
//
// The contract FLIP the assignment prose floated (tag-not-drop) is REJECTED by
// the frozen contract. Option B adds ONLY origin attribution; it does NOT
// re-open DevTools self-capture. This pins that origin attribution and the
// suppression scope are INDEPENDENT: a DevToolsScopeGuard held INSIDE a
// TraceOriginScope still DROPS the record at the source (it is ABSENT from the
// ring), exactly as `p4_7c_18_dispatch_drops_while_devtools_scope_held` asserts.

#[test]
fn devtools_scope_still_drops_at_source_even_inside_an_origin_scope() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    on_main(|| {
        let mut guard = TestSubscriber::install();
        let _ = guard.subscriber_mut().drain();

        // An origin scope is active for the WHOLE body (the DevTools window's
        // own tick would enter BOTH its TraceOriginScope and a
        // DevToolsScopeGuard).
        let _origin = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(W1));

        // (a) Outside the suppression scope: a stamped record DOES reach the
        // ring (non-vacuity — proves the ring is wired + the origin is set).
        event!("origin::drop::admitted");

        // (b) Inside a DevToolsScopeGuard: dispatch() must DROP the record at
        // the source — it must NOT appear in the ring, tagged or otherwise.
        {
            let _suppress = DevToolsScopeGuard::new();
            event!("origin::drop::suppressed::a");
            event!("origin::drop::suppressed::b");
        }

        // (c) After the guard drops: emission resumes (scoped, not permanent).
        event!("origin::drop::resumed");

        let sub = guard.subscriber();

        // The admitted + resumed records are present AND carry the origin.
        let admitted = sub
            .records()
            .into_iter()
            .find(|r| r.kind == TraceKind::Event && r.name == "origin::drop::admitted")
            .expect("the pre-suppression event reaches the ring (ring wired)");
        assert_eq!(
            admitted.origin_window.raw(),
            W1,
            "the admitted record carries the active origin {W1}"
        );
        assert_eq!(
            sub.count_events_named("origin::drop::resumed"),
            1,
            "after the DevToolsScopeGuard drops, emission resumes (the post-drop \
             event reaches the ring)"
        );

        // THE CONTRACT-FLIP REJECTION: the suppressed records are ABSENT — NOT
        // admitted-and-tagged. A maker that adopted tag-not-drop (re-opening
        // self-capture) would let these reach the ring and fail here.
        assert_eq!(
            sub.count_events_named("origin::drop::suppressed::a"),
            0,
            "drop-at-source is PRESERVED: a record emitted under a \
             DevToolsScopeGuard must be ABSENT from the ring even when a \
             TraceOriginScope is active — Option B does NOT re-open DevTools \
             self-capture (tag-not-drop is REJECTED)"
        );
        assert_eq!(
            sub.count_events_named("origin::drop::suppressed::b"),
            0,
            "drop-at-source is PRESERVED for every suppressed emit, not just the \
             first"
        );
    });
}
