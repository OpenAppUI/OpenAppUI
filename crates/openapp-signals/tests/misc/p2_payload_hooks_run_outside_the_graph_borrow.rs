//! **P2 / P2b regression suite — every user-controlled payload hook runs
//! OUTSIDE the graph borrow.**
//!
//! `adv_break_v2_wave3.rs`'s `p2_*` / `p2b_*` witnesses pin the two hooks the
//! adversarial wave NAMED: the derived memo's `PartialEq::eq` and the read
//! path's `Clone::clone`. This file pins the rest of the contract the fix
//! establishes, so a future maker cannot re-narrow it one hook at a time:
//!
//!   * **P2c** — `Debug::fmt`, the THIRD hook of the same family. The
//!     `signal::set` trace event renders `prev` via the payload's `Debug`,
//!     and the subscriber does that rendering from inside the dispatch that
//!     `Signal::set` used to make while still holding `graph.borrow()`. It is
//!     trace-gated, so a payload whose `Debug` touches signals (a redaction
//!     flag, a locale, a render audit) worked in every test and died the
//!     moment a subscriber was installed — i.e. only under DevTools.
//!   * **P2d** — a memo `PartialEq` that **writes**. Reading was the
//!     witness's shape; writing exercises the other half (`borrow_mut` from
//!     inside `eq`) AND pins that the write is not lost.
//!   * **P2e** — a payload `Clone` that touches signals from inside
//!     `Signal::get` under an ACTIVE tracking computation. `get`'s borrow is
//!     `borrow_mut` (it records the dep edge), so this is the strictest
//!     re-entry, and it additionally pins that hoisting the clone out of the
//!     borrow did not corrupt dep tracking.
//!   * **P2f** — `Signal::update`'s clone-read is the same hook on the write
//!     path.
//!
//! **Band-aid immunity.** Every test asserts a POSITIVE observable (the value
//! the hook computed, the trace record it produced, the dep edge it left
//! behind), not merely "did not panic" — a fix that swallowed the panic and
//! returned garbage fails these. `catch_msg` is used only to turn the
//! pre-fix `RefCell already borrowed` abort into a legible failure message.
//!
//! **AP#18 revert-replay.** Restoring `SignalCell::value` to `Box<dyn Any>`
//! (so the hooks run under the borrow again) turns P2c/P2d/P2e/P2f RED with
//! `RefCell already (mutably) borrowed`, alongside the wave-3 `p2`/`p2b`
//! witnesses.
//!
//! **Harness.** Singleton-worker `on_main` (the house idiom — the runtime is
//! thread-affine and `assert_main_thread` captures the FIRST thread to touch
//! it process-wide).

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;
use std::sync::mpsc;

use openapp_signals::{derived, effect, Signal, SignalRuntime, SignalScope};
use openapp_trace::{clear_subscriber, set_subscriber, FieldValue, Subscriber, Trace};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread.
// =========================================================================

use openapp_test_worker::on_main;

/// Run `f` with the panic hook muted; return the panic message if it panicked.
fn catch_msg<F: FnOnce()>(f: F) -> Option<String> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    match r {
        Ok(()) => None,
        Err(p) => Some(
            p.downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string()))
                .unwrap_or_else(|| "<non-string panic>".to_string()),
        ),
    }
}

// =========================================================================
// P2c — a payload `Debug` that TOUCHES signals survives a trace-active `set`.
// =========================================================================
//
// Precision on the pre-fix failure mode: `Signal::set`'s `prev` capture held a
// SHARED `graph.borrow()`, so a `Debug` impl that only *read* another signal
// via `peek` (another shared borrow) was already legal and is NOT a regression
// witness. What died was any `Debug` that took a `borrow_mut` — i.e. that
// WROTE a signal. `Redactable` below therefore does both: it reads the
// redaction flag (the natural motivation) and bumps a render-audit counter
// (the arm that used to abort). Post-fix neither runs under a borrow at all.

