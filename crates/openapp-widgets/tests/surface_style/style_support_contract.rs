//! Unsupported box styling fails at construction rather than disappearing.
use openapp_geo::Insets;
use openapp_paint::{Paint, Shadow};
use openapp_widget::Styled;
use openapp_widgets::{text, text_area, text_field};
use openapp_widgets_testkit::on_main;
#[test]
#[should_panic(expected = "padding")]
fn text_rejects_box_padding() {
    on_main(|| {
        let _ = text("label").padding(Insets::uniform(4.0));
    });
}
#[test]
#[should_panic(expected = "background")]
fn text_rejects_invisible_background() {
    on_main(|| {
        let _ = text("label").background(Paint::TRANSPARENT);
    });
}
#[test]
#[should_panic(expected = "border")]
fn text_rejects_box_border() {
    on_main(|| {
        let _ = text("label").border(openapp_style::Border::NONE);
    });
}
#[test]
#[should_panic(expected = "corner_radius")]
fn text_rejects_box_radius() {
    on_main(|| {
        let _ = text("label").corner_radius(4.0);
    });
}
#[test]
#[should_panic(expected = "shadow")]
fn text_rejects_box_shadow() {
    on_main(|| {
        let _ = text("label").shadow(Shadow::NONE);
    });
}
#[test]
#[should_panic(expected = "shadow")]
fn field_rejects_unconsumed_shadow() {
    on_main(|| {
        let _ = text_field(openapp_text::GapBuffer::new()).shadow(Shadow::NONE);
    });
}
#[test]
#[should_panic(expected = "shadow")]
fn area_rejects_unconsumed_shadow() {
    on_main(|| {
        let _ = text_area(openapp_text::GapBuffer::new()).shadow(Shadow::NONE);
    });
}
#[test]
#[should_panic(expected = "padding")]
fn document_rejects_widget_padding_that_does_not_change_page_margins() {
    on_main(|| {
        let _ = openapp_widgets::rich_doc_area().padding(Insets::uniform(4.0));
    });
}
#[test]
#[should_panic(expected = "border")]
fn document_rejects_an_unpainted_widget_border() {
    on_main(|| {
        let _ = openapp_widgets::rich_doc_area().border(openapp_style::Border::NONE);
    });
}
