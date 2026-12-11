//! Ambient build-arena construction context — the **5th thread-local scope**.
//!
//! The construction model (ambient build-cx, ids-not-values) makes
//! the per-window arena the LIVE construction context: a per-thread STACK of
//! `Rc<RefCell<WidgetArena>>` handles is published during widget construction, so
//! a leaf constructor run mid-build self-inserts through the
//! [`WidgetArena::insert_dyn`] funnel and returns a typed [`Child`] id, and a
//! wrapper stores child ids in place of by-value children.
//!
//! # A 5th sibling of four already-proven scopes
//!
//! This is **not new machinery** — it is a structural mirror of the proven
//! `reactive_queue.rs` TLS-stack template, a sibling of the four scopes already
//! nested three times over (`reactive_queue` / `window_size` / `timer` /
//! `animation`, at `Runtime::scope_run` / `insert_dyn_scoped` /
//! `dispatch_rebuild`). The only change from the `reactive_queue.rs` template is
//! the stack element type: `Rc<RefCell<Vec<WidgetId>>>` (the reactive queue)
//! becomes `Rc<RefCell<WidgetArena>>` (the build arena). Zero `unsafe` — the
//! `arena_context.rs` `*mut WidgetArena` marker seam is superseded (AC#18: the
//! workspace unsafe-cap is why the pointer-bearing form stayed inert; this module
//! uses the 0-unsafe `Rc<RefCell>` handle instead).
//!
//! # Fully wired
//!
//! `Runtime.arena` lives behind `Rc<RefCell<WidgetArena>>` and this
//! scope is pushed at every construction seam: `Runtime::scope_run` /
//! `insert_dyn_scoped` / `dispatch_rebuild` / `dispatch_event` and the
//! `WidgetApp::new` / `set_body` build-closure mounts. Construction is
//! SESSION-ONLY: an adoption boundary observing NO ambient cx
//! panics; [`detached_build`] is the standalone-construction hatch and
//! [`paint_build`] the paint-transient hatch.
//!
//! # Public surface
//!
//! [`with_build_arena_scope`] / [`current_build_arena`] / [`detached_build`] /
//! [`paint_build`] / [`Child`] stay `pub`: the downstream
//! `openapp-widgets` adoption primitives read `current_build_arena`, and the
//! test corpus establishes sessions via `with_build_arena_scope` (bare-arena
//! mounts) + the two hatches — `pub(crate)` does not compile for any of them.
//!
//! # Borrow discipline
//!
//! The stack element is a cheap `Rc` clone; **no caller may hold a `borrow_mut()`
//! of the published arena across a closure that self-inserts** (drain-to-local,
//! separate-statements — the RebuildCtx G1 discipline). Each self-insert takes its
//! OWN scoped `borrow_mut()`, released before the next. A held outer
//! borrow panics (`BorrowMutError`); the scoped-borrow discipline holds,
//! including nested self-inserts, and the insert funnel releases and
//! re-scopes the borrow around the insert-time realize hook.

use crate::arena::WidgetArena;
use openapp_geo::WidgetId;
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    /// Per-thread STACK of build-arena handles. [`with_build_arena_scope`]
    /// pushes (RAII) on entry and pops on exit; [`current_build_arena`] reads
    /// the top to give a constructor the active window's arena. Mirrors
    /// `REACTIVE_QUEUE_SCOPE_STACK` (`reactive_queue.rs`) — the element is an
    /// `Rc<RefCell<WidgetArena>>` (a shared, not `Copy`, handle).
    static BUILD_ARENA_SCOPE_STACK: crate::scope_stack::ScopeStack<Rc<RefCell<WidgetArena>>> = const { crate::scope_stack::ScopeStack::new() };
}

type BuildStack = crate::scope_stack::ScopeStack<Rc<RefCell<WidgetArena>>>;

// Keep the TLS accessor in the framework even when app types monomorphize scope entry.
#[cfg_attr(debug_assertions, inline(never))]
fn with_build_stack(f: &mut dyn FnMut(&BuildStack)) {
    BUILD_ARENA_SCOPE_STACK.with(f);
}

/// Typed child id — the type-discipline layer on top of the ambient build-cx.
///
/// A leaf constructor that self-inserts through the [`WidgetArena::insert_dyn`]
/// funnel returns a `Child`; a wrapper stores `Child`s in place of by-value
/// children: `pub struct Child(WidgetId);`.
///
/// **Production surface.** `Child` is THE construction-primitive return
/// (the BadgedWidget drain in `openapp-widgets/src/badge.rs` stores its inner
/// as a `Child`): a child adopted while a build cx is live
/// (`current_build_arena()` = `Some`) is inserted at construction and carried
/// as a `Child`, and wrappers that keep a value-box fallback (Dialog, among
/// others) store `Child`s next to their value-box fallback slots. Convert
/// with [`Child::id`] / `WidgetId::from`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Child(WidgetId);

impl Child {
    /// Carry the arena id of an adopted child.
    pub const fn new(id: WidgetId) -> Self {
        Self(id)
    }

