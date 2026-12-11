//! Native edit-menu selections must precede later input from the same OS burst.
use openapp::{text_field_bound, Accessible, Signal, Size, WidgetApp};
use openapp_platform::{App, Key, Modifiers, WindowId};
use openapp_platform_services::{dispatch_menu_role, MenuRole};
use openapp_test_worker::on_main;

fn select_all_then_type(occluded: bool) {
    on_main(move || {
        let value = Signal::new("original".to_string());
        let model = value.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                text_field_bound(model.clone())
                    .accessibility_label("Native menu field")
                    .build(),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 260.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        h.ax_press("Native menu field").unwrap();
        h.tick_until_idle();
        h.app_mut().set_headless_occluded(WindowId::MAIN, occluded);
        // On macOS Cmd+A is consumed by NSMenu; only key-up and subsequent
        // typing reach winit. The actual failing trace has its first update
        // boundary between "u" and "p".
        dispatch_menu_role(MenuRole::SelectAll);
        h.app_mut().on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyUp {
                key: Key::Character("a".into()),
                modifiers: Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
            }
            .build(),
        );
        h.app_mut().on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::TextInput { text: "u".into() }.build(),
        );
        h.app_mut().about_to_wait();
        h.app_mut().on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::TextInput { text: "p".into() }.build(),
        );
        h.app_mut().about_to_wait();
        assert_eq!(
            value.peek(),
            "up",
            "Select All must not run after the first replacement character"
        );
    });
}
#[test]
fn native_select_all_precedes_later_text_in_a_visible_window() {
    select_all_then_type(false);
}
#[test]
fn native_select_all_precedes_later_text_in_an_occluded_window() {
    select_all_then_type(true);
}
