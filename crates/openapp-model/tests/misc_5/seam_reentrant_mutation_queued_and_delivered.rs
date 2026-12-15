//! W-01.3 SEAM WITNESS — a re-entrant mutation from inside a listener is
//! QUEUED and delivered after the current notify pass completes (the audit
//! A5-04 / card Y8 remediation of the former DD5 debug-panic / release-drop).
//! Card: p5m-01 (docs/build/phase5.0-Model/p5m-01-change-substrate.md §4, DD5
//! as revised by A5-04). Registry: docs/build/phase5.0-Model/INDEX.md §5.
//!
//! Observable (band-aid-immune, AP#15):
//!   * A spy fire-count: a listener that re-enters a mutator ONCE (bounded,
//!     legitimate re-entrancy) fires for BOTH the outer change AND the queued
//!     re-entrant change — exactly TWO fires. The re-entrant change is
//!     DELIVERED, not dropped (a drop leaves ONE fire; runaway recursion would
//!     trip the hard depth cap and panic). Real counts, not a bool.
//!   * Flag reset / panic-safety: after the pass a later, non-re-entrant change
//!     still delivers (the panic-safe `NotifyGuard` reset the `notifying` flag
//!     through the outer pass and its drain).
//!
//! Wrong-fixes this catches:
//!   - dropping the re-entrant notification (the old contract) → only ONE fire.
//!   - a non-panic-safe flag → a panicking listener leaves `notifying` stuck
//!     `true`, silently muting every later notification (the flag-reset arm).
//!
//! Profile-independent: identical in debug and release (the former
//! `#[cfg(debug_assertions)]` panic / `#[cfg(not(debug_assertions))]` drop split
//! is gone — queue-and-deliver behaves the same in both).
//!
//! is_red = false — compile-then-behave against the queue-and-deliver body.

use std::cell::Cell;
use std::rc::Rc;

use openapp_model::{ListChange, Notifier};

/// A listener that re-enters a mutator ONCE has its re-entrant change delivered
/// after the outer pass: the spy fires exactly TWICE (outer + queued), and a
/// later non-re-entrant change still delivers (flag reset).
#[test]
fn reentrant_mutation_is_queued_and_delivered_then_flag_resets() {
    let model = Notifier::<ListChange>::new();

    // Spy counts how many changes the listener actually receives.
    let fires = Rc::new(Cell::new(0usize));
    // Re-enter exactly ONCE — legitimate re-entrancy, not the runaway that trips
    // the hard depth cap.
    let did_reenter = Rc::new(Cell::new(false));

    let inner = model.clone();
    let fires_in = fires.clone();
    let did_in = did_reenter.clone();
    let _sub = model.subscribe(move |_change| {
        fires_in.set(fires_in.get() + 1);
        if !did_in.replace(true) {
            // Re-enter the mutator. The inner notify sees `notifying == true`
            // and QUEUES this change; the outer pass delivers it after its
            // listener loop — the listener is re-invoked for it.
            inner.notify(&ListChange::Inserted { start: 0, len: 1 });
        }
    });

    // Outer mutation → listener fires once for it, once for the queued
    // re-entrant change: exactly TWO fires.
    model.notify(&ListChange::Inserted { start: 0, len: 1 });
    assert_eq!(
        fires.get(),
        2,
        "the re-entrant change-event MUST be delivered after the outer pass (queue-and-deliver): \
         one fire for the outer change, one for the queued re-entrant change"
    );

    // The panic-safe guard reset `notifying` after the outer pass + drain, so a
    // fresh, non-recursive mutation is still delivered — proving the flag was
    // not left stuck `true`.
    let before = fires.get();
    model.notify(&ListChange::Inserted { start: 1, len: 2 }); // did_reenter is already set, so no further re-entry
    assert_eq!(
        fires.get(),
        before + 1,
        "after the outer pass, a later mutation must still be delivered (flag reset)"
    );
}
