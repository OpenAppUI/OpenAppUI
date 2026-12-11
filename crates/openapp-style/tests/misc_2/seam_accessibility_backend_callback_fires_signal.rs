//! AP#9 — when a backend fires its installed change callback, the
//! [`openapp_style::AccessibilityPreferences::signal`] picks
//! up the new value (via `set_if_changed` semantics).
//!
//! Producer: A mock [`openapp_style::AccessibilityBackend`] that
//! holds the installed callback in a `RefCell` and fires it on
//! demand.
//! Consumer: the process-global
//! `AccessibilityPreferences::signal()` handle.
//! Boundary: post-fire (+ `SignalRuntime::flush`), `signal.peek()`
//! returns the new value.
//!
//! # Mutation resistance
//!
//! Reverting the `set_if_changed` callback body (so the callback is
//! never installed or is a structural no-op) makes this test fail —
//! the signal stays at the pre-fire value.

use openapp_signals::SignalRuntime;
use openapp_style::{
    __test_support_install_backend, AccessibilityBackend, AccessibilityPreferences,
};
use std::cell::RefCell;
use std::rc::Rc;

type ChangeCallback = Box<dyn Fn(AccessibilityPreferences)>;

struct MockBackend {
    initial: AccessibilityPreferences,
    callback: RefCell<Option<ChangeCallback>>,
}

impl MockBackend {
    fn new(initial: AccessibilityPreferences) -> Rc<Self> {
        Rc::new(Self {
            initial,
            callback: RefCell::new(None),
        })
    }

    fn fire(&self, value: AccessibilityPreferences) {
        let guard = self.callback.borrow();
        if let Some(cb) = guard.as_ref() {
            cb(value);
        }
    }
}

struct MockBackendBox(Rc<MockBackend>);

impl AccessibilityBackend for MockBackendBox {
    fn current(&self) -> AccessibilityPreferences {
        self.0.initial
    }

    fn install_change_callback(&self, callback: Box<dyn Fn(AccessibilityPreferences)>) {
        *self.0.callback.borrow_mut() = Some(callback);
    }
}

#[test]
fn seam_backend_callback_writes_signal_on_each_of_four_toggles() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };

    let initial = AccessibilityPreferences::default();
    let mock = MockBackend::new(initial);
    __test_support_install_backend(Box::new(MockBackendBox(mock.clone())));

    let signal = AccessibilityPreferences::signal();
    assert_eq!(signal.peek(), initial);

    // Toggle each of the four fields in turn; assert the signal
    // observes each toggle. PLAN §8.4 #9 / #10 boundary contract:
    // every backend-side change reaches the signal.
    let mut toggle_increase_contrast = AccessibilityPreferences::default();
    toggle_increase_contrast.increase_contrast = true;
    mock.fire(toggle_increase_contrast);
    SignalRuntime::flush();
    assert_eq!(
        signal.peek(),
        toggle_increase_contrast,
        "callback fire for increase_contrast did not reach signal"
    );

    let mut toggle_reduce_motion = AccessibilityPreferences::default();
    toggle_reduce_motion.reduce_motion = true;
    mock.fire(toggle_reduce_motion);
    SignalRuntime::flush();
    assert_eq!(
        signal.peek(),
        toggle_reduce_motion,
        "callback fire for reduce_motion did not reach signal"
    );

    let mut toggle_reduce_transparency = AccessibilityPreferences::default();
    toggle_reduce_transparency.reduce_transparency = true;
    mock.fire(toggle_reduce_transparency);
    SignalRuntime::flush();
    assert_eq!(
        signal.peek(),
        toggle_reduce_transparency,
        "callback fire for reduce_transparency did not reach signal"
    );

    let mut toggle_text_scale = AccessibilityPreferences::default();
    toggle_text_scale.text_scale = 2.0;
    mock.fire(toggle_text_scale);
    SignalRuntime::flush();
    assert_eq!(
        signal.peek(),
        toggle_text_scale,
        "callback fire for text_scale did not reach signal"
    );
}

// Note: the duplicate-fire set_if_changed contract lives in a
// separate test file (`seam_accessibility_signal_set_if_changed_drops_duplicate.rs`)
// because each integration-test file gets its own process — the
// `Signal::peek()` thread-affinity assertion otherwise trips when
// two `#[test]`s in the same file run on different cargo-test
// worker threads.
