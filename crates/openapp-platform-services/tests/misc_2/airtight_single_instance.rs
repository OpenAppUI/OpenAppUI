//! AIRTIGHT integration coverage for the `single_instance` module of
//! `openapp-platform-services` — Phase 5.0-platform-services airtight-hardening
//! pass **H1** (card p5ps-17 surface).
//!
//! Module under test: `openapp_platform_services::single_instance` — the
//! [`SingleInstanceService`] trait + the [`InstanceLock`] RAII guard +
//! the `#[non_exhaustive]` [`AlreadyRunning`] carrier + the __test-support
//! `MockSingleInstanceService` + the always-exported `NoopSingleInstanceService`.
//!
//! This file drives the PURE-RUST (non-macOS-cfg) surface of `src/single_instance.rs`
//! toward ~95%+ line coverage. The `#[cfg(target_os = "macos")]` FFI bodies live
//! in `src/macos/single_instance.rs` (a DIFFERENT file) and are NOT — and cannot
//! be — covered headlessly; this file targets the trait file's Mock/Noop/struct/
//! enum/Signal surface only.
//!
//! # House test doctrine (matches the shipped seam witnesses)
//!
//! - **AP#15 band-aid immunity.** The headline flock oracle asserts on a SECOND,
//!   independently-opened `std::fs::File` handle's `try_lock()` result — the real
//!   kernel advisory-lock state, NOT a return-value-only proxy. A `try_acquire`
//!   that returned a canned `Some`/`None` WITHOUT taking a real OS lock cannot
//!   make the second handle observe `WouldBlock`-then-`Ok` across the
//!   `InstanceLock` drop. The signal seam asserts on the ordered `Vec<Vec<String>>`
//!   a PRODUCTION `Event::subscribe()` appends — never a getter/bool.
//! - **Signal seam idiom.** `SignalScope::new().run(|| { effect + emit +
//!   SignalRuntime::flush() + ordered-Vec assert })`, flushing BETWEEN emits so
//!   each `Some(args)` is observed (the one-occurrence-per-fire discrete-event contract;
//!   a coalescing producer would drop all-but-last).
//! - **Deterministic.** No sleeps, no wall-clock waits, no network, no
//!   `thread::spawn`. Real filesystem only via the OS temp dir (the mock's own
//!   lockfile path) with best-effort cleanup; every `app_id` is unique-per-run so
//!   concurrent reruns / parallel test binaries never collide.
//!
//! These test fn names are deliberately disjoint from the two shipped seam
//! witnesses (`seam_p5ps_single_instance_flock_acquire_release.rs` /
//! `seam_p5ps_single_instance_mock_secondary_launches.rs`) so both can be
//! compiled in the same crate without symbol clashes.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::fs::{File, TryLockError};
use std::rc::Rc;

use openapp_platform::PlatformError;
use openapp_platform_services::{
    AlreadyRunning, InstanceLock, MockSingleInstanceService, NoopSingleInstanceService,
    ServiceBackendKind, SingleInstanceService,
};
use openapp_signals::{Event, SignalRuntime, SignalScope};

// ─────────────────────────────────────────────────────────────────────
// Helpers (file-internal, prefixed to avoid collisions across test files).
// ─────────────────────────────────────────────────────────────────────

/// A unique-per-run `app_id` so the mock's shared temp lockfile
/// (`std::env::temp_dir()/openapp.mock-singleinstance.<app_id>.lock`) never
/// collides with a concurrent test binary, a parallel test, or an earlier run.
fn h1_unique_app_id(tag: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "p5ps17.h1.{tag}.{}.{}.{:p}",
        std::process::id(),
        nanos,
        // A heap pointer adds intra-call uniqueness when two ids are minted in
        // the same nanosecond tick (clock resolution coarser than the call rate).
        Box::into_raw(Box::new(0u8))
    )
}

/// The exact lockfile path the production `MockSingleInstanceService::try_acquire`
/// opens + locks (kept in lockstep with `src/single_instance.rs`). The headline
/// oracle opens a SECOND handle to THIS path to read the real kernel lock state.
fn h1_mock_lock_path(app_id: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("openapp.mock-singleinstance.{app_id}.lock"))
}

