//! W5-100: actual pixels distinguish the primary selected part from the wrapper.
#![forbid(unsafe_code)]
use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_platform::query::Query;
use openapp_platform_services::MenuDef;
use openapp_signals::Signal;
use openapp_style::{Style, Styleable};
use openapp_widget::{InkStateStyle, WidgetApp};
use openapp_widgets::split_button;
use openapp_widgets::Accessible as _;
use openapp_widgets_testkit::{on_main, MountSpec};
const GREEN: Color = Color::rgb(19, 181, 73);
const PURPLE: Color = Color::rgb(173, 31, 211);
#[test]
fn primary_selected_part_repaints_and_retoggle_leaves_disclosure_unchanged() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let state = Signal::new(false);
        let paint = Signal::new(GREEN);
        let (state_build, paint_build) = (state.clone(), paint.clone());
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                split_button(state_build, MenuDef::new("List", vec![]))
                    .accessibility_label("List")
                    .style(Style::default().with_background(Color::rgb(61, 67, 79)))
                    .primary_selected_style(InkStateStyle::new().background(paint_build)),
            )
        });
        let mut h = MountSpec::new(Size {
            width: 200.0,
            height: 80.0,
        })
        .install(app);
        h.tick_until_idle();
        let primary = h.find(Query::type_name("ToggleButton"))[0].owner;
        let disclosure = h.find(Query::type_name("MenuButton"))[0].owner;
        let bounds = h.widget_bounds(primary).unwrap();
        let other = h.widget_bounds(disclosure).unwrap();
        let point = Point::new(
            bounds.origin.x + bounds.size.width / 2.0,
            bounds.origin.y + bounds.size.height / 2.0,
        );
        let sample = Point::new(bounds.origin.x + 5.0, bounds.origin.y + 5.0);
        let other_sample = Point::new(other.origin.x + 5.0, other.origin.y + 5.0);
        let off = h.pixel_at_logical(sample.x, sample.y);
        let caret = h.pixel_at_logical(other_sample.x, other_sample.y);
        openapp_widgets_testkit::dump(&mut h, "w5-100/off").expect("scenario dump");
        h.click_at(point);
        h.tick_until_idle();
        assert!(state.get());
        assert_eq!(h.open_popup_count(), 0);
        assert_eq!(h.pixel_at_logical(sample.x, sample.y), [19, 181, 73, 255]);
        assert_eq!(h.pixel_at_logical(other_sample.x, other_sample.y), caret);
        openapp_widgets_testkit::dump(&mut h, "w5-100/selected").expect("scenario dump");
        paint.set(PURPLE);
        h.tick_until_idle();
        assert_eq!(h.pixel_at_logical(sample.x, sample.y), [173, 31, 211, 255]);
        assert_eq!(h.pixel_at_logical(other_sample.x, other_sample.y), caret);
        openapp_widgets_testkit::dump(&mut h, "w5-100/live-selected").expect("scenario dump");
        h.click_at(point);
        h.tick_until_idle();
        assert!(!state.get());
        assert_eq!(h.pixel_at_logical(sample.x, sample.y), off);
        openapp_widgets_testkit::dump(&mut h, "w5-100/off-again").expect("scenario dump");
        h.click_at(point);
        h.tick_until_idle();
        assert!(state.get());
        assert_eq!(h.pixel_at_logical(sample.x, sample.y), [173, 31, 211, 255]);
        assert_eq!(h.open_popup_count(), 0);
    });
}
