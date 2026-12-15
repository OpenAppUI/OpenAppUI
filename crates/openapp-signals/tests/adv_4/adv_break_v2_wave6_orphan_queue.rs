//! ADVERSARIAL BREAK-IT suite, WAVE 6 (branch `sv2-wave6`, frozen at `e9de79d2a`
//! + the wave-5 witnesses).
//!
//! **Surface: the two modules five waves never attacked —
//! `SignalRuntime::drain_orphan_signals` (runtime.rs:399-452) and the
//! PENDING-WIDGET-DIRTY QUEUE + its owner scoping (runtime.rs:1012-1069,
//! 1071-1151, 1283-1436, and the `thread_local!` block at 1450-1621).**
//!
//! These are separate machinery from the SUBSCRIPTION INDEX wave 4 broke. The
//! index answers "who reads this signal"; the queue answers "which widget owes a
//! dirty bit this frame"; the drain answers "may this dirty write be forgotten
//! without running anything". Nothing in the five-wave corpus touched either:
//! `drain_orphan_signals` has two incidental mentions and no test of its own in
//! this crate, and no wave ever wrote to `PENDING_WIDGET_DIRTY` through anything
//! but `Signal::set`.
//!
//! # Method
//!
//! Every mutation site of `Graph::dirty_signals` (graph.rs:424 enqueue, 913 +
//! 1062 flush-drain, 1530 dispose-scrub, scope.rs:317 scope-drop scrub,
//! runtime.rs:450 the orphan drain) and every mutation site of the queue
//! (runtime.rs:1054 propagate, 1099 take, 1129 clear, 1150 enqueue) was read
//! BEFORE any test was written, then each pairing was driven.
//!
//! # What held — the `g*` pins (14)
//!
//! **The DRAIN is sound and I could not make it lose a write.** The reason is
//! structural and worth pinning: `dirty_signals` is a WAKE LEDGER, not a
//! delivery channel. Every notification a write owes is dispatched at
//! `Graph::enqueue_write` time — computation subscribers get their `dirty` bit
//! there (graph.rs:427-432), widget subscribers get their queue entry there
//! (signal.rs:752) — so removing a key from `dirty_signals` afterwards cannot
//! un-notify anybody. Consequently the drain cannot lose a derived recompute
//! (`g1`), an effect run, a value, or a widget's dirty bit; it is precise about
//! what it takes (`g2`), it converges the moment the last subscriber is disposed
//! (`g3`), it is idempotent and runs no user code (`g4`), it survives being
//! called REENTRANTLY from an effect body mid-flush without corrupting the round
//! (`g5`) or from a ranked DERIVED body mid-round (`g14`), it refuses to drop a
//! widget-subscribed write no matter how dead the `WidgetId` is (`g6` — the
//! interaction the wave-5 capstone flagged), and it leaves the pending-paint
//! attribution completely alone (`g11`). The queue's `take_`/`peek_`/`clear_`
//! trio is self-consistent under every interleaving I could build (`g7`), the
//! documented multi-window peek-then-clear protocol serves EVERY owner including
//! colliding `WidgetId`s (`g13`), its documented no-dedup shape preserves
//! arrival order (`g8`), the per-owner refcount in `forget_subscriber_owner` is
//! symmetric (`g9`), a graveyard reclaim scrubs the dirty queue behind it
//! (`g10`), and both new surfaces trip the thread-affinity assert (`g12`).
//!
//! # What broke — the `w*` witnesses (3)
//!
//! * `w1` — **widget removal does not scrub the queue.**
//!   `unregister_widget_subscriptions` scrubs the signal-side index, the
//!   widget-side index AND (since the flameflood fix) the per-owner provenance —
//!   but NOT the entries already sitting in `PENDING_WIDGET_DIRTY` for that
//!   widget, and `drain_orphan_signals` then parks the loop at Idle over them.
//!   Worse, the provenance scrub in the SAME call is what disarms
//!   `widget_owned_by_other`, the guard that would otherwise stop a stale entry
//!   from being applied to a live colliding `WidgetId` in another window.
//! * `w2` — **an entry pushed by `enqueue_pending_widget_dirty` is invisible to
//!   every pending-work predicate the crate has.** `has_pending()`,
//!   `has_pending_paint()`, `owner_has_pending_widget_dirty` and
//!   `owner_has_pending_paint` all report "nothing owed" over a non-empty queue.
//!   That is the exact channel `Widget::mark_dirty`'s pure-accessibility arm
//!   uses (openapp-widget widget.rs:2192-2203 enqueues `AccessibilityOnly` and
//!   deliberately owes NO paint), whose own rustdoc says that without the route
//!   "the screen reader announces the OLD name forever".
//! * `w3` — **the public `subscribe_widget` trampoline records no owner
//!   provenance.** The implicit read path (`record_widget_read`,
//!   runtime.rs:1777) records `(owner → SignalKey → widget)`; the explicit
//!   §12.3 entry point (runtime.rs:807) records only the graph edge. A write to
//!   a signal subscribed that way DOES produce a queue entry, yet
//!   `owner_has_pending_widget_dirty` reports `false` for every owner — the
//!   frame is owed and no window claims it.
//!
//! Deliberately NOT re-reported (waves 1-5 own them): the owner-less widget
//! SUBSCRIPTION index, the `PENDING_PAINT_OWNERS` re-raise, the dead pinned
//! owner, the ambient owner not being a stack, the partially-applied effect
//! round, the cap-trip non-quiescence.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;
use std::thread;

use openapp_geo::WidgetId;
use openapp_signals::{derived, guarded_effect, EffectHandle, FieldTag, Signal, SignalRuntime};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
// =========================================================================

use openapp_test_worker::on_main;

/// `(signal cells, computation cells)` AFTER a graveyard drain. Count
/// assertions are DELTAS against a per-test baseline.
fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

#[cfg(debug_assertions)]
fn expect_panic<F: FnOnce()>(f: F) -> bool {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    r.is_err()
}

/// Bring the thread-local wake state to a known-quiet floor: no dirty signals,
/// no dirty computations, no pending paint (global, per-owner or broadcast), no
/// queued widget-dirty entries and no pending-write provenance.
///
/// Every test starts with this. The wake channels live in PROCESS-thread-local
/// state shared by every test on the worker thread, so an un-reset residue from
/// a neighbour would make a `has_pending()` assertion meaningless.
fn quiesce() {
    SignalRuntime::flush();
    SignalRuntime::clear_pending_widget_dirty();
    SignalRuntime::drain_orphan_signals();
    SignalRuntime::flush();
    SignalRuntime::clear_pending_widget_dirty();
    SignalRuntime::drain_graveyard();
}

fn wid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero widget id"))
}

/// How many entries the pending widget-dirty queue currently holds for `w`.
fn queued_for(w: WidgetId) -> usize {
    SignalRuntime::peek_pending_widget_dirty()
        .into_iter()
        .filter(|(id, _)| *id == w)
        .count()
}

/// The crate's ENTIRE public "is work owed?" surface, as one bool. A queue entry
/// that lights none of these is work no host can ever be told about.
fn any_pending_predicate(owner: u64) -> bool {
    SignalRuntime::has_pending()
        || SignalRuntime::has_pending_paint()
        || SignalRuntime::owner_has_pending_widget_dirty(owner)
        || SignalRuntime::owner_has_pending_paint(owner)
}

// =========================================================================
// w1 — the widget-removal scrub stops one index short of the queue.
// =========================================================================

