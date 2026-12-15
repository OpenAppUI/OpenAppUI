//! Phase 0 integration tests for `openapp-trace`.
//!
//! Five tests, names verbatim per the P0.3 card. The verifier greps for
//! each name. Tests are serialized via `SHARED_LOCK` AND dispatched onto a
//! singleton worker thread (`with_main_thread`) because the openapp-trace
//! SAFETY contract requires `set_subscriber` and `dispatch` to run on the
//! same thread (see `subscriber.rs` module-top SAFETY doc; staff
//! adjudication 5 in `docs/build/questions.md`). The libtest harness
//! spawns a fresh OS thread per `#[test]` even with `--test-threads=1`,
//! so without the worker-thread relay each test would trip the
//! `assert_main_thread()` check installed by P0.3-fix1 (now UNCONDITIONAL in
//! both debug and release — audit-2026-06-09 C4 hole #2 fix).
//!
//! P0.3-fix1 also adds one new test
//! (`debug_assert_fires_on_spawned_thread`) that intentionally violates
//! the contract from a `std::thread::spawn` worker; it asserts the cross-
//! thread `assert_main_thread()` panics. Gated `#[cfg(debug_assertions)]` for
//! its in-binary placement, not because the check is debug-only — the release
//! arm is pinned by `tests/release_thread_affinity_enforced.rs`.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use std::sync::{Mutex, OnceLock};
use std::thread;

use openapp_trace::{
    event, set_subscriber, span_enter, span_exit, OwnedFieldValue, Subscriber, TestSubscriber,
    Trace, TraceKind,
};

/// Process-wide lock to serialize tests that share the global subscriber
/// slot. Without this, the cargo test harness's threading would race the
/// install/restore protocol.
fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Run `f` on the singleton worker thread and return its result. Panics
/// from `f` propagate back to the calling thread (so test failures still
/// surface as test failures).
use openapp_test_worker::on_main as with_main_thread;

/// Counts on_trace invocations. Used by `subscriber_replacement_is_atomic`
/// to verify each subscriber receives exactly the events emitted while it
/// was installed.
struct CountingSubscriber {
    count: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl Subscriber for CountingSubscriber {
    fn on_trace(&mut self, _trace: Trace<'_>) {
        self.count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

mod tests {
    use super::*;

    /// Brief #1 / PLAN §8.1 #3 — install A, emit, swap to B mid-stream,
    /// assert no loss/dup at the boundary.
    #[test]
    fn subscriber_replacement_is_atomic() {
        // Mutex poison from another test should not cascade — recover the
        // guard regardless of poison state.
        let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

        let count_a = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count_b = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));

        let count_a_for_worker = std::sync::Arc::clone(&count_a);
        let count_b_for_worker = std::sync::Arc::clone(&count_b);
        with_main_thread(move || {
            // Install A.
            let a = CountingSubscriber {
                count: count_a_for_worker,
            };
            let _prev_a = set_subscriber(Box::new(a));

            // Emit N events while A is installed.
            const N: usize = 7;
            for i in 0..N {
                event!("phase_a", "i" => i as u64);
            }

            // Swap to B mid-stream. The atomic swap returns the previous
            // subscriber; we drop it.
            let b = CountingSubscriber {
                count: count_b_for_worker,
            };
            let _prev_b = set_subscriber(Box::new(b));

            // Emit M events while B is installed.
            const M: usize = 11;
            for i in 0..M {
                event!("phase_b", "i" => i as u64);
            }

            // Restore: install a no-op subscriber so the slot stays
            // consistent for subsequent tests but doesn't continue
            // counting on either A or B.
            struct Null;
            impl Subscriber for Null {
                fn on_trace(&mut self, _: Trace<'_>) {}
            }
            let _ = set_subscriber(Box::new(Null));
        });

        const N: usize = 7;
        const M: usize = 11;
        let final_a = count_a.load(std::sync::atomic::Ordering::Relaxed);
        let final_b = count_b.load(std::sync::atomic::Ordering::Relaxed);

        assert_eq!(
            final_a, N,
            "subscriber A should receive exactly {N} events (got {final_a})",
        );
        assert_eq!(
            final_b, M,
            "subscriber B should receive exactly {M} events (got {final_b})",
        );
    }

    /// Brief #2 / overlaps PLAN §8.1 #1 — `span_enter!` returns a SpanId;
    /// matching `span_exit!` emits a `SpanExit` with the same id.
    #[test]
    fn span_lifecycle_emits_start_and_end() {
        let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

        let (records, id) = with_main_thread(|| {
            let mut installed = TestSubscriber::install();
            let id = span_enter!("frame", "frame_no" => 1_u64);
            span_exit!(id);
            (installed.subscriber_mut().drain(), id)
        });

        // Two records: SpanEnter and SpanExit. Find them.
        let enters: Vec<_> = records
            .iter()
            .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "frame")
            .collect();
        let exits: Vec<_> = records
            .iter()
            .filter(|r| r.kind == TraceKind::SpanExit && r.id == Some(id))
            .collect();

        assert_eq!(
            enters.len(),
            1,
            "expected one frame span_enter, got {enters:?}"
        );
        assert_eq!(
            exits.len(),
            1,
            "expected one matching span_exit, got {exits:?}"
        );
        assert_eq!(
            enters[0].id,
            Some(id),
            "SpanEnter must carry the returned SpanId"
        );
    }

    /// Brief #3 — events emitted inside an open span carry that span as
    /// their parent.
    #[test]
    fn event_carries_span_context_when_inside_span() {
        let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

        let (records, span_id) = with_main_thread(|| {
            let mut installed = TestSubscriber::install();
            let span_id = span_enter!("outer");
            event!("inside", "k" => 1_u64);
            span_exit!(span_id);
            (installed.subscriber_mut().drain(), span_id)
        });

        // Locate the event named "inside".
        let inside: Vec<_> = records
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "inside")
            .collect();
        assert_eq!(
            inside.len(),
            1,
            "expected exactly one 'inside' event, got {inside:?}"
        );
        assert_eq!(
            inside[0].parent,
            Some(span_id),
            "event emitted inside span should carry that span as parent",
        );
    }

