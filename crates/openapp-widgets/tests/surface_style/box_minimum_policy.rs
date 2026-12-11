//! CSS border-box minimums are a layout policy, not undersized geometry clamping.
use openapp_geo::{Insets, Size};
use openapp_paint::Color;
use openapp_style::{Border, BorderStyle};
use openapp_widget::{Sizable, Styled};
use openapp_widgets::{column, container, row};
use openapp_widgets_testkit::{mount, on_main};
fn border() -> Border {
    Border::new(2.0, BorderStyle::Solid, Color::from_rgba_u32(0))
}
#[test]
fn transparent_bands_keep_the_css_minimum_under_explicit_maximum() {
    on_main(|| {
        let h = mount(
            Size {
                width: 80.0,
                height: 40.0,
            },
            || {
                container()
                    .width(18.0)
                    .max_width(18.0)
                    .padding(Insets::uniform(10.0))
                    .border(border())
            },
        );
        assert!(h
            .annotations()
            .bounds
            .iter()
            .any(|(_, b)| b.origin.x == 0.0 && b.size.width == 24.0));
    });
}
#[test]
fn horizontal_siblings_follow_the_used_border_box_minimum() {
    on_main(|| {
        let h = mount(
            Size {
                width: 100.0,
                height: 40.0,
            },
            || {
                row()
                    .gap(0.0)
                    .child(
                        container()
                            .width(18.0)
                            .max_width(18.0)
                            .padding(Insets::uniform(10.0))
                            .border(border()),
                    )
                    .child(container().width(5.0))
            },
        );
        assert!(
            h.annotations()
                .bounds
                .iter()
                .any(|(_, b)| b.size.width == 5.0 && b.origin.x == 24.0),
            "{:?}",
            h.annotations().bounds
        );
    });
}
#[test]
fn vertical_siblings_follow_the_used_border_box_minimum() {
    on_main(|| {
        let h = mount(
            Size {
                width: 40.0,
                height: 100.0,
            },
            || {
                column()
                    .gap(0.0)
                    .child(
                        container()
                            .height(18.0)
                            .max_height(18.0)
                            .padding(Insets::uniform(10.0))
                            .border(border()),
                    )
                    .child(container().height(5.0))
            },
        );
        assert!(
            h.annotations()
                .bounds
                .iter()
                .any(|(_, b)| b.size.height == 5.0 && b.origin.y == 24.0),
            "{:?}",
            h.annotations().bounds
        );
    });
}
