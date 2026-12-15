#![cfg(feature = "ui-testing")]
//! Shortcut help and a key press agree about which chords run: a chord outside
//! the accelerator tier is reported as one no key press runs, and none does.
use openapp::testing::{run, Ui};
use openapp::{prelude::*, ShortcutDisposition};
use std::rc::Rc;

#[test]
fn help_and_a_key_press_agree_about_a_chord_outside_the_accelerator_tier() {
    run(|| {
        let calls = Rc::new(std::cell::Cell::new(0));
        let owner = SignalScope::new();
        let alt_j = Shortcut::new(Modifiers::ALT, Key::Character("j".into()));
        let accel_j = Shortcut::new(Modifiers::ACCELERATOR, Key::Character("j".into()));
        for (id, chord, weight) in [("tier.alt", &alt_j, 1), ("tier.accelerator", &accel_j, 10)] {
            let count = calls.clone();
            owner.action(ActionDef::new(id, id).shortcut(chord.clone()), move || {
                count.set(count.get() + weight)
            });
        }
        let mut ui = Ui::new(
            WidgetApp::new(|| WidgetApp::root(text("body"))),
            Size {
                width: 400.0,
                height: 200.0,
            },
        );
        let status = |id: &str| {
            command_entries_in(WindowId::MAIN)
                .into_iter()
                .find(|entry| entry.identity == CommandIdentity::Action(id.into()))
                .and_then(|entry| entry.shortcut_status)
                .map(|status| status.disposition)
        };
        assert_eq!(
            status("tier.alt"),
            Some(ShortcutDisposition::NotAccelerator)
        );
        assert_eq!(
            status("tier.accelerator"),
            Some(ShortcutDisposition::Selected)
        );
        ui.chord(alt_j.modifiers, alt_j.key.clone());
        assert_eq!(
            calls.get(),
            0,
            "help said no key press runs it, and none does"
        );
        ui.chord(accel_j.modifiers, accel_j.key.clone());
        assert_eq!(calls.get(), 10);
    });
}
