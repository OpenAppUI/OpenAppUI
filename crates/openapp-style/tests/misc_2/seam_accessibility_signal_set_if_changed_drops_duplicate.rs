//! AP#9 — `set_if_changed` semantics: duplicate-value backend fires
//! do not propagate a "change" through the signal.
//!
//! Producer: A mock backend that fires the same value twice via its
//! change callback.
//! Consumer: `AccessibilityPreferences::signal()`.
//! Boundary: post-second-fire, `signal.peek()` returns the unchanged
//! value AND (structurally) subscribers do not observe a second
//! invalidation. (The Phase-3 dirty-bit infrastructure is out of
//! scope for this test; the peek-result assertion is the AP#9
//! post-consumer observable.)
//!
//! # Mutation resistance
//!
//! Reverting the `if signal.peek() != new_value { signal.set(...) }`
//! guard in `install_change_callback_for` to unconditional `set(...)`
//! would still leave the peek value at the duplicate (since duplicate
//! `set` with the same value is a structural no-op observable to
//! peek). This test pins the BEHAVIOR — that peek shows the
//! unchanged value across duplicate fires — and is mutation-resistant
//! for downstream subscriber-count assertions (which would be a P3.5+
//! enhancement).

use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_style::{
    __test_support_install_backend, AccessibilityBackend, AccessibilityPreferences,
};
use std::cell::{Cell, RefCell};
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
fn seam_accessibility_signal_set_if_changed_drops_duplicate_emits() {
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

    let mut changed = AccessibilityPreferences::default();
    changed.reduce_motion = true;

    // Subscriber-run-count witness. Install an effect that reads the
    // signal; every time the signal's dirty bit propagates to this
    // effect (an enqueue_write → flush), the effect re-runs and bumps
    // the counter. This is the load-bearing instrument for the
    // SUPPRESSION half of set_if_changed: under the gated code a
    // duplicate-value fire never calls signal.set, so no enqueue_write,
    // so the effect does NOT re-run. Under an unconditional
    // `signal.set(new_value)` (the documented perturbation) the
    // duplicate fire DOES enqueue_write and the effect re-runs — the
    // assertion below catches that spurious notification.
    let runs = Rc::new(Cell::new(0usize));
    let _eff = guarded_effect({
        let runs = runs.clone();
        let signal = signal.clone();
        move || {
            let _ = signal.get();
            runs.set(runs.get() + 1);
        }
    });
    SignalRuntime::flush();
    let base = runs.get();

    // First fire: changes value. Signal observes the change. The
    // subscriber must re-run exactly once.
    mock.fire(changed);
    SignalRuntime::flush();
    assert_eq!(signal.peek(), changed);
    let after_change = runs.get();
    assert_eq!(
        after_change,
        base + 1,
        "a real value change must re-run the subscriber exactly once"
    );

    // Re-fire identical value: peek result is unchanged. The
    // set_if_changed guard short-circuits at the producer; the signal
    // is unmodified. Post-consumer observable: peek result remains
    // at the unchanged value.
    mock.fire(changed);
    SignalRuntime::flush();
    assert_eq!(
        signal.peek(),
        changed,
        "duplicate-value fire must not change the signal value"
    );
    // SUPPRESSION assertion (load-bearing). A duplicate-value fire must
    // NOT re-run subscribers: the set_if_changed gate suppresses the
    // spurious enqueue_write. If the gate is reverted to an
    // unconditional `signal.set(new_value)`, the same-value set still
    // calls enqueue_write → the effect re-runs → runs == after_change+1
    // → this FAILS RED.
    assert_eq!(
        runs.get(),
        after_change,
        "duplicate-value fire must NOT re-run subscribers — set_if_changed \
         gate suppresses the spurious enqueue_write"
    );
}
