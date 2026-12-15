//! ADVERSARIAL BREAK-IT suite, WAVE 5 — **the "no user code runs under the
//! graph borrow" hoist (`6ec897697`), and the crate's own self-observation
//! machinery** (branch `sv2-wave5`, pinned at `c9774c9c5`).
//!
//! Wave 3 found the memo `PartialEq` and the read-path payload `Clone` dying
//! on five bare `RefCell` words. Commit `6ec897697` hoisted them — and the
//! `signal::set` trace `Debug` — out of the borrow by storing the payload as
//! `Rc<dyn Any>`, and added `GraphCell` as a named-diagnostic backstop. Wave 5
//! asks the three questions a fresh, load-bearing, adversarially-written
//! refactor deserves: is the hoist TOTAL, did the defect merely MOVE, and can
//! the new machinery itself be driven somewhere bad.
//!
//! The claims under attack, quoted from the crate's own text:
//!
//! 1. `docs/ARCHITECTURE.md` §4.2, the paragraph this commit added, marked
//!    **BINDING**: *"Every hook the runtime invokes on a user type is
//!    therefore run with the borrow **released** … The rule is a contract, not
//!    an implementation note … and code added to this crate may not narrow
//!    that."*
//! 2. `graph.rs::reentrant_graph_borrow_panic`, the backstop's own text:
//!    *"The framework deliberately runs every hook it knows about OUTSIDE the
//!    borrow … If you are seeing this, the re-entry came from a hook that is
//!    NOT on that list."*
//! 3. `signal.rs::write_derived_memoized` rustdoc: *"Compare OUTSIDE any
//!    borrow. The user's `eq` may freely read, write, mint, or drop signals."*
//!    plus its stated ordering consequence, *"the finalize step is the LAST
//!    write, so `write_derived_memoized` wins."*
//! 4. `leak_check.rs` module docs: the harness *"gives tests a single
//!    assertion for that class"* — a leaked reactive cell — and panics *"with
//!    a message naming every grown index and its delta."*
//! 5. `leak_sentinel.rs` module docs: a `MintKind::Signal` row's `live_count`
//!    *"is a true count of cells from that site whose last handle has NOT yet
//!    dropped — it agrees with `SignalRuntime::signal_count` as ground
//!    truth."*
//!
//! **What wave 5 found.**
//!
//! * `w1` — the hoist is NOT total. `SignalRuntime::unregister_widget`
//!   (runtime.rs:703-736, reached by the public
//!   `unregister_widget_subscriptions`) emits `signal::unsubscribe` **while it
//!   holds `graph.borrow_mut()`**, and its own doc comment says so in as many
//!   words: *"The graph borrow is held across the emit; trace subscribers
//!   never re-enter signals, so this is sound."* A `Subscriber` is user code
//!   the runtime invokes; the fix hoisted the trace dispatch out of the borrow
//!   on the `signal::set` path and left it inside on this one. A
//!   DevTools-style subscriber that so much as `peek`s a signal detonates the
//!   new `GraphCell` diagnostic — whose text then tells the reader the
//!   re-entry came from a hook "NOT on that list", which is false. Three
//!   control arms in the same test show the same subscriber surviving
//!   `signal::set`, `derived::recompute` and `signal::flush` untouched.
//! * `w2` — that panic is not recoverable. `unregister_widget` `remove`s the
//!   whole `widget_to_signals` entry FIRST and scrubs the signal-side lists
//!   afterwards, so an unwind mid-loop strands every signal it had not
//!   reached — with the widget's own index entry already gone, so a retry
//!   removes nothing. A destroyed widget stays on a live signal's
//!   `widget_subscribers` list for the rest of the process.
//! * `w3` — the hoist DISPLACED a panic into a silent wrong value. Because
//!   `eq` now runs with the borrow released, it can drive a nested flush that
//!   recomputes this very derived from the CURRENT source; step 3 then writes
//!   back the value computed from the OLD source. "Last write wins" reads as
//!   benign in the rustdoc, but the last write is the STALE one: the derived
//!   parks on a value its source has not had for two flushes, `has_pending()`
//!   is `false`, and nothing ever recomputes it. Before the hoist this shape
//!   panicked; now it renders. The control arm — the identical hostile `eq`
//!   minus the nested flush — converges to the right answer.
//! * `w4` — `LeakCheck`'s `settle()` is a bare `SignalRuntime::flush()`. When
//!   the checked body leaves a graph that trips the iteration cap (which wave
//!   4 proved a *correct* pure-derived pipeline can do), the trailing settle
//!   panics with a cycle report, `assert_flat` never runs, and the two cells
//!   the body genuinely leaked are never mentioned. The word "LeakCheck" does
//!   not appear in what the caller sees.
//! * `w5` — the sentinel decrements at last-HANDLE-drop, but a cell is not
//!   reclaimed until the graveyard drains. Twenty default-scope mint/drop
//!   iterations with no flush leave 21 live signal cells and a sentinel that
//!   reports 1. The framework's leak diagnostic is structurally blind to a
//!   graveyard backlog — the one growth channel the V2 token model created.
//!
//! Seven green pins record attacks that FAILED. Five of them are direct
//! evidence that `6ec897697` genuinely works: the payload `Clone` and `Debug`
//! hooks may write signals, a memo `eq` may mint / write / drop signals
//! including the last handle to its own derived, and both `set` paths (the
//! `T: Debug` inherent and the `T: !Debug` fallback, which historically had
//! DIFFERENT borrow behaviour) are now symmetric under a signal-touching
//! subscriber.
//!
//! Deliberately NOT re-reported (waves 1-4): registration panic-safety,
//! scope-teardown-frozen deriveds, nested-flush cap defeat, writable derived
//! output, NaN memo defeat, the widget subscription index's missing owner
//! dimension, the cap trip freezing the whole graph, and the pure-derived
//! 17-link cap trip (`w4` here *consumes* that finding, it does not restate
//! it).
//!
//! **Harness.** Singleton-worker `on_main`; the trace-subscriber slot is
//! process-global and every test installs and clears its own within one body.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::fmt;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_signals::leak_check::LeakCheck;
use openapp_signals::leak_sentinel;
use openapp_signals::{
    derived_with_eq, guarded_effect, EffectHandle, FieldTag, ReadSignal, Signal, SignalRuntime,
    SignalScope, SignalSetFallback,
};
use openapp_trace::{clear_subscriber, set_subscriber, Subscriber, Trace};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
// =========================================================================

use openapp_test_worker::on_main;

/// (signal cells, computation cells) AFTER a graveyard drain.
fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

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
// A trace `Subscriber` that runs a thread-local hook on a named record.
//
// `Subscriber: Send`, and every reactive handle in this crate is `!Send`, so
// the hook lives in a thread-local the subscriber reaches through — exactly
// the shape a DevTools pane uses to reach its per-thread model. PUBLIC API
// only: `openapp_trace::set_subscriber` is public and the house already
// installs subscribers in `spec_p4_14_3_signal_unsubscribe_emit.rs`.
// =========================================================================

