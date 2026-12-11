use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{App, WindowId};
use openapp_widget::WidgetApp;
fn painted_height(text: &str) -> f32 {
    let widget = openapp_widgets::text_field(openapp_text::EditHistory::new(
        openapp_text::GapBuffer::from(text),
    ))
    .build();
    let mut app = WidgetApp::new_once(move || WidgetApp::root(widget));
    let mut painter = MockPainter::default();
    app.draw(
        WindowId::MAIN,
        &mut painter,
        Size {
            width: 320.0,
            height: 80.0,
        },
    );
    assert_eq!(
        painter.paragraph_records.len(),
        1,
        "one field value must paint"
    );
    painter.paragraph_records[0].intrinsic_size.height
}
#[test]
fn lower_cd_field_cache_neutralizes_every_engine_hard_break() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let single = painted_height("a b");
        assert!(single > 0.0);
        for separator in ['\n', '\r', '\u{2028}', '\u{2029}'] {
            assert_eq!(
                painted_height(&format!("a{separator}b")),
                single,
                "separator {separator:?}"
            );
        }
    });
}

#[test]
fn lower_cd_chart_hairlines_follow_device_scale_below_one() {
    openapp_widgets_testkit::on_main(|| {
        let mut app =
            WidgetApp::new(|| WidgetApp::root(openapp_widgets::line_chart(vec![1.0, 2.0, 3.0])));
        let viewport = Size {
            width: 480.0,
            height: 300.0,
        };
        app.draw(WindowId::MAIN, &mut MockPainter::default(), viewport);
        for scale in [0.5, 1.5, 2.0] {
            app.runtime_mut(WindowId::MAIN)
                .unwrap()
                .set_headless_scale_factor(Some(scale));
            let mut painter = MockPainter::default().retains_content(false);
            app.draw(WindowId::MAIN, &mut painter, viewport);
            let mut lines = 0;
            for call in &painter.calls {
                let openapp_paint::test_support::mock::PaintCall::FillRect { rect, .. } = call
                else {
                    continue;
                };
                let (near, thickness, long) = if rect.size.width < rect.size.height {
                    (rect.origin.x, rect.size.width, rect.size.height)
                } else {
                    (rect.origin.y, rect.size.height, rect.size.width)
                };
                if thickness <= 0.0 || thickness > 2.0 || long < 50.0 {
                    continue;
                }
                lines += 1;
                let device = thickness * scale;
                assert!(
                    device >= 1.0 && (device - device.round()).abs() < 0.0001,
                    "{rect:?} at {scale}"
                );
                assert!(
                    (near * scale - (near * scale).round()).abs() < 0.0001,
                    "near edge {near} at {scale}"
                );
            }
            assert!(lines > 0, "the chart must paint grid/axis hairlines");
        }
    });
}
