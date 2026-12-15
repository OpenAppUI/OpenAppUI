use openapp_a11y::{AxLiveRegion, AxRole};
use openapp_geo::Size;
use openapp_platform::Key;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{announcement, button, column};
use openapp_widgets_testkit::{on_main, MountSpec};

#[test]
fn mounted_announcement_updates_the_published_live_region_without_taking_focus() {
    on_main(|| {
        let message = Signal::new("Ready".to_owned());
        let app = WidgetApp::new_once({
            let message = message.clone();
            move || {
                WidgetApp::root(
                    column()
                        .child(button("Before"))
                        .child(announcement(message))
                        .child(button("After")),
                )
            }
        });
        let mut h = MountSpec::new(Size {
            width: 300.,
            height: 200.,
        })
        .unpainted()
        .install(app);
        h.tick();
        h.press_key(Key::Tab);
        h.tick();
        let focused = h.focused_widget().unwrap();
        let initial = h
            .ax_hits()
            .into_iter()
            .find(|hit| hit.node.role == AxRole::Alert)
            .unwrap();
        let id = initial.widget_id().unwrap();
        assert_eq!(initial.node.name.as_deref(), Some("Ready"));
        // PR #230 note 7: the region claims no box; the publisher keeps it as
        // a zero-size live region instead of the widget faking a 1x1 extent.
        assert_eq!(
            initial.bounds.unwrap().size,
            Size {
                width: 0.,
                height: 0.,
            }
        );
        assert!(!initial.actions.focus);
        message.set("Moved to position three".into());
        h.tick();
        h.tick();
        let updated = h
            .ax_hits()
            .into_iter()
            .find(|hit| hit.widget_id() == Some(id))
            .unwrap();
        assert_eq!(
            updated.node.name.as_deref(),
            Some("Moved to position three")
        );
        assert_eq!(updated.node.state.live_region, Some(AxLiveRegion::Polite));
        let native = openapp_a11y::__private::ax_node_to_accesskit(&updated.node);
        assert_eq!(native.live(), Some(accesskit::Live::Polite));
        assert_eq!(h.focused_widget(), Some(focused));
        h.press_key(Key::Tab);
        h.tick();
        let after = h
            .ax_hits()
            .into_iter()
            .find(|hit| hit.node.name.as_deref() == Some("After"))
            .unwrap();
        assert_eq!(h.focused_widget(), after.widget_id());
    });
}

/// PR #230 note 7: a mounted announcement has a zero layout extent and still
/// appears in the full AccessKit publication (and the hit list) as a polite
/// live region, before and after its message changes.
#[test]
fn zero_size_announcement_is_published_as_a_live_region() {
    on_main(|| {
        let message = Signal::new("Saved".to_owned());
        let app = WidgetApp::new_once({
            let message = message.clone();
            move || {
                WidgetApp::root(
                    column()
                        .child(button("Before"))
                        .child(announcement(message))
                        .child(button("After")),
                )
            }
        });
        let mut h = MountSpec::new(Size {
            width: 300.,
            height: 200.,
        })
        .unpainted()
        .install(app);
        h.tick();
        let published = |h: &openapp_platform::headless::HeadlessHarness<WidgetApp>, name: &str| {
            let update = h
                .app()
                .runtime(openapp_platform::WindowId::MAIN)
                .unwrap()
                .publish_full_ax_tree()
                .into_accesskit();
            update
                .nodes
                .iter()
                .find(|(_, node)| node.label() == Some(name))
                .map(|(_, node)| (node.role(), node.live(), node.bounds()))
        };
        let hit_size = |h: &openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            h.ax_hits()
                .into_iter()
                .find(|hit| hit.node.role == AxRole::Alert)
                .and_then(|hit| hit.bounds)
                .map(|bounds| bounds.size)
        };
        let (role, live, bounds) =
            published(&h, "Saved").expect("the zero-size announcement is in the AX tree");
        assert_eq!(role, accesskit::Role::Alert);
        assert_eq!(live, Some(accesskit::Live::Polite));
        let bounds = bounds.expect("published with its committed bounds");
        assert_eq!((bounds.width(), bounds.height()), (0.0, 0.0));
        assert_eq!(
            hit_size(&h),
            Some(Size {
                width: 0.,
                height: 0.,
            })
        );
        message.set("Saved again".into());
        h.tick();
        h.tick();
        assert!(
            published(&h, "Saved again").is_some(),
            "the updated message is published on the same zero-size node"
        );
    });
}

#[test]
fn embedded_named_image_decodes_through_the_existing_native_decoder() {
    on_main(|| {
        const PNG: openapp_paint::AppAsset = openapp_paint::app_asset!(
            "test.image",
            "../openapp-paint/tests/goldens/golden_harness_self_test.png"
        );
        let image = PNG.image().unwrap();
        assert!(image.is_decoded());
        assert!(image.width() > 0 && image.height() > 0);
        const SVG: openapp_paint::AppAsset =
            openapp_paint::app_asset!("test.icon", "../../templates/desktop/assets/logo.svg");
        assert!(SVG.icon().is_ok());
    });
}
