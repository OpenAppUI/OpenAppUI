//! Chart heat, lane A — the size door: a chart in a column fills the width it
//! is given and takes its height from its default aspect (wider than tall); a
//! sparkline is a short inline strip; a declared `.height(..)` wins.

use openapp_geo::{Size, WidgetId};
use openapp_platform::{App, WindowId};
use openapp_widget::{Sizable, Widget};
use openapp_widgets::column;
use openapp_widgets::{line_chart, sparkline};

fn chart_box<W: Widget + 'static>(build: impl FnOnce() -> W + 'static, win: Size) -> (f32, f32) {
    let mut h = openapp_widgets_testkit::mount(win, move || column().child(build()));
    h.tick();
    let bounds = h
        .app()
        .bounds_snapshot(WindowId::MAIN)
        .expect("layout published");
    let (_, rect): &(WidgetId, _) = bounds
        .iter()
        .find(|(id, _)| h.app().widget_type_name(WindowId::MAIN, *id) == Some("Chart"))
        .expect("a Chart in the layout");
    (rect.size.width, rect.size.height)
}

#[test]
fn chart_a_a_chart_fills_its_width_at_its_default_aspect() {
    super::common::on_main(|| {
        for width in [480.0, 640.0] {
            let (w, h) = chart_box(
                || line_chart(vec![1.0, 2.0, 3.0]),
                Size {
                    width,
                    height: 900.0,
                },
            );
            assert!(
                (w - width).abs() <= 0.5,
                "the chart fills the column's width ({w} of {width})"
            );
            assert!(
                h > 0.0 && h < w,
                "a chart is wider than tall at its default aspect ({w} x {h})"
            );
            assert!(
                (w / h - 16.0 / 9.0).abs() < 0.05,
                "the default aspect is 16:9 ({w} x {h})"
            );
        }
        let (w, h) = chart_box(
            || sparkline(vec![1.0, 2.0, 3.0]),
            Size {
                width: 480.0,
                height: 900.0,
            },
        );
        assert!(
            (12.0..=32.0).contains(&h) && w > h * 3.0,
            "a sparkline is a short strip ({w} x {h})"
        );
        let (_, h) = chart_box(
            || line_chart(vec![1.0, 2.0]).height(120.0),
            Size {
                width: 480.0,
                height: 900.0,
            },
        );
        assert!((h - 120.0).abs() <= 0.5, "a declared height wins ({h})");
    });
}
