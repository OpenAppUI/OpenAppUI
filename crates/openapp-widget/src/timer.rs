//! Synchronous main-thread per-runtime interval facility — `interval()`,
//! `IntervalHandle`, the TLS timer-scope stack, and the per-runtime
//! `TimerRegistry`.
//!
//! # Design contract (timer-autorefresh)
//!
//! This is the SYNCHRONOUS, NO-async / NO-tokio / NO-Future / NO-thread
//! interval facility. It follows the `animation.rs` registry pattern: an
//! `Rc<RefCell<TimerRegistryInner>>` lives on the per-window `Runtime`
//! beside `animations`, `interval()` registers into it through a TLS scope
//! (mirroring `ANIMATION_SCOPE_STACK`), and `Runtime::advance_intervals_at(now)`
//! ticks every entry.
//!
//! # Discrete-event vs accumulator (the one divergence from animation)
//!
//! `AnimationTickable::tick` takes a `delta: Duration` and ACCUMULATES.
//! `TimerTickable::tick` takes an absolute `now: Instant` and fires iff
//! `now >= next_fire`, then RE-ANCHORS `next_fire = now + period` (J3: NEVER
//! a `while due <= now { due += period }` catch-up loop — a timer parked
//! across 10 periods wakes once, fires ONCE, schedules one period out).
//!
//! # Cell-split (borrow-feasibility — adversary fix)
//!
//! The fired ACTION lives in its OWN `RefCell<Box<dyn FnMut(Instant)>>`. The
//! deadline / period / paused state lives in `Cell`s. So `tick` borrows
//! ONLY the action cell across the user call — a re-entrant subscriber that
//! touches `period`/`next_fire` via `Cell` (e.g. an action that calls
//! `handle.set_period(None)`) cannot double-borrow-panic.
//!
//! # J1 monotonic
//!
//! `Instant`-based; fire predicate is `now >= next_fire` (saturating, never
//! raw `Instant - Instant`); NO `SystemTime` anywhere. Fires AT-OR-AFTER the
//! deadline, NEVER before.

use openapp_platform::clock::Instant;
use openapp_signals::{effect, Signal, SignalSetFallback};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use crate::late_bind::{self, Binding, LateBind, PendingQueue};

/// Minimum interval / one-shot period (the scheduling floor).
///
/// A `Duration::ZERO` (or sub-millisecond) period would collapse the
/// re-anchored `next_fire` onto the firing tick's own instant
/// (`now + ZERO == now`), so `now >= next_fire` holds on EVERY subsequent
/// tick and the action fires every frame — the `ControlFlow::Poll`
/// CPU busy-loop signature (it never parks). We clamp every period to this
/// floor at the scheduling boundary (construction, re-anchor, and re-arm)
/// so `next_fire` always advances strictly past `now`.
///
/// A sub-frame epsilon (1ms) — just large enough that `now + MIN_PERIOD > now`
/// at any realistic clock granularity, while still honoring every legitimate
/// interval. A caller that passes a *degenerate* period (e.g. a mis-derived
/// `ScopedResource::auto_refresh(Some(Duration::ZERO))`, or a `Duration::from_secs(0)`
/// computed from config) is floored to 1ms and parks instead of busy-looping.
/// Crucially the floor must NOT perturb the observable next-wake of legitimate
/// sub-frame intervals (1–15ms high-rate timers): a full frame-budget floor
/// (16ms) would silently delay them, so the floor is a sub-ms-killing epsilon,
/// not a frame quantum. Any period at or above 1ms is left exactly as requested.
pub const MIN_PERIOD: Duration = Duration::from_millis(1);

/// Clamp a requested period up to [`MIN_PERIOD`] so the scheduled
/// `next_fire = now + floor_period(p)` always lands strictly past `now`.
#[inline]
fn floor_period(period: Duration) -> Duration {
    period.max(MIN_PERIOD)
}

// ─────────────────────────────────────────────────────────────────────
// TimerTickable — the type-erasure seam
// ─────────────────────────────────────────────────────────────────────

/// Internal trait the registry uses to dispatch ticks to the
/// (currently single-shape) `TimerEntry`. Boxed + type-erased to keep
/// the registry vec homogeneous and to leave room for a future
/// one-shot `timeout()` entry shape (deferred — Decision 3).
pub(crate) trait TimerTickable: 'static {
    /// Advance to absolute `now`. Returns `(fired, next_deadline)`:
    /// - `fired` — `true` iff the action ran on THIS tick.
    /// - `next_deadline` — `Some(next_fire)` if the entry is still armed
    ///   (re-armable), `None` if it is OFF (`set_period(None)`) / paused /
    ///   its handle was dropped (failed `Weak` upgrade → self-evict).
    ///
    /// The OUTER `advance_intervals_at` (TIMER-2) is authoritative for the
    /// min-fold across entries; this returns the per-entry contribution.
    fn tick(&mut self, now: Instant) -> (bool, Option<Instant>);

    /// `false` once the handle was dropped: the entry never fires again.
    fn is_live(&self) -> bool;

    /// `true` iff the underlying handle is still alive AND the entry is
    /// armed (period `Some`, not paused). Used by the registry's
    /// `has_armed` parity with animation's `has_active`. Pure read — must
    /// not mutate state.
    #[cfg(any(test, feature = "__test-support"))]
    fn is_armed(&self) -> bool;
}

// ─────────────────────────────────────────────────────────────────────
// TimerInner — the Cell-split per-entry state
// ─────────────────────────────────────────────────────────────────────

/// Per-interval state. **Cell-split:** the action is in its OWN `RefCell`
/// so `tick` borrows ONLY it across the user call; everything else is in
/// `Cell`s so a re-entrant subscriber touching period/next_fire cannot
/// double-borrow.
struct TimerInner {
    /// The user action. SEPARATE cell — borrowed (and released) around the
    /// call so a re-entrant `set_period`/`pause` on this same entry only
    /// touches the `Cell`s below, never this borrow.
    action: RefCell<Box<dyn FnMut(Instant) + 'static>>,
    /// `None` ⇒ OFF (handle alive, re-armable via `set_period(Some(_))`).
    period: Cell<Option<Duration>>,
    /// Absolute instant of the next fire. Meaningful only while
    /// `period.is_some() && !paused`. Re-anchored to `now + period` on each
    /// fire (J3 — NEVER a while-loop). None is an unreachable deadline.
    next_fire: Cell<Option<Instant>>,
    /// Paused ⇒ no fire, no `next_fire` mutation; `resume()` re-anchors.
    paused: Cell<bool>,
    /// `true` for a repeating `interval()` entry (re-anchors `next_fire` on
    /// each fire — J3); `false` for a ONE-shot `timeout()` entry (the fire
    /// flips `period = None` to the existing OFF state and SKIPS the J3
    /// re-anchor, so it fires exactly once and self-evicts). This is the
    /// fire-once discriminator.
    repeating: Cell<bool>,
}

// ─────────────────────────────────────────────────────────────────────
// TimerEntry — the Weak-holding tickable
// ─────────────────────────────────────────────────────────────────────

/// Registry-side tickable. Holds a `Weak` to `TimerInner` — the
/// `IntervalHandle` holds the `Rc`, so a dropped handle self-evicts on the
/// next tick's failed upgrade.
struct TimerEntry {
    inner: Weak<TimerInner>,
}

impl TimerTickable for TimerEntry {
    fn is_live(&self) -> bool {
        self.inner.strong_count() > 0
    }

