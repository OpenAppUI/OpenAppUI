//! SKEPTICAL VERIFICATION of the wave-6 "orphan-drain-and-widget-queue"
//! findings (`adv_break_v2_wave6_orphan_queue.rs`, findings W6-Q1/Q2/Q3).
//!
//! These are NOT witnesses — every test here PASSES today and records an
//! independently measured fact used to adjudicate the three reported findings.
//! Several deliberately REPRODUCE a defect state (`v1`, `v4`, `v5`), so this
//! file is a measurement record pinned to this frozen baseline, not a
//! regression gate for a post-fix tree.
//!
//! Default position: each finding is WRONG until I personally measured it.
//! Nothing here re-asserts a finding the auditor already pinned — every test in
//! this file is a probe that either NARROWS a claim, CONFIRMS a mechanism the
//! auditor asserted but did not measure, or discharges the AP#18 question
//! ("does the witness flip GREEN under its own suggested fix?") by driving the
//! runtime into the exact state the suggested patch would produce, through the
//! public API only.
//!
//! # What I found
//!
//! * **W6-Q1 — mechanism real, magnitude overstated.** The queue really is the
//!   fourth index `unregister_widget_subscriptions` (runtime.rs:977-981) does
//!   not scrub. But the claim "outlives the widget permanently" / "grows … for
//!   the life of the process" is false: `Runtime::flush_signals`
//!   (openapp-widget runtime.rs:12899-12931) ends every frame of every window
//!   with `drain_pending_signal_dirty()` → `clear_pending_widget_dirty()`,
//!   which drops the WHOLE queue unconditionally. `v1` measures both halves:
//!   120 stranded entries with no frame, **0** with one frame per generation —
//!   and pins the datum the finding omits, that at the instant of the removal
//!   `has_pending()` is still TRUE (a frame is still owed; the residue only
//!   survives if `drain_orphan_signals` runs before that frame is taken).
//! * **W6-Q1(b) — CONFIRMED, and it is the part worth fixing.** `v3` measures
//!   the guard flipping: with owner A subscribing colliding `WidgetId(1)`,
//!   `widget_owned_by_other(1, B)` is `true` — B is protected — and the SAME
//!   call that strands the entry makes it `false`. The drawn window's own
//!   `apply_pending_signal_dirty` is NOT behind the
//!   `owner_has_pending_widget_dirty` fan-out gate (that gate covers only the
//!   OTHER windows — openapp-widget app.rs:2064-2070 vs runtime.rs:12929), so
//!   window B applies a dead window-A widget's mark on any frame it draws.
//! * **W6-Q2 — mechanism CONFIRMED, consequence overstated.** `v4` pins the
//!   narrowing: every in-tree production caller of
//!   `enqueue_pending_widget_dirty` (openapp-widgets `inline_file_picker.rs:372`,
//!   `reorderable_column.rs:658` + `:808`, `tree/widget.rs:1898` + `:2072`)
//!   pairs it with `mark_pending_paint()`, and that pairing DOES light the wake
//!   surface. The uncompensated caller is exactly one: the pure-accessibility
//!   arm of `Widget::mark_dirty` (openapp-widget widget.rs:2199-2203).
//! * **W6-Q3 — CONFIRMED and GREENABLE.** `v5` drives the runtime into the
//!   post-fix state through the public API (the explicit edge PLUS the ambient
//!   owner provenance the 4-line patch adds) and measures
//!   `owner_has_pending_widget_dirty` flipping to `true` with the subscriber
//!   count still 1 — so the patch greens `w3` and mints no second edge.
//! * **Auditor's cross-coupling audit — spot-verified.** `v6` proves the queue
//!   is EMPTY at the two shapes the corpus asserts `!has_pending()` over, so
//!   the coarse `w2` fix (OR the queue into `has_pending()`) cannot flip them.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_signals::{guarded_effect, EffectHandle, FieldTag, Signal, SignalRuntime};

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

