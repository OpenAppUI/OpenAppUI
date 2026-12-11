//! Paint consumes editor geometry prepared by runtime or an explicit fixture.
use openapp_geo::space::{Committed, Rect};
use openapp_paint::test_support::MockPainter;
use openapp_widget::{Widget, WidgetArena};

fn check(mut widget: Box<dyn Widget>) {
    let bounds = Rect::<Committed>::new(23.0, 31.0, 240.0, 90.0);
    let arena = WidgetArena::new();
    let theme = openapp_style::Theme::light();
    let style = openapp_style::ComputedStyle::root_default();
    // Fixture id: isolated direct-paint refusal / prepared fixture control.
    let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(0xED17).unwrap());
    let mut painter = MockPainter::new();
    let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut ctx =
            openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, id, &arena);
        ctx.theme = style.clone();
        widget.paint(&mut ctx, bounds);
    }));
    assert!(
        refused.is_err(),
        "first paint must refuse an editor without prepared geometry"
    );
    assert_eq!(
        painter.paragraph_calls().count(),
        0,
        "unprepared paint emitted text"
    );

    // The SAME editor then succeeds through the actual detached preparation door.
    let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
    geometry.prepare(widget.as_mut(), bounds);
    let mut painter = MockPainter::new();
    {
        let mut ctx =
            openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, id, &arena);
        ctx.theme = style;
        geometry.paint(&mut ctx, widget.as_ref());
    }
    assert!(
        painter.paragraph_calls().count() > 0,
        "prepared nonempty editor must draw its paragraph"
    );
}

#[test]
fn all_four_editors_require_explicit_preparation_before_paint() {
    crate::common::on_main(|| {
        use openapp_text::{RichStyle, StyledString};
        check(Box::new(
            openapp_widgets::text_field(openapp_text::GapBuffer::from("ready")).build(),
        ));
        check(Box::new(
            openapp_widgets::text_area(openapp_text::GapBuffer::from("ready")).build(),
        ));
        check(Box::new(
            openapp_widgets::rich_text_field(StyledString::with_text("ready", RichStyle::plain()))
                .build(),
        ));
        check(Box::new(
            openapp_widgets::rich_text_area(StyledString::with_text("ready", RichStyle::plain()))
                .build(),
        ));
    });
}
