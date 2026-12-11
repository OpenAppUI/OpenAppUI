//! D-09 — the rail foot read `Leak 1` in a fresh session.
//!
//! The rail foot counts leak-sentinel sites that crossed the warning threshold
//! and still hold live registrations. Effect rows were counted CUMULATIVELY —
//! never decremented when the effect was disposed — so any `root_effect` site
//! whose handle is owned and dropped with its widget (the Environment pane's
//! per-row effects, every `Event<T>`'s dispatcher) climbed past the threshold
//! by churn alone and read as a leak. Reopening the DevTools window, or any
//! app holding a hundred `Event`s, was enough.
use crate::common::lifecycle::{Inspector, SIZE};

/// The rail foot's leak condition (the count it paints as `Leak N`).
fn leaking_sites() -> Vec<openapp_signals::leak_sentinel::LeakSiteRow> {
    openapp_signals::leak_sentinel::site_table()
        .into_iter()
        .filter(|row| row.warned && row.live_count > 0)
        .collect()
}

#[test]
fn reopening_the_devtools_window_does_not_read_as_a_leak() {
    crate::common::on_main(|| {
        let mut inspector = Inspector::new();
        for _ in 0..10 {
            inspector.close();
            inspector.open();
            inspector.paint(SIZE);
        }
        openapp_signals::SignalRuntime::flush();
        let leaking = leaking_sites();
        assert!(
            leaking.is_empty(),
            "a session that only reopened DevTools has leaked nothing, yet the \
             rail foot would read `Leak {}` — disposed effects were never \
             subtracted from their site: {leaking:#?}",
            leaking.len()
        );
    });
}

#[test]
fn an_app_holding_many_events_does_not_read_as_a_leak() {
    crate::common::on_main(|| {
        let _inspector = Inspector::new();
        // A hundred-odd live widgets with an `Event` each (a list of buttons):
        // every event's dispatcher is owned by the event and disposed with it.
        // Built inside a scope, as a window body is.
        let scope = openapp_signals::SignalScope::new();
        let events: Vec<openapp_signals::Event<()>> =
            scope.run(|| (0..150).map(|_| openapp_signals::Event::new()).collect());
        let leaking = leaking_sites();
        assert!(
            leaking.is_empty(),
            "{} live events, each owning its dispatcher, are not a leak — yet the \
             rail foot would read `Leak {}`: {leaking:#?}",
            events.len(),
            leaking.len()
        );
        drop(events);
        drop(scope);
    });
}