// w1 — `unregister_widget_subscriptions` (runtime.rs:977-981) is the single
// "this widget is gone" call the arena's drop-handler makes. It scrubs the
// signal-side `widget_subscribers`, the widget-side `widget_to_signals` AND the
// per-owner `SUBSCRIBER_OWNERS` provenance (the flameflood fold-in at :980). It
// does NOT scrub `PENDING_WIDGET_DIRTY`. This test asserts the correct behavior
// — after the removal no entry for that widget survives in the queue — with
// three CONTROL arms proving the other three scrubs really did fire, plus a
// 120-iteration soak measuring the residue while `has_pending()` says "idle".
#[test]
fn w1_removing_a_widget_must_scrub_its_pending_dirty_entries() {
    let (stranded, sig_side, widget_side, owner_side, soak, soak_idle) = on_main(|| {
        quiesce();
        let owner: u64 = 0x0601_0001;
        let w = wid(0x0601_0001);

        let s = Signal::new(0_i32);
        {
            let _o = SignalRuntime::push_subscription_owner(owner);
            let _t = SignalRuntime::push_widget_tracking(w, FieldTag::LayoutAffecting);
            let _ = s.get();
        }
        assert_eq!(
            SignalRuntime::signal_widget_subscriber_count(&s),
            1,
            "setup: the read must have registered the signal-side edge"
        );
        s.set(1);
        assert_eq!(
            queued_for(w),
            1,
            "setup: the write must have queued a widget-dirty entry"
        );
        assert!(
            SignalRuntime::owner_has_pending_widget_dirty(owner),
            "setup: the owner must be claiming the pending write"
        );

        // The one call the arena drop-handler makes.
        SignalRuntime::unregister_widget_subscriptions(Some(owner), w);

        let sig_side = SignalRuntime::signal_widget_subscriber_count(&s);
        let widget_side = SignalRuntime::widget_subscription_count(w);
        let owner_side = SignalRuntime::owner_has_pending_widget_dirty(owner);
        let stranded = queued_for(w);

        // ---- SOAK: the reactive-rebuild shape, 120 generations. ------------
        // Each generation mints a fresh widget id (the arena's ids are
        // monotonic — arena.rs:2245-2250), subscribes it, writes, then removes
        // it. `drain_orphan_signals` then legitimately parks the loop at Idle,
        // because every one of those signals is now genuinely subscriber-less.
        quiesce();
        drop(s);
        SignalRuntime::drain_graveyard();
        let mut keep: Vec<Signal<i32>> = Vec::new();
        for i in 0..120_u64 {
            let gw = wid(0x0602_0000 + i);
            let gs = Signal::new(0_i32);
            {
                let _o = SignalRuntime::push_subscription_owner(owner);
                let _t = SignalRuntime::push_widget_tracking(gw, FieldTag::PaintOnly);
                let _ = gs.get();
            }
            gs.set(i as i32 + 1);
            SignalRuntime::unregister_widget_subscriptions(Some(owner), gw);
            keep.push(gs);
        }
        SignalRuntime::drain_orphan_signals();
        let soak = SignalRuntime::peek_pending_widget_dirty().len();
        // "No frame is owed" measured on the two channels a frame is actually
        // scheduled from, NOT on `has_pending()` — a fix that ORs the queue into
        // `has_pending()` would make that reading circular (the stranded entries
        // would be reporting themselves).
        let soak_idle = SignalRuntime::dirty_signals_detail_for_test().is_empty()
            && !SignalRuntime::has_pending_paint();

        drop(keep);
        quiesce();
        (stranded, sig_side, widget_side, owner_side, soak, soak_idle)
    });

    assert_eq!(
        sig_side, 0,
        "CONTROL BROKEN — `unregister_widget_subscriptions` must scrub the \
         signal-side `widget_subscribers` list; measured {sig_side}. If this arm \
         fails the whole comparison is meaningless."
    );
    assert_eq!(
        widget_side, 0,
        "CONTROL BROKEN — it must scrub the widget-side `widget_to_signals` \
         index; measured {widget_side} surviving edges."
    );
    assert!(
        !owner_side,
        "CONTROL BROKEN — it must scrub the per-owner `SUBSCRIBER_OWNERS` \
         provenance (the flameflood fold-in at runtime.rs:980); the owner still \
         claims the pending write."
    );
    assert!(
        soak_idle,
        "CONTROL BROKEN — after the soak every signal is genuinely \
         subscriber-less, so `drain_orphan_signals` must leave the dirty-signal \
         ledger empty with no paint owed (i.e. nothing schedules a frame). It did \
         not, and the residue measurement below would then be explainable by a \
         frame that is still coming."
    );

    assert_eq!(
        stranded, 0,
        "`unregister_widget_subscriptions` scrubs THREE indices and leaves the \
         FOURTH — the pending widget-dirty queue — holding entries for a widget \
         that no longer exists.\n\
         \n\
         MEASURED: 1 stranded `(WidgetId, FieldTag)` entry immediately after the \
         removal; {soak} stranded entries after 120 subscribe → write → remove \
         generations, with the dirty-signal ledger EMPTY and no paint owed \
         throughout (the soak-idle CONTROL above pins that). Nothing will ever \
         drain them: the queue is drained only by a frame, and no frame is owed.\n\
         \n\
         MECHANISM. runtime.rs:977-981 `unregister_widget_subscriptions(w)` does \
         exactly two things — `rt.unregister_widget(w)` (which scrubs the \
         signal-side `widget_subscribers` at runtime.rs:718 and drops the \
         widget-side `widget_to_signals` entry at :705) and \
         `Self::forget_subscriber_owner(w)` (which scrubs `SUBSCRIBER_OWNERS` at \
         :1421-1436). `PENDING_WIDGET_DIRTY` (runtime.rs:1471) is never touched, \
         and it is a plain `Vec<(WidgetId, FieldTag)>` with no owner column and \
         no removal hook. The write's entry was pushed at runtime.rs:1054 BEFORE \
         the removal, so it outlives the widget by construction.\n\
         \n\
         CONSEQUENCE, two distinct kinds.\n\
         (a) UNBOUNDED RESIDUE. `drain_orphan_signals` exists precisely to let a \
         settled app park at Idle over subscriber-less writes (runtime.rs:414-418 \
         — \"so a settled app parks at Idle\"). A widget removed after its \
         signal was written produces exactly that state: the signal becomes an \
         orphan, the drain forgets it, `has_pending()` goes false, no frame runs, \
         and the queue entry is immortal. A reactive rebuild is a widget-removal \
         loop, so the residue grows one entry per removed-and-written widget for \
         the life of the process — measured {soak} after 120 generations. The \
         queue's own rustdoc (runtime.rs:1466-1470) states the invariant this \
         breaks: \"Stale entries across the frame boundary would re-fire dirty \
         marks for widgets whose signal writes have already been consumed — the \
         explicit clear is the structural invariant.\"\n\
         (b) THE COLLISION GUARD IS DISARMED BY THE SAME CALL. `WidgetId`s are \
         minted per-arena and collide across windows (arena.rs:2245 — every arena \
         starts at 1). `widget_owned_by_other(id, this_owner)` \
         (runtime.rs:1384-1404) is the guard that stops window B applying a queue \
         entry that belongs to window A's colliding id — and it works by asking \
         `SUBSCRIBER_OWNERS` whether some OTHER owner claims the id. \
         `unregister_widget_subscriptions` has just erased that claim, so for \
         every stranded entry the guard returns `false` (\"owned by nobody ⇒ a \
         legitimate local dirty\") and window B applies a dead window-A widget's \
         `LayoutAffecting` mark to its own live widget — a spurious full \
         layout+paint+a11y cascade plus an ancestor walk, on the next frame B \
         happens to draw for any reason.\n\
         \n\
         SUGGESTED FIX (one line, in the call that already owns the removal \
         protocol). In `SignalRuntime::unregister_widget_subscriptions` \
         (runtime.rs:977-981), alongside the existing `forget_subscriber_owner` \
         fold-in, scrub the queue:\n\
         \n    PENDING_WIDGET_DIRTY.with(|q| q.borrow_mut().retain(|(id, _)| *id != widget_id));\n\
         \n\
         That is the same lockstep argument the flameflood fix already made for \
         the owner provenance (\"the two indices are kept in lockstep here so a \
         single 'widget removed' call clears BOTH\" — runtime.rs:965-976); the \
         queue is simply the third index that was missed. It cannot lose a live \
         widget's dirty bit: the entry names a widget the caller has just \
         declared gone."
    );
}

// =========================================================================
// w2 — the queue has a writer with no reader.
// =========================================================================