/// Minimal subscriber that captures the `prev` field of every `signal::set`
/// event, Debug-rendered. (`openapp-trace`'s `TestSubscriber` lives behind
/// its `testing` feature, which this crate does not enable — the house
/// pattern for signals tests is a purpose-built recorder, see
/// `spec_p4_14_4_derived_recompute_cached_hit.rs`.)
struct PrevRecorder {
    tx: mpsc::Sender<String>,
}

impl Subscriber for PrevRecorder {
    fn on_trace(&mut self, trace: Trace<'_>) {
        if let Trace::Event {
            name: "signal::set",
            fields,
            ..
        } = trace
        {
            for (k, v) in fields {
                if *k == "prev" {
                    if let FieldValue::Debug(d) = v {
                        let _ = self.tx.send(format!("{d:?}"));
                    }
                }
            }
        }
    }
}

thread_local! {
    /// "Should values be rendered redacted?" — consulted by `Redactable`'s
    /// `Debug` below. An entirely ordinary reason for a `Debug` impl to read
    /// a signal. (READ-only: legal even pre-fix, shared-vs-shared borrow.)
    static REDACT: RefCell<Option<Signal<bool>>> = const { RefCell::new(None) };
    /// "How many times was a redactable value rendered?" — the audit WRITE
    /// that used to abort the whole `set` with `RefCell already borrowed`.
    static RENDERS: RefCell<Option<Signal<u32>>> = const { RefCell::new(None) };
}

#[derive(Clone, PartialEq)]
struct Redactable(u32);

impl std::fmt::Debug for Redactable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let redact = REDACT.with(|r| r.borrow().as_ref().is_some_and(|s| s.peek()));
        RENDERS.with(|c| {
            if let Some(s) = c.borrow().as_ref() {
                s.set(s.peek() + 1);
            }
        });
        if redact {
            write!(f, "Redactable(<redacted>)")
        } else {
            write!(f, "Redactable({})", self.0)
        }
    }
}

#[test]
fn p2c_payload_debug_touching_signals_survives_a_trace_active_set() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            REDACT.with(|r| *r.borrow_mut() = Some(Signal::new(false)));
            RENDERS.with(|c| *c.borrow_mut() = Some(Signal::new(0_u32)));
            let s = Signal::new(Redactable(7));

            // Trace INACTIVE: the `prev` capture is short-circuited, so this
            // arm passed even pre-fix. It is the control.
            s.set(Redactable(8));
            assert_eq!(s.peek().0, 8, "control: write landed with no subscriber");

            // Trace ACTIVE: `Signal::set` hands the subscriber a `&dyn Debug`
            // and the subscriber renders it, so `Redactable::fmt` runs inside
            // the dispatch. Pre-fix that dispatch happened while
            // `graph.borrow()` was still held, so the RENDERS write inside
            // `fmt` aborted with `RefCell already borrowed`. (The REDACT
            // `peek` alone would have been legal — shared vs shared.)
            let (tx, rx) = mpsc::channel::<String>();
            let _prev = set_subscriber(Box::new(PrevRecorder { tx }));
            let msg = catch_msg(|| {
                s.set(Redactable(9));
            });
            let _ = clear_subscriber();
            let prevs: Vec<String> = rx.try_iter().collect();

            assert!(
                msg.is_none(),
                "P2c: a payload `Debug` that touches signals killed a \
                 trace-active `Signal::set`:\n  {}\n\
                 `Signal::set` must render `prev` from an `Rc` SNAPSHOT of \
                 the payload taken under a short borrow that is released \
                 before the trace dispatch — `Debug::fmt` is user code and \
                 user code never runs under the graph borrow (ARCH §4.2, \
                 \"No user code runs under the graph borrow\").",
                msg.unwrap_or_default()
            );

            // POSITIVE observable: the write landed AND the trace stream
            // really carried the Debug-rendered `prev`, so this cannot be
            // greened by short-circuiting the capture.
            assert_eq!(s.peek().0, 9, "P2c: the trace-active write landed");
            assert!(
                prevs.iter().any(|p| p.contains("Redactable(8)")),
                "P2c: the `signal::set` event must still carry the \
                 Debug-rendered `prev` (`Redactable(8)`) — hoisting the \
                 render out of the borrow must not drop the payload, and \
                 the render must still see the REAL prior value. Captured \
                 `prev` renderings: {prevs:?}"
            );

            // The audit write from inside `Debug` really happened — proof the
            // hook ran (and ran to completion) rather than being skipped.
            let renders = RENDERS.with(|c| c.borrow().as_ref().expect("armed").peek());
            assert!(
                renders > 0,
                "P2c: the payload `Debug` must actually have run (and its \
                 write landed); got {renders} renders"
            );

            REDACT.with(|r| *r.borrow_mut() = None);
            RENDERS.with(|c| *c.borrow_mut() = None);
        });
    });
}

