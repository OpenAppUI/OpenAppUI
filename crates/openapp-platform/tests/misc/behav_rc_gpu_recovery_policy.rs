//! Release-candidate review (2026-10-29) — the compositor frame-failure recovery
//! policy, pure logic (`openapp_platform::backend::GpuRecovery`).
//!
//! What this pins: a transient frame failure demotes a window to softbuffer for
//! a bounded, growing time (1 s, 2 s, 4 s … capped at 30 s) and never for good;
//! a healthy GPU frame resets the backoff; a device loss is the one permanent
//! case. The redraw path feeds this policy its clock, so the witnesses drive
//! it with explicit instants.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use openapp_platform::backend::{FrameFailureKind, FrameFallback, GpuRecovery};

fn until(fallback: FrameFallback) -> Instant {
    match fallback {
        FrameFallback::SoftbufferUntil(until) => until,
        FrameFallback::SoftbufferForWindow => panic!("a transient failure is never permanent"),
    }
}

#[test]
fn a_transient_failure_backs_off_exponentially_and_is_never_permanent() {
    let mut recovery = GpuRecovery::default();
    let t0 = Instant::now();
    assert!(!recovery.is_demoted());
    assert!(!recovery.retry_due(t0));

    let mut now = t0;
    let mut expected = GpuRecovery::FIRST_BACKOFF;
    for attempt in 0..12 {
        let until = until(recovery.note_frame_failure(now, FrameFailureKind::Transient));
        assert_eq!(
            until - now,
            expected,
            "attempt {attempt}: the backoff doubles until the cap"
        );
        assert!(recovery.is_demoted());
        assert!(
            !recovery.retry_due(until - Duration::from_millis(1)),
            "not before the deadline"
        );
        assert!(recovery.retry_due(until), "due at the deadline");
        now = until;
        expected = (expected * 2).min(GpuRecovery::MAX_BACKOFF);
    }
    assert_eq!(expected, GpuRecovery::MAX_BACKOFF);
    assert!(
        recovery.retry_due(now + GpuRecovery::MAX_BACKOFF),
        "still retrying after a dozen failures"
    );
}

#[test]
fn a_healthy_frame_resets_the_backoff() {
    let mut recovery = GpuRecovery::default();
    let t0 = Instant::now();
    for _ in 0..4 {
        let _ = recovery.note_frame_failure(t0, FrameFailureKind::Transient);
    }
    recovery.note_frame_presented();
    assert!(!recovery.is_demoted());
    assert!(!recovery.retry_due(t0 + Duration::from_secs(3600)));
    let next = until(recovery.note_frame_failure(t0, FrameFailureKind::Transient));
    assert_eq!(
        next - t0,
        GpuRecovery::FIRST_BACKOFF,
        "the backoff starts over after a healthy frame"
    );
}

#[test]
fn a_device_loss_is_the_one_permanent_demotion() {
    let mut recovery = GpuRecovery::default();
    let t0 = Instant::now();
    assert_eq!(
        recovery.note_frame_failure(t0, FrameFailureKind::DeviceLost),
        FrameFallback::SoftbufferForWindow
    );
    assert!(recovery.is_demoted());
    assert!(
        !recovery.retry_due(t0 + Duration::from_secs(3600)),
        "never retried"
    );
    recovery.note_frame_presented();
    assert!(
        recovery.is_demoted(),
        "a presented frame does not undo a device loss"
    );
    assert_eq!(
        recovery.note_frame_failure(t0, FrameFailureKind::Transient),
        FrameFallback::SoftbufferForWindow,
        "a later transient failure stays permanent"
    );
}
