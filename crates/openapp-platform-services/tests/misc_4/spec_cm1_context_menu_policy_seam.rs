//! CM-1 — `set_context_menu_policy` / `context_menu_policy` seam witnesses.
//!
//! Pins the process-global context-menu policy cell in
//! `crates/openapp-platform-services/src/context_menu.rs`, which mirrors the
//! P4.8 menu-BAR policy cell in `src/menu.rs` exactly (Path A once-set
//! semantics):
//!
//! 1. The implicit default — no `set_context_menu_policy` call — reads back
//!    as [`ContextMenuPolicy::PlatformNative`].
//! 2. The first `set_context_menu_policy` call freezes the policy; the
//!    getter round-trips it.
//! 3. A repeat call with the SAME policy is an idempotent no-op (`Ok`).
//! 4. A call with a DIFFERENT policy is rejected with
//!    `PlatformError::ContextMenuPolicyConflict` carrying both the
//!    requested and the already-installed policy.
//! 5. `reset_context_menu_policy_for_test` (__test-support only) restores the
//!    implicit default.
//!
//! # Test-harness serialization
//!
//! `set_context_menu_policy` writes a PROCESS-GLOBAL
//! `OnceLock<Mutex<Option<ContextMenuPolicy>>>` cell, and cargo runs the
//! integration tests in this file on multiple OS threads concurrently. Every
//! test below holds `CM1_POLICY_LOCK` for its full body and resets the cell
//! on both sides — exactly the `H1_POLICY_LOCK` idiom the menu-bar policy
//! tests use in `tests/airtight_menu.rs`.

#![forbid(unsafe_code)]

use std::sync::Mutex;

use openapp_platform::{ContextMenuPolicy, PlatformError};
use openapp_platform_services::{context_menu_policy, set_context_menu_policy};

/// Serializes the process-global context-menu policy cell across this file's
/// tests (mirrors `airtight_menu.rs`'s `H1_POLICY_LOCK`). A poisoned lock is
/// recovered via `into_inner` so one panicking test does not cascade-fail
/// the rest.
static CM1_POLICY_LOCK: Mutex<()> = Mutex::new(());

// SEAM-TEST-TAXONOMY: cell=CM-1 × L2; kind=default-witness; mechanism=getter reads PlatformNative before any set call
#[test]
fn context_menu_policy_defaults_to_platform_native_before_any_set() {
    let _guard = CM1_POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .expect("reset after fixture teardown")
    };

    assert_eq!(
        context_menu_policy(),
        ContextMenuPolicy::PlatformNative,
        "the implicit default (no set_context_menu_policy call) must be PlatformNative"
    );

    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .expect("reset after fixture teardown")
    };
}

// SEAM-TEST-TAXONOMY: cell=CM-1 × L2; kind=roundtrip-witness; mechanism=first set freezes the policy + getter reads it back
#[test]
fn set_context_menu_policy_roundtrips_through_getter() {
    let _guard = CM1_POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .expect("reset after fixture teardown")
    };

    set_context_menu_policy(ContextMenuPolicy::InCanvas).expect("first set is Ok");
    assert_eq!(
        context_menu_policy(),
        ContextMenuPolicy::InCanvas,
        "the getter must read back the policy the first set installed"
    );

    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .expect("reset after fixture teardown")
    };
}

// SEAM-TEST-TAXONOMY: cell=CM-1 × L2; kind=idempotence-witness; mechanism=repeat same-policy set is an Ok no-op
#[test]
fn set_context_menu_policy_same_policy_is_idempotent() {
    let _guard = CM1_POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .expect("reset after fixture teardown")
    };

    set_context_menu_policy(ContextMenuPolicy::InCanvas).expect("first set is Ok");
    set_context_menu_policy(ContextMenuPolicy::InCanvas)
        .expect("repeat set with the SAME policy must be an idempotent Ok no-op");
    assert_eq!(context_menu_policy(), ContextMenuPolicy::InCanvas);

    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .expect("reset after fixture teardown")
    };
}

// SEAM-TEST-TAXONOMY: cell=CM-1 × L2; kind=conflict-witness; mechanism=different-policy set errors with ContextMenuPolicyConflict carrying both policies
#[test]
fn set_context_menu_policy_conflicting_policy_errors() {
    let _guard = CM1_POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .expect("reset after fixture teardown")
    };

    set_context_menu_policy(ContextMenuPolicy::InCanvas).expect("first set is Ok");
    let err = set_context_menu_policy(ContextMenuPolicy::PlatformNative)
        .expect_err("a DIFFERENT policy after the freeze must be rejected");
    match err {
        PlatformError::ContextMenuPolicyConflict {
            requested,
            existing,
        } => {
            assert_eq!(requested, ContextMenuPolicy::PlatformNative);
            assert_eq!(existing, ContextMenuPolicy::InCanvas);
        }
        other => panic!("expected ContextMenuPolicyConflict; got {other:?}"),
    }
    // The frozen policy is untouched by the rejected call.
    assert_eq!(context_menu_policy(), ContextMenuPolicy::InCanvas);

    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .expect("reset after fixture teardown")
    };
}

// SEAM-TEST-TAXONOMY: cell=CM-1 × L2; kind=reset-witness; mechanism=__test-support reset restores the implicit PlatformNative default
#[test]
fn reset_context_menu_policy_for_test_restores_default() {
    let _guard = CM1_POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .expect("reset after fixture teardown")
    };

    set_context_menu_policy(ContextMenuPolicy::InCanvas).expect("first set is Ok");
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .expect("reset after fixture teardown")
    };
    assert_eq!(
        context_menu_policy(),
        ContextMenuPolicy::PlatformNative,
        "reset must restore the implicit default"
    );

    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .expect("reset after fixture teardown")
    };
}
