//! A translucent pressed wash must not turn the instrument's light text into
//! light-on-light content when embedded in a light application.
use crate::common::on_main;
use openapp_devtools::EventLogPane;
use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::WindowId;
use openapp_style::{platform_bridge::force_system_theme_for_test, Theme};
use openapp_widget::{pseudo, WidgetApp};

#[test]
fn pressed_event_log_text_retains_aa_contrast_in_light_host() {
    on_main(|| {
        let _theme = force_system_theme_for_test(Theme::light());
        let mut h = {
            let __w606_mount_app = // w5-117: the pane mounted through the door, in a window whose
            // theme follows the light host.
            WidgetApp::new(|| {
                let mut pane = EventLogPane::new();
                pane.push_row("READABLE EVENT CONTENT".into());
                WidgetApp::root(openapp_devtools::with_instrument_palette(pane))
            });
            let __w606_mount_size = Size {
                width: 600.0,
                height: 400.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            !h.app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .app_theme_for_test()
                .is_dark(),
            "precondition: the window's theme is the light host's"
        );
        let root = *h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .find(openapp_platform::query::Query::type_name("EventLogPane"))
            .first()
            .unwrap();
        // Hold the actual hit row through production input; focus alone must
        // not satisfy this held-state premise.
        let window = h.window_id();
        let point = openapp_geo::Point::new(40.0, 105.0);
        let target = h
            .hit_chain(point)
            .first()
            .expect("the actual event row is hit-testable")
            .widget;
        openapp_widgets_testkit::drive::hold(&mut h, target);
        assert_ne!(
            h.app()
                .runtime(window)
                .unwrap()
                .arena()
                .pseudo_state_bits(target)
                & pseudo::ACTIVE,
            0,
            "the sampled row must really be held"
        );
        assert_eq!(
            h.app()
                .runtime(window)
                .unwrap()
                .arena()
                .pseudo_state_bits(root)
                & pseudo::PRESSED,
            0,
            "a pointer hold cannot fabricate keyboard activation on the pane"
        );
        let bg = h.pixel_at(300, 105);
        assert_eq!(bg[3], 255, "pane body must stay opaque");
        // Read the actual brightest ink pixel in the first event row, excluding
        // the toolbar and card outline. This checks composited output, not just
        // the nominal palette pair.
        let mut ink = bg;
        for y in 96..114 {
            for x in 8..220 {
                let p = h.pixel_at(x, y);
                if u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2])
                    > u16::from(ink[0]) + u16::from(ink[1]) + u16::from(ink[2])
                {
                    ink = p;
                }
            }
        }
        let ratio =
            (Color::rgb(ink[0], ink[1], ink[2])).contrast_against(Color::rgb(bg[0], bg[1], bg[2]));
        assert!(
            ratio >= 4.5,
            "actual pressed row ink/background contrast {ratio:.2}:1, ink={ink:?}, bg={bg:?}"
        );
    });
}
