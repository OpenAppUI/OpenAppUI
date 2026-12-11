//! An action's invocation is an `Event`, not a stored callback: the public
//! surface of `ActionDef` and the registry functions carries no `Fn` (no
//! `on_invoke` field, no closure parameter), and the action hands out the
//! event it fires each time it runs. Read from the umbrella API baseline
//! (`api/openapp.txt`), which is what an app can name.

fn baseline() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../api/openapp.txt"
    ))
    .expect("read api/openapp.txt")
}

#[test]
fn the_action_surface_carries_no_callback() {
    let api = baseline();
    let callback_lines: Vec<&str> = api
        .lines()
        .filter(|line| {
            line.starts_with("openapp::ActionDef")
                || line.starts_with("openapp::register_action:")
                || line.starts_with("openapp::run_action:")
        })
        .filter(|line| line.contains("Fn(") || line.contains("Fn<") || line.contains("on_invoke"))
        .collect();
    assert!(
        callback_lines.is_empty(),
        "the action surface still carries a callback:\n{}",
        callback_lines.join("\n")
    );
}

#[test]
fn the_action_hands_out_its_invocation_event() {
    let api = baseline();
    for expected in [
        "openapp::ActionDef::invoked: fn(&self) -> openapp::Event<()>",
        "openapp::register_action: fn(def: openapp::ActionDef) -> openapp::Event<()>",
    ] {
        assert!(
            api.lines().any(|line| line.starts_with(expected)),
            "missing from api/openapp.txt: {expected}"
        );
    }
}

/// Running an action through the registry fires its invocation event exactly
/// once (delivered on the next flush, like every `Event`); a disabled or
/// unregistered action fires nothing.
#[test]
fn running_an_action_fires_its_event_exactly_once() {
    use std::cell::Cell;
    use std::rc::Rc;

    use openapp_platform_services::{
        register_action, run_action, unregister_action, ActionDef, ActionId,
    };
    use openapp_signals::{Signal, SignalRuntime};

    openapp_test_worker::on_main(|| {
        let id = ActionId::from("witness.invocation.event");
        let enabled = Signal::new(true);
        let def = ActionDef::new(id.clone(), "Witness").enabled_when(enabled.clone());
        let from_def = def.invoked();
        let from_registry = register_action(def);
        assert_eq!(
            from_def.id(),
            from_registry.id(),
            "register_action returns the action's own invocation event"
        );

        let fired = Rc::new(Cell::new(0_u32));
        let _listener = from_registry.subscribe({
            let fired = Rc::clone(&fired);
            move |()| fired.set(fired.get() + 1)
        });

        assert!(run_action(&id), "an enabled, registered action runs");
        assert_eq!(
            fired.get(),
            0,
            "the event is delivered on the next flush, never synchronously"
        );
        SignalRuntime::flush();
        assert_eq!(fired.get(), 1, "one run fires the event exactly once");
        SignalRuntime::flush();
        assert_eq!(fired.get(), 1, "a later flush delivers nothing more");

        enabled.set(false);
        assert!(!run_action(&id), "a disabled action does not run");
        SignalRuntime::flush();
        assert_eq!(fired.get(), 1, "a disabled action fires nothing");

        unregister_action(&id);
        assert!(!run_action(&id), "an unregistered action does not run");
        SignalRuntime::flush();
        assert_eq!(fired.get(), 1, "an unregistered action fires nothing");
    });
}