/// The armed hook slot: `(trace-name to fire on, the hook to run)`.
type HookSlot = RefCell<Option<(String, Rc<dyn Fn()>)>>;

thread_local! {
    static HOOK: HookSlot = const { RefCell::new(None) };
    static SEEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

struct HookSub;

impl Subscriber for HookSub {
    fn on_trace(&mut self, trace: Trace<'_>) {
        let name = match trace {
            Trace::Event { name, .. } => name,
            Trace::SpanEnter { name, .. } => name,
            _ => return,
        };
        SEEN.with(|s| s.borrow_mut().push(name.to_string()));
        // Clone the hook OUT of the thread-local before invoking it, so the
        // hook may itself re-arm or read `HOOK` without a nested borrow. The
        // hazard under test is the SIGNAL GRAPH borrow, not this one.
        let hook = HOOK.with(|h| {
            h.borrow()
                .as_ref()
                .filter(|(want, _)| want == name)
                .map(|(_, f)| Rc::clone(f))
        });
        if let Some(f) = hook {
            f();
        }
    }
}

fn arm_hook(on: &str, f: impl Fn() + 'static) {
    HOOK.with(|h| *h.borrow_mut() = Some((on.to_string(), Rc::new(f))));
}

fn install_subscriber() {
    let _ = set_subscriber(Box::new(HookSub));
}

fn uninstall_subscriber() {
    let _ = clear_subscriber();
    HOOK.with(|h| *h.borrow_mut() = None);
}

// =========================================================================
// Hostile-but-legal payload types. A third-party dev can hand the crate
// exactly these: a `Clone` that audits reads and a `Debug` that stamps a
// diagnostic counter. Both are USER code the crate calls INTO.
// =========================================================================

thread_local! {
    static AUDIT: RefCell<Option<Signal<i32>>> = const { RefCell::new(None) };
}

fn audit_bump() {
    let sig = AUDIT.with(|a| a.borrow().clone());
    if let Some(s) = sig {
        let n = s.peek();
        s.set(n + 1);
    }
}

struct Audited(i32);

impl Audited {
    fn value(&self) -> i32 {
        self.0
    }
}

impl Clone for Audited {
    fn clone(&self) -> Self {
        audit_bump();
        Self(self.0)
    }
}

impl fmt::Debug for Audited {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        audit_bump();
        write!(f, "Audited({})", self.0)
    }
}

/// A payload with NO `Debug` impl — selects the `SignalSetFallback::set`
/// path, which historically took a different borrow shape from the inherent
/// `T: Debug` `set`.
#[derive(Clone)]
struct NoDebugPayload(i32);

impl NoDebugPayload {
    fn value(&self) -> i32 {
        self.0
    }
}

// #########################################################################
// RED WITNESSES
// #########################################################################

// =========================================================================
// W1 — a trace subscriber may touch a signal from ANY emit site.
//
// MECHANISM. `SignalRuntime::unregister_widget` (runtime.rs:703) opens with
// `let mut g = self.graph.borrow_mut();` and, inside the per-signal loop,
// calls `openapp_trace::event!("signal::unsubscribe", ..)` (runtime.rs:724)
// while that borrow is still live. `event!` dispatches SYNCHRONOUSLY into the
// installed `Subscriber::on_trace`, which is user code. Any signal call from
// there re-enters `GraphCell::borrow` and trips the wave-3 backstop.
//
// The site knows: its own rustdoc (runtime.rs:249-252) reads "The graph
// borrow is held across the emit; trace subscribers never re-enter signals,
// so this is sound (collect-then-emit-after-borrow is the cleaner shape but
// not required for correctness here)." §4.2's new BINDING paragraph deleted
// that licence, and `6ec897697` acted on it for `Signal::set`'s emit — which
// it deliberately restructured so "the graph borrow can be — and is —
// released before the dispatch" (signal.rs:946-955) — and nowhere else.
//
// CONTROL ARMS (a)(b)(c). The SAME subscriber, the SAME `peek`, at the three
// other emit sites the crate has: `signal::set`, the `derived::recompute`
// span, and the `signal::flush` span. All three are already outside the
// borrow and all three return the payload cleanly. That is what makes this a
// hole in the hoist rather than a policy against subscribers touching
// signals.
// =========================================================================

