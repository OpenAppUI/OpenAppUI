//! **Bug #1 — a Toast slide-in freezes its TWEEN frames in the live loop.**
//!
//! A toast is a ONE-SHOT slide-in animation (`ActiveToast::new` →
//! `animate_to(target_x)`, `openapp-widgets/src/toast.rs:707`) — the same
//! Bug #1 family as CrossFade / DisclosureGroup / SegmentedControl / Sidebar
//! (`behav_bug1_oneshot_tween_frozen_live.rs`). The trigger (a "Show toast"
//! button click) pushes a toast that mints + arms the slide-in `Animated<f32>`,
//! so the FIRST post-trigger frame is `has_pending()`-dirty and paints via the
//! `Soon` arm. But from the SECOND frame on, the armed slide track makes
//! `about_to_wait` fold to `NextWake::At(_)`, and the platform's `Soon`-only
//! `request_redraw` fan-out means the **tween frames never paint**. The user
//! sees the toast SNAP to its off-screen start and then jump to rest on some
//! later incidental `Soon`, instead of a smooth slide-in.
//!
//! The toast is an OVERLAY (not in the arena), but its slide-in `Animated<f32>`
//! registers in the runtime animation registry, so `window_needs_redraw(MAIN)`
//! is true via the animation itself — exactly like the arena-mounted one-shots.
//!
//! This witness drives [`HeadlessHarness::advance_live`] (which paints only when
//! the real platform gate would) over the slide-in:
//!
//! - the MINT frame paints (the trigger's `Soon`) — the slide is armed, and
//! - the TWEEN frames DO NOT paint at HEAD (`painted == false`, `wake == At(_)`)
//!   while the slide advances invisibly in the registry — so the assertion that
//!   they SHOULD paint is **RED at HEAD for the right reason**, GREEN only when
//!   Bug #1 is fixed (the fan-out also serves At-wakes that need paint).
//!
//! The existing `behav_toast_slide_in_animates.rs` force-paints every tick
//! (`advance()`/`tick()`), so it proves only that the slide WOULD advance IF a
//! frame were painted — it says nothing about whether the live loop SCHEDULES
//! that paint. This witness closes that gap for the toast. Held on a branch
//! until the fix lands.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp::{button, column, install_thread_local_queue, Point, Toast, ToastQueue, WidgetApp};
use openapp_platform::app::{App, NextWake};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_widget::animation::set_reduce_motion_for_test;

// ── Singleton-worker thread pin (signals runtime is main-thread-affine). ──────

use openapp_test_worker::on_main;

/// A single-click "Show toast" button sits top-left, well clear of the
/// bottom-right toast band. `column()` default lands the button near the
/// origin; (30, 20) is inside its rect (mirrors `behav_toast_slide_in_animates`).
const BUTTON_CLICK: Point = Point::new(30.0, 20.0);

/// The slide-in is ~250ms (`ActiveToast::SLIDE_IN_DURATION`); a ~20ms cadence
/// samples well within the slide window across 8 tween frames.
const STEP_MS: u64 = 20;
const TWEEN_FRAMES: usize = 8;

