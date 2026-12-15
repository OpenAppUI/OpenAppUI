//! **Blink wall-clock cadence pin — migrated to the focus-gated-blink path.**
//!
//! ## History (Gen-1 → focus-gated rewrite)
//!
//! P3.5 SA62 J4 originally pinned the blink against a per-caret blink-driver
//! `AnimationTickable` hand-ticked via a __test-support driver seam. The clean
//! caret/editing redesign RETIRED that Gen-1 apparatus: the blink is now a
//! focus-gated 500 ms `interval()` the runtime arms on focus-gain
//! (`Runtime::arm_blink_timer`) and drains through `Runtime::advance_intervals_at`
//! → `Runtime::on_blink_tick`. `on_blink_tick` emits the SAME `blink::toggle`
//! trace event the J4 pin reads. This file re-pins BOTH J4 wall-clock properties
//! against the new path, through a REAL focused field driven on the
//! `HeadlessHarness` synthetic interval clock (no hand-ticked driver, no Gen-1
//! symbol).
//!
//! ## What this pins
//!
//! - **J4.a (NTP-correction defense / monotonic clock)** — every `blink::toggle`
//!   the focus-gated interval emits stamps its `wall_time_ns` from
//!   `openapp_trace::__now_ns` (monotonic), NOT `SystemTime`. The captured
//!   `wall_time_ns` sequence across many blink periods is non-decreasing.
//!
//! - **J4.b (long-idle resumption — catch-up-storm defense)** — the J3 re-anchor
//!   now lives in `TimerEntry::tick` (`timer.rs`: `next_fire = now + period`,
//!   NEVER a `while accum >= period` loop). A single long `advance(delta)`
//!   covering ≥2 periods fires the interval AT MOST ONCE → at most one
//!   `blink::toggle`. A naive catch-up loop would burst N toggles.
//!
//! ## AP#18 load-bearing analysis
//!
//! - J4.a fails if `on_blink_tick`'s `blink::toggle` ever sourced its timestamp
//!   from a non-monotonic clock (the captured `wall_time_ns` sequence would be
//!   non-monotonic). The monotonic-stamp contract is `openapp_trace::__now_ns`.
//! - J4.b fails if the interval re-anchor in `TimerEntry::tick` is replaced with
//!   a catch-up loop — the single long-idle `advance` would emit ≥2 toggles.
//!
//! ## Determinism
//!
//! Synthetic interval clock (`HeadlessHarness::advance` anchors a
//! `synthetic_clock` and steps it by the supplied `delta`). No real sleeps; the
//! J4.b assertion is a discrete-event property of `advance_intervals_at`.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_trace::{TestSubscriber, TraceKind};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_field};

use openapp_test_worker::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};
const PERIOD: Duration = Duration::from_millis(500);

/// Build a focused TextField app. Focuses the field through the production click
/// path so the focus-gated blink interval arms.
fn focused_field_app() -> HeadlessHarness<WidgetApp> {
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

    let field_id = handle.widget_id().expect("field minted a WidgetId");
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = field_id;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let field_id: WidgetId = __w606_input_1;

        let rect = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .native_bounds_for_test(field_id)
            .expect("field laid out in native window");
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
    h
}

/// **J4.a — focus-gated blink emits monotonic `wall_time_ns`.**
///
/// Closed by the focus-gated rewrite: `on_blink_tick`'s `blink::toggle` event's
/// `wall_time_ns` is recorded by `openapp_trace::__now_ns` (monotonic). Drives
/// many blink periods through the synthetic interval clock; collects every
/// `blink::toggle`; asserts the captured `wall_time_ns` is non-decreasing across
/// the sequence (the monotonic-clock contract).
#[test]
fn seam_wall_clock_j4_blink_focus_gated_emits_monotonic_wall_time() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut h = focused_field_app();

        let sub = TestSubscriber::install();
        // 30 blink periods — the focus-gated interval fires once per period,
        // producing ~30 toggles.
        for _ in 0..30 {
            let _ = h.advance(PERIOD);
        }
        let records = sub.subscriber().records();
        let toggle_times: Vec<u64> = records
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "blink::toggle")
            .map(|r| r.wall_time_ns)
            .collect();
        assert!(
            !toggle_times.is_empty(),
            "expected at least one blink::toggle event over 30 blink periods of a \
             FOCUSED field — the focus-gated interval must fire (init armed by \
             arm_blink_timer on focus-gain, drained through advance_intervals_at \
             → on_blink_tick)"
        );
        // Monotonicity: every successive wall_time_ns >= predecessor. This is the
        // J4.a monotonic-clock contract — `on_blink_tick` emits through
        // `openapp_trace::event!`, whose `wall_time_ns` is stamped by the
        // monotonic `__now_ns`, never `SystemTime`.
        for window in toggle_times.windows(2) {
            assert!(
                window[1] >= window[0],
                "blink::toggle wall_time_ns must be non-decreasing: \
                 saw {} -> {}",
                window[0],
                window[1]
            );
        }
    });
}

/// **J4.b — focus-gated blink does not catch-up-storm on a long idle.**
///
/// Closed by the focus-gated rewrite: the J3 re-anchor lives in
/// `TimerEntry::tick` (`next_fire = now + period`, NOT a `while accum >= period`
/// loop). Warms up a few periods; then a SINGLE `advance` covering ≥2 periods
/// (a long idle resume) must emit ≤1 `blink::toggle`.
#[test]
fn seam_wall_clock_j4_blink_focus_gated_no_catch_up_storm_on_idle_resume() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut h = focused_field_app();

        let mut sub = TestSubscriber::install();
        // Warmup: 5 ticks at period/2 each — produces ~2 toggles (baseline that
        // proves the interval is live before we test the idle-resume).
        for _ in 0..5 {
            let _ = h.advance(PERIOD / 2);
        }
        let warmup_count = sub
            .subscriber()
            .records()
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "blink::toggle")
            .count();
        assert!(
            warmup_count >= 1,
            "discriminator: the focus-gated interval must blink during warmup \
             (got {warmup_count}) — proves the no-storm assertion below tests the \
             re-anchor, not a dead blink"
        );

        // Drain — we want only the resume tick's events.
        let _ = sub.subscriber_mut().drain();

        // Idle resumption: ONE advance with a delta covering ≥2 periods. A naive
        // catch-up loop would fire the interval (and toggle) 2+ times; the
        // `TimerEntry::tick` re-anchor fires it ≤1 time.
        let _ = h.advance(PERIOD * 2 + Duration::from_millis(100));
        let resume_records = sub.subscriber().records();
        let resume_toggles: usize = resume_records
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "blink::toggle")
            .count();

        assert!(
            resume_toggles <= 1,
            "J3 long-idle resume must emit ≤1 blink toggle through the focus-gated \
             interval (got {}, warmup baseline was {}). The re-anchor in \
             TimerEntry::tick sets next_fire = now + period rather than looping \
             over missed periods.",
            resume_toggles,
            warmup_count
        );
    });
}
