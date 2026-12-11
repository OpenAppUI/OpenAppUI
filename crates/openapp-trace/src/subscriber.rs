//! The `Subscriber` trait, the global subscriber slot, and the internal
//! dispatch path.
//!
//! # Ownership (no `unsafe`)
//!
//! The installed subscriber lives in a main-thread `thread_local!`
//! [`RefCell`]`<Option<Box<dyn Subscriber + Send>>>` ([`SLOT`]); a process-wide
//! [`AtomicBool`] ([`ACTIVE`]) mirrors whether it is occupied, so
//! [`is_active`] stays one `Relaxed` load from any thread. Every observable
//! contract of the former `AtomicPtr` slot is kept, by ownership instead of
//! raw-pointer invariants:
//!
//! 1. **One owner thread.** The thread that first INSTALLS a subscriber
//!    ([`set_subscriber`]) owns the slot. [`set_subscriber`],
//!    [`clear_subscriber`] and [`take_subscriber_if_current`] on any other
//!    thread panic (`assert_owner_thread`), in debug AND release; a clear or
//!    take before any install is a no-op on every thread. [`dispatch`] off the
//!    owner thread DROPS the trace (counted; one debug-build stderr line per
//!    process) — a worker-thread `event!` never panics, whether or not
//!    tracing is turned on.
//! 2. **Reentrancy.** [`dispatch`] holds the slot's `RefMut` across
//!    `on_trace`. A nested EMIT (a subscriber's `on_trace` emitting again)
//!    finds the cell borrowed and short-circuits; a nested SWAP (an `on_trace`
//!    calling `set_subscriber` / `clear_subscriber` /
//!    `take_subscriber_if_current`) finds it borrowed and is REJECTED with a
//!    panic before anything changes. The borrow checker makes the audit-C4
//!    use-after-free (freeing the box a live dispatch borrows) unrepresentable;
//!    the reject keeps it a loud contract violation rather than a silent no-op.
//! 3. **Unwind.** A panicking `on_trace` unwinds through the `RefMut`, whose
//!    drop releases the slot for the next emit.
//! 4. **No lost or duplicated events.** A swap replaces the slot's content
//!    between dispatches (never during one), so an emit reaches exactly the
//!    subscriber installed when it ran.
//!
//! The crate has no `unsafe` outside `test_env` (see the crate root).

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::trace::Trace;

/// The thread that installed the first subscriber: the slot's owner.
static OWNER: std::sync::OnceLock<std::thread::ThreadId> = std::sync::OnceLock::new();

/// Traces dropped because they were emitted off the owner thread.
static OFF_THREAD_DROPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// UNCONDITIONAL contract check (debug AND release) for the slot's WRITERS
/// ([`set_subscriber`], [`clear_subscriber`], [`take_subscriber_if_current`]):
/// the calling thread must be the owner. `install` makes the first caller the
/// owner. Returns `false` when no subscriber was ever installed (nothing to
/// clear or take, on any thread).
///
/// The slot is a main-thread `thread_local!`, so a writer on a foreign thread
/// would silently act on an EMPTY slot of its own; the panic keeps that a loud
/// contract violation in BOTH profiles. Writers are cold (setup / teardown);
/// the emit path never reaches this check.
fn assert_owner_thread(install: bool) -> bool {
    let cur = std::thread::current().id();
    let owner = if install {
        *OWNER.get_or_init(|| cur)
    } else {
        match OWNER.get() {
            Some(owner) => *owner,
            None => return false,
        }
    };
    assert_eq!(
        cur, owner,
        "openapp-trace: the subscriber slot is owned by the thread that installed \
         the first subscriber; install, replace and clear it on that thread"
    );
    true
}

/// Whether the calling thread owns the slot ([`dispatch`]'s gate). One
/// `OnceLock` load and a `ThreadId` compare, reached only while a subscriber
/// is active.
fn on_owner_thread() -> bool {
    OWNER
        .get()
        .is_some_and(|owner| *owner == std::thread::current().id())
}

/// Drop a trace emitted off the owner thread: counted, and one debug-build
/// stderr line per process (the first drop), so a missing off-thread event is
/// never silent.
#[cold]
fn drop_off_thread_trace() {
    let prior = OFF_THREAD_DROPS.fetch_add(1, Ordering::Relaxed);
    #[cfg(debug_assertions)]
    if prior == 0 {
        eprintln!(
            "[openapp] trace: a trace was emitted off the thread that installed the \
             subscriber and was dropped (traces are main-thread only; marshal worker \
             events to the main thread)"
        );
    }
    #[cfg(not(debug_assertions))]
    let _ = prior;
}