    /// Brief #4 — records are captured in emit order. Enter A, event E,
    /// enter B, exit B, exit A — the recorded `kind` sequence must match.
    #[test]
    fn test_subscriber_records_in_emit_order() {
        let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

        let (records, a, b) = with_main_thread(|| {
            let mut installed = TestSubscriber::install();
            let a = span_enter!("A");
            event!("E");
            let b = span_enter!("B");
            span_exit!(b);
            span_exit!(a);
            (installed.subscriber_mut().drain(), a, b)
        });

        // Filter to the records relevant to this test (ignore any unrelated
        // emits from poisoned-state cleanup).
        let relevant: Vec<&openapp_trace::TraceRecord> = records
            .iter()
            .filter(|r| {
                matches!(r.name.as_str(), "A" | "B" | "E") || r.id == Some(a) || r.id == Some(b)
            })
            .collect();

        // Expected sequence:
        //  0: SpanEnter A
        //  1: Event     E   (parent=A)
        //  2: SpanEnter B   (parent=A)
        //  3: SpanExit  B
        //  4: SpanExit  A
        assert!(
            relevant.len() >= 5,
            "expected at least 5 relevant records, got {}: {relevant:?}",
            relevant.len()
        );
        assert_eq!(relevant[0].kind, TraceKind::SpanEnter);
        assert_eq!(relevant[0].name, "A");
        assert_eq!(relevant[1].kind, TraceKind::Event);
        assert_eq!(relevant[1].name, "E");
        assert_eq!(relevant[1].parent, Some(a));
        assert_eq!(relevant[2].kind, TraceKind::SpanEnter);
        assert_eq!(relevant[2].name, "B");
        assert_eq!(relevant[2].parent, Some(a));
        assert_eq!(relevant[3].kind, TraceKind::SpanExit);
        assert_eq!(relevant[3].id, Some(b));
        assert_eq!(relevant[4].kind, TraceKind::SpanExit);
        assert_eq!(relevant[4].id, Some(a));
    }