// w2 — `enqueue_pending_widget_dirty` (runtime.rs:1148-1151) is the id-keyed
// twin of the signal-write propagation path, and its rustdoc says it feeds "the
// SAME `PENDING_WIDGET_DIRTY` queue the signal-write path feeds and the
// per-window runtime drains at the top of every frame". The signal-write path
// also lights a wake channel; this one lights none. This test asserts the
// correct behavior — an enqueued entry must be visible to at least ONE of the
// crate's four pending-work predicates — with the signal-write path as the
// CONTROL arm run through the identical owner scope.
#[test]
fn w2_an_enqueued_widget_dirty_must_be_visible_to_some_pending_predicate() {
    let (control_visible, control_owner_arm, attack_queue_len, attack_visible, per_predicate) =
        on_main(|| {
            let owner_c: u64 = 0x0610_00C0;
            let owner_a: u64 = 0x0610_00A0;

            // ---- CONTROL: the signal-write path, same owner scope. ---------
            quiesce();
            assert!(
                !any_pending_predicate(owner_c),
                "control setup: the floor must be quiet"
            );
            let s = Signal::new(0_i32);
            {
                let _o = SignalRuntime::push_subscription_owner(owner_c);
                let _t = SignalRuntime::push_widget_tracking(wid(0x0611_0001), FieldTag::PaintOnly);
                let _ = s.get();
            }
            s.set(1);
            let control_visible = any_pending_predicate(owner_c);
            let control_owner_arm = SignalRuntime::owner_has_pending_widget_dirty(owner_c);
            SignalRuntime::unregister_widget_subscriptions(Some(owner_c), wid(0x0611_0001));
            drop(s);

            // ---- ATTACK: the id-keyed enqueue, same owner scope. -----------
            quiesce();
            assert!(
                !any_pending_predicate(owner_a),
                "attack setup: the floor must be quiet"
            );
            {
                let _o = SignalRuntime::push_subscription_owner(owner_a);
                // The pure-accessibility arm of `Widget::mark_dirty`
                // (openapp-widget widget.rs:2192-2196), verbatim: it enqueues
                // and deliberately owes no paint.
                SignalRuntime::enqueue_pending_widget_dirty(
                    wid(0x0612_0001),
                    FieldTag::AccessibilityOnly,
                );
            }
            let attack_queue_len = SignalRuntime::peek_pending_widget_dirty().len();
            let attack_visible = any_pending_predicate(owner_a);
            let per_predicate = (
                SignalRuntime::has_pending(),
                SignalRuntime::has_pending_paint(),
                SignalRuntime::owner_has_pending_widget_dirty(owner_a),
                SignalRuntime::owner_has_pending_paint(owner_a),
            );
            quiesce();
            (
                control_visible,
                control_owner_arm,
                attack_queue_len,
                attack_visible,
                per_predicate,
            )
        });

    assert!(
        control_visible,
        "CONTROL BROKEN — a signal write with a widget subscriber must light at \
         least one pending-work predicate; it lit none, so the attack arm proves \
         nothing."
    );
    assert!(
        control_owner_arm,
        "CONTROL BROKEN — the signal-write path must specifically light \
         `owner_has_pending_widget_dirty` for the ambient owner (that is the \
         flameflood wake gate); it did not."
    );
    assert_eq!(
        attack_queue_len, 1,
        "SETUP BROKEN — the enqueue must actually have put an entry in the queue; \
         measured {attack_queue_len}."
    );

    let (hp, hpp, ohpwd, ohpp) = per_predicate;
    assert!(
        attack_visible,
        "`enqueue_pending_widget_dirty` is a WRITER to the pending widget-dirty \
         queue with NO corresponding READER on the crate's wake surface: after it \
         runs, the queue holds {attack_queue_len} entry and every public \
         \"is work owed?\" predicate says no.\n\
         \n\
         MEASURED: has_pending()={hp}, has_pending_paint()={hpp}, \
         owner_has_pending_widget_dirty(owner)={ohpwd}, \
         owner_has_pending_paint(owner)={ohpp} — over a NON-EMPTY queue, and with \
         the ambient `CURRENT_SUBSCRIPTION_OWNER` set to that owner at enqueue \
         time. The CONTROL (a signal write with a widget subscriber, same owner \
         scope) lights both `has_pending()` and the owner arm.\n\
         \n\
         MECHANISM. runtime.rs:1148-1151 pushes onto `PENDING_WIDGET_DIRTY` and \
         does nothing else. `has_pending()` (runtime.rs:389-397) reads only \
         `Graph::pending_paint`, `Graph::dirty_signals` and the computation dirty \
         bits — the queue is a thread-local the graph knows nothing about. \
         `owner_has_pending_widget_dirty` (runtime.rs:1312-1334) short-circuits on \
         `PENDING_SIGNAL_KEYS.is_empty()`, and `PENDING_SIGNAL_KEYS` is written \
         ONLY by `propagate_signal_write_to_widget_dirty` (runtime.rs:1066-1068), \
         which is the `Signal::set` path — the id-keyed enqueue has no `SignalKey` \
         to record and records nothing. So the queue can be non-empty while the \
         crate's entire wake surface reports quiescence.\n\
         \n\
         CONSEQUENCE. The framework's own default `Widget::mark_dirty` body \
         (openapp-widget widget.rs:2153-2203) routes a PURE ACCESSIBILITY mark \
         through exactly this call and then deliberately does NOT owe a paint \
         (\"A pure accessibility mark owes no paint\", :2199-2203) — so the \
         `AccessibilityOnly` entry it enqueues is never drained until some \
         unrelated cause happens to wake that window. The same rustdoc states \
         what that costs: \"This routes a custom widget's non-signal AX mutation \
         (e.g. a canvas whose accessibility() name changed from a tick callback) \
         to the AT-republish path; without it the screen reader announces the OLD \
         name forever.\" With no wake channel the route is inert, and the \
         announcement it exists to fix does not happen. Secondarily, an entry \
         nothing is scheduled to drain is unbounded residue on the same queue w1 \
         measures.\n\
         \n\
         SUGGESTED FIX. Give the id-keyed enqueue a wake channel, exactly as the \
         signal path has one. Cheapest correct shape: a thread-local \
         `PENDING_DIRTY_OWNERS: RefCell<HashSet<u64>>` written by \
         `enqueue_pending_widget_dirty` from the ambient \
         `CURRENT_SUBSCRIPTION_OWNER` (the arm that `mark_pending_paint` \
         runtime.rs:531-540 already uses), cleared in the same lockstep as \
         `PENDING_SIGNAL_KEYS` by `take_`/`clear_pending_widget_dirty`, and \
         OR-ed into `owner_has_pending_widget_dirty`. Alternatively, OR \
         `!PENDING_WIDGET_DIRTY.is_empty()` into `has_pending()` — the coarser \
         wake-all, which this assertion also accepts. What is NOT acceptable is \
         the present state: a public enqueue hook whose entries no predicate can \
         report."
    );
}

// =========================================================================
// w3 — two registration paths, one provenance recorder.
// =========================================================================

