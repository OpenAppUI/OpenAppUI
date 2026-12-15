//! GREENFIELD acceptance witness — Phase 5.0-platform-services card p5ps-04 (Notif).
//!
//! ## is_red classification: `is_red = false` — greenfield / "compile-then-behave".
//!
//! The `MockNotificationService` type (the inner
//! `Signal<Option<NotificationActionEvent>>` plus the `trigger_action` driver) did
//! not exist before p5ps-04: p5ps-03 (Wave 1) landed the `NotificationService`
//! trait (its `action_signal()` accessor), the rich structs, and
//! `NoopNotificationService`, but the test-support-gated mock + its `lib.rs`
//! re-export land with THIS card. This file therefore did not COMPILE
//! before the card landed — the does-not-compile-then-GREEN-seam status IS the
//! greenfield-RED mechanism (per `docs/build/WORKFLOW_PLANNING_GUIDE.md` Coverage
//! allowance). p5ps-04 greens it by landing the real wiring, NOT by editing the
//! test. It is a direct clone of the shipped greenfield template
//! `tests/seam_p5i18n_locale_source_mock_to_signal.rs`.
//!
//! ## What it asserts (band-aid-immune AP#15 observable).
//!
//! The genuine downstream observable is the value read INSIDE a production
//! `openapp_signals::effect` subscribed to
//! `MockNotificationService::action_signal()` — never a return value, a getter, or
//! a trace proxy. After `trigger_action(NotificationActionEvent { action_id:
//! "reply", .. })` + `SignalRuntime::flush()`, the spy
//! `Rc<Cell<Option<Option<NotificationActionEvent>>>>` set inside the effect holds
//! `Some(Some(ev))` whose `id` + `action_id` match the triggered event. This pins
//! the full D2 action-stream contract: the trait's `action_signal()` IS the signal
//! `trigger_action` writes, and the payload round-trips through the real
//! `Signal::set` → `flush` → effect-refire path.
//!
//! (`NotificationActionEvent` derives `Clone + Debug` but NOT `PartialEq`
//! (`src/notification.rs`), so the assertion compares the load-bearing identity
//! fields — `id` (a `PartialEq` `NotificationId`) and `action_id` (a `String`) —
//! rather than `assert_eq!`-ing the whole struct. This is strictly STRONGER than a
//! `Some(Some(_))`-only check: it pins the verbatim payload identity per the card's
//! "assert the matching action_id, not just Some-ness" mandate.)
//!
//! ## The mutation that flips this seam RED (AP#18 revert-replay).
//!
//!   1. **Delete `Signal::set` in `trigger_action`** (a no-op / plain-field write):
//!      the subscribed effect never re-fires → the spy cell stays on the seeded
//!      `Some(None)` baseline → the post-trigger `Some(Some(ev))` assertion FAILS.
//!   2. **Decouple the signals** — `action_signal()` returns a DIFFERENT / fresh
//!      signal than the one `trigger_action` writes: the effect subscribes to a
//!      signal that never receives the write → cell stays `Some(None)` → FAILS.
//!   3. **Mutate the payload** in `trigger_action` (e.g. blank the `action_id`):
//!      the matching-`action_id` assertion FAILS (the event is written verbatim).
//!
//! ## DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertion.
//!
//! Registry: `docs/build/phase5.0-platform-services/INDEX.md` §6.B (card p5ps-04).
//! Design authority: `DECISIONS.md` D2 (the `Signal<Option<NotificationActionEvent>>`
//! reactive shape + the canonical event type). Sibling shape:
//! `tests/seam_p5i18n_locale_source_mock_to_signal.rs`,
//! `tests/seam_p5ps_tray_mock_click_signal_to_effect.rs`, and the P4.1b
//! `MockPowerService` → effect → `Signal<PowerState>` witness.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use openapp_platform_services::{
    MockNotificationService, NotificationActionEvent, NotificationId, NotificationService,
};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

