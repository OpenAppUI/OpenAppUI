//! BT-3 — `seam_graph_subscribe_widget_idempotent_on_full_tuple`
//! (P3.6 / SA78).
//!
//! **Producer:** Direct calls to
//! [`openapp_signals::SignalRuntime::subscribe_widget`] (the Q40
//! trampoline, post-P3.6 signature widening).
//! **Consumer:** [`openapp_signals::SignalRuntime::widget_subscription_count`]
//! + [`openapp_signals::SignalRuntime::signal_widget_subscriber_count`].
//!
//! **Assertion (4 sub-cases):**
//!
//! - (a) Register `(W, S, PaintOnly)` once → `widget_subscription_count(W)
//!       == 1` AND `signal_widget_subscriber_count(s) == 1`.
//! - (b) Register `(W, S, PaintOnly)` AGAIN (idempotent on the full
//!   triple) → both counts unchanged (1 / 1).
//! - (c) Register `(W, S, LayoutAffecting)` (distinct tag, same widget
//!   + signal) → `widget_subscription_count(W) == 2` (two edges) AND
//!   `signal_widget_subscriber_count(s) == 1` (widget appears once on
//!   the signal side regardless of edge count).
//! - (d) Register `(W, S, LayoutAffecting)` AGAIN → lengths unchanged
//!   (still 2 / 1).
//!
//! **Mutation-resistance pin.** Revert SD-4's full-tuple check `|s, t|
//! *s == sig && *t == tag` back to `|s, _| *s == sig` (i.e., drop the
//! tag from the dedup); sub-case (c) FAILS because the second tag is
//! silently treated as a duplicate of the first.
//!
//! Per P3.6 Decision 2: a widget that reads the same signal from BOTH
//! `paint()` and `layout()` MUST register two distinct edges in the
//! widget-side index. The propagation logic in P3.7 (union-by-strongest
//! per ARCH §12.3:4297–4307) depends on seeing BOTH edges.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn seam_graph_subscribe_widget_idempotent_on_full_tuple() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(0_i32);
            let w = WidgetId::from_raw(NonZeroU64::new(0xDEAD_BEEF).unwrap());

            // ── Sub-case (a): first registration of (W, S, PaintOnly).
            SignalRuntime::subscribe_widget(w, &s, FieldTag::PaintOnly);
            assert_eq!(
                SignalRuntime::widget_subscription_count(w),
                1,
                "BT-3(a): first (W,S,PaintOnly) registration must produce \
                 one edge."
            );
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                1,
                "BT-3(a): signal-side subscriber list must have W once."
            );

            // ── Sub-case (b): SAME triple again → idempotent.
            SignalRuntime::subscribe_widget(w, &s, FieldTag::PaintOnly);
            assert_eq!(
                SignalRuntime::widget_subscription_count(w),
                1,
                "BT-3(b): re-registering the EXACT same (W,S,tag) triple \
                 must be a no-op (full-tuple dedup). \
                 Mutation-resistance: if SD-4's `widget_entries.iter().any(...)` \
                 check is dropped, the second push will append a duplicate \
                 → count = 2."
            );
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                1,
                "BT-3(b): signal-side subscriber count unchanged on \
                 idempotent re-registration."
            );

            // ── Sub-case (c): SAME (W, S) but a DIFFERENT tag.
            //    This is the load-bearing distinguishing case — it
            //    pins that `(W, S, PaintOnly)` and `(W, S, LayoutAffecting)`
            //    are TWO distinct edges, not one.
            SignalRuntime::subscribe_widget(w, &s, FieldTag::LayoutAffecting);
            assert_eq!(
                SignalRuntime::widget_subscription_count(w),
                2,
                "BT-3(c): registering (W,S,LayoutAffecting) on top of \
                 an existing (W,S,PaintOnly) edge MUST produce a SECOND \
                 distinct edge (not silently dedup'd). \
                 Mutation-resistance (LOAD-BEARING): if SD-4's dedup \
                 short-circuits on `*s == sig` ignoring `*t == tag`, \
                 this assertion FAILS — count stays at 1 because the \
                 second tag is treated as redundant."
            );
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                1,
                "BT-3(c): signal-side subscriber count STILL 1 — widget \
                 appears once on the signal-side list regardless of \
                 how many tags it has (asymmetric column shape, per \
                 P3.6 Decision 2)."
            );

            // ── Sub-case (d): RE-register (W, S, LayoutAffecting) →
            //    idempotent (full-tuple match with the existing edge).
            SignalRuntime::subscribe_widget(w, &s, FieldTag::LayoutAffecting);
            assert_eq!(
                SignalRuntime::widget_subscription_count(w),
                2,
                "BT-3(d): re-registering an existing tagged edge must be \
                 a no-op."
            );
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                1,
                "BT-3(d): signal-side count unchanged."
            );

            // ── Sub-case (e): INV9 unregister-leak witness (ARCH §4.3
            //    L1615-1620 auto-unregister).
            //
            //    Pre-rewrite this test called `unregister_widget_
            //    subscriptions(w)` purely as cleanup with NO assertion
            //    afterward, so the INV9 perturbation (skip the signal-
            //    side `cell.widget_subscribers.retain(...)` in
            //    `unregister_widget`, runtime.rs:231-235) left every
            //    sub-case (a)-(d) GREEN. This phase observes BOTH sides
            //    of the bidirectional index after unregister.
            //
            //    Capture the signal-side baseline (still 1) BEFORE the
            //    unregister, then assert both indices drop to zero.
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                1,
                "BT-3(e): pre-unregister signal-side baseline must be 1 \
                 (W is on s's widget_subscribers list)."
            );
            SignalRuntime::unregister_widget_subscriptions(None, w);
            assert_eq!(
                SignalRuntime::widget_subscription_count(w),
                0,
                "BT-3(e) INV9: widget-side index (widget_to_signals[W]) \
                 must be cleared on unregister."
            );
            assert_eq!(
                SignalRuntime::signal_widget_subscriber_count(&s),
                0,
                "BT-3(e) INV9 (LOAD-BEARING): unregister MUST drop W from \
                 the SIGNAL-SIDE widget_subscribers list too. The \
                 perturbation that skips `cell.widget_subscribers.retain` \
                 in `unregister_widget` (runtime.rs:231-235) leaves this \
                 at 1 — the monotonic subscriber-list leak ARCH §4.3 \
                 L1615-1620 closes. The widget-side assertion above stays \
                 GREEN under that perturbation, so this signal-side check \
                 is the one that catches the leak."
            );
        });
    });
}