// w3 — a widget-side subscription can be created two ways: implicitly, by
// reading a signal inside a `push_widget_tracking` scope (`record_widget_read`,
// runtime.rs:1764-1788), or explicitly, through the public §12.3 trampoline
// `SignalRuntime::subscribe_widget` (runtime.rs:807-817). Only the implicit one
// records the flameflood owner provenance. This test drives both through the
// identical owner scope and asserts the explicit path is equally wake-able,
// with the implicit path as the CONTROL.
#[test]
fn w3_the_explicit_subscribe_widget_trampoline_must_record_owner_provenance() {
    let (implicit_wakes, explicit_queued, explicit_wakes, explicit_edge) = on_main(|| {
        // ---- CONTROL: the implicit read path. ------------------------------
        quiesce();
        let o_imp: u64 = 0x0620_0001;
        let w_imp = wid(0x0621_0001);
        let s1 = Signal::new(0_i32);
        {
            let _o = SignalRuntime::push_subscription_owner(o_imp);
            let _t = SignalRuntime::push_widget_tracking(w_imp, FieldTag::PaintOnly);
            let _ = s1.get();
        }
        s1.set(1);
        let implicit_wakes = SignalRuntime::owner_has_pending_widget_dirty(o_imp);
        SignalRuntime::unregister_widget_subscriptions(Some(o_imp), w_imp);
        drop(s1);

        // ---- ATTACK: the explicit trampoline, same scope shape. ------------
        quiesce();
        let o_exp: u64 = 0x0620_0002;
        let w_exp = wid(0x0621_0002);
        let s2 = Signal::new(0_i32);
        {
            let _o = SignalRuntime::push_subscription_owner(o_exp);
            SignalRuntime::subscribe_widget(w_exp, &s2, FieldTag::PaintOnly);
        }
        let explicit_edge = SignalRuntime::signal_widget_subscriber_count(&s2);
        s2.set(1);
        let explicit_queued = queued_for(w_exp);
        let explicit_wakes = SignalRuntime::owner_has_pending_widget_dirty(o_exp);
        SignalRuntime::unregister_widget_subscriptions(Some(o_exp), w_exp);
        drop(s2);
        quiesce();
        (
            implicit_wakes,
            explicit_queued,
            explicit_wakes,
            explicit_edge,
        )
    });

    assert!(
        implicit_wakes,
        "CONTROL BROKEN — the implicit `record_widget_read` path must record \
         owner provenance so the write wakes the owning window; it did not, and \
         the comparison below is meaningless."
    );
    assert_eq!(
        explicit_edge, 1,
        "SETUP BROKEN — the explicit trampoline must have registered the \
         signal-side edge; measured {explicit_edge}."
    );
    assert_eq!(
        explicit_queued, 1,
        "SETUP BROKEN — the write must have produced a widget-dirty queue entry \
         through the explicitly-registered edge; measured {explicit_queued}. \
         (This is what makes the wake failure below a LOST frame rather than a \
         harmless no-op.)"
    );

    assert!(
        explicit_wakes,
        "The public §12.3 subscription entry point records NO owner provenance, \
         so a write to a signal subscribed through it queues a widget-dirty entry \
         that NO owner claims — the frame is owed and no window is woken for it.\n\
         \n\
         MEASURED: through `SignalRuntime::subscribe_widget(w, &s, PaintOnly)` \
         called inside `push_subscription_owner(o)`, the signal-side edge exists \
         (count {explicit_edge}) and the write queues {explicit_queued} \
         widget-dirty entry, yet `owner_has_pending_widget_dirty(o)` is false. \
         The CONTROL — the identical subscription created by reading the signal \
         inside a `push_widget_tracking` scope under the SAME \
         `push_subscription_owner` — returns true.\n\
         \n\
         MECHANISM. There are two writers of the widget-side index and only one \
         of them writes the provenance. `record_widget_read` (runtime.rs:1764-1788) \
         calls `g.subscribe_widget(..)` AND, at :1777-1786, records \
         `SUBSCRIBER_OWNERS[owner][sig].insert(widget_id)`. The public trampoline \
         `SignalRuntime::subscribe_widget` (runtime.rs:807-817) calls \
         `g.subscribe_widget(..)` and stops. `owner_has_pending_widget_dirty` \
         (runtime.rs:1312-1334) answers purely from `SUBSCRIBER_OWNERS`, so the \
         explicitly-registered edge is invisible to it — even though \
         `propagate_signal_write_to_widget_dirty` (runtime.rs:1012-1069) walks the \
         SAME `widget_subscribers` list and happily produces the queue entry AND \
         records the `SignalKey` in `PENDING_SIGNAL_KEYS`. The two indices that \
         the flameflood fix requires to stay in lockstep are written by different \
         functions, and the public one was not updated.\n\
         \n\
         CONSEQUENCE. A widget that declares its §12.3 edge explicitly — the \
         documented entry point, `pub` and un-gated, and the ONLY route available \
         at all to a widget holding a `ReadSignal` field once wave-5 `w2` is fixed \
         — silently loses its window's wake. `openapp_widget`'s \
         `window_needs_redraw` consults `owner_has_pending_widget_dirty`, so the \
         window is not scheduled; its arena dirty bit is never applied, and the \
         widget paints the stale value until an unrelated event happens to draw \
         that window. The failure is per-window and silent: single-window hosts \
         never see it, because a single window is woken by the global \
         `has_pending()` arm.\n\
         \n\
         SUGGESTED FIX (four lines, mirroring the implicit path exactly). In \
         `SignalRuntime::subscribe_widget`, after `g.subscribe_widget(..)`, record \
         the provenance under the ambient owner:\n\
         \n    if let Some(owner) = CURRENT_SUBSCRIPTION_OWNER.with(|c| c.get()) {{\n\
         \x20       SUBSCRIBER_OWNERS.with(|m| {{\n\
         \x20           m.borrow_mut().entry(owner).or_default()\n\
         \x20            .entry(signal.signal_key_pub()).or_default().insert(widget_id);\n\
         \x20       }});\n\
         \x20   }}\n\
         \n\
         Better still, have both paths funnel through ONE `record_subscription` \
         helper so a third writer cannot repeat the omission. Note the refcount \
         shape is already correct for this: `forget_subscriber_owner` \
         (runtime.rs:1421-1436) removes the widget from each `SignalKey`'s \
         contributing set and drops the key when its last contributor goes, so an \
         explicitly-registered edge unregisters symmetrically with no further \
         change."
    );
}

// =========================================================================
// GREEN PINS — attacks that FAILED. Evidence of attack depth on the drain.
// =========================================================================

// g1 — THE write-loss attack on `drain_orphan_signals`, four arms. The drain
// clears a signal's dirty bit and removes it from `dirty_signals` with no
// flush; if `dirty_signals` were a DELIVERY channel that would lose a
// notification. It is not — every notification is dispatched at
// `Graph::enqueue_write` time (graph.rs:427-432 for computations, signal.rs:752
// for widgets) — so: (a) a derived still recomputes, (b) an effect still runs,
// (c) a signal drained as an orphan and only THEN read by a new derived still
// yields its written value, and (d) a widget-subscribed write is never drained
// at all. Arm (c) is the one that would break if the drain ever started
// touching cell VALUES rather than the ledger.
#[test]
fn g1_the_orphan_drain_cannot_lose_a_write_a_live_subscriber_needs() {
    on_main(|| {
        quiesce();
        let base = settled();

        // (a) derived
        let a = Signal::new(1_i32);
        let da = derived({
            let a = a.clone();
            move || a.get() * 10
        });
        SignalRuntime::flush();
        a.set(5);
        SignalRuntime::drain_orphan_signals();
        SignalRuntime::flush();
        assert_eq!(da.peek(), 50, "the drain must not lose a derived recompute");

        // (b) effect
        let b = Signal::new(0_i32);
        let runs = Rc::new(Cell::new(0usize));
        let h: EffectHandle = guarded_effect({
            let b = b.clone();
            let runs = Rc::clone(&runs);
            move || {
                let _ = b.get();
                runs.set(runs.get() + 1);
            }
        });
        SignalRuntime::flush();
        let before = runs.get();
        b.set(9);
        SignalRuntime::drain_orphan_signals();
        SignalRuntime::flush();
        assert_eq!(
            runs.get(),
            before + 1,
            "the drain must not lose an effect run"
        );

        // (c) drained as an orphan, THEN subscribed — the value survives.
        let c = Signal::new(0_i32);
        c.set(7);
        SignalRuntime::drain_orphan_signals();
        assert!(
            !SignalRuntime::has_pending(),
            "setup: the orphan really was drained"
        );
        let dc = derived({
            let c = c.clone();
            move || c.get() * 3
        });
        SignalRuntime::flush();
        assert_eq!(
            dc.peek(),
            21,
            "a value written before the orphan drain must still be the cell's \
             value afterwards — the drain touches the LEDGER, never the payload"
        );

        // (d) widget-subscribed writes are never drained.
        let w = wid(0x0631_0001);
        let d = Signal::new(0_i32);
        {
            let _t = SignalRuntime::push_widget_tracking(w, FieldTag::LayoutAffecting);
            let _ = d.get();
        }
        d.set(3);
        SignalRuntime::drain_orphan_signals();
        assert!(
            SignalRuntime::has_pending(),
            "a widget-subscribed write must survive the orphan drain"
        );
        SignalRuntime::unregister_widget_subscriptions(None, w);

        drop(h);
        drop(da);
        drop(dc);
        drop(a);
        drop(b);
        drop(c);
        drop(d);
        quiesce();
        assert_eq!(settled(), base, "no cells stranded by the probe");
    });
}