/// The number of traces [`dispatch`] dropped because they were emitted off
/// the subscriber's owner thread.
#[must_use]
pub fn off_thread_dropped_traces() -> u64 {
    OFF_THREAD_DROPS.load(Ordering::Relaxed)
}

/// Reject a slot swap requested while a [`dispatch`] is on the stack on this
/// thread (a subscriber's `on_trace` calling [`set_subscriber`] /
/// [`clear_subscriber`] / [`take_subscriber_if_current`]). Panics BEFORE the
/// slot changes.
///
/// # Why this is a hard reject, in BOTH debug and release
///
/// [`dispatch`] holds the slot's `RefMut` across `on_trace`, so the slot cell
/// reads as borrowed exactly while a dispatch is on this thread's stack. A swap
/// then cannot take the box out from under the running `on_trace` — the borrow
/// checker rules that out — and it must not silently do nothing either (the
/// caller asked for a replacement and would keep emitting into the old
/// subscriber). It is the documented contract violation the audit-2026-06-09
/// C4 use-after-free turned on, so it fails loudly. The panic unwinds out of
/// `on_trace`; the dispatch's `RefMut` drops on the way and releases the slot,
/// untouched.
fn reject_swap_during_dispatch(op: &str) -> ! {
    panic!(
        "openapp-trace: {op} must not be called from inside a subscriber's \
         on_trace (a reentrant swap during dispatch would free the box the \
         active dispatch still holds a `&mut` into — use-after-free). \
         Install/replace/clear the subscriber OUTSIDE dispatch."
    );
}

/// Implemented by anything that wants to consume the trace stream.
/// `&mut self` because subscribers commonly write into a ring buffer or
/// file. Single-threaded — runs on the runtime's main thread.
///
/// # Thread-affinity contract
///
/// Emission is main-thread-only. Background threads do
/// **not** call `event!` / `span_enter!` / `span_exit!` directly; they
/// marshal events through the channel-poll pattern and the
/// main thread emits the corresponding traces in the next frame's drain
/// step. A trace emitted on any other thread than the one that installed the
/// subscriber is DROPPED (counted by [`off_thread_dropped_traces`], one
/// debug-build stderr line per process), never a panic; installing, replacing
/// or clearing the subscriber off that thread panics in debug AND release
/// builds. The `Subscriber: Send` bound is part of the slot's
/// type (`Box<dyn Subscriber + Send>`, ownership transferred when installed)
/// and lets a subscriber be built on one thread and installed on the main
/// thread — NOT because `on_trace` itself runs concurrently.
///
/// Implementors are free to do work that is `!Sync` inside `on_trace`
/// (push to a `Vec`, write to a `File`, etc.).
///
/// # Object safety
///
/// `Subscriber` is object-safe. It carries no associated types, no generic
/// methods, no `Self`-typed return values. The framework relies on
/// `dyn Subscriber + Send` working — see the doctest below.
///
/// ```standalone_crate
/// use openapp_trace::{Subscriber, Trace};
///
/// struct NullSub;
/// impl Subscriber for NullSub {
///     fn on_trace(&mut self, _trace: Trace<'_>) {}
/// }
///
/// let _s: &mut dyn Subscriber = &mut NullSub;
/// let _b: Box<dyn Subscriber + Send> = Box::new(NullSub);
/// ```
///
/// User-implementable: required `on_trace`; every other item has a default.
pub trait Subscriber: 'static {
    /// Consume one trace event. Called on the main thread; see the
    /// thread-affinity contract above.
    fn on_trace(&mut self, trace: Trace<'_>);
}

/// Opaque subscriber-object address. It is compared, never dereferenced;
/// possessing an identity grants no thread or dispatch authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SubscriberIdentity(usize);

impl SubscriberIdentity {
    /// Capture the inner object identity before installing its Box. The slot's
    /// outer box allocation is deliberately not part of this identity.
    #[must_use]
    pub fn of(subscriber: &dyn Subscriber) -> Self {
        Self(subscriber as *const dyn Subscriber as *const () as usize)
    }
}

