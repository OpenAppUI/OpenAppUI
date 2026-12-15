//! **W1 — BEHAVIORAL witness: an app with a text field but NOTHING focused
//! must let the event loop SLEEP (`NextWake::Idle`), not spin at 60 Hz.**
//!
//! ## What this pins
//!
//! The framework-safety invariant #2 from the architect's directive: when no
//! text field is focused anywhere, `about_to_wait` must return
//! `NextWake::Idle` (→ winit `ControlFlow::Wait` → the loop sleeps until the
//! next platform event). A perpetual wake is a CPU/battery drain the framework
//! must never impose on a consumer app just because a text field exists on
//! screen.
//!
//! ## The bug this closed (pre-focus-gated-blink)
//!
//! The Gen-1 blink tickable's `is_active()` returned
//! `self.inner.upgrade().is_some()` — UNCONDITIONALLY true for the entire
//! lifetime of the Caret, with NO focus gate. So once ANY text field mounted,
//! `Runtime::advance_animations` reports `any_active == true` forever →
//! `about_to_wait` (`app.rs:1895-1899`) sets `earliest = Some(now +
//! FRAME_BUDGET)` (16.667 ms) → the deadline arm (`app.rs:2012`) returns
//! `NextWake::At(now + 16.667 ms)` = 60 Hz, FOREVER, even though nothing is
//! focused and the caret is not even visibly blinking. The throwaway probe
//! `tests/_probe_wake_saturation.rs` measures exactly this: a no-text control
//! app sleeps (`Idle`), but any app with a text field wakes continuously at
//! ~16.7 ms.
//!
//! This witness builds a real `TextField` through the production
//! `WidgetApp::new` mount path, mounts it WITHOUT clicking/focusing anything,
//! then drives repeated idle frames and asserts every wake is `Idle`. On HEAD
//! the wakes are `At(~16.7 ms)` → the `idle` assertion FAILS.
//!
//! ## What GREEN means (after the fix)
//!
//! The blink leaves the animation registry (the Gen-1 blink tickable was
//! retired); the blink is a focus-gated runtime-owned timer that is ONLY armed
//! while a field is focused. With nothing focused, no animation/timer
//! contributes a
//! deadline and `about_to_wait` falls through to `NextWake::Idle`.
//!
//! ## DO NOT WEAKEN
//!
//! Do not `#[ignore]`, invert, or relax the `Idle` assertion to accept `At`.
//! The load-bearing observation is that an unfocused-but-present text field
//! lets the loop SLEEP. Mounting through the real `WidgetApp::new` +
//! `HeadlessHarness` path (not a hand-rolled `scope_run`) is required so a
//! scope-binding regression cannot false-green it.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::Size;
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_field};

// ── on_main singleton-worker serializer (task_7cb0d392 main-thread-affinity
//    flake guard). VERBATIM idiom from the sibling production-mount witness
//    `behav_caret_blink_registers_through_production_insert_dyn.rs:91`. ───────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

/// Tally of the wake variants observed across the idle frames.
#[derive(Default, Debug)]
struct WakeTally {
    idle: usize,
    soon: usize,
    at: usize,
}

#[test]
fn unfocused_text_field_lets_the_loop_sleep_idle() {
    let tally = on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();

        // Real TextField mounted through the production `WidgetApp::new` path.
        // CRUCIALLY: we do NOT focus it (no click), so the only thing that
        // could force a wake is the always-active caret blink tickable.
        let body = || {
            WidgetApp::root(
                column()
                    .child(text("A label"))
                    .child(text_field(EditHistory::new(openapp_text::GapBuffer::new())).build()),
            )
        };
        let app = WidgetApp::new(body);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // Warm a few frames so first-frame registration side-effects settle
        // and any genuine transient animations finish.
        {
            let __w606_frame_count: u64 = 5;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Drive idle frames and tally the wake policy. With nothing focused,
        // EVERY wake should be `Idle` (the loop sleeps).
        let mut t = WakeTally::default();
        for _ in 0..30 {
            let wake = h.advance(Duration::from_millis(16));
            if wake.is_idle() {
                t.idle += 1;
            } else if wake.is_soon() {
                t.soon += 1;
            } else if wake.deadline().is_some() {
                t.at += 1;
            }
        }
        t
    });

    assert_eq!(
        (tally.at, tally.soon),
        (0, 0),
        "FRAMEWORK-SAFETY BUG (W1): an app containing a text field with NOTHING \
         focused must let the event loop SLEEP — every idle wake should be \
         `NextWake::Idle`. Instead observed {} `At(deadline)` wakes and {} \
         `Soon` wakes (idle={}). Root cause (the retired Gen-1 design): the \
         blink tickable's `is_active()` was UNCONDITIONALLY true once a Caret \
         existed, so `about_to_wait` returned `At(now + FRAME_BUDGET)` = 60 Hz \
         forever even when unfocused. The blink is now a focus-gated timer that \
         is NOT armed while nothing is focused, so the loop reaches \
         `NextWake::Idle`.",
        tally.at,
        tally.soon,
        tally.idle,
    );
}
