//! **W2 — BEHAVIORAL witness: a FOCUSED text field blinks at ~2 Hz, waking the
//! loop at the ~500 ms blink cadence (NOT 60 Hz).**
//!
//! ## What this pins
//!
//! The architect's invariant #1: while a field IS focused the caret blinks at
//! 2 Hz (toggle every ~500 ms), and — crucially — the event loop wakes at THAT
//! cadence, i.e. `about_to_wait` returns `NextWake::At(deadline ≈ 500 ms)`, not
//! `At(~16.7 ms)`. A standard editor caret blinks twice a second; the loop must
//! sleep ~500 ms between toggles, not spin at vsync.
//!
//! ## Why it is RED on current HEAD (the bug)
//!
//! Today the blink is an `AnimationTickable` whose `is_active()` is
//! unconditionally true (`animation.rs:974`), so `about_to_wait`'s animation
//! fold (`app.rs:1895`) returns `At(now + FRAME_BUDGET)` = ~16.7 ms = 60 Hz for
//! ANY app with a caret — focused or not. The wake deadline is the 16.7 ms
//! frame budget, NOT the 500 ms blink period. So this witness's two assertions
//! both fail on HEAD:
//!   1. the average `At` deadline is ~16.7 ms (≪ 500 ms) → the "cadence ≈ 500 ms"
//!      assertion FAILS;
//!   2. (corroboration) over ~1 s of advancing the caret's `visible` signal does
//!      toggle (the driver IS registered on HEAD after the caret-blink fix), so
//!      the toggle-count arm is a positive cross-check that the blink is alive at
//!      the right rate — it is the WAKE-CADENCE assertion that is load-bearing.
//!
//! ## What GREEN means (after the fix)
//!
//! The focus-gated runtime timer arms a 500 ms repeating interval on focus-gain.
//! `about_to_wait` min-folds that interval's deadline, so a focused field yields
//! `At(now + ~500 ms)` and the loop `WaitUntil`s it — waking ~2×/s, sleeping in
//! between. The `visible` signal toggles ~2× per second.
//!
//! ## DO NOT WEAKEN
//!
//! Do not relax the cadence band to admit ~16.7 ms, `#[ignore]`, or drop to a
//! toggle-only check (the toggle is GREEN on HEAD; the WAKE CADENCE is the
//! discriminating signal). Focus must be established through a REAL synthesized
//! click (MouseDown/MouseUp on the field centre), not a hand-rolled focus poke,
//! so the production focus→arm path is exercised.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, NextWake};
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_field};

// ── on_main singleton-worker serializer (verbatim idiom; see the sibling
//    production-mount witness `behav_caret_blink_registers_..._insert_dyn.rs`).

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

#[test]
fn focused_text_field_wakes_at_500ms_cadence_and_blinks_twice_per_second() {
    let (avg_at_ms, at_count, frame_budget_runs, toggles) = on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let body = || WidgetApp::root(column().child(text("label")).child(field));
        let app = WidgetApp::new_once(body);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let field_id = handle
            .widget_id()
            .expect("field minted a WidgetId on mount");
        let _ = {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let rect = h
                .widget_bounds(field_id)
                .expect("field must be laid out in its receiving window");
            let c = openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
            rect
        };

        let caret = handle.caret().expect("focused field has a Caret");
        let visible = caret.visible_signal();
        let v_start = visible.peek();
        let mut last = v_start;
        let mut toggles = 0usize;

        // Drive ~1 s of small idle frames; tally `At` deadlines + count the
        // caret `visible` toggles. We use SMALL (16 ms) advances so the
        // measured `At` deadline is the loop's NEXT-wake hint (≈ remaining time
        // to the next blink ≈ up to ~500 ms), NOT a coarse step. We tally only
        // `At` wakes and average their deadline-from-now.
        let mut at_count = 0usize;
        // On the synthetic clock the deadline is the countdown to the next
        // blink in 16 ms steps (500, 484, …, 36, 20 | 516, …): the correct
        // cadence passes <=33 ms ONCE per cycle (the 20 ms tail) and then
        // jumps back up. The bug's signature is a RUN of frame-budget wakes
        // (16.7, 16.7, …), so the arm counts consecutive pairs.
        let mut frame_budget_runs = 0usize; // consecutive `At` wakes both ~<=33 ms
        let mut previous_near = false;
        let mut sum_ms = 0.0f64;
        for _ in 0..64 {
            // The harness runs on its synthetic frame clock and a deadline is
            // an instant on THAT clock, so the arm reads `h.now()`, never the
            // wall clock.
            let before = h.now();
            if let NextWake::At(at) = h.advance(Duration::from_millis(16)) {
                at_count += 1;
                let dms = at.saturating_duration_since(before).as_secs_f64() * 1000.0;
                sum_ms += dms;
                let near = dms <= 33.0;
                if near && previous_near {
                    frame_budget_runs += 1;
                }
                previous_near = near;
            } else {
                previous_near = false;
            }
            let now = visible.peek();
            if now != last {
                toggles += 1;
                last = now;
            }
        }
        let avg = if at_count > 0 {
            sum_ms / at_count as f64
        } else {
            0.0
        };
        (avg, at_count, frame_budget_runs, toggles)
    });

    // ── PRIMARY (load-bearing) assertion: the wake cadence is ~500 ms, NOT
    //    the 16.7 ms frame budget. On HEAD every `At` deadline is ~16.7 ms, so
    //    every pair is a frame-budget run and `avg_at_ms` is ~16.7 → FAILS. ────
    assert!(
        at_count > 0,
        "expected the focused field to schedule deadline-based wakes (`At`); \
         observed none"
    );
    assert!(
        avg_at_ms >= 100.0 && frame_budget_runs == 0,
        "FRAMEWORK-SAFETY BUG (W2): a FOCUSED text field must wake the loop at \
         the ~500 ms blink cadence, NOT at 60 Hz. Observed avg `At` deadline = \
         {avg_at_ms:.1} ms across {at_count} `At` wakes, with {frame_budget_runs} \
         consecutive pairs at ~<=33 ms (frame-budget cadence). On current HEAD the blink \
         is an unconditionally-active AnimationTickable, so `about_to_wait` \
         returns `At(now + FRAME_BUDGET ≈ 16.7 ms)` = 60 Hz forever. The fix \
         (focus-gated 500 ms interval) must make the deadline ~500 ms.",
    );

    // ── Corroboration: the caret actually blinks (~2 Hz). Over ~1 s expect a
    //    couple of toggles. (This arm is GREEN on HEAD; it cross-checks that
    //    the fix keeps the blink alive at the right rate, not just sleeping.) ──
    assert!(
        toggles >= 1,
        "corroboration (W2): a focused field's caret `visible` signal should \
         toggle ~2×/s; observed {toggles} toggles across ~1 s."
    );
}