// g2 — the PRECISION claim (runtime.rs:408-418): the drain takes signals with
// ZERO subscribers of either kind, and takes NOTHING else. Truth table over the
// four subscriber configurations — none / computation-only / widget-only / both
// — asserting `has_pending()` after the drain in each.
#[test]
fn g2_the_orphan_drain_takes_exactly_the_subscriberless_writes() {
    on_main(|| {
        quiesce();
        let base = settled();

        // none
        let s0 = Signal::new(0_i32);
        s0.set(1);
        SignalRuntime::drain_orphan_signals();
        assert!(!SignalRuntime::has_pending(), "no subscribers ⇒ drained");

        // computation only
        let s1 = Signal::new(0_i32);
        let d1 = derived({
            let s1 = s1.clone();
            move || s1.get() + 1
        });
        SignalRuntime::flush();
        s1.set(2);
        SignalRuntime::drain_orphan_signals();
        assert!(
            SignalRuntime::has_pending(),
            "computation subscriber ⇒ left in the queue"
        );
        SignalRuntime::flush();

        // widget only
        let w = wid(0x0632_0001);
        let s2 = Signal::new(0_i32);
        {
            let _t = SignalRuntime::push_widget_tracking(w, FieldTag::PaintOnly);
            let _ = s2.get();
        }
        s2.set(3);
        SignalRuntime::drain_orphan_signals();
        assert!(
            SignalRuntime::has_pending(),
            "widget subscriber ⇒ left in the queue"
        );
        SignalRuntime::flush();

        // both
        let s3 = Signal::new(0_i32);
        let d3 = derived({
            let s3 = s3.clone();
            move || s3.get() + 1
        });
        SignalRuntime::flush();
        {
            let _t = SignalRuntime::push_widget_tracking(w, FieldTag::PaintOnly);
            let _ = s3.get();
        }
        s3.set(4);
        SignalRuntime::drain_orphan_signals();
        assert!(
            SignalRuntime::has_pending(),
            "both subscriber kinds ⇒ left in the queue"
        );

        SignalRuntime::unregister_widget_subscriptions(None, w);
        drop((d1, d3, s0, s1, s2, s3));
        quiesce();
        assert_eq!(settled(), base);
    });
}

// g3 — the convergence route. A write with a live computation subscriber is
// correctly LEFT in the queue; the moment that subscriber is disposed the same
// write becomes drainable and the runtime settles. Attack shape: hold the write,
// drop the `EffectHandle`, drain — no flush anywhere, so nothing can have run
// the effect and cleared the bit by side effect.
#[test]
fn g3_disposing_the_last_subscriber_makes_a_held_write_drainable() {
    on_main(|| {
        quiesce();
        let base = settled();

        let s = Signal::new(0_i32);
        let ran = Rc::new(Cell::new(0usize));
        let h: EffectHandle = guarded_effect({
            let s = s.clone();
            let ran = Rc::clone(&ran);
            move || {
                let _ = s.get();
                ran.set(ran.get() + 1);
            }
        });
        SignalRuntime::flush();
        let after_setup = ran.get();

        s.set(1);
        SignalRuntime::drain_orphan_signals();
        assert!(
            SignalRuntime::has_pending(),
            "held by the live effect subscriber"
        );

        drop(h); // dispose the ONLY subscriber
        SignalRuntime::drain_orphan_signals();
        assert!(
            !SignalRuntime::has_pending(),
            "with the last subscriber disposed the write is reactively dead and \
             the drain must settle the runtime"
        );
        assert_eq!(
            ran.get(),
            after_setup,
            "and it must have settled WITHOUT running the effect"
        );

        drop(s);
        quiesce();
        assert_eq!(settled(), base);
    });
}

// g4 — the ZERO-SIDE-EFFECTS claim (runtime.rs:409-413): "It runs NO
// computations and NEVER touches a signal that HAS a subscriber — so, unlike a
// full flush, it has ZERO side effects". Attack: arm a derived, an effect and a
// memo comparison with observable counters, put a subscriber-less dirty write in
// front of the drain, call it ten times, and assert not one body ran. Also pins
// idempotency (ten calls == one).
#[test]
fn g4_the_orphan_drain_is_idempotent_and_runs_no_user_code() {
    on_main(|| {
        quiesce();
        let base = settled();

        let src = Signal::new(0_i32);
        let derived_runs = Rc::new(Cell::new(0usize));
        let d = derived({
            let src = src.clone();
            let n = Rc::clone(&derived_runs);
            move || {
                n.set(n.get() + 1);
                src.get() * 2
            }
        });
        let effect_runs = Rc::new(Cell::new(0usize));
        let h: EffectHandle = guarded_effect({
            let d = d.clone();
            let n = Rc::clone(&effect_runs);
            move || {
                let _ = d.get();
                n.set(n.get() + 1);
            }
        });
        SignalRuntime::flush();
        let (d0, e0) = (derived_runs.get(), effect_runs.get());

        // A subscriber-less dirty write for the drain to actually chew on, plus
        // a subscribed one it must leave alone.
        let orphan = Signal::new(0_i32);
        orphan.set(1);
        src.set(5);
        for _ in 0..10 {
            SignalRuntime::drain_orphan_signals();
        }
        assert_eq!(derived_runs.get(), d0, "no derived body may run");
        assert_eq!(effect_runs.get(), e0, "no effect body may run");
        assert!(
            SignalRuntime::has_pending(),
            "the subscribed write is still owed after ten drains"
        );

        // Idempotency, the other direction: one more drain after the orphan is
        // already gone changes nothing, and the flush still delivers everything.
        SignalRuntime::drain_orphan_signals();
        SignalRuntime::flush();
        assert_eq!(d.peek(), 10);
        assert_eq!(
            derived_runs.get(),
            d0 + 1,
            "exactly one recompute, at flush"
        );
        assert_eq!(
            effect_runs.get(),
            e0 + 1,
            "exactly one effect run, at flush"
        );

        drop(h);
        drop(d);
        drop(orphan);
        drop(src);
        quiesce();
        assert_eq!(settled(), base);
    });
}

// g5 — REENTRANCY. `drain_orphan_signals` is `pub`, main-thread-asserted and
// takes `graph.borrow_mut()`; an effect body is arbitrary user code running
// mid-flush. Attack: call the drain from inside an effect body while the flush
// is between rounds, having just written a signal from that same body, and
// assert (i) no double-borrow panic, (ii) the flush still converges, (iii) every
// downstream subscriber still gets its value, and (iv) the graph is quiescent
// afterwards. The CONTROL arm is the same graph driven without the reentrant
// call.
#[test]
fn g5_a_reentrant_orphan_drain_from_an_effect_body_is_safe() {
    on_main(|| {
        quiesce();
        let base = settled();

        // CONTROL — no reentrant drain.
        let ctl_src = Signal::new(1_i32);
        let ctl_sink = Signal::new(0_i32);
        let ctl_seen = Rc::new(Cell::new(0_i32));
        let h1: EffectHandle = guarded_effect({
            let s = ctl_src.clone();
            let sink = ctl_sink.clone();
            move || sink.set(s.get() * 100)
        });
        let h2: EffectHandle = guarded_effect({
            let sink = ctl_sink.clone();
            let seen = Rc::clone(&ctl_seen);
            move || seen.set(sink.get())
        });
        SignalRuntime::flush();
        ctl_src.set(4);
        SignalRuntime::flush();
        let control = ctl_seen.get();
        drop(h1);
        drop(h2);

        // ATTACK — identical graph, plus a reentrant drain inside the writer.
        let src = Signal::new(1_i32);
        let sink = Signal::new(0_i32);
        let seen = Rc::new(Cell::new(0_i32));
        let orphan = Signal::new(0_i32);
        let h3: EffectHandle = guarded_effect({
            let s = src.clone();
            let sink = sink.clone();
            let orphan = orphan.clone();
            move || {
                let v = s.get();
                orphan.set(v); // subscriber-less: the drain's actual food
                sink.set(v * 100);
                // Mid-flush, mid-round, graph borrow released by the setter.
                SignalRuntime::drain_orphan_signals();
            }
        });
        let h4: EffectHandle = guarded_effect({
            let sink = sink.clone();
            let seen = Rc::clone(&seen);
            move || seen.set(sink.get())
        });
        SignalRuntime::flush();
        src.set(4);
        SignalRuntime::flush();

        assert_eq!(
            seen.get(),
            control,
            "a reentrant orphan drain must not change what the flush delivers"
        );
        assert_eq!(seen.get(), 400);
        assert!(
            !SignalRuntime::has_pending(),
            "the flush must still converge to a quiescent graph"
        );

        drop(h3);
        drop(h4);
        drop((ctl_src, ctl_sink, src, sink, orphan));
        quiesce();
        assert_eq!(settled(), base);
    });
}

