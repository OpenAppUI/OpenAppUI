//! Holding an arrow down keeps adjusting: every key repeat the system sends is
//! one more step in each control whose arrows change a value.

#![forbid(unsafe_code)]

use crate::common::{on_main, MountSpec};
use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::{input_recipe::KeyDown, Key};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{
    calendar_view, color_picker, column, dial, range_slider, slider, splitter, text, CalendarDate,
    Column,
};

/// Focus the only control of `body`, press `key` once and hold it for `held`
/// repeats.
fn hold(body: impl Fn() -> Column + 'static, key: Key, held: usize) {
    let mut h = MountSpec::new(Size {
        width: 400.0,
        height: 500.0,
    })
    .unpainted()
    .install(WidgetApp::new(move || WidgetApp::root(body())));
    h.tick();
    let _ = h.press_key(Key::Tab);
    h.tick();
    for repeat in std::iter::once(false).chain(std::iter::repeat_n(true, held)) {
        let press = KeyDown {
            repeat,
            ..KeyDown::new(key.clone())
        };
        let _ = h.dispatch_event(&press.build());
        h.tick();
    }
}

// SEAM-TEST-TAXONOMY: cell=KEY-REPEAT × L8; kind=mechanism-witness; mechanism=an arrow key held for three repeats moves a slider, range slider, dial, color picker, splitter and calendar four steps, not one
#[test]
fn a_held_arrow_steps_once_per_repeat() {
    on_main(|| {
        SignalScope::new().run(|| {
            let value = Signal::new(0.0_f32);
            let bound = value.clone();
            hold(
                move || column().child(slider(bound.clone()).range(0.0, 10.0).step(1.0)),
                Key::ArrowRight,
                3,
            );
            assert_eq!(value.peek(), 4.0, "slider");

            let range = Signal::new((0.0_f32, 10.0_f32));
            let bound = range.clone();
            hold(
                move || column().child(range_slider(bound.clone()).range(0.0, 10.0).step(1.0)),
                Key::ArrowRight,
                3,
            );
            assert_eq!(range.peek(), (4.0, 10.0), "range slider");

            let angle = Signal::new(0.0_f32);
            let bound = angle.clone();
            hold(
                move || column().child(dial(bound.clone()).range(0.0, 10.0).step(1.0)),
                Key::ArrowRight,
                3,
            );
            assert_eq!(angle.peek(), 4.0, "dial");

            let once = Signal::new(Color::from_hsv(180.0, 0.5, 1.0, 1.0));
            let color = Signal::new(once.peek());
            let bound = once.clone();
            hold(
                move || column().child(color_picker(bound.clone())),
                Key::ArrowDown,
                0,
            );
            let bound = color.clone();
            hold(
                move || column().child(color_picker(bound.clone())),
                Key::ArrowDown,
                3,
            );
            let (step, held) = (1.0 - once.peek().value(), 1.0 - color.peek().value());
            assert!((held - 4.0 * step).abs() < 0.02, "color picker: {held}");

            let once = Signal::new(vec![0.5_f32, 0.5]);
            let sizes = Signal::new(once.peek());
            for (sizes, held) in [(once.clone(), 0), (sizes.clone(), 3)] {
                hold(
                    move || {
                        let panes = vec![text("a"), text("b")];
                        column().child(splitter(panes).sizes(sizes.clone()).height(100.0))
                    },
                    Key::ArrowRight,
                    held,
                );
            }
            let (step, held) = (once.peek()[0] - 0.5, sizes.peek()[0] - 0.5);
            assert!(step > 0.0 && (held - 4.0 * step).abs() < 0.01, "splitter");

            let date = Signal::new(CalendarDate::from_ymd(2026, 1, 30));
            let bound = date.clone();
            hold(
                move || column().child(calendar_view(bound.clone())),
                Key::ArrowRight,
                3,
            );
            assert_eq!(date.peek(), CalendarDate::from_ymd(2026, 2, 3), "calendar");
        });
    });
}
