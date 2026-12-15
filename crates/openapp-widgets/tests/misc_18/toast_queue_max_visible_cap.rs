//! PLAN §8.5 #25 — Toast queue stacks correctly with `max_visible: 3`.
//!
//! Per `docs/build/phase4/p4-12-toast-queue.md` § Sub-deliverable H,
//! test #25:
//!
//! > Toast queue stacks correctly with `max_visible: 3`; 10 dispatched,
//! > 3 visible at once, 7 queued; as each dismisses, next slides in.
//!
//! This file ships the ship-gate carrier. AP#17 BINDING: every test
//! carries the canonical `// SEAM-TEST-TAXONOMY` annotation.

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

/// Test-isolation pre-flight. Resets the cached
/// `AccessibilityPreferences::signal` handle from prior tests
/// in this binary (whose `SignalScope` already dropped, invalidating
/// the cached slotmap key) and installs a fresh fixed backend with
/// `reduce_motion = false`. Mirrors the pattern in
/// `crates/openapp-widget/tests/seam_13/seam_animated_value_lifecycle.rs`.
fn reset_test_state() {
    set_reduce_motion_for_test(false);
}

/// 800×600 viewport matches `examples/todo`'s production window size.
const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

// SEAM-TEST-TAXONOMY: cell=D2×L4; kind=ship-gate; mechanism=max-visible-cap-3-extra-queued
#[test]
fn plan_8_5_25_max_visible_cap_holds_3_visible_extra_queued() {
    on_main(|| {
        reset_test_state();
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            assert_eq!(q.max_visible(), 3, "default max_visible is 3");
            let t0 = Instant::now();
            // Push 10 toasts. First 3 become visible immediately; the
            // remaining 7 queue.
            for i in 0..10 {
                q.push_at(Toast::info(format!("toast {i}")), t0);
            }
            assert_eq!(
                q.visible_count(),
                3,
                "exactly 3 toasts must be visible (max_visible cap)"
            );
            assert_eq!(
                q.queued_count(),
                7,
                "the remaining 7 must be queued for promotion"
            );
            // The visible slots hold the FIRST 3 pushed toasts (FIFO).
            assert_eq!(q.message_at(0).as_deref(), Some("toast 0"));
            assert_eq!(q.message_at(1).as_deref(), Some("toast 1"));
            assert_eq!(q.message_at(2).as_deref(), Some("toast 2"));
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L4; kind=ship-gate; mechanism=queue-drain-promotion-on-dismiss
#[test]
fn plan_8_5_25_queue_drains_via_auto_dismiss_promotion() {
    on_main(|| {
        reset_test_state();
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            let t0 = Instant::now();
            // Push 10 toasts with default 4s duration.
            for i in 0..10 {
                q.push_at(Toast::info(format!("toast {i}")), t0);
            }
            assert_eq!(q.visible_count(), 3);
            assert_eq!(q.queued_count(), 7);

            // Advance past the first batch's auto-dismiss (4s). At
            // t=5s, the 3 visible toasts must expire AND 3 queued
            // toasts must be promoted into the freed slots.
            let t5 = t0 + Duration::from_secs(5);
            q.tick_at(t5);
            assert_eq!(
                q.visible_count(),
                3,
                "after one drain cycle, 3 promoted toasts fill the visible slots"
            );
            assert_eq!(
                q.queued_count(),
                4,
                "10 pushed - 3 dismissed - 3 currently visible = 4 still queued"
            );
            // The visible slots now hold toasts 3, 4, 5 (FIFO
            // promotion order).
            assert_eq!(q.message_at(0).as_deref(), Some("toast 3"));
            assert_eq!(q.message_at(1).as_deref(), Some("toast 4"));
            assert_eq!(q.message_at(2).as_deref(), Some("toast 5"));
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L4; kind=ship-gate; mechanism=queue-drain-full-cycle-final-emptiness
#[test]
fn plan_8_5_25_full_drain_cycle_empties_visible_and_queued() {
    on_main(|| {
        reset_test_state();
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            let t0 = Instant::now();
            for i in 0..10 {
                q.push_at(Toast::info(format!("toast {i}")), t0);
            }
            // Note: ToastQueue::push_at uses the SAME `now` for every
            // pushed toast — so all toasts share a t=0 baseline. But
            // queued toasts only get a real timer baseline when they
            // PROMOTE (in dismiss_at -> ActiveToast::new with the
            // `now` of the promotion). So after one tick at t=5s,
            // the newly-promoted toasts start their 4s timer from
            // t=5s and would expire at t=9s.
            //
            // Drive the cycle:
            //   t=0: 3 visible (0,1,2), 7 queued (3..=9)
            //   t=5: dismiss 0,1,2; promote 3,4,5 (timer baseline t=5)
            //   t=10: dismiss 3,4,5; promote 6,7,8 (timer baseline t=10)
            //   t=15: dismiss 6,7,8; promote 9 (timer baseline t=15)
            //   t=20: dismiss 9. Queue is empty.
            for step in 1..=4 {
                let t = t0 + Duration::from_secs((5 * step) as u64);
                q.tick_at(t);
            }
            assert_eq!(q.visible_count(), 0, "all 10 toasts dismissed");
            assert_eq!(q.queued_count(), 0, "queue fully drained");
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L4; kind=ship-gate; mechanism=fewer-than-cap-no-queue
#[test]
fn fewer_than_max_visible_pushes_have_empty_queue() {
    on_main(|| {
        reset_test_state();
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            let t0 = Instant::now();
            q.push_at(Toast::info("a"), t0);
            q.push_at(Toast::success("b"), t0);
            assert_eq!(q.visible_count(), 2);
            assert_eq!(q.queued_count(), 0);
        });
    });
}
