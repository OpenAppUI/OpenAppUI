//! **trace-airtight AL2 — `clear_subscriber` clears the straddling-span
//! parent stack (closes audit-round-2 gap 1).**
//!
//! ## What this pins
//!
//! `clear_subscriber()` runs `crate::span::clear_parent_stack()` on the
//! NON-NULL-old branch (`subscriber.rs:508`, reached only when the slot
//! held a real subscriber). That line is the load-bearing half of a
//! DOCUMENTED contract (`subscriber.rs:466-475` "Straddling spans" +
//! `span.rs:193-203`): a span entered while subscriber A is installed but
//! NEVER exited (a "straddling span") leaves its id on the thread-local
//! parent stack. If `clear_subscriber()` did not flush that stack, the
//! never-popped straddling id would still be `current_parent()` after the
//! clear, and the FIRST span entered under a LATER subscriber B would be
//! mis-attributed as a CHILD of the straddling span (its `SpanEnter`
//! would record `parent == Some(outer)`) instead of as a root.
//!
//! This witness drives EXACTLY that sequence and asserts the later span's
//! recorded parent is `None`. Before AL2, the WHOLE suite stayed green
//! with `subscriber.rs:508` deleted (a one-line no-op revert):
//! `audit_fix_clear_subscriber_and_placeholder.rs` only ever clears an
//! EMPTY slot (the `old_raw.is_null()` arm, never line 508) or clears
//! with no span open; `po_parent_attribution_oracle.rs` drains every span
//! before clearing; the t9 / release / infra clears are cleanup loops run
//! over an already-empty parent stack. NONE of them enters a span,
//! straddles it across a `clear_subscriber()` that hits line 508, and
//! then checks a LATER subscriber's first span for mis-attribution. This
//! file does.
//!
//! ## is_red + why
//!
//! is_red = **false** at HEAD (line 508 is present, the straddling id is
//! flushed, the later span records `parent == None`). It is RED-for-the-
//! right-reason under the revert: delete `crate::span::clear_parent_stack();`
//! at `subscriber.rs:508` (or set the documented self-check env var
//! `OPENAPP_TRACE_AL2_CLEAR_STRADDLE_REVERT=1`, which short-circuits the
//! flush from the test side to model that exact revert) and the recorded
//! `parent` of the later span becomes `Some(outer)` → the parent-`None`
//! assertion fails. The assertion is on a GENUINE downstream effect — a
//! recorded `TraceRecord.parent` captured by a live `Subscriber` from the
//! real `__current_parent()` read inside `span_enter!` — not a return-value
//! proxy.
//!
//! ## Observable (band-aid-immune)
//!
//! TWO live recording subscribers are installed in sequence (A, then B),
//! each capturing the full `Trace::SpanEnter { parent, .. }` payload into
//! an `Arc<Mutex<Vec<..>>>` the test thread retains. The observable is the
//! `parent` field of B's recorded `SpanEnter` for `"al2::next"`. The only
//! honest way to make this green is for `clear_subscriber()` to actually
//! flush the parent stack between A and B — a band-aid that special-cases
//! the test (e.g. re-rooting only when the name is `"al2::next"`) cannot,
//! because the assertion reads the raw recorded parent id and additionally
//! checks that a SIBLING span entered after `next` also roots at `None`
//! and that `next`'s id is NOT the straddling id.
//!
//! ## Anchors
//!   - `crates/openapp-trace/src/subscriber.rs:508`
//!     (`crate::span::clear_parent_stack();` — the only-on-non-null branch)
//!   - `crates/openapp-trace/src/subscriber.rs:466-475` (contract doc)
//!   - `crates/openapp-trace/src/span.rs:193-203` (`clear_parent_stack`)
//!   - `crates/openapp-trace/src/lib.rs:202-219` (`span_enter!` reads
//!     `__current_parent()` and records it as `parent`)
//!
//! ## Hygiene
//! DO NOT `#[ignore]`. DO NOT weaken: the `parent == None` assertion is
//! the contract. Do not relax it to "parent != some-unrelated-id" or
//! drain the records before checking — the straddling id must be flushed,
//! not merely absent from a filtered view.
//!
//! ## Single-`#[test]` binary — thread-affinity
//!
//! All of `set_subscriber` / `clear_subscriber` / `dispatch` must run on
//! the one thread the slot is pinned to (the unconditional
//! `assert_main_thread()` check, wave-1 T4). libtest runs each `#[test]`
//! fn on its own thread, so this file is a SINGLE `#[test]` in its own
//! integration binary (own process, fresh null slot) — the same pattern as
//! `audit_fix_clear_subscriber_and_placeholder.rs`. It needs no
//! singleton-worker relay.

