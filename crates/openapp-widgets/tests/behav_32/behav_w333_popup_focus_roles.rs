//! **A popup's focus ROLE decides what happens to the focus behind it**
//! (card `w3-33`).
//!
//! Every popup pushes a focus scope. What the scope does to the widget that
//! holds focus behind the popup is the popup's declared role
//! (`PopupFocus`), not its content — a menu has nothing focusable and still
//! owns the keyboard; a combobox's candidate list has nothing focusable and
//! must leave the keyboard with the field being edited:
//!
//! - `Modal` (the default) pins the MENU contract: while it is open the field
//!   behind it is blurred (typing cannot reach it), and on dismiss the field
//!   gets focus back;
//! - `Accessory` leaves the field focused: it keeps focus across ring
//!   rebuilds, typed text lands in it, and Tab still cycles the window.
//!
//! Both arms mount a plain popup with NOTHING focusable in it over a
//! Tab-focused field.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{OverlayOrigin, Popup, PopupAnchor, PopupFocus, WidgetApp};
use openapp_widgets::{column, text, text_field_bound};

use crate::common::on_main;

struct Scene {
    h: HeadlessHarness<WidgetApp>,
    first: Signal<String>,
}

/// Two bound fields, the first focused by Tab, then a plain popup with
/// nothing focusable mounted over them.
fn scene(role: Option<PopupFocus>) -> Scene {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let first = Signal::new("one".to_string());
    let second = Signal::new("two".to_string());
    let app = {
        let (first, second) = (first.clone(), second.clone());
        WidgetApp::new(move || {
            WidgetApp::root(
                column()
                    .child(text_field_bound(first.clone()).build())
                    .child(text_field_bound(second.clone()).build()),
            )
        })
        .theme(Signal::new(Theme::light()))
    };
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 400.0,
            height: 300.0,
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
    let _ = h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let focused = h.focused_widget();
    assert!(focused.is_some(), "fixture: Tab focuses the first field");
    let popup = Popup::new(text("nothing focusable in here"))
        .anchor(PopupAnchor::window_center())
        .dismiss_on_escape(true);
    let popup = match role {
        Some(role) => popup.focus_role(role),
        None => popup,
    };
    let rt = h
        .app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime");
    let _ = rt.push_popup(popup, OverlayOrigin::Window);
    assert_eq!(rt.popup_stack_depth(), 1, "fixture: the popup is mounted");
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    Scene { h, first }
}

#[test]
fn a_modal_popup_blurs_the_field_behind_it_and_gives_focus_back() {
    on_main(|| {
        let mut s = scene(None);
        let field = {
            // The field that held focus before the popup: the first text field.
            let rt =
                s.h.app_mut()
                    .runtime_mut(WindowId::MAIN)
                    .expect("MAIN runtime");
            rt.find(openapp_platform::query::Query::type_name("TextField"))[0]
        };
        assert_eq!(
            s.h.focused_widget(),
            None,
            "a modal popup (the default — a menu) blurs the field behind it while it is open"
        );
        let _ = s.h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "a".to_string(),
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = s.h.now();
            for _ in 0..__w606_frame_count {
                let _ = s.h.tick();
            }
        };
        assert_eq!(
            s.first.peek(),
            "one",
            "typing with a modal popup open does not reach the field behind it"
        );
        let _ = s.h.press_key(Key::Escape);
        {
            let __w606_frame_count: u64 = 2;
            let _ = s.h.now();
            for _ in 0..__w606_frame_count {
                let _ = s.h.tick();
            }
        };
        assert_eq!(
            s.h.focused_widget(),
            Some(field),
            "dismissing a modal popup gives the field its focus back"
        );
    });
}

#[test]
fn an_accessory_popup_leaves_the_field_behind_it_in_edit() {
    on_main(|| {
        let mut s = scene(Some(PopupFocus::Accessory));
        let (first_field, second_field) = {
            let rt =
                s.h.app_mut()
                    .runtime_mut(WindowId::MAIN)
                    .expect("MAIN runtime");
            let ids = rt.find(openapp_platform::query::Query::type_name("TextField"));
            (ids[0], ids[1])
        };
        assert_eq!(
            s.h.focused_widget(),
            Some(first_field),
            "an accessory popup leaves the field behind it focused across ring rebuilds"
        );
        let _ = s.h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "a".to_string(),
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = s.h.now();
            for _ in 0..__w606_frame_count {
                let _ = s.h.tick();
            }
        };
        assert_ne!(
            s.first.peek(),
            "one",
            "typing with an accessory popup open lands in the field behind it"
        );
        let _ = s.h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = s.h.now();
            for _ in 0..__w606_frame_count {
                let _ = s.h.tick();
            }
        };
        assert_eq!(
            s.h.focused_widget(),
            Some(second_field),
            "Tab still cycles the window with an accessory popup open"
        );
    });
}
