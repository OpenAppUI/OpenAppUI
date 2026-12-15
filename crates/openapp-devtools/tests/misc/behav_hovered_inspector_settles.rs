//! A pointer resting over the DevTools window leaves it idle.
//!
//! Before each wake the runtime reconciles every window's pointer: it
//! re-resolves the hovered path and settles the hover-driven cursor
//! declaration. For the DevTools window that is inspector work. Recorded into
//! the trace ring the window displays, it advanced the ring's epoch, the
//! status count repainted, and the repaint re-resolved the pointer again:
//! the window never settled once a pointer hovered it, in every workspace.
use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::{Point, Size};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_widget::WidgetApp;

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=the DevTools window's own pointer reconciliation is not recorded into the ring it displays, so a hovered inspector reaches idle in every workspace
#[test]
fn a_hovered_inspector_window_settles_in_every_workspace() {
    crate::common::on_main(|| {
        for workspace in ["1", "2", "3", "4", "5"] {
            let _ = install_devtools_with(DevToolsConfig::default());
            openapp_text::install_default_text_model_registry_factory();
            let window = WindowId::from_raw(std::num::NonZeroU64::new(0xb4715).unwrap());
            let _ = openapp_widget::set_devtools_window_predicate(|id| id.raw().get() == 0xb4715);
            let app =
                openapp_devtools::in_instrument_palette(WidgetApp::new_as_once(window, || {
                    WidgetApp::root(DevToolsRoot::new_for_test(
                        openapp_platform::WindowId::MAIN,
                        window,
                    ))
                }));
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 1000.0,
                height: 650.0,
            })
            .unpainted()
            .install(app);
            for _ in 0..3 {
                let _ = h.tick();
            }
            let window = h.window_id();
            let root = h.app().runtime(window).unwrap().root().unwrap();
            h.app_mut()
                .runtime_mut(window)
                .unwrap()
                .set_focus(Some(root));
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(workspace.into()),
                    modifiers: Modifiers::NONE
                        .with_cmd(true)
                        .with_alt(true)
                        .with_accelerator(true),
                    repeat: false,
                }
                .build(),
            );
            h.tick_until_idle();

            // Rest the pointer inside the workspace, away from any divider.
            let _ = h.mouse_move(Point::new(354.0, 352.0));
            let _ = h.tick();
            // Settling panics when the window still owes a frame after the
            // harness's frame budget: the hovered window must go idle.
            h.tick_until_idle();
        }
    });
}
