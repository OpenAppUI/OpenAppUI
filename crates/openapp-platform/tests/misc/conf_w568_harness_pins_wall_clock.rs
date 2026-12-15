//! **The headless harness pins the wall clock a painted string reads**
//! (card `w5-68`).
//!
//! The DevTools recorder named its trace `devtools-input-<unix secs>.trace`
//! from `SystemTime::now()` and painted that name, so its golden changed
//! whenever the second ticked. Anything a person reads as a date or a name
//! comes from [`clock::system_now`]: the real clock in production, and under a
//! `HeadlessHarness` the pinned [`clock::HARNESS_WALL_EPOCH_SECS`] advanced by
//! exactly the synthetic time — restored when the harness drops.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::clock;
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{App, EventResult, UiEvent, WindowId};

struct Blank;

impl App for Blank {
    fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
}

#[test]
fn a_harness_pins_system_now_and_advances_it_with_the_synthetic_clock() {
    let epoch = UNIX_EPOCH + Duration::from_secs(clock::HARNESS_WALL_EPOCH_SECS);
    {
        let mut h = HeadlessHarness::new(Blank, DEFAULT_SIZE);
        assert_eq!(
            clock::system_now(),
            epoch,
            "under a harness, system_now is the pinned wall epoch"
        );
        let _ = h.advance(Duration::from_millis(1_500));
        assert_eq!(
            clock::system_now(),
            epoch + Duration::from_millis(1_500),
            "system_now advances by exactly the synthetic time"
        );
    }
    let real = clock::system_now();
    assert!(
        real.duration_since(epoch)
            .is_ok_and(|d| d > Duration::from_secs(86_400))
            && real <= SystemTime::now(),
        "after the harness drops, system_now is the real clock again"
    );
}