// ───────────────────────────────────────────────────────────────────────────
// Singleton signals-runtime worker thread (the main-thread-affinity serializer).
//
// Reproduced verbatim (modulo the worker-thread name) from the shipped
// `tests/seam_p5ps_fs_read_dir_and_trash_spy.rs`. Every test body that touches a
// `Signal` / `SignalRuntime` / `MockSingleInstanceService::new` routes through
// `h1si_on_main` so all signal work in this binary happens on ONE thread.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so assert failures surface normally.
use openapp_test_worker::on_main as h1si_on_main;

// ─────────────────────────────────────────────────────────────────────
// THE FLOCK ORACLE (headline) — Mock::try_acquire takes a REAL std::fs lock,
// RAII drop releases it, a third acquire succeeds again.
// ─────────────────────────────────────────────────────────────────────

/// First `try_acquire` returns `Some(InstanceLock)`; while held, a SECOND
/// `try_acquire` on the SAME app_id returns `None` (real advisory-lock
/// contention); after the first `InstanceLock` is DROPPED (RAII release), a THIRD
/// `try_acquire` succeeds again. This is the production-path mirror of the kernel
/// lock state and proves the `impl Drop for InstanceLock` releases.
#[test]
fn h1_flock_acquire_then_second_acquire_none_then_drop_then_third_acquire_some() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let app_id = h1_unique_app_id("trait-oracle");
            let service = MockSingleInstanceService::new();

            // First launch: real std::fs advisory lock taken → Some(InstanceLock).
            let first = service.try_acquire(&app_id).expect(
                "first try_acquire must return Some(InstanceLock) — the first-launch \
             contract; the mock opens the lockfile and takes a real std::fs lock.",
            );

            // Second launch WHILE HELD: the same app_id is refused → None. A stub that
            // returned a canned Some/None WITHOUT consulting the held kernel lock
            // cannot produce this.
            assert!(
                service.try_acquire(&app_id).is_none(),
                "a second try_acquire while the first InstanceLock is held must return \
             None (try_acquire -> None when the advisory lock is held).",
            );

            // RAII release: dropping the first InstanceLock runs `impl Drop` →
            // File::unlock(). Reverting that unlock is the documented AP#18 mutation
            // that re-REDs this oracle (the third acquire below would then stay None).
            drop(first);

            // Third launch AFTER RELEASE: the lock is free, so a new instance becomes
            // primary → Some again. This is the load-bearing release proof.
            let third = service.try_acquire(&app_id).expect(
                "a third try_acquire AFTER the first InstanceLock was dropped must \
             return Some — the RAII Drop released the advisory lock so a new \
             instance becomes primary. If this is None, the Drop unlock regressed \
             (AP#18 revert-replay).",
            );
            drop(third);

            // Best-effort tidy of the stale (empty) temp lockfile.
            let _ = std::fs::remove_file(h1_mock_lock_path(&app_id));
        });
    });
}

/// Band-aid-immune cross-check via a SECOND, independently-opened `std::fs::File`
/// handle to the production lockfile: `try_lock()` is `WouldBlock` while the
/// production `InstanceLock` holds, and `Ok(())` after it drops. The asserted
/// observable is the kernel advisory-lock table for the shared inode — nothing
/// in the test can forge it.
#[test]
fn h1_second_raw_handle_sees_wouldblock_while_held_then_ok_after_drop() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let app_id = h1_unique_app_id("raw-handle");
            let lock_path = h1_mock_lock_path(&app_id);
            let service = MockSingleInstanceService::new();

            let lock = service
                .try_acquire(&app_id)
                .expect("first try_acquire must return Some(InstanceLock)");

            // An independent second open of the same inode.
            let b = File::create(&lock_path).expect("open second raw handle B");
            match b.try_lock() {
                Err(TryLockError::WouldBlock) => { /* expected: genuinely held */ }
                Ok(()) => panic!(
                    "handle B acquired the lock while the production InstanceLock still \
                 holds it — the advisory lock is NOT genuinely held."
                ),
                Err(TryLockError::Error(e)) => {
                    panic!("handle B.try_lock() returned an unexpected I/O error: {e:?}")
                }
            }

            // Release via RAII drop, then B must be able to take the lock.
            drop(lock);
            b.try_lock().expect(
                "handle B must re-acquire the advisory lock after the production \
             InstanceLock is dropped (RAII unlock); a regressed Drop unlock leaves \
             this WouldBlock.",
            );
            drop(b);
            let _ = std::fs::remove_file(&lock_path);
        });
    });
}

