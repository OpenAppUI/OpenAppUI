//! A value an app-lifetime effect holds is dropped by the thread's own
//! teardown, after the runtime is gone. A `Drop` that writes a signal, fires
//! an event or owns a `ReadObserver` must not end the process there: the app
//! has quit, so the write has nowhere to go and is skipped.

use crate::child_stderr::{child_stderr, in_child};
use openapp_signals::{root_effect, Event, ReadObserver, Signal};

struct SaysGoodbye {
    open: Signal<bool>,
    count: Signal<u32>,
    left: Event<()>,
    _seen: ReadObserver,
}

impl Drop for SaysGoodbye {
    fn drop(&mut self) {
        self.open.set(false);
        self.open.set_if_changed(true);
        self.count.update(|n| *n += 1);
        self.count.update_if_changed(|n| *n += 1);
        self.left.fire(());
    }
}

#[test]
fn a_drop_at_exit_may_write_signals() {
    if in_child() {
        // Not `on_main`: this thread has to end, so its teardown runs.
        let held = SaysGoodbye {
            open: Signal::new(true),
            count: Signal::new(0),
            left: Event::new(),
            _seen: ReadObserver::new(),
        };
        root_effect(move || {
            let _ = held.open.get();
        });
        return;
    }
    let stderr = child_stderr("drop_at_exit::a_drop_at_exit_may_write_signals");
    assert!(!stderr.contains("panicked"), "{stderr}");
}
