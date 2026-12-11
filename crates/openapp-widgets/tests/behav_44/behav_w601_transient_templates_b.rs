//! The shared slice-A oracle covers explicit frame authority, missing
//! preparation, offset, theme/direction parity and bounded reactive work.
#![cfg(feature = "__test-support")]
use super::behav_w601_transient_templates_a::check;
use openapp_geo::space::Rect;
use openapp_signals::Signal;

#[test]
fn prepared_transient_slider_matches_bound_offset_and_rtl() {
    check(
        || Box::new(openapp_widgets::slider(Signal::new(0.37)).show_value(true)),
        Rect::new(43.0, 61.0, 260.0, 48.0),
    );
}
#[test]
fn prepared_transient_vertical_slider_matches_bound_offset_and_rtl() {
    check(
        || {
            Box::new(
                openapp_widgets::slider(Signal::new(0.63))
                    .show_value(true)
                    .orientation(openapp_widgets::Orientation::Vertical),
            )
        },
        Rect::new(43.0, 61.0, 95.0, 240.0),
    );
}
#[test]
fn prepared_transient_range_slider_matches_bound_offset_and_rtl() {
    check(
        || Box::new(openapp_widgets::range_slider(Signal::new((0.2, 0.7)))),
        Rect::new(43.0, 61.0, 260.0, 48.0),
    );
}
#[test]
fn prepared_transient_dial_matches_bound_offset_and_rtl() {
    check(
        || Box::new(openapp_widgets::dial(Signal::new(0.37))),
        Rect::new(43.0, 61.0, 100.0, 100.0),
    );
}
#[test]
fn prepared_transient_time_picker_matches_bound_offset_and_rtl() {
    check(
        || {
            Box::new(openapp_widgets::time_picker(Signal::new(
                openapp_widgets::Time::from_hms(14, 27, 39),
            )))
        },
        Rect::new(43.0, 61.0, 200.0, 48.0),
    );
}
#[test]
fn prepared_transient_chip_matches_bound_offset_and_rtl() {
    check(
        || Box::new(openapp_widgets::chip("Removable").removable(true)),
        Rect::new(43.0, 61.0, 170.0, 34.0),
    );
}
#[test]
fn prepared_transient_chip_group_matches_bound_offset_and_rtl() {
    // The group now owns mounted rows: compare actual receivers rather than
    // preparing a detached parent whose child paint is intentionally empty.
    crate::common::on_main(|| {
        use crate::common::runtime_probe::RuntimeProbe;
        use openapp_widget::Styled as _;
        for dark in [false, true] {
            for direction in [
                openapp_geo::LayoutDirection::Ltr,
                openapp_geo::LayoutDirection::Rtl,
            ] {
                let theme = if dark {
                    openapp_style::Theme::dark()
                } else {
                    openapp_style::Theme::light()
                };
                let build = || {
                    openapp_widgets::chip_group(Signal::new(vec!["First", "Second", "Third"]))
                        .chip_builder(|label| {
                            openapp_widgets::chip(*label)
                                .removable(true)
                                .font_size(17.5)
                        })
                };
                let bounds = openapp_geo::Rect::new(43.0, 61.0, 185.0, 100.0);
                let mut a = RuntimeProbe::mount_placed(
                    build(),
                    bounds,
                    openapp_geo::Size {
                        width: 900.0,
                        height: 700.0,
                    },
                    theme.clone(),
                );
                let window = a.harness_mut().window_id();
                a.harness_mut()
                    .app_mut()
                    .set_layout_direction(window, direction);
                a.frames(4);
                let first = a.paint_mock();
                assert_eq!(
                    first.paragraph_records.len(),
                    3,
                    "actual mounted child paint"
                );
                let expected = format!("{:?}", first.calls);
                let counts = (
                    openapp_signals::SignalRuntime::signal_count(),
                    openapp_signals::SignalRuntime::computation_count(),
                );
                for _ in 0..8 {
                    assert_eq!(format!("{:?}", a.paint_mock().calls), expected);
                }
                assert_eq!(
                    (
                        openapp_signals::SignalRuntime::signal_count(),
                        openapp_signals::SignalRuntime::computation_count()
                    ),
                    counts,
                    "steady paints create no geometry or factory declarations"
                );
                drop(a);
                let mut b = RuntimeProbe::mount_placed(
                    build(),
                    bounds,
                    openapp_geo::Size {
                        width: 900.0,
                        height: 700.0,
                    },
                    theme.clone(),
                );
                let window = b.harness_mut().window_id();
                b.harness_mut()
                    .app_mut()
                    .set_layout_direction(window, direction);
                b.frames(4);
                assert_eq!(
                    format!("{:?}", b.paint_mock().calls),
                    expected,
                    "two receiving runtimes agree"
                );
                drop(b);
                let moved = openapp_geo::Rect::new(72.0, 78.0, 185.0, 100.0);
                let mut c = RuntimeProbe::mount_placed(
                    build(),
                    moved,
                    openapp_geo::Size {
                        width: 900.0,
                        height: 700.0,
                    },
                    theme,
                );
                let window = c.harness_mut().window_id();
                c.harness_mut()
                    .app_mut()
                    .set_layout_direction(window, direction);
                c.frames(4);
                assert_ne!(
                    format!("{:?}", c.paint_mock().calls),
                    expected,
                    "offset moves actual child paint"
                );
            }
        }
    });
}
#[test]
fn prepared_transient_segmented_control_matches_bound_offset_and_rtl() {
    check(
        || {
            Box::new(
                openapp_widgets::segmented_control(Signal::new(1usize))
                    .segment(0, "First")
                    .segment(1, "Second"),
            )
        },
        Rect::new(43.0, 61.0, 260.0, 40.0),
    );
}