/// Whether a subscriber is installed — the process-wide mirror of [`SLOT`]'s
/// occupancy that [`is_active`] reads with one `Relaxed` load from any thread.
/// Written only next to [`SLOT`], on the main thread.
static ACTIVE: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The installed subscriber. Lives on the owner thread (the
    /// `assert_owner_thread` contract); [`dispatch`] holds its `RefMut` across
    /// `on_trace`, so a borrowed cell means a dispatch is on this thread's
    /// stack (the reentrancy guard for nested emits and the reject for nested
    /// swaps).
    static SLOT: RefCell<Option<Box<dyn Subscriber + Send>>> = const { RefCell::new(None) };

    /// Non-zero while a DevTools-window frame is on the stack
    /// on this thread. The DevTools window's render cycles must
    /// NOT feedback-mark the inspected widget tree; the producer-side
    /// extension of that rule is that the inspector must not feed its OWN
    /// rendering back INTO the shared trace ring it READS. While this depth
    /// is `> 0`, [`dispatch`] DROPS every trace at the source (see the guard
    /// check in `dispatch`), so neither the `DevToolsSubscriber` ring nor the
    /// `ForwardingShim` ever captures a DevTools-own `widget::paint` record.
    ///
    /// **Depth-counted (`u32`), not a bool**, so nested guarded regions are
    /// safe: if the runtime ever holds a [`DevToolsScopeGuard`] inside another
    /// guarded region, the inner guard's `Drop` decrements to a still-positive
    /// depth and emission stays suppressed until the OUTERMOST guard drops.
    static DEVTOOLS_SUPPRESS_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };

    /// The raw id of the window whose frame/dispatch is
    /// currently on the stack on this thread, or `0` when no window scope is
    /// active. Every trace record captured while this cell is non-zero is
    /// stamped with this value (see [`current_trace_origin`]), so a sink can
    /// attribute a record to its EMITTING window WITHOUT the framework
    /// instrumentation name carrying a `window_id` field.
    ///
    /// `0` is a safe "unattributed" sentinel: a winit `WindowId`'s raw form is
    /// `NonZeroU64`, so a real window's id never collides with it.
    ///
    /// Set/restored exclusively through [`TraceOriginScope`] (stash-prev on
    /// enter, restore-prev on Drop) so nested scopes compose. `openapp-trace`
    /// is a LEAF crate (no platform dep), so the origin is a raw `u64`, never a
    /// `WindowId` type.
    static TRACE_ORIGIN_WINDOW: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// No feedback loop: a panic-safe RAII guard that
/// SUPPRESSES trace emission on the current thread for as long as it is held.
///
/// While at least one `DevToolsScopeGuard` is alive on this thread,
/// [`dispatch`] returns early — every emitted trace is DROPPED AT THE SOURCE
/// before it reaches ANY subscriber (the `DevToolsSubscriber` ring AND the
/// `ForwardingShim`). The DevTools window holds one of these across its whole
/// `Runtime::tick` (registered via `openapp-widget`'s window-predicate seam),
/// so the inspector never traces its own per-pane `widget::paint` spans+events
/// into the very ring it reads + renders.
///
/// # Why drop-at-source (and not a sink-side filter)
///
/// There are TWO sinks reaching the shared ring (`DevToolsSubscriber::on_trace`
/// AND `ForwardingShim::on_trace`), and the `widget::paint` companion Event
/// carries no `window_id` to filter on. Dropping in [`dispatch`] is single-
/// point and strictly stronger than filtering per sink.
///
/// # Panic-safety
///
/// `Drop` decrements the depth via `saturating_sub(1)`, so a panicking guarded
/// frame still decrements and never wedges suppression on for the rest of the
/// thread's life. A bare `set(depth - 1)` after the guarded body would be
/// SKIPPED on a panic — so the reset MUST be a drop guard, not a trailing
/// decrement.
///
/// # Depth-counted nesting
///
/// `new()` increments the per-thread `DEVTOOLS_SUPPRESS_DEPTH`; `Drop`
/// decrements it. Nested guards each push/pop one level, so the inner guard's
/// `Drop` leaves a still-positive depth and emission only resumes once the
/// OUTERMOST guard drops — a `bool` flag would prematurely re-enable emission
/// on the inner exit.
#[must_use = "the suppression scope ends when this guard is dropped; bind it to a named local \
              (e.g. `let _g = DevToolsScopeGuard::new();`) to hold it across the frame"]
