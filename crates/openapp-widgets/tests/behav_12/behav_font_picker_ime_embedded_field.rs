//! Card **CB-combobox-embed-textfield** (P1) — `FontPicker` inherits the embedded
//! focused `TextField` from the `Combobox` it wraps.
//!
//! `FontPicker` is a thin adapter over `Combobox<String>`; the type-to-filter
//! entry bug (typing/IME reach no model) lives in the combobox, so the font
//! picker inherits BOTH the defect and the fix. These witnesses drive a REAL
//! open + type / IME sequence through `HeadlessHarness::dispatch_event` against a
//! mounted font picker and assert the genuine observable: the caller-owned family
//! `Signal<String>` the picker two-way-binds (via the inner combobox `text`) + the
//! substring filter over the live font enumeration is preserved.
//!
//! RED at HEAD: the wrapped combobox opens a FIELDLESS list with no focusable
//! descendant, so typed / committed text reaches no model and the family signal
//! stays empty. GREEN after the combobox embeds the auto-focused field.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::sync::Once;

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, font_picker};

use common::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn ime_commit(text: &str) -> UiEvent {
    UiEvent::ImeCommit {
        text: text.to_string(),
    }
}

// ── Typing into the font picker lands in the bound family signal ─────────────
#[test]
fn font_picker_typed_text_lands_in_family_signal() {
    on_main(|| {
        install_defaults();
        let selected: Signal<String> = Signal::new(String::new());
        // The picker enumerates the live host font families internally.
        let app = WidgetApp::new({
            let selected = selected.clone();
            move || WidgetApp::root(column().child(font_picker(selected.clone())))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Point::new(30.0, 14.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        // The embedded field auto-focuses on open; a typed character reaches it.
        assert!(
            h.focused_widget().is_some(),
            "opening the font picker must auto-focus its embedded search field"
        );
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "M";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "e";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            selected.peek(),
            "Me",
            "typed characters must reach the font picker's auto-focused embedded \
             field and update the caller-owned family signal (the inherited \
             Combobox embed)"
        );
    });
}

// ── An IME commit lands in the bound family signal ───────────────────────────
#[test]
fn font_picker_ime_commit_lands_in_family_signal() {
    on_main(|| {
        install_defaults();
        let selected: Signal<String> = Signal::new(String::new());
        let app = WidgetApp::new({
            let selected = selected.clone();
            move || WidgetApp::root(column().child(font_picker(selected.clone())))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Point::new(30.0, 14.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        let _ = h.dispatch_event(&ime_commit("ゴシック"));
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            selected.peek(),
            "ゴシック",
            "an IME commit must land in the font picker's bound family signal — \
             proving the inherited focusable, token-owning embedded field received \
             focus + IME"
        );
    });
}