#[test]
fn w1_a_trace_subscriber_may_touch_a_signal_from_every_trace_emit_site() {
    let (set_arm, recompute_arm, flush_arm, unsubscribe_arm) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            // The signal the subscriber reads. Value 7 is the positive
            // observable: a control arm that merely "did not panic" would go
            // green on a subscriber that was never dispatched at all.
            let probe = Signal::new(7_i32);
            let seen = Rc::new(Cell::new(-1_i32));
            install_subscriber();

            // ---- (a) CONTROL: `signal::set` — the emit `6ec897697` hoisted.
            {
                let p = probe.clone();
                let seen = Rc::clone(&seen);
                arm_hook("signal::set", move || seen.set(p.peek()));
            }
            let target = Signal::new(0_i32);
            let set_arm = (catch_msg(|| target.set(1)), seen.get());

            // ---- (b) CONTROL: the `derived::recompute` span.
            seen.set(-1);
            {
                let p = probe.clone();
                let seen = Rc::clone(&seen);
                arm_hook("derived::recompute", move || seen.set(p.peek()));
            }
            let src = Signal::new(1_i32);
            let d = derived_with_eq(|x: &i32, y: &i32| x == y, {
                let src = src.clone();
                move || src.get() * 2
            });
            let recompute_arm = (
                catch_msg(|| {
                    src.set(5);
                    SignalRuntime::flush();
                }),
                seen.get(),
            );
            assert_eq!(d.peek(), 10, "control (b) must have actually recomputed");

            // ---- (c) CONTROL: the `signal::flush` span.
            seen.set(-1);
            {
                let p = probe.clone();
                let seen = Rc::clone(&seen);
                arm_hook("signal::flush", move || seen.set(p.peek()));
            }
            let flush_arm = (catch_msg(SignalRuntime::flush), seen.get());

            // ---- (d) THE ATTACK: `signal::unsubscribe`.
            seen.set(-1);
            {
                let p = probe.clone();
                let seen = Rc::clone(&seen);
                arm_hook("signal::unsubscribe", move || seen.set(p.peek()));
            }
            let w = WidgetId::from_raw(std::num::NonZeroU64::new(4242).expect("nonzero"));
            SignalRuntime::subscribe_widget(w, &src, FieldTag::LayoutAffecting);
            let unsubscribe_arm = (
                catch_msg(move || SignalRuntime::unregister_widget_subscriptions(None, w)),
                seen.get(),
            );

            uninstall_subscriber();
            (set_arm, recompute_arm, flush_arm, unsubscribe_arm)
        });
        drop(scope);
        out
    });

    // The three controls first — they are the load-bearing half of the claim.
    assert_eq!(
        (set_arm.0.as_deref(), set_arm.1),
        (None, 7),
        "CONTROL (a) BROKEN: a subscriber that peeks a signal from the \
         `signal::set` emit must run cleanly and observe the payload. This \
         arm exists to prove the wave-3 hoist works; if it is failing, the \
         rest of this test proves nothing."
    );
    assert_eq!(
        (recompute_arm.0.as_deref(), recompute_arm.1),
        (None, 7),
        "CONTROL (b) BROKEN: a subscriber that peeks a signal from the \
         `derived::recompute` span emit must run cleanly and observe the \
         payload (`run_computation` releases the borrow before it emits)."
    );
    assert_eq!(
        (flush_arm.0.as_deref(), flush_arm.1),
        (None, 7),
        "CONTROL (c) BROKEN: a subscriber that peeks a signal from the \
         `signal::flush` span emit must run cleanly and observe the payload."
    );

    // The attack arm. CORRECT behavior: identical to the three controls.
    assert_eq!(
        unsubscribe_arm.1,
        7,
        "INCOMPLETE HOIST — a trace subscriber that touches a signal survives \
         `signal::set`, `derived::recompute` and `signal::flush` (the three \
         control arms above, all green) but is KILLED by `signal::unsubscribe`.\n\
         \n\
         MECHANISM. `SignalRuntime::unregister_widget` (runtime.rs:703) takes \
         `self.graph.borrow_mut()` on its FIRST line and then emits \
         `openapp_trace::event!(\"signal::unsubscribe\", ..)` from INSIDE the \
         per-signal loop at runtime.rs:724 — with that mutable borrow still \
         live. `event!` dispatches synchronously into `Subscriber::on_trace`, \
         which is user code, so the subscriber's `peek` re-enters \
         `GraphCell::borrow` and trips `reentrant_graph_borrow_panic` \
         (graph.rs:667). First line of the panic we actually got:\n\
         \n    {msg}\n\
         \n\
         WHY THIS IS A DEFECT AND NOT A POLICY. `docs/ARCHITECTURE.md` §4.2, \
         the paragraph commit `6ec897697` added and marked BINDING, says \
         \"Every hook the runtime invokes on a user type is therefore run \
         with the borrow released\" and \"code added to this crate may not \
         narrow that\". That commit restructured `Signal::set`'s trace capture \
         precisely so \"the graph borrow can be — and is — released before the \
         dispatch\" (signal.rs:946-955). It did not touch this second trace \
         dispatch. `unregister_widget`'s own rustdoc (runtime.rs:249-252) \
         still carries the pre-§4.2 licence it was written under — \"The graph \
         borrow is held across the emit; trace subscribers never re-enter \
         signals, so this is sound (collect-then-emit-after-borrow is the \
         cleaner shape but not required for correctness here)\" — and that \
         assumption is exactly what §4.2 forbids the crate from making.\n\
         \n\
         THE DIAGNOSTIC IS ALSO WRONG. `reentrant_graph_borrow_panic` tells \
         the reader \"The framework deliberately runs every hook it knows \
         about OUTSIDE the borrow … If you are seeing this, the re-entry came \
         from a hook that is NOT on that list — e.g. a Deref/Index/Hash/Ord \
         impl on a payload type\". A trace subscriber is a hook the crate \
         knows about and hoisted elsewhere, so the backstop sends the reader \
         hunting a `Deref` impl that does not exist.\n\
         \n\
         CONSEQUENCE. `SignalRuntime::unregister_widget_subscriptions` is \
         public and is the widget runtime's slotmap DROP HANDLER — it runs on \
         every widget teardown, i.e. on every `for_each` row removal, every \
         `dynamic` rebuild and every window close. Any DevTools/inspector \
         subscriber that reads app state to render a row therefore turns \
         routine widget teardown into a hard panic, and only with DevTools \
         attached, which is the worst possible time to discover it. See `w2` \
         for what the unwind leaves behind.\n\
         \n\
         SUGGESTED FIX. Collect-then-emit, which the site's own comment \
         already names as \"the cleaner shape\": accumulate the removed \
         `(SignalKey, WidgetId)` pairs into a `Vec` inside the borrow, `drop` \
         the borrow, then emit one `signal::unsubscribe` per pair. That is \
         the same restructuring `Signal::set`'s `prev` capture received. \
         Delete the stale licence sentence from the rustdoc in the same \
         commit, and extend §4.2's enumeration to name `Subscriber::on_trace` \
         explicitly so the next emit site added to this crate is covered by \
         the written rule rather than by luck.",
        msg = unsubscribe_arm
            .0
            .as_deref()
            .map(|m| m.lines().next().unwrap_or(m).to_string())
            .unwrap_or_else(|| "<no panic — the fix has landed>".to_string()),
    );
    assert!(
        unsubscribe_arm.0.is_none(),
        "the `signal::unsubscribe` emit must not panic; got: {:?}",
        unsubscribe_arm.0
    );
}

// =========================================================================
// W2 — the widget-index scrub is ALL-OR-NOTHING.
//
// MECHANISM. `unregister_widget` (runtime.rs:704) does
// `g.widget_to_signals.remove(&widget_id)` FIRST — taking the widget's whole
// edge list out of the index — and only then walks it scrubbing each signal's
// `widget_subscribers`. An unwind part-way through the walk therefore leaves
// the widget REMOVED from the widget-side index while it is still present on
// the signal-side lists of every signal the loop had not yet reached. Because
// the widget-side entry is gone, a retry of
// `unregister_widget_subscriptions` finds nothing to iterate and removes
// nothing: the stranded edge is permanent for the life of the process.
//
// The only user code in that loop is the `signal::unsubscribe` emit (`w1`),
// so today that is the reachability vector — but the ordering defect is
// separate from it and takes a separate fix (make the mutation atomic /
// restore on unwind), which is why it is filed separately.
//
// CONTROL ARM. The identical two-signal teardown with NO subscriber installed
// scrubs both signals and leaves both counts at zero.
// =========================================================================

