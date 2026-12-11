//! P4.26c Sub-deliverable D — `install_devtools` idempotency.
//!
//! Pins three idempotency behaviors of `install_devtools` (the
//! OnceLock-gated process-global install path at
//! `crates/openapp-devtools/src/inner/window.rs:190-205`):
//!
//! 1. `second_call_returns_same_handle` — two calls with the same
//!    config return the same `DevToolsWindowId`.
//! 2. `second_call_with_different_config_keeps_first_handle` — calling
//!    with a different `capacity` after the OnceLock has captured the
//!    canonical config returns the FIRST handle (first-install-wins).
//! 3. `env_revert_returns_disabled_without_touching_subscriber` — when
//!    `OPENAPP_DEVTOOLS_DISABLE_INSTALL=1` is set, the test-support door
//!    `try_install_devtools_with` returns
//!    `Err(DevToolsInstallRefused::Disabled)` without mutating the install state.
//!
//! ## Single-threaded shared OnceLock contract
//!
//! `install_devtools` uses an `OnceLock<DevToolsWindowId>` + the
//! main-thread-only `set_subscriber` install path. Cargo runs `#[test]`
//! functions on multiple threads by default, but this test file
//! serializes its three tests with a `Mutex<()>` so they share a
//! single capture of the OnceLock — only the FIRST test to acquire the
//! lock + call `install_devtools` without the revert env actually
//! installs the subscriber; the other tests see the cached handle.
//! This matches the production contract (one install per process) and
//! lets us assert idempotency observably.

use std::sync::Mutex;

use openapp_devtools::{
    install_devtools_with, try_install_devtools_with, DevToolsConfig, DevToolsInstallRefused,
    DevToolsSubscriber,
};