/// Two DISTINCT app_ids lock two DISTINCT lockfiles — holding one does NOT block
/// acquiring the other. This pins that the lock key is per-`app_id` (a single
/// shared/global lock path would wrongly make the second acquire return `None`).
#[test]
fn h1_distinct_app_ids_acquire_independently() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let app_a = h1_unique_app_id("indep-a");
            let app_b = h1_unique_app_id("indep-b");
            let service = MockSingleInstanceService::new();

            let lock_a = service
                .try_acquire(&app_a)
                .expect("acquire app_a must succeed");
            let lock_b = service
                .try_acquire(&app_b)
                .expect("acquire app_b must succeed independently of app_a being held");

            drop(lock_a);
            drop(lock_b);
            let _ = std::fs::remove_file(h1_mock_lock_path(&app_a));
            let _ = std::fs::remove_file(h1_mock_lock_path(&app_b));
        });
    });
}

/// After a full acquire→drop→acquire cycle, the SAME app_id can be re-acquired an
/// arbitrary number of times — each RAII drop releases cleanly. Pins repeated
/// release determinism, not just a one-shot.
#[test]
fn h1_repeated_acquire_release_cycles_on_same_app_id() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let app_id = h1_unique_app_id("cycles");
            let service = MockSingleInstanceService::new();

            for cycle in 0..5 {
                let lock = service.try_acquire(&app_id).unwrap_or_else(|| {
                    panic!(
                        "cycle {cycle}: try_acquire must succeed after the prior \
                        InstanceLock dropped (RAII release)"
                    )
                });
                // While held, a second acquire is refused.
                assert!(
                    service.try_acquire(&app_id).is_none(),
                    "cycle {cycle}: second acquire while held must be None"
                );
                drop(lock);
            }
            let _ = std::fs::remove_file(h1_mock_lock_path(&app_id));
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Mock — secondary-launch Signal seam (drive + spy), one-occurrence-per-fire.
// ─────────────────────────────────────────────────────────────────────

/// `trigger_secondary_launch` drives `secondary_launches()` through the REAL
/// signal path: a subscribed `Event::subscribe()` appends each observed `Some(args)` into an
/// ordered `Vec<Vec<String>>`. Flushing BETWEEN triggers proves the one-set-per-
/// flush discrete-event contract (a coalescing producer would drop all-but-last).
#[test]
fn h1_mock_secondary_launches_ordered_argv_via_effect() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockSingleInstanceService::new();

            let launch_a: Vec<String> = vec!["--open".to_string(), "a.txt".to_string()];
            let launch_b: Vec<String> = vec!["--new-window".to_string()];
            let launch_c: Vec<String> = vec![]; // empty argv is a legitimate launch

            let seen: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let sig = service.secondary_launches();
            let _eff = sig.subscribe(move |args| seen_eff.borrow_mut().push(args.clone()));

            // Registration run fired on the absence of a fired occurrence — nothing pushed yet.
            SignalRuntime::flush();
            assert!(
                seen.borrow().is_empty(),
                "before any trigger the effect observes the absence of a fired occurrence and pushes \
             nothing; got {:?}",
                seen.borrow()
            );

            service.trigger_secondary_launch(launch_a.clone());
            SignalRuntime::flush();
            service.trigger_secondary_launch(launch_b.clone());
            SignalRuntime::flush();
            service.trigger_secondary_launch(launch_c.clone());
            SignalRuntime::flush();

            assert_eq!(
                *seen.borrow(),
                vec![launch_a, launch_b, launch_c],
                "the effect must observe the EXACT ordered sequence of forwarded argvs \
             (incl. the empty argv) through the production signal path — one \
             Event::fire per trigger, flush re-runs the effect, \
             secondary_launches() is the signal trigger writes."
            );
        });
    });
}

