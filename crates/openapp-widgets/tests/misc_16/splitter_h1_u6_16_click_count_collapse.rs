//! Heat 1 lane A — U6-16: Splitter's collapse double-click reads
//! `MouseDown.click_count` from the one ClickCounter (500 ms / 4 px, the same
//! rhythm that selects a word in a text field) instead of a private clock
//! latch (400 ms / 6 px).
//!
//! - presses stamped count 1, 1 back to back are two single clicks: no
//!   collapse (the private latch collapsed them by its own clock);
//! - two raw presses 450 ms apart are ONE double-click to the translator, so
//!   they collapse (the private 400 ms window refused them);
//! - guard: the third press of a triple-click starts afresh (`% 2`), so a
//!   triple-click on a seam that a collapse left on top of its neighbour does
//!   not restore the collapsed pane;
//! - the mechanism arm (no `clock::now` / `Instant` in splitter.rs) lives in
//!   `ap15_h1_input_doors::u6_16_splitter_reads_no_clock`.
//!
//! The observable is the bound weight vector: a collapse folds one adjacent
//! weight to exactly zero.

use crate::common::{on_main, test_box, TestBox};
use openapp_geo::Size;
use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_widgets::{Orientation, Splitter};
use std::time::Duration;

type Point = openapp_geo::Point;
const VIEW: Size = Size {
    width: 900.0,
    height: 300.0,
};

fn panes(n: usize) -> Vec<TestBox> {
    (0..n).map(|_| test_box(50.0, 50.0)).collect()
}

fn mounted(
    weights: Vec<f32>,
) -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    Signal<Vec<f32>>,
) {
    let sizes = Signal::new(weights.clone());
    let bound = sizes.clone();
    let n = weights.len();
    let mut h = openapp_widgets_testkit::mount(VIEW, move || {
        Splitter::new(panes(n))
            .orientation(Orientation::Horizontal)
            .sizes(bound)
            .collapsible(true)
    });
    for _ in 0..3 {
        let _ = h.tick();
    }
    (h, sizes)
}

fn collapsed(weights: &[f32]) -> bool {
    weights.contains(&0.0)
}

fn raw_click(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    at: Point,
) {
    h.raw_mouse(MouseButton::Left, true, at, Modifiers::NONE);
    h.raw_mouse(MouseButton::Left, false, at, Modifiers::NONE);
}

#[test]
fn two_single_clicks_do_not_collapse() {
    on_main(|| {
        let (mut h, sizes) = mounted(vec![1.0, 4.0]);
        let seam = Point::new(180.0, 150.0);
        for _ in 0..2 {
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: seam,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: seam,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        }
        let _ = h.tick();
        assert!(
            !collapsed(&sizes.peek()),
            "U6-16: two presses stamped click_count 1 are two single clicks — the seam must not collapse \
             (a private clock latch fused them); weights {:?}",
            sizes.peek()
        );
    });
}

#[test]
fn two_raw_presses_450_ms_apart_are_one_double_click_and_collapse() {
    on_main(|| {
        let (mut h, sizes) = mounted(vec![1.0, 4.0]);
        let seam = Point::new(180.0, 150.0);
        raw_click(&mut h, seam);
        let _ = h.advance(Duration::from_millis(450));
        raw_click(&mut h, seam);
        assert!(
            collapsed(&sizes.peek()),
            "U6-16: the translator's ClickCounter (500 ms) makes these presses a double-click, the same \
             rhythm that selects a word in a text field — the seam must collapse; weights {:?}",
            sizes.peek()
        );
    });
}

#[test]
fn a_triple_click_does_not_restore() {
    on_main(|| {
        // Panes 2:1:2 → seams at 360 and 540. The double-click on seam 0
        // collapses the smaller neighbour (pane 1), which puts seam 1 on top of
        // seam 0 at x = 360: the third press still lands on a seam.
        let (mut h, sizes) = mounted(vec![2.0, 1.0, 2.0]);
        let seam = Point::new(360.0, 150.0);
        raw_click(&mut h, seam);
        raw_click(&mut h, seam);
        let after_double = sizes.peek();
        assert!(
            collapsed(&after_double),
            "premise: the double-click collapses; weights {after_double:?}"
        );
        raw_click(&mut h, seam);
        assert_eq!(
            sizes.peek(),
            after_double,
            "U6-16 guard: the third press of a triple-click starts afresh (click_count % 2), it must not \
             restore the collapsed pane"
        );
    });
}