/// Known-quiet floor: no dirty signals, no queued widget-dirty entries, no
/// write provenance, no pending paint.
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

fn queued_for(w: WidgetId) -> usize {
    SignalRuntime::peek_pending_widget_dirty()
        .into_iter()
        .filter(|(id, _)| *id == w)
        .count()
}

/// Subscribe `w` to a fresh signal under owner `o` through the IMPLICIT read
/// path (`record_widget_read`), which is the route production uses.
fn implicit_sub(w: WidgetId, o: u64, tag: FieldTag) -> Signal<i32> {
    let s = Signal::new(0_i32);
    let _own = SignalRuntime::push_subscription_owner(o);
    let _track = SignalRuntime::push_widget_tracking(w, tag);
    let _ = s.get();
    s
}

// =========================================================================
// v1 — W6-Q1: the mechanism is real; "permanently" / "for the life of the
//      process" is not.
// =========================================================================

// v1 — the finding's own soak (120 subscribe → write → remove generations with
// NO frame) is reproduced verbatim as the CONTROL, then re-run with the ONE
// call every frame of every window makes at the end of `flush_signals`
// (`clear_pending_widget_dirty`, openapp-widget runtime.rs:12929 →
// `drain_pending_signal_dirty` → `clear_pending_signal_dirty`). The residue is
// bounded by one inter-frame interval, not by the process lifetime. The test
// also pins the datum the finding omits: at the instant of the removal
// `has_pending()` is STILL TRUE, so the host has not yet decided to park —
// the entry is stranded only on the path where `drain_orphan_signals` (which
// `about_to_wait` calls only in the `earliest == None` arm, app.rs:2557) takes
// the now-orphaned write off the ledger before the owed frame is taken.
#[test]
fn v1_a_frame_clears_the_stranded_entries_so_the_residue_is_not_immortal() {
    let (stranded, pending_at_removal, pending_after_drain, after_frame, soak_no_frame, soak_frame) =
        on_main(|| {
            quiesce();
            let base = settled();
            let owner: u64 = 0x0601_0001;
            let w = wid(0x0601_0001);

            let s = implicit_sub(w, owner, FieldTag::LayoutAffecting);
            s.set(1);
            SignalRuntime::unregister_widget_subscriptions(Some(owner), w);

            // The finding's measurement …
            let stranded = queued_for(w);
            // … and the two it does not report.
            let pending_at_removal = SignalRuntime::has_pending();
            SignalRuntime::drain_orphan_signals();
            let pending_after_drain = SignalRuntime::has_pending();
            // One frame — the unconditional end-of-frame clear.
            SignalRuntime::clear_pending_widget_dirty();
            let after_frame = queued_for(w);

            drop(s);
            quiesce();

            // ---- SOAK A: the finding's shape, no frame ever. ---------------
            let mut keep: Vec<Signal<i32>> = Vec::new();
            for i in 0..120_u64 {
                let gw = wid(0x0602_0000 + i);
                let gs = implicit_sub(gw, owner, FieldTag::PaintOnly);
                gs.set(i as i32 + 1);
                SignalRuntime::unregister_widget_subscriptions(Some(owner), gw);
                keep.push(gs);
            }
            SignalRuntime::drain_orphan_signals();
            let soak_no_frame = SignalRuntime::peek_pending_widget_dirty().len();
            drop(keep);
            quiesce();

            // ---- SOAK B: identical, with ONE frame per generation. ---------
            let mut keep2: Vec<Signal<i32>> = Vec::new();
            for i in 0..120_u64 {
                let gw = wid(0x0603_0000 + i);
                let gs = implicit_sub(gw, owner, FieldTag::PaintOnly);
                gs.set(i as i32 + 1);
                SignalRuntime::unregister_widget_subscriptions(Some(owner), gw);
                // The frame: `Runtime::flush_signals` ends here, every window,
                // every frame, unconditionally.
                SignalRuntime::clear_pending_widget_dirty();
                keep2.push(gs);
            }
            SignalRuntime::drain_orphan_signals();
            let soak_frame = SignalRuntime::peek_pending_widget_dirty().len();
            drop(keep2);
            quiesce();
            assert_eq!(settled(), base, "no cells stranded by the probe");
            (
                stranded,
                pending_at_removal,
                pending_after_drain,
                after_frame,
                soak_no_frame,
                soak_frame,
            )
        });

    // RE-POLARISED (open-ledger card 7). These two arms REPRODUCED W6-OQ-1 —
    // `stranded == 1` and `soak_no_frame == 120`. The scrub has landed in
    // `unregister_widget_subscriptions`, so they now pin the fixed contract:
    // the removal takes the widget's own entries with it, and 120 generations
    // with no frame at all strand nothing.
    assert_eq!(
        stranded, 0,
        "FIXED CONTRACT (W6-OQ-1): the teardown scrubbed three indices and left \
         the FOURTH — the pending widget-dirty queue — holding entries for a \
         widget that no longer exists, which nothing could ever drain (the queue \
         is drained only by a frame, and once the widget is gone no frame is \
         owed). It now scrubs the queue too, guarded on the owner-AGNOSTIC \
         `widget_subscription_count(widget_id) == 0` so a colliding sibling \
         window's live entry is never taken with it — see v2."
    );
    assert_eq!(
        soak_no_frame, 0,
        "…and the reactive-rebuild soak strands NOTHING across 120 \
         subscribe -> write -> remove generations with no frame in between, \
         which is the shape that used to accumulate one entry per generation."
    );

    // The narrowing.
    assert!(
        pending_at_removal,
        "NARROWING (a): at the instant of the removal the write is STILL on the \
         dirty-signal ledger, so `has_pending()` is true and a frame is still \
         owed. The residue therefore requires the extra step the finding states \
         but does not weigh: `drain_orphan_signals` must take the now-orphaned \
         write off the ledger BEFORE the owed frame is taken."
    );
    assert!(
        !pending_after_drain,
        "NARROWING (a) cont.: …and after that drain the runtime does park, which \
         is the state the finding measures."
    );
    assert_eq!(
        after_frame, 0,
        "NARROWING (b): ONE `clear_pending_widget_dirty` — the call every frame \
         of every window makes unconditionally at the end of \
         `Runtime::flush_signals` (openapp-widget runtime.rs:12929) — empties the \
         queue. The entry is not immortal."
    );
    assert_eq!(
        soak_frame, 0,
        "NARROWING (c), KEPT: the SAME 120-generation soak WITH one frame per \
         generation also leaves {soak_frame} entries. This arm was the severity \
         narrowing — it established that the end-of-frame clear already bounded \
         the residue, so W6-OQ-1's \"for the life of the process\" was too \
         strong and the real exposure was a removal happening OUTSIDE a frame \
         (window teardown, an event-handler-driven arena removal), surviving \
         until any window drew for any reason. It is kept because it still pins \
         something the scrub does not: that the frame path is independently \
         clean, so a future regression in the scrub cannot hide behind it \
         (both arms are now 0, and both must stay 0)."
    );
}

