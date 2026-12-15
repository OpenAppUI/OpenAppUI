//! **`ScrollbarAutohide`** — the framework-wide overlay-scrollbar
//! visibility engine (fix61 / SCROLLBAR-WAKE, extracted).
//!
//! Two widgets independently carried the identical idiom — `ScrollArea`
//! (the fix61 original) and `CodeArea` (a verbatim copy): a
//! `Signal<Option<Instant>>` visibility deadline that PAINT subscribes to,
//! plus a self-disabling [`interval`] armed on every scroll activity whose
//! fire hides the overlay through that same Signal. This module is the
//! single implementation both now share; any future scrolling widget gets
//! consistent auto-hide from one line per surface:
//!
//! - construct: [`ScrollbarAutohide::hidden`] (the bar appears on the first
//!   re-arm — the macOS overlay convention; a declared viewport's
//!   appearance is such a re-arm);
//! - on scroll activity: [`ScrollbarAutohide::rearm`];
//! - in paint: [`ScrollbarAutohide::visible_deadline_subscribing`] —
//!   `get()`-reads (SUBSCRIBES) the deadline Signal so the timer-fire's
//!   `set(None)` schedules the hiding repaint through the framework
//!   one-state path;
//! - in event/hit-test code: [`ScrollbarAutohide::visible_now_peek`] —
//!   `peek()`-reads (no subscription; dispatch must not subscribe paint).
//!
//! # Why the TIMER is the authoritative hider
//!
//! `visible_until` alone tells paint when to STOP drawing, but nothing
//! would schedule a wake AT that deadline — after the last scroll the
//! event loop parks `Idle` and the overlay lingers until an unrelated
//! repaint (the original bug #10). The armed interval's deadline is
//! exactly what `about_to_wait`'s interval fold turns into
//! `NextWake::At(..)`; on fire the action hides via the SUBSCRIBED Signal
//! and SELF-DISABLES through the back-patched handle (`set_period(None)`)
//! so it neither leaks a perpetual wake nor double-fires. Note also that
//! the headless harness advances the INJECTED timer clock, not
//! `Instant::now()` — a design that hides by wall-clock comparison alone
//! is untestable and never fires under `advance()`.
//!
//! # Scope contract
//!
//! [`Self::rearm`] calls [`interval`], which binds to the current timer
//! scope (the per-window `TimerRegistry` pushed by `Runtime::scope_run` /
//! `Runtime::dispatch_event`). Rearm from inside `Widget::handle` — the
//! runtime guarantees the scope there. Outside any scope (a direct
//! unit-test `handle` call) `interval()` still returns a live handle that
//! controls state but nothing ticks it — a harmless no-op, never a panic.
//!
//! # Drop behavior
//!
//! Dropping the owning widget drops the `Rc`, drops the `IntervalHandle`,
//! and the timer registry self-evicts (RAII cancel) — no leaked wake.
//!
//! # Scope-teardown safety (the deferred-removal zombie window)
//!
//! `visible_until` is a PLAIN [`Signal`] owned by the reactive scope active at
//! construction. Under a `dynamic`/`show`/`for_each` rebuild that scope is
//! disposed SYNCHRONOUSLY, yet the owning `ScrollArea` lingers one more frame in
//! the arena (deferred removal) as a ZOMBIE still holding a live autohide
//! `IntervalHandle`. A fire in that window would `set(None)` a dead cell and
//! panic. To close it, each constructor homes an [`AutohideTimerCanceller`] in
//! that same scope via a scope-owned [`effect`](openapp_signals::effect); the
//! scope Drop that kills `visible_until` ALSO drops the guard, which unregisters
//! the interval before the removal drain — so the autohide can never fire
//! post-teardown. On a live `ScrollArea` the scope never drops the guard and
//! autohide is unchanged.
//!
//! The guard's handle is ALSO retained by the [`ScrollbarAutohide`] itself, so
//! its last owner's drop retires the guard too: a bar constructed during mount
//! under the long-lived default scope must not leave an orphan guard there.
//! Disposing an already-disposed effect is a no-op, so scope teardown and
//! last-owner drop compose.