    /// The canonical arena [`WidgetId`] this `Child` carries.
    pub const fn id(self) -> WidgetId {
        self.0
    }
}

impl From<Child> for WidgetId {
    fn from(child: Child) -> WidgetId {
        child.0
    }
}

/// Push `arena` and run `f` (RAII pop on return AND panic unwind, so the stack
/// never leaks). Mirrors `reactive_queue::with_reactive_queue_scope`. Takes
/// `&Rc<...>` for call-site symmetry with the sibling scopes; clones the cheap
/// `Rc` handle onto the stack.
///
/// `pub`: the test corpus establishes sessions over
/// bare test-owned arenas through this entry (the "bare-`WidgetArena`
/// mount" idiom), so it is genuine cross-crate public surface.
pub fn with_build_arena_scope<R>(arena: &Rc<RefCell<WidgetArena>>, f: impl FnOnce() -> R) -> R {
    crate::scope_stack::ScopeStack::run_with(with_build_stack, Rc::clone(arena), f)
}

/// The build arena on top of this thread's stack, if any. `None` outside any
/// [`with_build_arena_scope`] — an adoption boundary
/// observing `None` PANICS (construction is session-only); a cx that
/// is present but NOT borrowable (the in-funnel / [`paint_build`]
/// shape) takes the value-box pending path. Mirrors
/// `reactive_queue::current_reactive_queue`.
#[cfg_attr(debug_assertions, inline(never))]
pub fn current_build_arena() -> Option<Rc<RefCell<WidgetArena>>> {
    BUILD_ARENA_SCOPE_STACK.with(|stack| stack.top())
}

/// The RAW address of the build arena on top of this thread's stack, if any,
/// WITHOUT cloning the `Rc` or `borrow()`-ing the cell.
///
/// [`WidgetArena::insert_dyn`] compares this against its own `&mut self` address
/// to assert the funnel target IS the ambient construction context — the
/// wrong-arena-insert misuse guard (see that method). A pointer read via
/// [`RefCell::as_ptr`] takes no borrow, so it is sound even while the ambient
/// cell is already `borrow_mut()`-held by an in-funnel drain
/// — exactly the state the correct in-funnel path is in. `pub(crate)`: the guard
/// is an `openapp-widget`-internal invariant, not cross-crate surface, and it
/// hands back a bare pointer only ever used for an equality compare (never a
/// deref — the `#![forbid(unsafe_code)]` cap is untouched).
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn current_build_arena_ptr() -> Option<*const WidgetArena> {
    BUILD_ARENA_SCOPE_STACK
        .with(|stack| stack.with_top(|top| top.map(|rc| rc.as_ptr() as *const WidgetArena)))
}

/// Run `f` under a THROWAWAY build-arena scope — the standalone-construction
/// escape hatch (a structural mirror of `LayoutCtx::with_detached`).
///
/// Installs a fresh throwaway [`WidgetArena`] as the ambient cx, runs `f`
/// (self-inserting constructors insert into the throwaway arena), and pops. The
/// resulting ids are valid only within the throwaway arena; callers that need the
/// widget in a real tree re-mount via the normal seam. The escape hatch is
/// adopted at the standalone-construction sites and is the SOLE such path,
/// since construction outside a session panics.
pub fn detached_build<R>(f: impl FnOnce() -> R) -> R {
    let throwaway = Rc::new(RefCell::new(WidgetArena::detached_build_arena()));
    with_build_arena_scope(&throwaway, f)
}

/// Run `f` under a PENDING-MODE detached build session — the sanctioned
/// construction path for **paint-time transients** (it takes the value-box
/// path — never panics).
///
/// Like [`detached_build`], this installs a throwaway arena as the ambient cx
/// (so the outside-a-session panic does NOT fire), but it HOLDS the
/// throwaway arena's `borrow_mut` guard for the session's duration — exactly
/// the in-funnel shape — so every adoption's `try_borrow_mut()`
/// fails and the child takes the VALUE-BOX pending path instead of
/// self-inserting. This supports leaf and own-body fixture inspection. Composite
/// subtree fixtures must build inside their receiving runtime so children are
/// registered and traversed by the runtime.
///
/// Direct-paint TEST harnesses that drive `Widget::paint` on a never-inserted
/// value (the pending-fallback class) use the same session for the
/// same reason. For construct-then-INSPECT (ids irrelevant) use
/// [`detached_build`]; for construct-then-MOUNT use the target runtime's
/// `scope_run` so the children land in the REAL arena.
#[doc(hidden)]
pub fn paint_build<R>(f: impl FnOnce() -> R) -> R {
    paint_build_impl(f)
}

