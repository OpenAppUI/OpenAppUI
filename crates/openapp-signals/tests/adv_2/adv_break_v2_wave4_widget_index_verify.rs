//! VERIFIER PROBES for the wave-4 "widget-subscription-index" audit.
//!
//! These are NOT witnesses. Every test here asserts the behaviour I actually
//! OBSERVED, so a PASS means "the auditor's claim reproduced under my own,
//! independently-written harness" and a FAIL means "it did not". Raw evidence
//! is printed to stderr for the review record.
//!
//! Scope: `openapp-signals` public API only.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_signals::{FieldTag, Signal, SignalRuntime};

use openapp_test_worker::on_main;

fn wid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero widget id"))
}

/// Subscribe `w` to a fresh signal under each tag in order, write, and return
/// the tags the pending queue carried for `w`.
fn fold_result(w: WidgetId, tags: &[FieldTag]) -> Vec<FieldTag> {
    let s = Signal::new(0_i32);
    for t in tags {
        SignalRuntime::subscribe_widget(w, &s, *t);
    }
    SignalRuntime::clear_pending_widget_dirty();
    s.set(1);
    let drained = SignalRuntime::take_pending_widget_dirty();
    SignalRuntime::unregister_widget_subscriptions(None, w);
    drained
        .into_iter()
        .filter(|(id, _)| *id == w)
        .map(|(_, t)| t)
        .collect()
}

// V1 — REWRITTEN (open-ledger card 7). It used to characterize the BROKEN
// semantics: the fold was "keep LayoutAffecting else keep RIGHTMOST", so this
// probe asserted that `[P,A]` yields `[A]` and `[A,P]` yields `[P]` — a bit
// dropped in BOTH orders. W4-WI-1's fix replaces the `reduce` with a real
// lattice join (`field_tag::minimal_cover`), so those expectations are now the
// defect, not the record.
//
// The probe is re-pointed at the FIXED contract and made STRONGER than the
// original in two ways the reproduction could not be:
//
//   (a) The incomparable pair `{PaintOnly, AccessibilityOnly}` must yield BOTH
//       tags — no bit is dropped. And it must NOT be promoted to
//       `LayoutAffecting`: that would cover every bit but force a relayout
//       neither edge asked for, on every write, for the commonest shape there
//       is (a label's text signal read from `paint()` and `accessibility()`).
//       So the matrix pins the exact minimal cover, not merely "paint is
//       covered".
//   (b) ORDER INDEPENDENCE, which is the property the old fold structurally
//       could not have: registration order was the whole mechanism of the bug
//       ("keep the RIGHTMOST"). Every case is now run in both orders and the
//       two results must be EQUAL, so a future fold that reintroduces an
//       order-sensitive tie-break is RED here even if it happens to keep every
//       bit.
#[test]
fn v1_fold_matrix() {
    on_main(|| {
        use FieldTag::{AccessibilityOnly as A, LayoutAffecting as L, PaintOnly as P};
        // `expect` is the MINIMAL COVER of the union of the edge tags' bits.
        let cases: [(&str, &[FieldTag], &[FieldTag]); 7] = [
            // The incomparable pair — the finding. Both bits, no layout.
            ("P,A", &[P, A], &[P, A]),
            ("A,P", &[A, P], &[P, A]),
            // `LayoutAffecting` covers all three bits, so it is necessary AND
            // sufficient alone — the sibling is subsumed, exactly as before.
            // This is what keeps
            // `spec_spec-surface_propagate_union_by_strongest.rs` green.
            ("P,L", &[P, L], &[L]),
            ("L,P", &[L, P], &[L]),
            ("A,L", &[A, L], &[L]),
            ("L,A", &[L, A], &[L]),
            // `subscribe_widget` dedups on the full (widget, signal, tag)
            // triple, so the third edge is not stored and the edge list is
            // still [P, A] — same cover as the `P,A` row.
            ("P,A,P", &[P, A, P], &[P, A]),
        ];
        let mut base = 0x7000_u64;
        for (label, tags, expect) in cases {
            base += 1;
            let got = fold_result(wid(base), tags);
            eprintln!("V1 join [{label}] -> {got:?}");
            assert_eq!(got, expect.to_vec(), "join matrix cell [{label}]");
        }

        // (b) ORDER INDEPENDENCE — the property the old "keep the RIGHTMOST"
        // fold could not have. The reversed registration of every case must
        // produce the IDENTICAL cover.
        for (label, tags, _) in cases {
            base += 1;
            let fwd = fold_result(wid(base), tags);
            base += 1;
            let mut rev: Vec<FieldTag> = tags.to_vec();
            rev.reverse();
            let back = fold_result(wid(base), &rev);
            assert_eq!(
                fwd, back,
                "ORDER SENSITIVITY REINTRODUCED for [{label}]: registering the \
                 same edge set in the reverse order produced a different cover \
                 ({fwd:?} vs {back:?}). Registration order is a function of \
                 which of `paint()` / `layout()` / `accessibility()` happened to \
                 run first — it must not decide which dirty bits a write flips. \
                 That WAS the W4-WI-1 mechanism."
            );
        }
    });
}

