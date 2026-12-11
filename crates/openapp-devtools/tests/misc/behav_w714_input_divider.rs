//! W7-14: a real Input-workspace divider drag preserves the third pane.
use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_widget::WidgetApp;

fn capture(h: &mut HeadlessHarness<WidgetApp>, name: &str) {
    if let Some(folder) = std::env::var_os("OPENAPP_W714_INPUT_FRAMES") {
        openapp_widgets_testkit::dump::dump_with_traces(
            h,
            &std::path::Path::new(&folder).join(name),
            None,
        )
        .expect("evidence dump");
    }
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=the real wide Input workspace conserves its third pane when the EventLog divider moves; the old same-axis nested pair rescales HitTest and Replay together
#[test]
fn the_wide_input_workspace_drag_preserves_its_nonadjacent_pane() {
    crate::common::on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        openapp_text::install_default_text_model_registry_factory();
        let window = WindowId::from_raw(std::num::NonZeroU64::new(0xb4714).unwrap());
        let _ = openapp_widget::set_devtools_window_predicate(|id| id.raw().get() == 0xb4714);
        let app = openapp_devtools::in_instrument_palette(WidgetApp::new_as_once(window, || {
            WidgetApp::root(DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                window,
            ))
        }));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 1000.0,
                height: 650.0,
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
        let window = h.window_id();
        let root = h.app().runtime(window).unwrap().root().unwrap();
        h.app_mut()
            .runtime_mut(window)
            .unwrap()
            .set_focus(Some(root));
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("3".into()),
                modifiers: Modifiers::NONE
                    .with_cmd(true)
                    .with_alt(true)
                    .with_accelerator(true),
                repeat: false,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let pane = |name: &str| {
            h.app()
                .runtime(window)
                .unwrap()
                .find(openapp_platform::query::Query::type_name(name))
                .into_iter()
                .find(|id| {
                    h.widget_bounds(*id)
                        .is_some_and(|b| b.size.width > 0.0 && b.size.height > 0.0)
                })
                .expect("actual visible Input pane")
        };
        let a = pane("EventLogPane");
        let b = pane("HitTestPaneWidget");
        let c = pane("HitTestReplayPaneWidget");
        let before = [a, b, c].map(|id| h.widget_bounds(id).unwrap());
        let from = Point::new(
            before[0].origin.x + before[0].size.width + 0.5,
            before[0].origin.y + before[0].size.height * 0.5,
        );
        capture(&mut h, "rest");
        h.drag(from, Point::new(from.x + 60.0, from.y), 3);
        h.tick_until_idle();
        capture(&mut h, "dragged");
        let after = [a, b, c].map(|id| h.widget_bounds(id).unwrap());
        assert!(
            (after[0].size.width - before[0].size.width - 60.0).abs() < 0.1,
            "the real EventLog divider must move"
        );
        assert_eq!(
            after[2], before[2],
            "the real nonadjacent Input replay pane was rescaled by the nested same-axis model"
        );
        assert!(
            (after[1].size.width - before[1].size.width + 60.0).abs() < 0.1,
            "the real adjacent pair conserves extent"
        );
    });
}