    /// Brief #5 — the emit macros capture file!() and line!() at the
    /// call site and surface them as fields on the recorded trace.
    #[test]
    fn macro_captures_file_line() {
        let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

        // The literal line of the `event!("foo")` invocation below — must
        // be a `const` so it's evaluated at compile time and is identical
        // whether captured here or inside the worker closure.
        let expected_line: u64 = line!() as u64 + 3;
        let records = with_main_thread(|| {
            let mut installed = TestSubscriber::install();
            event!("foo");
            installed.subscriber_mut().drain()
        });

        let foo: Vec<_> = records
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "foo")
            .collect();
        assert_eq!(
            foo.len(),
            1,
            "expected exactly one 'foo' event, got {foo:?}"
        );

        // The "file" field should match this source file.
        let file_field = foo[0]
            .fields
            .iter()
            .find(|(k, _)| k == "file")
            .expect("event must carry a 'file' field");
        match &file_field.1 {
            OwnedFieldValue::Str(s) => {
                assert!(
                    s.ends_with("trace_tests.rs"),
                    "file field should end with 'trace_tests.rs', got {s:?}",
                );
            }
            other => panic!("file field should be Str, got {other:?}"),
        }

        // The "line" field must match the call-site line number.
        let line_field = foo[0]
            .fields
            .iter()
            .find(|(k, _)| k == "line")
            .expect("event must carry a 'line' field");
        match &line_field.1 {
            OwnedFieldValue::U64(n) => {
                assert_eq!(
                    *n, expected_line,
                    "line field should match call-site line ({expected_line}), got {n}",
                );
            }
            other => panic!("line field should be U64, got {other:?}"),
        }
    }

    /// P0.3-fix1 — the `assert_main_thread()` check fires when
    /// `set_subscriber` is invoked from a thread other than the one that
    /// originally accessed the slot.
    ///
    /// NOTE: `assert_main_thread()` is now UNCONDITIONAL (debug AND release)
    /// as of the audit-2026-06-09 C4 hole #2 fix — a cross-thread touch
    /// panics in both profiles, not just debug. This test stays
    /// `#[cfg(debug_assertions)]`-gated only because it shares this binary
    /// with sibling slot tests and runs under the default debug invocation;
    /// the RELEASE enforcement is pinned by the dedicated single-`#[test]`
    /// witness `tests/release_thread_affinity_enforced.rs` (which runs the
    /// same cross-thread panic under `--release`). Do NOT read this gate as
    /// "release optimizes the check away" — it no longer does.
    ///
    /// Strategy: prime the sentinel by running a `set_subscriber` on the
    /// worker (sets the singleton `MAIN` ThreadId). Then spawn a
    /// brand-new thread and call `set_subscriber` from there; the spawn
    /// thread's `ThreadId` differs, so the debug-assert must panic. We
    /// observe the panic via `JoinHandle::join`.
    #[cfg(debug_assertions)]
    #[test]
    fn debug_assert_fires_on_spawned_thread() {
        let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

        // Prime the sentinel from the worker thread. Any `set_subscriber`
        // call would do; install a no-op so we don't disturb other
        // tests' expectations.
        with_main_thread(|| {
            struct Null;
            impl Subscriber for Null {
                fn on_trace(&mut self, _: Trace<'_>) {}
            }
            let _ = set_subscriber(Box::new(Null));
        });

        // Spawn a fresh thread and call `set_subscriber` from it. The
        // sentinel was primed with the WORKER thread's id, so this
        // call's `ThreadId` differs and the (unconditional) `assert_eq!`
        // must panic.
        let join = thread::spawn(|| {
            struct Null;
            impl Subscriber for Null {
                fn on_trace(&mut self, _: Trace<'_>) {}
            }
            let _ = set_subscriber(Box::new(Null));
        });
        let result = join.join();
        assert!(
            result.is_err(),
            "expected set_subscriber on a spawned thread to panic, but it returned {result:?}",
        );

        // Re-establish a clean subscriber on the worker thread so any
        // later test starts from a well-known state.
        with_main_thread(|| {
            struct Null;
            impl Subscriber for Null {
                fn on_trace(&mut self, _: Trace<'_>) {}
            }
            let _ = set_subscriber(Box::new(Null));
        });
    }

    /// ARCHITECTURE.md §15.2.1 — the `TestSubscriber` query helpers are the
    /// committed test-author API with documented semantics. Drive them
    /// DIRECTLY (not the hand-rolled `records.iter().filter(...)` the other
    /// tests use) against a known trace so a perturbation of any helper body
    /// fails here:
    ///
    /// - `count_spans_named` counts `SpanEnter` records by name (filtering on
    ///   `SpanExit` instead returns 0 — `SpanExit` records carry an empty
    ///   name — breaking the off-by-kind perturbation).
    /// - `count_named` counts ALL records by name; `SpanExit` has an empty
    ///   name, so a span's enter+exit yields exactly one name match.
    /// - `find(name, constraints)` matches name AND **all** field
    ///   constraints (a `.any`/OR perturbation makes the unmet-extra-field
    ///   case return a hit).
    /// - `is_ancestor` walks the descendant's inner-to-outer parent_chain
    ///   (directional; an always-true perturbation fails the negative cases).
    /// - `parent_chain` returns inner-to-outer; `children_of` returns
    ///   `SpanEnter` records whose parent == the given id.
    #[test]
    fn query_helpers_semantics() {
        let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

        // Run the whole probe on the worker thread: install a TestSubscriber,
        // emit a known trace, and drive the query helpers DIRECTLY against the
        // live subscriber (not a drained Vec). All helper calls and assertions
        // happen inside the closure so the `InstalledTestSubscriber` guard is
        // both created and dropped on the worker thread (the thread-affinity
        // contract requires set_subscriber to run on the install thread).
        with_main_thread(|| {
            let installed = TestSubscriber::install();

            // frame { child {} }  — child nested under frame.
            let frame_id = span_enter!("frame");
            let child_id = span_enter!("child");
            span_exit!(child_id);
            span_exit!(frame_id);

            // An unrelated top-level span (no relation to frame/child).
            let unrelated_id = span_enter!("unrelated");
            span_exit!(unrelated_id);

            // Two "e" events with distinct "k" field values.
            event!("e", "k" => 1_u64);
            event!("e", "k" => 2_u64);

            let sub = installed.subscriber();

            // count_spans_named: one SpanEnter named "frame". The off-by-kind
            // perturbation (filter SpanExit) returns 0 because SpanExit
            // records carry an empty name.
            assert_eq!(
                sub.count_spans_named("frame"),
                1,
                "count_spans_named must count the single SpanEnter named 'frame'"
            );
            // count_named over the SAME records: "frame" matches only its
            // SpanEnter (the SpanExit name is empty), so exactly one.
            assert_eq!(
                sub.count_named("frame"),
                1,
                "count_named('frame') matches only the SpanEnter — SpanExit name is empty"
            );

            // find ANDs the field constraints. k=1 matches one event.
            assert_eq!(
                sub.find("e", &[("k", OwnedFieldValue::U64(1))]).len(),
                1,
                "find must match the single 'e' event with k=1"
            );
            // An additional UNMET constraint must exclude the record (AND, not
            // OR). The `.any`/OR perturbation returns 1 here and fails.
            assert_eq!(
                sub.find(
                    "e",
                    &[
                        ("k", OwnedFieldValue::U64(1)),
                        ("missing", OwnedFieldValue::U64(9)),
                    ],
                )
                .len(),
                0,
                "find ANDs constraints — an unmet extra constraint excludes the record"
            );

            // is_ancestor is directional: it walks the DESCENDANT's
            // parent_chain.
            assert!(
                sub.is_ancestor(frame_id, child_id),
                "frame is an ancestor of child"
            );
            assert!(
                !sub.is_ancestor(child_id, frame_id),
                "is_ancestor is directional — child is NOT an ancestor of frame"
            );
            assert!(
                !sub.is_ancestor(unrelated_id, child_id),
                "an unrelated span is not on child's parent chain"
            );

            // parent_chain returns inner-to-outer: child first.
            let chain = sub.parent_chain(child_id);
            assert_eq!(
                chain.first().expect("parent_chain non-empty").name,
                "child",
                "parent_chain is inner-to-outer — the queried span comes first"
            );

            // children_of: frame has exactly one child (the 'child' span).
            assert_eq!(
                sub.children_of(frame_id).len(),
                1,
                "children_of(frame) returns the single nested 'child' SpanEnter"
            );

            // `installed` drops here, on the worker thread, restoring the
            // prior subscriber per the thread-affinity contract.
        });
    }
}