use openapp_platform::clock::Instant;
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Duration;

use openapp_signals::Signal;

use crate::{interval, IntervalHandle};

/// Scope-swept cancellation guard for the autohide interval.
///
/// The autohide [`interval`] fires [`ScrollbarAutohide::visible_until`]`.set(None)`
/// (`scrollbar_autohide.rs`) — a write on a PLAIN [`Signal`] whose cell is owned
/// by whatever reactive scope was active when the [`ScrollbarAutohide`] was
/// constructed (the transient `dynamic`/`show`/`for_each` child scope for a bare
/// `scroll_area(..)`). On a rebuild that scope is disposed SYNCHRONOUSLY, but the
/// owning `ScrollArea` survives one more frame in the arena (deferred removal) as
/// a ZOMBIE still holding this live `IntervalHandle`. If the wall-clock reaches
/// the armed deadline in that window, the fire's `visible_until.set(None)` panics
/// via `Graph::dropped_signal_panic` (the deferred-removal zombie crash family).
///
/// This guard closes that window the way [`crate::debounce`] closes its one-shot
/// window: it is homed inside a scope-owned [`effect`](openapp_signals::effect),
/// so the SAME scope Drop that disposes `visible_until` ALSO drops this guard,
/// whose `Drop` clears the timer slot — unregistering the interval so it can
/// never fire against the dead cell. On a LIVE `ScrollArea` (a long-lived window
/// scope) the scope never drops it, so autohide behavior is unchanged.
///
/// The [`ScrollbarAutohide`]'s last owner drop retires the same guard when no
/// transient scope owns its lifetime (a bar built during mount under the
/// long-lived default scope). The `Weak` timer lease does not keep a scrollbar
/// alive.
#[must_use = "Dropping this timer owner cancels scheduled callbacks; retain it for the timer lifetime"]
struct AutohideTimerCanceller {
    /// `Weak` (not `Rc`) so this guard never keeps the timer slot alive on its
    /// own: if the owning widget already dropped its `Rc`, the `IntervalHandle`
    /// is already gone (upgrade returns `None`) and there is nothing to cancel;
    /// if the widget is still a live zombie, upgrade succeeds and we clear it.
    timer: Weak<RefCell<Option<IntervalHandle>>>,
}

impl Drop for AutohideTimerCanceller {
    fn drop(&mut self) {
        if let Some(slot) = self.timer.upgrade() {
            // Scope disposal runs during the reactive rebuild — NOT mid
            // timer-tick — so `try_borrow_mut` is a defensive belt only.
            // Clearing the slot drops the `IntervalHandle`, whose `Drop`
            // unregisters the entry from the `TimerRegistry`: the autohide
            // interval is gone before the deferred arena removal drains the
            // zombie, so it can never fire `visible_until.set(None)`.
            if let Ok(mut slot) = slot.try_borrow_mut() {
                *slot = None;
            }
        }
    }
}

/// Shared overlay-scrollbar auto-hide state: the visibility-deadline
/// Signal + the self-disabling wake timer. See the module docs for the
/// full protocol.
///
/// `Clone` shares the one state (a scroll viewport's user-scroll
/// watch re-arms the same bar the widget paints).
#[derive(Clone)]
#[must_use = "Dropping this timer owner cancels scheduled callbacks; retain it for the timer lifetime"]
pub struct ScrollbarAutohide {
    // Scope disposal and final owner drop both retire the same guard. Mount-time
    // bars may be constructed under the long-lived default reactive scope.
    _scope_cancel: Rc<openapp_signals::EffectHandle>,
    /// Paint SUBSCRIBES to this (via
    /// [`Self::visible_deadline_subscribing`]); every transition —
    /// rearm's fresh deadline, the timer-fire's `None` — schedules the
    /// corresponding repaint through the one-state path.
    visible_until: Signal<Option<Instant>>,
    /// The standard `Rc<RefCell<Option<IntervalHandle>>>` back-patch slot:
    /// the firing action reaches its OWN handle through a [`Weak`] to
    /// self-disable (no `Rc` cycle keeps the widget alive).
    timer: Rc<RefCell<Option<IntervalHandle>>>,
}