    fn tick(&mut self, now: Instant) -> (bool, Option<Instant>) {
        // Handle dropped → self-evict (mirrors AnimatedTickable:563).
        let Some(inner) = self.inner.upgrade() else {
            return (false, None);
        };

        // OFF or paused → not armed; do NOT touch next_fire.
        let Some(period) = inner.period.get() else {
            return (false, None);
        };
        if inner.paused.get() {
            return (false, None);
        }

        // J1 fire predicate: now >= next_fire (saturating; the `>=`
        // comparison on Instant never raw-subtracts).
        let Some(due) = inner.next_fire.get() else {
            return (false, None); // The requested delay exceeds Instant's range.
        };
        if now < due {
            // Not yet — report the (unchanged) armed deadline for the
            // outer min-fold.
            return (false, Some(due));
        }

        // FIRE-ONCE (one-shot `timeout()`): a non-repeating entry flips to
        // the existing OFF state (`period = None`) on its fire and SKIPS the
        // J3 re-anchor (open-Q4 / DECISIONS §D-B4). Because `period` is now
        // `None`, `is_armed()` returns false thereafter, the entry
        // contributes nothing to the `tick_all` min-fold, and it never fires
        // again — fire-once + self-evict reusing the proven OFF lifecycle
        // `set_period(None)` already exercises (no separate eviction path).
        if !inner.repeating.get() {
            inner.period.set(None);
            // BORROW-RELEASE: run the action with ONLY the action cell
            // borrowed. The `timeout()` FnOnce→FnMut adapter is a take-once
            // `Option`, so a second tick (which cannot reach here — `period`
            // is `None`) would be a no-op anyway.
            {
                let mut action = inner.action.borrow_mut();
                (action)(now);
            } // action borrow released here.
              // The one-shot is now OFF — report no armed deadline.
            return (true, None);
        }

        // FIRE (repeating `interval()`). J3 re-anchor BEFORE running the
        // action: next_fire = now + period (NEVER a while-loop of due +=
        // period). Set it first so the action observes the post-fire
        // deadline if it reads back (and so an action that does NOT touch
        // state leaves a correct deadline).
        //
        // BUSY-LOOP FLOOR (#09): clamp the period up to `MIN_PERIOD` so a
        // degenerate zero/sub-floor period advances `next_fire` STRICTLY
        // past `now` instead of collapsing onto it (`now + ZERO == now`),
        // which would make `now >= next_fire` hold every tick → fire-every-
        // frame → ControlFlow::Poll busy-loop. The stored period is already
        // floored at construction / re-arm; flooring here too keeps the
        // re-anchor correct independent of how the Cell was populated.
        let step = floor_period(period);
        inner.next_fire.set(deadline_after(now, step));

        // BORROW-RELEASE: run the action with ONLY the action cell
        // borrowed — run after the inner-state borrow is released. The
        // Cell-split means the action
        // may freely call set_period/pause/resume on THIS entry's handle
        // (which touch only the Cells), and may re-enter the signal graph.
        {
            let mut action = inner.action.borrow_mut();
            (action)(now);
        } // action borrow released here.

        // POST-ACTION DEADLINE RE-READ (minor-defect fix — off-reschedule):
        // re-read the state AFTER the action so an action that disabled
        // itself (set_period(None) / pause()) reports None, not a stale
        // At(old). With the Cell-split this is a fresh Cell read.
        let post = if inner.period.get().is_some() && !inner.paused.get() {
            inner.next_fire.get()
        } else {
            None
        };
        (true, post)
    }

    #[cfg(any(test, feature = "__test-support"))]
    fn is_armed(&self) -> bool {
        let Some(inner) = self.inner.upgrade() else {
            return false;
        };
        inner.period.get().is_some() && !inner.paused.get() && inner.next_fire.get().is_some()
    }
}

#[inline]
fn deadline_after(now: Instant, delay: Duration) -> Option<Instant> {
    // None represents an unreachable deadline, never an immediately due one.
    now.checked_add(delay)
}

// ─────────────────────────────────────────────────────────────────────
// TimerRegistryInner + TimerRegistry
// ─────────────────────────────────────────────────────────────────────

/// Per-runtime interval registry. Shared via `Rc<RefCell<…>>` so
/// `IntervalHandle::Drop` and `Runtime::advance_intervals*` reach the same
/// vec (exactly the AnimationRegistry shape).
pub(crate) struct TimerRegistryInner {
    /// `(id, boxed-entry)` so `IntervalHandle::drop` deregisters by id.
    entries: Vec<(u64, Box<dyn TimerTickable>)>,
    next_id: u64,
    /// Re-entrancy guard — set during `advance_intervals_at`. A re-entrant
    /// call (action → signal subscriber → re-enter) bails returning
    /// `(false, None)`; the OUTER call is authoritative for the min-fold.
    /// Named `advancing` to MIRROR `AnimationRegistryInner.advancing`
    /// (animation.rs:352) — the field TIMER-2's `advance_intervals_at`
    /// reads/writes (`self.intervals.borrow().advancing`).
    pub(crate) advancing: bool,
}

impl crate::registry_tick::TickRegistry for TimerRegistryInner {
    type Entry = dyn TimerTickable;
    fn entries_mut(&mut self) -> &mut Vec<(u64, Box<Self::Entry>)> {
        &mut self.entries
    }
    fn advancing_mut(&mut self) -> &mut bool {
        &mut self.advancing
    }
}

impl TimerRegistryInner {
    pub(crate) fn new() -> Self {
        Self {
            entries: Vec::new(),
            next_id: 0,
            advancing: false,
        }
    }

    pub(crate) fn register(&mut self, t: Box<dyn TimerTickable>) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.entries.push((id, t));
        id
    }

    pub(crate) fn unregister(&mut self, id: u64) {
        self.entries.retain(|(i, _)| *i != id);
    }

    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn has_armed(&self) -> bool {
        self.entries.iter().any(|(_, t)| t.is_armed())
    }
}

/// Shared handle to the interval registry. `Rc<RefCell<…>>` — the
/// `AnimationRegistry` shape (animation.rs:388).
pub(crate) type TimerRegistry = Rc<RefCell<TimerRegistryInner>>;

pub(crate) struct TimerTick {
    pub(crate) fired: bool,
    pub(crate) earliest: Option<Instant>,
    panics: crate::registry_tick::TickPanics,
}

impl TimerTick {
    pub(crate) fn finish(self) -> (bool, Option<Instant>) {
        self.panics.resume();
        (self.fired, self.earliest)
    }
}

// The shared guard owns detached entries without borrowing the registry during delivery.
pub(crate) fn tick_all(registry: &TimerRegistry, now: Instant) -> TimerTick {
    let mut guard = crate::registry_tick::AdvanceGuard::new(registry);
    let mut result = TimerTick {
        fired: false,
        earliest: None,
        panics: Default::default(),
    };
    let mut retired = Vec::new();
    for (id, entry) in &mut guard.entries {
        match crate::registry_tick::catch_tick(|| entry.tick(now)) {
            Ok((fired, deadline)) => {
                result.fired |= fired;
                if let Some(deadline) = deadline {
                    result.earliest = Some(result.earliest.map_or(deadline, |d| d.min(deadline)));
                }
            }
            Err(payload) => {
                // The action may have written before panicking: still flush its
                // queued work, but permanently retire this failing tickable.
                result.fired = true;
                retired.push(*id);
                result.panics.record("timer", *id, payload);
            }
        }
    }
    // A handle dropped by an action found its entry detached and could not take
    // it out of the registry.
    guard
        .entries
        .retain(|(id, entry)| !retired.contains(id) && entry.is_live());
    drop(guard);
    result
}

// ─────────────────────────────────────────────────────────────────────
// TLS timer-scope stack
// ─────────────────────────────────────────────────────────────────────

thread_local! {
    /// Per-thread stack of timer registries. `Runtime::scope_run` /
    /// `dispatch_event` push (TIMER-2) on entry and pop on exit (RAII).
    /// `interval()` reads the top to find the registry to register into.
    /// Mirrors `ANIMATION_SCOPE_STACK` (animation.rs:390-399).
    static TIMER_SCOPE_STACK: crate::scope_stack::ScopeStack<TimerRegistry> = const { crate::scope_stack::ScopeStack::new() };
}

