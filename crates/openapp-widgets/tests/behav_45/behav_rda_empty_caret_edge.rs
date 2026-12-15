//! The real empty paragraph insertion point must reserve the painted bar width.
use openapp_geo::{LayoutDirection, Size};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};

fn caret(
    content: &str,
    direction: LayoutDirection,
) -> openapp_geo::space::Rect<openapp_geo::space::Content> {
    openapp_text::install_default_text_model_registry_factory();
    openapp_text::test_font::install_test_font();
    let mut published = None;
    let app = WidgetApp::new_once(|| {
        let mut model = openapp_text::RichDocModel::new();
        model.push_paragraph(content, openapp_text::RichStyle::plain());
        let area =
            openapp_widgets::rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model));
        published = Some(area.handle().caret_rect_signal());
        WidgetApp::root(area.width(360.0).height(120.0))
    })
    .theme(Signal::new(openapp_style::Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 360.0,
            height: 120.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let window = h.app().primary_window();
    h.app_mut().set_layout_direction(window, direction);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let owner = h.app().runtime(window).unwrap().root().unwrap();
    let bounds = h
        .widget_bounds(owner)
        .expect("real mounted document bounds");
    assert_eq!(
        bounds.size.width, 360.0,
        "empty-caret reflection uses the actual owner width"
    );
    published
        .unwrap()
        .peek()
        .expect("mounted document publishes its actual caret")
}

#[test]
fn empty_document_caret_bar_reflects_inside_its_actual_line() {
    crate::common::on_main(|| {
        let left = caret("", LayoutDirection::Ltr);
        let right = caret("", LayoutDirection::Rtl);
        assert_eq!(left.origin.x, 16.0);
        assert_eq!(
            left.size.width,
            openapp_style::stock_literals::STOCK_CARET_WIDTH
        );
        assert_eq!(right.size, left.size);
        assert_eq!(
            right.origin.x,
            360.0 - left.origin.x - left.size.width,
            "zero-width insertion point must reserve the actual bar width at the right line edge"
        );
        assert_eq!(right.origin.y, left.origin.y);
    });
}

#[test]
fn nonempty_document_caret_keeps_its_first_strong_direction() {
    crate::common::on_main(|| {
        for content in ["Latin", "مرحبا", "Latin مرحبا", "مرحبا Latin"] {
            let left = caret(content, LayoutDirection::Ltr);
            let right = caret(content, LayoutDirection::Rtl);
            assert_eq!(left, right, "nonempty paragraph owns direction: {content}");
            assert_eq!(
                left.size.width,
                openapp_style::stock_literals::STOCK_CARET_WIDTH
            );
        }
    });
}
