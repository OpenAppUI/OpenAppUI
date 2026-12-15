//! **BUG 1 — BEHAVIORAL witness: a caret edit/move RESETS the blink phase, so
//! the caret stays SOLID while typing and resumes blinking ~500 ms after the
//! last keystroke.**
//!
//! ## What this pins
//!
//! Native-editor behavior: each keystroke (or caret move) shows the caret
//! SOLID and re-anchors the 500 ms blink idle. The caret must NOT flip to
//! hidden mid-keystroke just because the free-running 2 Hz timer happened to
//! reach its next toggle moments after the edit. It DOES resume blinking once
//! ~500 ms of inactivity elapses.
//!
//! ## Why it is RED on current HEAD (the bug)
//!
//! The focus-gated 500 ms blink interval free-runs off
//! `advance_intervals_at(now)`. An edit/move sets the caret `visible = true`
//! and (the retired approach) calls `IntervalHandle::resume()` to re-anchor
//! `next_fire`. But `resume()` re-anchors to wall-clock `Instant::now()`, NOT
//! the `now` the deterministic `advance_intervals_at(now)` seam fires the toggle
//! on. The two clocks DIVERGE — the headless harness advances a SYNTHETIC clock
//! independently of wall time (a long-running session, here modeled by a few
//! seconds of idle advancing). Once they have diverged, a keystroke's `resume()`
//! re-anchor (`Instant::now()_wall + 500 ms`) lands far in the SYNTHETIC clock's
//! PAST, so it does not push the next toggle out at all: the very next short
//! advance fires `on_blink_tick`, which flips `visible` to `false` only a few ms
//! after the keystroke. So the "still solid after a keystroke + short advance"
//! assertion FAILS on HEAD. (In a real session the same fragility surfaces
//! whenever the keystroke-time wall clock and the loop's interval-drive clock
//! drift — the gate removes the dependency on the two clocks agreeing.)
//!
//! ## What GREEN means (after the fix)
//!
//! On a caret edit/move the runtime sets a `caret_activity_pending` flag at the
//! dispatch edge (and shows the caret SOLID). The NEXT blink fire CONSUMES the
//! flag and SKIPS that toggle; because the timer already re-anchored
//! `next_fire = now + period` for that fire, the next scheduled fire — a full
//! period later — is the first that actually toggles. A keystroke followed by a
//! short advance therefore leaves the caret SOLID; sitting idle past a full
//! period resumes the blink. This is clock-independent (it compares no instants
//! across the headless synthetic-clock and the wall-clock interval drives).
//!
//! ## DO NOT WEAKEN
//!
//! Do not `#[ignore]`, drop the post-keystroke "still visible" assertion, or
//! relax the post-idle "resumes blinking" assertion (it proves the gate is a
//! pause, not a permanent freeze). The keystroke must travel the production
//! `dispatch_event(TextInput)` path (which raises `damage_caret` → the runtime's
//! caret-activity edge), not a hand-poked signal.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_field};

// ── on_main singleton-worker serializer (verbatim idiom; see
//    `behav_caret_blink_2hz_when_focused.rs`). The openapp-signals runtime is
//    main-thread-pinned, so every body that touches it runs on one worker.

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

fn caret_visible(h: &HeadlessHarness<WidgetApp>) -> bool {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_visible_for_test()
        .expect("a caret-bearing field is focused")
}

#[test]
fn keystroke_keeps_caret_solid_then_blink_resumes_after_idle() {
    let (solid_after_keystroke, toggled_after_idle) = on_main(|| {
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

        // Model a long-running session: drive ~4 s of idle frames so the
        // headless SYNTHETIC interval clock diverges from wall time (the
        // condition under which the retired `resume()` wall-clock re-anchor is
        // unreliable). The blink free-runs through this; phase here is "don't
        // care" — the keystroke below re-establishes SOLID.
        for _ in 0..250 {
            let _ = h.advance(Duration::from_millis(16));
        }

        // Inject a real keystroke through the production dispatch path. This
        // mutates the model AND raises `damage_caret` → the runtime's caret
        // activity edge (sets the caret SOLID + records the activity instant on
        // the firing clock).
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "x".to_string(),
            }
            .build(),
        );
        assert!(
            caret_visible(&h),
            "precondition: a keystroke shows the caret SOLID immediately",
        );

        // Advance only a SHORT interval — far less than the 500 ms blink period
        // (96 ms across 6 small frames, mirroring a real loop's wakes just after
        // a keystroke). With the activity reset anchored on the firing clock the
        // toggle is SUPPRESSED, so the caret stays SOLID. On HEAD the `resume()`
        // re-anchor (anchored to wall time, now far behind the synthetic clock)
        // fails to push the toggle out, so the caret flips to hidden within ~32 ms
        // of the keystroke.
        let mut solid_after_keystroke = true;
        for _ in 0..6 {
            let _ = h.advance(Duration::from_millis(16));
            if !caret_visible(&h) {
                solid_after_keystroke = false;
            }
        }

        // Now sit IDLE well past a full blink period (no further activity). The
        // gate expires (now - last_activity >= 500 ms), so the blink RESUMES: a
        // toggle fires and `visible` flips. Watch across the period for any flip
        // (the exact toggle frame depends on the residual phase).
        let before_idle = caret_visible(&h);
        let mut toggled_after_idle = false;
        for _ in 0..40 {
            let _ = h.advance(Duration::from_millis(16));
            if caret_visible(&h) != before_idle {
                toggled_after_idle = true;
            }
        }

        (solid_after_keystroke, toggled_after_idle)
    });

    assert!(
        solid_after_keystroke,
        "BUG 1 (caret disappears while typing): a keystroke must RESET the blink \
         phase so the caret stays SOLID through continuous typing. Observed the \
         caret HIDDEN a short interval after a keystroke — the free-running 2 Hz \
         timer toggled it off mid-edit (the `resume()` re-anchor uses wall-clock \
         `Instant::now()`, which diverges from the clock the blink fires on, so \
         it does not actually push the toggle out). Fix: flag a caret-activity \
         edge and have the NEXT blink fire CONSUME it + SKIP one toggle (leaning \
         on the timer's own per-fire `next_fire = now + period` re-anchor — \
         clock-independent, no cross-clock instant comparison).",
    );
    assert!(
        toggled_after_idle,
        "BUG 1 corroboration: the activity reset must be a PAUSE, not a freeze — \
         after ~500 ms of inactivity the blink must RESUME (the caret toggles \
         again). Observed no toggle after a full idle period.",
    );
}