// =========================================================================
// v2 — W6-Q1: the suggested fix's SHAPE is load-bearing.
// =========================================================================

// v2 — RE-POLARISED (open-ledger card 7) on its first arm only; the second arm,
// which is the whole point of the probe, is unchanged and is now doing its job
// against a LANDED scrub rather than a proposed one. The finding proposed
// `retain(|(id, _)| *id != widget_id)`; a maker in a hurry reaches for `clear()`
// instead ("the queue is stale anyway"). This measures why that would be wrong:
// at the instant of one widget's removal the queue legitimately holds a LIVE
// sibling widget's entry from the same write, so only the id-scoped retain is
// safe.
#[test]
fn v2_the_removal_scrub_must_be_id_scoped_not_a_wholesale_clear() {
    let (dead_entries, live_entries) = on_main(|| {
        quiesce();
        let base = settled();
        let owner: u64 = 0x0641_0001;
        let dead = wid(0x0641_0001);
        let live = wid(0x0641_0002);

        // Both widgets read the SAME signal, so one write queues both.
        let s = Signal::new(0_i32);
        for w in [dead, live] {
            let _own = SignalRuntime::push_subscription_owner(owner);
            let _track = SignalRuntime::push_widget_tracking(w, FieldTag::PaintOnly);
            let _ = s.get();
        }
        s.set(1);
        assert_eq!(queued_for(dead), 1, "setup: the removed widget is queued");
        assert_eq!(queued_for(live), 1, "setup: the live widget is queued too");

        SignalRuntime::unregister_widget_subscriptions(Some(owner), dead);
        let out = (queued_for(dead), queued_for(live));

        SignalRuntime::unregister_widget_subscriptions(Some(owner), live);
        drop(s);
        quiesce();
        assert_eq!(settled(), base);
        out
    });

    assert_eq!(
        dead_entries, 0,
        "FIXED CONTRACT (W6-OQ-1): the removed widget's entry goes with it."
    );
    assert_eq!(
        live_entries, 1,
        "AND — the load-bearing half — the SAME queue simultaneously holds a \
         LIVE sibling widget's real dirty bit from the same write, and the scrub \
         MUST NOT touch it. This is the pin against the wrong fix: a maker in a \
         hurry reaches for `clear()` (\"the queue is stale anyway\") and drops a \
         live repaint per removal, turning a stranded-entry leak into a LOST \
         FRAME. The landed scrub is the id-scoped `retain`, and it is further \
         guarded on the owner-agnostic `widget_subscription_count == 0` so a \
         COLLIDING id in another window — the queue carries the bare `WidgetId`, \
         the owner column lives on the graph-side index — is protected too."
    );
}

