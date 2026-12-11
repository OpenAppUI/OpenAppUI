//! [`TwoWayFacade`] — the reusable two-way durable-facade primitive
//! behind the FindBar `search_text` and `scope` facades.
//!
//! # What it generalizes
//!
//! `FindBarController::search_text_signal()` is a *two-way* handle over a value that TWO independent producers
//! move:
//!
//! - **outbound** — user code writes the handle (`.set(...)`); the write must
//!   be turned into a deferred command the owning engine drains and applies to
//!   its live state (the controller cannot reach `&mut Runtime` across the
//!   `openapp-platform` ↔ `openapp-widget` crate boundary);
//! - **inbound** — the live engine moves the value by its own paths (typing /
//!   IME / paste / undo for search text; the engine mirrors that live value
//!   back into the handle so a `.get()` faithfully tracks it).
//!
//! Getting the two directions to coexist WITHOUT an echo loop or a swallowed
//! write is subtle. `TwoWayFacade` encapsulates the three invariants that make
//! it work, in terms any two-way facade can reuse (BOTH the FindBar
//! `search_text` AND its `scope` config are built on this primitive):
//!
//! 1. **Seed-skip.** The facade is created seeded at an initial value; the
//!    reconcile effect's mandatory first run (and any same-value re-set) must
//!    NOT enqueue a spurious command — only a REAL change drives the engine.
//! 2. **Yield rule (pending programmatic writes win).** `facade !=
//!    last_reconciled` means user code wrote the facade and the reconcile has
//!    not yet turned it into a command. An inbound [`Self::mirror`] of a
//!    concurrently-changed live value must YIELD to that pending write —
//!    mirroring the stale live value over it would silently swallow the user's
//!    write (the exact error-prone-design class the `search_text` rebuild was
//!    minted to eliminate).
//! 3. **Echo-freedom.** An inbound [`Self::mirror`] syncs `last_reconciled`
//!    alongside the facade, so the reconcile effect's next run observes `cur ==
//!    last` and enqueues nothing: a live-side move NEVER round-trips back out
//!    through the command path (which would redundantly re-apply and, for
//!    search, reset the current-match index).
//!
//! # Directionality per consumer
//!
//! The primitive supports both directions but a consumer uses only what it
//! needs. `search_text` uses BOTH (outbound reconcile + inbound
//! [`Self::mirror`]); `scope` config uses only the OUTBOUND reconcile (no live
//! engine path moves the scope — it is pure app config), so it never calls
//! [`Self::mirror`]. Both use [`Self::park`] to settle at an identity value +
//! drop the reconcile effect when the owning window closes.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_root_effect, EffectHandle, Signal};

/// A durable, default-scope two-way facade signal + its outbound reconcile
/// effect + the shared `last_reconciled` guard that keeps the two directions
/// echo-free.
///
/// See the [module docs](self) for the three invariants (seed-skip, yield
/// rule, echo-freedom). Crate-private: the only consumers are the FindBar
/// `search_text` + `scope` facades in [`crate::find_bar`].
///
/// # Type bounds
///
/// `T: Clone` (signal `get`/`peek` clone the stored value), `T: PartialEq`
/// (the change/echo guards compare values), `T: Debug` (`Signal::set` requires
/// it), `T: 'static` (signal-cell storage), `T: Send` (`Signal::new`'s v2
/// payload gate). All satisfied by `String` (search text) and `FindScope`
/// (scope config).
pub(crate) struct TwoWayFacade<T: Clone + PartialEq + std::fmt::Debug + 'static + Send> {
    /// The durable, default-scope facade signal handed out to user code.
    /// Allocated in the never-disposed default scope so a stashed
    /// read survives the owning runtime's drop.
    facade: Signal<T>,
    /// The last value the reconcile machinery has accounted for. Shared
    /// between the reconcile effect (syncs it on enqueue) and [`Self::mirror`]
    /// (syncs it on an inbound echo). Invariant: `facade != last_reconciled`
    /// means a programmatic write is pending reconcile and OWNS the next
    /// reconcile — inbound mirrors must yield to it.
    last_reconciled: Rc<RefCell<T>>,
    /// The outbound reconcile effect: on each REAL facade change it invokes
    /// the consumer-supplied sink (which enqueues the deferred command).
    /// `RefCell<Option<…>>` so [`Self::park`] can take + drop the handle at
    /// window-close BEFORE the identity park write (so the park never
    /// re-enqueues).
    reconcile: RefCell<Option<EffectHandle>>,
}