pub struct DevToolsScopeGuard {
    // Zero-sized; the suppression state lives in the thread-local. A private
    // field keeps the type un-constructible except through `new()`.
    _private: (),
}

impl DevToolsScopeGuard {
    /// Enter a DevTools trace-suppression scope on the current thread:
    /// increments `DEVTOOLS_SUPPRESS_DEPTH`. Emission is suppressed in
    /// [`dispatch`] until this guard (and any outer guard) drops.
    //
    // No `#[must_use]` on the method: the returned `DevToolsScopeGuard` type
    // already carries a richer `#[must_use = "…"]` (above), so a bare
    // function-level `#[must_use]` here is redundant (clippy::double_must_use)
    // and its message would be weaker than the type's.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn new() -> Self {
        DEVTOOLS_SUPPRESS_DEPTH.with(|d| d.set(d.get() + 1));
        DevToolsScopeGuard { _private: () }
    }
}

impl Default for DevToolsScopeGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for DevToolsScopeGuard {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        // `saturating_sub` guarantees we never underflow even under a logic
        // error elsewhere, and this runs even if the guarded body panicked, so
        // suppression never wedges on.
        DEVTOOLS_SUPPRESS_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// A panic-safe RAII guard that ATTRIBUTES every trace
/// emitted on the current thread, for as long as it is held, to the window
/// whose raw id was passed to [`enter`](Self::enter).
///
/// `openapp-widget`'s `Runtime::tick` and `Runtime::dispatch_event` enter one
/// of these at the top of each window's frame/dispatch (with that window's raw
/// id), so every record captured downstream carries an `origin_window` (read
/// at capture time via [`current_trace_origin`]). A sink — e.g. the DevTools
/// EventLog — can then admit the COMPLEMENT of the inspector's own window
/// (all non-DevTools windows' events) instead of relying on a fragile
/// instrumentation-namespace denylist.
///
/// # Stash-and-restore nesting (NOT a counter)
///
/// Unlike [`DevToolsScopeGuard`]'s depth counter, this scope carries a VALUE,
/// so `enter` stashes the PREVIOUS origin into the guard and `Drop` restores
/// THAT prior value (not `0`). Nested scopes therefore compose: an inner
/// `enter(B)` held inside an outer `enter(A)` restores `A` (not "unattributed")
/// when the inner guard drops. Mirrors the BLESSED `PaintScope` /
/// `PAINT_SCOPE_WINDOW_ID` replace-and-stash-prev idiom in `openapp-widget`.
///
/// # Panic-safety (matches `DevToolsScopeGuard`'s rationale)
///
/// `Drop` runs even if the scoped body panics, so the origin is always
/// restored and never wedges to a stale window for the rest of the thread's
/// life. A bare `set(prev)` after the body would be SKIPPED on a panic — so
/// the restore MUST be a drop guard, not a trailing `set`.
///
/// LEAF crate: the origin is a [`TraceOrigin`] (a trace-owned newtype over the
/// raw window id), never a `WindowId` type.
#[must_use = "the origin scope ends when this guard is dropped; bind it to a named local \
              (e.g. `let _g = TraceOriginScope::enter(id);`) to hold it across the frame"]
pub struct TraceOriginScope {
    /// The origin that was active when this scope was entered, restored on
    /// `Drop`. Not `Option` — [`TraceOrigin::UNATTRIBUTED`] is the
    /// well-defined prior.
    prev: TraceOrigin,
}

/// The window a trace record is attributed to: the raw id of the window
/// whose frame/dispatch was on the stack when the record was captured, or
/// [`UNATTRIBUTED`](Self::UNATTRIBUTED).
///
/// openapp-trace is a leaf crate, so it cannot name `WindowId`; the origin is
/// its own newtype over the raw id. The
/// producer is `openapp_platform::enter_window_trace_scope`, which passes
/// `window.raw().get()`; a sink compares origins or reads [`raw`](Self::raw).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TraceOrigin(u64);

impl TraceOrigin {
    /// Emitted outside any [`TraceOriginScope`]. A real window never has this
    /// origin: a winit `WindowId`'s raw form is `NonZeroU64`.
    pub const UNATTRIBUTED: Self = Self(0);

    /// The origin of the window whose raw id is `raw` (`window.raw().get()`);
    /// `0` is [`UNATTRIBUTED`](Self::UNATTRIBUTED).
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    /// The raw window id; `0` when unattributed.
    pub const fn raw(self) -> u64 {
        self.0
    }

