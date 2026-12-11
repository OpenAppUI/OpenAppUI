//! A boxed widget answers the keyboard-activation questions its widget
//! answers.
//!
//! `Box<dyn Widget>` is itself a `Widget`, and a wrapper that keeps its child
//! as a box asks the box. The per-event readers (`handle`, `is_focusable`,
//! `activates_on_space_enter`, `activates_on_enter`, …) answer for the widget
//! inside; a box that answered with the trait defaults would turn a wrapped
//! button into a control Space and Enter no longer press.

use openapp_widget::{PaintCtx, Renderable, Widget};

/// A control with the two activation answers the test chooses.
struct Control {
    space: bool,
    enter: bool,
}
impl Renderable for Control {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Control {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Control"
    }
    fn activates_on_space_enter(&self) -> bool {
        self.space
    }
    fn activates_on_enter(&self) -> bool {
        self.enter
    }
}

fn boxed(space: bool, enter: bool) -> Box<dyn Widget> {
    Box::new(Control { space, enter })
}

#[test]
fn a_boxed_button_shaped_control_is_pressed_by_space_and_enter() {
    let control = boxed(true, true);
    assert!(Widget::activates_on_space_enter(&control));
    assert!(Widget::activates_on_enter(&control));
}

#[test]
fn a_boxed_space_only_control_keeps_enter_for_the_default_button() {
    let control = boxed(true, false);
    assert!(Widget::activates_on_space_enter(&control));
    assert!(!Widget::activates_on_enter(&control));
}

#[test]
fn a_boxed_enter_only_control_is_not_pressed_by_space() {
    let control = boxed(false, true);
    assert!(!Widget::activates_on_space_enter(&control));
    assert!(Widget::activates_on_enter(&control));
}