impl<T: Clone + PartialEq + std::fmt::Debug + 'static + Send> TwoWayFacade<T> {
    /// Build a facade seeded at `seed`, wiring an outbound reconcile effect
    /// that calls `on_reconcile(value)` on each REAL change of the facade.
    ///
    /// The `last` guard seeds from `seed` so the effect's mandatory first run
    /// (and any same-value re-set) enqueues nothing — invariant 1 (seed-skip).
    /// `on_reconcile` is where the consumer pushes its deferred command
    /// (`FindBarCommand::SetSearchText` / `FindBarCommand::SetScope`).
    ///
    /// Uses [`root_effect`] so the effect is owned by the returned handle
    /// (dropped at [`Self::park`]) and pins the outlives-the-per-window-scope
    /// intent explicitly regardless of the caller's active scope (the same
    /// rationale as the FindBar visibility bridge).
    pub(crate) fn new<F>(seed: T, on_reconcile: F) -> Self
    where
        F: Fn(T) + 'static,
    {
        let facade = Signal::new(seed.clone());
        let last_reconciled = Rc::new(RefCell::new(seed));
        let effect_last = last_reconciled.clone();
        let reconcile = guarded_root_effect({
            let facade = facade.clone();
            move || {
                let cur = facade.get();
                if *effect_last.borrow() != cur {
                    // Sync the guard FIRST so a re-entrant read sees the
                    // settled value, then hand the changed value to the
                    // consumer's sink.
                    *effect_last.borrow_mut() = cur.clone();
                    on_reconcile(cur);
                }
            }
        });
        Self {
            facade,
            last_reconciled,
            reconcile: RefCell::new(Some(reconcile)),
        }
    }

    /// The durable facade signal handed out to user code (a co-owning
    /// `.clone()` of the stored handle — shared cell, not a new one).
    pub(crate) fn signal(&self) -> Signal<T> {
        self.facade.clone()
    }

    /// The facade's current value without subscribing (for the engine's
    /// on-surface read of a durable config value).
    pub(crate) fn peek(&self) -> T {
        self.facade.peek()
    }

    /// Inbound mirror: reflect a live-side `value` into the facade WITHOUT
    /// re-enqueuing a command.
    ///
    /// - **Yield rule (invariant 2):** if `facade != last_reconciled` a
    ///   programmatic write is pending — skip, so a stale live value never
    ///   swallows the user's write.
    /// - **Same-value skip:** if the live value already equals what we last
    ///   accounted for, there is nothing to mirror.
    /// - **Echo-freedom (invariant 3):** sync `last_reconciled` BEFORE writing
    ///   the facade, so the reconcile effect's next run sees `cur == last` and
    ///   enqueues no echo command.
    pub(crate) fn mirror(&self, value: T) {
        {
            let last = self.last_reconciled.borrow();
            // Yield rule: a pending programmatic write owns the value.
            if self.facade.peek() != *last {
                return;
            }
            // Same-value skip: the live value is already mirrored.
            if *last == value {
                return;
            }
        }
        // Sync the reconcile guard FIRST, then the facade — the effect's next
        // run sees cur == last and enqueues no echo command.
        *self.last_reconciled.borrow_mut() = value.clone();
        self.facade.set(value);
    }

    /// Settle the facade at `identity` and drop the reconcile effect.
    ///
    /// Drops the effect FIRST so the identity write can never re-enqueue a
    /// spurious command, then parks the facade (guarded against a redundant
    /// same-value dirty-mark) and syncs `last_reconciled` to keep the
    /// `facade == last` invariant. Called from the owning window's teardown
    /// (`unregister_find_bar_state`) so a stashed read observes the documented
    /// default instead of panicking on a disposed source.
    pub(crate) fn park(&self, identity: T) {
        // Drop the reconcile effect BEFORE the park write (invariant 1's
        // teardown corollary): the identity `set` must not re-enqueue.
        self.reconcile.borrow_mut().take();
        if self.facade.peek() != identity {
            self.facade.set(identity.clone());
        }
        *self.last_reconciled.borrow_mut() = identity;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_bar::tests_support::on_main;
    use openapp_signals::SignalRuntime;

    /// Record every value the reconcile sink is handed, so the tests assert
    /// exactly which changes drove a command.
    type Log = Rc<RefCell<Vec<String>>>;

    fn facade_with_log(seed: &str) -> (TwoWayFacade<String>, Log) {
        let log: Log = Rc::new(RefCell::new(Vec::new()));
        let sink = log.clone();
        let f = TwoWayFacade::new(seed.to_string(), move |v: String| {
            sink.borrow_mut().push(v);
        });
        (f, log)
    }

    /// Invariant 1 — the mandatory first run (the "" seed) enqueues nothing.
    #[test]
    fn seed_skip_no_enqueue_on_first_run() {
        on_main(|| {
            let (_f, log) = facade_with_log("");
            SignalRuntime::flush();
            assert!(
                log.borrow().is_empty(),
                "the initial seed must not drive a reconcile",
            );
        });
    }

    /// A REAL change drives exactly one reconcile call with the new value.
    #[test]
    fn real_change_drives_one_reconcile() {
        on_main(|| {
            let (f, log) = facade_with_log("");
            f.signal().set("a".to_string());
            SignalRuntime::flush();
            assert_eq!(log.borrow().as_slice(), &["a".to_string()]);
        });
    }

    /// Invariant 1 (corollary) — a same-value re-set does NOT re-enqueue.
    #[test]
    fn same_value_skip_no_second_reconcile() {
        on_main(|| {
            let (f, log) = facade_with_log("");
            f.signal().set("dup".to_string());
            SignalRuntime::flush();
            f.signal().set("dup".to_string());
            SignalRuntime::flush();
            assert_eq!(
                log.borrow().as_slice(),
                &["dup".to_string()],
                "a same-value re-set must not enqueue a second command",
            );
        });
    }

    /// Invariant 2 — a pending programmatic write (facade != last, no flush
    /// yet) makes `mirror` YIELD: the live value must not overwrite it.
    #[test]
    fn yield_rule_pending_write_survives_mirror() {
        on_main(|| {
            let (f, log) = facade_with_log("");
            // Reconcile "a" so last == "a".
            f.signal().set("a".to_string());
            SignalRuntime::flush();
            assert_eq!(log.borrow().as_slice(), &["a".to_string()]);

            // Pending programmatic write "b" with NO flush (facade "b" !=
            // last "a").
            f.signal().set("b".to_string());
            // A concurrent live change tries to mirror "c" — it MUST yield.
            f.mirror("c".to_string());
            assert_eq!(
                f.signal().peek(),
                "b",
                "the pending programmatic write must survive the mirror",
            );

            // Now reconcile: the pending "b" drives the command, NOT "c".
            SignalRuntime::flush();
            assert_eq!(
                log.borrow().as_slice(),
                &["a".to_string(), "b".to_string()],
                "the pending programmatic value reconciled, the yielded \
                 mirror value never did",
            );
        });
    }

    /// Invariant 3 — an inbound `mirror` is echo-free: after it syncs the
    /// facade, the reconcile effect enqueues NOTHING (no round-trip).
    #[test]
    fn mirror_is_echo_free() {
        on_main(|| {
            let (f, log) = facade_with_log("");
            // Settle at "a" via a programmatic write + reconcile.
            f.signal().set("a".to_string());
            SignalRuntime::flush();
            assert_eq!(log.borrow().as_slice(), &["a".to_string()]);

            // A live change arrives via mirror (facade "a" == last "a", and
            // "a" != "typed" → it writes + syncs the guard).
            f.mirror("typed".to_string());
            assert_eq!(f.signal().peek(), "typed", "mirror updated the facade");

            // The reconcile effect re-runs on the facade change — but the
            // synced guard makes it enqueue NOTHING (echo-free).
            SignalRuntime::flush();
            assert_eq!(
                log.borrow().as_slice(),
                &["a".to_string()],
                "an inbound mirror must not round-trip back out as a command",
            );
        });
    }

    /// `park` drops the reconcile effect (later sets never enqueue) and
    /// settles the facade at the identity value.
    #[test]
    fn park_drops_reconcile_and_settles_identity() {
        on_main(|| {
            let (f, log) = facade_with_log("");
            f.signal().set("live".to_string());
            SignalRuntime::flush();
            assert_eq!(log.borrow().as_slice(), &["live".to_string()]);

            f.park(String::new());
            assert_eq!(f.signal().peek(), "", "park settled the facade at \"\"");

            // The effect is dropped: a later write drives no reconcile.
            f.signal().set("after-park".to_string());
            SignalRuntime::flush();
            assert_eq!(
                log.borrow().as_slice(),
                &["live".to_string()],
                "after park the reconcile effect is gone — no further commands",
            );
        });
    }
}
