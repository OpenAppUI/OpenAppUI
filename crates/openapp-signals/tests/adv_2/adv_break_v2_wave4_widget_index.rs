//! ADVERSARIAL BREAK-IT suite, WAVE 4 (branch `sv2-adversarial`).
//!
//! **Surface: the widget subscription index + owner attribution in
//! `runtime.rs`** — `subscribe_widget` / `record_widget_read` /
//! `WidgetTrackingGuard`, `Graph::widget_to_signals` +
//! `SignalCell::widget_subscribers`, `unregister_widget_subscriptions` /
//! `unregister_widget` / `forget_subscriber_owner`, the
//! `propagate_signal_write_to_widget_dirty` union-by-strongest walk, and the
//! `CURRENT_SUBSCRIPTION_OWNER` / `SUBSCRIBER_OWNERS` provenance pair.
//!
//! Waves 1-3 attacked ownership, the cycle cap, scope resolution and the trait
//! contracts. They never touched the widget-facing half of the runtime. Every
//! mutation site of every index was mapped before a test was written:
//!
//! | index                          | grow                          | shrink |
//! |--------------------------------|-------------------------------|--------|
//! | `widget_to_signals`            | `Graph::subscribe_widget` g.rs:395 | `unregister_widget` rt.rs:562 (whole widget); `dispose_signal_cell` g.rs:1216 (one key) |
//! | `SignalCell::widget_subscribers` | `Graph::subscribe_widget` g.rs:411 | `unregister_widget` rt.rs:577; dies with the cell |
//! | `SUBSCRIBER_OWNERS`            | `record_widget_read` rt.rs:1621 | `forget_subscriber_owner` rt.rs:1280 ONLY |
//! | `PENDING_WIDGET_DIRTY`         | propagation rt.rs:915 + `enqueue_pending_widget_dirty` | `take`/`clear` |
//! | `CURRENT_SUBSCRIPTION_OWNER`   | `push_subscription_owner` rt.rs:1153 / `WakeWindowScope::enter` rt.rs:1572 | the two guards' `Drop` |
//!
//! Four claims from the crate's own rustdoc are under attack here:
//!
//!   1. `FieldTag` (field_tag.rs:50-61): "On signal write, the propagation
//!      per ARCH §12.3 takes the **strongest** branch". With THREE variants
//!      the fold at runtime.rs:904 is
//!      `reduce(|a, b| if a == LayoutAffecting { a } else { b })`, which is not
//!      a lattice join — it silently drops one of the two bits whenever the
//!      pair is `{PaintOnly, AccessibilityOnly}`, and WHICH bit it drops
//!      depends on edge insertion order. → `w1`.
//!   2. `SUBSCRIBER_OWNERS` (rt.rs): "`WidgetId`s are minted per-arena and
//!      COLLIDE across windows (every arena starts at `WidgetId(1)`)". True —
//!      and yet `widget_to_signals` / `widget_subscribers` /
//!      `forget_subscriber_owner` were keyed on the bare colliding `WidgetId`
//!      with no owner dimension at all, so ONE window removing its widget 1
//!      unsubscribed ANOTHER window's live widget 1 and blinded that window's
//!      wake gate. → `w2`, `w3`.
//!
//!      **FIXED (open-ledger card 1).** The widget-side index is now keyed on
//!      `graph::WidgetKey = (Option<u64> owner, WidgetId)` end to end:
//!      registration files the edge under the ambient
//!      `push_subscription_owner` token, and BOTH removal entry points take
//!      the owner as an explicit parameter
//!      (`unregister_widget_subscriptions(owner, id)` /
//!      `forget_subscriber_owner(owner, id)`), which the arena's
//!      drop-handler supplies as `Some(self.window_id.raw().get())`. `w2`
//!      and `w3` below are unchanged in what they assert — only the call
//!      shape moved to the owner-explicit form the two findings prescribe.
//!   3. `unregister_widget_subscriptions` (rt.rs:824-835): "The two indices are
//!      kept in lockstep here". They are — for widget death. They are NOT for
//!      SIGNAL death: `dispose_signal_cell` scrubs the graph index (g.rs:1216)
//!      and nothing scrubs `SUBSCRIBER_OWNERS`, so a widget with zero live
//!      subscriptions stays "owned" forever. → `w4`.
//!   4. `SubscriptionOwnerGuard` (rt.rs:1524-1528): dropping it "restores the
//!      previously-active subscription-owner token, so nested owner scopes ...
//!      compose correctly on **every exit path**". The owner scope is a `Cell`
//!      with a stashed `prev`, not a stack: any non-LIFO release leaves the
//!      ambient owner permanently pointing at a window that is not painting,
//!      and the next unattributable `mark_pending_paint()` is silently
//!      misattributed to it instead of raising the wake-all broadcast. → `w5`.
//!
//! FOUND: five RED witnesses (two of them LOST-UPDATE class: a live widget
//! stops repainting and its window is never woken). Six GREEN pins record
//! attacks that failed — the widget/signal round trip is genuinely symmetric
//! and idempotent, mid-flush unregistration from an effect body is safe, cell
//! reclaim does scrub the graph-side edges, slotmap versioning does defeat the
//! stale-key-after-slot-reuse wake attack, panic-unwinding out of a widget body
//! restores both the tracking stack and the ambient owner, and the
//! queue/provenance clear really is in lockstep.
//!
//! Every attack uses the PUBLIC API only (`SignalRuntime::*`, `Signal::*`) —
//! no crate internals, no `unsafe`. Bodies run on the singleton `on_main`
//! worker because the runtime is thread-affine.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::panic::AssertUnwindSafe;

use openapp_geo::WidgetId;
use openapp_signals::{guarded_effect, FieldTag, Signal, SignalRuntime};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
// =========================================================================

use openapp_test_worker::on_main;

/// `(signal cells, computation cells)` AFTER a graveyard drain, so sibling
/// residue never skews a per-test baseline delta.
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

/// A `WidgetId` from a raw non-zero `u64`. Per-arena ids in the real runtime;
/// LOW ids (1, 2, 3, ...) are exactly the ones that collide across windows.
fn wid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero widget id"))
}

/// Does this tag cause the consumer to flip the PAINT bit?
/// `LayoutAffecting` → paint+layout+a11y; `PaintOnly` → paint (field_tag.rs:6-9).
fn covers_paint(tag: FieldTag) -> bool {
    matches!(tag, FieldTag::LayoutAffecting | FieldTag::PaintOnly)
}

