//! Ambient per-window **reactive-rebuild queue scope** (reactive-swap-prod-fix,
//! Option A).
//!
//! # Why this exists
//!
//! Every reactive-swap node (`Dynamic`/`CrossFade`/`ForEach`) owns a `trigger`
//! effect that pushes its `self_id` onto the OWNING window's
//! `Runtime.reactive_rebuild_queue` when its key signal changes. The per-frame
//! `Runtime::drain_reactive_rebuilds` consumes that queue and runs each node's
//! `Rebuildable::rebuild`. The trigger is installed by the node's inherent
//! `finalize(queue)` — but historically `finalize` had ZERO production callers
//! (every `.finalize(` site was a test), so on a real mount the trigger was
//! never installed, the queue stayed empty, and the subtree was FROZEN on its
//! initial arm (the P0 "reactive swap dead in production" bug).
//!
//! # The mechanism
//!
//! This module holds a thread-local STACK of `reactive_rebuild_queue` handles —
//! byte-for-byte the shape of the three scopes already live (`window_size` /
//! `timer` / `animation`, see [`crate::window_size`]). A window pushes its own
//! queue with [`with_reactive_queue_scope`] around every place its tree is built
//! or rebuilt:
//!
//!   - `Runtime::scope_run` (the per-window body factory build),
//!   - the MAIN-window mount + the per-window-factory mount in `app.rs`
//!     (around the raw `insert_dyn`), and
//!   - the rebuild-dispatch wrap in `Runtime::dispatch_rebuild` (so nodes built
//!     DURING a swap — nested `dynamic`/`for_each` rows — also self-install).
//!
//! `WidgetArena::insert_dyn`, after binding the new widget's id, reads
//! [`current_reactive_queue`] and — if a queue is on the stack — discovers the
//! widget as a reactive node via the already-first-class `as_rebuildable()` and
//! installs its trigger (`Rebuildable::install_reactive_trigger`). Because the
//! scope is live across EVERY `insert_dyn` while a window's tree is built/rebuilt,
//! every reactive node self-installs — initial, nested-on-swap, `for_each` row —
//! recursively, with no per-node special-casing and no `__` hook.
//!
//! # Multi-window correctness
//!
//! Each `Runtime` owns its OWN `reactive_rebuild_queue` `Rc` (one per
//! `Runtime::new`). `WidgetId` is PER-ARENA (both windows mint `WidgetId(1)`),
//! but a node captures whichever window's queue is on top of the stack at its
//! insert — so window A's node pushes onto A's queue, drained only by A's `tick`
//! against A's arena. The stack partitions correctness per-window for free; no
//! global `WidgetId`-keyed sink is needed (and none would be correct).

use openapp_geo::WidgetId;
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    /// Per-thread STACK of per-window `reactive_rebuild_queue` handles.
    /// `Runtime::scope_run` / the `app.rs` mount sites / the dispatch-rebuild
    /// wrap push (RAII) on entry and pop on exit. `current_reactive_queue()`
    /// reads the top to capture the active window's queue at an `insert_dyn`.
    /// Mirrors `WINDOW_SIZE_SCOPE_STACK` (window_size.rs) — but the element is an
    /// `Rc<RefCell<Vec<WidgetId>>>` (the queue is a shared, not `Copy`, handle).
    static REACTIVE_QUEUE_SCOPE_STACK: crate::scope_stack::ScopeStack<Rc<RefCell<Vec<WidgetId>>>> = const { crate::scope_stack::ScopeStack::new() };
}

type ReactiveStack = crate::scope_stack::ScopeStack<Rc<RefCell<Vec<WidgetId>>>>;

// Keep the TLS accessor in the framework even when app types monomorphize scope entry.
#[cfg_attr(debug_assertions, inline(never))]
fn with_reactive_stack(f: &mut dyn FnMut(&ReactiveStack)) {
    REACTIVE_QUEUE_SCOPE_STACK.with(f);
}