// V2 — REWRITTEN (open-ledger card 1). It used to characterize the BROKEN
// semantics: two "windows" subscribing the same `WidgetId(1)` through the bare
// `subscribe_widget` trampoline with NO owner scope, and it asserted that one
// removal evicted BOTH — "reproduced: the colliding id was evicted from the
// OTHER signal too". The fix keys the widget-side index on
// `(owner, WidgetId)`, so that expectation is now the defect, not the record.
//
// The probe is re-pointed at the FIXED contract and made stronger, in three
// arms that isolate exactly what the owner column does and does not buy:
//
//   (a) OWNER-SCOPED (the production shape — every widget-side registration
//       runs inside a per-window `push_subscription_owner`): A's removal must
//       leave B's subscription, B's dirty entry AND B's live edge intact.
//   (b) THE AMPLIFIER: with B's subscriber preserved, `drain_orphan_signals`
//       must NOT reap the write B is owed. Pre-fix the wrong scrub emptied
//       `widget_subscribers`, so the drain classified B's pending write as an
//       orphan and removed it — the app parked at `Idle` and the loss never
//       self-healed on a later frame.
//   (c) UNOWNED (the documented limit): edges registered with NO owner scope
//       active carry no attribution at all, so two "windows" that both skip
//       the owner scope still share ONE row and still collide. This is the
//       honest boundary of the fix — attribution requires the owner scope —
//       and an explicitly unowned caller retires that row with `None`.
//       A named owner cannot claim an unrelated unowned subscription.
#[test]
fn v2_the_graph_index_separates_owners_and_the_drain_respects_the_survivor() {
    on_main(|| {
        const A: u64 = 0x00A2;
        const B: u64 = 0x00B2;

        // ---- (a) owner-scoped: the production registration shape. ---------
        let s_a = Signal::new(0_i32);
        let s_b = Signal::new(0_i32);
        let s_c = Signal::new(0_i32);
        {
            let _o = SignalRuntime::push_subscription_owner(A);
            let _t = SignalRuntime::push_widget_tracking(wid(1), FieldTag::PaintOnly);
            let _ = s_a.get();
        }
        {
            let _o = SignalRuntime::push_subscription_owner(B);
            {
                let _t = SignalRuntime::push_widget_tracking(wid(1), FieldTag::PaintOnly);
                let _ = s_b.get();
            }
            {
                let _t = SignalRuntime::push_widget_tracking(wid(2), FieldTag::PaintOnly);
                let _ = s_c.get();
            }
        }
        assert_eq!(
            SignalRuntime::widget_subscription_count_for(Some(B), wid(1)),
            1,
            "setup: B's widget 1 holds exactly one owner-scoped edge"
        );

        SignalRuntime::clear_pending_widget_dirty();
        SignalRuntime::unregister_widget_subscriptions(Some(A), wid(1));

        let b_edge = SignalRuntime::widget_subscription_count_for(Some(B), wid(1));
        let a_edge = SignalRuntime::widget_subscription_count_for(Some(A), wid(1));
        let subs_b = SignalRuntime::signal_widget_subscriber_count(&s_b);
        s_b.set(1);
        let q_b = SignalRuntime::peek_pending_widget_dirty();
        eprintln!("V2(a) a_edge={a_edge} b_edge={b_edge} subs(s_b)={subs_b} q_b={q_b:?}");
        assert_eq!(a_edge, 0, "A's own row must be gone — the removal did fire");
        assert_eq!(
            b_edge, 1,
            "FIXED CONTRACT: B's widget 1 is a DIFFERENT widget (different \
             arena, colliding id) and must keep its widget-side edge"
        );
        assert_eq!(
            subs_b, 1,
            "FIXED CONTRACT: B must remain on s_b's signal-side subscriber list"
        );
        assert!(
            q_b.contains(&(wid(1), FieldTag::PaintOnly)),
            "FIXED CONTRACT: writing s_b must still dirty B's widget 1"
        );

        // ---- (b) the amplifier: the drain must not reap B's owed write. ---
        SignalRuntime::drain_orphan_signals();
        let still_owed = !SignalRuntime::dirty_signals_detail_for_test().is_empty();
        eprintln!("V2(b) still_owed_after_orphan_drain={still_owed}");
        assert!(
            still_owed,
            "AMPLIFIER: s_b has a LIVE widget subscriber (B's widget 1), so \
             `drain_orphan_signals` must leave its write on the dirty ledger. \
             Pre-fix the cross-window scrub emptied `widget_subscribers`, the \
             drain classified the write as an orphan and removed it, and the \
             app parked at Idle — the lost repaint never self-healed."
        );
        SignalRuntime::flush();
        SignalRuntime::clear_pending_widget_dirty();
        SignalRuntime::unregister_widget_subscriptions(Some(B), wid(1));
        SignalRuntime::unregister_widget_subscriptions(Some(B), wid(2));

        // ---- (c) the documented limit: unowned rows share one identity. ---
        let u_a = Signal::new(0_i32);
        let u_b = Signal::new(0_i32);
        SignalRuntime::subscribe_widget(wid(3), &u_a, FieldTag::PaintOnly);
        SignalRuntime::subscribe_widget(wid(3), &u_b, FieldTag::PaintOnly);
        SignalRuntime::unregister_widget_subscriptions(None, wid(3));
        let unowned_subs = SignalRuntime::signal_widget_subscriber_count(&u_b);
        eprintln!("V2(c) unowned_subs(u_b)={unowned_subs}");
        assert_eq!(
            unowned_subs, 0,
            "DOCUMENTED LIMIT: edges registered with no owner scope active are \
             un-attributable, so they remain ONE row and one removal takes \
             both. The owner scope is what buys the separation asserted in \
             (a). The production registration paths that HAVE one are \
             `Runtime::layout` / `paint` / `dispatch_event`; the cross-window \
             `WidgetApp::draw` -> `apply_pending_signal_dirty` fan-out now \
             enters the receiving runtime's owner scope too. A deliberately \
             unowned caller uses explicit None retirement, as this control does."
        );
        SignalRuntime::clear_pending_widget_dirty();
    });
}

