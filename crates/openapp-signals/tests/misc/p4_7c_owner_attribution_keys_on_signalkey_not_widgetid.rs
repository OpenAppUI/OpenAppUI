//! **P4.7c — owner→subscription attribution must key on `SignalKey`, NOT
//! `WidgetId`.** INTENTIONAL RED at HEAD.
//!
//! EXPECTED TO FAIL until the flameflood SignalKey re-key lands (AP#18).
//!
//! # The invariant this pins (at the layer that owns it)
//!
//! `SignalRuntime::owner_has_pending_widget_dirty(owner)`
//! (`crates/openapp-signals/src/runtime.rs`) decides whether `owner` (a
//! window) owes a frame because a signal it genuinely subscribed was just
//! written. Per-window arenas BOTH number `WidgetId`s from 1, so a
//! `WidgetId` is NOT a process-unique key: window A's reactive leaf and
//! window B's reactive leaf can both be `WidgetId(1)` while subscribing
//! ENTIRELY DIFFERENT signals.
//!
//! `SignalKey` IS process-unique — `Graph::signals` is ONE
//! `SlotMap<SignalKey, _>` per process (`graph.rs`). So owner attribution
//! must be keyed on the `SignalKey` each owner subscribed, never on the
//! colliding `WidgetId`.
//!
//! # The gap (HEAD)
//!
//! Pre-fix `SUBSCRIBER_OWNERS` is `HashMap<owner, HashSet<WidgetId>>` and
//! `owner_has_pending_widget_dirty` tests
//! `pending.iter().any(|(widget_id, _)| owner_set.contains(widget_id))`.
//! When owner A and owner B both registered `WidgetId(1)` (for DIFFERENT
//! signals), a write to owner B's signal pushes `(WidgetId(1), tag)` onto
//! the pending queue — and because A's set ALSO contains `WidgetId(1)`,
//! `owner_has_pending_widget_dirty(A)` wrongly returns `true`. That is the
//! exact cross-window spurious wake the flameflood bug exhibits live (a
//! DevTools-only `Signal::set` wakes the inspected MAIN window).
//!
//! # The two arms (band-aid-immune: a record-side filter cannot fake the
//!   SOURCE fact that A never subscribed B's signal)
//!
//! Register `WidgetId(1)` under owner A while reading signal `sa`, and
//! `WidgetId(1)` under owner B while reading signal `sb` (`sa != sb`).
//! Write `sb` (owner B's signal). Then:
//!
//! - **(A) NO SPURIOUS ATTRIBUTION.** `owner_has_pending_widget_dirty(A)`
//!   must be `false` — A subscribed only `sa`, which was NOT written, so A
//!   owes no frame even though the pending queue's colliding `WidgetId(1)`
//!   appears in A's (WidgetId-keyed, pre-fix) set.
//! - **(B) TRUE ATTRIBUTION INTACT.** `owner_has_pending_widget_dirty(B)`
//!   must be `true` — B genuinely subscribed `sb`, which WAS written, so B
//!   legitimately owes a frame. The fix must not over-correct into never
//!   attributing.
//!
//! RED at HEAD because the WidgetId-keyed `set.contains(widget_id)` makes
//! arm (A) `true`. GREEN after the SignalKey re-key: A's owner set holds
//! `sa`'s `SignalKey` (not written) so A is `false`; B's owner set holds
//! `sb`'s `SignalKey` (written, in `PENDING_SIGNAL_KEYS`) so B is `true`.
//!
//! AP#18: reverting the SignalKey re-key re-REDs this witness.
//!
//! DO NOT `#[ignore]` or delete this test — it is the unit-layer ship-gate
//! for the owner-attribution invariant the cross-window devtools redx
//! exercises end-to-end.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};

// ── Singleton main-thread worker (P1.1 thread-affinity routing) ───────
// The signals runtime is main-thread-pinned (`assert_main_thread`), and a
// fresh cargo test thread is NOT the captured main thread. Route every
// runtime touch through one persistent worker so all calls share one
// "main" thread and the thread-local runtime / queues are consistent.

use openapp_test_worker::on_main;

/// `WidgetId(1)` — the colliding id both per-window arenas mint first.
fn widget_one() -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(1).expect("1 is non-zero"))
}