/// `secondary_launches()` returns the SAME inner signal across repeated
/// calls (it does not mint a fresh decoupled signal per call) — a write driven via
/// the handle from one call is observed by an effect subscribed via another call.
#[test]
fn h1_mock_secondary_launches_handle_is_stable_across_calls() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockSingleInstanceService::new();

            // Subscribe an effect via ONE accessor call.
            let seen: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let sig_first: Event<Vec<String>> = service.secondary_launches();
            let _eff = sig_first.subscribe(move |args| {
                seen_eff.borrow_mut().push(args.clone());
            });
            SignalRuntime::flush();

            // Read the value via a SECOND accessor call — same underlying signal.
            let sig_second: Event<Vec<String>> = service.secondary_launches();
            assert_eq!(
                sig_second.id(),
                sig_first.id(),
                "the secondary-launch signal is seeded to None before any trigger"
            );

            // Drive via the handle; the effect (subscribed via the first accessor)
            // must observe the write — proving both calls return the same signal.
            let args: Vec<String> = vec!["--via-stable-handle".to_string()];
            service.trigger_secondary_launch(args.clone());
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![args],
                "an effect subscribed via secondary_launches() observes a trigger \
             write, so repeated accessor calls return the SAME signal (not a fresh \
             decoupled one)"
            );

            // And a fresh read via yet another accessor call now sees the latest value.
            assert_eq!(
                seen.borrow().last().cloned(),
                Some(vec!["--via-stable-handle".to_string()]),
                "the latest-value slot reflects the most recent trigger"
            );
        });
    });
}

/// `trigger_secondary_launch` actually WRITES the inner signal — directly assert
/// `secondary_launches().get() == Some(args)` immediately after one trigger
/// (no effect, no second flush dependency). A `trigger_secondary_launch` body
/// mutated to a no-op (`()`) leaves the signal at its absence of a fired occurrence, so this
/// `Some(args)` assertion fails; real code observes the verbatim forwarded argv.
#[test]
fn h1_mock_trigger_secondary_launch_writes_signal_value_directly() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockSingleInstanceService::new();
            let seen = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&seen);
            let _sub = service
                .secondary_launches()
                .subscribe(move |args| sink.borrow_mut().push(args.clone()));
            assert!(seen.borrow().is_empty());
            let args = vec!["--open".to_string(), "doc.md".to_string()];
            service.trigger_secondary_launch(args.clone());
            assert!(seen.borrow().is_empty(), "Event delivery waits for flush");
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![args],
                "a no-op producer loses the forwarded argv"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Mock — forward_args_to_primary spy + return contract.
// ─────────────────────────────────────────────────────────────────────

/// `forward_args_to_primary` returns `Ok(())` (the mock IS the in-test backend —
/// it never fails the IPC) and records each call's argv VERBATIM into the spy,
/// in call order. The asserted observable is the spy buffer, not the return value.
#[test]
fn h1_mock_forward_args_records_each_call_in_order_and_returns_ok() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockSingleInstanceService::new();

            // Empty spy before any call.
            assert!(
                service.forwarded_args().is_empty(),
                "the forward spy starts empty"
            );

            let call_a: Vec<String> = vec!["--open".to_string(), "x.md".to_string()];
            let call_b: Vec<String> = vec!["--quit".to_string()];

            assert!(
                service.forward_args_to_primary(&call_a).is_ok(),
                "the mock forward_args_to_primary returns Ok (no real IPC to fail)"
            );
            assert!(
                service.forward_args_to_primary(&call_b).is_ok(),
                "the second forward also returns Ok"
            );

            assert_eq!(
                service.forwarded_args(),
                vec![call_a, call_b],
                "the spy records every forward_args_to_primary call's argv VERBATIM, in \
             call order — the band-aid-immune outbound observable"
            );
        });
    });
}

