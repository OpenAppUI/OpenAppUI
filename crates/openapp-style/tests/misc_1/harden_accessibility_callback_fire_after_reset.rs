//! AIRTIGHT — the change-callback's `SIGNAL_CELL` re-read guard
//! (accessibility.rs `install_change_callback_for`'s inner
//! `if let Some(signal) = cell.borrow().as_ref().copied() { ... }`).
//!
//! ROOT GAP (by-hand mutation survivor): replacing that `if let Some`
//! with `.unwrap()` was NOT killed by any test. The guard exists for
//! exactly the scenario the source comments call out — "the callback may
//! fire mid-Drop or post-reset (test scenarios) and finding the cell
//! empty must not panic." No test drove that path, so an `.unwrap()`
//! that panics on an empty cell slipped through.
//!
//! This witness pins the BEHAVIOR: a backend that retains its installed
//! change callback (via an `Rc` the test holds) can have that callback
//! FIRE after `__test_support_reset()` has cleared the process-global
//! `SIGNAL_CELL`. The fire must be a clean no-op — NOT a panic. Under
//! the `.unwrap()` mutant the post-reset fire panics on the now-`None`
//! cell, and the `catch_unwind` records the panic → RED.
//!
//! # Observable (AP#15)
//!
//! The `catch_unwind` Result of the post-reset fire — a REAL observable
//! (the no-panic totality of the callback under an emptied cell), not a
//! return/bool proxy. A POSITIVE control fires the callback BEFORE the
//! reset and asserts the signal observed it, so the test cannot be
//! band-aid-greened by making the callback a permanent no-op.
//!
//! ONE signal-touching `#[test]` (Signal is `!Send`, main-thread-only;
//! one-test-per-file convention).

use openapp_signals::SignalRuntime;
use openapp_style::{
    __test_support_install_backend, AccessibilityBackend, AccessibilityPreferences,
};
use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

type ChangeCallback = Box<dyn Fn(AccessibilityPreferences)>;

/// A mock backend that stashes the installed change callback in a
/// `RefCell` the TEST keeps a handle to (via `Rc`). Crucially the
/// callback OUTLIVES `__test_support_reset()` — reset clears the crate's
/// thread-local `SIGNAL_CELL` / `INSTALLED_BACKEND`, but this `Rc`'s
/// stored closure is still callable from the test body. That models a
/// real platform observer whose KVO callback fires once more after the
/// signal cache was torn down (mid-Drop / shutdown).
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
        if let Some(cb) = self.callback.borrow().as_ref() {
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
fn change_callback_fire_after_reset_is_a_clean_no_op_not_a_panic() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };

    let mock = MockBackend::new(AccessibilityPreferences::default());
    __test_support_install_backend(Box::new(MockBackendBox(mock.clone())));

    // Construct the signal — installs the change callback into `mock`.
    let signal = AccessibilityPreferences::signal();

    // (1) POSITIVE CONTROL — a normal pre-reset fire reaches the signal.
    //     This proves the callback is genuinely wired (so a "permanent
    //     no-op callback" cannot band-aid-green this test).
    let mut changed = AccessibilityPreferences::default();
    changed.reduce_motion = true;
    mock.fire(changed);
    SignalRuntime::flush();
    assert_eq!(
        signal.peek(),
        changed,
        "pre-reset fire must reach the signal (the callback is really wired)"
    );

    // (2) Tear down the process-global signal cache. The crate's
    //     `SIGNAL_CELL` is now `None`, but `mock` still holds the
    //     callback closure captured at install time.
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };

    // (3) Fire the retained callback AFTER the reset. With the
    //     `if let Some` guard the callback re-reads `SIGNAL_CELL`, finds
    //     `None`, and no-ops — no panic. Under the `.unwrap()` mutant the
    //     emptied cell makes the callback panic → caught here → RED.
    let mut post = AccessibilityPreferences::default();
    post.reduce_transparency = true;
    let fired = catch_unwind(AssertUnwindSafe(|| {
        mock.fire(post);
    }));
    assert!(
        fired.is_ok(),
        "a change callback firing AFTER __test_support_reset cleared the \
         SIGNAL_CELL must be a clean no-op, NOT a panic — the callback's \
         `if let Some(signal)` re-read guard handles the emptied cell \
         (if this fires, the guard was replaced by an unwrap())"
    );

    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
}