/// Does this tag cause the consumer to flip the ACCESSIBILITY bit?
/// `LayoutAffecting` → paint+layout+a11y; `AccessibilityOnly` → a11y only.
fn covers_accessibility(tag: FieldTag) -> bool {
    matches!(tag, FieldTag::LayoutAffecting | FieldTag::AccessibilityOnly)
}

/// Subscribe `w` to `s` under each tag in `tags` (in order), then write `s` and
/// return the drained pending-widget-dirty queue.
fn drained_tags_after_write(w: WidgetId, tags: &[FieldTag]) -> Vec<FieldTag> {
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

// =========================================================================
// W1 — the "union-by-strongest" fold is not a join: with the THIRD FieldTag
//      variant it silently drops the paint bit (or the a11y bit).
// =========================================================================
//
// `FieldTag` has THREE variants (field_tag.rs:66-89), and they are NOT totally
// ordered by strength:
//
//     LayoutAffecting → {paint, layout, accessibility}
//     PaintOnly       → {paint}
//     AccessibilityOnly → {accessibility}
//
// `{paint}` and `{accessibility}` are INCOMPARABLE — neither subsumes the
// other. But `propagate_signal_write_to_widget_dirty` collapses a widget's
// whole edge set for one signal into a SINGLE tag with
//
//     .reduce(|a, b| if a == FieldTag::LayoutAffecting { a } else { b })   // rt.rs:904
//
// which is a "keep LayoutAffecting, otherwise take the RIGHTMOST" fold. That is
// only a join on the two-variant lattice the fold was written for. On the
// three-variant one it returns whichever of `PaintOnly` / `AccessibilityOnly`
// happened to be registered LAST, and the other bit is silently lost.
//
// A widget lands in exactly this state whenever it reads the same signal from
// its `paint()` body (pushed `PaintOnly`) and from its `accessibility()` body
// (pushed `AccessibilityOnly`) — e.g. a Label whose text signal drives both the
// glyph run and the AX name. Whichever pass ran last decides which of the two
// bits the next write flips; the other never flips at all.
//
// The CONTROL arm is the two-variant pair the fold WAS written for
// (`{PaintOnly, LayoutAffecting}`): it produces `LayoutAffecting` in BOTH
// orders and covers both bits — proving the propagation machinery is fine and
// that it is specifically the third variant the fold cannot express.
#[test]
fn w1_paint_and_accessibility_edges_must_both_survive_the_strongest_union() {
    on_main(|| {
        // ---- CONTROL: the two-variant lattice the fold was written for. ----
        let ctl_fwd = drained_tags_after_write(
            wid(0x9101),
            &[FieldTag::PaintOnly, FieldTag::LayoutAffecting],
        );
        let ctl_rev = drained_tags_after_write(
            wid(0x9102),
            &[FieldTag::LayoutAffecting, FieldTag::PaintOnly],
        );
        for (label, got) in [("paint→layout", &ctl_fwd), ("layout→paint", &ctl_rev)] {
            assert!(
                got.iter().copied().any(covers_paint)
                    && got.iter().copied().any(covers_accessibility),
                "CONTROL ARM BROKE — the {label} edge pair must union to \
                 LayoutAffecting (covering paint + layout + a11y). Got {got:?}. \
                 If this control fails the rest of this witness proves nothing; \
                 fix the harness before reading w1's verdict."
            );
        }

        // ---- ATTACK: the incomparable pair {PaintOnly, AccessibilityOnly}. ----
        let paint_then_ax = drained_tags_after_write(
            wid(0x9103),
            &[FieldTag::PaintOnly, FieldTag::AccessibilityOnly],
        );
        let ax_then_paint = drained_tags_after_write(
            wid(0x9104),
            &[FieldTag::AccessibilityOnly, FieldTag::PaintOnly],
        );

        assert!(
            paint_then_ax.iter().copied().any(covers_paint),
            "LOST REPAINT. A widget holding BOTH a PaintOnly edge AND an \
             AccessibilityOnly edge to the same signal must still get its \
             PAINT bit flipped when that signal is written — the drained \
             pending-widget-dirty entries must contain at least one tag that \
             covers paint (PaintOnly or LayoutAffecting). Registered in the \
             order [PaintOnly, AccessibilityOnly] the queue instead carried \
             {paint_then_ax:?}: a11y only, no repaint. MECHANISM: \
             `SignalRuntime::propagate_signal_write_to_widget_dirty` collapses \
             the widget's edge set with \
             `reduce(|a, b| if a == LayoutAffecting {{ a }} else {{ b }})` at \
             runtime.rs:904. That fold is a join only on the TWO-variant \
             lattice it was written for; `FieldTag` has had THREE variants \
             since P4.11.18a (field_tag.rs:66-89) and {{paint}} vs \
             {{accessibility}} are incomparable, so the fold just keeps the \
             RIGHTMOST edge and drops the other bit. CONTROL: the \
             {{PaintOnly, LayoutAffecting}} pair unioned correctly in both \
             orders ({ctl_fwd:?} / {ctl_rev:?}), so the propagation walk itself \
             is sound — it is the fold that cannot express the third variant. \
             CONSEQUENCE: a Label/Icon that reads one text signal from both \
             `paint()` and `accessibility()` stops repainting on every write \
             for as long as the a11y edge was registered last — the AT tree \
             updates and the pixels do not. FIX: stop collapsing to one tag. \
             Either fold with a real lattice join that promotes \
             {{PaintOnly, AccessibilityOnly}} to LayoutAffecting, or (cheaper \
             and lossless) push ONE entry PER DISTINCT TAG — the queue's own \
             rustdoc (runtime.rs:1317-1322) already states duplicate entries \
             for one widget are harmless because the consumer's per-bit \
             `Cell::set` is idempotent."
        );

        assert!(
            ax_then_paint.iter().copied().any(covers_accessibility),
            "LOST AX REPUBLISH — the mirror image of the same fold defect. \
             With the edges registered in the order \
             [AccessibilityOnly, PaintOnly] the drained entries were \
             {ax_then_paint:?}: paint only, so the widget's \
             `accessibility_dirty` bit never flips and the AccessKit \
             incremental publish (ARCH §12.6) never re-reads its \
             `accessibility()` — a screen reader keeps announcing the OLD \
             value forever. Same mechanism as the paint arm above \
             (runtime.rs:904); note that BOTH orders lose a bit, which is what \
             proves the fold is order-dependent rather than merely mis-ranked. \
             Same fix."
        );
    });
}

// =========================================================================
// W2 — the subscription index is keyed on a `WidgetId` the crate itself
//      documents as COLLIDING across windows.
// =========================================================================
//
// `SUBSCRIBER_OWNERS`' own rustdoc (runtime.rs:1441-1447) says it plainly:
// "`WidgetId`s are minted per-arena and therefore COLLIDE across windows (two
// arenas both start at `WidgetId(1)`)". The whole owner-token apparatus exists
// because of that.
//
// But the SUBSCRIPTION index HAD no owner dimension at all:
//   * `Graph::widget_to_signals: HashMap<WidgetId, Vec<(SignalKey, FieldTag)>>`
//     — one entry per WidgetId, process-wide;
//   * `SignalCell::widget_subscribers: Vec<WidgetId>`;
//   * `unregister_widget` did `g.widget_to_signals.remove(&widget_id)` and then
//     walked EVERY edge it found there, retaining the id out of every one of
//     those signals.
//
// The graph is thread-local and shared by every per-window runtime (the
// `PENDING_WIDGET_DIRTY` rustdoc says so: "The queue is thread-local and shared
// across every per-window Runtime"). So window A's widget 1 and window B's
// widget 1 were ONE row in the index, and when A's arena drop-handler called
// `unregister_widget_subscriptions(WidgetId(1))` it evicted B's live widget
// from B's own signal.
//
// FIXED: both indices are now keyed on `graph::WidgetKey = (owner, WidgetId)`
// and the removal names its owner. This test is the standing regression pin —
// key either index on the bare id again, or ignore the `owner` parameter, and
// it goes RED.
//
// The CONTROL is a widget in the SAME window B whose id does NOT collide
// (WidgetId(2)): it keeps its subscription and its dirty entry, proving the
// removal is not merely "over-broad about everything" but specifically keyed on
// the colliding id.
#[test]
fn w2_a_widget_removal_in_one_window_must_not_unsubscribe_the_colliding_widget_in_another() {
    on_main(|| {
        const OWNER_A: u64 = 0xA;
        const OWNER_B: u64 = 0xB;

        let s_a = Signal::new(0_i32); // window A's model signal
        let s_b = Signal::new(0_i32); // window B's model signal
        let s_c = Signal::new(0_i32); // window B's control signal

        // Window A paints its widget 1 (reads s_a inside A's owner scope).
        {
            let _own = SignalRuntime::push_subscription_owner(OWNER_A);
            let _trk = SignalRuntime::push_widget_tracking(wid(1), FieldTag::PaintOnly);
            let _ = s_a.get();
        }
        // Window B paints ITS widget 1 — a DIFFERENT widget in a DIFFERENT
        // arena that merely minted the same id — plus a non-colliding widget 2.
        {
            let _own = SignalRuntime::push_subscription_owner(OWNER_B);
            {
                let _trk = SignalRuntime::push_widget_tracking(wid(1), FieldTag::PaintOnly);
                let _ = s_b.get();
            }
            {
                let _trk = SignalRuntime::push_widget_tracking(wid(2), FieldTag::PaintOnly);
                let _ = s_c.get();
            }
        }

        // Baseline: both of window B's widgets are genuinely subscribed.
        assert_eq!(
            SignalRuntime::signal_widget_subscriber_count(&s_b),
            1,
            "SETUP: window B's widget 1 must start out subscribed to s_b"
        );
        assert_eq!(
            SignalRuntime::signal_widget_subscriber_count(&s_c),
            1,
            "SETUP: window B's widget 2 must start out subscribed to s_c"
        );

        // Window A's arena removes ITS widget 1, naming ITS OWN owner token.
        // This is the first of the two fixes this witness prescribes below —
        // "take the owner as a parameter" — and it is deliberately NOT
        // wrapped in `push_subscription_owner(OWNER_A)`: the removal must be
        // scoped by the owner the CALLER names, not by whatever ambient
        // scope happens to be live (the production drop-handler runs at the
        // top of a tick, outside every paint/layout owner scope, and the
        // ambient cell is itself leak-prone — see `w5`).
        SignalRuntime::unregister_widget_subscriptions(Some(OWNER_A), wid(1));

        // CONTROL: window B's non-colliding widget is untouched.
        let ctl_subs = SignalRuntime::signal_widget_subscriber_count(&s_c);
        SignalRuntime::clear_pending_widget_dirty();
        s_c.set(1);
        let ctl_queue = SignalRuntime::take_pending_widget_dirty();
        assert_eq!(
            ctl_subs, 1,
            "CONTROL ARM BROKE — window B's NON-colliding widget 2 must keep \
             its subscription to s_c after window A removes its widget 1. Got \
             {ctl_subs}. Fix the harness before reading w2's verdict."
        );
        assert!(
            ctl_queue.contains(&(wid(2), FieldTag::PaintOnly)),
            "CONTROL ARM BROKE — writing s_c must still dirty window B's \
             widget 2. Got {ctl_queue:?}."
        );

        // ATTACK: window B's colliding widget 1.
        let subs = SignalRuntime::signal_widget_subscriber_count(&s_b);
        SignalRuntime::clear_pending_widget_dirty();
        s_b.set(1);
        let queue = SignalRuntime::take_pending_widget_dirty();

        assert_eq!(
            subs, 1,
            "LOST UPDATE (subscription). Window B's widget 1 is alive, is \
             painting, and read s_b — but window A removing ITS OWN widget 1 \
             unsubscribed it: `signal_widget_subscriber_count(&s_b)` dropped to \
             {subs}, and the following `s_b.set(1)` produced {queue:?} instead \
             of an entry for widget 1. MECHANISM: the subscription index has no \
             owner/arena dimension — `Graph::widget_to_signals` (graph.rs:209) \
             and `SignalCell::widget_subscribers` (graph.rs:55) are keyed on the \
             bare `WidgetId`, and `SignalRuntime::unregister_widget` \
             (runtime.rs:562-564) does `widget_to_signals.remove(&widget_id)` \
             then retains that id out of EVERY signal it finds there. The graph \
             is one thread-local shared by every per-window runtime, while \
             `WidgetId`s are per-arena — the crate documents the collision \
             itself at runtime.rs:1441-1447 (\"two arenas both start at \
             WidgetId(1)\") and built the whole `SUBSCRIBER_OWNERS` token \
             apparatus around it, but never applied it to this index. CONTROL: \
             window B's NON-colliding widget 2 kept its subscription and its \
             dirty entry ({ctl_queue:?}), so the removal is precisely \
             id-keyed, not blanket. CONSEQUENCE: low `WidgetId`s collide with \
             near-certainty (every arena starts at 1), so closing a dialog or \
             collapsing a panel in one window permanently kills reactivity for \
             the root/toolbar widget of another window — it never repaints \
             again, with no panic and no log. FIX: give the index the owner \
             dimension the owner map already has — key on `(owner, WidgetId)` \
             (or store the minting owner alongside each edge) and have \
             `unregister_widget` remove only the ambient owner's rows."
        );
    });
}

// =========================================================================
// W3 — `forget_subscriber_owner` is owner-BLIND, so one window's widget
//      teardown deletes another window's wake provenance.
// =========================================================================
//
// This isolates the OWNER index from w2's graph-index damage by calling the
// public `SignalRuntime::forget_subscriber_owner` directly — it touches
// `SUBSCRIBER_OWNERS` and nothing else, so the graph edges stay intact and the
// only thing that can move the observable is the owner map.
//
// Its rustdoc (runtime.rs:1272-1280) states the refcount invariant it is trying
// to protect: "A `SignalKey` still held by a SIBLING widget under the same
// owner survives — premature removal would blind that owner to a real write."
// The body honours that WITHIN an owner and violates it ACROSS owners:
//
//     m.retain(|_owner, keys| { keys.retain(|_sig, widgets| {
//         widgets.remove(&widget_id); !widgets.is_empty() }); !keys.is_empty() })
//
// `_owner` was ignored — the widget id was scrubbed from EVERY owner. Because
// ids collide across arenas, "every owner" includes the OTHER window's live
// widget, which is exactly the blinding the doc says must not happen.
//
// FIXED: `forget_subscriber_owner` now takes the owner whose row is being
// retired and returns early on any other owner's row. This test is the standing
// regression pin — restore the owner-blind `retain` and it goes RED.
//
// CONTROL: forgetting a NON-colliding id leaves owner B's wake gate armed.
#[test]
fn w3_owner_provenance_must_survive_a_colliding_widget_removal_under_a_different_owner() {
    on_main(|| {
        const OWNER_A: u64 = 0xA;
        const OWNER_B: u64 = 0xB;

        let s_a = Signal::new(0_i32);
        let s_b = Signal::new(0_i32);
        let s_c = Signal::new(0_i32);

        // A: widget 1 reads s_a. B: widget 1 reads s_b, widget 2 reads s_c.
        {
            let _own = SignalRuntime::push_subscription_owner(OWNER_A);
            let _trk = SignalRuntime::push_widget_tracking(wid(1), FieldTag::PaintOnly);
            let _ = s_a.get();
        }
        {
            let _own = SignalRuntime::push_subscription_owner(OWNER_B);
            {
                let _trk = SignalRuntime::push_widget_tracking(wid(1), FieldTag::PaintOnly);
                let _ = s_b.get();
            }
            {
                let _trk = SignalRuntime::push_widget_tracking(wid(2), FieldTag::PaintOnly);
                let _ = s_c.get();
            }
        }

        SignalRuntime::clear_pending_widget_dirty();
        s_b.set(1);
        assert!(
            SignalRuntime::owner_has_pending_widget_dirty(OWNER_B),
            "SETUP: writing s_b must arm window B's wake gate before the attack"
        );
        SignalRuntime::clear_pending_widget_dirty();

        // Window A's arena forgets ITS widget 1's provenance, naming ITS OWN
        // owner token (the fix this witness prescribes below). Graph edges
        // are untouched by this call — only `SUBSCRIBER_OWNERS` moves.
        SignalRuntime::unregister_widget_subscriptions(Some(OWNER_A), wid(1));

        // CONTROL: forgetting a widget id nobody holds — under a REAL owner,
        // so the scrub genuinely runs and simply finds no row — leaves B
        // armed. (A `None` owner would make this control vacuous: there is
        // no un-attributed partition in `SUBSCRIBER_OWNERS` to scrub.)
        SignalRuntime::unregister_widget_subscriptions(Some(OWNER_A), wid(4242));
        SignalRuntime::clear_pending_widget_dirty();
        s_c.set(1);
        let control_armed = SignalRuntime::owner_has_pending_widget_dirty(OWNER_B);
        SignalRuntime::clear_pending_widget_dirty();

        // ATTACK: is B still woken for its OWN signal and its OWN widget 1?
        s_b.set(2);
        let armed = SignalRuntime::owner_has_pending_widget_dirty(OWNER_B);
        let queue = SignalRuntime::peek_pending_widget_dirty();

        assert!(
            control_armed,
            "CONTROL ARM BROKE — after forgetting an unrelated WidgetId(4242), \
             writing s_c must still arm window B's wake gate. It did not; fix \
             the harness before reading w3's verdict."
        );
        assert!(
            armed,
            "LOST WAKE. Window B's widget 1 is alive, still holds its graph \
             edge to s_b (the pending queue proves it: {queue:?}), and s_b was \
             just written — yet `owner_has_pending_widget_dirty(B)` is false, so \
             `WidgetApp::window_needs_redraw` never schedules window B and the \
             frame is silently dropped. MECHANISM: \
             `SignalRuntime::forget_subscriber_owner` (runtime.rs:1280-1295) \
             scrubs the widget id from EVERY owner — `m.retain(|_owner, keys| \
             ...)` ignores the owner key entirely — and `WidgetId`s collide \
             across per-window arenas by the crate's own account \
             (runtime.rs:1441-1447). So window A tearing down ITS widget 1 \
             deletes window B's `SUBSCRIBER_OWNERS[B][s_b]` refcount entry, and \
             once that set empties the SignalKey and then the whole owner row \
             are dropped. That is precisely the failure the function's own \
             rustdoc promises not to commit — \"premature removal would blind \
             that owner to a real write\" (runtime.rs:1277-1279) — it just \
             checks for siblings under the same owner and never for the same id \
             under a different owner. CONTROL: forgetting a non-colliding id \
             (4242) left B's gate armed, so the scrub is genuinely id-keyed. \
             CONSEQUENCE: worse than w2's lost subscription because it is \
             invisible even to the dirty queue — the entry IS queued, the \
             widget IS marked, and the window simply never wakes to consume it; \
             the UI freezes on stale content until some unrelated event forces a \
             frame. FIX: take the owner as a parameter (or read the ambient \
             `CURRENT_SUBSCRIPTION_OWNER`, which this test supplies) and scrub \
             only that owner's row; `unregister_widget_subscriptions` \
             (runtime.rs:836) is the single production caller and already runs \
             inside the removing window's context."
        );
    });
}

// =========================================================================
// W4 — owner provenance outlives the SIGNAL CELL it indexes: a widget with
//      zero live subscriptions stays "owned" forever.
// =========================================================================
//
// `unregister_widget_subscriptions`' rustdoc (runtime.rs:824-835) says the two
// indices "are kept in lockstep here so a single 'widget removed' call clears
// BOTH the graph subscription edges AND the owner provenance". That covers
// WIDGET death. It does not cover SIGNAL death, and under V2 signal death is
// the common case: every `for_each` / `dynamic` row mints per-item signals that
// are reclaimed by the graveyard on the next diff.
//
// When the last handle drops, `graph::dispose_signal_cell` runs a four-part
// scrub (graph.rs:1152-1224). Step (3) removes the dying key from every
// subscribing widget's `widget_to_signals` row — correct, and pinned by `g3`.
// There is no step (5): nothing removes that key from
// `SUBSCRIBER_OWNERS[owner][key]`, whose only shrink path in the entire crate
// is `forget_subscriber_owner`, and that is keyed on WIDGETS, not signals.
//
// So the owner map is left holding a dead `SignalKey` mapped to a live widget,
// forever. Two consequences: `widget_owned_by_other` keeps claiming a widget
// whose subscription count is zero (asserted below), and the map grows by one
// dead key per reclaimed signal for the life of the process.
//
// TWO CONTROLS in-test: (a) while the signal is ALIVE the predicate correctly
// reports ownership, and (b) removing the WIDGET through the supported path
// correctly clears it — so the scrub demonstrably works, just never on this
// trigger.

// =========================================================================
// W5 — the ambient owner is a stashed-`prev` Cell, not a stack: a non-LIFO
//      release leaves it pointing at a window that is not painting.
// =========================================================================
//
// `SubscriptionOwnerGuard`'s rustdoc (runtime.rs:1524-1528) claims nested owner
// scopes "compose correctly on every exit path, including panic-unwind".
// Panic-unwind is fine (pinned by `g5`). Non-LIFO release is not:
//
//     enter(A): prev = None,    CURRENT = Some(A)
//     enter(B): prev = Some(A), CURRENT = Some(B)
//     drop(gA): CURRENT = None        <- gA restores ITS prev
//     drop(gB): CURRENT = Some(A)     <- gB restores ITS prev, resurrecting A
//
// Every guard has been dropped and the ambient owner is still `Some(A)`. Note
// the contrast with `WIDGET_TRACKING_STACK`, which is a real `Vec` whose guard
// pops and even `debug_assert`s on underflow (runtime.rs:1508-1522); the owner
// cell has no stack, no assert, and `SubscriptionOwnerGuard` is not even
// `#[must_use]` (its sibling `WakeWindowScope` is), so `push_subscription_owner(id);`
// as a bare statement also compiles into an instantly-dropped no-op scope.
//
// The observable used here is the one that matters for a GUI: with NO pass
// active, `mark_pending_paint()` is documented (runtime.rs:395-399) to raise
// `PENDING_PAINT_GLOBAL_BROADCAST` — the conservative wake-all — precisely
// because an unattributable mark must not be pinned to one window. A leaked
// ambient owner turns that wake-all into a wake-one.
//
// CONTROL: the identical scope pair released in LIFO order leaves no ambient
// owner and the broadcast is raised, so every window sees the owed paint.
#[test]
fn w5_ambient_owner_must_clear_once_every_owner_guard_is_dropped() {
    on_main(|| {
        const OWNER_A: u64 = 0x1A;
        const OWNER_B: u64 = 0x1B;
        const UNRELATED_WINDOW: u64 = 0xDEAD;

        // ---- CONTROL: LIFO release. ----
        {
            let g_a = SignalRuntime::push_subscription_owner(OWNER_A);
            let g_b = SignalRuntime::push_subscription_owner(OWNER_B);
            drop(g_b);
            drop(g_a);
        }
        SignalRuntime::mark_pending_paint();
        let lifo_broadcast = SignalRuntime::owner_has_pending_paint(UNRELATED_WINDOW);
        SignalRuntime::flush(); // clears PENDING_PAINT_OWNERS + the broadcast

        // ---- ATTACK: the same two scopes released in the other order. ----
        {
            let g_a = SignalRuntime::push_subscription_owner(OWNER_A);
            let g_b = SignalRuntime::push_subscription_owner(OWNER_B);
            drop(g_a);
            drop(g_b);
        }
        SignalRuntime::mark_pending_paint();
        let nonlifo_broadcast = SignalRuntime::owner_has_pending_paint(UNRELATED_WINDOW);
        let leaked_owner_sees = SignalRuntime::owner_has_pending_paint(OWNER_A);

        assert!(
            lifo_broadcast,
            "CONTROL ARM BROKE — after a LIFO release of both owner scopes, a \
             bare `mark_pending_paint()` must raise the global broadcast so \
             every window sees the owed paint. It did not; fix the harness \
             before reading w5's verdict."
        );
        assert!(
            nonlifo_broadcast,
            "LEAKED AMBIENT OWNER → LOST WAKE. Both owner guards have been \
             dropped, so no window is painting and \
             `SignalRuntime::mark_pending_paint()` must fall into its \
             unattributable branch and raise `PENDING_PAINT_GLOBAL_BROADCAST` \
             (runtime.rs:395-399, 416-424) — the wake-all every other window \
             depends on. Instead `owner_has_pending_paint(UNRELATED_WINDOW)` is \
             {nonlifo_broadcast} while `owner_has_pending_paint(OWNER_A)` is \
             {leaked_owner_sees}: the owed paint was silently attributed to a \
             window that is not in a pass. MECHANISM: the ambient owner is a \
             single `Cell<Option<u64>>` (`CURRENT_SUBSCRIPTION_OWNER`, \
             runtime.rs:1426) that each guard `replace`s while stashing the \
             previous value (runtime.rs:1153, 1572) and blindly `set`s back on \
             `Drop` (runtime.rs:1537, 1579). That is only correct for LIFO \
             releases; drop the OUTER guard first and the inner guard's `Drop` \
             RESURRECTS the outer owner after every scope has ended, \
             permanently. Contrast `WIDGET_TRACKING_STACK`, which is a real \
             stack whose guard pops and `debug_assert`s on underflow \
             (runtime.rs:1508-1522). CONTROL: the identical pair released LIFO \
             cleared correctly ({lifo_broadcast}). CONSEQUENCE: from the first \
             non-LIFO release onward every unattributable paint mark in the \
             process wakes exactly one — wrong — window, and every widget read \
             outside a pass is filed under that dead owner in \
             `SUBSCRIBER_OWNERS` (runtime.rs:1621-1628), corrupting the \
             collision filter too. It is reachable without any 'holding it \
             wrong' exotica: guards parked in a `Vec` and removed from the \
             front, a guard moved into a struct dropped in field order, or an \
             explicit `drop(outer)` before an inner scope ends. FIX: make the \
             owner scope a stack like the tracking stack (push on enter, pop on \
             drop, `debug_assert` on underflow) instead of a stashed-`prev` \
             Cell; and add `#[must_use]` to `SubscriptionOwnerGuard` so \
             `push_subscription_owner(id);` as a bare statement — today an \
             instantly-dropped no-op scope — is a warning."
        );
    });
}

// =========================================================================
// GREEN PINS — attacks that FAILED. Keep them: they are regression pins and
// the evidence the surface was genuinely worked over.
// =========================================================================

// G1 — the plain subscribe→unregister round trip is genuinely two-way
// symmetric, and the removal is idempotent. Attacks tried: two FieldTags on one
// signal (the documented asymmetric column: widget side 2, signal side 1),
// double unregister, unregister of a never-registered id, and re-subscribing
// the SAME id afterwards (a stale-row / one-sided-edge hunt). All held: after
// re-subscription the write propagates exactly once, so no ghost row survived
// the removal.
#[test]
fn g1_subscribe_unregister_round_trip_is_symmetric_and_idempotent() {
    on_main(|| {
        let s = Signal::new(0_i32);
        let w = wid(51);
        SignalRuntime::subscribe_widget(w, &s, FieldTag::PaintOnly);
        SignalRuntime::subscribe_widget(w, &s, FieldTag::LayoutAffecting);
        assert_eq!(
            SignalRuntime::widget_subscription_count(w),
            2,
            "two distinct FieldTags must be two widget-side edges (P3.6 Dec. 2)"
        );
        assert_eq!(
            SignalRuntime::signal_widget_subscriber_count(&s),
            1,
            "the signal side dedups on WidgetId alone (asymmetric column)"
        );

        SignalRuntime::unregister_widget_subscriptions(None, w);
        SignalRuntime::unregister_widget_subscriptions(None, w); // double
        SignalRuntime::unregister_widget_subscriptions(None, wid(9_999)); // never seen
        assert_eq!(SignalRuntime::widget_subscription_count(w), 0);
        assert_eq!(SignalRuntime::signal_widget_subscriber_count(&s), 0);
        assert!(SignalRuntime::widget_signal_field_tags(w, &s).is_empty());

        // Re-subscribe the same id: a surviving ghost row would show up as a
        // duplicate entry or a count of 2.
        SignalRuntime::subscribe_widget(w, &s, FieldTag::PaintOnly);
        SignalRuntime::clear_pending_widget_dirty();
        s.set(3);
        assert_eq!(
            SignalRuntime::take_pending_widget_dirty(),
            vec![(w, FieldTag::PaintOnly)],
            "a re-subscribed widget must produce exactly one entry — a ghost \
             row left behind by the unregister would duplicate it"
        );
        assert_eq!(SignalRuntime::widget_subscription_count(w), 1);
        assert_eq!(SignalRuntime::signal_widget_subscriber_count(&s), 1);
        SignalRuntime::unregister_widget_subscriptions(None, w);
    });
}

// G2 — unregistering a widget from INSIDE an effect body, i.e. in the middle
// of `flush_graph`, does not hit a re-entrant `RefCell` borrow. This was a
// live hypothesis: `unregister_widget` takes `graph.borrow_mut()`
// (runtime.rs:563) and wave 2 found payload `Clone`/`PartialEq` dying on bare
// `RefCell` panics in exactly this position. It held — the flush's
// defer-user-code discipline means no graph borrow is live while an effect body
// runs, so both index sides are scrubbed cleanly mid-flush.
#[test]
fn g2_unregister_from_inside_an_effect_body_mid_flush_is_safe() {
    on_main(|| {
        let trigger = Signal::new(0_i32);
        let watched = Signal::new(0_i32);
        SignalRuntime::subscribe_widget(wid(31), &watched, FieldTag::PaintOnly);
        let handle = {
            let trigger = trigger.clone();
            guarded_effect(move || {
                let _ = trigger.get();
                SignalRuntime::unregister_widget_subscriptions(None, wid(31));
            })
        };

        let panic_msg = catch_msg(|| {
            trigger.set(1);
            SignalRuntime::flush();
        });
        assert!(
            panic_msg.is_none(),
            "unregistering a widget from inside an effect body must not \
             re-enter the graph borrow; got panic {panic_msg:?}"
        );
        assert_eq!(
            SignalRuntime::widget_subscription_count(wid(31)),
            0,
            "the widget-side row must be gone after the mid-flush unregister"
        );
        assert_eq!(
            SignalRuntime::signal_widget_subscriber_count(&watched),
            0,
            "the signal-side row must be gone too — no one-sided edge"
        );
        drop(handle);
    });
}

// G3 — cell reclaim DOES scrub the widget-side reverse edges. Attack: subscribe
// a widget to a signal, drop the last handle, drain the graveyard, then probe
// the widget side for a dangling edge to the dead key (which would inflate
// `widget_subscription_count` forever and, worse, be walked by a later
// `unregister_widget`). `dispose_signal_cell` step (3) (graph.rs:1216-1220)
// handles it. This is the control that makes w4's divergence undeniable: the
// GRAPH index scrubs on signal death, the OWNER index does not.
#[test]
fn g3_reclaimed_signal_scrubs_its_widget_side_edges() {
    on_main(|| {
        let base = settled();
        let w = wid(61);
        {
            let s = Signal::new(0_i32);
            SignalRuntime::subscribe_widget(w, &s, FieldTag::PaintOnly);
            SignalRuntime::subscribe_widget(w, &s, FieldTag::LayoutAffecting);
            assert_eq!(SignalRuntime::widget_subscription_count(w), 2);
        }
        let after = settled();
        assert_eq!(
            after, base,
            "the cell must actually be reclaimed (baseline {base:?}, {after:?})"
        );
        assert_eq!(
            SignalRuntime::widget_subscription_count(w),
            0,
            "both widget-side edges to the reclaimed cell must be scrubbed"
        );
        // And the now-empty widget must still be safely unregisterable.
        SignalRuntime::unregister_widget_subscriptions(None, w);
        assert_eq!(SignalRuntime::widget_subscription_count(w), 0);
    });
}

// G4 — slotmap versioning defeats the stale-key-after-slot-reuse wake attack.
// w4 leaves a dead `SignalKey` in `SUBSCRIBER_OWNERS` forever; the natural
// escalation is to make a NEW signal land in the recycled slot and see whether
// the dead owner is falsely woken by the new signal's write (which would turn
// w4's leak into a cross-window false wake). It does not: `SignalKey` carries a
// version, so the reused slot yields a different key and the intersection in
// `owner_has_pending_widget_dirty` (runtime.rs:1184-1190) misses. Pinned so a
// future move to an unversioned key type cannot land silently.
#[test]
fn g4_slot_reuse_after_reclaim_cannot_resurrect_a_dead_owners_wake() {
    on_main(|| {
        const DEAD_OWNER: u64 = 0xD0;
        const LIVE_OWNER: u64 = 0x11;
        let base = settled();
        {
            let s = Signal::new(0_i32);
            let _own = SignalRuntime::push_subscription_owner(DEAD_OWNER);
            let _trk = SignalRuntime::push_widget_tracking(wid(71), FieldTag::PaintOnly);
            let _ = s.get();
        }
        assert_eq!(settled(), base, "the first cell must be reclaimed");

        // A fresh signal — very likely reusing the just-freed slot.
        let s2 = Signal::new(0_i32);
        {
            let _own = SignalRuntime::push_subscription_owner(LIVE_OWNER);
            let _trk = SignalRuntime::push_widget_tracking(wid(72), FieldTag::PaintOnly);
            let _ = s2.get();
        }
        SignalRuntime::clear_pending_widget_dirty();
        s2.set(1);
        assert!(
            SignalRuntime::owner_has_pending_widget_dirty(LIVE_OWNER),
            "the genuine subscriber's window must be woken"
        );
        assert!(
            !SignalRuntime::owner_has_pending_widget_dirty(DEAD_OWNER),
            "a stale SignalKey from a reclaimed cell must NOT match the new \
             cell that reused its slot — slotmap versioning is what stops the \
             w4 provenance leak from becoming a cross-window false wake"
        );
        SignalRuntime::clear_pending_widget_dirty();
    });
}

// G5 — panic-unwinding out of a widget body leaves BOTH the tracking stack and
// the ambient owner correct. Attack: panic inside a `push_widget_tracking`
// scope nested inside a `push_subscription_owner` scope, then check that (a)
// `current_widget_tracking()` is back to the outer frame, and (b) the owner
// scope still attributes marks to itself and releases cleanly afterwards. Both
// held: `WidgetTrackingGuard::drop` pops on unwind and the owner guard restores
// on unwind. (This is the exit path w5's non-LIFO attack is NOT.)
#[test]
fn g5_panic_unwinding_out_of_a_widget_body_restores_tracking_and_owner() {
    on_main(|| {
        const OWNER: u64 = 0x5150;
        const OTHER_WINDOW: u64 = 0x5151;
        assert!(
            SignalRuntime::current_widget_tracking().is_none(),
            "SETUP: the tracking stack must start empty"
        );
        {
            let _own = SignalRuntime::push_subscription_owner(OWNER);
            let _outer = SignalRuntime::push_widget_tracking(wid(81), FieldTag::PaintOnly);

            let msg = catch_msg(|| {
                let _inner =
                    SignalRuntime::push_widget_tracking(wid(82), FieldTag::LayoutAffecting);
                let s = Signal::new(0_i32);
                let _ = s.get();
                panic!("adversarial unwind from a widget body");
            });
            assert!(msg.is_some(), "SETUP: the widget body must have panicked");
            assert_eq!(
                SignalRuntime::current_widget_tracking(),
                Some((wid(81), FieldTag::PaintOnly)),
                "the inner guard must pop on unwind, restoring the outer frame"
            );

            // The owner scope survived the unwind and still attributes to
            // itself only.
            SignalRuntime::mark_pending_paint();
            assert!(SignalRuntime::owner_has_pending_paint(OWNER));
            assert!(
                !SignalRuntime::owner_has_pending_paint(OTHER_WINDOW),
                "an attributed mark must not raise the wake-all broadcast"
            );
            SignalRuntime::flush();
        }
        assert!(
            SignalRuntime::current_widget_tracking().is_none(),
            "the outer tracking guard must pop on normal exit"
        );
        SignalRuntime::mark_pending_paint();
        assert!(
            SignalRuntime::owner_has_pending_paint(OTHER_WINDOW),
            "with the owner scope released, an unattributable mark must raise \
             the global broadcast again"
        );
        SignalRuntime::flush();
    });
}

// G6 — the dirty queue and its `SignalKey` provenance really are cleared in
// lockstep. Attack: arm an owner's wake gate, then clear only the queue and see
// whether the gate stays armed on stale provenance (which would busy-spin the
// window forever — the "permanently dirty" outcome). Both
// `clear_pending_widget_dirty` (runtime.rs:981-990) and
// `take_pending_widget_dirty` (runtime.rs:951-959) clear `PENDING_SIGNAL_KEYS`
// first, so the gate disarms with the queue.
#[test]
fn g6_clear_pending_widget_dirty_clears_the_signal_key_provenance_in_lockstep() {
    on_main(|| {
        const OWNER: u64 = 0x606;
        let s = Signal::new(0_i32);
        {
            let _own = SignalRuntime::push_subscription_owner(OWNER);
            let _trk = SignalRuntime::push_widget_tracking(wid(91), FieldTag::PaintOnly);
            let _ = s.get();
        }
        SignalRuntime::clear_pending_widget_dirty();

        s.set(1);
        assert!(
            SignalRuntime::owner_has_pending_widget_dirty(OWNER),
            "SETUP: the write must arm the owner's wake gate"
        );
        SignalRuntime::clear_pending_widget_dirty();
        assert!(
            SignalRuntime::peek_pending_widget_dirty().is_empty(),
            "the queue must be empty after the clear"
        );
        assert!(
            !SignalRuntime::owner_has_pending_widget_dirty(OWNER),
            "the SignalKey provenance must clear WITH the queue — a survivor \
             would keep the window owing a frame forever (busy-spin)"
        );

        // Same check for the drain-taking variant.
        s.set(2);
        assert!(SignalRuntime::owner_has_pending_widget_dirty(OWNER));
        let taken = SignalRuntime::take_pending_widget_dirty();
        assert_eq!(taken, vec![(wid(91), FieldTag::PaintOnly)]);
        assert!(
            !SignalRuntime::owner_has_pending_widget_dirty(OWNER),
            "`take_pending_widget_dirty` must clear the provenance too"
        );
    });
}

// =========================================================================
// G7 — the owner-precise FieldTag accessor answers a question the id-only
//      one provably cannot: WHICH tag does *this window's* widget hold?
// =========================================================================
//
// The `w2`/`w3` fix keys the widget index on `(owner, WidgetId)` precisely
// because `WidgetId` collides across windows. That widening left the id-only
// introspection accessors — `widget_subscription_count`,
// `widget_signal_field_tags` — summing across owners, which their own rustdoc
// now says out loud. For a colliding id that sum is not merely imprecise, it
// is UNREADABLE: two windows' rows concatenate into one `Vec<FieldTag>` with
// nothing in it to say which entry came from where.
//
// This pins the owner-precise accessor as the thing that closes that gap, in
// the shape a cross-window consumer actually uses it:
//
//   (a) window A's widget 1 reads `s` from paint() AND layout(); window B's
//       COLLIDING widget 1 reads the same `s` from paint() only. Each owner's
//       tag set must come back exactly, and separately.
//   (b) the id-only sibling must return the CONCATENATION — the arm that
//       proves (a) is load-bearing rather than a restatement. If the two
//       accessors ever agree here, the owner column has stopped doing
//       anything and this test is the alarm.
//   (c) after A's window tears its widget 1 down, B's tag set must survive
//       intact — the `w2` lost-repaint defect asked in tag terms.
#[test]
fn g7_owner_precise_field_tags_separate_two_windows_colliding_widget_ids() {
    on_main(|| {
        const A: u64 = 0x0A7;
        const B: u64 = 0x0B7;
        let s = Signal::new(0_i32);

        // Window A's widget 1: a paint() read AND a layout() read of `s`.
        {
            let _own = SignalRuntime::push_subscription_owner(A);
            {
                let _trk = SignalRuntime::push_widget_tracking(wid(1), FieldTag::PaintOnly);
                let _ = s.get();
            }
            {
                let _trk = SignalRuntime::push_widget_tracking(wid(1), FieldTag::LayoutAffecting);
                let _ = s.get();
            }
        }
        // Window B's widget 1 — a DIFFERENT widget in a different arena that
        // was handed the same raw id — reads `s` from paint() only.
        {
            let _own = SignalRuntime::push_subscription_owner(B);
            let _trk = SignalRuntime::push_widget_tracking(wid(1), FieldTag::PaintOnly);
            let _ = s.get();
        }

        // ---- (a) each owner's row, read back exactly. ---------------------
        let a_tags = SignalRuntime::widget_signal_field_tags_for(Some(A), wid(1), &s);
        let b_tags = SignalRuntime::widget_signal_field_tags_for(Some(B), wid(1), &s);
        assert_eq!(
            a_tags.len(),
            2,
            "A's widget 1 read `s` from two bodies, so it holds two edges; got {a_tags:?}"
        );
        assert!(
            a_tags.contains(&FieldTag::PaintOnly) && a_tags.contains(&FieldTag::LayoutAffecting),
            "A's two edges must be one PaintOnly + one LayoutAffecting; got {a_tags:?}"
        );
        assert_eq!(
            b_tags,
            vec![FieldTag::PaintOnly],
            "B's colliding widget 1 read `s` from paint() ONLY — its row must \
             not inherit A's LayoutAffecting edge"
        );

        // An owner that registered nothing has no row at all.
        assert!(
            SignalRuntime::widget_signal_field_tags_for(Some(0xDEAD), wid(1), &s).is_empty(),
            "an owner with no edge to this signal must read back empty, not \
             fall through to another window's row"
        );

        // ---- (b) the id-only sibling CANNOT answer this. ------------------
        let blind = SignalRuntime::widget_signal_field_tags(wid(1), &s);
        assert_eq!(
            blind.len(),
            3,
            "the id-only accessor sums across owners by contract, so the two \
             windows' rows concatenate to 3 entries; got {blind:?}"
        );
        assert!(
            blind.len() > b_tags.len(),
            "LOAD-BEARING: if the id-only accessor ever became owner-precise \
             too, `widget_signal_field_tags_for` would be redundant and this \
             assertion is the notice to re-adjudicate it"
        );

        // ---- (c) A's teardown must not disturb B's tag set. ---------------
        SignalRuntime::unregister_widget_subscriptions(Some(A), wid(1));
        assert!(
            SignalRuntime::widget_signal_field_tags_for(Some(A), wid(1), &s).is_empty(),
            "A's row must be gone — the removal did fire"
        );
        assert_eq!(
            SignalRuntime::widget_signal_field_tags_for(Some(B), wid(1), &s),
            vec![FieldTag::PaintOnly],
            "the `w2` defect in tag terms: A's teardown must leave B's live \
             widget 1 holding its paint edge to `s`"
        );

        SignalRuntime::unregister_widget_subscriptions(Some(B), wid(1));
        assert!(
            SignalRuntime::widget_signal_field_tags(wid(1), &s).is_empty(),
            "both owners removed — nothing may be stranded in either index"
        );
    });
}
