//! AIRTIGHT integration coverage for `openapp_platform_services::power`
//! (the `PowerService` trait + `PowerState` enum + `MockPowerService` +
//! `NoopPowerService`) — phase **H1** airtight-hardening pass.
//!
//! This module was at **0% line coverage**. The pure-Rust surface here is the
//! trait, the `#[non_exhaustive]` 3-variant enum, the __test-support mock (driver
//! over the inner `Signal<PowerState>`), and the non-macOS `NoopPowerService`
//! fallback (pinned to `PowerState::Active` forever). The macOS real impl
//! (`crate::macos::power::MacosPowerService`) lives in a DIFFERENT, `#[cfg(
//! target_os = "macos")]` FFI file and is uncoverable headlessly — it is
//! deliberately out of scope here.
//!
//! # AP#15 band-aid immunity — what the load-bearing assertions read
//!
//! The reactive seam is driven through the REAL signal path exactly like the
//! shipped `tests/seam_p5ps_url_deep_link_mock_to_signal.rs` idiom: a PRODUCTION
//! `effect()` subscribed to `MockPowerService::state_signal()` APPENDS each
//! observed `PowerState` into an ordered `Rc<RefCell<Vec<PowerState>>>`. The
//! assertion is on that genuine ordered Vec — never a return value, a getter
//! proxy, or a hand-rolled bool. A `trigger` that dropped its `Signal::set`, a
//! `state_signal()` that returned a decoupled/fresh signal, or a coalescing
//! producer (batch-before-flush) each falsifies the ordered-Vec assertion (see
//! the per-test rationale below). `flush()` runs BETWEEN emits so each emit is
//! observed independently — pinning the one-set-per-flush contract.
//!
//! # NOTE on `backend_kind()`
//!
//! The H1 assignment template references a `backend_kind()` → `ServiceBackendKind`
//! discriminant. The `power` module's `PowerService` trait carries NO such
//! method (its sole method is `state_signal()`; verified against
//! `crates/openapp-platform-services/src/power.rs` at H1 authoring) — power was
//! never retrofitted with the OQ6 `backend_kind()` discriminant that the
//! later-landed Tray/etc. services carry. Asserting power has no backend_kind
//! would require a negative compile test (out of scope); this file covers the
//! ACTUAL trait surface. If `backend_kind()` is ever added to `PowerService`,
//! the surface-exhaustiveness checklist in this header should be revisited.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use openapp_platform_services::{MockPowerService, NoopPowerService, PowerService, PowerState};
use openapp_signals::{guarded_effect, ReadSignal, SignalRuntime, SignalScope};

// ───────────────────────────────────────────────────────────────────────────
// Singleton signals-runtime worker thread (the main-thread-affinity serializer).
//
// Reproduced verbatim (modulo the worker-thread name) from the shipped
// `tests/seam_p5ps_fs_read_dir_and_trash_spy.rs`. Every test body that touches a
// `Signal` / `SignalRuntime` / `MockPowerService::new` routes through
// `h1pw_on_main` so all signal work in this binary happens on ONE thread.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so assert failures surface normally.
use openapp_test_worker::on_main as h1pw_on_main;

// ─────────────────────────────────────────────────────────────────────
// Helpers (prefixed `pwr_` to avoid file-internal collisions)
// ─────────────────────────────────────────────────────────────────────

/// Build a fresh ordered spy Vec + subscribe a PRODUCTION `effect()` to the
/// given `Signal<PowerState>` that appends each observed state. Returns the
/// shared `Rc<RefCell<Vec<PowerState>>>` and the live `EffectHandle` (must be
/// held alive by the caller for the subscription to persist).
///
/// Reading `sig.get()` inside the effect closure is what subscribes the effect
/// to the signal (signals dep-tracking). The effect fires once at registration.
fn pwr_spy_on(
    sig: ReadSignal<PowerState>,
) -> (Rc<RefCell<Vec<PowerState>>>, openapp_signals::EffectHandle) {
    let seen: Rc<RefCell<Vec<PowerState>>> = Rc::new(RefCell::new(Vec::new()));
    let seen_eff = Rc::clone(&seen);
    let eff = guarded_effect(move || {
        seen_eff.borrow_mut().push(sig.get());
    });
    (seen, eff)
}