fn paint_build_impl<R>(f: impl FnOnce() -> R) -> R {
    let throwaway: Rc<RefCell<WidgetArena>> = Rc::new(RefCell::new(WidgetArena::new()));
    // Hold the guard across `f`: adoption sees the cx PRESENT (no panic) but
    // NOT borrowable (pending value-box fallback) — the caveat-3 bridge,
    // deliberately reproduced.
    let _pending_guard = throwaway.borrow_mut();
    with_build_arena_scope(&throwaway, f)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **RAII seam control** (the `reactive_queue.rs` `seam_react_queue_scope_raii`
    /// idiom): `current_build_arena()` must transition `None → Some(same-Rc) →
    /// None` on a NORMAL return, shadow/restore correctly under nesting, and be
    /// `None` again after a PANIC inside the closure (the `Pop` guard pops on
    /// unwind). Pure TLS push/pop — no `Runtime`, no main-thread affinity — so it
    /// is safe as a lib unit test.
    ///
    /// Band-aid-immune: it asserts the stack-TOP transitions through the scope
    /// API (via `Rc::ptr_eq`), not "the function exists". Dropping the RAII
    /// `Pop` guard (or its panic-unwind pop) leaves the stack non-empty after the
    /// `catch_unwind` → the final `current_build_arena().is_none()` assert re-REDs
    /// (the exact falsifiability `reactive_queue.rs`'s sibling arm carries).
    ///
    /// DO NOT delete / `#[ignore]` / weaken / invert.
    #[test]
    fn seam_build_arena_scope_raii() {
        // Pre-condition: a fresh thread (cargo test's per-test thread) starts
        // with an empty stack.
        assert!(
            current_build_arena().is_none(),
            "stack must start empty on a fresh thread"
        );

        let arena = Rc::new(RefCell::new(WidgetArena::new()));

        // ── Normal return: scope pushes, body sees the SAME handle, scope pops. ─
        let saw_inside = with_build_arena_scope(&arena, || {
            let top =
                current_build_arena().expect("a build arena is on the stack inside the scope");
            // The top must be the SAME cell we pushed (Rc identity).
            Rc::ptr_eq(&top, &arena)
        });
        assert!(
            saw_inside,
            "the scope's body must see the pushed build arena on top"
        );
        assert!(
            current_build_arena().is_none(),
            "the stack must be empty again after a NORMAL return (RAII pop)"
        );

        // ── Nesting: an inner scope shadows the outer; pop restores the outer. ──
        let arena2 = Rc::new(RefCell::new(WidgetArena::new()));
        with_build_arena_scope(&arena, || {
            with_build_arena_scope(&arena2, || {
                let top = current_build_arena().expect("inner top present");
                assert!(Rc::ptr_eq(&top, &arena2), "inner scope's arena is on top");
            });
            let top = current_build_arena().expect("outer top restored after inner pop");
            assert!(
                Rc::ptr_eq(&top, &arena),
                "popping the inner scope restores the outer arena"
            );
        });
        assert!(current_build_arena().is_none(), "both scopes popped");

        // ── Panic unwind: the RAII `Pop` must still pop. ───────────────────────
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            with_build_arena_scope(&arena, || {
                // The arena is on the stack right up to the panic.
                assert!(current_build_arena().is_some());
                panic!("boom inside scope");
            });
        }))
        .is_err();
        assert!(panicked, "the closure must have panicked (sanity)");
        assert!(
            current_build_arena().is_none(),
            "the stack must be empty after a PANIC inside the scope — the RAII Pop \
             guard pops on unwind. A non-RAII push/pop would leak the entry here."
        );
    }

    /// `detached_build` installs a FRESH throwaway arena (not a caller's) as the
    /// ambient cx and pops it afterwards — the standalone-construction hatch.
    /// Dropping the `Pop` guard would leave the throwaway on
    /// the stack after `detached_build` returns → the trailing `is_none()` re-REDs.
    #[test]
    fn seam_detached_build_installs_throwaway_scope() {
        assert!(current_build_arena().is_none());
        let saw = detached_build(|| current_build_arena().is_some());
        assert!(saw, "detached_build must publish a live build cx");
        assert!(
            current_build_arena().is_none(),
            "detached_build must pop its throwaway scope"
        );
    }

    /// `paint_build` publishes a live cx (present — so the
    /// outside-a-session panic cannot fire) whose arena is NOT borrowable (the
    /// held guard forces the value-box pending path — the in-funnel shape).
    /// Dropping the `_pending_guard` makes `try_borrow_mut()` succeed →
    /// the `is_err()` arm re-REDs; dropping the scope push makes the cx absent
    /// → the `is_some()` arm re-REDs.
    #[test]
    fn seam_paint_build_present_but_unborrowable() {
        assert!(current_build_arena().is_none());
        let (present, borrowable) = paint_build(|| {
            let cx = current_build_arena();
            let borrowable = cx
                .as_ref()
                .map(|cx| cx.try_borrow_mut().is_ok())
                .unwrap_or(false);
            (cx.is_some(), borrowable)
        });
        assert!(
            present,
            "paint_build must publish a live build cx (no §3.1 panic)"
        );
        assert!(
            !borrowable,
            "paint_build must hold the throwaway arena's guard so \
             adoption takes the value-box pending path (caveat-3 shape)"
        );
        assert!(
            current_build_arena().is_none(),
            "paint_build must pop its throwaway scope"
        );
    }
}
