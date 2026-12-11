//! Heat 1 lane A — U5-2 a+b (absorbs U5-9): **no value or selection write
//! without a held press.**
//!
//! The runtime pointer hold is the one gesture-cancel door: a press that arms
//! a drag latch takes the hold, and every way a press can end without its
//! release (PointerCancelled, window FocusLost, a release with no position)
//! retires the hold through `Widget::cancel_pointer_gesture`. A widget that
//! latches without the hold stays latched, and the next buttonless hover over
//! it writes its value or extends its selection.
//!
//! One parametrised roster, driven through the production runtime
//! (`WidgetApp` + `HeadlessHarness`): press, drag, cancel through each leg,
//! then a buttonless `MouseMove` over the widget. The observable (value or
//! selection) must equal its value at cancellation. A held-run control per
//! widget proves the hover point WOULD change the observable while the press
//! is held, so the cancel legs cannot pass vacuously.
//!
//! Roster: Slider, Dial, RangeSlider, ColorPicker, CodeArea, selectable Text,
//! SheetView body drag; TextField and TextArea are the controls that already
//! answered PointerCancelled / FocusLost through their own arms.
//! RichDocArea is RDA-6's (handoff), not on this roster.

use crate::common::on_main;
use openapp_geo::Size;
use openapp_model::SparseGridModel;
use openapp_platform::{App, Modifiers, MouseButton, UiEvent};
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::*;

type Point = openapp_geo::Point;

const SEED: &str = "alpha beta gamma delta epsilon zeta eta theta iota kappa";

#[derive(Clone, Copy, Debug)]
enum Kind {
    Slider,
    Dial,
    RangeSlider,
    ColorPicker,
    CodeArea,
    Text,
    SheetBody,
    TextField,
    TextArea,
}
const ROSTER: [Kind; 9] = [
    Kind::Slider,
    Kind::Dial,
    Kind::RangeSlider,
    Kind::ColorPicker,
    Kind::CodeArea,
    Kind::Text,
    Kind::SheetBody,
    Kind::TextField,
    Kind::TextArea,
];

#[derive(Clone, Copy, Debug)]
enum Leg {
    PointerCancelled,
    WindowFocusLost,
    PositionlessRelease,
}
const LEGS: [Leg; 3] = [
    Leg::PointerCancelled,
    Leg::WindowFocusLost,
    Leg::PositionlessRelease,
];

struct Case {
    size: Size,
    widget: Box<dyn Widget>,
    read: Box<dyn Fn() -> String>,
    press: Point,
    drag: Point,
    hover: Point,
}