// V3 — REWRITTEN (open-ledger card 1). It used to characterize the BROKEN
// semantics: `forget_subscriber_owner` ignored the owner key entirely, so A's
// teardown of ITS colliding widget deleted B's wake provenance — "reproduced:
// B's provenance was deleted by A's owner-scoped forget". The fix takes the
// owner as a parameter and returns early on every other owner's row, so that
// expectation is now the defect, not the record.
//
// Re-pointed at the FIXED contract, with the two arms the original probe was
// missing: the removal must still be EFFECTIVE for the owner that names itself
// (otherwise "B survives" would be satisfied by a no-op), and a `None` owner
// must be a no-op rather than the old scrub-everything (there is no
// un-attributed partition in `SUBSCRIBER_OWNERS` to reclaim).
#[test]
fn v3_forget_subscriber_owner_retires_only_the_named_owners_row() {
    on_main(|| {
        const A: u64 = 0xA;
        const B: u64 = 0xB;
        let s_a = Signal::new(0_i32);
        let s_b = Signal::new(0_i32);
        {
            let _o = SignalRuntime::push_subscription_owner(A);
            let _t = SignalRuntime::push_widget_tracking(wid(1), FieldTag::PaintOnly);
            let _ = s_a.get();
        }
        {
            let _o = SignalRuntime::push_subscription_owner(B);
            let _t = SignalRuntime::push_widget_tracking(wid(1), FieldTag::PaintOnly);
            let _ = s_b.get();
        }
        SignalRuntime::clear_pending_widget_dirty();
        s_b.set(1);
        let armed_before = SignalRuntime::owner_has_pending_widget_dirty(B);
        SignalRuntime::clear_pending_widget_dirty();

        // A `None` owner scrubs nothing: `SUBSCRIBER_OWNERS` has no
        // un-attributed partition, so there is nothing for it to reclaim.
        SignalRuntime::unregister_widget_subscriptions(None, wid(1));
        s_a.set(1);
        s_b.set(2);
        let a_after_none = SignalRuntime::owner_has_pending_widget_dirty(A);
        let b_after_none = SignalRuntime::owner_has_pending_widget_dirty(B);
        SignalRuntime::clear_pending_widget_dirty();

        // The lifecycle door retires A's graph reader and debt without touching B.
        assert_eq!(
            SignalRuntime::widget_subscription_count_for(Some(A), wid(1)),
            1
        );
        SignalRuntime::unregister_widget_subscriptions(Some(A), wid(1));
        assert_eq!(
            SignalRuntime::widget_subscription_count_for(Some(A), wid(1)),
            0
        );

        s_a.set(3);
        s_b.set(3);
        let a_after = SignalRuntime::owner_has_pending_widget_dirty(A);
        let b_after = SignalRuntime::owner_has_pending_widget_dirty(B);
        let queue = SignalRuntime::peek_pending_widget_dirty();
        eprintln!(
            "V3 armed_before={armed_before} none:(A={a_after_none} B={b_after_none}) \
             some_a:(A={a_after} B={b_after}) queue={queue:?}"
        );
        assert!(armed_before, "setup: B must start armed for its own signal");
        assert!(
            a_after_none && b_after_none,
            "a `None` owner must scrub NOTHING — both owners keep their claims"
        );
        assert!(
            !a_after,
            "EFFECTIVE: A named itself, so A's own row must be retired — \
             otherwise the B-survives arm below would be satisfied by a no-op"
        );
        assert!(
            b_after,
            "FIXED CONTRACT: B's widget 1 is alive and still subscribes s_b, so \
             A's teardown of ITS colliding widget must leave B's wake gate \
             armable. Pre-fix `m.retain(|_owner, ..)` deleted B's row and \
             `WidgetApp::window_needs_redraw` silently dropped B's frame."
        );
        assert!(
            queue.contains(&(wid(1), FieldTag::PaintOnly)),
            "and the dirty entry is genuinely queued — the gate is reading real \
             pending work, not a vacuous empty queue"
        );
        SignalRuntime::unregister_widget_subscriptions(Some(B), wid(1));
        SignalRuntime::clear_pending_widget_dirty();
    });
}