// Keep the TLS accessor in the framework even when app types monomorphize scope entry.
#[cfg_attr(debug_assertions, inline(never))]
fn with_timer_stack(f: &mut dyn FnMut(&crate::scope_stack::ScopeStack<TimerRegistry>)) {
    TIMER_SCOPE_STACK.with(f);
}

/// Push `registry` and run `f` (RAII pop on return/panic). TIMER-2 calls
/// this from `Runtime::scope_run` / `dispatch_event`. Mirrors
/// `with_animation_scope` (animation.rs:403-415).
///
/// **Pre-registry queue drain.** BEFORE `f` runs, any interval /
/// timeout that was armed while NO registry existed (queued in
/// [`PENDING_TIMERS`]) is drained into `registry` and armed. This is the
/// seam that makes `interval()` / `timeout()` called before `WidgetApp::new`
/// WORK instead of silently no-op'ing: `WidgetApp::new` runs the first
/// `Runtime::scope_run`, which is the first `with_timer_scope` on the thread,
/// so a pre-app `interval()` arms against the new window's per-runtime
/// registry the instant construction begins. Draining here (rather than only
/// at runtime install) also arms a timer queued between windows against the
/// next scope to open. The drain is idempotent: once the queue is empty
/// (every later frame's `with_timer_scope`), it is a no-op.
pub(crate) fn with_timer_scope<R>(registry: &TimerRegistry, f: impl FnOnce() -> R) -> R {
    drain_pending_into(registry);
    crate::scope_stack::ScopeStack::run_with(with_timer_stack, Rc::clone(registry), f)
}

/// Top registry on this thread's stack, if any. `None` outside any
/// `Runtime::scope_run` — before the first window exists (the pre-`WidgetApp`
/// case handled by QUEUEING, see [`arm_or_queue`]), or in a test that
/// never pushed a scope. Mirrors `current_animation_registry`.
///
/// **`None` mid-frame, too.** An effect body that RE-RUNS inside frame step-4
/// `Runtime::flush_signals` sees no timer scope — that flush is wrapped only in
/// `with_window_size_scope_self`, and the frame's first `with_timer_scope` wrap
/// comes later. (`debounce` below predates the queue and still hand-re-pushes
/// its CAPTURED registry around the re-armed one-shot for that reason.) The
/// queue-and-arm on BOTH registries — this one and
/// `animation::current_animation_registry` — makes that a non-issue rather than
/// a footgun: a builder call made there is queued and armed by the next scope,
/// never silently registered with nothing.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn current_timer_registry() -> Option<TimerRegistry> {
    TIMER_SCOPE_STACK.with(|stack| stack.top())
}

// ─────────────────────────────────────────────────────────────────────
// Pre-registry pending queue + handle binding (card C1, primitive since L4)
// ─────────────────────────────────────────────────────────────────────

/// The timer adopter of the shared late-bind primitive
/// ([`crate::late_bind`]): this queue and its animation twin share the ONE
/// primitive, so the queue-then-arm +
/// Weak-only-ownership contract is encoded once. The Weak lives inside the
/// [`arm_or_queue`] closure below (it captures `Weak<TimerInner>`); a handle
/// dropped before the drain leaves a dead upgrade the drain skips — the
/// "dropped-before-registry never fires" load-bearer.
pub(crate) struct TimerBind;

thread_local! {
    /// Per-thread queue of timers armed before any registry existed. Drained
    /// (and armed) by the first [`with_timer_scope`]. Per-thread like the
    /// scope stack; nextest's process-per-test isolates it across tests.
    static PENDING_TIMERS: RefCell<PendingQueue<TimerBind>> =
        const { RefCell::new(PendingQueue::new()) };
}

impl LateBind for TimerBind {
    type Reg = TimerRegistry;
    /// `(registry, id)` — the live registry entry to unregister on `Drop`.
    type Live = (TimerRegistry, u64);
    const REHOMES: bool = true;

    fn is_in(live: &Self::Live, reg: &Self::Reg) -> bool {
        Rc::ptr_eq(&live.0, reg)
    }

    fn try_with_queue<R>(f: impl FnOnce(&mut PendingQueue<Self>) -> R) -> Option<R> {
        // The thread-local is named only in the non-generic fn below
        // (tests/misc_12/conf_tls_outside_hot_patches.rs).
        #[cfg_attr(debug_assertions, inline(never))]
        fn with_queue(f: &mut dyn FnMut(&mut PendingQueue<TimerBind>)) {
            let _ = PENDING_TIMERS.try_with(|q| f(&mut q.borrow_mut()));
        }
        let mut f = Some(f);
        let mut out = None;
        with_queue(&mut |q| {
            out = Some((Option::take(&mut f)
                .expect("with_queue runs its closure once"))(
                q
            ))
        });
        out
    }

    fn teardown(live: Self::Live) {
        let (registry, id) = live;
        // May be mid-tick (an action dropped its own handle, rare). Use
        // try_borrow_mut to tolerate it — VERBATIM the Animated Drop. The
        // detach/reattach in tick_all + the Weak self-evict cover the entry
        // that vanished mid-iteration.
        if let Ok(mut reg) = registry.try_borrow_mut() {
            reg.unregister(id);
        }
    }
}

/// Arm `inner` against the current timer registry if one exists, else QUEUE it
/// so the next `with_timer_scope` arms it. Returns the shared
/// binding the handle stores. Used by BOTH [`interval`] and [`timeout`].
///
/// The arm closure captures `Weak<TimerInner>` (never a strong `Rc`): the
/// handle is the sole strong owner of `TimerInner`, so a handle dropped before
/// the drain leaves a dead upgrade the primitive skips (cancelled). At build
/// time the caller still holds the handle, so the immediate-registry path's
/// upgrade succeeds and registers directly.
fn arm_or_queue(inner: &Rc<TimerInner>) -> Rc<RefCell<Binding<TimerBind>>> {
    arm_in_registry(inner, current_timer_registry())
}

fn arm_in_registry(
    inner: &Rc<TimerInner>,
    registry: Option<TimerRegistry>,
) -> Rc<RefCell<Binding<TimerBind>>> {
    late_bind::arm_or_queue::<TimerBind>(registry, register_into(inner))
}

/// The registration of `inner`, holding it weakly.
fn register_into(
    inner: &Rc<TimerInner>,
) -> impl Fn(&TimerRegistry) -> Option<(TimerRegistry, u64)> + 'static {
    let weak = Rc::downgrade(inner);
    move |registry| {
        let inner = weak.upgrade()?;
        let entry: Box<dyn TimerTickable> = Box::new(TimerEntry {
            inner: Rc::downgrade(&inner),
        });
        let id = registry.borrow_mut().register(entry);
        Some((Rc::clone(registry), id))
    }
}

/// Drain every queued pre-registry timer into `registry`, arming it and
/// promoting its handle binding to `Live`. A handle dropped before this runs
/// leaves a dead `Weak`, which is skipped (the timer is cancelled). Idempotent
/// once the queue is empty.
///
/// **Two callers, and the second one is load-bearing.** The top of
/// [`with_timer_scope`] (covers the pre-`WidgetApp::new` case and the
/// between-windows case), AND — once per frame — `Runtime::tick`'s
/// `drain_pending_timers_and_animations`, immediately after step-4
/// `flush_signals`. Scope entry alone is NOT enough: an IDLE frame (no
/// platform events ⇒ no `dispatch_event`, no `scope_run`, no reactive
/// rebuild) pushes no timer scope ANYWHERE in the tick, so a timer queued by
/// an effect body re-running inside that flush would stay pending
/// indefinitely and would never be ticked by `advance_intervals_at`.
pub(crate) fn drain_pending_into(registry: &TimerRegistry) {
    late_bind::drain_pending_into::<TimerBind>(registry);
}

/// Keep every timer made outside all windows running when the window that
/// took it closes: `next` takes it, or the next window to open.
pub(crate) fn rehome(closing: &TimerRegistry, next: Option<&TimerRegistry>) {
    late_bind::rehome::<TimerBind>(closing, next);
}