    /// Whether the record was emitted outside any window scope.
    pub const fn is_unattributed(self) -> bool {
        self.0 == 0
    }
}

impl TraceOriginScope {
    /// Enter a trace-origin scope on the current thread: stash the current
    /// [`TRACE_ORIGIN_WINDOW`] into the returned guard and replace it with
    /// `origin`. Every trace captured until this guard (or any outer guard
    /// restoring back to it) drops is stamped with `origin`.
    ///
    /// Pass `TraceOrigin::from_raw(window.raw().get())`;
    /// [`TraceOrigin::UNATTRIBUTED`] is reserved as the sentinel.
    //
    // No method-level `#[must_use]`: the returned type already carries a
    // richer `#[must_use = "…"]` (above), so a function-level attribute here
    // would be redundant (clippy::double_must_use) with a weaker message.
    #[doc(hidden)]
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn enter(origin: TraceOrigin) -> Self {
        let prev = TraceOrigin(TRACE_ORIGIN_WINDOW.with(|c| c.replace(origin.0)));
        TraceOriginScope { prev }
    }
}

impl Drop for TraceOriginScope {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        // Restore the STASHED prior origin (not `0`) so nested scopes compose;
        // runs even on a panicking scoped body, so the origin never wedges.
        TRACE_ORIGIN_WINDOW.with(|c| c.set(self.prev.0));
    }
}

/// The window whose frame or dispatch is on the stack on this thread, or
/// [`TraceOrigin::UNATTRIBUTED`] when no window's work is running.
///
/// A [`Trace`] handed to [`Subscriber::on_trace`] does not carry its origin.
/// A subscriber that wants it calls this function inside `on_trace`: the
/// event is delivered while the emitting window's work is still on the stack,
/// so the value is that window's. Read later (from a queue, another thread or
/// a timer) it names whatever is running then. A subscriber that keeps owned
/// records stores the value with
/// [`TraceRecord::with_origin_window`](crate::TraceRecord::with_origin_window).
///
/// ```
/// use openapp_trace::{current_trace_origin, Subscriber, Trace, TraceOrigin};
///
/// #[derive(Default)]
/// struct PerWindow {
///     events: Vec<(TraceOrigin, &'static str)>,
/// }
///
/// impl Subscriber for PerWindow {
///     fn on_trace(&mut self, trace: Trace<'_>) {
///         if let Trace::Event { name, .. } = trace {
///             self.events.push((current_trace_origin(), name));
///         }
///     }
/// }
/// ```
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn current_trace_origin() -> TraceOrigin {
    TraceOrigin(TRACE_ORIGIN_WINDOW.with(|c| c.get()))
}