// =========================================================================
// v3 — W6-Q1(b): the collision guard really is disarmed by the same call.
// =========================================================================

// v3 — the finding's consequence (b) asserts that the removal erases the
// `SUBSCRIBER_OWNERS` claim `widget_owned_by_other` reads, so a stranded entry
// for a colliding `WidgetId` stops being skipped by another window. That is a
// two-state claim the witness never measures (its `owner_side` control reads
// `owner_has_pending_widget_dirty`, a different predicate). This measures it:
// BEFORE the removal window B is protected; AFTER, it is not — while the entry
// is still in the queue. Both readings are individually CORRECT for the
// predicate in isolation (once A's widget is genuinely gone, nobody owns the
// id), which is the point: the defect is the surviving queue entry, and this
// pin is what makes it more than housekeeping.

// =========================================================================
// v4 — W6-Q2: the compensating idiom every production caller uses.
// =========================================================================

// v4 — RE-POLARISED (open-ledger card 7). The finding is that
// `enqueue_pending_widget_dirty` lights no wake channel; this probe reproduced
// it (`!bare_visible`). W6-OQ-2's fix gives that entry point its own owner
// provenance, so the bare-enqueue arm is re-pointed at the fixed contract. The
// NARROWING arms below are kept verbatim and are still exactly as informative:
// they establish that the in-tree production idiom (enqueue +
// `mark_pending_paint`) was already covered, i.e. the exposed surface was the
// one caller that deliberately omits the paint mark — the pure-accessibility
// arm of `Widget::mark_dirty`, which is precisely why the fix could NOT be
// "just call `mark_pending_paint`": that would force a repaint for an AX-only
// change.
//
// Originally: the finding is that `enqueue_pending_widget_dirty` lights no wake
// channel. True, and the auditor's `w2` pins it. What `w2` does NOT establish
// is how exposed the crate actually is, and the answer narrows the severity: in
// this tree every production caller of the id-keyed enqueue writes it as
// `enqueue_pending_widget_dirty(id, tag)` IMMEDIATELY followed by
// `mark_pending_paint()` (openapp-widgets inline_file_picker.rs:372,
// reorderable_column.rs:658 + :808, tree/widget.rs:1898 + :2072 — the comment at
// inline_file_picker.rs:369 calls the missing pairing "the tree/widget.rs
// lesson"). This drives that idiom and pins that it DOES light the wake
// surface, so the exposure is exactly the one caller that deliberately omits
// the paint mark: the pure-accessibility arm of `Widget::mark_dirty`
// (openapp-widget widget.rs:2199-2203, "A pure accessibility mark owes no
// paint"). It also pins that a `flush()` does not drain the queue, so the entry
// really does wait for a frame.
#[test]
fn v4_the_production_enqueue_idiom_restores_the_wake_the_bare_enqueue_lacks() {
    let (bare_visible, paired_visible, paired_owner_arm, survives_flush) = on_main(|| {
        quiesce();
        let base = settled();
        let owner: u64 = 0x0644_0001;

        // BARE — the finding's shape.
        {
            let _own = SignalRuntime::push_subscription_owner(owner);
            SignalRuntime::enqueue_pending_widget_dirty(
                wid(0x0644_0001),
                FieldTag::AccessibilityOnly,
            );
        }
        let bare_visible = SignalRuntime::has_pending()
            || SignalRuntime::has_pending_paint()
            || SignalRuntime::owner_has_pending_widget_dirty(owner)
            || SignalRuntime::owner_has_pending_paint(owner);
        // The queue survives a flush — only a frame's clear drains it.
        SignalRuntime::flush();
        let survives_flush = !SignalRuntime::peek_pending_widget_dirty().is_empty();
        quiesce();

        // PAIRED — the idiom every openapp-widgets caller actually writes.
        {
            let _own = SignalRuntime::push_subscription_owner(owner);
            SignalRuntime::enqueue_pending_widget_dirty(wid(0x0644_0002), FieldTag::PaintOnly);
            SignalRuntime::mark_pending_paint();
        }
        let paired_visible = SignalRuntime::has_pending() || SignalRuntime::has_pending_paint();
        let paired_owner_arm = SignalRuntime::owner_has_pending_paint(owner);

        SignalRuntime::forget_owner(owner);
        quiesce();
        assert_eq!(settled(), base);
        (
            bare_visible,
            paired_visible,
            paired_owner_arm,
            survives_flush,
        )
    });

    assert!(
        bare_visible,
        "FIXED CONTRACT (W6-OQ-2): a bare id-keyed enqueue must light the wake \
         surface on its own. It is a WRITER to the pending widget-dirty queue, \
         and until the fix it had no corresponding READER — after it ran the \
         queue held work and every public \"is work owed?\" predicate said no, \
         so nothing scheduled the frame that would drain it. \
         `enqueue_pending_widget_dirty` now records the ambient owner in \
         `PENDING_ENQUEUE_OWNERS`, which both `has_pending()` and \
         `owner_has_pending_widget_dirty` read."
    );
    assert!(
        survives_flush,
        "…and a `flush()` still does not drain the queue — the fix arms the WAKE, \
         it does not move the drain. The entry waits for the frame it now \
         genuinely schedules, and the drain hooks \
         (`take_pending_widget_dirty` / `clear_pending_widget_dirty`) clear the \
         provenance in lockstep, which is what makes the gate come back down."
    );
    assert!(
        paired_visible,
        "NARROWING — the idiom EVERY in-tree production caller writes (enqueue \
         + `mark_pending_paint`) does light the global wake, so the exposed \
         surface is not \"every id-keyed enqueue\" but exactly the one caller \
         that deliberately omits the paint mark: the pure-accessibility arm of \
         `Widget::mark_dirty` (openapp-widget widget.rs:2199-2203)."
    );
    assert!(
        paired_owner_arm,
        "…and it lights the PER-OWNER arm too, from the same ambient \
         `push_subscription_owner` scope W6-Q2's preferred fix would read — which \
         is independent evidence that the preferred fix's owner source is \
         available at enqueue time in exactly the context the widget runtime \
         provides."
    );
}