// ─────────────────────────────────────────────────────────────────────
// IntervalHandle + interval() builder
// ─────────────────────────────────────────────────────────────────────

/// Handle to a live interval. Holds the `Rc<TimerInner>` (the registry
/// holds a `Weak`), so dropping the handle self-evicts the entry next tick.
/// Re-armable: `set_period(None)` turns it OFF without dropping it.
#[must_use = "Dropping this timer owner cancels scheduled callbacks; retain it for the timer lifetime"]
pub struct IntervalHandle {
    inner: Rc<TimerInner>,
    binding: Rc<RefCell<Binding<TimerBind>>>,
}

impl IntervalHandle {
    /// Set the period. `None` ⇒ OFF (handle stays alive + re-armable).
    /// `Some(p)` ⇒ re-arm: anchor `next_fire = openapp_platform::clock::now() + p`
    /// (the same FRAME-clock anchoring the builder uses — see [`interval`]'s
    /// Anchoring note; deterministic ticks come from `advance_intervals_at(now)`).
    ///
    /// `p` is clamped up to [`MIN_PERIOD`] (the scheduling floor) so a
    /// zero/sub-floor period cannot collapse `next_fire` onto the firing
    /// tick and busy-loop (#09).
    pub fn set_period(&self, period: Option<Duration>) {
        match period {
            None => self.inner.period.set(None),
            Some(p) => {
                let p = floor_period(p);
                self.inner.period.set(Some(p));
                if !self.inner.paused.get() {
                    self.inner
                        .next_fire
                        .set(deadline_after(openapp_platform::clock::now(), p));
                }
            }
        }
    }

    /// Stop firing (handle alive). Idempotent.
    pub fn pause(&self) {
        self.inner.paused.set(true);
    }

    /// Resume firing, re-anchoring `next_fire = now() + period` (no
    /// catch-up). Idempotent. No-op if OFF (`period == None`).
    pub fn resume(&self) {
        if !self.inner.paused.replace(false) {
            return;
        }
        if let Some(p) = self.inner.period.get() {
            self.inner
                .next_fire
                .set(deadline_after(openapp_platform::clock::now(), p));
        }
    }
}

impl Drop for IntervalHandle {
    fn drop(&mut self) {
        late_bind::teardown_binding(&self.binding);
    }
}

/// Register a repeating interval against the current timer scope. The
/// `action` runs on the main thread each time `now >= next_fire`, with
/// `next_fire` re-anchored to `now + period` after each fire (J3).
///
/// **Scope binding (no silent no-op).** Called inside a
/// `Runtime::scope_run` (the production path — TIMER-2 wires the timer scope
/// there), the interval registers with the per-window runtime immediately.
/// Called BEFORE any registry exists (the consumer's autosave armed before
/// `WidgetApp::new`, or a test that has not pushed a scope), it is QUEUED and
/// armed by the first `with_timer_scope` — i.e. the moment `WidgetApp::new`
/// begins construction. The call therefore CANNOT silently fail to register.
/// Dropping the handle before that first scope cancels the queued arm cleanly
/// (the queue holds only a `Weak`).
///
/// **Anchoring — the ONE frame clock.** `next_fire` is anchored to
/// `openapp_platform::clock::now() + period` at construction: the SAME
/// injectable frame clock every time-driven path reads (animation deltas,
/// overlay tweens, autohide deadlines), NOT a private `Instant::now()`. In
/// production that clock IS `Instant::now()`; under the `HeadlessHarness` it
/// is the harness's synthetic clock, so `HeadlessHarness::advance(delta)`
/// fast-forwards intervals, timeouts and the [`debounce`] built over `timeout`
/// by exactly `delta` — WITHOUT real wall time passing and WITHOUT a second
/// clock or a per-timer flag. Ticks
/// are deterministic via `advance_intervals_at(now)`. This is also why the J6
/// witnesses' first (`t0`) tick does NOT fire: `t0` is sampled AFTER
/// `interval()`, so `t0 < construct_now + period`.
///
/// Headless harnesses are supplied by __test-support builds.
///
/// **Minimum period.** `period` is clamped up to [`MIN_PERIOD`] (the
/// scheduling floor). A `Duration::ZERO` / sub-floor period would otherwise
/// re-anchor `next_fire` onto each firing tick's own instant and fire on
/// every frame — a `ControlFlow::Poll` CPU busy-loop (#09). A floored
/// interval fires at most once per `MIN_PERIOD` instead.
/// A delay beyond the platform clock's range stays dormant until reconfigured.
pub fn interval(period: Duration, action: impl FnMut() + 'static) -> IntervalHandle {
    let mut action = action;
    repeating(period, arm_or_queue, move |_| {
        Box::new(move |_: Instant| action())
    })
}

/// [`interval`] for work that belongs to the app and not to the window whose
/// handler happens to start it, such as the recovery snapshots of a document:
/// it goes on in another window when that one closes or is hidden.
pub(crate) fn app_interval(period: Duration, action: impl FnMut() + 'static) -> IntervalHandle {
    let mut action = action;
    let arm = |inner: &Rc<TimerInner>| {
        late_bind::arm_outside::<TimerBind>(current_timer_registry(), register_into(inner))
    };
    repeating(period, arm, move |_| Box::new(move |_: Instant| action()))
}

/// A repeating interval whose `action` returns whether it should keep
/// running: on `false` the interval DISARMS itself (the OFF state,
/// `period = None` — the same state `IntervalHandle::set_period(None)`
/// sets; a later `set_period(Some(..))` re-arms it). Crate-private:
/// [`ScopedResource::auto_refresh`](crate::ScopedResource::auto_refresh) gates
/// its fetch on the resource's liveness and retires its own interval once the
/// resource's owner is disposed, even while the caller still holds the handle.
pub(crate) fn interval_while(
    period: Duration,
    action: impl FnMut() -> bool + 'static,
) -> IntervalHandle {
    let mut action = action;
    repeating(period, arm_or_queue, move |me| {
        Box::new(move |_: Instant| {
            if !action() {
                // The entry is mid-tick (the registry holds an upgraded
                // `Rc`), so the upgrade succeeds; the post-action deadline
                // re-read then reports the interval disarmed.
                if let Some(inner) = me.upgrade() {
                    inner.period.set(None);
                }
            }
        })
    })
}

/// The one repeating-interval constructor behind [`interval`] and
/// [`interval_while`]: `make_action` receives a `Weak` to the entry it drives
/// (never a strong `Rc` — the handle stays the sole owner), and `arm` registers it.
fn repeating(
    period: Duration,
    arm: impl FnOnce(&Rc<TimerInner>) -> Rc<RefCell<Binding<TimerBind>>>,
    make_action: impl FnOnce(Weak<TimerInner>) -> Box<dyn FnMut(Instant) + 'static>,
) -> IntervalHandle {
    let period = floor_period(period);
    let inner = Rc::new_cyclic(|me: &Weak<TimerInner>| TimerInner {
        action: RefCell::new(make_action(me.clone())),
        period: Cell::new(Some(period)),
        next_fire: Cell::new(deadline_after(openapp_platform::clock::now(), period)),
        paused: Cell::new(false),
        // Repeating: each fire re-anchors `next_fire = now + period` (J3).
        repeating: Cell::new(true),
    });
    let binding = arm(&inner);
    IntervalHandle { inner, binding }
}

// ─────────────────────────────────────────────────────────────────────
// TimerHandle + timeout() one-shot builder (B4 / p61-05)
// ─────────────────────────────────────────────────────────────────────