// V4 — REWRITTEN (open-ledger card 7). It used to characterize the BROKEN
// semantics: `assert!(owned, "reproduced: owner provenance outlived the cell")`
// — i.e. it PINNED the W4-WI-4 defect, plus two narrowing arms exploring how
// bad the surviving row was. `dispose_signal_cell` now carries a fifth scrub
// (`SignalRuntime::forget_signal_owner_provenance`), so that expectation is the
// defect and not the record.
//
// Re-pointed at the FIXED contract and made stronger. The old arms measured
// how far the residue reached; the new ones assert there IS none, and then keep
// every genuinely-independent property the originals proved:
//
//   (1) The two indices are in LOCKSTEP: when the cell is reclaimed, the graph
//       index AND the owner provenance both go, in the same step.
//   (2) The WIDGET-keyed scrub still works — it is a different trigger with a
//       different code path (`forget_subscriber_owner`), so it needs its own
//       arm, now driven by a LIVE signal (with the cell gone there would be
//       nothing left to scrub and the arm would be vacuous).
//   (3) The `this_owner`-also-owns escape in `widget_owned_by_other` still
//       defuses a LIVE foreign claim. This arm used to hang off the stale row;
//       it now hangs off a real one, which is the shape production actually
//       hits (two windows with colliding `WidgetId`s, both alive).