#[test]
fn w2_a_widget_unregister_scrubs_every_signal_or_none() {
    let (control, attacked, after_retry) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            // ---- CONTROL: no subscriber, same shape.
            let c1 = Signal::new(1_i32);
            let c2 = Signal::new(2_i32);
            let cw = WidgetId::from_raw(std::num::NonZeroU64::new(8001).expect("nonzero"));
            SignalRuntime::subscribe_widget(cw, &c1, FieldTag::LayoutAffecting);
            SignalRuntime::subscribe_widget(cw, &c2, FieldTag::PaintOnly);
            SignalRuntime::unregister_widget_subscriptions(None, cw);
            let control = (
                SignalRuntime::widget_subscription_count(cw),
                SignalRuntime::signal_widget_subscriber_count(&c1),
                SignalRuntime::signal_widget_subscriber_count(&c2),
            );

            // ---- ATTACK: the same teardown with a signal-touching subscriber.
            let probe = Signal::new(7_i32);
            let s1 = Signal::new(1_i32);
            let s2 = Signal::new(2_i32);
            let w = WidgetId::from_raw(std::num::NonZeroU64::new(9001).expect("nonzero"));
            SignalRuntime::subscribe_widget(w, &s1, FieldTag::LayoutAffecting);
            SignalRuntime::subscribe_widget(w, &s2, FieldTag::PaintOnly);
            install_subscriber();
            {
                let p = probe.clone();
                arm_hook("signal::unsubscribe", move || {
                    let _ = p.peek();
                });
            }
            let _ = catch_msg(move || SignalRuntime::unregister_widget_subscriptions(None, w));
            uninstall_subscriber();
            let attacked = (
                SignalRuntime::widget_subscription_count(w),
                SignalRuntime::signal_widget_subscriber_count(&s1),
                SignalRuntime::signal_widget_subscriber_count(&s2),
            );

            // Can the host repair it? Re-run the documented teardown call
            // with nothing installed.
            SignalRuntime::unregister_widget_subscriptions(None, w);
            let after_retry = (
                SignalRuntime::widget_subscription_count(w),
                SignalRuntime::signal_widget_subscriber_count(&s1),
                SignalRuntime::signal_widget_subscriber_count(&s2),
            );
            (control, attacked, after_retry)
        });
        drop(scope);
        out
    });

    assert_eq!(
        control,
        (0, 0, 0),
        "CONTROL BROKEN: an ordinary two-signal widget teardown must leave the \
         widget-side index and BOTH signal-side lists empty. If this arm is \
         red the attack arm below proves nothing."
    );

    assert_eq!(
        after_retry,
        (0, 0, 0),
        "NON-ATOMIC INDEX SCRUB — a widget teardown that unwinds part-way \
         leaves a DESTROYED widget permanently attached to a live signal, and \
         the documented repair call cannot remove it.\n\
         \n\
         OBSERVED. Widget `w` was subscribed to two signals. With a trace \
         subscriber installed (the `w1` vector) the teardown unwound, leaving \
         (widget_subscription_count, s1_subscribers, s2_subscribers) = \
         {attacked:?}; a second, clean `unregister_widget_subscriptions(None, w)` \
         left {after_retry:?}. The control arm — identical shape, no \
         subscriber — is {control:?}.\n\
         \n\
         MECHANISM. `SignalRuntime::unregister_widget` (runtime.rs:704) opens \
         with `g.widget_to_signals.remove(&widget_id)`, taking the widget's \
         ENTIRE edge list out of the widget-side index before scrubbing any \
         signal-side list. The scrub then walks that list emitting a \
         `signal::unsubscribe` per removal. An unwind out of the emit (or out \
         of anything else the loop ever calls) abandons the walk: the widget \
         is already gone from `widget_to_signals`, so the surviving \
         `widget_subscribers` entries have no index path back to them. \
         `unregister_widget_subscriptions` is idempotent-by-emptiness, not \
         idempotent-by-repair, so retrying is a no-op.\n\
         \n\
         CONSEQUENCE. Every later write to `s2` walks its `widget_subscribers` \
         list and pushes a `(WidgetId, FieldTag)` pair for a widget that no \
         longer exists onto `PENDING_WIDGET_DIRTY` — forever. Combined with \
         wave 4's finding that the widget subscription index carries no owner \
         dimension, a `WidgetId` later minted by a DIFFERENT window inherits \
         those dirty marks and repaints on a signal it never read.\n\
         \n\
         SUGGESTED FIX. Make the mutation atomic with respect to unwinding: \
         scrub the signal-side lists FIRST and remove the `widget_to_signals` \
         entry only after the walk completes, or hold the taken list in a \
         drop-guard that puts the unscrubbed remainder back on unwind. \
         Hoisting the emit out of the borrow (the `w1` fix) removes today's \
         only unwind vector but does not make the sequence safe for the next \
         fallible thing added to that loop.",
        attacked = attacked,
        after_retry = after_retry,
        control = control,
    );
}

// =========================================================================
// W3 — a derived's value follows its CURRENT source, even when the memo
// comparison ran a nested flush.
//
// MECHANISM (the TOCTOU the hoist introduced). `write_derived_memoized`
// (signal.rs:1084-1163) is now three steps:
//
//   1. snapshot the old payload's `Rc` under a short borrow, release;
//   2. run `eq(old, new)` with NO borrow held — user code;
//   3. re-take the borrow and write `new_value`.
//
// `new_value` was computed BEFORE step 2 ran, from the source values as they
// were then. If the user's `eq` writes a source and drives a nested
// `SignalRuntime::flush()`, that nested flush recomputes this very derived
// from the NEW source and writes the correct value — and then step 3
// overwrites it with the stale one. Step 3 re-validates that the CELL still
// exists (the comment at signal.rs:1150-1156 says so) but not that the VALUE
// it is about to clobber is newer than the one it carries.
//
// The rustdoc frames this as benign: "the finalize step is the LAST write, so
// `write_derived_memoized` wins — the same 'last write wins' contract
// `Signal::update` documents". For `update` the last write is the freshest
// one. Here the last write is the stalest one.
//
// DISPLACEMENT. Before `6ec897697` the `eq` ran under `borrow_mut()`, so
// `src.set(100)` inside it aborted with `RefCell already mutably borrowed`.
// The hoist turned a loud panic into a silently wrong rendered value.
//
// CONTROL ARM. The identical hostile `eq` — same write, same arming, same
// everything — minus the nested `flush()`. The outer flush's own write-round
// loop picks the source write up and the derived converges to 100. That
// isolates the defect to the stale write-back across the released borrow, not
// to "an `eq` that writes", which `derived_with_eq`'s rustdoc explicitly
// permits: "the comparison runs with no graph borrow held, so it may freely
// read, write, mint or drop signals (C-1 / P2)".
// =========================================================================