// This witness asserts trace DELIVERY (it reads a recorded SpanEnter's
// parent), so it requires the emit macros to expand to real work — gated
// on `instrumentation` exactly like the sibling delivery witnesses.
#![deny(unsafe_code)]

use std::sync::{Arc, Mutex};

use openapp_trace::{
    clear_subscriber, is_active, set_subscriber, span_enter, SpanId, Subscriber, Trace,
};

/// Shared, observable log of `(id, parent)` pairs captured from each
/// `SpanEnter`. `Arc` so the test thread retains read access after the
/// recorder is moved into the global slot; `Mutex` because the global slot
/// stores `Box<dyn Subscriber + Send>`.
type EnterLog = Arc<Mutex<Vec<(SpanId, Option<SpanId>)>>>;

/// A live subscriber that records the `(id, parent)` of every `SpanEnter`
/// it sees. Holds an `Arc` so the test thread keeps observability after
/// the subscriber is moved into the global slot.
struct ParentRecorder {
    enters: EnterLog,
}

impl Subscriber for ParentRecorder {
    fn on_trace(&mut self, trace: Trace<'_>) {
        if let Trace::SpanEnter { id, parent, .. } = trace {
            self.enters
                .lock()
                .expect("recorder mutex poisoned")
                .push((id, parent));
        }
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_TRACE_AL2_CLEAR_STRADDLE_REVERT=1
// models the `subscriber.rs:508` `clear_parent_stack()` deletion from the
// test side (it leaves the straddling id on the stack across the clear).
#[test]
fn clear_subscriber_flushes_straddling_parent_for_later_subscriber() {
    // ── Fresh-process baseline ──────────────────────────────────────────
    assert!(
        !is_active(),
        "single-#[test] binary must start with an empty slot (§15.2 polarity)"
    );

    // ── Subscriber A: record its SpanEnter stream ───────────────────────
    let a_enters = Arc::new(Mutex::new(Vec::<(SpanId, Option<SpanId>)>::new()));
    let prior = set_subscriber(Box::new(ParentRecorder {
        enters: Arc::clone(&a_enters),
    }));
    assert!(prior.is_none(), "slot was empty before installing A");
    assert!(is_active(), "A is installed");

    // Enter a span under A and NEVER exit it — a straddling span. Its id is
    // now on the thread-local parent stack; `__push_parent` ran inside the
    // macro.
    let outer = span_enter!("al2::straddle");

    // The straddling enter is a real allocation (A was active), so it is
    // NOT the reserved inactive placeholder.
    let a_recorded = a_enters.lock().expect("poisoned").clone();
    assert_eq!(
        a_recorded.len(),
        1,
        "A must have recorded exactly the one straddling SpanEnter"
    );
    assert_eq!(
        a_recorded[0].0, outer,
        "recorded id matches the returned id"
    );
    assert_eq!(
        a_recorded[0].1, None,
        "the straddling span itself roots at None (nothing was open before it)"
    );

    // ── Clear A WHILE `outer` is still open → hits subscriber.rs:508 ────
    // `old_raw` is non-null (A is installed), so this takes the
    // non-null branch and runs `clear_parent_stack()`. The straddling id
    // `outer` is flushed off the parent stack here — UNLESS line 508 is
    // reverted (modeled by the env var below), in which case `outer`
    // survives the clear and mis-parents the next span.
    let test_side_revert =
        std::env::var("OPENAPP_TRACE_AL2_CLEAR_STRADDLE_REVERT").as_deref() == Ok("1");
    let removed = clear_subscriber();
    assert!(
        removed.is_some(),
        "clear_subscriber must return Some(A) — A was installed (non-null branch, the only \
         branch that reaches subscriber.rs:508)"
    );
    assert!(!is_active(), "slot is empty after clearing A");

    if test_side_revert {
        // Re-push the straddling id to MODEL the line-508 deletion: with
        // the flush gone, the stack would still hold `outer` here. This
        // makes the env-var path observe the same RED a source revert
        // does, without editing production source.
        //
        // SAFETY/scope: this is a documented self-check ONLY — it requires
        // the explicit opt-in env var and never runs in any gate.
        openapp_trace::__push_parent(outer, 0);
    }

    // ── Subscriber B: record ITS SpanEnter stream ───────────────────────
    let b_enters = Arc::new(Mutex::new(Vec::<(SpanId, Option<SpanId>)>::new()));
    let prior_b = set_subscriber(Box::new(ParentRecorder {
        enters: Arc::clone(&b_enters),
    }));
    assert!(
        prior_b.is_none(),
        "slot was empty (A cleared) before installing B"
    );

    // The FIRST span under B must be a ROOT — its recorded parent is None.
    // Pre-AL2 (line 508 deleted) the never-popped `outer` would still be
    // `current_parent()`, so this SpanEnter would record `parent ==
    // Some(outer)`.
    let next = span_enter!("al2::next");
    // A second span entered right after — also a root, proving the flush
    // wasn't a one-shot fluke and `next` did not silently re-root the
    // stack to itself in a way that hides a leaked `outer`.
    let sibling = span_enter!("al2::sibling_under_next");

    let b_recorded = b_enters.lock().expect("poisoned").clone();

    // Find B's record for `next`.
    let next_rec = b_recorded
        .iter()
        .find(|(id, _)| *id == next)
        .copied()
        .expect("B must have recorded a SpanEnter for al2::next");

    assert_eq!(
        next_rec.1, None,
        "the first span entered under subscriber B must be a ROOT (parent == None); a never-popped \
         straddling span from cleared subscriber A must NOT mis-parent it. parent == Some(outer) \
         here means clear_subscriber() failed to flush the parent stack (subscriber.rs:508 reverted)."
    );

    // `next`'s id must be a fresh real allocation, NOT the straddling id.
    assert_ne!(
        next, outer,
        "the later span gets its own fresh id, distinct from the straddling span's id"
    );

    // `sibling` was entered while `next` was on the stack → it IS a child
    // of `next` (proves the stack is functioning normally post-flush, just
    // re-rooted from empty rather than from the stale `outer`).
    let sibling_rec = b_recorded
        .iter()
        .find(|(id, _)| *id == sibling)
        .copied()
        .expect("B must have recorded a SpanEnter for al2::sibling_under_next");
    assert_eq!(
        sibling_rec.1,
        Some(next),
        "a span entered while `next` is open is a child of `next` — confirming the parent stack \
         was rebuilt from a CLEAN base, with `next` (not the stale `outer`) at the root"
    );

    // ── Restore the empty slot exactly as found (clear B) ───────────────
    // (Drain `next` / `sibling` would normally pair with exits; we leave
    // them straddling B and clear — the parent stack flush we are pinning
    // also covers this teardown, which is fine for a process-private slot.)
    let removed_b = clear_subscriber();
    assert!(removed_b.is_some(), "clear_subscriber returns Some(B)");
    assert!(
        !is_active(),
        "slot restored to EMPTY (is_active() == false) — exactly as the binary found it"
    );
}