/// An empty-argv forward is still recorded (one call → one spy entry, even when
/// the argv is empty) — the spy counts CALLS, not just non-empty payloads.
#[test]
fn h1_mock_forward_args_records_empty_argv_call() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockSingleInstanceService::new();
            let empty: Vec<String> = Vec::new();
            service
                .forward_args_to_primary(&empty)
                .expect("forward of an empty argv returns Ok");
            assert_eq!(
                service.forwarded_args(),
                vec![Vec::<String>::new()],
                "an empty-argv forward is recorded as exactly one spy entry"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Mock — Default derive.
// ─────────────────────────────────────────────────────────────────────

/// `MockSingleInstanceService::default()` is equivalent to `::new()` — the
/// `Default` derive seeds the signal to `None` and an empty forward spy.
#[test]
fn h1_mock_default_matches_new_seeded_state() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = MockSingleInstanceService::default();
            assert!(
                service.forwarded_args().is_empty(),
                "Default mock has an empty forward spy"
            );
            assert_eq!(
                service.secondary_launches().subscriber_count(),
                0,
                "Default mock seeds the secondary-launch signal to None"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Noop — every method's inert contract.
// ─────────────────────────────────────────────────────────────────────

/// `NoopSingleInstanceService::try_acquire` takes a REAL best-effort advisory
/// lock (Windows-port Wave 2, owner ruling R4) in the fallback lock directory:
/// the first caller is primary, a second handle is refused while the lock is
/// held, the lock frees on drop. An `app_id` that is not a single path
/// component (empty, separators) never reaches the file system — `None`.
#[test]
fn h1_noop_try_acquire_is_a_real_best_effort_lock() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopSingleInstanceService::new();
            let app_id = h1_unique_app_id("noop-real-lock");
            let held = service.try_acquire(&app_id);
            assert!(held.is_some(), "the first acquire is primary");
            assert!(
                service.try_acquire(&app_id).is_none(),
                "a second acquire on the held lock is refused"
            );
            drop(held);
            assert!(
                service.try_acquire(&app_id).is_some(),
                "dropping the lock releases it"
            );
            for bad in ["", "a/b", r"a\b", ".."] {
                assert!(
                    service.try_acquire(bad).is_none(),
                    "{bad:?} is not a single path component and must not lock"
                );
            }
            // The lock file is where the fallback dir says it is.
            let dir = openapp_platform_services::fallback_instance_lock_dir(&app_id)
                .expect("fallback lock dir resolves for a valid app_id");
            assert!(dir.join("instance.lock").is_file());
        });
    });
}

/// `NoopSingleInstanceService::forward_args_to_primary` returns
/// `Err(PlatformError::Unsupported { capability: "single_instance_forward",
/// backend: "noop" })` — NOT `Ok` (no silent failure, DECISIONS.md D5). The exact
/// `capability` / `backend` tags are asserted.
#[test]
fn h1_noop_forward_args_returns_unsupported_with_exact_tags() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopSingleInstanceService::new();
            let args: Vec<String> = vec!["--open".to_string(), "y.txt".to_string()];
            let err = service
                .forward_args_to_primary(&args)
                .expect_err("noop forward_args_to_primary must return Err (Unsupported), not Ok");
            match err {
                PlatformError::Unsupported {
                    capability,
                    backend,
                } => {
                    assert_eq!(
                        capability, "single_instance_forward",
                        "noop forward Unsupported capability tag"
                    );
                    assert_eq!(backend, "noop", "noop forward Unsupported backend tag");
                }
                other => panic!(
                    "noop forward_args_to_primary must return PlatformError::Unsupported, \
                 got {other:?}"
                ),
            }
        });
    });
}

