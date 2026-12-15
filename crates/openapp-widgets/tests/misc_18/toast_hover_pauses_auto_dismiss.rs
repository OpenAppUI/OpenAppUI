//! PLAN §8.5 #26 — Toast hover pauses auto-dismiss timer.
//!
//! Per `docs/build/phase4/p4-12-toast-queue.md` § Sub-deliverable H,
//! test #26:
//!
//! > Toast hover pauses auto-dismiss timer; at t=2s of 4s, hover;
//! > advance to t=10s, still visible; end hover, dismisses 2s later.
//!
//! Worked example (card § Binding contract #5):
//!
//! - t=0: push 4s toast. `remaining=4s`, `last_resume_at=Some(0)`.
//! - t=2: pointer-enter. `elapsed=2s`, `remaining=2s`,
//!   `last_resume_at=None`.
//! - t=10: still visible (correct — paused).
//! - t=10: pointer-leave. `last_resume_at=Some(10)`, schedule wake at
//!   t=12.
//! - t=12: dismiss fires.
//!
//! AP#17 BINDING: every test carries the canonical
//! `// SEAM-TEST-TAXONOMY` annotation.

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

/// Test-isolation pre-flight (see sibling
/// `toast_queue_max_visible_cap.rs` for rationale — resets the cached
/// reduce-motion signal handle from any prior test in this binary).
fn reset_test_state() {
    set_reduce_motion_for_test(false);
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

// SEAM-TEST-TAXONOMY: cell=D2×L4; kind=ship-gate; mechanism=hover-pause-then-resume-from-residue
#[test]
fn plan_8_5_26_hover_pause_then_resume_dismisses_at_t_plus_residue() {
    on_main(|| {
        reset_test_state();
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            let t0 = Instant::now();
            // t=0: push a 4s toast (the default).
            q.push_at(Toast::info("hover me"), t0);
            assert_eq!(q.visible_count(), 1);
            assert!(!q.is_paused(0));

            // t=2: pointer-enter on the visible toast.
            let t2 = t0 + Duration::from_secs(2);
            q.set_hover_at(0, true, t2);
            assert!(q.is_paused(0), "after hover-enter, timer must be paused");
            let rem = q.remaining(0).expect("toast still visible");
            assert!(
                (rem.as_secs_f32() - 2.0).abs() < 0.01,
                "remaining = 4s - 2s elapsed = 2s; got {:?}",
                rem
            );

            // t=10: still visible (the whole point of hover-pause).
            let t10 = t0 + Duration::from_secs(10);
            q.tick_at(t10);
            assert_eq!(
                q.visible_count(),
                1,
                "paused toast must NOT dismiss while hovered (t=10 > duration=4s)"
            );

            // t=10: pointer-leave (still at t=10 per the worked example).
            q.set_hover_at(0, false, t10);
            assert!(!q.is_paused(0), "after hover-leave, timer must resume");

            // t=11: 1s into the resumed timer (residue=2s); still visible.
            let t11 = t0 + Duration::from_secs(11);
            q.tick_at(t11);
            assert_eq!(
                q.visible_count(),
                1,
                "1s into resumed timer (residue 2s) — NOT yet expired"
            );

            // t=12: residue exhausted; dismiss fires.
            let t12 = t0 + Duration::from_secs(12);
            q.tick_at(t12);
            assert_eq!(
                q.visible_count(),
                0,
                "at t=12 = pointer-leave + residue, the toast MUST dismiss"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L4; kind=mechanism-witness; mechanism=hover-pause-not-restart-from-full
#[test]
fn hover_pause_does_not_restart_from_full_duration_on_pointer_leave() {
    // Anti-test for the regression class the card binding contract #5
    // names explicitly: "The timer does NOT restart from full duration
    // on pointer-leave." Witness by comparing post-resume `remaining`
    // against the original duration.
    on_main(|| {
        reset_test_state();
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            let t0 = Instant::now();
            q.push_at(Toast::info("x").duration(Duration::from_secs(4)), t0);
            // Hover-pause at t=3s (residue 1s).
            q.set_hover_at(0, true, t0 + Duration::from_secs(3));
            // Resume at t=20s — far past the original 4s window.
            let resume_at = t0 + Duration::from_secs(20);
            q.set_hover_at(0, false, resume_at);
            // The captured `remaining` field must STILL be ~1s.
            let rem = q.remaining(0).expect("still visible");
            assert!(
                (rem.as_secs_f32() - 1.0).abs() < 0.05,
                "remaining after resume must be ~1s residue, NOT 4s full duration; got {:?}",
                rem
            );
            // Tick at resume + 1s; the toast must dismiss.
            q.tick_at(resume_at + Duration::from_secs(1));
            assert_eq!(
                q.visible_count(),
                0,
                "1s after resume (residue 1s) — toast MUST dismiss"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L4; kind=mechanism-witness; mechanism=hover-set-idempotency-no-double-pause
#[test]
fn repeated_hover_enter_is_idempotent() {
    // The set_hover state machine is idempotent w.r.t. repeated
    // pointer-enter (or repeated pointer-leave) events. Pre-fix a
    // double pointer-enter would re-pause an already-paused timer
    // and corrupt the `remaining` field.
    on_main(|| {
        reset_test_state();
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            let t0 = Instant::now();
            q.push_at(Toast::info("x").duration(Duration::from_secs(4)), t0);
            q.set_hover_at(0, true, t0 + Duration::from_secs(2));
            let rem_after_first = q.remaining(0).unwrap();
            // Second pointer-enter event (e.g. a hover redispatch).
            q.set_hover_at(0, true, t0 + Duration::from_secs(3));
            let rem_after_second = q.remaining(0).unwrap();
            assert_eq!(
                rem_after_first, rem_after_second,
                "repeated set_hover(true) must NOT change `remaining` — \
                 idempotent state-machine entry"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L4; kind=mechanism-witness; mechanism=pointer-leave-without-prior-enter-noop
#[test]
fn pointer_leave_without_prior_enter_is_a_noop() {
    on_main(|| {
        reset_test_state();
        let runtime = make_runtime();
        runtime.scope_run(|| {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            let t0 = Instant::now();
            q.push_at(Toast::info("x"), t0);
            // pointer-leave without prior enter — no-op per state
            // machine idempotency (we are already in the "running"
            // phase).
            q.set_hover_at(0, false, t0);
            assert!(!q.is_paused(0));
        });
    });
}