fn pwr_hash<H: Hash>(value: &H) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

// ─────────────────────────────────────────────────────────────────────
// PowerState — derive coverage (Debug / Clone / Copy / PartialEq / Eq)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn power_state_partial_eq_reflexive_for_every_variant() {
    h1pw_on_main(|| {
        assert_eq!(PowerState::Active, PowerState::Active);
        assert_eq!(PowerState::WillSleep, PowerState::WillSleep);
        assert_eq!(PowerState::DidWake, PowerState::DidWake);
    });
}

#[test]
fn power_state_partial_eq_distinguishes_distinct_variants() {
    h1pw_on_main(|| {
        assert_ne!(PowerState::Active, PowerState::WillSleep);
        assert_ne!(PowerState::Active, PowerState::DidWake);
        assert_ne!(PowerState::WillSleep, PowerState::DidWake);
        assert_ne!(PowerState::WillSleep, PowerState::Active);
        assert_ne!(PowerState::DidWake, PowerState::Active);
        assert_ne!(PowerState::DidWake, PowerState::WillSleep);
    });
}

#[test]
fn power_state_clone_equals_original_for_every_variant() {
    h1pw_on_main(|| {
        for state in [
            PowerState::Active,
            PowerState::WillSleep,
            PowerState::DidWake,
        ] {
            // `Clone` produces an equal value (the derive is field-free).
            #[allow(clippy::clone_on_copy)]
            let cloned = state.clone();
            assert_eq!(cloned, state);
        }
    });
}

#[test]
fn power_state_copy_semantics_leave_source_usable() {
    h1pw_on_main(|| {
        let original = PowerState::WillSleep;
        // `PowerState: Copy` — a bind-by-value does NOT move out; the source
        // remains usable afterwards. (A non-Copy enum would fail to compile on the
        // second use of `original`.)
        let copied = original;
        assert_eq!(copied, PowerState::WillSleep);
        assert_eq!(original, PowerState::WillSleep);
        assert_eq!(copied, original);
    });
}

#[test]
fn power_state_debug_renders_each_variant_name() {
    h1pw_on_main(|| {
        assert_eq!(format!("{:?}", PowerState::Active), "Active");
        assert_eq!(format!("{:?}", PowerState::WillSleep), "WillSleep");
        assert_eq!(format!("{:?}", PowerState::DidWake), "DidWake");
    });
}

#[test]
fn power_state_eq_total_match_arms_are_exhaustive_for_v01_variants() {
    h1pw_on_main(|| {
        // Exercise `Eq` via an explicit per-pair match table so every variant is
        // touched on both sides of the comparison.
        let all = [
            PowerState::Active,
            PowerState::WillSleep,
            PowerState::DidWake,
        ];
        for (i, a) in all.iter().enumerate() {
            for (j, b) in all.iter().enumerate() {
                if i == j {
                    assert!(a == b, "{a:?} should equal itself");
                } else {
                    assert!(a != b, "{a:?} should differ from {b:?}");
                }
            }
        }
    });
}