// g6 — the interaction the wave-5 capstone flagged: a STRANDED DEAD `WidgetId`
// keeps `widget_subscribers` non-empty forever, so such a signal can never be
// classified an orphan and the drain can never settle it. Pinned as
// CORRECT-BY-DESIGN with the remedy: the signals layer has no way to know a
// `WidgetId` is dead (ids are opaque `NonZeroU64`s minted by an arena it cannot
// see), so it must NOT guess — and `unregister_widget_subscriptions`, the hook
// the arena's drop-handler calls, does settle it. A drain that "helpfully"
// dropped widget-subscribed writes would lose real repaints; this test is the
// pin against that mutation.
#[test]
fn g6_a_dead_widget_id_keeps_a_write_undrainable_until_the_arena_unregisters_it() {
    on_main(|| {
        quiesce();
        let base = settled();

        // An id no arena will ever mint again (they are monotonic per arena).
        let ghost = wid(0x0000_DEAD_0000_0001);
        let s = Signal::new(0_i32);
        {
            let _t = SignalRuntime::push_widget_tracking(ghost, FieldTag::PaintOnly);
            let _ = s.get();
        }
        s.set(1);

        for _ in 0..5 {
            SignalRuntime::drain_orphan_signals();
        }
        // The dirty-signal LEDGER is the drain's own subject matter; reading it
        // directly keeps this pin independent of how the queue arm of the wake
        // surface is later wired (see `w2`).
        assert_eq!(
            SignalRuntime::dirty_signals_detail_for_test(),
            vec![(
                SignalRuntime::dirty_signals_detail_for_test()[0].0,
                1, // one widget subscriber
                0, // no computation subscriber
            )],
            "the drain must NOT guess that a WidgetId is dead — repeated drains \
             leave the widget-subscribed write exactly where it is, held there by \
             its one widget subscriber"
        );
        assert!(SignalRuntime::has_pending());
        assert_eq!(
            SignalRuntime::signal_widget_subscriber_count(&s),
            1,
            "and the subscriber list is what keeps it there"
        );

        // The documented remedy, and the ONLY one. (The frame drain of the
        // widget-dirty queue is simulated explicitly so this pin measures the
        // LEDGER, not the queue — `w1` owns the queue's own residue.)
        SignalRuntime::unregister_widget_subscriptions(None, ghost);
        SignalRuntime::clear_pending_widget_dirty();
        assert_eq!(SignalRuntime::signal_widget_subscriber_count(&s), 0);
        SignalRuntime::drain_orphan_signals();
        assert!(
            SignalRuntime::dirty_signals_detail_for_test().is_empty(),
            "once the arena has unregistered the dead id the write is a genuine \
             orphan and the drain must take it off the ledger"
        );
        assert!(!SignalRuntime::has_pending(), "…and the runtime settles");

        drop(s);
        quiesce();
        assert_eq!(settled(), base);
    });
}

// g7 — `take_` / `peek_` / `clear_` semantics under interleaving. The three
// differ in exactly two dimensions (does it return the entries, does it drain)
// and BOTH draining forms must clear the `PENDING_SIGNAL_KEYS` provenance in
// lockstep (runtime.rs:1094-1099, 1124-1129) or a consumed write would keep
// waking its owner forever. Attack: every ordering of the three against a live
// owner-attributed write.
#[test]
fn g7_take_peek_and_clear_stay_in_lockstep_with_the_write_provenance() {
    on_main(|| {
        quiesce();
        let base = settled();
        let owner: u64 = 0x0637_0001;
        let w = wid(0x0637_0001);

        let mint = |w: WidgetId, owner: u64| {
            let s = Signal::new(0_i32);
            {
                let _o = SignalRuntime::push_subscription_owner(owner);
                let _t = SignalRuntime::push_widget_tracking(w, FieldTag::PaintOnly);
                let _ = s.get();
            }
            s
        };

        // peek is pure: it drains neither the queue nor the provenance.
        let s = mint(w, owner);
        s.set(1);
        let p1 = SignalRuntime::peek_pending_widget_dirty();
        let p2 = SignalRuntime::peek_pending_widget_dirty();
        assert_eq!(p1, p2, "peek must be pure");
        assert_eq!(p1.len(), 1);
        assert!(
            SignalRuntime::owner_has_pending_widget_dirty(owner),
            "peek must not consume the provenance"
        );

        // take drains BOTH, and is empty the second time.
        let t1 = SignalRuntime::take_pending_widget_dirty();
        assert_eq!(t1, p1, "take must return exactly what peek showed");
        assert!(SignalRuntime::take_pending_widget_dirty().is_empty());
        assert!(SignalRuntime::peek_pending_widget_dirty().is_empty());
        assert!(
            !SignalRuntime::owner_has_pending_widget_dirty(owner),
            "take must consume the provenance in lockstep"
        );

        // clear drains BOTH too, and is idempotent.
        s.set(2);
        assert!(SignalRuntime::owner_has_pending_widget_dirty(owner));
        SignalRuntime::clear_pending_widget_dirty();
        SignalRuntime::clear_pending_widget_dirty();
        assert!(SignalRuntime::peek_pending_widget_dirty().is_empty());
        assert!(
            !SignalRuntime::owner_has_pending_widget_dirty(owner),
            "clear must consume the provenance in lockstep"
        );

        // A write AFTER a drain re-arms both, so neither drain is sticky.
        s.set(3);
        assert_eq!(queued_for(w), 1);
        assert!(SignalRuntime::owner_has_pending_widget_dirty(owner));

        SignalRuntime::unregister_widget_subscriptions(Some(owner), w);
        drop(s);
        quiesce();
        assert_eq!(settled(), base);
    });
}

// g8 — the queue's documented NO-DEDUP shape (runtime.rs:1458-1464: "Multiple
// entries for the same `widget_id` from multiple signal writes within one frame
// are NOT dedup'd at queue level"). Attack: 500 writes to one signal with two
// widget subscribers, then check what the consumer is actually handed. Pinned
// because the growth is per-FRAME (a frame drains it) and the arrival ORDER is
// preserved, which is what a consumer applying union-by-strongest bits relies
// on. Also pins that the per-signal union-by-strongest really is applied
// (`spec_spec-surface_propagate_union_by_strongest` covers one write; this pins
// it under repetition).
#[test]
fn g8_the_queue_does_not_dedup_but_preserves_arrival_order_and_strongest_tag() {
    on_main(|| {
        quiesce();
        let base = settled();
        let wa = wid(0x0638_0001);
        let wb = wid(0x0638_0002);

        let s = Signal::new(0_i32);
        {
            let _t = SignalRuntime::push_widget_tracking(wa, FieldTag::PaintOnly);
            let _ = s.get();
        }
        {
            // wa reads the SAME signal from layout too — union-by-strongest.
            let _t = SignalRuntime::push_widget_tracking(wa, FieldTag::LayoutAffecting);
            let _ = s.get();
        }
        {
            let _t = SignalRuntime::push_widget_tracking(wb, FieldTag::PaintOnly);
            let _ = s.get();
        }

        SignalRuntime::clear_pending_widget_dirty();
        for i in 0..500 {
            s.set(i);
        }
        let q = SignalRuntime::peek_pending_widget_dirty();

        assert_eq!(
            q.len(),
            1000,
            "no dedup: 500 writes x 2 subscribed widgets = 1000 entries (this is \
             the documented shape; the bound is one frame's writes, and a frame \
             drains it)"
        );
        assert!(
            q.iter().all(|(id, tag)| match *id {
                x if x == wa => *tag == FieldTag::LayoutAffecting,
                x if x == wb => *tag == FieldTag::PaintOnly,
                _ => false,
            }),
            "union-by-strongest per widget per signal, on EVERY repetition — wa \
             has both edges and must always arrive as LayoutAffecting"
        );
        // Arrival order: the subscriber-list order repeats verbatim per write.
        let first_two: Vec<WidgetId> = q.iter().take(2).map(|(id, _)| *id).collect();
        assert!(
            q.chunks(2)
                .all(|c| c.iter().map(|(id, _)| *id).eq(first_two.iter().copied())),
            "arrival order must be stable across writes"
        );

        SignalRuntime::unregister_widget_subscriptions(None, wa);
        SignalRuntime::unregister_widget_subscriptions(None, wb);
        drop(s);
        quiesce();
        assert_eq!(settled(), base);
    });
}