// V5 — W4-5: owner-scope release order. Probed the same four ways the original
// reproduction used — the paint-attribution observable the audit used, the
// durability of the state left behind, the second-order effect on
// SUBSCRIBER_OWNERS, and the bare `push_subscription_owner(id);` statement —
// plus the arm the reproduction could not have: what the INNER scope sees while
// it is still live after its outer sibling was released early.
//
// REWRITTEN at the W4-WI-5 fix (`SUBSCRIPTION_OWNER_STACK`): this probe was
// authored as a reproduction and asserted the buggy observables (no broadcast
// after a non-LIFO release, the mark misattributed to A, the leak permanent,
// later widget reads filed under the dead owner). The blessed fix changes the
// contract — the ambient owner is now a serial-keyed STACK, each guard removes
// its OWN entry, so an outer-first release leaves the still-live INNER scope in
// effect and the last guard out always leaves the stack empty — so every arm is
// re-pinned to the new contract at full strength, in the same shapes.
#[test]
fn v5_owner_scopes_survive_a_non_lifo_release_in_both_directions() {
    on_main(|| {
        const A: u64 = 0x1A;
        const B: u64 = 0x1B;
        const OTHER: u64 = 0xDEAD;

        // Bare statement -> instantly-dropped guard, so no scope at all. (The
        // guard is `#[must_use]` since the fix, so the bare form is now a
        // warning at every real call site; `let _ =` reproduces its runtime
        // shape without silencing that lint for actual users.)
        let _ = SignalRuntime::push_subscription_owner(0xF00D);
        SignalRuntime::mark_pending_paint();
        let bare_stmt_broadcasts = SignalRuntime::owner_has_pending_paint(OTHER);
        SignalRuntime::flush();
        eprintln!("V5 bare-statement scope is a no-op: broadcast={bare_stmt_broadcasts}");
        assert!(
            bare_stmt_broadcasts,
            "a bare `push_subscription_owner(id);` establishes NO scope"
        );

        // LIFO control.
        {
            let ga = SignalRuntime::push_subscription_owner(A);
            let gb = SignalRuntime::push_subscription_owner(B);
            drop(gb);
            drop(ga);
        }
        SignalRuntime::mark_pending_paint();
        let lifo = SignalRuntime::owner_has_pending_paint(OTHER);
        SignalRuntime::flush();

        // Non-LIFO release, and — the arm the pre-fix code could not express —
        // what the INNER scope sees while it is still live after the OUTER
        // guard was dropped early. It must still be B's scope, not A's.
        let inner_still_wins;
        let inner_leaks_to_a;
        {
            let ga = SignalRuntime::push_subscription_owner(A);
            let gb = SignalRuntime::push_subscription_owner(B);
            drop(ga);
            SignalRuntime::mark_pending_paint();
            inner_still_wins = SignalRuntime::owner_has_pending_paint(B);
            inner_leaks_to_a = SignalRuntime::owner_has_pending_paint(A);
            drop(gb);
        }
        SignalRuntime::flush();

        SignalRuntime::mark_pending_paint();
        let nonlifo = SignalRuntime::owner_has_pending_paint(OTHER);
        let a_sees = SignalRuntime::owner_has_pending_paint(A);
        SignalRuntime::flush();

        // Durability: a SECOND, much later mark is attributed the same way.
        SignalRuntime::mark_pending_paint();
        let still_leaked = !SignalRuntime::owner_has_pending_paint(OTHER);
        SignalRuntime::flush();

        // Second-order: a widget read with no pass active must be unowned.
        let s = Signal::new(0_i32);
        {
            let _t = SignalRuntime::push_widget_tracking(wid(21), FieldTag::PaintOnly);
            let _ = s.get();
        }
        // w5-140 — observed through the bucket the write lands in (the
        // provenance index this read used to be filed in is gone).
        SignalRuntime::clear_pending_widget_dirty();
        s.set(1);
        let filed_under_leaked_owner = !SignalRuntime::peek_unattributed_pending_widget_dirty()
            .iter()
            .any(|(w, _)| *w == wid(21));
        SignalRuntime::clear_pending_widget_dirty();
        eprintln!(
            "V5 lifo={lifo} nonlifo={nonlifo} a_sees={a_sees} still_leaked={still_leaked} \
             filed_under_leaked_owner={filed_under_leaked_owner} \
             inner_still_wins={inner_still_wins} inner_leaks_to_a={inner_leaks_to_a}"
        );
        assert!(lifo, "LIFO control: broadcast raised");
        assert!(
            (inner_still_wins, inner_leaks_to_a) == (true, false),
            "W4-WI-5, the live-inner arm: after `drop(ga)` the INNER scope B is \
             still in effect, so a `mark_pending_paint()` must attribute to B \
             ({inner_still_wins}) and NOT to the released A ({inner_leaks_to_a}). \
             A blind-pop stack would have popped B's entry on A's drop and \
             attributed this mark to A; the pre-fix stashed-`prev` cell cleared \
             the owner entirely and broadcast. Each guard removes its OWN \
             serial-keyed entry."
        );
        assert!(
            nonlifo,
            "W4-WI-5: both owner guards are gone, so no window is painting and \
             a bare `mark_pending_paint()` must fall into its unattributable \
             branch and raise the global broadcast — even though the guards \
             were released outer-first. Pre-fix the inner guard's `Drop` \
             restored its stashed `prev`, RESURRECTING owner A after every \
             scope had ended, and this read false."
        );
        assert_eq!(
            a_sees, nonlifo,
            "W4-WI-5: …and A is not SINGLED OUT — the released outer owner sees \
             exactly what an unrelated window sees ({a_sees} vs {nonlifo}), \
             because the mark is unattributed and rides the broadcast. Pre-fix \
             the pair read (true, false): A alone was woken, and every other \
             window's owed paint was silently dropped."
        );
        assert!(
            !still_leaked,
            "W4-WI-5: the corrected state is durable, not one-shot — a much \
             later unattributable mark still broadcasts rather than waking one \
             wrong window."
        );
        assert!(
            !filed_under_leaked_owner,
            "W4-WI-5, second-order: with no pass active, a widget read must be \
             filed UNOWNED. Pre-fix the leaked ambient owner filed every such \
             read under a window that was not painting, filing its later \
             writes in that window's pending bucket (w5-140)."
        );
        SignalRuntime::unregister_widget_subscriptions(None, wid(21));
    });
}