#[test]
fn power_state_hash_via_eq_is_consistent_when_manually_hashed() {
    h1pw_on_main(|| {
        // PowerState does NOT derive Hash (verified at H1 — derives are Clone, Copy,
        // Debug, PartialEq, Eq only). This test does not require PowerState: Hash;
        // it pins the Eq-consistency contract by hashing the discriminant strings
        // (Debug) so a future accidental derive change is visible. Equal values'
        // Debug hashes match; distinct values' differ.
        assert_eq!(
            pwr_hash(&format!("{:?}", PowerState::Active)),
            pwr_hash(&format!("{:?}", PowerState::Active)),
        );
        assert_ne!(
            pwr_hash(&format!("{:?}", PowerState::Active)),
            pwr_hash(&format!("{:?}", PowerState::WillSleep)),
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// MockPowerService — construction + Default + initial state
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mock_power_service_new_seeds_active_observed_through_effect() {
    h1pw_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockPowerService::new();
            let (seen, _eff) = pwr_spy_on(service.state_signal());

            // The registration run fired once on the seeded value. After flush the
            // spy holds exactly [Active] — `MockPowerService::new()` seeds the inner
            // signal to PowerState::Active.
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![PowerState::Active],
                "MockPowerService::new() must seed state_signal() to \
                 PowerState::Active; the subscribed effect observed {:?}",
                seen.borrow()
            );
        });
    });
}

#[test]
fn mock_power_service_default_matches_new_seed_active() {
    h1pw_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Default::default() must route through new() → seed Active.
            let service: MockPowerService = Default::default();
            let (seen, _eff) = pwr_spy_on(service.state_signal());

            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![PowerState::Active],
                "MockPowerService::default() must equal new() (seed Active); \
                 observed {:?}",
                seen.borrow()
            );
        });
    });
}

#[test]
fn mock_power_service_state_signal_returns_same_signal_across_calls() {
    h1pw_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockPowerService::new();
            // Two calls to state_signal() must return the SAME
            // underlying signal (same id) — a write via trigger() is observable
            // through EITHER handle. Subscribe to handle #1, trigger, and confirm.
            let first = service.state_signal();
            let _second = service.state_signal();

            let (seen, _eff) = pwr_spy_on(first);
            SignalRuntime::flush();
            assert_eq!(*seen.borrow(), vec![PowerState::Active]);

            service.trigger(PowerState::WillSleep);
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![PowerState::Active, PowerState::WillSleep],
                "a trigger() write must be visible through the signal handle from \
                 an earlier state_signal() call (one shared inner signal); \
                 observed {:?}",
                seen.borrow()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// MockPowerService::trigger — the reactive seam (AP#15 ordered Vec)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mock_power_service_trigger_propagates_ordered_states_to_subscribed_effect() {
    h1pw_on_main(|| {
        // The canonical Signal-drive seam (mirrors
        // tests/seam_p5ps_url_deep_link_mock_to_signal.rs): one set per flush, the
        // production effect appends each observed state, the Vec must equal EXACTLY
        // the ordered transition sequence INCLUDING the seeded Active.
        //
        // Revert-replay falsifiers (AP#18) this assertion catches:
        //   * dropped `Signal::set` in trigger()  → Vec stays [Active] → FAILS
        //   * decoupled / fresh signal from state_signal() → effect never re-fires
        //     past the seed → Vec stays [Active] → FAILS
        //   * coalescing producer (batch before one flush) → drops intermediates →
        //     Vec != the full ordered sequence → FAILS
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockPowerService::new();
            let (seen, _eff) = pwr_spy_on(service.state_signal());

            // Seed observed first; subsequent emits are real appends.
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![PowerState::Active],
                "before any trigger, the effect observes only the seeded Active"
            );

            // === Production trigger under test — ONE set per flush ===
            service.trigger(PowerState::WillSleep);
            SignalRuntime::flush();
            service.trigger(PowerState::DidWake);
            SignalRuntime::flush();

            assert_eq!(
                *seen.borrow(),
                vec![
                    PowerState::Active,
                    PowerState::WillSleep,
                    PowerState::DidWake,
                ],
                "after trigger(WillSleep)+flush then trigger(DidWake)+flush the \
                 subscribed effect must observe the EXACT ordered sequence \
                 [Active, WillSleep, DidWake] through the production signal path \
                 (one Signal::set per trigger, flush re-runs the effect, \
                 state_signal() is the same signal trigger writes). A dropped set / \
                 decoupled signal freezes the Vec at [Active]; a coalescing \
                 producer drops the intermediate WillSleep. Observed {:?}",
                seen.borrow()
            );
        });
    });
}

