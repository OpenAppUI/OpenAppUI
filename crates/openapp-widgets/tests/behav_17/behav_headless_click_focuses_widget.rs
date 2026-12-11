//! `HeadlessHarness::click(widget_id)` — click a widget BY IDENTITY.
//!
//! Regression + ergonomics witness for the harness click/focus convenience.
//! Before this API, a test had to hand-roll: read the runtime bounds snapshot,
//! find the widget's rect, compute its center, and dispatch a MouseDown +
//! MouseUp pair — and guessing a pixel coordinate instead (the easy mistake)
//! silently misses a deeply-nested widget. `harness.click(id)` looks the bounds
//! up itself, so click-to-focus is a two-liner.
//!
//! ## Why this is a real witness
//!
//! `click` / `focused_widget` / `widget_bounds` did not exist before this
//! change — the file fails to COMPILE without them. Behaviorally: remove the
//! `App::widget_bounds` override on `WidgetApp` and `click` panics ("no
//! laid-out bounds"); remove the click's `request_focus` path and the focus
//! assertion goes RED.

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::Size;
use openapp_text::{install_default_text_model_registry_factory, EditHistory};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text_field};

const SIZE: Size = Size {
    width: 320.0,
    height: 120.0,
};

#[test]
fn click_focuses_a_text_field_by_identity() {
    on_main(|| {
        install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let root = || WidgetApp::root(column().child(field));
        let app = WidgetApp::new_once(root);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let field_id = handle.widget_id().expect("field minted a WidgetId");

        // The harness exposes the widget's laid-out bounds by identity.
        let bounds = harness
            .widget_bounds(field_id)
            .expect("the field is laid out after warmup ticks");
        assert!(
            bounds.size.width > 0.0 && bounds.size.height > 0.0,
            "field bounds should be non-degenerate; got {bounds:?}"
        );

        // Precondition: nothing focused yet.
        assert_eq!(
            harness.focused_widget(),
            None,
            "precondition: no widget is focused before the click"
        );

        // Click the field BY IDENTITY — no guessed pixel coordinates.
        harness.click(field_id);

        assert_eq!(
            harness.focused_widget(),
            Some(field_id),
            "clicking a text field by identity must focus it"
        );
    });
}

#[test]
fn click_then_type_reaches_the_focused_field() {
    on_main(|| {
        install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hi".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let root = || WidgetApp::root(column().child(field));
        let app = WidgetApp::new_once(root);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let field_id = handle.widget_id().expect("field minted a WidgetId");

        // Click to focus BY IDENTITY, then type — the whole point: a reliable
        // click enables real-keystroke interaction tests (no set_text shortcut).
        harness.click(field_id);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "!".to_string(),
            }
            .build(),
        );
        harness.tick();

        assert_eq!(
            handle.text(),
            "hi!",
            "a TextInput after clicking the field must reach the focused field"
        );
    });
}