fn pt(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

fn case(kind: Kind) -> Case {
    match kind {
        Kind::Slider => {
            let v = Signal::new(0.0_f32);
            let r = v.clone();
            Case {
                size: Size {
                    width: 300.0,
                    height: 48.0,
                },
                widget: Box::new(Slider::new(v).range(0.0, 100.0)),
                read: Box::new(move || format!("{:?}", r.peek())),
                press: pt(75.0, 24.0),
                drag: pt(150.0, 24.0),
                hover: pt(270.0, 24.0),
            }
        }
        Kind::Dial => {
            let v = Signal::new(50.0_f32);
            let r = v.clone();
            Case {
                size: Size {
                    width: 160.0,
                    height: 160.0,
                },
                widget: Box::new(dial(v).range(0.0, 100.0)),
                read: Box::new(move || format!("{:?}", r.peek())),
                press: pt(80.0, 140.0),
                drag: pt(138.0, 80.0),
                hover: pt(26.0, 80.0),
            }
        }
        Kind::RangeSlider => {
            let v = Signal::new((20.0_f32, 80.0_f32));
            let r = v.clone();
            Case {
                size: Size {
                    width: 300.0,
                    height: 48.0,
                },
                widget: Box::new(range_slider(v).range(0.0, 100.0)),
                read: Box::new(move || format!("{:?}", r.peek())),
                press: pt(270.0, 24.0),
                drag: pt(240.0, 24.0),
                hover: pt(150.0, 24.0),
            }
        }
        Kind::ColorPicker => {
            let v = Signal::new(openapp_paint::Color::from_hsv(0.0, 0.3, 0.3, 1.0));
            let r = v.clone();
            Case {
                size: Size {
                    width: 200.0,
                    height: 240.0,
                },
                widget: Box::new(color_picker(v)),
                read: Box::new(move || format!("{:?}", r.peek())),
                press: pt(190.0, 8.0),
                drag: pt(150.0, 30.0),
                hover: pt(40.0, 90.0),
            }
        }
        Kind::CodeArea => {
            let w = code_area(EditHistory::new(openapp_text::GapBuffer::from(
                SEED.to_owned(),
            )));
            let h = w.handle();
            Case {
                size: Size {
                    width: 500.0,
                    height: 160.0,
                },
                widget: Box::new(w),
                read: Box::new(move || format!("{:?}", h.selection())),
                press: pt(60.0, 10.0),
                drag: pt(120.0, 10.0),
                hover: pt(300.0, 10.0),
            }
        }
        Kind::Text => {
            let w = text(SEED).selectable(true);
            let sel = w
                .selection_signal()
                .expect("selectable Text publishes its selection");
            Case {
                size: Size {
                    width: 500.0,
                    height: 40.0,
                },
                widget: Box::new(w),
                read: Box::new(move || format!("{:?}", sel.peek())),
                press: pt(5.0, 12.0),
                drag: pt(60.0, 12.0),
                hover: pt(300.0, 12.0),
            }
        }
        Kind::SheetBody => {
            let w = sheet_view(SparseGridModel::new());
            let sel = w.selection_signal();
            Case {
                size: Size {
                    width: 600.0,
                    height: 400.0,
                },
                widget: Box::new(w),
                read: Box::new(move || format!("{:?}", sel.peek())),
                press: pt(84.0, 32.0),
                drag: pt(244.0, 92.0),
                hover: pt(404.0, 192.0),
            }
        }
        Kind::TextField => {
            let b = text_field(EditHistory::new(openapp_text::GapBuffer::from(
                SEED.to_owned(),
            )));
            let sel = b.handle().selection_signal();
            Case {
                size: Size {
                    width: 500.0,
                    height: 40.0,
                },
                widget: Box::new(b.build()),
                read: Box::new(move || format!("{:?}", sel.peek())),
                press: pt(10.0, 20.0),
                drag: pt(60.0, 20.0),
                hover: pt(300.0, 20.0),
            }
        }
        Kind::TextArea => {
            let b = text_area(EditHistory::new(openapp_text::GapBuffer::from(
                SEED.to_owned(),
            )));
            let sel = b.handle().selection_signal();
            Case {
                size: Size {
                    width: 500.0,
                    height: 160.0,
                },
                widget: Box::new(b.build()),
                read: Box::new(move || format!("{:?}", sel.peek())),
                press: pt(10.0, 10.0),
                drag: pt(60.0, 10.0),
                hover: pt(300.0, 10.0),
            }
        }
    }
}

/// Mount, press, drag. Returns the harness, the reader, the hover point and
/// the observable while held.
fn pressed(
    kind: Kind,
) -> (
    openapp_platform::headless::HeadlessHarness<WidgetApp>,
    Box<dyn Fn() -> String>,
    Point,
    String,
) {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let Case {
        size,
        widget,
        read,
        press,
        drag,
        hover,
    } = case(kind);
    let mut h = openapp_widgets_testkit::MountSpec::new(size)
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(widget)));
    for _ in 0..4 {
        let _ = h.tick();
    }
    h.mouse_move(press);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: press,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    h.mouse_move(drag);
    let _ = h.tick();
    let held = read();
    (h, read, hover, held)
}

fn cancel(h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>, leg: Leg) {
    match leg {
        Leg::PointerCancelled => {
            h.dispatch_event(&UiEvent::PointerCancelled);
        }
        Leg::WindowFocusLost => {
            h.env().set_window_focused(false);
            h.env().set_window_focused(true);
        }
        Leg::PositionlessRelease => {
            let window = h.window_id();
            <WidgetApp as App>::pointer_released_without_position(
                h.app_mut(),
                window,
                MouseButton::Left,
                Modifiers::NONE,
            );
        }
    }
    let _ = h.tick();
}

#[test]
fn hover_points_change_the_observable_while_the_press_is_held() {
    on_main(|| {
        let mut vacuous = Vec::new();
        for kind in ROSTER {
            let (mut h, read, hover, held) = pressed(kind);
            h.mouse_move(hover);
            let _ = h.tick();
            let moved = read();
            if moved == held {
                vacuous.push(format!("{kind:?}: held={held} hover-while-held={moved}"));
            }
        }
        assert!(
            vacuous.is_empty(),
            "U5-2 roster control: each hover point must change the observable while the press is held \
             (else the cancel legs are vacuous):\n  {}",
            vacuous.join("\n  ")
        );
    });
}

#[test]
fn no_value_or_selection_write_without_a_held_press() {
    on_main(|| {
        let mut failures = Vec::new();
        for kind in ROSTER {
            for leg in LEGS {
                let (mut h, read, hover, held) = pressed(kind);
                cancel(&mut h, leg);
                h.mouse_move(hover);
                let _ = h.tick();
                let after = read();
                if after != held {
                    failures.push(format!(
                        "{kind:?} × {leg:?}: at cancel={held} after buttonless hover={after}"
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "U5-2 (one gesture-cancel door): a cancelled press must not write on a later buttonless hover — \
             {} (widget × cancel leg) cell(s) still latched:\n  {}",
            failures.len(),
            failures.join("\n  ")
        );
    });
}