#[test]
fn w3_a_derived_converges_to_its_current_source_after_a_memo_eq_nested_flush() {
    struct Arm {
        src: i32,
        derived: i32,
        pending: bool,
    }

    fn run_arm(nested_flush: bool) -> Arm {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let src = Signal::new(1_i32);
            let armed = Rc::new(Cell::new(false));
            let d = derived_with_eq(
                {
                    let src = src.clone();
                    let armed = Rc::clone(&armed);
                    move |x: &i32, y: &i32| {
                        if armed.get() {
                            // Fire ONCE, so the comparison terminates.
                            armed.set(false);
                            // Both of these are sanctioned: the
                            // `derived_with_eq` rustdoc says `eq` "may freely
                            // read, write, mint or drop signals", and a nested
                            // flush is a shape `3ec60e179` deliberately
                            // hardened.
                            src.set(100);
                            if nested_flush {
                                SignalRuntime::flush();
                            }
                        }
                        x == y
                    }
                },
                {
                    let src = src.clone();
                    move || src.get()
                },
            );
            SignalRuntime::flush();
            assert_eq!(d.peek(), 1, "seed value");

            armed.set(true);
            src.set(2);
            SignalRuntime::flush();
            // A second flush: if the graph knew it was stale it would repair
            // itself here.
            SignalRuntime::flush();

            Arm {
                src: src.peek(),
                derived: d.peek(),
                pending: SignalRuntime::has_pending(),
            }
        });
        drop(scope);
        out
    }

    let (control, attacked) = on_main(|| (run_arm(false), run_arm(true)));

    assert_eq!(
        (control.src, control.derived),
        (100, 100),
        "CONTROL BROKEN: a memo `eq` that writes a source signal (with NO \
         nested flush) must still converge — the outer flush's write-round \
         loop picks the write up. `derived_with_eq`'s rustdoc explicitly \
         permits `eq` to write. If this arm is red the attack arm proves \
         nothing about the nested-flush TOCTOU."
    );

    assert_eq!(
        (attacked.src, attacked.derived),
        (100, 100),
        "STALE WRITE-BACK ACROSS THE HOISTED BORROW — a derived parked \
         permanently on a value its source has not held for two flushes.\n\
         \n\
         OBSERVED. source = {src}, derived = {derived}, \
         `SignalRuntime::has_pending()` = {pending}. The CONTROL arm — the \
         identical hostile `eq` minus one `SignalRuntime::flush()` call — \
         converged to (100, 100). Two further flushes do not repair the \
         attacked arm: the derived is not dirty, so nothing recomputes it. A \
         widget bound to this derived renders {derived} for the rest of the \
         session while the model says {src}.\n\
         \n\
         MECHANISM. `write_derived_memoized` (signal.rs:1084) is \
         snapshot / compare-outside-the-borrow / finalize. `new_value` is \
         computed from the source BEFORE the comparison runs. The user's `eq` \
         then runs at signal.rs:1117-1123 with the borrow released, writes the \
         source and drives a nested flush; that nested flush recomputes this \
         same derived from the CURRENT source and correctly writes 100. Step 3 \
         (signal.rs:1145-1163) then re-takes the borrow and `mem::replace`s \
         the cell with the STALE `new_value`. The re-validation at \
         signal.rs:1150-1156 checks that the cell still EXISTS — it does not \
         check that the payload it is about to destroy is newer than the one \
         being written.\n\
         \n\
         DISPLACEMENT, NOT A NEW BUG CLASS. Before `6ec897697` the comparison \
         ran under `graph.borrow_mut()`, so `src.set(100)` from inside `eq` \
         aborted with `RefCell already mutably borrowed`. The hoist is right \
         and should stay; what it did NOT bring with it is the atomicity the \
         single borrow used to provide for free. The rustdoc's framing — \"the \
         finalize step is the LAST write, so `write_derived_memoized` wins — \
         the same 'last write wins' contract `Signal::update` documents\" — \
         reads as benign because for `update` the last write IS the freshest. \
         Here it is the stalest, which is the opposite guarantee.\n\
         \n\
         SUGGESTED FIX. Make step 3 detect the interleave rather than assume \
         it away. The cheapest total form: capture the cell's payload identity \
         (`Rc::as_ptr(&cell.value)`, or a per-cell write epoch) alongside the \
         step-1 snapshot and, if it has moved when step 3 re-acquires, ABANDON \
         the write and re-mark the computation dirty so the flush recomputes \
         it from the current sources. Returning `false` (unchanged) there \
         would be wrong — the value must be recomputed, not suppressed. \
         Whatever is chosen, §4.2's ordering sentence needs to say what \
         happens when the enclosing operation's write-back is the OLDER one, \
         because today it promises only that it wins.",
        src = attacked.src,
        derived = attacked.derived,
        pending = attacked.pending,
    );
}

// =========================================================================
// W4 — `LeakCheck` reports the leak it was asked about.
//
// MECHANISM. `leak_check.rs::settle()` is one line — `SignalRuntime::flush()`
// — and `LeakCheck::run` calls it at both edges (leak_check.rs:167-172).
// `flush()` PANICS in debug on a cycle-cap trip (runtime.rs:328-339), before
// the `assert_flat` comparison and before its own graveyard drain
// (runtime.rs:361). So when the checked body leaves the graph over the cap,
// the trailing `LeakSnapshot::settled()` explodes with a cycle report and the
// leak the harness exists to find is never compared, never named, never
// mentioned.
//
// This is not an exotic input: wave 4 established that a PURE-DERIVED, fully
// acyclic 17-link pipeline trips the same cap. So a correct application shape
// can make every `LeakCheck` in a suite report a cycle instead of a leak. The
// body below leaks TWO cells and the caller is told about neither.
// =========================================================================

#[test]
fn w4_leakcheck_names_itself_when_its_own_settle_cannot_complete() {
    let (panic_msg, leaked_handles) = on_main(|| {
        let held: Rc<RefCell<Vec<Signal<i32>>>> = Rc::new(RefCell::new(Vec::new()));
        let keep: Rc<RefCell<Vec<EffectHandle>>> = Rc::new(RefCell::new(Vec::new()));
        let msg = {
            let held = Rc::clone(&held);
            let keep = Rc::clone(&keep);
            catch_msg(move || {
                LeakCheck::around(move || {
                    // A genuine leak: a cell minted inside, handle retained
                    // outside. Exactly what the harness's own panic text
                    // describes.
                    held.borrow_mut().push(Signal::new(1_i32));
                    // ... and a graph left over the iteration cap.
                    let a = Signal::new(0_i32);
                    let e = guarded_effect({
                        let a = a.clone();
                        move || {
                            let v = a.get();
                            a.set(v + 1);
                        }
                    });
                    keep.borrow_mut().push(e);
                    held.borrow_mut().push(a);
                });
            })
        };
        let n = held.borrow().len();
        drop(keep);
        (msg, n)
    });

    assert_eq!(
        leaked_handles, 2,
        "self-check: the body was supposed to retain two signal handles"
    );

    let msg = panic_msg.expect(
        "the body leaks two cells, so `LeakCheck::around` must fail somehow — \
         if it returned cleanly the harness is broken in a different way",
    );

    assert!(
        msg.contains("LeakCheck"),
        "LEAK HARNESS SWALLOWS ITS OWN VERDICT — `LeakCheck::around` was \
         handed a body that leaks two signal cells and reported neither the \
         leak nor its own name. What the caller actually saw was:\n\
         \n\
         {msg}\n\
         \n\
         MECHANISM. `leak_check.rs::settle()` is a bare \
         `SignalRuntime::flush()` (leak_check.rs:190-192) and \
         `LeakCheck::run` calls it at both edges before `assert_flat` \
         (leak_check.rs:167-172). `flush()` hard-panics in debug on a \
         cycle-cap trip (runtime.rs:328-339) — BEFORE `assert_flat` runs and \
         before its own trailing `drain_graveyard()` at runtime.rs:361. The \
         panic therefore (a) replaces the leak verdict with an unrelated \
         cycle report naming a `pub(crate)` slotmap key no application \
         developer can map back to source, (b) skips the reclaim, so any \
         count the caller reads after catching it is wrong, and (c) gives no \
         hint that a leak check was even in flight.\n\
         \n\
         WHY IT MATTERS. The cap trip is reachable from CORRECT code — wave 4 \
         established that a pure-derived, effect-free, acyclic 17-link \
         pipeline plus one summary derived trips it. So this is not 'garbage \
         in': an ordinary app shape turns every `LeakCheck` in the suite into \
         a cycle report, and the leak the test was written to catch ships.\n\
         \n\
         SUGGESTED FIX. `settle()` must not be able to eat the verdict. Catch \
         the flush panic inside `LeakSnapshot::settled`, still capture the \
         counts, still run `assert_flat`, and report BOTH — 'LeakCheck: the \
         runtime could not be settled (<cycle report>); counts at that instant \
         grew by …'. Drain the graveyard from a drop-guard so the reclaim \
         happens on the unwind path too. At minimum the message must contain \
         the string `LeakCheck` so the reader knows which harness failed.",
    );
}