/// Serialize all tests in this file. Cargo runs tests in parallel by
/// default; `install_devtools` is a main-thread-only API + uses a
/// process-global `OnceLock`, so we coordinate via this mutex to
/// avoid `set_subscriber`'s `assert_main_thread` debug-assert across
/// parallel test threads.
static SERIALIZE: Mutex<()> = Mutex::new(());

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_INSTALL_IDEMPOTENT_HANDLE_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=ship-gate; mechanism=install_devtools returns the same DevToolsWindowId on the second call with the same DevToolsConfig (OnceLock-gated idempotency per inner/window.rs:194); ap19_promoted_in=P4.26l; ap19_owner=staff; ship_audit_section=docs/build/phase4/SHIP_AUDIT.md#devtools-ship-gates
#[test]
fn second_call_returns_same_handle() {
    let _guard = SERIALIZE.lock().unwrap_or_else(|e| e.into_inner());
    if std::env::var("OPENAPP_P4_26C_INSTALL_IDEMPOTENT_HANDLE_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26C_INSTALL_IDEMPOTENT_HANDLE_REVERT=1 — idempotent-handle revert active"
        );
    }
    // Both calls use the canonical config.
    let first = install_devtools_with(DevToolsConfig::default());
    let second = install_devtools_with(DevToolsConfig::default());
    assert_eq!(
        first.raw(),
        second.raw(),
        "OnceLock-cached handle is returned on every successful call"
    );
    // SHARED_SUBSCRIBER first-write-wins half: idempotency is not only at
    // the handle (INSTALLED) level but at the subscriber level — the
    // second call does NOT replace the canonical 10,000-record ring. We
    // witness the SHARED_SUBSCRIBER OnceLock (process-global, not the
    // thread-local callback slots), so a perturbation that keeps the same
    // handle but re-installs a divergent-capacity subscriber on the 2nd
    // call would FAIL here (ARCH §15.4 — DevToolsSubscriber 10,000-event
    // ring; inner/window.rs:244-262 install path; inner/subscriber.rs:
    // 217-219 "capacity consulted only on first call").
    let cap = openapp_devtools::current_subscriber_handle()
        .expect("subscriber installed by the first install_devtools call")
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .capacity();
    assert_eq!(
        cap,
        DevToolsSubscriber::DEFAULT_CAPACITY,
        "second call must NOT replace the canonical 10,000-record ring \
         (SHARED_SUBSCRIBER first-write-wins)"
    );
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_INSTALL_IDEMPOTENT_FIRST_CONFIG_WINS_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=install_devtools called with a different DevToolsConfig (e.g., custom capacity) AFTER the OnceLock has been populated still returns the FIRST handle and does NOT replace the installed subscriber (first-install-wins)
#[test]
fn second_call_with_different_config_keeps_first_handle() {
    let _guard = SERIALIZE.lock().unwrap_or_else(|e| e.into_inner());
    if std::env::var("OPENAPP_P4_26C_INSTALL_IDEMPOTENT_FIRST_CONFIG_WINS_REVERT").as_deref()
        == Ok("1")
    {
        panic!(
            "OPENAPP_P4_26C_INSTALL_IDEMPOTENT_FIRST_CONFIG_WINS_REVERT=1 — first-config-wins revert active"
        );
    }
    // The OnceLock may or may not be populated depending on which test
    // ran first. Two cases:
    // - Populated: the canonical handle (or whichever previous config
    //   "won") is already cached. Our second call with a divergent
    //   config MUST return that same canonical handle.
    // - Not yet populated: this is the first call in the binary —
    //   it installs with `cfg_a` and the SECOND call below MUST
    //   return cfg_a's handle (NOT cfg_b's).
    let cfg_a = DevToolsConfig::default().with_capacity(DevToolsSubscriber::DEFAULT_CAPACITY);
    // intentionally divergent — must NOT take effect
    let cfg_b = DevToolsConfig::default().with_capacity(42);
    let h1 = install_devtools_with(cfg_a);
    let h2 = install_devtools_with(cfg_b);
    assert_eq!(
        h1.raw(),
        h2.raw(),
        "first-install-wins: divergent config does NOT replace the handle"
    );
    // The comment on cfg_b says capacity=42 must NOT take effect — pin
    // that consequence, not just handle identity. The installed
    // subscriber's capacity must still be the first-install value (NOT
    // 42). Swapping the subscriber to a 42-capacity ring under the same
    // handle (e.g. dropping the SHARED_SUBSCRIBER.get_or_init guard so
    // capacity is consulted on every call) would FAIL here (ARCH §15.4 +
    // inner/subscriber.rs:217-219 "capacity consulted only on first
    // call"). NOTE: cfg_a IS the canonical default capacity, so whichever
    // test won the process-global install, the first-install capacity is
    // DEFAULT_CAPACITY == cfg_a.capacity; the divergent 42 must never win.
    let cap = openapp_devtools::current_subscriber_handle()
        .expect("subscriber installed")
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .capacity();
    assert_ne!(
        cap, 42,
        "divergent capacity=42 must NOT replace the installed subscriber"
    );
    assert_eq!(
        cap, cfg_a.capacity,
        "first-install capacity wins (capacity is consulted only on the first install)"
    );
    // Third call with the canonical config also returns the same handle.
    let h3 = install_devtools_with(DevToolsConfig::default());
    assert_eq!(h1.raw(), h3.raw(), "still the same handle after 3 calls");
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26C_INSTALL_ENV_REVERT_BEHAVIOR_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=try_install_devtools_with returns Err(DevToolsInstallRefused::Disabled) when OPENAPP_DEVTOOLS_DISABLE_INSTALL=1 without mutating the OnceLock; after the env var is unset, subsequent calls succeed and return the canonical handle (env revert never poisons the OnceLock)
#[test]
fn env_revert_returns_disabled_without_touching_subscriber() {
    let _guard = SERIALIZE.lock().unwrap_or_else(|e| e.into_inner());
    if std::env::var("OPENAPP_P4_26C_INSTALL_ENV_REVERT_BEHAVIOR_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26C_INSTALL_ENV_REVERT_BEHAVIOR_REVERT=1 — env-revert-behavior revert active"
        );
    }
    // Capture state: if prior tests ran they may have populated the
    // OnceLock with a canonical handle. We capture that pre-revert
    // baseline so we can prove the revert does NOT modify it.
    let pre_revert_handle = install_devtools_with(DevToolsConfig::default());
    // Capture the canonical subscriber capacity BEFORE the revert. The
    // test name claims the Disabled revert does not touch the subscriber;
    // pin that by re-reading the SHARED_SUBSCRIBER (process-global, not
    // the thread-local callback slots) after the revert. A revert path
    // that returned Err(Disabled) but still mutated/replaced the
    // subscriber ring would FAIL the equality below (window.rs:240-243 —
    // the Disabled short-circuit returns BEFORE install_shared_subscriber).
    let cap_before = openapp_devtools::current_subscriber_handle()
        .map(|h| h.lock().unwrap_or_else(|e| e.into_inner()).capacity());

    // Activate the revert: install_devtools must now return Err. The
    // set / remove pair is wrapped in a drop guard so the env var is always
    // cleared even on panic.
    struct EnvGuard;
    impl Drop for EnvGuard {
        fn drop(&mut self) {
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::remove_test_env("OPENAPP_DEVTOOLS_DISABLE_INSTALL") };
        }
    }
    // SAFETY: nextest process-per-test; no concurrent env readers
    unsafe { openapp_trace::test_env::set_test_env("OPENAPP_DEVTOOLS_DISABLE_INSTALL", "1") };
    let _guard_env = EnvGuard;

    let r_disabled = try_install_devtools_with(DevToolsConfig::default());
    assert_eq!(
        r_disabled,
        Err(DevToolsInstallRefused::Disabled),
        "OPENAPP_DEVTOOLS_DISABLE_INSTALL=1 returns Err(Disabled)"
    );
    // Drop the env guard explicitly so the next call sees the cleared env.
    drop(_guard_env);

    // After clearing the env, install_devtools must return the SAME
    // handle we captured pre-revert — proving the OnceLock was not
    // mutated by the revert path.
    let post_revert_handle = install_devtools_with(DevToolsConfig::default());
    assert_eq!(
        pre_revert_handle.raw(),
        post_revert_handle.raw(),
        "env revert does NOT mutate the OnceLock-cached handle"
    );
    // ...and the Disabled revert did NOT mutate the subscriber slot
    // either. This is the "without_touching_subscriber" half the test
    // name claims — previously unexercised (only the handle OnceLock was
    // inspected).
    let cap_after = openapp_devtools::current_subscriber_handle()
        .map(|h| h.lock().unwrap_or_else(|e| e.into_inner()).capacity());
    assert_eq!(
        cap_before, cap_after,
        "Disabled revert must not mutate the subscriber slot"
    );
}
