//! **Two harnesses on one thread each act under their own clock** (card
//! `w6-06a`).
//!
//! The thread's clock override is STICKY: entering a harness door installs that
//! harness's clock (and wall anchor) and leaves it installed; code a test runs
//! directly between two harness calls sees the clock of the harness that acted
//! LAST; the value from before the first harness comes back when the last live
//! harness on the thread drops. Before w6-06a the override was written at
//! construction, at every clock step and in `Drop` by each harness — the second
//! harness's construction moved the first's clock, and drops restored in the
//! wrong order.
//!
//! Each leg runs on its own nextest process thread, so the pre-harness override
//! is `None`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use openapp_geo::Size;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::headless_session::SessionHarness;
use openapp_platform::{App, EventResult, NextWake, UiEvent, WindowId};

const WIN: Size = Size {
    width: 16.0,
    height: 16.0,
};

/// Records the framework clock (`clock::now()`) every time it draws.
struct ClockApp {
    seen: Rc<Cell<Option<Instant>>>,
}

impl App for ClockApp {
    fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, size: Size) {
        self.seen.set(Some(openapp_platform::clock::now()));
        painter.fill_rect(
            openapp_geo::space::Rect::<openapp_geo::space::Committed>::new(
                0.0,
                0.0,
                size.width,
                size.height,
            ),
            &Paint::Solid(Color::rgb(0, 0, 0)),
        );
    }
    fn about_to_wait(&mut self) -> NextWake {
        NextWake::Idle
    }
}