// SEAM-TEST-TAXONOMY: cell=D8×L8; kind=bug1-live-paint-witness; mechanism=a Toast slide-in (overlay Animated<f32> armed via a button click) paints its mint frame (Soon) but its TWEEN frames fold to At and never paint live under advance_live; RED at HEAD (tween painted=false) until Bug #1 is fixed
#[test]
fn toast_slide_in_tween_frames_paint_live() {
    on_main(|| {
        // Reduce-motion OFF — a real (non-instant) slide-in is scheduled. A
        // reduce-motion snap would settle immediately and leave no tween frames.
        set_reduce_motion_for_test(false);

        // Build the app through the PUBLIC surface. The ToastQueue is installed
        // BOTH as a runtime overlay (so the runtime drives tick/paint) AND as
        // the thread-local default (so a bare `Toast::show()` resolves to it).
        // Both handles share one backing `Rc<RefCell<..>>`.
        let queue = ToastQueue::new();
        install_thread_local_queue(queue.clone());

        let queue_for_click = queue.clone();
        let body = || {
            WidgetApp::root(column().child({
                let __w = button("Show toast");
                __w.clicked().listen(move |_| {
                    // Fired from inside the runtime's dispatch → animation scope, so the
                    // freshly-minted slide-in `Animated<f32>` registers with the
                    // per-window animation registry (`animate_to` there requires a live
                    // scope, exactly like real app usage).
                    let _ = Toast::info("hello").show();
                    let _ = &queue_for_click; // keep the handle alive in the closure
                });
                __w
            }))
        };

        let app = {
            let detached_app = WidgetApp::new_once(body);
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, openapp::OverlayOrigin::Window, {
                let presenter = queue.clone();
                move || presenter
            })
        };
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        }; // steady state (no toast).
        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );

        // THE TRIGGER — a real synthetic click on the button routes through the
        // runtime's `dispatch_event`, which wraps the closure body in the
        // animation scope, so the pushed toast's slide-in `Animated<f32>`
        // registers with the per-window animation registry.
        let mods = Modifiers::default();
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: BUTTON_CLICK,
                button: MouseButton::Left,
                modifiers: mods,
                click_count: 1,
            }
            .build(),
        );
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: BUTTON_CLICK,
                button: MouseButton::Left,
                modifiers: mods,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();

        // `tick_n(1)` force-paints the MINT frame (as the existing toast witness
        // does) so the click's toast push reaches the queue and the first
        // overlay solve arms the slide track. In the real app this mint frame
        // paints via the trigger's owner-scoped `Soon`; the headless force-paint
        // is the faithful stand-in. AFTER the mint the slide is ARMED, so from
        // here `window_needs_redraw` is true via the animation itself.
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert_eq!(
            queue.visible_count(),
            1,
            "fixture guard: the button click must have pushed exactly one visible \
             toast (click missed at {BUTTON_CLICK:?}?); got {}",
            queue.visible_count(),
        );
        assert!(
            harness.app().window_needs_redraw(WindowId::MAIN),
            "fixture guard: after the toast's mint frame the slide-in must be armed \
             (window_needs_redraw(MAIN)==true via the active slide track). If the \
             OVERLAY path does not register the animation with the window's \
             redraw-need, that is an ADDITIONAL defect — report it."
        );

        // TWEEN frames: the slide track is now armed → about_to_wait folds to
        // At → the Soon-only fan-out skips them. Collect the gate outcome.
        let mut tween_painted = 0usize;
        let mut tween_at = 0usize;
        for _ in 0..TWEEN_FRAMES {
            let f = harness.advance_live(Duration::from_millis(STEP_MS));
            if f.painted {
                tween_painted += 1;
            }
            if matches!(f.wake, NextWake::At(_)) {
                tween_at += 1;
            }
        }

        // Anchor (green now AND after the fix): during the slide the window
        // animates, so its wake is the At deadline. Also confirms the fixture
        // armed a real (non-instant) slide — a reduce-motion snap would settle
        // immediately and leave no animating tween frames.
        assert!(
            tween_at >= 1,
            "fixture/anchor: at least one tween frame must be an At-wake (the \
             slide is animating); got {tween_at} of {TWEEN_FRAMES}"
        );

        // Bug #1 (RED at HEAD): the tween frames never paint — the slide advances
        // invisibly in the registry and the user sees a snap, not a slide-in.
        // GREEN when the fix fans request_redraw to At-wakes that need paint.
        assert!(
            tween_painted >= 1,
            "BUG #1: NONE of the {TWEEN_FRAMES} Toast slide-in TWEEN frames paint \
             live (all painted=false; the slide is frozen mid-transition) — the \
             toast snaps instead of sliding in. GREEN when the fix serves At-wakes \
             that need paint."
        );
    });
}