/// Install a subscriber. Replaces any prior one. Returns the previous
/// subscriber if any (so users can chain).
///
/// The slot is a main-thread `thread_local!` cell (see the module docs). A
/// swap happens between dispatches, never during one, so swapping
/// subscribers loses no events and duplicates none.
///
/// # Thread-affinity contract
///
/// The first call makes its thread the slot's owner (the runtime's main
/// thread); a later call on another thread PANICS with a clear message before
/// the slot is touched — in BOTH debug and release builds.
///
/// # Reentrancy contract — PANICS if called during dispatch
///
/// **This function MUST NOT be called from inside a subscriber's
/// [`Subscriber::on_trace`].** [`dispatch`] holds the installed subscriber
/// borrowed across the `on_trace` call (the audit-2026-06-09 C4 hole was a
/// swap freeing it mid-borrow). It is therefore a HARD reject: if a
/// `dispatch` is on the stack on this thread, this function PANICS with a
/// clear contract message BEFORE any swap, leaving the slot untouched. The
/// panic fires in BOTH debug and release builds. Install / replace the
/// subscriber from OUTSIDE the trace pipeline (e.g. during setup, or between
/// frames), never from within `on_trace`.
///
/// # Doctest — is_active() polarity is coupled to slot occupancy
///
/// Each rustdoc doctest runs in its own process, so the global subscriber
/// slot starts EMPTY before the first install. That lets us pin BOTH arms of
/// the polarity contract — `is_active()` is true iff the
/// slot is occupied:
///
/// - the EMPTY-slot arm (`!is_active()` before any install) — catches an
///   always-`true` `is_active()` that ignores the slot;
/// - the OCCUPIED-slot arm coupled to the emit short-circuit — the emit
///   macros guard `if is_active() { dispatch }`, so a wrong-polarity
///   `is_active()` (true on an EMPTY slot) would short-circuit emits to a
///   no-op even with a subscriber installed, and the observed event count
///   would stay 0.
///
/// ```standalone_crate
/// use std::sync::atomic::{AtomicUsize, Ordering};
/// use std::sync::Arc;
/// use openapp_trace::{event, is_active, set_subscriber, Subscriber, Trace};
///
/// // EMPTY-slot arm: fresh doctest process → slot is empty → is_active()
/// // MUST be false BEFORE any install. (Fails under an always-true
/// // is_active().)
/// assert!(!is_active(),
///         "is_active() must be false on a fresh (empty) subscriber slot");
///
/// /// Counting subscriber — bumps a shared atomic per observed event so
/// /// the emit short-circuit's true-branch is behaviorally witnessed.
/// struct Counting { hits: Arc<AtomicUsize> }
/// impl Subscriber for Counting {
///     fn on_trace(&mut self, trace: Trace<'_>) {
///         if let Trace::Event { .. } = trace {
///             self.hits.fetch_add(1, Ordering::Relaxed);
///         }
///     }
/// }
///
/// let hits = Arc::new(AtomicUsize::new(0));
/// // First install — slot was empty, so this returns None.
/// let prior = set_subscriber(Box::new(Counting { hits: Arc::clone(&hits) }));
/// assert!(prior.is_none(),
///         "first install on a fresh slot returns None");
///
/// // OCCUPIED-slot arm: is_active() MUST now be true.
/// assert!(is_active(), "is_active() must be true after install");
///
/// // Emit two events. The macro only dispatches inside
/// // `if is_active() { ... }`; under a wrong-polarity is_active() these
/// // short-circuit to a no-op and `hits` stays 0.
/// event!("doctest::is_active::e0");
/// event!("doctest::is_active::e1");
/// // T5 (feature-matrix airtightness): branch on the `instrumentation`
/// // feature so this doctest stays HONEST in both configs. With
/// // instrumentation the two emits dispatch (hits==2); without it the
/// // `event!` no-op arm must deliver NOTHING (hits==0). Never blanket-ignore.
/// if cfg!(feature = "instrumentation") {
///     assert_eq!(hits.load(Ordering::Relaxed), 2,
///                "is_active()==true must let emits reach the subscriber (polarity coupled \
///                 to the emit short-circuit); got {} dispatched events", hits.load(Ordering::Relaxed));
/// } else {
///     assert_eq!(hits.load(Ordering::Relaxed), 0,
///                "no-op event! form (instrumentation off) must deliver nothing; got {}",
///                hits.load(Ordering::Relaxed));
/// }
///
/// // Second install — MUST return Some(prior) because Counting is
/// // installed.
/// struct Second;
/// impl Subscriber for Second {
///     fn on_trace(&mut self, _: Trace<'_>) {}
/// }
/// let returned = set_subscriber(Box::new(Second));
/// assert!(returned.is_some(),
///         "set_subscriber must return Some(prior) when a subscriber is installed");
/// ```
#[cfg_attr(debug_assertions, inline(never))]
pub fn set_subscriber(s: Box<dyn Subscriber + Send>) -> Option<Box<dyn Subscriber + Send>> {
    assert_owner_thread(true);
    let prior = SLOT.with(|slot| {
        // A dispatch on this thread's stack holds the slot: a swap from inside
        // `on_trace` is the C4 contract violation. Reject BEFORE any change.
        let Ok(mut slot) = slot.try_borrow_mut() else {
            reject_swap_during_dispatch("set_subscriber")
        };
        slot.replace(s)
    });
    ACTIVE.store(true, Ordering::Relaxed);
    // `prior` is returned (and dropped by the caller) after the slot borrow
    // ended, so its `Drop` may emit into the new subscriber.
    prior
}

/// Remove the current subscriber only when it is the supplied object.
/// A different or empty slot is untouched. The same runtime-thread and
/// non-reentrant-swap contract as set/clear applies, even on a mismatch.
#[cfg_attr(debug_assertions, inline(never))]
pub fn take_subscriber_if_current(
    identity: SubscriberIdentity,
) -> Option<Box<dyn Subscriber + Send>> {
    if !assert_owner_thread(false) {
        return None;
    }
    let matches = SLOT.with(|slot| {
        // Same reject as `set_subscriber`, even on a mismatch.
        let Ok(slot) = slot.try_borrow_mut() else {
            reject_swap_during_dispatch("take_subscriber_if_current")
        };
        slot.as_deref()
            .is_some_and(|current| SubscriberIdentity::of(current) == identity)
    });
    if matches {
        clear_subscriber()
    } else {
        None
    }
}