fn harness() -> (HeadlessHarness<ClockApp>, Rc<Cell<Option<Instant>>>) {
    let seen = Rc::new(Cell::new(None));
    let h = HeadlessHarness::new(
        ClockApp {
            seen: Rc::clone(&seen),
        },
        WIN,
    );
    (h, seen)
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=the acting harness's clock is the thread's clock while it acts
#[test]
fn interleaved_harnesses_each_see_their_own_clock() {
    let (mut a, a_seen) = harness();
    let (mut b, b_seen) = harness();
    let mut failures = Vec::new();
    let _ = a.tick();
    if a_seen.get() != Some(a.now()) {
        failures.push(format!(
            "A's first tick after B was built: A's app read {:?}, A's clock is {:?}",
            a_seen.get(),
            a.now()
        ));
    }
    let _ = b.advance(Duration::from_secs(1));
    let _ = a.advance(Duration::from_millis(10));
    if a_seen.get() != Some(a.now()) {
        failures.push(format!(
            "A after B advanced 1 s: A's app read {:?}, A's clock is {:?}",
            a_seen.get(),
            a.now()
        ));
    }
    let _ = b.tick();
    if b_seen.get() != Some(b.now()) {
        failures.push(format!(
            "B's tick: B's app read {:?}, B's clock is {:?}",
            b_seen.get(),
            b.now()
        ));
    }
    assert!(
        failures.is_empty(),
        "[w6-06a interleaved]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=sticky — code between calls sees the last acting harness; the pre-harness value returns after the last drop
#[test]
fn between_calls_the_last_acting_harness_owns_the_clock() {
    assert_eq!(
        openapp_platform::clock::override_now(),
        None,
        "a fresh test thread has no override"
    );
    let (mut a, _) = harness();
    let (mut b, _) = harness();
    let _ = a.advance(Duration::from_millis(5));
    let _ = b.advance(Duration::from_millis(500));
    let mut failures = Vec::new();
    if openapp_platform::clock::now() != b.now() {
        failures.push(format!(
            "after A then B acted, code between calls read {:?}, want B's clock {:?}",
            openapp_platform::clock::now(),
            b.now()
        ));
    }
    let _ = a.tick();
    if openapp_platform::clock::now() != a.now() {
        failures.push(format!(
            "after A acted again, code between calls read another clock than A's {:?}",
            a.now()
        ));
    }
    drop(a);
    drop(b);
    if openapp_platform::clock::override_now().is_some() {
        failures.push(format!(
            "after both harnesses dropped the override is {:?}, want the pre-harness None",
            openapp_platform::clock::override_now()
        ));
    }
    assert!(
        failures.is_empty(),
        "[w6-06a sticky]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=a session harness beside a headless harness goes through the same clock owner
#[test]
fn a_session_harness_beside_a_headless_harness() {
    let (mut a, a_seen) = harness();
    let session = SessionHarness::new(ClockApp {
        seen: Rc::new(Cell::new(None)),
    });
    let mut failures = Vec::new();
    let _ = a.tick();
    if a_seen.get() != Some(a.now()) {
        failures.push(format!(
            "A's tick after a SessionHarness was built: A's app read {:?}, A's clock is {:?}",
            a_seen.get(),
            a.now()
        ));
    }
    // A moves on while the session is alive; the session's drop must not hand
    // the thread an older clock (before w6-06a it restored the value it saved
    // at construction — A's clock from back then).
    let _ = a.advance(Duration::from_millis(40));
    drop(session);
    let _ = a.tick();
    if a_seen.get() != Some(a.now()) {
        failures.push(format!(
            "A's tick after the session dropped: read {:?}, want {:?}",
            a_seen.get(),
            a.now()
        ));
    }
    drop(a);
    if openapp_platform::clock::override_now().is_some() {
        failures.push("after both dropped the override is not the pre-harness None".into());
    }
    assert!(
        failures.is_empty(),
        "[w6-06a session]\n{}",
        failures.join("\n")
    );
}

/// The perf witness pins WORK (w5-59 idiom): the clock slots are written only
/// when the acting clock changes. `advance` (a door that runs a tick through
/// other doors) writes exactly once — the new time; a bare `tick` of the
/// already-installed harness writes nothing; a switch to another harness
/// writes once.
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=perf-witness; mechanism=a door re-installs nothing; one write per clock change
#[test]
fn the_clock_is_written_once_per_change() {
    use openapp_platform::clock_scope::installs_for_test;
    let (mut a, _) = harness();
    let (mut b, _) = harness();
    let _ = a.tick();
    let mut failures = Vec::new();
    let before = installs_for_test();
    let _ = a.advance(Duration::from_millis(16));
    if installs_for_test() - before != 1 {
        failures.push(format!(
            "advance wrote the clock {} times, want 1",
            installs_for_test() - before
        ));
    }
    let before = installs_for_test();
    let _ = a.tick();
    {
        let __w606_frame_count: u64 = 3;
        let _ = a.now();
        for _ in 0..__w606_frame_count {
            let _ = a.tick();
        }
    };
    if installs_for_test() != before {
        failures.push(format!(
            "bare ticks of the installed harness wrote {} times, want 0",
            installs_for_test() - before
        ));
    }
    let before = installs_for_test();
    let _ = b.tick();
    let _ = a.tick();
    if installs_for_test() - before != 2 {
        failures.push(format!(
            "B acts, then A acts: {} writes, want 2",
            installs_for_test() - before
        ));
    }
    assert!(
        failures.is_empty(),
        "[w6-06a work]\n{}",
        failures.join("\n")
    );
}

/// `app()` / `app_mut()` are doors too: a test that reaches into the app
/// (`h.app_mut().runtime_mut(..).tick(..)`) runs framework code on THIS
/// harness's clock, even right after another harness acted. They return plain
/// references; the install is sticky.
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=the app accessors install their harness's clock
#[test]
fn the_app_accessors_install_their_harness_clock() {
    let (mut a, _) = harness();
    let (mut b, _) = harness();
    let _ = a.advance(Duration::from_millis(3));
    let mut failures = Vec::new();
    let _ = b.advance(Duration::from_millis(700));
    let _ = a.app_mut();
    if openapp_platform::clock::now() != a.now() {
        failures.push("after B acted, `a.app_mut()` left B's clock installed".to_string());
    }
    let _ = b.tick();
    let _ = a.app();
    if openapp_platform::clock::now() != a.now() {
        failures.push("after B acted, `a.app()` left B's clock installed".to_string());
    }
    assert!(
        failures.is_empty(),
        "[w6-06a accessors]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=probe installation enters the acting harness clock without painting
#[test]
fn native_fill_observation_enters_its_harness_clock_without_a_tick() {
    assert_eq!(openapp_platform::clock::override_now(), None);
    let (mut a, _) = harness();
    let (mut b, _) = harness();
    let _ = a.advance(Duration::from_millis(5));
    let a_now = a.now();
    let _ = b.advance(Duration::from_millis(500));
    let b_now = b.now();
    assert_ne!(
        a_now, b_now,
        "the two clock sources must be distinguishable"
    );
    a.observe_native_fills(openapp_paint::test_support::NativeFillProbe::default());
    assert_eq!(
        openapp_platform::clock::now(),
        a_now,
        "observing A enters A's clock before any tick or other A door"
    );
    b.observe_native_fills(openapp_paint::test_support::NativeFillProbe::default());
    assert_eq!(
        openapp_platform::clock::now(),
        b_now,
        "observing B installs B's clock independently"
    );
    drop(a);
    drop(b);
    assert_eq!(openapp_platform::clock::override_now(), None);
}
