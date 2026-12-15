//! **Bug #1 — continuous animations NEVER PAINT in the live winit loop.**
//!
//! This is the witness the whole class was missing. The existing
//! `behav_progress_indeterminate_sweep_animates.rs` drives `harness.advance()`
//! — which FORCE-PAINTS every call (`App::draw` unconditionally) — so it proves
//! only that the animation *would* progress *if* a frame were painted. It says
//! nothing about whether the live loop actually SCHEDULES that paint. It does
//! not: a continuously-animating window folds `about_to_wait` to
//! `NextWake::At(now+FRAME_BUDGET)` (widget app.rs), and the platform's sole
//! `request_redraw` fan-out fires ONLY on `NextWake::Soon` (platform app.rs) —
//! so the animation ticks forever but no frame is ever requested. A
//! `ProgressSpinner` / indeterminate `ProgressBar` is frozen on screen (and,
//! because the lap re-arm is paint-gated, permanently dead after one invisible
//! lap).
//!
//! These witnesses drive [`HeadlessHarness::advance_live`], which — unlike
//! `advance()`/`tick()` — paints ONLY IF the SSOT platform gate
//! (`should_request_redraw`, the SAME oracle the winit handler uses) says the
//! live loop would. So they observe the REAL live behavior:
//!
//! - the window genuinely needs paint (`window_needs_redraw(MAIN) == true`) and
//!   the wake is `At(_)` (the animation deadline) — yet
//! - `LiveFrame::painted == false` every frame, and
//! - the framebuffer is byte-identical across the whole run (frozen).
//!
//! Each test asserts the **FIXED** behavior (frames paint; pixels progress), so
//! it is **RED at HEAD for exactly the right reason** and turns GREEN only when
//! Bug #1 is fixed (the platform fan-out also serves `At`-wakes that need paint).
//! Held on a branch until then. The `wake == At(_)` assertion is a
//! MUST-NOT-REGRESS anchor: the fix keeps the animation deadline `At` and ADDS
//! the fan-out — it does not flip animating windows to `Soon`.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp::{ProgressBar, ProgressSpinner, Signal, WidgetApp};
use openapp_platform::app::{App, NextWake};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;

// ── Singleton-worker thread pin (signals runtime is main-thread-affine;
//    mirrors behav_progress_indeterminate_sweep_animates.rs). ──────────────

use openapp_test_worker::on_main;

/// `progress.rs` `ANIMATION_PERIOD = 1200ms` (private). The advance-live run is
/// kept UNDER one lap on purpose: the lap re-arm (`ensure_sweep`/`ensure_rotation`)
/// runs only inside `paint()`, so under the never-painting `advance_live` path the
/// track would COMPLETE after one lap and `any_animating` would drop to false
/// (wake → `Idle`). Staying under one lap keeps the window animating for the
/// whole run, so the `wake == At(_)` anchor holds every frame.
const STEP_MS: u64 = 45;
const FRAMES: usize = 20; // 20 * 45 = 900ms < 1200ms lap.