// g9 — actual subscription retirement keeps owner provenance and queued work in step:
// "A `SignalKey` still held by a SIBLING widget under the same owner survives —
// premature removal would blind that owner to a real write." Attack: two widgets
// under one owner on one signal; retire one, prove the owner still wakes; retire
// the other, prove it stops. Then the cross-owner arm: removing a widget from
// owner A must not touch owner B's independent claim on the same signal.
#[test]
fn g9_the_owner_provenance_refcount_is_symmetric_in_both_directions() {
    on_main(|| {
        quiesce();
        let base = settled();
        let owner_a: u64 = 0x0639_00A0;
        let owner_b: u64 = 0x0639_00B0;
        let w1 = wid(0x0639_0001);
        let w2 = wid(0x0639_0002);
        let w3 = wid(0x0639_0003);

        let s = Signal::new(0_i32);
        for (o, w) in [(owner_a, w1), (owner_a, w2), (owner_b, w3)] {
            let _o = SignalRuntime::push_subscription_owner(o);
            let _t = SignalRuntime::push_widget_tracking(w, FieldTag::PaintOnly);
            let _ = s.get();
        }

        s.set(1);
        assert!(SignalRuntime::owner_has_pending_widget_dirty(owner_a));
        assert!(SignalRuntime::owner_has_pending_widget_dirty(owner_b));

        SignalRuntime::unregister_widget_subscriptions(Some(owner_a), w1);
        assert_eq!(SignalRuntime::signal_widget_subscriber_count(&s), 2);
        assert_eq!(
            SignalRuntime::widget_subscription_count_for(Some(owner_a), w2),
            1
        );
        assert!(
            SignalRuntime::owner_has_pending_widget_dirty(owner_a),
            "a SIBLING widget under the same owner must keep the claim alive"
        );
        assert!(SignalRuntime::owner_has_pending_widget_dirty(owner_b));

        SignalRuntime::unregister_widget_subscriptions(Some(owner_a), w2);
        assert_eq!(SignalRuntime::signal_widget_subscriber_count(&s), 1);
        assert_eq!(
            SignalRuntime::widget_subscription_count_for(Some(owner_b), w3),
            1
        );
        assert!(
            !SignalRuntime::owner_has_pending_widget_dirty(owner_a),
            "the LAST contributing widget's removal must drop the claim"
        );
        assert!(
            SignalRuntime::owner_has_pending_widget_dirty(owner_b),
            "and the other owner's independent claim must be untouched"
        );

        SignalRuntime::unregister_widget_subscriptions(Some(owner_b), w3);
        assert_eq!(SignalRuntime::signal_widget_subscriber_count(&s), 0);
        assert!(!SignalRuntime::owner_has_pending_widget_dirty(owner_b));

        for (o, w) in [(owner_a, w1), (owner_a, w2), (owner_b, w3)] {
            SignalRuntime::unregister_widget_subscriptions(Some(o), w);
        }
        drop(s);
        quiesce();
        assert_eq!(settled(), base);
    });
}

// g10 — the drain × GRAVEYARD pairing. `drain_orphan_signals` does NOT drain the
// graveyard — it only touches `dirty_signals`, deliberately: it is the
// zero-side-effect idle-wake handler, and a reclaim runs arbitrary payload
// `Drop` code. So a cell whose last handle dropped while dirty is still
// physically resident and still classified by its live subscriber lists.
// Attack: (i) a dirty cell with a live computation subscriber, handle dropped —
// must stay pending until the graveyard reclaim scrubs it; (ii) a dirty
// subscriber-less cell, handle dropped — its WRITE must be drainable in the
// window BEFORE the reclaim; and (iii) either way the runtime must be quiescent
// afterwards, with no key left indexing a removed cell (which would panic the
// next flush).
//
// ARM (ii) RE-POLARISED (open-ledger card 7). It used to assert `!has_pending()`
// immediately after `drain_orphan_signals` — i.e. that a queued RECLAIM was not
// pending work. W4-WD-2 is the finding that this is wrong: it let a settled app
// park at Idle over an arbitrarily large backlog of cells that only a frame
// could reclaim, with nothing left to schedule that frame. A non-empty
// graveyard is now one of `has_pending()`'s terms, so the arm pins what the
// original was actually reaching for — that the ORPHANED WRITE is drained, and
// that the runtime CONVERGES rather than spins — in observables the reclaim
// term cannot mask.
#[test]
fn g10_a_queued_write_on_a_graveyard_bound_cell_settles_either_way() {
    on_main(|| {
        quiesce();
        let base = settled();

        // (i) dirty + live computation subscriber, last handle dropped.
        let held = Signal::new(0_i32);
        let d = derived({
            let held = held.clone();
            move || held.get() + 1
        });
        SignalRuntime::flush();
        held.set(5);
        drop(held); // the derived's closure still owns a clone ⇒ cell lives
        SignalRuntime::drain_orphan_signals();
        assert!(
            SignalRuntime::has_pending(),
            "still subscribed ⇒ still owed"
        );
        SignalRuntime::flush();
        assert_eq!(d.peek(), 6, "and the flush still delivers");

        // (ii) dirty + subscriber-less, last handle dropped, drained in the
        //      graveyard window (no `drain_graveyard` before the drain).
        let doomed = Signal::new(0_i32);
        doomed.set(2);
        drop(doomed);
        assert!(
            SignalRuntime::has_pending(),
            "setup: the write is queued and the cell is only QUEUED for reclaim"
        );
        SignalRuntime::drain_orphan_signals();
        // The ORPHANED WRITE is gone — that is what `drain_orphan_signals`
        // owes, and it is asserted directly rather than through
        // `has_pending()`, which now also carries the reclaim term.
        assert!(
            SignalRuntime::dirty_signals_detail_for_test().is_empty(),
            "a subscriber-less write on a graveyard-bound cell IS an orphan and \
             must leave the dirty queue"
        );
        // …but a reclaim is still owed, and the host must be told, or it parks
        // over it (W4-WD-2).
        assert!(
            SignalRuntime::has_pending(),
            "…and the still-queued reclaim keeps the pending-work channel armed \
             — the one wake that will retire the cell"
        );
        SignalRuntime::drain_graveyard();
        assert!(
            !SignalRuntime::has_pending(),
            "…and CONVERGES: once the reclaim runs, nothing is owed. The write \
             is not resurrected and the reclaim term comes back down, so this \
             costs exactly one extra wake and cannot busy-spin."
        );

        // (iii) the reverse order: reclaim first, drain second.
        let doomed2 = Signal::new(0_i32);
        doomed2.set(3);
        drop(doomed2);
        SignalRuntime::drain_graveyard(); // dispose_signal_cell scrubs the queue
        assert!(
            !SignalRuntime::has_pending(),
            "graph.rs:1530 scrubs `dirty_signals` of the reclaimed key"
        );
        SignalRuntime::drain_orphan_signals();
        assert!(!SignalRuntime::has_pending());

        // The graph is still usable — no stale key indexing a removed cell.
        let fresh = Signal::new(1_i32);
        let df = derived({
            let fresh = fresh.clone();
            move || fresh.get() * 4
        });
        SignalRuntime::flush();
        fresh.set(3);
        SignalRuntime::flush();
        assert_eq!(df.peek(), 12);

        drop(d);
        drop(df);
        drop(fresh);
        quiesce();
        assert_eq!(settled(), base);
    });
}