/// Remove the installed subscriber and return it, leaving the slot EMPTY:
/// [`is_active`] returns `false` afterwards and every emit short-circuits
/// to the ~3ns no-subscriber branch again.
///
/// `set_subscriber` always installs a real `Box`, so this is the only way
/// back to an empty slot. The `testing` feature's `TestSubscriber` guard
/// restores an empty slot through it on drop when no subscriber was
/// installed before it, so `is_active()` returns to `false` instead of
/// leaving an inert subscriber on the full dispatch path.
///
/// # Straddling spans
///
/// Spans entered while the outgoing subscriber was active will exit with
/// `is_active() == false` and short-circuit without popping the parent
/// stack — so this function also clears the current thread's parent
/// stack. Straddling spans therefore produce a `SpanEnter` with no
/// matching `SpanExit` in the outgoing subscriber's stream (bounded:
/// one per span open at clear time). Subscribers that pair
/// enter/exit (e.g. the ChromeJson `"X"`-record collapse) already
/// tolerate unmatched enters at end-of-stream.
///
/// # Thread-affinity contract
///
/// Same as [`set_subscriber`]: must be called on the owner thread, and panics
/// on another thread in BOTH debug and release builds. Before any subscriber
/// was installed there is nothing to clear: it returns `None` on every thread
/// and claims no ownership.
///
/// # Reentrancy contract — PANICS if called during dispatch
///
/// Same as [`set_subscriber`]: this function MUST NOT be called from inside a
/// subscriber's [`Subscriber::on_trace`] — clearing the slot during dispatch
/// is the C4 contract violation (for a subscriber clearing ITSELF, it would
/// drop `self` mid-`on_trace`). It is a HARD reject: if a `dispatch` is on
/// the stack on this thread, this function PANICS before the swap (in both
/// debug and release), leaving the slot and the in-flight dispatch intact.
#[cfg_attr(debug_assertions, inline(never))]
pub fn clear_subscriber() -> Option<Box<dyn Subscriber + Send>> {
    if !assert_owner_thread(false) {
        return None;
    }
    let prior = SLOT.with(|slot| {
        // Same reject as `set_subscriber`: a dispatch on this thread's stack
        // holds the slot (for a self-clear, `self` is mid-`on_trace`).
        let Ok(mut slot) = slot.try_borrow_mut() else {
            reject_swap_during_dispatch("clear_subscriber")
        };
        slot.take()
    });
    ACTIVE.store(false, Ordering::Relaxed);
    if prior.is_some() {
        // The outgoing subscriber saw the SpanEnters of any still-open
        // spans; their exits will now short-circuit on `is_active()`.
        // Clear the stack so those never-popped entries don't corrupt
        // parent attribution for spans emitted under a FUTURE subscriber.
        crate::span::clear_parent_stack();
    }
    prior
}

#[cfg(any(test, feature = "__test-support"))]
thread_local! {
    /// How many times [`dispatch`] was entered on this thread
    /// since the last take. With no subscriber installed an emit macro never
    /// gets here (its [`is_active`] short-circuit); with one, an `event!` is
    /// one dispatch and a span pair two.
    static DISPATCHES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// **Test support** — read AND reset the [`dispatch`] entries on this
/// thread. The perf witnesses pin emit work with it instead of nanoseconds.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn take_dispatches_for_test() -> u64 {
    DISPATCHES.with(|c| c.replace(0))
}