// =========================================================================
// P2d — a memo `PartialEq` that WRITES a signal.
// =========================================================================

thread_local! {
    /// Comparison counter a `PartialEq` bumps — the "audit how often this
    /// value was compared" shape. A WRITE from inside `eq`, i.e. a
    /// `borrow_mut` re-entry, which is stricter than the wave-3 witness's
    /// read.
    static EQ_CALLS: RefCell<Option<Signal<u32>>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug)]
struct Counted(i32);
// The memo path now runs `MemoEq::memo_eq`; routing it through this type's
// (deliberately signal-touching) `PartialEq` is what the witness measures.
// Hand-written rather than via the `ReflexiveEq` marker: the marker's
// supertrait is `Eq`, and this type's `eq` has an observable side effect (it
// counts calls), so claiming `Eq` would be a lie. Memo-equality route 4.
impl openapp_signals::MemoEq for Counted {
    fn memo_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl PartialEq for Counted {
    fn eq(&self, other: &Self) -> bool {
        EQ_CALLS.with(|c| {
            if let Some(s) = c.borrow().as_ref() {
                s.set(s.peek() + 1);
            }
        });
        self.0 == other.0
    }
}

#[test]
fn p2d_memo_partial_eq_writing_a_signal_is_not_lost_and_does_not_panic() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            EQ_CALLS.with(|c| *c.borrow_mut() = Some(Signal::new(0_u32)));
            let src = Signal::new(1_i32);

            let d = {
                let src = src.clone();
                let msg = catch_msg(|| {
                    let src = src.clone();
                    let _ = derived(move || Counted(src.get() * 10));
                });
                assert!(
                    msg.is_none(),
                    "P2d: a memo `PartialEq` that WRITES a signal killed the \
                     derived:\n  {}\n\
                     `write_derived_memoized` must run `*old == new_value` \
                     with the graph borrow RELEASED.",
                    msg.unwrap_or_default()
                );
                derived(move || Counted(src.get() * 10))
            };

            let calls_after_registration =
                EQ_CALLS.with(|c| c.borrow().as_ref().expect("armed").peek());
            assert!(
                calls_after_registration > 0,
                "P2d: the memo comparison must actually have run (the \
                 registration run writes through `write_derived_memoized`); \
                 got {calls_after_registration} calls. A fix that skips the \
                 comparison would green the no-panic assert falsely."
            );

            // The derived is live and correct.
            assert_eq!(d.peek().0, 10, "P2d: derived computed its value");

            // Drive a real recompute and prove BOTH facts: the comparison ran
            // again (so `eq` is still on the path), and its side-effect write
            // is visible after the flush (so the write was not clobbered by
            // the write-back that follows it).
            src.set(4);
            SignalRuntime::flush();
            assert_eq!(d.peek().0, 40, "P2d: the recompute propagated");
            let calls_after_recompute =
                EQ_CALLS.with(|c| c.borrow().as_ref().expect("armed").peek());
            assert!(
                calls_after_recompute > calls_after_registration,
                "P2d: the `eq` side-effect write from the recompute's memo \
                 comparison must be VISIBLE ({calls_after_recompute} must \
                 exceed {calls_after_registration}) — the comparison runs \
                 outside the borrow and its writes are ordinary writes."
            );

