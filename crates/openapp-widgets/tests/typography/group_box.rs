use openapp_geo::{Insets, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Sizable, Styled};
use openapp_widgets::{container, group_box};
use openapp_widgets_testkit::on_main;

fn check(mode: u8) {
    on_main(move || {
        let size = Signal::new(18.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let widget = rt.scope_run(|| {
            let group = group_box("Network settings").width(120.0).height(80.0);
            let group = if mode == 1 {
                group.font_size(size.clone())
            } else {
                group
            };
            let parent = container().padding(Insets::uniform(80.0)).body(group);
            if mode == 2 {
                parent.font_size(size.clone())
            } else {
                parent
            }
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(root);
        let theme = Signal::new(Theme::light());
        rt.subscribe_theme(theme.clone());
        SignalRuntime::flush();
        rt.layout(Size {
            width: 600.0,
            height: 300.0,
        });
        let mut children = Vec::new();
        rt.arena().get(root).unwrap().children(&mut children);
        let id = children[0];
        for value in [18.0, 32.0, 9.0] {
            if mode > 0 {
                size.set(value);
            }
            let mut ramp = Theme::light();
            ramp.type_scale.body = if mode > 0 { 25.0 } else { value };
            theme.set(ramp);
            SignalRuntime::flush();
            let mut painter = MockPainter::default();
            rt.paint(&mut painter);
            let title = painter.paragraph_records.first().expect("title painted");
            let expected = openapp_text::LaidOutParagraph::from_simple_string(
                "Network settings",
                value,
                Color::rgb(0, 0, 0),
                openapp_geo::LayoutDirection::Ltr,
            );
            assert_eq!(title.intrinsic_size, expected.intrinsic_size());
            let rect = rt.bounds_for_test_support().get(id).unwrap();
            assert!(
                title.origin.y + title.intrinsic_size.height <= rect.origin.y - 1.0,
                "measured title must stay above the frame"
            );
            let overflow = rt.arena().get(id).unwrap().paint_overflow();
            assert!(overflow.top >= rect.origin.y - title.origin.y);
            assert!(
                overflow.right + rect.size.width >= title.intrinsic_size.width + 8.0,
                "wide title ink must be in the damage footprint"
            );
        }
    });
}
#[test]
fn group_title_tracks_explicit_size() {
    check(1);
}
#[test]
fn group_title_tracks_theme_body() {
    check(0);
}

#[test]
fn group_title_growth_and_shrink_clear_retained_ink() {
    on_main(|| {
        let size = Signal::new(12.0);
        let title = Signal::new("Settings".to_string());
        let mut h = openapp_widgets_testkit::mount(
            Size {
                width: 600.0,
                height: 300.0,
            },
            || {
                container()
                    .background(Paint::Solid(Color::rgb(255, 255, 255)))
                    .padding(Insets::uniform(80.0))
                    .body(
                        group_box(title.clone())
                            .font_size(size.clone())
                            .width(120.0)
                            .height(80.0),
                    )
            },
        );
        let clean = h.framebuffer_rgba();
        size.set(32.0);
        title.set("Network settings".to_string());
        h.tick_until_idle();
        assert_ne!(clean, h.framebuffer_rgba());
        title.set("WiFi".to_string());
        h.tick_until_idle();
        assert!(
            !h.last_frame_was_full_clear(),
            "title-only shrink must exercise partial repaint"
        );
        let partial = h.framebuffer_rgba();
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .mark_root_paint_dirty_window_scoped();
        h.faults().force_full_clear_next();
        h.tick();
        assert_eq!(
            partial,
            h.framebuffer_rgba(),
            "old wide-title ink must be cleared"
        );
        size.set(12.0);
        title.set("Settings".to_string());
        h.tick_until_idle();
        assert_eq!(
            clean,
            h.framebuffer_rgba(),
            "returning to original metrics must restore original pixels"
        );
    });
}

#[test]
fn group_title_inherits_ancestor_size() {
    check(2);
}
