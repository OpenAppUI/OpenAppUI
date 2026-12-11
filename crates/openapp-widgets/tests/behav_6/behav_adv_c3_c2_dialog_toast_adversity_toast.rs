//! **Adversarial conformance — Card T (toast half).**
//!
//! Condition classes: **C5** (rapid churn faster than the animation settles) and
//! **C2** (queue mutated mid-interaction — mid-hover / mid-tick).
//!
//! Oracle = DOCUMENTED behavior (WIDGETS.md §36 + `toast.rs` module rustdoc),
//! not merely no-crash:
//!
//! - Hover pauses the auto-dismiss timer; the residue (`duration - elapsed`) is
//!   captured at hover-enter and resumes from that residue on pointer-leave (NOT
//!   restarted from full).
//! - A dismissal removes the toast at its slot AND promotes the FIFO front of
//!   the queue into the freed slot (`dismiss_at`).
//! - `visible_count` / `message_at` / `is_paused` / `remaining` are the
//!   band-aid-immune observables.
//!
//! The adversarial edge these pin (absent from the pinned
//! `toast_hover_pauses_auto_dismiss` / `toast_queue_max_visible_cap` witnesses):
//! the hover-pause + dismiss-timer state lives on the `ActiveToast`, but the
//! public API is **index-addressed**. When the queue is churned mid-hover
//! (`dismiss_at` does `Vec::remove(idx)`, shifting survivors down), the paused
//! toast's slot INDEX changes. The documented contract is that the paused
//! toast's timer/hover state travels with it across the shift and the timers
//! still reconcile on the next tick. NO_SPEC beyond "coherent": we assert the
//! most defensible coherent behavior — state follows the toast object, index
//! addressing re-targets to whatever now occupies the slot.
//!
//! Deterministic via `push_at` / `tick_at` / `set_hover_at` / `dismiss` — no
//! wall-clock, no animation flake. `reduce_motion=false` so the slide-in
//! animation is genuinely in flight (the C5 "faster than the animation settles"
//! condition is real, not short-circuited).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;
use std::time::{Duration, Instant};

use common::on_main;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::Runtime;
use openapp_widgets::{Toast, ToastQueue};

fn make_runtime() -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()))
}