// =========================================================================
// W5 — the sentinel's numbers must RECONCILE with the arena they are a
//      diagnostic for.
//
// CLAIM UNDER ATTACK (leak_sentinel.rs module docs, as `6ec897697`-era V2
// shipped them): "`live_count` for a `MintKind::Signal` row is consequently a
// true count of cells from that site whose last handle has NOT yet dropped —
// it agrees with `SignalRuntime::signal_count` as ground truth, and pure churn
// reads as zero."
//
// MECHANISM. `note_signal_reclaimed` runs from `SignalToken::drop` — i.e. when
// the last HANDLE drops. The CELL is not removed from the slotmap then; it is
// pushed onto the V2 graveyard and reclaimed at the next `flush()` /
// `drain_graveyard()`. Between those two points the cell is live in every
// sense `signal_count()` measures and invisible to the sentinel. A hot path
// that mints and drops without an intervening flush therefore grows the arena
// while the framework's own leak diagnostic reads flat.
//
// The V2 token model created this window — under V1 a default-scope cell was
// immortal and the two numbers could not diverge — so this is the sentinel's
// V2 rewrite not finishing the job, not an ancient wart.
//
// # REWRITTEN when the fix landed — and it pins MORE than the original
//
// The original assertion was `Σ live_count == signal_count()`, and the
// original SUGGESTED FIX was "move the decrement from `SignalToken::drop` to
// the disposal point". That fix cannot be taken: it breaks `g6` in THIS FILE,
// which mints and drops twenty default-scope signals with no drain in between
// and requires the sentinel to stay silent and every row to fall back to zero.
// Decrementing at disposal makes those twenty cells read as twenty LIVE cells
// from one site and trips the threshold — i.e. the headline V2 property
// ("pure mint/drop churn never reaches the threshold") would be traded away to
// buy this one.
//
// `live_count` is a HANDLE count and must stay one: a retained handle and an
// un-drained graveyard are different bugs with different fixes, and folding
// them together would libel exactly the churn `live_count` exists to
// exonerate. So the witness's OWN second branch is the one the fix took — the
// missing term is PUBLISHED (`LeakSiteRow::backlog_count`) and the docs stop
// claiming a bare agreement — and this arm now pins the total identity rather
// than the partial one:
//
//     Σ live_count + Σ backlog_count == signal_count()
//
// Three things make that strictly stronger than the original assertion:
//
//   * it is an EXACT identity over the whole table, so an over-count is caught
//     as well as an under-count (the original could only ever see the
//     `saturating_sub` under-report direction);
//   * `backlog_count` must be NON-ZERO at the measured instant, so a fix that
//     "reconciles" by publishing a column that is always zero fails; and
//   * `live_count` must simultaneously read the RETAINED handle count (1 —
//     `src`), so a fix that reconciles by widening `live_count` back into an
//     arena count — the move `g6` forbids — fails here too.
//
// And after a drain both columns must be zero: the backlog is a backlog, not
// a second leak counter.
// =========================================================================

// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). DEBUG-ONLY BY
// DESIGN: every observable below is a `leak_sentinel` row, and the sentinel is
// `#[cfg(debug_assertions)]` end to end — in a release build `site_table()` is
// a documented inert stub returning an empty `Vec` and the `record_*` hooks do
// not exist at all (`leak_sentinel.rs`, "Zero release cost — the
// `debug_assertions` gate"). Un-gated, this test asserted a debug diagnostic
// against a build that deliberately does not carry it. The RELEASE side of the
// same contract — the table is empty, and nothing warns — is pinned by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[cfg(debug_assertions)]
#[test]
fn w5_sentinel_live_count_matches_the_arena_it_claims_as_ground_truth() {
    const N: usize = 20;

    let (baseline_cells, cells_after, live_total, backlog_total, drained_rows, after_drain) =
        on_main(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_signals::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_signals::leak_sentinel"])
                    .expect("reset after fixture teardown")
            };
            leak_sentinel::set_threshold_for_test(4);
            leak_sentinel::begin_capture_for_test();

            let baseline_cells = settled().0;
            // One retained default-scope source, then N mint-and-drop deriveds.
            // Every derived handle dies at the end of its iteration; NOTHING is
            // flushed or drained inside the loop.
            let src = Signal::new(0_i32);
            for _ in 0..N {
                let d = derived_with_eq(|a: &i32, b: &i32| a == b, {
                    let src = src.clone();
                    move || src.get()
                });
                assert_eq!(d.peek(), 0);
            }

            let cells_after = SignalRuntime::signal_count();
            let signal_rows = || {
                leak_sentinel::site_table()
                    .into_iter()
                    .filter(|r| matches!(r.kind, leak_sentinel::MintKind::Signal))
                    .collect::<Vec<_>>()
            };
            let live_total: usize = signal_rows().iter().map(|r| r.live_count).sum();
            let backlog_total: usize = signal_rows().iter().map(|r| r.backlog_count).sum();

            // Drain WITHOUT dropping `src`: the backlog must clear, the one
            // retained handle must not.
            SignalRuntime::drain_graveyard();
            let drained_rows: (usize, usize) = (
                signal_rows().iter().map(|r| r.live_count).sum(),
                signal_rows().iter().map(|r| r.backlog_count).sum(),
            );

            drop(src);
            let after_drain = settled();
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_signals::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_signals::leak_sentinel"])
                    .expect("reset after fixture teardown")
            };
            (
                baseline_cells,
                cells_after,
                live_total,
                backlog_total,
                drained_rows,
                after_drain,
            )
        });

    assert_eq!(
        (baseline_cells, after_drain),
        (0, (0, 0)),
        "self-check: the arena must start and end empty for the comparison \
         below to mean anything"
    );

    assert_eq!(
        live_total + backlog_total,
        cells_after,
        "LEAK SENTINEL DOES NOT RECONCILE WITH THE ARENA IT DIAGNOSES — after \
         {N} default-scope mint-and-drop iterations with no flush, the arena \
         holds {cells_after} live signal cells while the whole \
         `MintKind::Signal` table accounts for {live_total} held + \
         {backlog_total} awaiting reclaim.\n\
         \n\
         MECHANISM. `note_signal_reclaimed` is called from \
         `SignalToken::drop`, i.e. at last-HANDLE-drop. The cell is not removed \
         from the slotmap there — it is queued on the V2 graveyard and disposed \
         at the next `flush()` / `drain_graveyard()`. Everything between those \
         two points is a live cell the handle count has already forgotten, and \
         it is the ONE growth channel the V2 token model introduced (under V1 a \
         default-scope cell was immortal, so the numbers could not diverge). \
         The `saturating_sub` in the reclaim path guarantees a mismatch is \
         silent in the UNDER-reporting direction, which for a diagnostic is the \
         worse of the two.\n\
         \n\
         CONSEQUENCE. A DevTools leak pane rendering `site_table()` shows a \
         clean table at the exact instant a `for_each` rebuild is holding \
         {cells_after} un-reclaimed cells, and a developer chasing in-frame \
         allocation churn is told there is nothing there. A host that mints and \
         drops off the frame loop (a background poll, a non-rendering worker \
         tick) never drains and grows without bound under a silent diagnostic.\n\
         \n\
         FIX. Publish the missing term rather than widening `live_count` (which \
         `g6` in this file forbids — pure churn must still read zero): a \
         per-row backlog column fed at last-handle drop and cleared at the \
         single arena-removal point, plus module docs that state the identity \
         `live + backlog == signal_count` instead of claiming `live` alone \
         agrees."
    );

    assert_eq!(
        (live_total, backlog_total),
        (1, N),
        "and the two columns must MEAN what they say: exactly one handle is \
         still held (`src`), and exactly {N} cells are awaiting reclaim. A \
         reconciliation that moves the whole population into one column — \
         either a `live_count` widened back into an arena count, or a backlog \
         column that is always zero — satisfies the identity above and is \
         still the defect. Got live={live_total}, backlog={backlog_total}."
    );

    assert_eq!(
        drained_rows,
        (1, 0),
        "after `drain_graveyard()` the backlog must be EMPTY while the retained \
         handle's row is untouched — the backlog is a backlog, not a second \
         leak counter. Got live={}, backlog={}.",
        drained_rows.0,
        drained_rows.1
    );
}