/// Push `queue` and run `f` (RAII pop on return AND panic unwind, so the stack
/// never leaks). Mirrors [`crate::window_size::with_window_size_scope`]. Takes
/// `&Rc<...>` for call-site symmetry with the sibling scopes; clones the cheap
/// `Rc` handle onto the stack.
pub(crate) fn with_reactive_queue_scope<R>(
    queue: &Rc<RefCell<Vec<WidgetId>>>,
    f: impl FnOnce() -> R,
) -> R {
    crate::scope_stack::ScopeStack::run_with(with_reactive_stack, Rc::clone(queue), f)
}

/// The reactive-rebuild queue on top of this thread's stack at this insert, if
/// any. `None` outside any `with_reactive_queue_scope` (e.g. a bare-node insert
/// in a unit test that builds outside a mount/rebuild scope) — in which case the
/// `insert_dyn` install step is a no-op and the node stays inert until a manual
/// `finalize`. Mirrors [`crate::window_size::current_window_size`].
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn current_reactive_queue() -> Option<Rc<RefCell<Vec<WidgetId>>>> {
    REACTIVE_QUEUE_SCOPE_STACK.with(|stack| stack.top())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ARM 6 — **RAII control**: `current_reactive_queue()` must be `None` after
    /// `with_reactive_queue_scope` returns NORMALLY and after a PANIC inside the
    /// closure (the `Pop` guard pops on unwind). Pure TLS push/pop — no runtime,
    /// no main-thread affinity — so it is safe as a lib unit test.
    ///
    /// Band-aid-immune: it asserts the stack TOP transitions
    /// (None → Some(same-Rc) → None) through the public-to-the-crate scope API,
    /// not "the function exists". Dropping the RAII `Pop` (or the
    /// `catch_unwind` re-pop on panic) leaves the stack non-empty after the
    /// panic arm → this re-REDs.
    ///
    /// DO NOT delete / `#[ignore]` / weaken / invert.
    #[test]
    fn seam_react_queue_scope_raii() {
        // Pre-condition: a fresh thread (cargo test's per-test thread) starts
        // with an empty stack.
        assert!(
            current_reactive_queue().is_none(),
            "stack must start empty on a fresh thread"
        );

        let q: Rc<RefCell<Vec<WidgetId>>> = Rc::new(RefCell::new(Vec::new()));

        // ── Normal return: scope pushes, body sees the top, scope pops. ──────
        let saw_inside = with_reactive_queue_scope(&q, || {
            let top = current_reactive_queue().expect("a queue is on the stack inside the scope");
            // The top must be the SAME cell we pushed (Rc identity).
            Rc::ptr_eq(&top, &q)
        });
        assert!(
            saw_inside,
            "the scope's body must see the pushed queue on top"
        );
        assert!(
            current_reactive_queue().is_none(),
            "the stack must be empty again after a NORMAL return (RAII pop)"
        );

        // ── Nesting: an inner scope shadows the outer; pop restores the outer. ─
        let q2: Rc<RefCell<Vec<WidgetId>>> = Rc::new(RefCell::new(Vec::new()));
        with_reactive_queue_scope(&q, || {
            with_reactive_queue_scope(&q2, || {
                let top = current_reactive_queue().expect("inner top present");
                assert!(Rc::ptr_eq(&top, &q2), "inner scope's queue is on top");
            });
            let top = current_reactive_queue().expect("outer top restored after inner pop");
            assert!(
                Rc::ptr_eq(&top, &q),
                "popping the inner scope restores the outer queue"
            );
        });
        assert!(current_reactive_queue().is_none(), "both scopes popped");

        // ── Panic unwind: the RAII `Pop` must still pop. ────────────────────
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            with_reactive_queue_scope(&q, || {
                // The queue is on the stack right up to the panic.
                assert!(current_reactive_queue().is_some());
                panic!("boom inside scope");
            });
        }))
        .is_err();
        assert!(panicked, "the closure must have panicked (sanity)");
        assert!(
            current_reactive_queue().is_none(),
            "the stack must be empty after a PANIC inside the scope — the RAII Pop \
             guard pops on unwind. A non-RAII push/pop would leak the entry here."
        );
    }
}
