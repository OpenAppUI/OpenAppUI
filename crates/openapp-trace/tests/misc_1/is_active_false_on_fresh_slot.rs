//! §15.2 (L5490-5494) — `is_active()` polarity, EMPTY-slot arm.
//!
//! `is_active()` returns true iff the global subscriber slot is non-null.
//! On an EMPTY slot it MUST return `false`. The unit test in
//! `src/subscriber.rs` cannot witness this: unit tests share one process,
//! and there is no public API to clear the slot back to null once a prior
//! test (or this crate's `testing`-feature `InstalledTestSubscriber`
//! Drop, which re-installs an `InertSubscriber` rather than nulling —
//! see `test_subscriber.rs`) has installed. A separate integration-test
//! binary runs in its OWN process where
//! `static SUBSCRIBER: AtomicPtr::new(null)` is guaranteed fresh, so the
//! empty-slot arm is observable.
//!
//! This file holds exactly ONE test so no sibling install can pollute the
//! slot before the empty-slot assertion runs.
//!
//! Perturbation coverage:
//! - `is_active()` always returns `true` (ignores the slot) → the FIRST
//!   assertion fails (empty slot reports active).
//! - `is_active()` reversed polarity (returns `is_null()`) → one of the
//!   two assertions fails (`!is_active()` on the empty slot would be
//!   `is_null()==true`, so `assert!(!is_active())` trips; and after
//!   install `is_active()` would be `is_null()==false` so the
//!   non-null-is-true assertion trips).

use openapp_trace::{set_subscriber, Subscriber, Trace};

struct Null;
impl Subscriber for Null {
    fn on_trace(&mut self, _: Trace<'_>) {}
}

#[test]
fn is_active_false_before_any_install_then_true_after() {
    // EMPTY-slot arm — guaranteed fresh process slot.
    assert!(
        !openapp_trace::is_active(),
        "empty slot must report is_active()==false (§15.2 polarity)"
    );

    // OCCUPIED-slot arm — installing a non-null subscriber flips it true.
    let prior = set_subscriber(Box::new(Null));
    assert!(
        prior.is_none(),
        "first install on a fresh slot must return None (no prior subscriber)"
    );
    assert!(
        openapp_trace::is_active(),
        "non-null slot must report is_active()==true (§15.2 polarity)"
    );
}
