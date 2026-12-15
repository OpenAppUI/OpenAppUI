//! A bounded attempt must distinguish quiescence from exhaustion.
use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::{headless::HeadlessHarness, App, EventResult, NextWake, UiEvent, WindowId};
use std::time::Duration;

struct Debt {
    remaining: u32,
    draws: u32,
    dirty: bool,
}
impl App for Debt {
    fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {
        self.draws += 1;
    }
    fn window_needs_redraw(&self, _: WindowId) -> bool {
        self.dirty
    }
    fn about_to_wait(&mut self) -> NextWake {
        if self.remaining == 0 {
            NextWake::Idle
        } else {
            self.remaining -= 1;
            NextWake::Soon
        }
    }
}
#[test]
#[should_panic(expected = "HeadlessHarness::settle")]
fn exhausting_the_clock_settle_budget_is_a_failure() {
    let mut h = HeadlessHarness::new(
        Debt {
            remaining: u32::MAX,
            draws: 0,
            dirty: false,
        },
        Size {
            width: 16.0,
            height: 16.0,
        },
    );
    h.settle(Duration::from_millis(16), 3);
}
#[test]
#[should_panic(expected = "HeadlessHarness::settle")]
fn a_zero_budget_cannot_claim_a_settled_frame() {
    let mut h = HeadlessHarness::new(
        Debt {
            remaining: 0,
            draws: 0,
            dirty: false,
        },
        Size {
            width: 16.0,
            height: 16.0,
        },
    );
    h.settle(Duration::from_millis(16), 0);
}
#[test]
fn a_finite_cascade_stops_at_its_first_quiescent_frame() {
    let mut h = HeadlessHarness::new(
        Debt {
            remaining: 2,
            draws: 0,
            dirty: false,
        },
        Size {
            width: 16.0,
            height: 16.0,
        },
    );
    assert_eq!(h.settle(Duration::from_millis(16), 5), 3);
    assert_eq!(
        h.app().draws,
        3,
        "no extra frame after the first idle result"
    );
}
#[test]
fn counted_frames_keep_the_clock_fixed_and_their_exact_count() {
    let mut h = HeadlessHarness::new(
        Debt {
            remaining: u32::MAX,
            draws: 0,
            dirty: false,
        },
        Size {
            width: 16.0,
            height: 16.0,
        },
    );
    let before = openapp_platform::clock::now();
    for _ in 0..3 {
        h.tick();
    }
    assert_eq!(h.app().draws, 3);
    assert_eq!(openapp_platform::clock::now(), before);
}

#[test]
#[should_panic(expected = "HeadlessHarness::settle")]
fn quiescence_only_at_the_limit_does_not_pass_the_perf_contract() {
    let mut h = HeadlessHarness::new(
        Debt {
            remaining: 2,
            draws: 0,
            dirty: false,
        },
        Size {
            width: 16.0,
            height: 16.0,
        },
    );
    h.settle(Duration::from_millis(16), 3);
}

#[test]
#[should_panic(expected = "HeadlessHarness::settle")]
fn an_idle_wake_does_not_hide_outstanding_paint_debt() {
    let mut h = HeadlessHarness::new(
        Debt {
            remaining: 0,
            draws: 0,
            dirty: true,
        },
        Size {
            width: 16.0,
            height: 16.0,
        },
    );
    h.settle(Duration::from_millis(16), 3);
}