// #########################################################################
// GREEN PINS — attacks that FAILED. For this wave these are the evidence
// that `6ec897697` genuinely works, not merely that it compiles.
// #########################################################################

// =========================================================================
// G1 — a payload whose `Clone` AND whose `Debug` write signals survives
// `peek` / `get` / `update` / `set`.
//
// The wave-3 P2/P2b family re-attacked from the outside with ONE payload type
// that is hostile on both hooks at once, and with a positive observable (the
// audit counter) rather than "did not panic". It HELD.
// =========================================================================

#[test]
fn g1_payload_clone_and_debug_hooks_may_write_signals() {
    let (peek_v, update_v, audit_after_reads, audit_after_set, set_v) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let audit = Signal::new(0_i32);
            AUDIT.with(|a| *a.borrow_mut() = Some(audit.clone()));

            let s = Signal::new(Audited(5));
            // `peek` clones -> user `Clone` writes `audit`, outside the borrow.
            let peek_v = s.peek().value();
            // `get` clones through the same hoisted path.
            let get_v = s.get().value();
            assert_eq!(get_v, 5, "get must return the payload");
            // `update`'s read-out clones, then the closure runs, then the
            // write-back.
            s.update(|v| *v = Audited(v.value() + 1));
            let update_v = s.peek().value();
            let audit_after_reads = audit.peek();

            // The trace path: `Debug::fmt` runs during the `signal::set` emit,
            // with a subscriber installed, and writes `audit`.
            install_subscriber();
            arm_hook("__never__", || {});
            s.set(Audited(42));
            uninstall_subscriber();
            let set_v = s.peek().value();
            let audit_after_set = audit.peek();

            AUDIT.with(|a| *a.borrow_mut() = None);
            (peek_v, update_v, audit_after_reads, audit_after_set, set_v)
        });
        drop(scope);
        out
    });

    assert_eq!(peek_v, 5, "peek must return the payload it snapshotted");
    assert_eq!(update_v, 6, "update's read-out + write-back must land");
    assert_eq!(set_v, 42, "the trace-active set must land");
    assert!(
        audit_after_reads > 0,
        "the hostile `Clone` must actually have written the audit signal — \
         otherwise this pin is vacuous"
    );
    assert!(
        audit_after_set > audit_after_reads,
        "the hostile `Debug` must actually have written the audit signal \
         during the `signal::set` emit (audit was {audit_after_reads}, is \
         {audit_after_set})"
    );
}

// =========================================================================
// G2 — both `set` paths are symmetric under a signal-touching subscriber.
//
// The inherent `Signal::<T: Debug>::set` takes a graph borrow to snapshot
// `prev`; `SignalSetFallback::set` (`T: !Debug`) historically took none at
// all, so the two paths had DIFFERENT re-entrancy behaviour depending on
// whether the payload happened to derive `Debug`. Post-hoist they agree: both
// dispatch with no borrow held. It HELD.
// =========================================================================

#[test]
fn g2_both_set_paths_dispatch_with_no_graph_borrow_held() {
    let (dbg_panic, dbg_seen, fallback_panic, fallback_seen, fallback_value) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let probe = Signal::new(11_i32);
            let seen = Rc::new(Cell::new(-1_i32));
            install_subscriber();
            {
                let p = probe.clone();
                let seen = Rc::clone(&seen);
                arm_hook("signal::set", move || seen.set(p.peek()));
            }

            let dbg = Signal::new(0_i32);
            let dbg_panic = catch_msg({
                let dbg = dbg.clone();
                move || dbg.set(1)
            });
            let dbg_seen = seen.get();

            seen.set(-1);
            let nodbg = Signal::new(NoDebugPayload(0));
            let fallback_panic = catch_msg({
                let nodbg = nodbg.clone();
                move || SignalSetFallback::set(&nodbg, NoDebugPayload(1))
            });
            let fallback_seen = seen.get();
            let fallback_value = nodbg.peek().value();

            uninstall_subscriber();
            (
                dbg_panic,
                dbg_seen,
                fallback_panic,
                fallback_seen,
                fallback_value,
            )
        });
        drop(scope);
        out
    });

    assert_eq!(dbg_panic, None, "the `T: Debug` set path must not panic");
    assert_eq!(
        dbg_seen, 11,
        "the subscriber must observe the probe payload"
    );
    assert_eq!(
        fallback_panic, None,
        "the `T: !Debug` fallback set path must not panic"
    );
    assert_eq!(
        fallback_seen, 11,
        "the subscriber must observe the probe payload on the fallback path \
         too — the two paths must not diverge on whether `T: Debug`"
    );
    assert_eq!(fallback_value, 1, "the fallback write must land");
}