/// Cancel-on-drop handle to a pending ONE-shot `timeout()`. The one-shot
/// analogue of [`IntervalHandle`]: it holds the `Rc<TimerInner>` (the
/// registry holds a `Weak`), so dropping it BEFORE the deadline unregisters
/// the entry — it never ticks → never fires (the cancel-before-deadline
/// observable, and the mechanism [`debounce`] uses to cancel a superseded
/// pending flush).
///
/// A one-shot is NOT re-armable (that is what [`interval`] is for), so this
/// type intentionally exposes NO `set_period`/`pause`/`resume` surface — it
/// is a pure disarm-on-drop handle. It is a DISTINCT public type from
/// `IntervalHandle` so the type system prevents mixing one-shot and
/// repeating handles.
#[must_use = "Dropping this timer owner cancels scheduled callbacks; retain it for the timer lifetime"]
pub struct TimerHandle {
    /// Held so the `Weak` in the registry entry stays upgradeable until the
    /// handle drops; never read directly (the action lives inside it). The
    /// underscore-free name keeps it symmetric with `IntervalHandle`.
    #[allow(dead_code)]
    inner: Rc<TimerInner>,
    binding: Rc<RefCell<Binding<TimerBind>>>,
}

impl Drop for TimerHandle {
    fn drop(&mut self) {
        // Same teardown as `IntervalHandle`: unregister from the live registry
        // (mid-tick-tolerant via `try_borrow_mut`), or remove the queued slot
        // for a one-shot dropped before any registry armed it — either way the
        // pending flush never fires (the cancel-on-drop `debounce` relies on).
        late_bind::teardown_binding(&self.binding);
    }
}

/// Register a ONE-shot timer against the current timer scope: fire `f`
/// exactly ONCE after `delay`, then self-evict. Dropping the returned
/// [`TimerHandle`] before the deadline cancels the one-shot: `f` never runs.
/// Keep the handle alive for as long as the timeout should stay armed.
///
/// **One-shot vs repeating.** `timeout` takes `impl FnOnce()` (fires once),
/// distinct from [`interval`]'s `impl FnMut()` (fires repeatedly). It
/// registers a NON-repeating entry (`repeating = false`): the firing tick
/// flips the entry to the OFF state (`period = None`) and SKIPS the
/// re-anchor, so it fires exactly once and never re-arms.
///
/// **Scope binding / anchoring** are identical to [`interval`]: it rides the
/// same per-runtime `TimerRegistry` / TLS scope / `tick_all` /
/// `advance_intervals_at` machinery, anchored to
/// `openapp_platform::clock::now() + delay` at construction — the ONE
/// injectable frame clock, NOT a private `Instant::now()` (see [`interval`]'s
/// Anchoring note). So `HeadlessHarness::advance` fast-forwards a `timeout`
/// (and the [`debounce`] built over it) exactly as it does an `interval`;
/// ticks are deterministic via `advance_intervals_at(now)`.
/// A `timeout()` armed before any registry exists is QUEUED and armed by the
/// first `with_timer_scope` (identical to [`interval`]); dropping its
/// handle before then cancels the queued one-shot cleanly.
/// A delay beyond the platform clock's range stays dormant until dropped.
pub fn timeout(delay: Duration, f: impl FnOnce() + 'static) -> TimerHandle {
    // FnOnce → adapt to the `TimerInner` FnMut action slot via a take-once
    // `Option`. The fire-once seam in `TimerEntry::tick` already guarantees a
    // non-repeating entry fires at most once; this `Option` guard is
    // belt-and-suspenders (and makes the closure a valid `FnMut`).
    let mut once = Some(f);
    let inner = Rc::new(TimerInner {
        action: RefCell::new(Box::new(move |_| {
            if let Some(f) = once.take() {
                f();
            }
        })),
        period: Cell::new(Some(delay)),
        next_fire: Cell::new(deadline_after(openapp_platform::clock::now(), delay)),
        paused: Cell::new(false),
        // NON-repeating: the fire flips `period = None` and self-evicts
        // instead of re-anchoring — the fire-once discriminator.
        repeating: Cell::new(false),
    });
    let binding = arm_or_queue(&inner);
    TimerHandle { inner, binding }
}

/// Arm one exact absolute deadline against its captured owner. No clock read,
/// duration floor or ambient/pending-registry selection occurs on this path.
/// The callback receives the actual TimerEntry tick, which may be later than due.
pub(crate) fn timeout_at_bound(
    registry: &TimerRegistry,
    deadline: Instant,
    f: impl FnOnce(Instant) + 'static,
) -> TimerHandle {
    let mut once = Some(f);
    let inner = Rc::new(TimerInner {
        action: RefCell::new(Box::new(move |now| {
            if let Some(f) = once.take() {
                f(now);
            }
        })),
        // The one-shot branch only needs Some to represent armed; the exact
        // absolute deadline above is authoritative, including due-now requests.
        period: Cell::new(Some(Duration::ZERO)),
        next_fire: Cell::new(Some(deadline)),
        paused: Cell::new(false),
        repeating: Cell::new(false),
    });
    let binding = arm_in_registry(&inner, Some(Rc::clone(registry)));
    TimerHandle { inner, binding }
}

// ─────────────────────────────────────────────────────────────────────
// debounce() — trailing-debounce derived signal (B4 / p61-05)
// ─────────────────────────────────────────────────────────────────────