/// The exact `NotificationActionEvent` flows through the PRODUCTION signal path: a
/// spy effect on `MockNotificationService::action_signal()` observes the seeded
/// `Some(None)` baseline, then `Some(Some(ev))` with the matching `id` +
/// `action_id` after `trigger_action(..)` + `SignalRuntime::flush()`.
///
/// The value is read INSIDE the effect after a real `Signal::set` → `flush`
/// round-trip, never from a getter on the mock — mirrors the P4.1b
/// `MockPowerService` → effect → `Signal<PowerState>` shape.
#[test]
fn mock_trigger_action_propagates_exact_event_to_subscribed_effect() {
    // The signals runtime is main-thread-pinned (`assert_main_thread`); a
    // `SignalScope` owns the signals/effects created inside `run`, matching the
    // locale-template harness. The default-scope thread is the test thread here
    // (bare test, no cross-thread worker), so the scope binds correctly.
    let scope = SignalScope::new();
    scope.run(|| {
        // The production mock, action signal seeded to `None` per
        // `MockNotificationService::new()` (no action observed yet).
        let svc = MockNotificationService::new();

        // --- Spy effect: the action seen INSIDE a production effect. ---
        // `Option<Option<_>>`: the OUTER `Some` proves the effect ran; the INNER
        // `Option<NotificationActionEvent>` is the signal's latest-value slot
        // (`None` = no action yet / consumed). `NotificationActionEvent` is not
        // `Copy`, so the spy is a `RefCell`-free `Cell<Option<…>>` written by
        // `take`-and-`set` round-tripping the clone.
        let seen: Rc<Cell<Option<Option<NotificationActionEvent>>>> = Rc::new(Cell::new(None));
        let seen_eff = Rc::clone(&seen);
        let sig = svc.action_signal();
        let _eff = guarded_effect(move || {
            // Reading the signal subscribes this effect to it. The full
            // `Option<NotificationActionEvent>` is cloned into the spy cell.
            let value: Option<NotificationActionEvent> = sig.get();
            seen_eff.set(Some(value));
        });

        // The registration run already fired once — assert the seeded `Some(None)`
        // baseline (effect ran, slot empty) so the post-trigger delta is real (and
        // not pre-existing).
        SignalRuntime::flush();
        match seen.take() {
            Some(None) => { /* baseline: effect fired, no action observed yet */ }
            other => panic!(
                "the spy effect should observe the seeded `None` action baseline \
                 before the trigger (MockNotificationService::new seeds the action \
                 signal to None); got {other:?}"
            ),
        }

        // === The production trigger under test ===
        let mut user_info = HashMap::new();
        user_info.insert("thread".to_string(), "42".to_string());
        let ev = NotificationActionEvent::new(NotificationId::new("mock-7"), "reply", user_info);
        svc.trigger_action(ev.clone());
        SignalRuntime::flush();

        // The seam assertion — the EXACT event is the value OBSERVED INSIDE the
        // effect after the real `Signal::set` → `flush` round-trip. The matching
        // `id` + `action_id` are pinned (NotificationActionEvent has no PartialEq,
        // so we compare the load-bearing identity fields — strictly stronger than a
        // `Some(Some(_))`-only check): a band-aid that drops `Signal::set`,
        // decouples `action_signal()` from `trigger_action`, or mutates the payload
        // fails here (see the file rustdoc's RED-mutation section).
        match seen.take() {
            Some(Some(observed)) => {
                assert_eq!(
                    observed.action_id, "reply",
                    "after trigger_action(ev{{action_id:\"reply\"}}) + flush, the \
                     subscribed effect must observe the EXACT action_id through the \
                     production signal path (Signal::set queues, flush re-runs the \
                     effect, action_signal() is the same signal trigger_action \
                     writes). A blanked/mutated payload fails here."
                );
                assert_eq!(
                    observed.id,
                    NotificationId::new("mock-7"),
                    "the observed event must carry the EXACT NotificationId \
                     trigger_action wrote, verbatim (the event is written with no \
                     mutation)."
                );
                assert_eq!(
                    observed.user_info.get("thread").map(String::as_str),
                    Some("42"),
                    "the observed event must carry the EXACT user_info map \
                     trigger_action wrote, verbatim."
                );
            }
            other => panic!(
                "after trigger_action + flush, the subscribed effect must observe \
                 Some(Some(ev)) through the production signal path. A no-op / \
                 plain-field trigger_action leaves this on the seeded Some(None); a \
                 decoupled action_signal() never receives the write. got {other:?}"
            ),
        }
    });
}