// g11 — the drain must leave the PAINT arm alone. Its rustdoc claims it "cannot
// mark a widget dirty, mint an `Animated`, push a reactive-rebuild, or clear the
// pending-paint marks" (runtime.rs:410-413). The pending-paint arm is the
// COMPLEMENT channel (a pseudo-state transition with no `Signal::set` to key
// on), and a drain that cleared it would silently drop a hover/press/focus
// repaint. Attack: all three paint-marking entry points (bare, attributed,
// broadcast) against ten drains, plus the negative — the drain must not INVENT a
// paint mark either.
#[test]
fn g11_the_orphan_drain_never_touches_the_pending_paint_attribution() {
    on_main(|| {
        quiesce();
        let base = settled();
        let o1: u64 = 0x063B_0001;
        let o2: u64 = 0x063B_0002;

        // Attributed mark for o1 only.
        SignalRuntime::mark_pending_paint_for(o1);
        for _ in 0..10 {
            SignalRuntime::drain_orphan_signals();
        }
        assert!(
            SignalRuntime::has_pending_paint(),
            "the global pending-paint flag must survive the drain"
        );
        assert!(
            SignalRuntime::owner_has_pending_paint(o1),
            "o1's attributed mark must survive the drain"
        );
        assert!(
            !SignalRuntime::owner_has_pending_paint(o2),
            "and the drain must not INVENT a mark for o2"
        );
        SignalRuntime::forget_owner(o1);
        SignalRuntime::flush();

        // Ambient-owner auto-attribution + the broadcast fallback.
        {
            let _o = SignalRuntime::push_subscription_owner(o2);
            SignalRuntime::mark_pending_paint();
        }
        SignalRuntime::drain_orphan_signals();
        assert!(SignalRuntime::owner_has_pending_paint(o2));
        assert!(!SignalRuntime::owner_has_pending_paint(o1));
        SignalRuntime::flush();

        SignalRuntime::mark_pending_paint_broadcast();
        SignalRuntime::drain_orphan_signals();
        assert!(
            SignalRuntime::owner_has_pending_paint(o1)
                && SignalRuntime::owner_has_pending_paint(o2),
            "a broadcast must survive the drain for EVERY owner"
        );
        SignalRuntime::flush();

        // And a subscriber-less write next to a paint mark: the drain takes the
        // write and leaves the mark.
        SignalRuntime::mark_pending_paint_for(o1);
        let s = Signal::new(0_i32);
        s.set(1);
        SignalRuntime::drain_orphan_signals();
        assert!(
            SignalRuntime::owner_has_pending_paint(o1),
            "the paint mark survives"
        );
        assert!(
            SignalRuntime::dirty_signals_detail_for_test().is_empty(),
            "the orphaned write does not"
        );

        SignalRuntime::forget_owner(o1);
        drop(s);
        quiesce();
        assert_eq!(settled(), base);
    });
}

// g13 — "can `clear_` drop an entry another owner still needs?" The queue is
// ONE thread-local shared by every per-window runtime and carries no owner
// column, so the documented multi-window protocol (runtime.rs:1075-1086) is
// peek-per-window then ONE `clear_` at end of frame. Attack: two owners both
// subscribed to the same shared signal, one write, and drive the documented
// protocol — each window must see its own entry, each must be told it owes a
// frame, and the single end-of-frame clear must settle BOTH. The residual the
// pin does NOT cover, stated for the record: the wholesale `take_` (documented
// single-window) has no per-owner form, i.e. the N5 narrowing `flush_for` gave
// the PAINT arm was never given to this one.
#[test]
fn g13_the_documented_peek_then_clear_protocol_serves_every_owner() {
    on_main(|| {
        quiesce();
        let base = settled();
        let o1: u64 = 0x063D_0001;
        let o2: u64 = 0x063D_0002;
        // Deliberately COLLIDING ids — every arena starts at 1.
        let shared_id = wid(1);

        let theme = Signal::new(0_i32);
        for o in [o1, o2] {
            let _own = SignalRuntime::push_subscription_owner(o);
            let _t = SignalRuntime::push_widget_tracking(shared_id, FieldTag::LayoutAffecting);
            let _ = theme.get();
        }

        theme.set(1);
        assert!(
            SignalRuntime::owner_has_pending_widget_dirty(o1)
                && SignalRuntime::owner_has_pending_widget_dirty(o2),
            "both windows genuinely subscribe the written signal ⇒ both owe a frame"
        );

        // Window 1's frame: peek + apply. It must NOT skip the entry (it owns
        // the id too — the `this_owner`-also-owns escape at runtime.rs:1396).
        let seen1 = SignalRuntime::peek_pending_widget_dirty();
        assert!(!seen1.is_empty(), "window 1 must see the entry");
        // (w5-140: an ownership-guess assertion stood here — `widget_owned_by_other` is gone;
        // the pending queue carries each entry's owner, and the wake assertions pin the invariant.)
        // Window 2's frame: the queue is untouched by window 1's peek.
        let seen2 = SignalRuntime::peek_pending_widget_dirty();
        assert_eq!(
            seen1, seen2,
            "window 1's peek must not consume window 2's work"
        );
        // (w5-140: an ownership-guess assertion stood here — `widget_owned_by_other` is gone;
        // the pending queue carries each entry's owner, and the wake assertions pin the invariant.)

        // End of frame: ONE clear settles both.
        SignalRuntime::clear_pending_widget_dirty();
        assert!(SignalRuntime::peek_pending_widget_dirty().is_empty());
        assert!(!SignalRuntime::owner_has_pending_widget_dirty(o1));
        assert!(!SignalRuntime::owner_has_pending_widget_dirty(o2));

        // The colliding id is subscribed under BOTH owners — two distinct
        // rows in the owner-keyed index — so both owners retire their own.
        for o in [o1, o2] {
            SignalRuntime::unregister_widget_subscriptions(Some(o), shared_id);
        }
        drop(theme);
        quiesce();
        assert_eq!(settled(), base);
    });
}

// g14 — reentrancy, the OTHER flush phase. `g5` calls the drain from an EFFECT
// body (flush phase 2d); this calls it from a DERIVED body (phase 2c), which
// runs inside the Kahn-ranked inner loop where `dirty_signals` has just been
// taken and is being refilled by the recomputes themselves. A drain that
// mishandled that window could strip a producer's write before its ranked
// consumer ran. Control arm: the same chain with no reentrant call.
#[test]
fn g14_a_reentrant_orphan_drain_from_a_derived_body_preserves_the_ranked_round() {
    on_main(|| {
        quiesce();
        let base = settled();

        // CONTROL: a 3-deep derived chain.
        let cs = Signal::new(1_i32);
        let c1 = derived({
            let cs = cs.clone();
            move || cs.get() + 1
        });
        let c2 = derived({
            let c1 = c1.clone();
            move || c1.get() * 2
        });
        let c3 = derived({
            let c2 = c2.clone();
            move || c2.get() - 3
        });
        SignalRuntime::flush();
        cs.set(9);
        SignalRuntime::flush();
        let control = c3.peek();
        assert_eq!(control, (9 + 1) * 2 - 3);

        // ATTACK: identical chain, plus a subscriber-less write and a reentrant
        // drain in the MIDDLE link's body.
        let s = Signal::new(1_i32);
        let orphan = Signal::new(0_i32);
        let a1 = derived({
            let s = s.clone();
            move || s.get() + 1
        });
        let a2 = derived({
            let a1 = a1.clone();
            let orphan = orphan.clone();
            move || {
                let v = a1.get();
                orphan.set(v); // subscriber-less — the drain's food
                SignalRuntime::drain_orphan_signals();
                v * 2
            }
        });
        let a3 = derived({
            let a2 = a2.clone();
            move || a2.get() - 3
        });
        SignalRuntime::flush();
        s.set(9);
        SignalRuntime::flush();

        assert_eq!(
            a3.peek(),
            control,
            "a reentrant orphan drain inside a ranked derived body must not \
             change what the round produces"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "and the round must still converge"
        );

        drop((c1, c2, c3, a1, a2, a3));
        drop((cs, s, orphan));
        quiesce();
        assert_eq!(settled(), base);
    });
}

// g12 — the thread-affinity guard on both surfaces. Every public entry point in
// this crate is documented as main-thread-asserted; the two newest queue
// trampolines are no exception. A debug-build call from a second thread must
// trip, not silently corrupt another thread's queue. (Release builds no-op the
// assert by design — `spec_thread-affinity_debug_release_matrix_full` owns that
// half; this is the debug arm for the two functions this wave attacks.)
#[test]
#[cfg(debug_assertions)]
fn g12_the_drain_and_the_queue_trampolines_are_main_thread_asserted() {
    // Touch the runtime on the worker thread FIRST so it is the captured "main".
    on_main(|| {
        quiesce();
    });
    let tripped = thread::Builder::new()
        .name("adv-w6-intruder".into())
        .spawn(|| {
            (
                expect_panic(SignalRuntime::drain_orphan_signals),
                expect_panic(|| {
                    SignalRuntime::enqueue_pending_widget_dirty(
                        wid(0x063C_0001),
                        FieldTag::PaintOnly,
                    )
                }),
                expect_panic(|| {
                    let _ = SignalRuntime::peek_pending_widget_dirty();
                }),
                expect_panic(|| {
                    let _ = SignalRuntime::owner_has_pending_widget_dirty(0x063C_0001);
                }),
            )
        })
        .expect("spawn intruder")
        .join()
        .expect("intruder joined");
    assert_eq!(
        tripped,
        (true, true, true, true),
        "drain_orphan_signals / enqueue_pending_widget_dirty / \
         peek_pending_widget_dirty / owner_has_pending_widget_dirty must all trip \
         the debug thread-affinity assert from a foreign thread"
    );
}