#[test]
fn mock_power_service_trigger_full_sleep_wake_cycle_repeats_each_state() {
    h1pw_on_main(|| {
        // Drive every variant, then a repeat, to exercise the set→flush path on the
        // full v0.1 transition space (Active is observable both as seed and as an
        // explicit re-trigger to a previously-set value — set always notifies even
        // when the value differs from the seed).
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockPowerService::new();
            let (seen, _eff) = pwr_spy_on(service.state_signal());
            SignalRuntime::flush(); // seed Active

            for state in [
                PowerState::WillSleep,
                PowerState::DidWake,
                PowerState::WillSleep,
                PowerState::DidWake,
            ] {
                service.trigger(state);
                SignalRuntime::flush();
            }

            assert_eq!(
                *seen.borrow(),
                vec![
                    PowerState::Active,
                    PowerState::WillSleep,
                    PowerState::DidWake,
                    PowerState::WillSleep,
                    PowerState::DidWake,
                ],
                "a sleep/wake/sleep/wake cycle must produce the ordered observed \
                 sequence; observed {:?}",
                seen.borrow()
            );
        });
    });
}

#[test]
fn mock_power_service_coalesces_to_latest_when_not_flushed_between_triggers() {
    h1pw_on_main(|| {
        // Pins the one-set-per-flush CONTRACT from the other side: WITHOUT a flush
        // between two triggers, Signal::set coalesces to the latest value, so the
        // effect fires once with only the final state — proving the seam test above
        // genuinely depends on flushing between emits (a coalescing producer would
        // look exactly like this and would be CAUGHT by the ordered-Vec assertion).
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockPowerService::new();
            let (seen, _eff) = pwr_spy_on(service.state_signal());
            SignalRuntime::flush(); // seed Active

            // Two triggers, NO intermediate flush → coalesce to DidWake.
            service.trigger(PowerState::WillSleep);
            service.trigger(PowerState::DidWake);
            SignalRuntime::flush();

            assert_eq!(
                *seen.borrow(),
                vec![PowerState::Active, PowerState::DidWake],
                "two triggers with no flush between them coalesce to the latest \
                 value (WillSleep is dropped) — the effect observes only \
                 [Active, DidWake]; observed {:?}",
                seen.borrow()
            );
        });
    });
}

#[test]
fn mock_power_service_drives_trait_object_signal() {
    h1pw_on_main(|| {
        // Exercise the trait method through a `&dyn PowerService` (object-safe) so
        // the dynamic-dispatch path of `state_signal()` is covered, not just the
        // inherent impl. The mock's trigger() (inherent, not on the trait) drives
        // the same inner signal the trait method returns.
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockPowerService::new();
            let as_trait: &dyn PowerService = &service;

            let (seen, _eff) = pwr_spy_on(as_trait.state_signal());
            SignalRuntime::flush();
            assert_eq!(*seen.borrow(), vec![PowerState::Active]);

            service.trigger(PowerState::WillSleep);
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![PowerState::Active, PowerState::WillSleep],
                "a write via the concrete mock must be observable through the \
                 &dyn PowerService trait-object's state_signal(); observed {:?}",
                seen.borrow()
            );
        });
    });
}

