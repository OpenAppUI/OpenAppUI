//! The palette's internal search editor has a task name, independent of
//! its placeholder, query, external layout parent and open generation.
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers};
use openapp_signals::Signal;
use openapp_widget::{Widget, WidgetApp};

pub(crate) fn check(labeled: bool) {
    crate::common::on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();

        let visible = Signal::new(false);
        let observed_visible = visible.clone();
        let app = WidgetApp::new(move || {
            let palette = openapp_widgets::command_palette(visible.clone())
                .placeholder("Type a file or command")
                .items(Signal::new(vec!["Open".to_string(), "Close".to_string()]));
            let root: Box<dyn Widget> = if labeled {
                Box::new(openapp_widgets::labeled("Available actions", palette))
            } else {
                Box::new(palette)
            };
            WidgetApp::root(openapp_widgets::column().child(root))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 640.0,
                height: 520.0,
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
        assert_eq!(
            h.open_popup_count(),
            0,
            "closed control must not fabricate the search owner"
        );
        observed_visible.set(true);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            h.open_popup_count(),
            1,
            "visibility must open the actual mounted palette body"
        );
        let assert_search = |h: &HeadlessHarness<WidgetApp>| {
            let hits: Vec<_> = h
                .ax_hits()
                .into_iter()
                .filter(|hit| hit.node.role == openapp_a11y::AxRole::TextField)
                .collect();
            assert_eq!(
                hits.len(),
                1,
                "the actual popup search editor must be mounted"
            );
            assert_eq!(hits[0].announced_label.as_deref(), Some("Search commands"));
            let bounds = hits[0].bounds.expect("search field has native bounds");
            assert!(bounds.size.width > 0.0 && bounds.size.height > 0.0);
        };
        assert_search(&h);
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "Op".to_owned(),
                }
                .build(),
            );
            h.tick()
        };
        assert_search(&h);
        let search = h
            .find(openapp_platform::query::Query::label("Search commands"))
            .unique_ax()
            .expect("named search after typing");
        assert_eq!(
            search.node.value.as_deref(),
            Some("Op"),
            "real focused editor must receive the query"
        );
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Escape,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            h.ax_hits()
                .into_iter()
                .all(|hit| hit.node.role != openapp_a11y::AxRole::TextField),
            "closed palette must remove the old search editor"
        );
        observed_visible.set(true);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_search(&h);
    });
}
