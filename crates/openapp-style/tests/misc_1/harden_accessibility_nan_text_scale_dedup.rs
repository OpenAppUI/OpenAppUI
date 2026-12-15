//! CARD B fix[4] — a NaN `text_scale` must NOT enter the process-global
//! accessibility signal, and a bit-identical NaN duplicate fire must NOT
//! defeat the `set_if_changed` dedup.
//!
//! ROOT DEFECT (worklist fix_items[4], accessibility.rs:392/428, root at
//! the derived `PartialEq` over the bare `pub text_scale: f32` at :130):
//! `AccessibilityPreferences` derives `PartialEq`, so `NaN != NaN`. With
//! a NaN `text_scale` in the stored signal value, the
//! `if signal.peek() != new_value { signal.set(...) }` dedup at install /
//! in the change callback ALWAYS fires for a duplicate NaN — a spurious
//! signal write that re-runs every subscriber.
//!
//! FIX: sanitize `text_scale` (clamp to `1.0` when `!is_finite() || <=
//! 0.0`) at the SEED boundary (`seed_value`) AND on the value arriving
//! through the change callback / install push path, so a NaN never enters
//! the stored value and a NaN duplicate dedups against the sanitized
//! stored `1.0`.
//!
//! # Observable (AP#15 / AP#18)
//!
//! Subscriber-run COUNT (effect re-runs), NOT a peek proxy. At HEAD a
//! duplicate NaN fire re-runs the effect (RED — the count increments
//! spuriously). Post-fix the duplicate dedups (count unchanged) AND the
//! stored `text_scale` is finite. A finite-`1.25` duplicate is the
//! NEGATIVE CONTROL — it already deduped at HEAD and must keep deduping.
//!
//! ONE signal-touching `#[test]` in this file (`Signal` is `!Send`,
//! main-thread-only; one-test-per-file convention).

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
fn nan_text_scale_does_not_enter_signal_and_duplicate_dedups() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };

    // Backend seeds with a NaN text_scale.
    let mut nan_prefs = AccessibilityPreferences::default();
    nan_prefs.text_scale = f32::NAN;
    let mock = MockBackend::new(nan_prefs);
    __test_support_install_backend(Box::new(MockBackendBox(mock.clone())));

    let signal = AccessibilityPreferences::signal();

    // (1) The seeded value must NOT carry a NaN — the seed boundary
    // sanitizes it to a finite, positive fallback. RED at HEAD (the raw
    // backend NaN flows straight into the signal value).
    let seeded = signal.peek();
    assert!(
        seeded.text_scale.is_finite() && seeded.text_scale > 0.0,
        "a NaN text_scale must be sanitized at the seed boundary before \
         entering the process-global signal; got {}",
        seeded.text_scale,
    );

    // Subscriber-run-count instrument.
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

    // (2) Fire a bit-identical NaN duplicate. Because the stored value is
    // sanitized to 1.0 AND the incoming NaN is sanitized the same way, the
    // dedup sees `1.0 == 1.0` → no set → no re-run. RED at HEAD: the
    // unsanitized NaN-vs-NaN comparison is always `!=` → set fires →
    // the effect re-runs.
    mock.fire(nan_prefs);
    SignalRuntime::flush();
    assert_eq!(
        runs.get(),
        base,
        "a duplicate NaN-text_scale fire must NOT re-run subscribers — the \
         seed-boundary sanitize keeps NaN out of the stored value so the \
         set_if_changed dedup holds (fix[4])"
    );

    // (3) NEGATIVE CONTROL — a duplicate FINITE value still dedups (this
    // worked at HEAD and must keep working). First a real change to 1.25,
    // then a duplicate 1.25.
    let mut finite_125 = AccessibilityPreferences::default();
    finite_125.text_scale = 1.25;

    mock.fire(finite_125);
    SignalRuntime::flush();
    let after_real_change = runs.get();
    assert_eq!(
        after_real_change,
        base + 1,
        "a real change to text_scale=1.25 must re-run the subscriber once"
    );
    assert_eq!(
        signal.peek().text_scale,
        1.25,
        "the finite value must be stored"
    );

    mock.fire(finite_125);
    SignalRuntime::flush();
    assert_eq!(
        runs.get(),
        after_real_change,
        "a duplicate FINITE text_scale=1.25 fire must NOT re-run subscribers \
         (the set_if_changed dedup — negative control)"
    );
}