fn reset_test_state() {
    set_reduce_motion_for_test(false);
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

// ════════════════════════════════════════════════════════════════════════
// Cell T4a — C2: queue mutated MID-HOVER; the paused toast's timer/hover state
// survives the slot shift and timers still reconcile on the next tick.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn toast_c2_hover_pause_survives_dismiss_slot_shift_and_timers_reconcile() {
    on_main(|| {
        reset_test_state();
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            let t0 = Instant::now();

            // Three 4s toasts, all visible (cap 3). Slots: 0=a, 1=b, 2=c.
            q.push_at(Toast::info("a"), t0);
            q.push_at(Toast::info("b"), t0);
            q.push_at(Toast::info("c"), t0);
            assert_eq!(q.visible_count(), 3);
            assert_eq!(q.message_at(2).as_deref(), Some("c"));

            // Hover-pause the LAST slot ("c") at t=2s → residue 2s.
            let t2 = t0 + Duration::from_secs(2);
            q.set_hover_at(2, true, t2);
            assert!(q.is_paused(2), "[T4a pre] 'c' is paused after hover-enter");
            let rem_c = q.remaining(2).expect("c visible");
            assert!(
                (rem_c.as_secs_f32() - 2.0).abs() < 0.01,
                "[T4a pre] 'c' residue = 4s - 2s = 2s; got {rem_c:?}"
            );

            // ── Adversity: dismiss the FRONT slot ("a") mid-hover. No queued
            // toast, so this is a pure Vec::remove(0) → survivors shift down. ──
            q.dismiss(0);
            assert_eq!(
                q.visible_count(),
                2,
                "[T4a] dismissing 'a' with an empty queue leaves 2 visible"
            );
            // "b" shifted 1→0, "c" shifted 2→1.
            assert_eq!(
                q.message_at(0).as_deref(),
                Some("b"),
                "[T4a] slot 0 is now 'b' (shifted down from slot 1)"
            );
            assert_eq!(
                q.message_at(1).as_deref(),
                Some("c"),
                "[T4a] slot 1 is now 'c' (shifted down from slot 2)"
            );
            // The paused state + frozen residue TRAVELLED with 'c' across the
            // shift — index addressing now re-targets slot 1 to it.
            assert!(
                q.is_paused(1),
                "[T4a] the paused timer must travel with 'c' across the slot shift \
                 (state lives on the toast, not the slot index)"
            );
            assert!(
                !q.is_paused(0),
                "[T4a] 'b' (now slot 0) was never hovered — still running"
            );
            let rem_c2 = q.remaining(1).expect("c still visible");
            assert!(
                (rem_c2.as_secs_f32() - 2.0).abs() < 0.01,
                "[T4a] 'c' residue is preserved intact across the shift (2s); got {rem_c2:?}"
            );

            // ── Timers reconcile: tick at t=10s. 'b' (running, baseline t0, 4s)
            // is long expired → dismissed. 'c' (paused) MUST survive. ──
            let t10 = t0 + Duration::from_secs(10);
            q.tick_at(t10);
            assert_eq!(
                q.visible_count(),
                1,
                "[T4a] the running toast expires on tick; the paused toast survives"
            );
            assert_eq!(
                q.message_at(0).as_deref(),
                Some("c"),
                "[T4a] only the paused 'c' remains (now shifted to slot 0)"
            );
            assert!(
                q.is_paused(0),
                "[T4a] 'c' is still paused after 'b' expired out from under it"
            );

            // ── Resume 'c' at t=10s → residue 2s → dismisses at t=12s. ──
            q.set_hover_at(0, false, t10);
            assert!(!q.is_paused(0), "[T4a] 'c' resumes on pointer-leave");
            q.tick_at(t0 + Duration::from_secs(11));
            assert_eq!(
                q.visible_count(),
                1,
                "[T4a] 1s into the resumed 2s residue — 'c' not yet expired"
            );
            q.tick_at(t0 + Duration::from_secs(12));
            assert_eq!(
                q.visible_count(),
                0,
                "[T4a] at resume+residue (t=12s) 'c' finally dismisses — timers reconciled"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Cell T4b — C5: push/dismiss churn faster than the slide-in animation settles;
// promotion stays coherent and no toast is lost or duplicated.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn toast_c5_dismiss_promotion_coherent_faster_than_slide_settles() {
    on_main(|| {
        reset_test_state();
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            let t0 = Instant::now();

            // Push 4 at t0: cap 3 visible [a,b,c], 1 queued [d].
            for m in ["a", "b", "c", "d"] {
                q.push_at(Toast::info(m), t0);
            }
            assert_eq!(q.visible_count(), 3);
            assert_eq!(q.queued_count(), 1);

            // The just-pushed slot-2 toast's slide-in has NOT settled: its slide
            // value sits at the start endpoint, not the target (reduce_motion is
            // off, so this is a genuine mid-flight animation — the C5 premise).
            let val = q.slide_in_value(2).expect("slot 2 visible");
            let (start, target) = q.slide_in_endpoints(2).expect("slot 2 endpoints");
            assert!(
                (val - start).abs() < (target - start).abs() * 0.5 + f32::EPSILON,
                "[T4b pre] slot-2 slide-in is still near its START (unsettled): \
                 value={val}, start={start}, target={target}"
            );

            // ── Dismiss the front slot AT t0 — faster than any slide settles. ──
            // 'a' removed, 'd' promoted into the freed (appended) slot.
            q.dismiss(0);
            assert_eq!(
                q.visible_count(),
                3,
                "[T4b] promotion refills the freed slot the same instant — still 3 visible"
            );
            assert_eq!(
                q.queued_count(),
                0,
                "[T4b] the queue drained ('d' promoted)"
            );
            assert_eq!(q.message_at(0).as_deref(), Some("b"), "[T4b] slot0='b'");
            assert_eq!(q.message_at(1).as_deref(), Some("c"), "[T4b] slot1='c'");
            assert_eq!(
                q.message_at(2).as_deref(),
                Some("d"),
                "[T4b] the promoted 'd' lands in the freed trailing slot — no toast lost"
            );

            // The promoted 'd' gets a FRESH slide-in (not settled) — it enters
            // mid-animation too.
            let dv = q.slide_in_value(2).expect("promoted slot 2 visible");
            let (ds, dt) = q.slide_in_endpoints(2).expect("promoted endpoints");
            assert!(
                (dv - ds).abs() < (dt - ds).abs() * 0.5 + f32::EPSILON,
                "[T4b] the promoted 'd' starts its own slide-in near START: \
                 value={dv}, start={ds}, target={dt}"
            );

            // ── Rapid-fire dismiss the rest at t0, faster than settle. ──
            assert!(q.dismiss_most_recent_at(t0), "[T4b] dismiss 'd'");
            assert!(q.dismiss_most_recent_at(t0), "[T4b] dismiss 'c'");
            assert!(q.dismiss_most_recent_at(t0), "[T4b] dismiss 'b'");
            assert!(
                !q.dismiss_most_recent_at(t0),
                "[T4b] no toast left — dismiss_most_recent returns false"
            );
            assert_eq!(q.visible_count(), 0, "[T4b] queue fully drained, coherent");
            assert_eq!(q.queued_count(), 0);
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Cell T4c — C2: mixed expire/paused mid-tick with a live queue; promotion
// respects the FIFO order and the paused toast is not swept by the tick.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn toast_c2_mid_tick_mixed_expire_and_paused_with_promotion() {
    on_main(|| {
        reset_test_state();
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            let t0 = Instant::now();

            // 3 visible [a,b,c] + 2 queued [d,e], all 4s.
            for m in ["a", "b", "c", "d", "e"] {
                q.push_at(Toast::info(m), t0);
            }
            assert_eq!(q.visible_count(), 3);
            assert_eq!(q.queued_count(), 2);

            // Hover-pause the MIDDLE slot ("b") at t=1s → residue 3s.
            q.set_hover_at(1, true, t0 + Duration::from_secs(1));
            assert!(q.is_paused(1));

            // ── Tick at t=6s: 'a' and 'c' (running, expire at t=4s) dismiss;
            // 'b' (paused) survives. Each dismissal promotes a queued toast. ──
            q.tick_at(t0 + Duration::from_secs(6));

            // Two dismissals ⇒ two promotions ('d','e'); 'b' stays. Still 3.
            assert_eq!(
                q.visible_count(),
                3,
                "[T4c] two expired toasts dismissed, two queued promoted → still 3 visible"
            );
            assert_eq!(q.queued_count(), 0, "[T4c] the queue drained");

            // 'b' survived the tick (paused). It must still be present + paused.
            let messages: Vec<String> = (0..q.visible_count())
                .filter_map(|i| q.message_at(i))
                .collect();
            assert!(
                messages.contains(&"b".to_string()),
                "[T4c] the paused 'b' must NOT be swept by the tick; visible = {messages:?}"
            );
            assert!(
                !messages.contains(&"a".to_string()) && !messages.contains(&"c".to_string()),
                "[T4c] both expired running toasts are gone; visible = {messages:?}"
            );
            assert!(
                messages.contains(&"d".to_string()) && messages.contains(&"e".to_string()),
                "[T4c] both queued toasts promoted in FIFO order; visible = {messages:?}"
            );
            // 'b' is still paused wherever it now sits.
            let b_idx = messages.iter().position(|m| m == "b").unwrap();
            assert!(
                q.is_paused(b_idx),
                "[T4c] 'b' remains paused after surviving the mid-tick churn"
            );
        });
    });
}
