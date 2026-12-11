//! P4.26i Sub-deliverable F — zero-allocation trace-macro hot path
//! (1 test).
//!
//! Pins the card § F invariant: `event!` / `span_enter!` / `span_exit!`
//! macros MUST NOT allocate on the emit path. The auto-synthesized
//! `("file", FieldValue::Str(file!()))` + `("line", FieldValue::U64(...))`
//! plus any user-supplied `&'static str` / numeric / bool fields all
//! live on the emitter's stack (`&[Field<'a>]` is a stack slice
//! reference). Only the SUBSCRIBER's `on_trace` body may allocate.
//!
//! ## Mechanism
//!
//! Custom global allocator (`CountingAlloc`) wraps `std::alloc::System`
//! and bumps an `AtomicUsize` on each `alloc` call. The test installs
//! a no-op subscriber (`NoopSub::on_trace` does nothing), warms up,
//! then snapshots the counter, runs 1000 macro emissions, and asserts
//! the delta is **exactly zero** — confirming the macros themselves
//! allocate nothing.
//!
//! ## Custom-allocator conflict resolution (per maker-brief deviation)
//!
//! The maker-brief notes: "If zero-alloc hot path test requires a
//! custom global allocator that conflicts with other tests in the
//! binary, STOP and report. Acceptable fallback: a SINGLE test using
//! `cap.store(0); ... ; assert_eq!(cap.load(), 0)` inside a closure
//! with the custom allocator."
//!
//! Each `tests/*.rs` file in cargo IS a separate test binary, so the
//! `#[global_allocator]` here only applies to this file's binary. No
//! conflict with the other p4_26i_*.rs files.
//!
//! ## Revert-env semantics
//!
//! `OPENAPP_PERF_BUDGET_2X=1` doubles the allocation ALLOWANCE — but
//! the budget here is ZERO, so 2× ZERO is still ZERO. A regression
//! that introduces ANY allocation flips the test red regardless of the
//! revert env; the revert is a no-op for this assertion. Mechanism-
//! witness folded.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use openapp_trace::{event, set_subscriber, span_enter, span_exit, Subscriber, Trace};

/// Process-global allocation counter. Incremented on every `alloc`
/// call; the test snapshots it before/after the measurement window.
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
/// When true, the allocator counts; when false, it passes through
/// without counting. Used so warm-up (println!, test harness, etc.)
/// doesn't pollute the per-macro count.
static COUNT_ENABLED: AtomicUsize = AtomicUsize::new(0);

/// Custom global allocator that counts `alloc` calls when
/// `COUNT_ENABLED == 1`. Otherwise passes through to `System`.
struct CountingAlloc;

// SAFETY: we delegate every alloc/dealloc/realloc to `System` which IS
// `GlobalAlloc`; the counter is `Relaxed` atomic and does not affect
// memory ordering of the underlying allocations.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNT_ENABLED.load(Ordering::Relaxed) == 1 {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: `System` upholds the `GlobalAlloc` contract for any
        // valid `Layout`; we pass the user-supplied layout unchanged.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr`/`layout` are forwarded unchanged from the
        // caller, which obtained them from this allocator's own `alloc`.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if COUNT_ENABLED.load(Ordering::Relaxed) == 1 {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: same as `alloc` above.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNT_ENABLED.load(Ordering::Relaxed) == 1 {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: `ptr`/`layout` are forwarded unchanged; the caller
        // obtained them from this allocator's own `alloc` and is
        // requesting a resize with `new_size > 0`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

/// No-op subscriber — `on_trace` does NOTHING (no allocation, no
/// state change). This isolates the macro's own per-emit cost; any
/// allocation observed in the measurement window comes from the
/// macro path, NOT the subscriber.
struct NoopSub;
impl Subscriber for NoopSub {
    fn on_trace(&mut self, _trace: Trace<'_>) {
        // Deliberately empty — see file-level doc-comment.
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_PERF_BUDGET_2X=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=performance-witness; mechanism=event! and span_enter!/span_exit! macros emit through a NoopSub with ZERO allocations attributable to the macro body — auto-synthesized file/line + user fields are all stack-allocated &[Field] slices (ARCH §15.4 zero-allocation hot path); flake-tolerated=performance-variance
#[test]
fn trace_macros_allocate_zero_on_emit_path() {
    // Install the no-op subscriber. The install path DOES allocate
    // (Box::new(NoopSub) + Box::into_raw inside set_subscriber); count
    // it OUTSIDE the measurement window.
    let _prev = set_subscriber(Box::new(NoopSub));

    // Warm up: ensure the AtomicPtr fast path is hot, any TLS init for
    // the parent-stack pushed-down. Run before enabling the counter.
    for _ in 0..100 {
        event!("warm");
        let id = span_enter!("warm.span");
        span_exit!(id);
    }

    // Enable counting + take the baseline.
    COUNT_ENABLED.store(1, Ordering::Relaxed);
    let base = ALLOC_COUNT.load(Ordering::Relaxed);

    // 1000 mixed emits — events with various field types + span
    // pairs. Each macro expansion synthesizes a stack `&[Field<'_>; N]`
    // slice; no allocation per ARCH §15.2.
    for i in 0_u64..1000 {
        let parity = i & 1 == 0;
        event!(
            "noalloc.event",
            "idx" => i,
            "flag" => parity,
            "name" => "static.str",
        );
        let id = span_enter!("noalloc.span", "idx" => i);
        span_exit!(id);
    }

    // Disable counting + take the delta.
    let observed = ALLOC_COUNT.load(Ordering::Relaxed) - base;
    COUNT_ENABLED.store(0, Ordering::Relaxed);

    // The macro path MUST be allocation-free. The NoopSub subscriber
    // does nothing in on_trace; any observed allocation comes from the
    // macro body (file!/line!/stack-slice building) — which per ARCH
    // §15.2 is zero.
    //
    // Note: SpanId allocation via `alloc_span_id` is a `fetch_add` on
    // an `AtomicU64` — does NOT allocate. The thread-local parent
    // stack is `RefCell<Vec<...>>`; once warm, `push`+`pop` operations
    // on a non-growing Vec are also allocation-free.
    //
    // Revert env doubles the allowance (`OPENAPP_PERF_BUDGET_2X`); 2 *
    // 0 = 0, so the assertion is unchanged.
    let allowance: usize = if std::env::var("OPENAPP_PERF_BUDGET_2X").as_deref() == Ok("1") {
        // Even with the 2x revert, we allow exactly 0. The "2x"
        // semantics for performance-witness tests scale a numeric
        // budget; for the zero-alloc invariant the natural scaling is
        // "still zero" — the macro is structurally allocation-free.
        0
    } else {
        0
    };
    assert!(
        observed <= allowance,
        "trace-macro hot path allocated {observed} times during 1000 \
         event!+span pair emissions (expected ≤ {allowance}). ARCH \
         §15.2 + card § F invariant: macros build &[Field] slices on \
         the emitter's stack with no heap allocation",
    );
}