impl ScrollbarAutohide {
    /// Hidden until the first [`Self::rearm`] — bars appear on scroll
    /// activity (the macOS overlay convention; `CodeArea`'s choice).
    pub fn hidden() -> Self {
        let timer = Rc::new(RefCell::new(None));
        let scope_cancel = Self::arm_scope_swept_cancel(&timer);
        Self {
            _scope_cancel: Rc::new(scope_cancel),
            visible_until: Signal::new(None),
            timer,
        }
    }

    /// Home a scope-swept [`AutohideTimerCanceller`] in the CURRENTLY-ACTIVE
    /// reactive scope — the same scope that owns the `visible_until` cell minted
    /// alongside it. Disposing that scope (a `dynamic`/`show`/`for_each` rebuild)
    /// drops the effect, dropping the guard, which cancels the interval BEFORE
    /// the deferred arena removal drains the (now-zombie) `ScrollArea` — so the
    /// autohide can never fire `visible_until.set(None)` against the dead cell.
    ///
    /// The returned handle also retires the guard when its last autohide owner
    /// drops. Scope disposal can still cancel it earlier during subtree teardown.
    fn arm_scope_swept_cancel(
        timer: &Rc<RefCell<Option<IntervalHandle>>>,
    ) -> openapp_signals::EffectHandle {
        let canceller = AutohideTimerCanceller {
            timer: Rc::downgrade(timer),
        };
        // Heat 1 / U6-8 — the one scope-owned guard helper.
        crate::__private::guarded_scope_owned_guard(canceller)
    }

    /// Show the overlay and (re-)anchor the hide deadline `window` from
    /// now. First call lazily creates the interval; later calls re-anchor
    /// its `next_fire` via `set_period(Some(..))` (also reviving a
    /// self-disabled timer).
    pub fn rearm(&self, window: Duration) {
        self.arm(window);
    }

    /// The arm/re-arm engine of every [`Self::rearm`] (a scroll, a drag, an
    /// appearance): set the visibility deadline Signal
    /// to `now + window` and ensure the self-disabling autohide interval is live
    /// and anchored at that deadline. The first call lazily creates the interval;
    /// later calls re-anchor its `next_fire` via `set_period(Some(..))`, also
    /// reviving a self-disabled timer. The deadline Signal and the interval's
    /// `next_fire` are anchored from the same `Instant::now()` read so paint and
    /// the wake agree.
    fn arm(&self, window: Duration) {
        self.visible_until
            .set(Some(openapp_platform::clock::now() + window));
        if let Some(handle) = self.timer.borrow().as_ref() {
            handle.set_period(Some(window));
            return;
        }
        let visible_until = self.visible_until.clone();
        let slot_weak: Weak<RefCell<Option<IntervalHandle>>> = Rc::downgrade(&self.timer);
        let handle = interval(window, move || {
            // Hide definitively — paint subscribes to this Signal.
            visible_until.set(None);
            // Self-disable through the back-patched handle
            // (`set_period(None)` touches only Cells on the timer entry —
            // borrow-safe from inside the firing action).
            if let Some(slot) = slot_weak.upgrade() {
                if let Some(handle) = slot.borrow().as_ref() {
                    handle.set_period(None);
                }
            }
        });
        *self.timer.borrow_mut() = Some(handle);
    }

    /// PAINT-side read: `get()` — SUBSCRIBES the caller to the deadline
    /// Signal (one-state read), so rearm/hide transitions schedule
    /// repaints. Compare against `Instant::now()` at the call site (the
    /// deadline is wall-clock; the timer-fire, not this comparison, is
    /// what makes hiding happen on time).
    pub fn visible_deadline_subscribing(&self) -> Option<Instant> {
        self.visible_until.get()
    }

    /// EVENT-side read: `peek()` — no subscription (dispatch code must
    /// not subscribe paint bodies). True while the overlay is live; use
    /// this to gate band hit-tests so a hidden bar is never secretly
    /// pressable (paint and input must agree).
    pub fn visible_now_peek(&self) -> bool {
        self.visible_until
            .peek()
            .is_some_and(|t| openapp_platform::clock::now() < t)
    }
}