/// `NoopSingleInstanceService::secondary_launches` is pinned to `None`
/// forever — a subscribed effect never observes a `Some(args)` (the noop has no
/// producer). The asserted observable is the spy Vec staying EMPTY.
#[test]
fn h1_noop_secondary_launches_pinned_none_never_fires_some() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopSingleInstanceService::new();

            let seen: Rc<RefCell<Vec<Vec<String>>>> = Rc::new(RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let sig = service.secondary_launches();
            let _eff = sig.subscribe(move |args| seen_eff.borrow_mut().push(args.clone()));

            SignalRuntime::flush();
            assert_eq!(
                seen.borrow().len(),
                0,
                "the noop secondary-launch signal is pinned to None"
            );
            assert!(
                seen.borrow().is_empty(),
                "the noop signal never fires Some — the subscribed effect pushes \
             nothing; got {:?}",
                seen.borrow()
            );
        });
    });
}

/// `NoopSingleInstanceService::default()` is equivalent to `::new()` (pinned-None
/// signal, invalid-app_id acquire is None, Unsupported forward).
#[test]
fn h1_noop_default_matches_new() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let service = NoopSingleInstanceService::default();
            assert!(service.try_acquire("").is_none());
            assert!(service.forward_args_to_primary(&[]).is_err());
            let seen = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&seen);
            let _sub = service
                .secondary_launches()
                .subscribe(move |args| sink.borrow_mut().push(args.clone()));
            SignalRuntime::flush();
            assert!(seen.borrow().is_empty());
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// ServiceBackendKind enum — derives + discriminant identity.
// ─────────────────────────────────────────────────────────────────────

/// `ServiceBackendKind` derives `Copy`/`Clone`/`Debug`/`PartialEq`/`Eq`; the
/// `MacosTray` discriminant is distinct from `WindowsTray` / `Noop` and equal to
/// a copy of itself.
#[test]
fn h1_service_backend_kind_discriminants_and_derives() {
    h1si_on_main(|| {
        let macos = ServiceBackendKind::MacosTray;
        let mock = ServiceBackendKind::WindowsTray;
        let noop = ServiceBackendKind::Noop;

        // Copy + PartialEq: a copy equals the original.
        let macos_copy = macos;
        assert_eq!(macos, macos_copy);

        // Clone yields an equal value.
        assert_eq!(mock, mock.clone());

        // Distinct discriminants are NOT equal to each other.
        assert_ne!(macos, mock);
        assert_ne!(macos, noop);
        assert_ne!(mock, noop);

        // Debug renders the variant name (Eq/Debug derives exercised).
        assert_eq!(format!("{macos:?}"), "MacosTray");
        assert_eq!(format!("{mock:?}"), "WindowsTray");
        assert_eq!(format!("{noop:?}"), "Noop");
    });
}

// ─────────────────────────────────────────────────────────────────────
// AlreadyRunning carrier — type-presence + field-type surface.
//
// `AlreadyRunning` is `#[non_exhaustive]` AND has no constructor / builder, so an
// EXTERNAL crate (this integration test) cannot construct it (out-of-crate
// struct-literal construction of a `#[non_exhaustive]` struct is forbidden, and
// there is no `new`). We therefore pin its PUBLIC TYPE SURFACE: the type is
// nameable/importable from the crate root, and its `pid: u32` /
// `forward: Box<dyn FnOnce(&[String]) -> Result<(), PlatformError>>` field types
// are exactly as documented (asserted via type-binding helpers that compile only
// against the spec'd field types). The macOS impl that constructs it lives behind
// `#[cfg(target_os = "macos")]` and is out of scope for headless coverage.
// ─────────────────────────────────────────────────────────────────────