/// Trailing-debounce combinator: returns a read-only signal that follows
/// `input` after a pause. An internal effect re-arms a [`timeout`] on every
/// `input` change and writes the OUTPUT only after `delay` elapses with NO
/// further change (settles after a pause).
///
/// The output starts at the input's current value and is written only when
/// the input changes; the effect's registration run arms nothing.
///
/// On each `input` change the internal `effect`:
/// 1. drops the prior pending [`TimerHandle`] (cancelling the not-yet-fired
///    flush — the cancel-on-drop path), then
/// 2. arms a fresh `timeout(delay, move || output.set(latest_input))`.
///
/// A burst of N changes arms-and-cancels N−1 times; only the LAST `timeout`
/// survives to fire after `delay`, so the output carries exactly ONE trailing
/// value per quiet period == the last input. The output is observable through
/// the same signal flush the timer tick drives, so a `debounce`
/// output settles within the synchronous tick that fires its surviving
/// `timeout`.
///
/// **Testability.** Because the internal `timeout` anchors on the injectable
/// frame clock (see [`timeout`] / [`interval`] Anchoring), a `debounce` under
/// the headless harness fast-forwards on the SYNTHETIC clock:
/// `HeadlessHarness::advance` past `delay` fires the surviving one-shot ONCE,
/// so a test feeds a burst and jumps the clock rather than sleeping `delay` per
/// keystroke of real time.
///
/// `T: Clone` is required because the deferred fire reads the captured
/// last-input value and `set`s a clone of it. Lives in `openapp-widget` (it
/// needs the `TimerRegistry` + `Signal`); no new dependency edge.
///
/// **Scope binding (why the registry is captured at construction).**
/// `debounce` is called inside a `Runtime::scope_run` (the timer TLS scope is
/// active there). The internal `effect`, however, RE-RUNS during
/// the signal flush (frame step 4), which is NOT wrapped in a timer
/// scope — so a bare `timeout()` inside the effect would see
/// `current_timer_registry() == None` and orphan. We therefore CAPTURE the
/// registry once at construction and RE-PUSH it (`with_timer_scope`) around the
/// `timeout()` arm inside the effect, so every re-armed one-shot registers with
/// the SAME per-runtime registry that `advance_intervals_at` ticks. Outside any
/// scope (tests that never push a timer scope) the captured registry is `None`;
/// the re-armed one-shot is then QUEUED instead of registered, so the
/// debounce is inert until some scope opens on the thread (never, in a
/// runtime-less test).
pub fn debounce<T: Clone + Send + 'static>(
    input: impl Into<openapp_signals::ReadSignal<T>>,
    delay: Duration,
) -> openapp_signals::ReadSignal<T> {
    // Any readable signal debounces: a `Signal`, a `derived` output, a getter.
    let input: openapp_signals::ReadSignal<T> = input.into();
    // Internal output, seeded from the current input.
    let output = Signal::new(input.get());
    // Capture the per-runtime registry NOW (the timer scope is active during
    // this `debounce(..)` call inside `scope_run`); the effect re-runs during
    // flush with NO timer scope, so it must re-establish this scope itself.
    let captured_registry = current_timer_registry();
    // The held pending one-shot, cancel-and-replaced on each input change.
    let pending: Rc<RefCell<Option<TimerHandle>>> = Rc::new(RefCell::new(None));
    let pending_for_effect = Rc::clone(&pending);
    // `effect` (NOT `root_effect`): home the bridge effect in the
    // CURRENTLY-ACTIVE scope — the same scope that owns the returned `output`
    // signal. Two facts make this both leak-safe AND functionally correct:
    //   * When `debounce` is called inside a long-lived runtime scope
    //     (the production path — `Runtime::scope_run` installs the per-window
    //     `SignalScope` that lives for the window's lifetime), the bridge
    //     effect lives exactly as long as that runtime, so the returned
    //     `Signal` keeps settling for the whole window lifetime.
    //   * When `debounce` is called inside a TRANSIENT per-build scope (a
    //     search field rebuilt on navigation), the bridge effect is swept by
    //     that scope's `Drop` — together with the now-dead `output` signal it
    //     fed. Homing it in the never-disposed default scope (the old
    //     `root_effect`) made the bridge UNREACHABLE for that sweep, so every
    //     such rebuild leaked one Effect cell forever (BUG #06).
    // The effect READS `input` (subscribing it) so each change re-runs this
    // body.
    // The registration run only subscribes: `output` already holds the seed, so
    // arming a one-shot there would re-write the seed after `delay` (a spurious
    // change notification). Only input changes arm.
    let registered = std::cell::Cell::new(false);
    effect({
        let output = output.clone();
        move || {
            let latest = input.get();
            if !registered.replace(true) {
                return;
            }
            // Cancel the prior pending flush (drop disarms it) BEFORE arming the
            // fresh one — so a burst leaves exactly one armed `timeout`.
            *pending_for_effect.borrow_mut() = None;
            let out = output.clone();
            let next = latest.clone();
            // Re-arm the one-shot under the CAPTURED registry's scope so it
            // registers with the runtime that ticks it (flush has no timer scope).
            let handle = match captured_registry.as_ref() {
                Some(registry) => with_timer_scope(registry, || {
                    timeout(delay, move || {
                        out.set(next);
                    })
                }),
                // No captured registry (a debounce built with no timer scope —
                // tests only; production `debounce` is built inside
                // `scope_run`). The one-shot is QUEUED (card C1) rather than
                // orphaned, so the debounce stays inert only until some scope
                // opens on this thread — which never happens in a runtime-less
                // test. The `pending` cell cancel-replaces, so at most one
                // queued one-shot lingers.
                None => timeout(delay, move || {
                    out.set(next);
                }),
            };
            *pending_for_effect.borrow_mut() = Some(handle);
        }
    });
    // Tie the bridge effect's lifetime to the returned `output` signal by
    // homing BOTH in the SAME (currently-active) scope and leaving that scope
    // as the SOLE owner of the effect: the guard-less `effect` returns no
    // handle, so ONLY the active `SignalScope` owns it (a guarded handle
    // dropped on return would EAGERLY dispose the effect, killing the live
    // debounce immediately and masking the scope sweep).
    // Because the effect is now scope-owned (`effect`, NOT `root_effect`), a
    // transient per-build scope's `Drop` sweeps it together with the dead
    // `output` signal it fed, and a long-lived runtime scope keeps it settling
    // for the window's lifetime. (BUG #06: the old `root_effect` homed the
    // bridge in the never-swept DEFAULT scope, so this persist leaked one
    // Effect cell per call forever.) The pending `TimerHandle` stays alive
    // inside the `pending` cell the effect captured.
    output.read_only()
}