            EQ_CALLS.with(|c| *c.borrow_mut() = None);
        });
    });
}

// =========================================================================
// P2e — a payload `Clone` touching signals from inside a TRACKED `get`.
// =========================================================================
//
// `Signal::get` holds `borrow_mut` (it records the dep edge + the widget-side
// edge), so a clone that re-enters is the strictest case. This also pins that
// hoisting the clone out of the borrow left dep TRACKING intact — the effect
// must still re-run when `src` is written.

thread_local! {
    static CLONE_LOG: RefCell<Option<Signal<u32>>> = const { RefCell::new(None) };
}

#[derive(Debug, PartialEq)]
struct Noisy(i32);

impl Clone for Noisy {
    fn clone(&self) -> Self {
        CLONE_LOG.with(|l| {
            if let Some(s) = l.borrow().as_ref() {
                // A read AND a write from inside `Clone`.
                s.set(s.peek() + 1);
            }
        });
        Noisy(self.0)
    }
}

#[test]
fn p2e_payload_clone_touching_signals_inside_a_tracked_get_keeps_dep_tracking() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            CLONE_LOG.with(|l| *l.borrow_mut() = Some(Signal::new(0_u32)));
            let src = Signal::new(Noisy(1));
            let seen = Rc::new(Cell::new(0_i32));
            let runs = Rc::new(Cell::new(0_u32));

            let msg = {
                let src = src.clone();
                let seen = Rc::clone(&seen);
                let runs = Rc::clone(&runs);
                catch_msg(move || {
                    effect(move || {
                        runs.set(runs.get() + 1);
                        // TRACKED read → `borrow_mut` held while the payload
                        // clone used to run.
                        seen.set(src.get().0);
                    });
                })
            };
            assert!(
                msg.is_none(),
                "P2e: a payload `Clone` that touches signals killed a TRACKED \
                 `Signal::get`:\n  {}\n\
                 `get` must snapshot the payload's `Rc` under its borrow and \
                 run `Clone::clone` after the borrow releases.",
                msg.unwrap_or_default()
            );

            assert_eq!(seen.get(), 1, "P2e: the effect observed the value");
            assert_eq!(runs.get(), 1, "P2e: the effect ran once at registration");

            // DEP TRACKING INTACT: a write to `src` must re-run the effect.
            // A "fix" that moved the read off the tracked path would pass the
            // no-panic assert and fail here.
            src.set(Noisy(2));
            SignalRuntime::flush();
            assert_eq!(runs.get(), 2, "P2e: the tracked dep edge survived");
            assert_eq!(seen.get(), 2, "P2e: the effect saw the new value");

            // And the clone's own side-effect writes really happened.
            let clones = CLONE_LOG.with(|l| l.borrow().as_ref().expect("armed").peek());
            assert!(
                clones >= 2,
                "P2e: `Clone` ran (and wrote) on each read; got {clones}"
            );

            CLONE_LOG.with(|l| *l.borrow_mut() = None);
        });
    });
}

// =========================================================================
// P2f — `Signal::update`'s clone-read is the same hook on the write path.
// =========================================================================

#[test]
fn p2f_payload_clone_touching_signals_inside_update_read_out() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            CLONE_LOG.with(|l| *l.borrow_mut() = Some(Signal::new(0_u32)));
            let s = Signal::new(Noisy(5));

            let msg = {
                let s = s.clone();
                catch_msg(move || s.update(|v| v.0 += 1))
            };
            assert!(
                msg.is_none(),
                "P2f: a payload `Clone` that touches signals killed \
                 `Signal::update`'s clone-read:\n  {}\n\
                 The P3.5.13 read-out is the same C-1 hook as `peek`'s and \
                 must also run against a released borrow.",
                msg.unwrap_or_default()
            );
            assert_eq!(s.peek().0, 6, "P2f: the update landed");

            CLONE_LOG.with(|l| *l.borrow_mut() = None);
        });
    });
}