/// Cheap check used by emit macros — one atomic load with
/// `Ordering::Relaxed` (the value is advisory; missing one emit cycle on
/// subscriber install is acceptable). When this is false, every emit
/// macro expands to a no-op branch (~3ns total: load + branch).
///
/// This function is advisory and reads only the process-wide occupancy flag,
/// so it does not require the main-thread check used by [`set_subscriber`]
/// and [`dispatch`].
#[must_use]
pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Internal dispatch — used by the emit macros. `pub` + `#[doc(hidden)]`
/// because macro-expanded code calls it; not part of the user-facing API.
///
/// # Thread-affinity contract
///
/// A call on any thread but the one that installed the subscriber drops the
/// trace (counted by [`off_thread_dropped_traces`], one debug-build stderr
/// line per process) instead of panicking: a worker-thread `event!` is never
/// a crash that appears only when tracing is turned on.
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn dispatch(trace: Trace<'_>) {
    if !on_owner_thread() {
        drop_off_thread_trace();
        return;
    }
    #[cfg(any(test, feature = "__test-support"))]
    DISPATCHES.with(|c| c.set(c.get() + 1));
    // `try_with`: an emit from a subscriber's `Drop` while the thread's locals
    // are torn down finds no slot and is dropped, not a panic.
    let _ = SLOT.try_with(|slot| {
        // Reentrancy guard: a subscriber's `on_trace` re-emitting (directly or
        // transitively) finds the slot borrowed by the dispatch up the stack
        // and short-circuits — no second borrow, no self-recursion (ARCH
        // §15.2). The `RefMut` drops on the way out, panic or not, so a
        // panicking `on_trace` never wedges dispatch off.
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return;
        };
        let Some(subscriber) = slot.as_mut() else {
            return;
        };
        // P4.7.18 (E5) — ARCH §15.5 no-feedback-loop: while the DevTools
        // window's own frame is on the stack (a `DevToolsScopeGuard` is held —
        // see `openapp-widget`'s `Runtime::tick` window-predicate seam), DROP
        // every trace at the source so the inspector never captures its own
        // rendering into the shared ring (which it reads). Drop-at-source is
        // the single band-aid-immune point: the trace reaches NEITHER the
        // `DevToolsSubscriber` ring NOR the `ForwardingShim`.
        if DEVTOOLS_SUPPRESS_DEPTH.with(|d| d.get()) > 0 {
            return;
        }
        subscriber.on_trace(trace);
    });
}

#[cfg(test)]
mod subscriber_unit_tests {
    use super::*;

    #[test]
    fn is_active_true_while_a_subscriber_is_installed() {
        // The fresh-process EMPTY-slot arm of the §15.2 polarity contract
        // (is_active() == false on a never-touched slot) is pinned by the
        // standalone integration binary
        // `tests/is_active_false_on_fresh_slot.rs` (own process →
        // guaranteed-fresh null slot).
        //
        // What IS process-safe here: installing a non-null subscriber must
        // make is_active() true REGARDLESS of prior slot state. This
        // catches the wrong-polarity perturbation (is_active() reading true
        // on an EMPTY slot), which would report false while a subscriber is
        // installed. We restore the prior slot state afterward —
        // including the genuinely-EMPTY state via `clear_subscriber`
        // (audit-fix 2026-06-10) — so we do not pollute the shared
        // process slot for sibling tests.
        struct Null;
        impl Subscriber for Null {
            fn on_trace(&mut self, _: Trace<'_>) {}
        }
        let prior = set_subscriber(Box::new(Null));
        assert!(
            is_active(),
            "is_active() must be true while a subscriber is installed (§15.2 polarity)"
        );
        // Restore the prior slot occupant, or the empty slot if there was
        // none.
        match prior {
            Some(prev) => {
                let _ = set_subscriber(prev);
            }
            None => {
                let _ = clear_subscriber();
                assert!(
                    !is_active(),
                    "clear_subscriber must return the slot to the empty state \
                     (is_active() == false)"
                );
            }
        }
    }

    #[test]
    fn subscriber_is_object_safe() {
        struct Null;
        impl Subscriber for Null {
            fn on_trace(&mut self, _: Trace<'_>) {}
        }
        let _b: Box<dyn Subscriber + Send> = Box::new(Null);
    }
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_dispatches_for_test() {
    let _ = take_dispatches_for_test();
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut crate::__test_reset::Resets,
) -> Result<(), crate::__test_reset::Refused> {
    use crate::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_trace::subscriber::dispatches",
        Affinity::OwnerThread,
        &["openapp_trace::subscriber::DISPATCHES"],
        reset_dispatches_for_test,
    ))
}

#[cfg(test)]
#[test]
fn w606_registered_dispatch_count_slot_restores_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        DISPATCHES.with(|c| c.set(23));
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_trace::subscriber::dispatches"])
            .unwrap();
        assert_eq!(take_dispatches_for_test(), 0);
    });
}
