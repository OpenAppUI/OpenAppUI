//! Heat 1 lane A — U5-16: hand-spelled `command() || ctrl` guards become
//! `Shortcut::accelerator_class(mods, nav_platform())`.
//!
//! Behavioural arm with the navigation platform PINNED (the plat-09
//! `caret_nav_platform_for_test` seam), both arms on every host: under a Linux
//! pin a Super chord arrives as the physical `cmd` bit with no accelerator twin
//! (Ctrl is Linux's primary); under a macOS pin the same bit is ⌘. Either way it
//! is a command-class chord, so it must not delete in a focused TextField or
//! open a closed Dropdown. Plain Backspace and plain Space are the non-vacuity
//! controls.
//!
//! Host note (lane report): `Modifiers::command()` reads `Platform::current()`,
//! not the pin, and on a macOS host `command() || ctrl` and `accelerator_class`
//! are the same bit set — this arm is RED at base only on a Linux host. The RED
//! witness on every host is the source arm
//! `ap15_h1_input_doors::u5_16_no_hand_spelled_command_ctrl_guard_in_widgets`.

use crate::common::on_main;
use openapp_geo::{Platform, Size};
use openapp_platform::{Key, Modifiers};
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::*;

struct Pin;
impl Pin {
    fn new(platform: Platform) -> Self {
        caret_nav_platform_for_test(Some(platform));
        Pin
    }
}
impl Drop for Pin {
    fn drop(&mut self) {
        caret_nav_platform_for_test(None);
    }
}

/// The physical `cmd` bit with no accelerator twin: Super from the Linux
/// translator; under a macOS pin the same bit is ⌘. A command chord either way.
const SUPER: Modifiers = Modifiers::NONE.with_cmd(true);
/// Both arms on every host: Linux (Super is the non-primary command key) and
/// macOS (⌘ is the primary).
const PINS: [Platform; 2] = [Platform::Linux, Platform::MacOs];

fn key(
    h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>,
    key: Key,
    modifiers: Modifiers,
) {
    h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key,
            modifiers,
            repeat: false,
        }
        .build(),
    );
    let _ = h.tick();
}

#[test]
fn super_backspace_leaves_a_focused_text_field_unchanged_under_each_pin() {
    for platform in PINS {
        on_main(move || {
            let _pin = Pin::new(platform);
            openapp_text::install_default_text_model_registry_factory();
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            let b = text_field(EditHistory::new(openapp_text::GapBuffer::from(
                "abc".to_owned(),
            )))
            .accessibility_label("Guard field");
            let handle = b.handle();
            let field = b.build();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 300.0,
                height: 40.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(field)));
            for _ in 0..4 {
                let _ = h.tick();
            }
            assert!(h.ax_focus("Guard field"), "fixture focus");
            handle.select(3..3);
            let _ = h.tick();
            key(&mut h, Key::Backspace, SUPER);
            assert_eq!(
                handle.text().with(str::to_owned),
                "abc",
                "U5-16 ({platform:?} pinned): the physical cmd chord on Backspace is a command-class chord, not a plain Backspace"
            );
            key(&mut h, Key::Backspace, Modifiers::NONE);
            assert_eq!(
                handle.text().with(str::to_owned),
                "ab",
                "control ({platform:?}): plain Backspace deletes"
            );
        });
    }
}

#[test]
fn super_space_leaves_a_closed_dropdown_closed_under_each_pin() {
    for platform in PINS {
        on_main(move || {
            let _pin = Pin::new(platform);
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            let d = dropdown(Signal::new(0usize))
                .accessibility_label("Guard dropdown")
                .option(0usize, "Zero")
                .option(1usize, "One");
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 300.0,
                height: 200.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(d)));
            for _ in 0..4 {
                let _ = h.tick();
            }
            assert!(h.ax_focus("Guard dropdown"), "fixture focus");
            assert!(!h.has_open_popup(), "fixture starts closed");
            key(&mut h, Key::Space, SUPER);
            for _ in 0..2 {
                let _ = h.tick();
            }
            assert!(
                !h.has_open_popup(),
                "U5-16 ({platform:?} pinned): the physical cmd chord on Space is a command-class chord and must not open the Dropdown"
            );
            key(&mut h, Key::Space, Modifiers::NONE);
            for _ in 0..2 {
                let _ = h.tick();
            }
            assert!(
                h.has_open_popup(),
                "control ({platform:?}): plain Space opens the focused Dropdown"
            );
        });
    }
}