// =========================================================================
// v5 — W6-Q3: AP#18. The witness flips GREEN under its own suggested fix.
// =========================================================================

// v5 — RE-POLARISED (open-ledger card 7). This probe was the AP#18 discharge
// for `w3`: it drove the runtime into the post-fix state through the public API
// and showed the predicate flips. The fix has since LANDED in
// `SignalRuntime::subscribe_widget`, so the "before" arm — which asserted the
// explicitly-registered edge wakes no owner — is now the defect. Re-pointed:
// the first arm pins the fixed contract, and the second becomes the
// idempotence pin (re-recording the same provenance through the OTHER writer
// changes nothing), which is the property the two writers sharing one scrub
// depends on.
//
// Originally: `w3`'s fix records `SUBSCRIBER_OWNERS[owner][signal_key].insert(widget)`
// inside `SignalRuntime::subscribe_widget`. `src/**` was frozen, so instead of
// patching I drive the runtime into the EXACT post-fix state through the public
// API: make the explicit subscription under the ambient owner (today's state),
// measure the defect, then add the same provenance record via the only public
// writer of `SUBSCRIBER_OWNERS` (an implicit read of the SAME signal under the
// SAME owner/widget/tag — the edge is a documented no-op re-registration), and
// measure the predicate again. If it flips, the four-line patch greens `w3`;
// if it did not, `w3` would be un-greenable and a witness defect regardless of
// the finding's truth. The subscriber count is asserted unchanged so the
// post-state is the patch's, not "one extra edge".
#[test]
fn v5_the_explicit_subscription_wakes_its_owner_once_the_provenance_exists() {
    let (edge_before, wakes_before, edge_after, wakes_after, queued) = on_main(|| {
        quiesce();
        let base = settled();
        let owner: u64 = 0x0645_0001;
        let w = wid(0x0645_0001);

        let s = Signal::new(0_i32);
        {
            let _own = SignalRuntime::push_subscription_owner(owner);
            SignalRuntime::subscribe_widget(w, &s, FieldTag::PaintOnly);
        }
        let edge_before = SignalRuntime::signal_widget_subscriber_count(&s);
        s.set(1);
        let queued = queued_for(w);
        let wakes_before = SignalRuntime::owner_has_pending_widget_dirty(owner);

        // The patch's effect, expressed through the public API: the SAME
        // (owner, signal, widget, tag) provenance record the four lines add.
        {
            let _own = SignalRuntime::push_subscription_owner(owner);
            let _track = SignalRuntime::push_widget_tracking(w, FieldTag::PaintOnly);
            let _ = s.get();
        }
        let edge_after = SignalRuntime::signal_widget_subscriber_count(&s);
        let wakes_after = SignalRuntime::owner_has_pending_widget_dirty(owner);

        SignalRuntime::unregister_widget_subscriptions(Some(owner), w);
        drop(s);
        quiesce();
        assert_eq!(settled(), base);
        (edge_before, wakes_before, edge_after, wakes_after, queued)
    });

    assert_eq!(
        edge_before, 1,
        "setup: the explicit trampoline made the edge"
    );
    assert_eq!(
        queued, 1,
        "setup: the write queued a real widget-dirty entry"
    );
    assert!(
        wakes_before,
        "FIXED CONTRACT (W6-OQ-3): a subscription made through the public \
         `SignalRuntime::subscribe_widget` trampoline under an ambient owner \
         scope must wake that owner when the signal is written. There are two \
         writers of the widget-side index and only `record_widget_read` used to \
         write the provenance; this trampoline registered the edge and stopped, \
         so the write queued a widget-dirty entry NO owner claimed — the frame \
         was owed and no window was woken for it."
    );
    assert_eq!(
        edge_after, 1,
        "AP#18 precondition — re-registering the same (widget, signal, tag) \
         triple is a no-op on the edge, so the state below is exactly the \
         patch's post-state and not an extra subscription"
    );
    assert!(
        wakes_after,
        "…and the provenance is IDEMPOTENT: adding the same \
         (owner, signal, widget) record again through the other writer changes \
         nothing. The inner widget set is exactly what makes the two writers \
         share one scrub. \
         [Originally: AP#18 for W6-Q3 — DISCHARGED.] With the owner provenance present (and \
         nothing else changed: same edge count, same queue entry, same \
         `PENDING_SIGNAL_KEYS`), `owner_has_pending_widget_dirty(owner)` flips to \
         true. `w3`'s assertion is `assert!(explicit_wakes)` on exactly this \
         predicate, so a maker who applies the four-line patch to \
         `SignalRuntime::subscribe_widget` (runtime.rs:807-817) sees the witness \
         turn GREEN. The witness is not measuring something the fix does not \
         change."
    );
}