// =========================================================================
// G3 — a memo `eq` that drops the last handle to its OWN derived, mid
// comparison, and drains the graveyard.
//
// The exact window `write_derived_memoized`'s step-3 re-validation comment
// names (signal.rs:1150-1156). It HELD: no panic, no use-after-dispose, and
// the arena is clean afterwards.
// =========================================================================

#[test]
fn g3_memo_eq_may_dispose_its_own_derived_mid_compare() {
    let (panicked, counts) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let src = Signal::new(1_i32);
            let stash: Rc<RefCell<Option<ReadSignal<i32>>>> = Rc::new(RefCell::new(None));
            let d = derived_with_eq(
                {
                    let stash = Rc::clone(&stash);
                    move |x: &i32, y: &i32| {
                        // Drop the derived's own last handle, then force the
                        // reclaim — so step 3 re-acquires against a cell that
                        // is genuinely gone.
                        stash.borrow_mut().take();
                        SignalRuntime::drain_graveyard();
                        x == y
                    }
                },
                {
                    let src = src.clone();
                    move || src.get()
                },
            );
            *stash.borrow_mut() = Some(d);
            src.set(2);
            let panicked = catch_msg(SignalRuntime::flush);
            drop(src);
            (panicked, settled())
        });
        drop(scope);
        out
    });

    assert_eq!(
        panicked, None,
        "an `eq` that disposes its own derived mid-compare must not panic"
    );
    assert_eq!(
        counts,
        (0, 0),
        "the disposed derived must leave neither a signal cell nor a \
         computation behind"
    );
}

// =========================================================================
// G4 — a memo `eq` may mint signals and write signals, and the graph still
// converges. It HELD. (This is `w3`'s control half, pinned standalone so a
// fix to `w3` cannot quietly forbid what the rustdoc permits.)
// =========================================================================

#[test]
fn g4_memo_eq_may_mint_and_write_signals_and_the_graph_converges() {
    let (compares, derived_value, src_value, pending) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let src = Signal::new(1_i32);
            let compares = Rc::new(Cell::new(0_usize));
            let armed = Rc::new(Cell::new(false));
            let d = derived_with_eq(
                {
                    let src = src.clone();
                    let compares = Rc::clone(&compares);
                    let armed = Rc::clone(&armed);
                    move |x: &i32, y: &i32| {
                        compares.set(compares.get() + 1);
                        // Mint (and immediately drop) a signal from inside the
                        // comparison.
                        let tmp = Signal::new(0_u8);
                        assert_eq!(tmp.peek(), 0);
                        if armed.get() {
                            armed.set(false);
                            src.set(100);
                        }
                        x == y
                    }
                },
                {
                    let src = src.clone();
                    move || src.get()
                },
            );
            SignalRuntime::flush();
            armed.set(true);
            src.set(2);
            SignalRuntime::flush();
            (
                compares.get(),
                d.peek(),
                src.peek(),
                SignalRuntime::has_pending(),
            )
        });
        drop(scope);
        out
    });

    assert!(
        compares >= 2,
        "the memo comparison must have run more than once (got {compares})"
    );
    assert_eq!(src_value, 100, "the `eq`'s source write must have landed");
    assert_eq!(
        derived_value, 100,
        "the derived must converge to the source value its own `eq` wrote"
    );
    assert!(!pending, "the graph must be quiescent after the flush");
}

// =========================================================================
// G5 — a trace subscriber's write to a DIFFERENT signal during `signal::set`
// lands and is not clobbered by the enclosing write. It HELD.
//
// (The subscriber's write to the SAME signal is shadowed by the enclosing
// `set_write` — that is the ordering §4.2 documents, so it is pinned here as
// documented behavior rather than reported as a defect.)
// =========================================================================

#[test]
fn g5_a_subscriber_write_during_set_lands_on_other_signals() {
    let (panicked, same, other) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let a = Signal::new(0_i32);
            let b = Signal::new(0_i32);
            install_subscriber();
            {
                let a2 = a.clone();
                let b2 = b.clone();
                arm_hook("signal::set", move || {
                    a2.set(999);
                    b2.set(777);
                });
            }
            let panicked = catch_msg({
                let a = a.clone();
                move || a.set(5)
            });
            uninstall_subscriber();
            (panicked, a.peek(), b.peek())
        });
        drop(scope);
        out
    });

    assert_eq!(
        panicked, None,
        "a subscriber that writes signals during `signal::set` must not panic"
    );
    assert_eq!(
        same, 5,
        "§4.2: a hook that writes the very cell the enclosing operation is \
         writing is overwritten by the enclosing operation's write-back"
    );
    assert_eq!(
        other, 777,
        "a subscriber's write to an unrelated signal must LAND — installing a \
         DevTools subscriber must not silently discard its side effects"
    );
}

// =========================================================================
// G6 — default-scope mint/drop churn never trips the sentinel's threshold.
//
// The V2 rewrite's headline claim (leak_sentinel.rs:70-73): "because the
// count is now decrement-aware — a site that mints and reclaims never reaches
// the threshold at all." Twenty iterations at a threshold of four. It HELD:
// zero warnings, and every row falls back to zero.
// =========================================================================

#[test]
fn g6_default_scope_mint_drop_churn_never_warns() {
    let (warnings, rows_live) = on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_signals::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .expect("reset after fixture teardown")
        };
        leak_sentinel::set_threshold_for_test(4);
        leak_sentinel::begin_capture_for_test();
        for _ in 0..20 {
            let s = Signal::new(0_i32);
            assert_eq!(s.peek(), 0);
        }
        let warnings = leak_sentinel::take_captured_warnings_for_test();
        let rows_live: usize = leak_sentinel::site_table()
            .iter()
            .map(|r| r.live_count)
            .sum();
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_signals::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .expect("reset after fixture teardown")
        };
        (warnings, rows_live)
    });

    assert!(
        warnings.is_empty(),
        "pure mint/drop churn must never cross the threshold; got: {warnings:?}"
    );
    assert_eq!(
        rows_live, 0,
        "every churned site's live count must fall back to zero"
    );
}

// =========================================================================
// G7 — `LeakCheck` still catches an ordinary retained-handle leak, and names
// the grown index. It HELD, so `w4` is about the settle path blowing up, not
// about the comparison being broken.
// =========================================================================

#[test]
fn g7_leakcheck_still_names_a_plain_retained_handle_leak() {
    let msg = on_main(|| {
        let held: Rc<RefCell<Vec<Signal<i32>>>> = Rc::new(RefCell::new(Vec::new()));
        let h2 = Rc::clone(&held);
        let msg = catch_msg(move || {
            LeakCheck::around(move || {
                h2.borrow_mut().push(Signal::new(1_i32));
            });
        });
        drop(held);
        msg
    });

    let msg = msg.expect("a retained handle minted inside the closure IS a leak");
    assert!(
        msg.contains("LeakCheck detected leaked reactive cells"),
        "the harness must name itself; got: {msg}"
    );
    assert!(
        msg.contains("`signals` grew by 1"),
        "the harness must name the grown index and its delta; got: {msg}"
    );
}
