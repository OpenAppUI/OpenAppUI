//! A vertical scroll link follows the controller's own scroll commands.
//!
//! Two viewports linked with `ScrollController::link_vertical` stay together
//! when either one is moved through a controller command (`scroll_to`,
//! `scroll_by`, `scroll_to_top`, `scroll_to_bottom`, `ensure_visible`), with
//! no extra call from the application. The follower keeps its own horizontal
//! offset and its own clamp, and a follower that had to clamp does not pull
//! the commanded viewport back.

use openapp_geo::space::{Content, Point, Rect};
use openapp_geo::Size;
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_test_worker::on_main;
use openapp_widget::ScrollController;

type ScrollPoint = Point<Content>;

/// Two controllers with a 100-tall viewport: `a` over 1000 of content, `b`
/// over `b_content`. They start at different horizontal offsets.
fn pair(b_content: f32) -> (ScrollController, ScrollController) {
    let a = ScrollController::new();
    let b = ScrollController::new();
    for (controller, height) in [(&a, 1000.0), (&b, b_content)] {
        controller.set_content_size_for_test(Size {
            width: 200.0,
            height,
        });
        controller.set_viewport_size_for_test(Size {
            width: 100.0,
            height: 100.0,
        });
    }
    a.scroll_to(ScrollPoint::new(10.0, 0.0));
    b.scroll_to(ScrollPoint::new(30.0, 0.0));
    (a, b)
}

fn y(controller: &ScrollController) -> f32 {
    controller.offset_signal().peek().y
}

// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=behavioural; mechanism=a controller scroll command on one linked viewport moves the other at the next flush, in both directions
#[test]
fn every_scroll_command_moves_the_linked_viewport() {
    on_main(|| {
        SignalScope::new().run(|| {
            let (a, b) = pair(1000.0);
            let _link = a.link_vertical(&b);
            SignalRuntime::flush();

            a.scroll_to(ScrollPoint::new(10.0, 200.0));
            SignalRuntime::flush();
            assert_eq!(
                b.offset_signal().peek(),
                ScrollPoint::new(30.0, 200.0),
                "scroll_to: the follower takes the vertical offset and keeps its own horizontal one"
            );

            b.scroll_by(ScrollPoint::new(0.0, 150.0));
            SignalRuntime::flush();
            assert_eq!(
                y(&a),
                350.0,
                "scroll_by on the second viewport moves the first"
            );
            assert_eq!(a.offset_signal().peek().x, 10.0);

            a.scroll_to_bottom();
            SignalRuntime::flush();
            assert_eq!(y(&b), 900.0, "scroll_to_bottom");

            b.scroll_to_top();
            SignalRuntime::flush();
            assert_eq!(y(&a), 0.0, "scroll_to_top");

            a.ensure_visible(Rect::<Content>::new(0.0, 500.0, 10.0, 10.0));
            SignalRuntime::flush();
            assert_eq!(
                y(&a),
                410.0,
                "precondition: the reveal moved its own viewport"
            );
            assert_eq!(y(&b), 410.0, "ensure_visible");
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=behavioural; mechanism=the follower clamps against its own extents and its clamp does not move the commanded viewport
#[test]
fn a_clamped_follower_does_not_pull_the_commanded_viewport_back() {
    on_main(|| {
        SignalScope::new().run(|| {
            // `b` can scroll to 200 at most.
            let (a, b) = pair(300.0);
            let _link = a.link_vertical(&b);
            SignalRuntime::flush();

            a.scroll_to(ScrollPoint::new(10.0, 450.0));
            SignalRuntime::flush();
            SignalRuntime::flush();
            assert_eq!(y(&b), 200.0, "the follower stops at its own end");
            assert_eq!(
                y(&a),
                450.0,
                "the commanded viewport stays where it was put"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=behavioural; mechanism=dropping the link ends the following of scroll commands
#[test]
fn a_dropped_link_stops_following_scroll_commands() {
    on_main(|| {
        SignalScope::new().run(|| {
            let (a, b) = pair(1000.0);
            let link = a.link_vertical(&b);
            SignalRuntime::flush();
            drop(link);

            a.scroll_to(ScrollPoint::new(10.0, 200.0));
            SignalRuntime::flush();
            assert_eq!(y(&b), 0.0);
        });
    });
}
