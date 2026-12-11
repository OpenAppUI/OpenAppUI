//! Whole-window ink uses the receiving app's real ground, not transparent black.
use openapp_geo::{
    space::{Committed, Rect},
    Size,
};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{headless::HeadlessHarness, App, EventResult, UiEvent, WindowId};
use std::num::NonZeroU64;
struct GroundApp {
    ground: Color,
    ink: bool,
}
fn window() -> WindowId {
    WindowId::from_raw(NonZeroU64::new(672).unwrap())
}
impl App for GroundApp {
    fn primary_window(&self) -> WindowId {
        window()
    }
    fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
        EventResult::Ignored
    }
    fn clear_color(&self, receiving: WindowId) -> Color {
        assert_eq!(
            receiving,
            window(),
            "the app's actual window supplies its ground"
        );
        self.ground
    }
    fn draw(&mut self, receiving: WindowId, painter: &mut dyn Painter, _: Size) {
        assert_eq!(receiving, window());
        if self.ink {
            painter.fill_rect(
                Rect::<Committed>::new(2.0, 2.0, 10.0, 8.0),
                &Paint::Solid(Color::rgb(200, 60, 130)),
            );
        }
    }
}
#[test]
fn an_opaque_blank_window_has_zero_ink_against_its_own_ground() {
    for ground in [Color::rgb(10, 20, 30), Color::rgb(245, 246, 247)] {
        let mut h = HeadlessHarness::new(
            GroundApp { ground, ink: false },
            Size {
                width: 30.0,
                height: 30.0,
            },
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            h.count_window_ink(6),
            0,
            "an opaque clear cannot pass a content floor"
        );
        assert_eq!(h.count_non_background_pixels(0, 0, 30, 30, [0, 0, 0, 0], 6), 900,
            "positive discriminator: the former transparent-background measure really counts every clear pixel");
    }
}
#[test]
fn actual_ink_has_the_same_coverage_on_light_and_dark_window_grounds() {
    for ground in [Color::rgb(10, 20, 30), Color::rgb(245, 246, 247)] {
        let mut h = HeadlessHarness::new(
            GroundApp { ground, ink: true },
            Size {
                width: 30.0,
                height: 30.0,
            },
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            h.count_window_ink(6),
            80,
            "count the submitted 10 by 8 artwork, independent of the clear"
        );
    }
}
