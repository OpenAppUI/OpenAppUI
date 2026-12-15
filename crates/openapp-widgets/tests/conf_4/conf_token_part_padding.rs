//! Part padding follows its mounted node's scope, including a live ramp change.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_widgets::Accessible as _;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_signals::Signal;
use openapp_style::{SpacingStep, ThemeSpec};
use openapp_widget::{Sizable, SurfaceStyle, WidgetApp};
use openapp_widgets::{calendar_view, with_theme, CalendarDate, CalendarView};

fn first_sunday(h: &HeadlessHarness<WidgetApp>, date: CalendarDate) -> Rect {
    let hit = h
        .find(openapp_platform::query::Query::label("token panel"))
        .unique_ax()
        .expect("named calendar");
    let id = hit.widget_id().expect("mounted calendar node");
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .widget::<CalendarView>(id)
        .unwrap()
        .day_cell_rect_for_test(date)
        .expect("the selected month contains this day")
}
#[test]
fn a_surface_part_padding_signal_and_its_scoped_ramp_move_real_geometry() {
    on_main(|| {
        let day = CalendarDate::from_ymd(2026, 9, 6); // first Sunday: leading grid column
        let padding = Signal::new(SpacingStep::Md);
        let scope = Signal::new(ThemeSpec::light());
        let (p, t) = (padding.clone(), scope.clone());
        let app = WidgetApp::new(move || {
            WidgetApp::root(with_theme(
                t.clone(),
                calendar_view(Signal::new(day))
                    .width(350.0)
                    .height(280.0)
                    .accessibility_label("token panel")
                    .panel_style(SurfaceStyle::new().padding(p.clone())),
            ))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 350.0,
                height: 280.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let first = first_sunday(&h, day);
        let frame = h.framebuffer_rgba();
        let theme = ThemeSpec::light().resolve();
        padding.set(SpacingStep::Lg);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let second = first_sunday(&h, day);
        assert!(
            (second.origin.x - first.origin.x - (theme.spacing.lg - theme.spacing.md)).abs() < 0.1,
            "part Signal must move the hit rectangle: {first:?} -> {second:?}"
        );
        assert_ne!(
            frame,
            h.framebuffer_rgba(),
            "paint must move with the hit geometry"
        );
        let mut spacing = theme.spacing.clone();
        spacing.lg *= 1.5;
        scope.set(ThemeSpec::light().with_spacing(spacing));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let third = first_sunday(&h, day);
        assert!(
            (third.origin.x - second.origin.x - theme.spacing.lg * 0.5).abs() < 0.1,
            "part token must use the live node ramp: {second:?} -> {third:?}"
        );
    });
}

#[test]
fn an_open_menu_anchor_follows_a_live_spacing_ramp_without_pointer_motion() {
    on_main(|| {
        use openapp_platform_services::{MenuDef, MenuItem};
        use openapp_widgets::{column, menu_button};
        use std::{cell::RefCell, rc::Rc};
        let scope = Signal::new(ThemeSpec::light());
        let anchor_handle = Rc::new(RefCell::new(None));
        let (t, handle) = (scope.clone(), anchor_handle.clone());
        let app = WidgetApp::new(move || {
            let button = menu_button(MenuDef::new("Token menu", vec![
                MenuItem::item("First", None, "u48.fixture.crates.openapp-widgets.tests.conf_4.conf_token_part_padding.rs:88", openapp_signals::Event::new()),
                MenuItem::item("Second", None, "u48.fixture.crates.openapp-widgets.tests.conf_4.conf_token_part_padding.rs:89", openapp_signals::Event::new()),
            ])).menu_panel_style(SurfaceStyle::new().padding(SpacingStep::Md));
            *handle.borrow_mut() = Some(button.highlighted_row_anchor_signal());
            WidgetApp::root(with_theme(t.clone(), column().child(button)))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 400.0,
                height: 300.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.click_at(openapp_geo::space::Point::new(20.0, 14.0));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(h.open_popup_count(), 1, "the menu must actually be open");
        h.mouse_move(openapp_geo::space::Point::new(40.0, 48.0));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let anchor = anchor_handle.borrow().clone().unwrap();
        let (first_index, first) = anchor.peek().expect("pointer highlighted a real row");
        assert_eq!(first_index, 0);
        let first = h
            .app()
            .runtime(h.app().primary_window())
            .unwrap()
            .resolve_popup_region_for_test(&first)
            .expect("live native row region");
        let light = ThemeSpec::light().resolve();
        let mut spacing = light.spacing.clone();
        spacing.md += light.spacing.md * 0.5;
        spacing.lg -= light.spacing.md * 0.5; // preserve the total height and bounds
        scope.set(ThemeSpec::light().with_spacing(spacing));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (second_index, second) = anchor
            .peek()
            .expect("open menu retains its highlighted row");
        assert_eq!(second_index, first_index);
        let second = h
            .app()
            .runtime(h.app().primary_window())
            .unwrap()
            .resolve_popup_region_for_test(&second)
            .expect("live native row region after theme change");
        assert!(
            (second.origin.y - first.origin.y - light.spacing.md * 0.5).abs() < 0.1,
            "published anchor uses the live panel ramp: {first:?} -> {second:?}"
        );
    });
}
