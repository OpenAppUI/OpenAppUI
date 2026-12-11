//! **Card Y4 edge arm — NumberField steppers activate on a LEFT release
//! only.** The sixth control named by A3-01 (`number/mod.rs`'s `MouseUp`
//! stepper arm) that the T2 pointer-filter witness does not carry. Same
//! doctrine as its siblings: the observable is the bound `Signal<Option<i32>>` read
//! after the runtime tick; the gesture is two dispatched events at the
//! up-stepper hit-point; the LEFT arm proves that hit-point is live so the
//! RIGHT/MIDDLE no-op is a real button filter, not a dead gesture.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Point;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::MouseButton;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::number_field;

use crate::behav_t2_common::*;

fn rooted_number(initial: i32) -> (HeadlessHarness<WidgetApp>, Signal<Option<i32>>) {
    let val: Signal<Option<i32>> = Signal::new(Some(initial));
    let v = val.clone();
    let h = openapp_widget::build_arena::paint_build(|| {
        let v = v.clone();
        let root = move || WidgetApp::root(number_field(v.clone()).show_steppers(true));
        let mut h = {
            let __w606_mount_app = WidgetApp::new(root);
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = h.advance(std::time::Duration::from_millis(16));
        h
    });
    (h, val)
}

/// A point inside the UP stepper: the stepper cluster hugs the field's
/// right edge, its up half is the top portion. `right - 12, top + quarter`
/// lands inside it for the field's laid-out height (the LEFT arm proves the
/// point is live, so we are not pinning exact stepper geometry).
fn up_stepper_point(h: &HeadlessHarness<WidgetApp>) -> Point {
    let id = find_first_by_type(h, "NumberField");
    let b = bounds(h, id);
    Point::new(
        b.origin.x + b.size.width - 12.0,
        b.origin.y + b.size.height * 0.25,
    )
}

#[test]
fn number_field_left_release_steps_up() {
    on_main(|| {
        let (mut h, val) = rooted_number(5);
        let p = up_stepper_point(&h);
        press_release_at(&mut h, MouseButton::Left, p);
        assert_eq!(
            val.peek().unwrap(),
            6,
            "LEFT release on the up-stepper increments the bound value \
             (proves the hit-point is live — the point the RIGHT/MIDDLE \
             witnesses reuse)"
        );
    });
}

#[test]
fn number_field_right_release_does_not_step() {
    on_main(|| {
        let (mut h, val) = rooted_number(5);
        let p = up_stepper_point(&h);
        press_release_at(&mut h, MouseButton::Right, p);
        assert_eq!(
            val.peek().unwrap(),
            5,
            "A RIGHT release on the up-stepper must NOT change the value \
             (A3-01) — only a LEFT release drives the stepper"
        );
    });
}

#[test]
fn number_field_middle_release_does_not_step() {
    on_main(|| {
        let (mut h, val) = rooted_number(5);
        let p = up_stepper_point(&h);
        press_release_at(&mut h, MouseButton::Middle, p);
        assert_eq!(
            val.peek().unwrap(),
            5,
            "A MIDDLE release on the up-stepper must NOT change the value (A3-01)"
        );
    });
}
