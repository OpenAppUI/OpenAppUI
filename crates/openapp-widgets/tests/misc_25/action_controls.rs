use crate::common::on_main;
use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, Shortcut, WindowId};
use openapp_platform_services::{ActionDef, ActionHandle, ActionScopeExt};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::WidgetApp;
use openapp_widgets::{action_button, action_toggle, column, ButtonVariant};
use openapp_widgets_testkit::MountSpec;
use std::{cell::Cell, rc::Rc};

#[test]
fn action_controls_share_metadata_activation_and_checked_state_without_duplicate_shortcuts() {
    on_main(|| {
        let owner = SignalScope::new();
        let enabled = Signal::new(true);
        let title = Signal::new("Save".to_string());
        let checked = Signal::new(false);
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let save = owner.action(
            ActionDef::new("controls.save", title.clone())
                .enabled_when(enabled.clone())
                .shortcut(Shortcut::new(
                    Modifiers::ACCELERATOR,
                    Key::Character("s".into()),
                )),
            move || count.set(count.get() + 1),
        );
        let value = checked.clone();
        let toggle = owner.action(
            ActionDef::new("controls.toggle", "Bold").checked_when(checked.clone()),
            move || value.update(|v| *v = !*v),
        );
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column()
                    .child(action_button(save.clone()))
                    .child(action_toggle(toggle.clone()).variant(ButtonVariant::Toolbar)),
            )
        });
        let mut h = MountSpec::new(Size {
            width: 500.0,
            height: 300.0,
        })
        .install(app);
        h.env().set_reduce_motion(true);
        let shortcut =
            Shortcut::new(Modifiers::ACCELERATOR, Key::Character("s".into())).to_string();
        h.ax_press(&format!("Save  {shortcut}")).unwrap();
        assert_eq!(calls.get(), 1);
        h.chord(Modifiers::ACCELERATOR, Key::Character("s".into()));
        assert_eq!(
            calls.get(),
            2,
            "the adapter must not register a second accelerator"
        );
        h.ax_press("Bold").unwrap();
        assert!(
            checked.peek(),
            "exactly one toggle must reach the command handler"
        );
        title.set("Save document".into());
        h.tick_until_idle();
        h.ax_press(&format!("Save document  {shortcut}")).unwrap();
        assert_eq!(calls.get(), 3);
        enabled.set(false);
        h.tick_until_idle();
        let _ = h.ax_press(&format!("Save document  {shortcut}"));
        h.chord(Modifiers::ACCELERATOR, Key::Character("s".into()));
        assert_eq!(calls.get(), 3);
        drop(owner);
        h.tick_until_idle();
        assert!(!openapp_platform_services::run_action(
            &"controls.save".into()
        ));
    });
}

#[test]
fn mounted_controls_follow_late_registration_replacement_and_owner_retirement() {
    on_main(|| {
        let app =
            WidgetApp::new(|| WidgetApp::root(action_button(ActionHandle::new("controls.late"))));
        let mut h = MountSpec::new(Size {
            width: 400.0,
            height: 200.0,
        })
        .install(app);
        let old = SignalScope::new();
        old.action(ActionDef::new("controls.late", "Old"), || {
            panic!("retired callback")
        });
        h.tick_until_idle();
        let next = SignalScope::new();
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        next.action(ActionDef::new("controls.late", "Replacement"), move || {
            count.set(count.get() + 1)
        });
        drop(old);
        h.tick_until_idle();
        h.ax_press("Replacement").unwrap();
        assert_eq!(calls.get(), 1);
        drop(next);
        h.tick_until_idle();
        assert!(ActionHandle::new("controls.late").definition().is_none());
    });
}

#[test]
fn action_controls_refuse_a_handle_from_another_window() {
    on_main(|| {
        let owner = SignalScope::new();
        let other = WindowId::from_raw(std::num::NonZeroU64::new(992).unwrap());
        let action = owner.action(
            ActionDef::new("controls.foreign", "Foreign").owner_window(other),
            || panic!("cross-window invocation"),
        );
        let app = WidgetApp::new(move || WidgetApp::root(action_button(action.clone())));
        let mut h = MountSpec::new(Size {
            width: 400.0,
            height: 200.0,
        })
        .install(app);
        let _ = h.ax_press("Foreign");
        h.tick_until_idle();
    });
}

#[test]
fn toolbar_overflow_reuses_the_command_and_live_state() {
    on_main(|| {
        let owner = SignalScope::new();
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let action = owner.action(
            ActionDef::new("controls.toolbar", "Run toolbar command"),
            move || count.set(count.get() + 1),
        );
        let app = WidgetApp::new(move || {
            WidgetApp::root(openapp_widgets::toolbar().action(action.clone()))
        });
        let mut h = MountSpec::new(Size {
            width: 500.0,
            height: 200.0,
        })
        .install(app);
        h.env().set_reduce_motion(true);
        h.ax_press("Run toolbar command").unwrap();
        assert_eq!(calls.get(), 1);
        h.resize(Size {
            width: 80.0,
            height: 200.0,
        });
        h.tick_until_idle();
        h.ax_press("More").unwrap();
        h.tick_until_idle();
        h.ax_press("Run toolbar command").unwrap();
        assert_eq!(calls.get(), 2);
    });
}

#[test]
fn a_toolbar_toggle_action_flips_its_command_inline() {
    on_main(|| {
        let owner = SignalScope::new();
        let checked = Signal::new(false);
        let value = checked.clone();
        let bold = owner.action(
            ActionDef::new("controls.toolbar.bold", "Bold").checked_when(checked.clone()),
            move || value.update(|v| *v = !*v),
        );
        let app = WidgetApp::new(move || {
            WidgetApp::root(openapp_widgets::toolbar().toggle_action(bold.clone()))
        });
        let mut h = MountSpec::new(Size {
            width: 500.0,
            height: 200.0,
        })
        .install(app);
        h.env().set_reduce_motion(true);
        h.ax_press("Bold").unwrap();
        assert!(checked.peek(), "the bar's toggle reaches the command once");
        h.tick_until_idle();
        h.ax_press("Bold").unwrap();
        assert!(!checked.peek(), "and flips it back");
    });
}

#[test]
fn open_palettes_track_membership_replacement_and_window_identity() {
    on_main(|| {
        let visible = Signal::new(true);
        let items = openapp_widgets::action_palette_items_keyed_in(visible, WindowId::MAIN);
        let old = SignalScope::new();
        old.action(
            ActionDef::new("palette.live", "Before").owner_window(WindowId::MAIN),
            || {},
        );
        openapp_signals::SignalRuntime::flush();
        assert!(items.peek().iter().any(|item| item.title == "Before"));
        let next = SignalScope::new();
        next.action(
            ActionDef::new("palette.live", "After").owner_window(WindowId::MAIN),
            || {},
        );
        let other = WindowId::from_raw(std::num::NonZeroU64::new(993).unwrap());
        next.action(
            ActionDef::new("palette.live", "Other window").owner_window(other),
            || {},
        );
        drop(old);
        openapp_signals::SignalRuntime::flush();
        let entries: Vec<_> = items
            .peek()
            .into_iter()
            .filter(|item| item.identity.to_string() == "palette.live")
            .collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "After");
        drop(next);
        openapp_signals::SignalRuntime::flush();
        assert!(!items
            .peek()
            .iter()
            .any(|item| item.identity.to_string() == "palette.live"));
    });
}
