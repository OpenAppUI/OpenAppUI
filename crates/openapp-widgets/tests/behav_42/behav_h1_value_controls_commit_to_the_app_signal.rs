//! Heat 1 lane D — hunt U6-12 (RED-first, compile-gated until the door lands).
//!
//! Table-driven over the value controls: each is mounted with an APP signal
//! passed in its constructor (`switch(sig)`, `checkbox(label, sig)` two- and
//! tri-state, `toggle_button(label, sig)`) or, for Chip, its one two-way
//! binder (`chip(label).value(sig)`); one user commit (a primary click at the
//! control's centre) must change the app's signal — the widget holds no cell
//! of its own. A `.value(sig)` chip flips `sig` with NO `clicked()`
//! subscriber, by pointer and by Space.
//!
//! RED at base: the constructors take no binding (`switch()`,
//! `checkbox(label)`, `toggle_button(label)`) and Chip's `value` is a
//! read-only `MaybeSignal` input — this module does not compile until the
//! U6-12 commit registers it.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::{Point, Size};
use openapp_platform::{Key, WindowId};
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{checkbox, chip, switch, toggle_button, TriState};
use openapp_widgets_testkit::{on_main, runtime_input};

const SIZE: Size = Size {
    width: 220.0,
    height: 40.0,
};

/// One primary press through the testkit's runtime-input door, then a flush.
fn commit(rt: &mut Runtime, p: Point) {
    let _ = runtime_input::press(rt, p);
    SignalRuntime::flush();
}

fn mount(widget: Box<dyn Widget>) -> (Runtime, Point) {
    let mut rt = Runtime::new(WindowId::MAIN);
    let (id, _) = rt.insert_dyn_scoped(widget);
    rt.set_root(id);
    rt.layout(SIZE);
    // The root is laid out to the whole surface (as misc_18's toggle mount):
    // its centre is inside the control.
    (rt, Point::new(SIZE.width / 2.0, SIZE.height / 2.0))
}

#[test]
fn every_value_control_commits_a_click_to_the_app_signal_it_was_built_with() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // (name, the mounted control, did the app's signal change?)
            type Probe = Box<dyn Fn() -> bool>;
            let mut table: Vec<(&str, Box<dyn Widget>, Probe)> = Vec::new();

            let on = Signal::new(false);
            table.push((
                "switch",
                Box::new(switch(on.clone())),
                Box::new(move || on.peek()),
            ));

            let ticked = Signal::new(false);
            table.push((
                "checkbox two-state",
                Box::new(checkbox("Agree", ticked.clone())),
                Box::new(move || ticked.peek()),
            ));

            let tri = Signal::new(TriState::Off);
            table.push((
                "checkbox tri-state",
                Box::new(checkbox("All", tri.clone())),
                Box::new(move || tri.peek() != TriState::Off),
            ));

            let latched = Signal::new(false);
            table.push((
                "toggle_button",
                Box::new(toggle_button("Bold", latched.clone())),
                Box::new(move || latched.peek()),
            ));

            let picked = Signal::new(false);
            table.push((
                "chip",
                Box::new(chip("Tag").value(picked.clone())),
                Box::new(move || picked.peek()),
            ));

            for (name, widget, changed) in table {
                assert!(!changed(), "{name}: the app's signal starts at its seed");
                let (mut rt, centre) = mount(widget);
                commit(&mut rt, centre);
                assert!(
                    changed(),
                    "{name}: one user commit must land in the APP's signal it was constructed with"
                );
            }
        });
    });
}

#[test]
fn a_value_chip_flips_its_binding_by_pointer_and_space_with_no_clicked_subscriber() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let picked = Signal::new(false);
            let (mut rt, centre) = mount(Box::new(chip("Tag").value(picked.clone())));
            commit(&mut rt, centre);
            assert!(
                picked.peek(),
                "a pointer activation flips the bound value (no clicked() subscriber)"
            );
            for key in [Key::Space, Key::Enter] {
                let before = picked.peek();
                let _ = runtime_input::key(&mut rt, key.clone());
                SignalRuntime::flush();
                assert_eq!(
                    picked.peek(),
                    !before,
                    "{key:?} on the focused chip flips the bound value"
                );
            }
        });
    });
}
