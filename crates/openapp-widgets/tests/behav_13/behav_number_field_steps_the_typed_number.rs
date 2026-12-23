//! Every way to step a [`number_field`] steps the number on screen.
//!
//! The arrow keys commit what is being typed and step that. The wheel and the
//! stepper buttons do the same: a step from the last committed number would
//! throw away what the person just typed. And a field that does not step on the
//! wheel leaves the wheel to the page it sits in.

#![forbid(unsafe_code)]

use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{
    input_recipe, EventResult, Key, Modifiers, MouseButton, ScrollPhase, UiEvent,
};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, number_field};

const TEXT: Point = Point::new(40.0, 14.0);

fn press(h: &mut HeadlessHarness<WidgetApp>, pos: Point) {
    h.dispatch_event(
        &input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
}

fn wheel(h: &mut HeadlessHarness<WidgetApp>, delta_y: f32) -> EventResult {
    h.dispatch_event(&UiEvent::Scroll {
        phase: ScrollPhase::Moved,
        pos: openapp_geo::space::Point::new(TEXT.x, TEXT.y),
        delta_x: 0.0,
        delta_y,
        modifiers: Modifiers::NONE,
    })
}

/// A field holding 2 (0 to 100, step 1) with the wheel on or off.
fn field(steps_on_wheel: bool) -> (HeadlessHarness<WidgetApp>, Signal<Option<f64>>) {
    openapp_text::install_default_text_model_registry_factory();
    let value = Signal::new(Some(2.0f64));
    let app = WidgetApp::new_once({
        let value = value.clone();
        move || {
            WidgetApp::root(
                column().child(
                    container().width(160.0).height(48.0).body(
                        number_field(value)
                            .min(0.0)
                            .max(100.0)
                            .step(1.0)
                            .scroll_to_step(steps_on_wheel),
                    ),
                ),
            )
        }
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 420.0,
        height: 220.0,
    })
    .unpainted()
    .install(app);
    let _ = h.tick();
    (h, value)
}

/// [`field`] with 42 typed over the 2, not committed.
fn typed(steps_on_wheel: bool) -> (HeadlessHarness<WidgetApp>, Signal<Option<f64>>) {
    let (mut h, value) = field(steps_on_wheel);
    press(&mut h, TEXT);
    h.dispatch_event(
        &input_recipe::KeyDown {
            key: Key::Character("a".into()),
            modifiers: Modifiers::ACCELERATOR,
            repeat: false,
        }
        .build(),
    );
    for ch in ["4", "2"] {
        h.dispatch_event(&input_recipe::TextInput { text: ch.into() }.build());
    }
    let _ = h.tick();
    assert_eq!(value.peek(), Some(2.0), "typing alone commits nothing");
    (h, value)
}

#[test]
fn the_wheel_steps_the_typed_number() {
    on_main(|| {
        let (mut h, value) = typed(true);
        assert_eq!(wheel(&mut h, 1.0), EventResult::Handled);
        assert_eq!(value.peek(), Some(43.0));
    });
}

#[test]
fn the_stepper_button_steps_the_typed_number() {
    on_main(|| {
        let (mut h, value) = typed(true);
        press(&mut h, Point::new(152.0, 7.0));
        assert_eq!(value.peek(), Some(43.0));
    });
}

#[test]
fn a_field_that_ignores_the_wheel_leaves_it_to_the_page() {
    on_main(|| {
        let (mut h, value) = field(false);
        assert_eq!(wheel(&mut h, 1.0), EventResult::Ignored);
        assert_eq!(value.peek(), Some(2.0));
        let (mut h, value) = field(true);
        assert_eq!(wheel(&mut h, 1.0), EventResult::Handled, "the control");
        assert_eq!(value.peek(), Some(3.0));
    });
}
