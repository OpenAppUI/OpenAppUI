//! A gray has no hue and black has no saturation either, so the picker has to
//! remember the ones the user picked: a color dragged through black or white
//! comes back in its own hue, and the hue strip answers from a gray.

#![forbid(unsafe_code)]

use crate::common::{on_main, paint_into_mock, refresh_widget_geometry};
use openapp_geo::space::{Local, Point, Rect};
use openapp_geo::Size;
use openapp_paint::Color;
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::{color_picker, ColorPicker};

fn with_picker(seed: Color, test: impl FnOnce(&ColorPicker, &Signal<Color>) + Send + 'static) {
    on_main(move || {
        SignalScope::new().run(|| {
            let color = Signal::new(seed);
            let picker = color_picker(color.clone());
            let bounds = Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: 200.0,
                    height: 240.0,
                },
            };
            refresh_widget_geometry(&picker, bounds);
            let _ = paint_into_mock(&picker, bounds);
            test(&picker, &color);
        });
    });
}

/// The point `(x, y)` of the way across `rect`.
fn at(rect: Rect<Local>, x: f32, y: f32) -> Point<Local> {
    Point::new(
        rect.origin.x + rect.size.width * x,
        rect.origin.y + rect.size.height * y,
    )
}

fn near_hue(color: Color, hue: f32) -> bool {
    (color.hue() - hue).abs() < 2.0
}

// SEAM-TEST-TAXONOMY: cell=COLOR-PICKER × L8; kind=mechanism-witness; mechanism=a color dragged into black, or to white, and back out keeps the hue it had instead of turning red
#[test]
fn dragging_through_black_and_white_keeps_the_hue() {
    for gray in [(0.5, 1.0), (0.0, 0.0), (0.0, 0.5)] {
        with_picker(
            Color::from_hsv(200.0, 0.8, 0.8, 1.0),
            move |picker, color| {
                let field = picker.sv_rect_for_test();
                picker.drag_sv_to_for_test(at(field, gray.0, gray.1));
                assert_eq!(color.peek().saturation(), 0.0, "a gray at {gray:?}");
                picker.drag_sv_to_for_test(at(field, 0.9, 0.1));
                assert!(
                    near_hue(color.peek(), 200.0),
                    "{gray:?}: hue 200 came back as {}",
                    color.peek().hue()
                );
            },
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=COLOR-PICKER × L8; kind=mechanism-witness; mechanism=a hue picked on the strip while the color is black, gray or white is the hue the next field drag uses
#[test]
fn the_hue_strip_answers_from_a_gray() {
    for seed in [0_u8, 128, 255] {
        with_picker(Color::rgb(seed, seed, seed), move |picker, color| {
            picker.drag_hue_to_for_test(at(picker.hue_rect_for_test(), 2.0 / 3.0, 0.5));
            assert_eq!(
                color.peek(),
                Color::rgb(seed, seed, seed),
                "a gray of any hue is the same gray"
            );
            picker.drag_sv_to_for_test(at(picker.sv_rect_for_test(), 1.0, 0.0));
            assert!(
                near_hue(color.peek(), 240.0),
                "gray {seed}: picked blue, got hue {}",
                color.peek().hue()
            );
        });
    }
}

// SEAM-TEST-TAXONOMY: cell=COLOR-PICKER × L8; kind=guard; mechanism=a color the app sets after a drag is edited in its own hue, not in the remembered one
#[test]
fn a_color_set_by_the_app_replaces_the_remembered_hue() {
    with_picker(Color::from_hsv(200.0, 0.8, 0.8, 1.0), |picker, color| {
        let field = picker.sv_rect_for_test();
        picker.drag_sv_to_for_test(at(field, 0.5, 0.5));
        color.set(Color::from_hsv(100.0, 0.5, 0.5, 1.0));
        picker.drag_sv_to_for_test(at(field, 0.9, 0.1));
        assert!(near_hue(color.peek(), 100.0), "{}", color.peek().hue());
    });
}