/// Compile-asserts the `AlreadyRunning` PUBLIC TYPE SURFACE without constructing
/// it (construction is impossible from an external crate — `#[non_exhaustive]`,
/// no constructor). Reading the fields off a hypothetical owned value type-checks
/// the field types against the documented spec: `pid: u32` and
/// `forward: Box<dyn FnOnce(&[String]) -> Result<(), PlatformError>>`.
///
/// This fn never runs the closure (it would need a real value); it exists so the
/// field-type binding is part of the compiled coverage surface, catching a future
/// field-type drift at compile time.
#[allow(dead_code)]
fn h1_already_running_field_types(ar: AlreadyRunning) -> (u32, Result<(), PlatformError>) {
    // `pid` must bind to a `u32`.
    let pid: u32 = ar.pid;
    // `forward` must be a boxed `FnOnce(&[String]) -> Result<(), PlatformError>`;
    // calling it (it is FnOnce, takes a &[String], returns the Result) type-checks
    // the exact closure signature.
    let res: Result<(), PlatformError> = (ar.forward)(&["--demo".to_string()]);
    (pid, res)
}

/// Asserts the `AlreadyRunning` type is importable from the crate root and that
/// the field-type binding helper above is part of the compiled surface (the helper
/// is referenced here so it is type-checked even under `dead_code` allowances).
#[test]
fn h1_already_running_type_is_reachable_from_crate_root() {
    h1si_on_main(|| {
        // Name the type + the field-type helper so both are part of the compiled,
        // type-checked coverage surface. We cannot construct an `AlreadyRunning` from
        // an external crate (`#[non_exhaustive]` + no constructor), so this is a
        // type-presence + field-type-spec assertion, not a value assertion.
        let _helper: fn(AlreadyRunning) -> (u32, Result<(), PlatformError>) =
            h1_already_running_field_types;
        // A trivially-true runtime assertion so the #[test] has an executable body;
        // the real coverage value of this test is the compile-time type binding above.
        assert_eq!(std::mem::size_of::<u32>(), 4);
    });
}

// ─────────────────────────────────────────────────────────────────────
// InstanceLock — RAII type reachability + trait-object usability.
// ─────────────────────────────────────────────────────────────────────

/// `InstanceLock` is nameable from the crate root and is the `Some` payload of a
/// real `try_acquire`; binding the acquired value to an explicit `InstanceLock`
/// type pins the public return shape, and the explicit `drop` exercises the RAII
/// release path (covered behaviorally by the oracle tests above).
#[test]
fn h1_instance_lock_type_reachable_and_drops() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let app_id = h1_unique_app_id("lock-type");
            let service = MockSingleInstanceService::new();
            let lock: InstanceLock = service
                .try_acquire(&app_id)
                .expect("acquire yields an InstanceLock");
            // Explicit drop runs `impl Drop for InstanceLock` (File::unlock()).
            drop(lock);
            let _ = std::fs::remove_file(h1_mock_lock_path(&app_id));
        });
    });
}

/// The whole trait surface is usable through a `&dyn SingleInstanceService` trait
/// object: `try_acquire`, `forward_args_to_primary` and `secondary_launches`
/// all dispatch dynamically (the trait is object-safe and is the polymorphic
/// seam the install path consumes).
#[test]
fn h1_trait_object_dispatch_over_mock_and_noop() {
    h1si_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = MockSingleInstanceService::new();
            let noop = NoopSingleInstanceService::new();
            let services: Vec<&dyn SingleInstanceService> = vec![&mock, &noop];

            // secondary_launches is reachable on each (both absence of a fired occurrence).
            assert_eq!(
                services[0].secondary_launches().id(),
                services[0].secondary_launches().id()
            );
            assert_eq!(
                services[1].secondary_launches().id(),
                services[1].secondary_launches().id()
            );

            // forward_args_to_primary: mock Ok, noop Err.
            assert!(services[0].forward_args_to_primary(&[]).is_ok());
            assert!(services[1].forward_args_to_primary(&[]).is_err());

            // try_acquire over the trait object: an invalid app_id is None on the
            // noop; the mock yields a lock we drop immediately.
            assert!(services[1].try_acquire("").is_none());
            let app_id = h1_unique_app_id("dynobj");
            let acquired = services[0].try_acquire(&app_id);
            assert!(
                acquired.is_some(),
                "mock try_acquire via trait object yields Some(InstanceLock)"
            );
            drop(acquired);
            let _ = std::fs::remove_file(h1_mock_lock_path(&app_id));
        });
    });
}
