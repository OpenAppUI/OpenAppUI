//! A row dragged out of a long list can be dropped anywhere in that list.
//!
//! Holding the drag near the list's edge scrolls it, and a long list builds only
//! the rows near its viewport. The row the drag came from leaves that range on
//! the way: the drag goes on, and the drop lands.

#![forbid(unsafe_code)]

use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_model::VecModel;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{input_recipe, Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_widget::{DragSourceDecl, DropDecl, Sizable, WidgetApp};
use openapp_widgets::{column, container, text::text_fn, ListView, ScrollController};
use std::time::Duration;

const ROW: f32 = 30.0;
const HEIGHT: f32 = 300.0;

/// Drag row 1 to `rest`, hold it there for two seconds, drop, and return
/// `(scroll offset, dropped value and the row it landed on)`.
fn drag_to(rest: Point) -> (f32, Option<(u32, u32)>) {
    let drop = Signal::new(None);
    let scroll = ScrollController::new();
    let app = WidgetApp::new_once({
        let (drop, scroll) = (drop.clone(), scroll.clone());
        move || {
            let list = ListView::new_live(
                VecModel::from((0..400u32).collect::<Vec<_>>()),
                move |value, _| {
                    let (taken, target, label) = (value.clone(), value.clone(), value);
                    let drop = drop.clone();
                    container()
                        .height(ROW)
                        .body(text_fn(move || format!("Row {:?}", label.get())))
                        .drag_source(DragSourceDecl::new(move |_| taken.peek().unwrap_or(0)))
                        .drop_target(
                            DropDecl::new(move |from: u32, _| {
                                drop.set(Some((from, target.peek().unwrap_or(0))))
                            })
                            .autoscroll(true),
                        )
                },
            )
            .scroll(scroll);
            WidgetApp::root(column().child(container().width(200.0).height(HEIGHT).body(list)))
        }
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 300.0,
        height: 400.0,
    })
    .unpainted()
    .install(app);
    for _ in 0..4 {
        let _ = h.tick();
    }
    let start = Point::new(60.0, ROW * 1.5);
    let buttons = (MouseButton::Left, Modifiers::NONE);
    h.dispatch_event(
        &input_recipe::MouseDown {
            pos: start,
            button: buttons.0,
            modifiers: buttons.1,
            click_count: 1,
        }
        .build(),
    );
    move_to(&mut h, Point::new(start.x, start.y + 20.0));
    move_to(&mut h, rest);
    for _ in 0..120 {
        let _ = h.advance(Duration::from_millis(16));
    }
    move_to(&mut h, Point::new(rest.x + 1.0, rest.y));
    h.dispatch_event(
        &input_recipe::MouseUp {
            pos: rest,
            button: buttons.0,
            modifiers: buttons.1,
        }
        .build(),
    );
    let _ = h.tick();
    (scroll.offset_signal().peek().y, drop.peek())
}

fn move_to(h: &mut HeadlessHarness<WidgetApp>, pos: Point) {
    h.dispatch_event(
        &input_recipe::MouseMove {
            pos,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    let _ = h.tick();
}

#[test]
fn a_drop_after_a_long_autoscroll_lands() {
    on_main(|| {
        let (offset, dropped) = drag_to(Point::new(60.0, HEIGHT - 4.0));
        assert!(
            offset > HEIGHT * 2.0,
            "the drag scrolled the list: {offset}"
        );
        let (from, to) = dropped.expect("the drop lands after the source row scrolled away");
        assert_eq!(from, 1);
        assert!(to > 20, "it landed on row {to}");
    });
}

/// The control: a short drag inside the viewport lands.
#[test]
fn a_drop_inside_the_viewport_lands() {
    on_main(|| {
        let (offset, dropped) = drag_to(Point::new(60.0, ROW * 4.5));
        assert_eq!(offset, 0.0);
        let (from, to) = dropped.expect("the drop lands");
        assert!(from == 1 && (2..10).contains(&to), "{from} landed on {to}");
    });
}
