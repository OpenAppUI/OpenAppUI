//! ===========================================================================
//! **A menu opened from the keyboard starts on its first enabled row**
//! (family 4, measured by openapp-46 in w3-19).
//! ===========================================================================
//!
//! Native (NSMenu / a macOS pop-up button): a menu opened with ArrowDown,
//! Space or Enter comes up with its FIRST ENABLED row highlighted, so the
//! next Enter activates it and the next arrow moves from there; a menu opened
//! with the pointer comes up with nothing highlighted. `MenuButton` opened
//! from the keyboard highlighted NO row.
//!
//! Real runtime, real input: the trigger is focused with Tab, then opened
//! with each opening key; the observable is the button's own public
//! `highlighted_row_anchor_signal()` surface (`Some((row, rect))` while a row is
//! highlighted). The fixture's first row is DISABLED and its second a
//! separator, so "first enabled row" is row 2, not row 0. A pointer open is
//! the control: nothing highlighted.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::Key;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, menu_button};

use crate::common::on_main;

const WIN: Size = Size {
    width: 360.0,
    height: 320.0,
};

/// Row 0 disabled, row 1 a separator, rows 2 and 3 enabled actions.
fn def() -> MenuDef {
    MenuDef::new(
        "Edit",
        vec![
            MenuItem::disabled("Undo"),
            MenuItem::separator(),
            MenuItem::item("Cut", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_button_keyboard_open_highlights_first_row.rs:44", openapp_signals::Event::new()),
            MenuItem::item("Copy", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_button_keyboard_open_highlights_first_row.rs:45", openapp_signals::Event::new()),
        ],
    )
}

/// The first enabled row of [`def`].
const FIRST_ENABLED: usize = 2;

type Anchor = openapp_signals::ReadSignal<Option<(usize, openapp_widget::PopupRegion)>>;

fn mount() -> (HeadlessHarness<WidgetApp>, Anchor) {
    let slot: std::rc::Rc<std::cell::RefCell<Option<Anchor>>> = Default::default();
    let out = slot.clone();
    let app = WidgetApp::new(move || {
        let mb = menu_button(def());
        *out.borrow_mut() = Some(mb.highlighted_row_anchor_signal());
        WidgetApp::root(column().child(mb))
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    let anchor = slot.borrow().clone().expect("the trigger was built");
    (h, anchor)
}

/// The open menu's rows in the AX tree (0 while the menu is closed).
fn menu_rows(h: &HeadlessHarness<WidgetApp>) -> usize {
    h.ax_hits()
        .into_iter()
        .filter(|hit| hit.node.role == openapp_a11y::AxRole::MenuItem)
        .count()
}

#[test]
fn a_keyboard_open_highlights_the_first_enabled_row_a_pointer_open_none() {
    let findings: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut out = Vec::new();
        for (name, key) in [
            ("ArrowDown", Key::ArrowDown),
            ("Space", Key::Space),
            ("Enter", Key::Enter),
        ] {
            let (mut h, anchor) = mount();
            h.press_key(Key::Tab);
            h.press_key(key);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if menu_rows(&h) == 0 {
                out.push(format!(
                    "{name} on the focused trigger did not open the menu"
                ));
                continue;
            }
            match anchor.peek() {
                Some((row, _)) if row == FIRST_ENABLED => {}
                other => out.push(format!(
                    "{name} opens the menu with {:?} highlighted — native starts on the first \
                     ENABLED row ({FIRST_ENABLED}; row 0 is disabled, row 1 a separator)",
                    other.map(|(row, _)| row)
                )),
            }
        }

        // Control: a pointer open highlights nothing.
        let (mut h, anchor) = mount();
        let trigger = h
            .ax_hits()
            .into_iter()
            .find(|hit| hit.node.role == openapp_a11y::AxRole::Button)
            .and_then(|hit| hit.bounds)
            .expect("the trigger is laid out");
        h.click_at(openapp_geo::Point::new(
            trigger.origin.x + trigger.size.width / 2.0,
            trigger.origin.y + trigger.size.height / 2.0,
        ));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if menu_rows(&h) == 0 {
            out.push("control: the pointer press did not open the menu (no menu rows)".into());
        } else if let Some((row, _)) = anchor.peek() {
            out.push(format!(
                "a POINTER open highlights row {row} — native opens with nothing highlighted"
            ));
        }
        out
    });
    assert!(
        findings.is_empty(),
        "a MenuButton's opening highlight is not native:\n  {}",
        findings.join("\n  ")
    );
}