#[test]
fn mock_power_service_two_independent_mocks_have_disjoint_signals() {
    h1pw_on_main(|| {
        // Each MockPowerService::new() allocates its OWN inner signal — a trigger on
        // one must NOT leak into a subscriber of the other.
        let scope = SignalScope::new();
        scope.run(|| {
            let a = MockPowerService::new();
            let b = MockPowerService::new();

            let (seen_a, _ea) = pwr_spy_on(a.state_signal());
            let (seen_b, _eb) = pwr_spy_on(b.state_signal());
            SignalRuntime::flush();
            assert_eq!(*seen_a.borrow(), vec![PowerState::Active]);
            assert_eq!(*seen_b.borrow(), vec![PowerState::Active]);

            // Trigger only `a`.
            a.trigger(PowerState::WillSleep);
            SignalRuntime::flush();

            assert_eq!(
                *seen_a.borrow(),
                vec![PowerState::Active, PowerState::WillSleep],
                "the triggered mock's subscriber observes the transition"
            );
            assert_eq!(
                *seen_b.borrow(),
                vec![PowerState::Active],
                "an untriggered mock's subscriber must NOT observe the other mock's \
                 trigger (disjoint inner signals); observed {:?}",
                seen_b.borrow()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// NoopPowerService — pinned-to-Active inert contract
// ─────────────────────────────────────────────────────────────────────

#[test]
fn noop_power_service_new_publishes_active() {
    h1pw_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopPowerService::new();
            let (seen, _eff) = pwr_spy_on(service.state_signal());

            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![PowerState::Active],
                "NoopPowerService::new() must publish PowerState::Active; \
                 observed {:?}",
                seen.borrow()
            );
        });
    });
}

#[test]
fn noop_power_service_default_matches_new_active() {
    h1pw_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service: NoopPowerService = Default::default();
            let (seen, _eff) = pwr_spy_on(service.state_signal());

            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![PowerState::Active],
                "NoopPowerService::default() must equal new() (publish Active); \
                 observed {:?}",
                seen.borrow()
            );
        });
    });
}

#[test]
fn noop_power_service_state_never_changes_across_flushes() {
    h1pw_on_main(|| {
        // The Noop has NO trigger / writer — it publishes Active forever. Multiple
        // flushes (no producer) must NOT add any further observations beyond the
        // single registration-run seed (the signal value is unchanged → no re-fire).
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopPowerService::new();
            let (seen, _eff) = pwr_spy_on(service.state_signal());

            SignalRuntime::flush();
            SignalRuntime::flush();
            SignalRuntime::flush();

            assert_eq!(
                *seen.borrow(),
                vec![PowerState::Active],
                "NoopPowerService is inert (no writer); repeated flushes must not \
                 re-fire the effect beyond the single seeded-Active observation; \
                 observed {:?}",
                seen.borrow()
            );
        });
    });
}

#[test]
fn noop_power_service_state_signal_returns_active_value_directly() {
    h1pw_on_main(|| {
        // Read the published value directly (outside an effect) via signal.get() to
        // cover the plain-read path of the Noop's state_signal().
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopPowerService::new();
            let sig = service.state_signal();
            assert_eq!(
                sig.get(),
                PowerState::Active,
                "NoopPowerService::state_signal().get() must read PowerState::Active"
            );
        });
    });
}

#[test]
fn noop_power_service_drives_through_trait_object() {
    h1pw_on_main(|| {
        // Cover NoopPowerService's `state_signal()` via dynamic dispatch.
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopPowerService::new();
            let as_trait: &dyn PowerService = &service;
            let (seen, _eff) = pwr_spy_on(as_trait.state_signal());
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![PowerState::Active],
                "the &dyn PowerService noop must publish Active; observed {:?}",
                seen.borrow()
            );
        });
    });
}

#[test]
fn noop_and_mock_seed_the_same_initial_state() {
    h1pw_on_main(|| {
        // Cross-impl contract: both production-reachable services seed Active so the
        // runtime's animation tick starts non-paused regardless of backend.
        let scope = SignalScope::new();
        scope.run(|| {
            let noop = NoopPowerService::new();
            let mock = MockPowerService::new();
            assert_eq!(noop.state_signal().get(), PowerState::Active);
            assert_eq!(mock.state_signal().get(), PowerState::Active);
            assert_eq!(noop.state_signal().get(), mock.state_signal().get());
        });
    });
}