/// Cheap order-independent framebuffer fingerprint (FNV-1a over the RGBA bytes).
/// Distinct fingerprints across frames ⇒ the pixels changed ⇒ the animation
/// actually painted a progression.
fn fb_fingerprint(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn distinct(mut v: Vec<u64>) -> usize {
    v.sort_unstable();
    v.dedup();
    v.len()
}

/// Drive `FRAMES` live-faithful steps over a freshly-mounted animated `body`,
/// returning `(all_painted, all_wake_at, distinct_framebuffers)`.
fn run_live<W: openapp_widget::Widget + 'static>(body: W) -> (bool, bool, usize) {
    // Reduce-motion OFF — the phase eases (the real animation a user sees).
    openapp_widget::animation::set_reduce_motion_for_test(false);
    let app = WidgetApp::new_once(|| WidgetApp::root(body));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // Warm up (force-paint) so the animation track is minted and the first
    // frame's pixels exist as the frozen baseline.
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    assert!(
        harness.partial_repaint_engaged(),
        "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
    );
    // Fixture guard: the widget IS animating, so the window genuinely needs
    // paint. (If this is false the test proves nothing — the animation never
    // started.)
    assert!(
        harness.app().window_needs_redraw(WindowId::MAIN),
        "fixture guard: a freshly-mounted continuous animation must report \
         window_needs_redraw(MAIN)==true (it is animating)"
    );

    let mut all_painted = true;
    let mut all_wake_at = true;
    let mut prints = Vec::with_capacity(FRAMES + 1);
    prints.push(fb_fingerprint(&harness.framebuffer_rgba()));
    for _ in 0..FRAMES {
        let frame = harness.advance_live(Duration::from_millis(STEP_MS));
        all_painted &= frame.painted;
        all_wake_at &= matches!(frame.wake, NextWake::At(_));
        prints.push(fb_fingerprint(&harness.framebuffer_rgba()));
    }
    (all_painted, all_wake_at, distinct(prints))
}

// ─────────────────────────────────────────────────────────────────────────
// SPINNER — the framework's canonical continuous animation.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: cell=D9×L8; kind=bug1-live-paint-witness; mechanism=a bare-root ProgressSpinner animates live — advance_live paints every frame (should_request_redraw serves the At-wake animation) and the rotation pixels progress; RED at HEAD (painted=false, framebuffer frozen) until Bug #1 is fixed
#[test]
fn spinner_rotation_paints_live() {
    on_main(|| {
        let (all_painted, all_wake_at, distinct_fbs) = run_live(ProgressSpinner::new().size(200.0));

        // Anchor (green now AND after the fix): an animating window's wake is
        // the `At` animation deadline. The fix ADDS a fan-out for it; it does
        // NOT flip it to `Soon`.
        assert!(
            all_wake_at,
            "an animating window's wake must be At(_) (the animation deadline)"
        );
        // Bug #1 (RED at HEAD): the live gate never requests a paint for the
        // At-wake, so no frame is painted. GREEN when the fix serves the
        // At-wake animation.
        assert!(
            all_painted,
            "BUG #1: a live continuously-animating ProgressSpinner never paints \
             (advance_live gate returns painted=false for the At-wake) — the \
             spinner is frozen on screen. GREEN when the fix fans request_redraw \
             to At-wakes that need paint."
        );
        // Pixel truth (RED at HEAD): frozen ⇒ one framebuffer across the whole
        // run. A live animation visits many distinct frames.
        assert!(
            distinct_fbs >= 3,
            "BUG #1: the ProgressSpinner framebuffer never changes across {} live \
             frames (frozen; only {} distinct). A painting animation visits ≥3.",
            FRAMES,
            distinct_fbs
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// INDETERMINATE BAR — the only OTHER continuous (looping) widget animation.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: cell=D9×L8; kind=bug1-live-paint-witness; mechanism=a bare-root indeterminate ProgressBar animates live — advance_live paints every frame and the sweep pixels progress; RED at HEAD (painted=false, framebuffer frozen) until Bug #1 is fixed
#[test]
fn indeterminate_bar_sweep_paints_live() {
    on_main(|| {
        let (all_painted, all_wake_at, distinct_fbs) = run_live(
            ProgressBar::new(Signal::new(openapp::Progress::Indeterminate)).bar_height(24.0),
        );

        assert!(
            all_wake_at,
            "an animating window's wake must be At(_) (the animation deadline)"
        );
        assert!(
            all_painted,
            "BUG #1: a live indeterminate ProgressBar never paints (advance_live \
             gate returns painted=false for the At-wake) — the sweep is frozen. \
             GREEN when the fix fans request_redraw to At-wakes that need paint."
        );
        assert!(
            distinct_fbs >= 3,
            "BUG #1: the indeterminate ProgressBar framebuffer never changes across \
             {} live frames (frozen; only {} distinct). A painting sweep visits ≥3.",
            FRAMES,
            distinct_fbs
        );
    });
}