/// Register `WidgetId(1)` as a `PaintOnly` subscriber of `signal` under
/// `owner`'s scope, exactly as the production read-tracking pipeline does:
/// `push_subscription_owner(owner)` + `push_widget_tracking(id,
/// PaintOnly)` around a real `signal.get()` (which routes through
/// `record_widget_read`, the auto-subscribe-on-read hook). This is the
/// SAME subscription path a window's `paint_subtree` drives, not a
/// test-only backdoor — so the witness pins the production wiring.
fn subscribe_widget_one_under_owner<T: Clone + 'static>(owner: u64, signal: &Signal<T>) {
    let _owner_guard = SignalRuntime::push_subscription_owner(owner);
    let _track_guard = SignalRuntime::push_widget_tracking(widget_one(), FieldTag::PaintOnly);
    let _ = signal.get();
}

// ════════════════════════════════════════════════════════════════════════
//  The witness.
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD.** Two owners A and B each register the SAME colliding
/// `WidgetId(1)` for DIFFERENT signals; writing owner B's signal must
/// attribute the pending frame to B alone — `owner_has_pending_widget_dirty(A)
/// == false` AND `(B) == true`.
#[test]
fn owner_attribution_keys_on_signalkey_not_widgetid() {
    on_main(|| {
        // Root scope keeps both signals alive for the test body.
        let _scope = SignalScope::new();

        const OWNER_A: u64 = 1; // mirrors WindowId::MAIN.raw().get()
        const OWNER_B: u64 = 2; // mirrors a second window's id

        // Two DISTINCT signals (distinct `SignalKey`s), each subscribed by
        // the SAME colliding `WidgetId(1)` but under a DIFFERENT owner.
        let sa: Signal<i32> = Signal::new(0); // owner A reads this one
        let sb: Signal<i32> = Signal::new(0); // owner B reads this one

        subscribe_widget_one_under_owner(OWNER_A, &sa);
        subscribe_widget_one_under_owner(OWNER_B, &sb);

        // Clean pre-state: nothing pending, neither owner owes a frame.
        SignalRuntime::clear_pending_widget_dirty();
        let pre_a = SignalRuntime::owner_has_pending_widget_dirty(OWNER_A);
        let pre_b = SignalRuntime::owner_has_pending_widget_dirty(OWNER_B);
        eprintln!("WITNESS pre-write: owner_has_pending(A)={pre_a} owner_has_pending(B)={pre_b}");
        assert!(
            !pre_a && !pre_b,
            "[setup] before any write, neither owner may owe a frame \
             (A={pre_a}, B={pre_b})"
        );

        // Write owner B's signal ONLY. This drives
        // `propagate_signal_write_to_widget_dirty(sb)` → pushes
        // `(WidgetId(1), PaintOnly)` onto PENDING_WIDGET_DIRTY (WidgetId(1)
        // is sb's only subscriber) and (post-fix) records sb's SignalKey
        // into PENDING_SIGNAL_KEYS.
        sb.set(1);

        let attributed_a = SignalRuntime::owner_has_pending_widget_dirty(OWNER_A);
        let attributed_b = SignalRuntime::owner_has_pending_widget_dirty(OWNER_B);
        eprintln!(
            "WITNESS after sb.set(1): owner_has_pending(A)={attributed_a} \
             owner_has_pending(B)={attributed_b}"
        );

        // ── Arm (A): NO SPURIOUS ATTRIBUTION (the band-aid-immune RED). ──
        // A subscribed only `sa`, which was NOT written. Pre-fix the
        // WidgetId-keyed `set.contains(WidgetId(1))` wrongly returns true
        // because A's set ALSO contains the colliding `WidgetId(1)`. The
        // SignalKey re-key fixes this at the SOURCE: A's owner set holds
        // `sa`'s SignalKey, which is absent from PENDING_SIGNAL_KEYS.
        assert!(
            !attributed_a,
            "OWNER ATTRIBUTION (SignalKey-keyed, band-aid-immune): owner A \
             subscribed ONLY signal `sa`, which was NOT written. Writing \
             owner B's signal `sb` must NOT attribute a pending frame to A — \
             `owner_has_pending_widget_dirty(A)` returned {attributed_a}. The \
             pre-fix WidgetId-keyed `set.contains(widget_id)` collides because \
             A and B both registered `WidgetId(1)`; the fix keys attribution \
             on the process-unique `SignalKey` A actually subscribed."
        );

        // ── Arm (B): TRUE ATTRIBUTION INTACT (anti-over-correction). ──
        assert!(
            attributed_b,
            "OWNER ATTRIBUTION (no over-correction): owner B GENUINELY \
             subscribed signal `sb`, which WAS written, so B legitimately \
             owes a frame — `owner_has_pending_widget_dirty(B)` returned \
             {attributed_b}. The SignalKey re-key must still attribute a real \
             write to the owner that subscribed it, else the window that owes \
             the frame would never be woken."
        );

        SignalRuntime::clear_pending_widget_dirty();
    });
}
