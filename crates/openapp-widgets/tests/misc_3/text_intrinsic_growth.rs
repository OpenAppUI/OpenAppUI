//! A constrained single-line measure cannot hide a changed intrinsic width.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_layout::AlignItems;
use openapp_paint::Color;
use openapp_platform::{headless::HeadlessHarness, query::Query};
use openapp_signals::{MaybeSignal, Signal, SignalRuntime};
use openapp_widget::{Accessible, Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{column, container, row, spacer, text, TruncationMode};

fn statistic(name: &'static str, value: MaybeSignal<String>, label: &'static str) -> impl Widget {
    row()
        .gap(10.0)
        .align(AlignItems::Center)
        .width(210.0)
        .child(text(name).font_size(12.0).hug().flex_shrink(0.0))
        .child(spacer())
        .child(
            text(value)
                .font_size(12.0)
                .color(Color::rgb(0, 0, 0))
                .max_lines(1)
                .truncation(TruncationMode::Ellipsis)
                .min_width(0.0)
                .selectable(true)
                .accessibility_label(label),
        )
}
fn width(h: &HeadlessHarness<WidgetApp>, label: &str) -> f32 {
    h.find(Query::label(label))
        .unique_ax()
        .expect(label)
        .bounds
        .unwrap()
        .size
        .width
}
#[test]
fn ellipsized_auto_text_grows_after_a_short_placeholder() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new("—".to_owned());
        let observed = value.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                container()
                    .width(246.0)
                    .fill()
                    .background(Color::rgb(255, 255, 255))
                    .body(
                        column()
                            .gap(16.0)
                            .padding(18.0)
                            .child(statistic(
                                "Sum",
                                "10.00".to_owned().into(),
                                "Reference value",
                            ))
                            .child(statistic(
                                "Average",
                                observed.clone().into(),
                                "Average value",
                            )),
                    ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 300.0,
            height: 160.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..4 {
            h.tick();
        }
        let reference = width(&h, "Reference value");
        assert!(
            width(&h, "Average value") < reference,
            "the placeholder must begin narrower"
        );
        value.set("10.00".to_owned());
        SignalRuntime::flush();
        for _ in 0..4 {
            h.tick();
        }
        assert_eq!(width(&h, "Average value"), reference,
            "a changed max-content width must grow the auto-sized text even when its old constrained box has the same measured size");
        value.set("20.00".to_owned());
        for _ in 0..4 {
            h.tick();
        }
        assert_eq!(
            width(&h, "Average value"),
            reference,
            "same-size numeric updates remain stable"
        );
    });
}