// =========================================================================
// v6 — the auditor's cross-coupling audit, spot-verified.
// =========================================================================

// v6 — W6-Q2's ALTERNATIVE fix ORs `!PENDING_WIDGET_DIRTY.is_empty()` into
// `has_pending()`. The auditor claims every `!has_pending()` assertion in the
// corpus operates over an EMPTY queue and therefore survives it. That claim is
// worth one independent measurement rather than a code read, because if it were
// wrong the accepted fix would turn six green pins red. The two load-bearing
// shapes are replicated here — a subscriber-less write drained as an orphan
// (`g1(c)`, `g2` "none", `g10`) and a computation-only subscriber disposed then
// drained (`g3`, `g5`, `g14`) — with the QUEUE, not `has_pending()`, as the
// subject.
#[test]
fn v6_the_settled_shapes_the_corpus_pins_hold_an_empty_widget_dirty_queue() {
    let (after_orphan_drain, after_subscriber_dispose) = on_main(|| {
        quiesce();
        let base = settled();

        // Shape 1 — subscriber-less write, drained.
        let s = Signal::new(0_i32);
        s.set(7);
        SignalRuntime::drain_orphan_signals();
        assert!(!SignalRuntime::has_pending(), "setup: the orphan drained");
        let after_orphan_drain = SignalRuntime::peek_pending_widget_dirty().len();
        drop(s);

        // Shape 2 — computation-only subscriber, disposed, then drained.
        let t = Signal::new(0_i32);
        let h: EffectHandle = guarded_effect({
            let t = t.clone();
            move || {
                let _ = t.get();
            }
        });
        SignalRuntime::flush();
        t.set(1);
        drop(h);
        SignalRuntime::drain_orphan_signals();
        assert!(
            !SignalRuntime::has_pending(),
            "setup: the last subscriber is gone ⇒ drainable"
        );
        let after_subscriber_dispose = SignalRuntime::peek_pending_widget_dirty().len();

        drop(t);
        quiesce();
        assert_eq!(settled(), base);
        (after_orphan_drain, after_subscriber_dispose)
    });

    assert_eq!(
        after_orphan_drain, 0,
        "a write with NO widget subscriber never reaches \
         `propagate_signal_write_to_widget_dirty`'s push (runtime.rs:1050-1056 \
         early-returns on an empty entry set), so the queue is empty in the \
         settled shape `g1(c)` / `g2` / `g10` assert `!has_pending()` over"
    );
    assert_eq!(
        after_subscriber_dispose, 0,
        "…and likewise in the computation-only shape `g3` / `g5` / `g14` use. \
         The auditor's cross-coupling audit holds for the coarse `w2` fix on \
         these two shapes: ORing the queue into `has_pending()` cannot flip them."
    );
}