// ─────────────────────────────────────────────────────────────────────
// Inline behavioral unit tests (this card's own greenability proof)
// ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    /// Build a fresh registry + scope it, build the interval inside, and
    /// hand back (registry, handle, fire-counter). Mirrors how a runtime
    /// would push the timer scope before constructing intervals.
    fn build(period: Duration) -> (TimerRegistry, IntervalHandle, Rc<Cell<u32>>) {
        let registry: TimerRegistry = Rc::new(RefCell::new(TimerRegistryInner::new()));
        let counter = Rc::new(Cell::new(0u32));
        let c = Rc::clone(&counter);
        let handle = with_timer_scope(&registry, || {
            interval(period, move || {
                c.set(c.get() + 1);
            })
        });
        (registry, handle, counter)
    }

    #[test]
    fn active_resume_preserves_deadline() {
        let (registry, handle, _) = build(Duration::from_secs(1));
        // Advance the real scheduling path into the synthetic future. A broken
        // resume would reanchor to wall time even on a coarse clock.
        let (_, due) = tick_all(&registry, Instant::now() + Duration::from_secs(5)).finish();
        handle.resume();
        handle.resume();
        let (_, after_resume) = tick_all(&registry, Instant::now()).finish();
        assert_eq!(after_resume, due);
    }

    #[test]
    fn oversized_timers_never_fire_early() {
        let (registry, _handle, counter) = build(Duration::MAX);
        let once = Rc::new(Cell::new(false));
        let fired = Rc::clone(&once);
        let _timeout = with_timer_scope(&registry, || {
            timeout(Duration::MAX, move || fired.set(true))
        });
        let (ran, deadline) =
            tick_all(&registry, Instant::now() + Duration::from_secs(100)).finish();
        assert!(!ran);
        assert!(deadline.is_none());
        assert_eq!(counter.get(), 0);
        assert!(!once.get());
    }

    #[test]
    fn oversized_rearm_and_paused_resume_stay_dormant_until_reconfigured() {
        let (registry, handle, counter) = build(Duration::from_secs(1));
        for paused in [false, true] {
            if paused {
                handle.pause();
            }
            handle.set_period(Some(Duration::MAX));
            handle.resume();
            let (fired, due) =
                tick_all(&registry, Instant::now() + Duration::from_secs(100)).finish();
            assert!(!fired);
            assert!(due.is_none());
        }
        assert_eq!(counter.get(), 0);
        handle.set_period(Some(Duration::from_secs(1)));
        assert!(
            tick_all(&registry, Instant::now() + Duration::from_secs(2))
                .finish()
                .0
        );
        assert_eq!(counter.get(), 1);
    }

    /// (a) No fire before the deadline; the armed deadline is reported.
    /// (b) Fires once AT the deadline, re-anchored strictly past it.
    #[test]
    fn no_fire_before_deadline_then_fires_and_reanchors() {
        let construct = Instant::now();
        let (registry, _handle, counter) = build(Duration::from_secs(5));

        // (a) tick at construct+1s ⇒ no fire, armed deadline ≈ construct+5s.
        let (fired, d) = tick_all(&registry, construct + Duration::from_secs(1)).finish();
        assert!(!fired, "must NOT fire before the deadline");
        assert_eq!(counter.get(), 0, "action must not have run yet");
        let d = d.expect("armed interval must report a deadline");
        // The deadline was anchored at construct(real-now)+5s, slightly
        // after `construct`. Assert it is in the future relative to the
        // (false) tick instant and bounded above the period.
        assert!(
            d > construct + Duration::from_secs(1),
            "armed deadline must be in the future of the no-fire tick"
        );
        assert!(
            d >= construct + Duration::from_secs(4),
            "armed deadline must be ~5s out (allow construction skew)"
        );

        // (b) tick AT the reported deadline ⇒ fires once, re-anchored
        // strictly past it. Use the deadline `d` reported in (a) (the
        // real anchor = construct(real-now)+5s) so construction skew is
        // absorbed exactly — `now >= next_fire` then holds.
        let fire_now = d;
        let (fired, d2) = tick_all(&registry, fire_now).finish();
        assert!(fired, "must fire at-or-after the deadline");
        assert_eq!(counter.get(), 1, "action ran exactly once");
        let d2 = d2.expect("still armed after a fire");
        assert!(
            d2 > fire_now,
            "re-anchored deadline must be strictly AFTER the fire instant (J3, no At(now) collapse)"
        );
        assert_eq!(
            d2,
            fire_now + Duration::from_secs(5),
            "re-anchored to now + period exactly"
        );
    }

    /// (c) Parked across 10 periods ⇒ a SINGLE tick fires exactly ONCE
    /// (J3 no-catch-up-storm) and re-anchors to now+period, not a burst.
    #[test]
    fn parked_across_many_periods_fires_once_not_a_burst() {
        let construct = Instant::now();
        let (registry, _handle, counter) = build(Duration::from_secs(1));

        // One tick 10 periods late.
        let fire_now = construct + Duration::from_secs(10);
        let (fired, d) = tick_all(&registry, fire_now).finish();
        assert!(fired, "the overdue tick fires");
        assert_eq!(
            counter.get(),
            1,
            "EXACTLY ONE fire for a 10-period park (no catch-up burst)"
        );
        let d = d.expect("still armed");
        assert_eq!(
            d,
            fire_now + Duration::from_secs(1),
            "re-anchored ONE period out, not 10 periods of catch-up"
        );

        // A second tick a further period later fires exactly once more.
        let (fired2, _) = tick_all(&registry, fire_now + Duration::from_secs(1)).finish();
        assert!(fired2);
        assert_eq!(counter.get(), 2, "one more fire, still no burst");
    }

    /// (d) `set_period(None)` ⇒ OFF: a subsequent overdue tick neither
    /// fires nor reports a deadline.
    #[test]
    fn set_period_none_turns_off_no_fire_no_deadline() {
        let construct = Instant::now();
        let (registry, handle, counter) = build(Duration::from_secs(1));

        handle.set_period(None);

        let (fired, d) = tick_all(&registry, construct + Duration::from_secs(100)).finish();
        assert!(!fired, "OFF interval must not fire");
        assert_eq!(counter.get(), 0, "action never ran");
        assert!(d.is_none(), "OFF interval reports NO armed deadline");
        assert!(
            !registry.borrow().has_armed(),
            "registry has no armed entry"
        );
    }

    /// (e) pause/resume round-trip: paused ⇒ no fire; resume re-arms and
    /// fires at the new anchor.
    #[test]
    fn pause_then_resume_round_trip() {
        let construct = Instant::now();
        let (registry, handle, counter) = build(Duration::from_secs(1));

        handle.pause();
        let (fired, d) = tick_all(&registry, construct + Duration::from_secs(5)).finish();
        assert!(!fired, "paused interval must not fire");
        assert_eq!(counter.get(), 0);
        assert!(d.is_none(), "paused interval reports no armed deadline");
        assert!(!registry.borrow().has_armed());

        // Resume re-anchors next_fire = now()+period. Ticking strictly
        // before that anchor must NOT fire; ticking well past it fires.
        handle.resume();
        assert!(registry.borrow().has_armed(), "resumed interval is armed");
        let resume_anchor = Instant::now();
        let (fired_after, _) = tick_all(&registry, resume_anchor + Duration::from_secs(5)).finish();
        assert!(fired_after, "resumed interval fires past its new anchor");
        assert_eq!(counter.get(), 1, "exactly one fire after resume");
    }

    /// An action that disables ITSELF via `set_period(None)` reports
    /// `None` post-fire (off-reschedule fix — no stale At(old) leak). The
    /// Cell-split makes the re-entrant `set_period` borrow-safe.
    #[test]
    fn action_disables_self_reports_none_after_fire() {
        let registry: TimerRegistry = Rc::new(RefCell::new(TimerRegistryInner::new()));
        let construct = Instant::now();

        // The handle is shared into the action via Rc<RefCell<Option<_>>>
        // so the action can flip itself OFF mid-fire.
        let slot: Rc<RefCell<Option<IntervalHandle>>> = Rc::new(RefCell::new(None));
        let slot_for_action = Rc::clone(&slot);
        let handle = with_timer_scope(&registry, || {
            interval(Duration::from_secs(1), move || {
                if let Some(h) = slot_for_action.borrow().as_ref() {
                    h.set_period(None);
                }
            })
        });
        *slot.borrow_mut() = Some(handle);

        let (fired, post) = tick_all(&registry, construct + Duration::from_secs(2)).finish();
        assert!(fired, "fired once");
        assert!(
            post.is_none(),
            "action disabled itself → post-fire deadline is None, not a stale At(old)"
        );
    }

    /// Dropping the handle self-evicts the entry on the next tick (failed
    /// Weak upgrade) AND the Drop deregisters it from the registry.
    #[test]
    fn dropped_handle_deregisters_and_self_evicts() {
        let registry: TimerRegistry = Rc::new(RefCell::new(TimerRegistryInner::new()));
        let (handle, counter) = {
            let counter = Rc::new(Cell::new(0u32));
            let c = Rc::clone(&counter);
            let handle = with_timer_scope(&registry, || {
                interval(Duration::from_secs(1), move || {
                    c.set(c.get() + 1);
                })
            });
            (handle, counter)
        };
        assert_eq!(registry.borrow().len(), 1, "registered one entry");

        drop(handle);
        // Drop deregistered it immediately.
        assert_eq!(registry.borrow().len(), 0, "Drop deregistered the entry");

        // A tick after drop fires nothing.
        let (fired, d) = tick_all(&registry, Instant::now()).finish();
        assert!(!fired);
        assert_eq!(counter.get(), 0, "dropped interval never fired");
        assert!(d.is_none());
    }

    /// GAP 3: `set_period(Some(p))` re-arms an OFF interval (the
    /// `period.set(Some)` arm) AND the inner `if !paused` guard
    /// (timer.rs:320-327) SKIPS the re-anchor while paused.
    ///
    /// ARM 1 — re-arm an OFF interval: `set_period(None)` turns it OFF
    /// (no armed deadline); `set_period(Some(3s))` re-arms it with a fresh
    /// `now()+3s` anchor WITHOUT firing; firing AT that reported anchor
    /// fires exactly once and re-anchors to `fire_now + 3s` EXACTLY.
    ///
    /// ARM 2 — paused blocks re-arm: `pause()` then `set_period(Some(3s))`
    /// leaves the entry NOT armed (the `!paused` guard skips the
    /// re-anchor) and an overdue tick returns `(false, None)`.
    #[test]
    fn set_period_some_rearms_off_interval_respecting_pause_guard() {
        // ─── ARM 1: re-arm an OFF interval ───
        let (registry, handle, counter) = build(Duration::from_secs(1));

        // Turn OFF: no armed deadline, an overdue tick neither fires nor
        // reports a deadline.
        handle.set_period(None);
        assert!(
            !registry.borrow().has_armed(),
            "set_period(None) → entry is OFF (not armed)"
        );
        let (fired_off, d_off) =
            tick_all(&registry, Instant::now() + Duration::from_secs(100)).finish();
        assert!(!fired_off, "OFF interval must not fire");
        assert_eq!(counter.get(), 0, "action never ran while OFF");
        assert!(d_off.is_none(), "OFF interval reports NO armed deadline");

        // Re-arm with a fresh period. The `Some(p)` arm anchors
        // next_fire = Instant::now()+3s (the !paused guard runs).
        handle.set_period(Some(Duration::from_secs(3)));
        assert!(
            registry.borrow().has_armed(),
            "set_period(Some(3s)) re-armed the OFF entry"
        );

        // A no-fire tick BEFORE the fresh anchor: reports the armed
        // deadline (≈ rearm-now + 3s) without firing. Use the reported
        // deadline as the exact anchor so construction skew is absorbed.
        let probe = Instant::now() + Duration::from_secs(1);
        let (fired_probe, d_probe) = tick_all(&registry, probe).finish();
        assert!(!fired_probe, "must NOT fire before the fresh re-arm anchor");
        assert_eq!(counter.get(), 0, "no fire yet after re-arm");
        let anchor = d_probe.expect("re-armed interval reports a fresh deadline");
        assert!(
            anchor > probe,
            "fresh anchor is in the future of the no-fire tick"
        );

        // Fire AT the reported anchor: fires exactly once and re-anchors
        // to fire_now + 3s EXACTLY (J3 re-anchor to now + period).
        let fire_now = anchor;
        let (fired, d2) = tick_all(&registry, fire_now).finish();
        assert!(fired, "fires at-or-after the fresh re-arm deadline");
        assert_eq!(counter.get(), 1, "action ran exactly once after re-arm");
        let d2 = d2.expect("still armed after the re-armed fire");
        assert_eq!(
            d2,
            fire_now + Duration::from_secs(3),
            "re-anchored to fire_now + 3s EXACTLY (the re-armed period)"
        );

        // ─── ARM 2: paused blocks the re-arm re-anchor ───
        let (registry2, handle2, counter2) = build(Duration::from_secs(1));

        handle2.pause();
        // set_period(Some) while paused: the `if !paused` guard SKIPS the
        // re-anchor, so the entry is NOT armed.
        handle2.set_period(Some(Duration::from_secs(3)));
        assert!(
            !registry2.borrow().has_armed(),
            "set_period(Some) while paused must NOT arm (the !paused guard skips the re-anchor)"
        );

        // An overdue tick returns (false, None): paused → tick bails before
        // any fire / deadline report.
        let (fired_p, d_p) =
            crate::timer::tick_all(&registry2, Instant::now() + Duration::from_secs(100)).finish();
        assert!(!fired_p, "paused re-armed interval must not fire");
        assert_eq!(counter2.get(), 0, "action never ran while paused");
        assert!(
            d_p.is_none(),
            "paused entry reports NO armed deadline — (false, None)"
        );
    }

    /// An action may drop any timer, its own included. The entries are out of
    /// the registry while they tick, so the drop cannot take its entry out.
    #[test]
    fn a_timer_dropped_by_an_action_leaves_the_registry() {
        let registry: TimerRegistry = Rc::new(RefCell::new(TimerRegistryInner::new()));
        let start = Instant::now();
        let other: Rc<RefCell<Option<IntervalHandle>>> = Rc::default();
        let victim = Rc::clone(&other);
        let _first = with_timer_scope(&registry, || {
            let first = interval(Duration::from_secs(1), move || drop(victim.take()));
            *other.borrow_mut() = Some(interval(Duration::from_secs(1), || {}));
            first
        });
        assert_eq!(registry.borrow().len(), 2);
        let _ = tick_all(&registry, start + Duration::from_secs(2)).finish();
        assert_eq!(registry.borrow().len(), 1);
    }

    /// Min-fold across multiple armed entries reports the EARLIEST
    /// deadline (a `max` fold would flip this assertion).
    #[test]
    fn tick_all_min_folds_earliest_deadline() {
        let registry: TimerRegistry = Rc::new(RefCell::new(TimerRegistryInner::new()));
        let construct = Instant::now();
        let (_h_long, _h_short) = with_timer_scope(&registry, || {
            let long = interval(Duration::from_secs(10), || {});
            let short = interval(Duration::from_secs(2), || {});
            (long, short)
        });

        // Tick before either deadline: report the EARLIER (short, ~2s).
        let (fired, d) = tick_all(&registry, construct + Duration::from_millis(500)).finish();
        assert!(!fired, "neither fires yet");
        let d = d.expect("two armed entries report a deadline");
        assert!(
            d <= construct + Duration::from_secs(3),
            "min-fold must report the ~2s deadline, not the ~10s one"
        );
    }

    fn pending_len() -> usize {
        PENDING_TIMERS.with(|q| q.borrow().len())
    }

    /// CARD C1 — an `interval()` armed with NO registry on the stack is QUEUED
    /// (not silently dropped), and the FIRST `with_timer_scope` drains it into
    /// that registry and arms it, so a subsequent `tick_all` fires it. This is
    /// the registry-level analogue of the `WidgetApp::new` witness.
    #[test]
    fn queued_before_scope_arms_on_first_scope_and_fires() {
        // No timer scope on the stack — the pre-`WidgetApp::new` case.
        assert!(current_timer_registry().is_none(), "precondition: no scope");
        let before = pending_len();

        let counter = Rc::new(Cell::new(0u32));
        let c = Rc::clone(&counter);
        let construct = Instant::now();
        let _handle = interval(Duration::from_secs(5), move || {
            c.set(c.get() + 1);
        });

        assert_eq!(
            pending_len(),
            before + 1,
            "an interval armed with no registry must be QUEUED, not dropped"
        );

        // A registry comes up. `with_timer_scope` drains + arms.
        let registry: TimerRegistry = Rc::new(RefCell::new(TimerRegistryInner::new()));
        with_timer_scope(&registry, || {});

        assert_eq!(pending_len(), before, "the drain empties the pending slot");
        assert_eq!(
            registry.borrow().len(),
            1,
            "the queued interval is now armed against the registry"
        );
        assert!(
            registry.borrow().has_armed(),
            "the drained interval is armed"
        );

        // It fires past its (construction-anchored) deadline, exactly once.
        let (fired, _) = tick_all(&registry, construct + Duration::from_secs(6)).finish();
        assert!(fired, "the drained interval fires past its deadline");
        assert_eq!(counter.get(), 1, "fired exactly once");
    }

    /// CARD C1 — dropping the handle BEFORE any registry drains the queue
    /// removes the pending slot (no leak) AND arms nothing when a registry
    /// later comes up (no fire). The queue holds a `Weak`, so even the slot
    /// removal aside, the drained upgrade is dead.
    #[test]
    fn dropped_before_scope_leaves_no_pending_and_never_arms() {
        assert!(current_timer_registry().is_none(), "precondition: no scope");
        let before = pending_len();

        let counter = Rc::new(Cell::new(0u32));
        let c = Rc::clone(&counter);
        let handle = interval(Duration::from_secs(1), move || {
            c.set(c.get() + 1);
        });
        assert_eq!(pending_len(), before + 1, "queued once");

        drop(handle);
        assert_eq!(
            pending_len(),
            before,
            "dropping the handle removes the queued slot — NO leak (AP#18: \
             reverting the Pending-arm slot removal in `late_bind::teardown_binding` leaves \
             this at before+1)"
        );

        // A registry comes up: nothing to arm.
        let registry: TimerRegistry = Rc::new(RefCell::new(TimerRegistryInner::new()));
        with_timer_scope(&registry, || {});
        assert_eq!(
            registry.borrow().len(),
            0,
            "a dropped-before-registry interval arms NOTHING"
        );
        let (fired, d) = tick_all(&registry, Instant::now() + Duration::from_secs(100)).finish();
        assert!(
            !fired,
            "no fire (AP#18: a STRONG queue ref would fire here)"
        );
        assert_eq!(counter.get(), 0, "the dropped interval's action never ran");
        assert!(d.is_none());
    }

    /// CARD C1 — the live path is untouched: an interval armed WITH a scope on
    /// the stack registers directly (Live), never touches the pending queue,
    /// and a handle drop unregisters it from the registry (the Weak-holding
    /// live contract still holds).
    #[test]
    fn live_path_bypasses_queue_and_drop_unregisters() {
        let before = pending_len();
        let registry: TimerRegistry = Rc::new(RefCell::new(TimerRegistryInner::new()));
        let handle = with_timer_scope(&registry, || interval(Duration::from_secs(1), || {}));

        assert_eq!(
            pending_len(),
            before,
            "an interval armed inside a scope does NOT enter the pending queue"
        );
        assert_eq!(registry.borrow().len(), 1, "registered live");

        drop(handle);
        assert_eq!(
            registry.borrow().len(),
            0,
            "dropping the live handle unregisters it from the registry"
        );
    }
}
