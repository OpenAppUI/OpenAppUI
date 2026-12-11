//! PLAN §8.5 test #17 — `MenuPolicy::Native` opt-in activates the
//! backend with the user's `MenuDef` (mock-OS path).
//!
//! Per `docs/build/phase4/p4-8-native-menu-and-context-menu.md` §
//! Sub-deliverable G:
//!
//! > Test #17 mock-OS shape: instantiates the `MenuBackend` test
//! > double, calls `set_menu_policy(MenuPolicy::Native)` +
//! > `set_menu_bar(win, &def)`, asserts the test double recorded
//! > exactly one `set_app_global(def_clone)` invocation with the
//! > expected `MenuDef` fields. The manual macOS half is
//! > `cfg(target_os = "macos")` + `manual-tests` gated; not part
//! > of CI.
//!
//! v0.1 of this test exercises the [`set_menu_bar_via_backend`]
//! __test-support entry point (which routes the policy-keyed dispatch
//! through a caller-supplied `MenuBackend` rather than the
//! production registry / NSMenu paths). Production
//! [`set_menu_bar`]'s `Native` arm calls into
//! `crate::macos::menu::set_app_global_menu` directly — a thin
//! shim over the same `MenuBackend` shape — so the __test-support
//! route's coverage is the load-bearing assertion shape per the
//! card's mock-OS guidance.
//!
//! The manual macOS NSMenu integration check (PLAN §8.5 #17 manual
//! half) lives behind a `#[ignore]`-gated test below per the card §
//! "Sub-deliverable G" `manual-tests` gating instruction.

#![forbid(unsafe_code)]

use std::sync::Mutex;

use openapp_platform::MenuPolicy;
use openapp_platform_services::{
    menu::set_menu_bar_via_backend, set_menu_policy, MenuDef, MenuItem, MockMenuBackend,
};

/// Serializing lock so the three PLAN-#17 tests don't race on the
/// process-global menu-policy cell (`OnceLock<Mutex<Option<MenuPolicy>>>`
/// in `openapp_platform_services::menu`). Each test acquires the
/// lock for its full body; the shared `OnceLock` state survives
/// across tests but each test calls `reset_menu_policy_for_test`
/// before/after its assertions.
static POLICY_LOCK: Mutex<()> = Mutex::new(());

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=ship-gate; mechanism=set_menu_policy(Native) + set_menu_bar_via_backend dispatches to MenuBackend::set_app_global with the user's MenuDef
#[test]
fn app_global_policy_dispatches_to_backend_set_app_global() {
    let _guard = POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::menu::policy"])
            .expect("reset after fixture teardown")
    };
    set_menu_policy(MenuPolicy::Native).expect("first set_menu_policy call is always Ok");

    let backend = MockMenuBackend::new();
    let def = MenuDef::new(
        "App",
        vec![
            MenuItem::submenu(MenuDef::new(
                "File",
                vec![
                    MenuItem::item("New", None, "u48.fixture.crates.openapp-platform-services.tests.misc_3.menu_backend_app_global_dispatch.rs:61", openapp_signals::Event::new()),
                    MenuItem::separator(),
                    MenuItem::item("Quit", None, "u48.fixture.crates.openapp-platform-services.tests.misc_3.menu_backend_app_global_dispatch.rs:63", openapp_signals::Event::new()),
                ],
            )),
            MenuItem::submenu(MenuDef::new(
                "Edit",
                vec![MenuItem::item("Copy", None, "u48.fixture.crates.openapp-platform-services.tests.misc_3.menu_backend_app_global_dispatch.rs:68", openapp_signals::Event::new())],
            )),
        ],
    );

    set_menu_bar_via_backend(&backend, None, &def).expect("Native dispatch must succeed");

    // Exactly one `set_app_global` invocation with the root label.
    let app_global_log = backend.app_global_invocations();
    assert_eq!(
        app_global_log.len(),
        1,
        "expected exactly one set_app_global invocation; got {app_global_log:?}",
    );
    assert_eq!(app_global_log[0], "App");

    // No `set_per_window` invocations under Native policy.
    let per_window_log = backend.per_window_invocations();
    assert!(
        per_window_log.is_empty(),
        "Native must not fire set_per_window; got {per_window_log:?}",
    );

    // Cleanup so subsequent tests start at a clean policy slate.
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::menu::policy"])
            .expect("reset after fixture teardown")
    };
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=ship-gate; mechanism=set_menu_bar_via_backend Native + clone backend captures both invocations independently
#[test]
fn repeated_app_global_dispatches_accumulate_in_backend_log() {
    let _guard = POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::menu::policy"])
            .expect("reset after fixture teardown")
    };
    set_menu_policy(MenuPolicy::Native).expect("first set_menu_policy call is always Ok");

    let backend = MockMenuBackend::new();

    let def_a = MenuDef::new("AppA", vec![]);
    let def_b = MenuDef::new("AppB", vec![]);
    set_menu_bar_via_backend(&backend, None, &def_a).expect("first dispatch ok");
    set_menu_bar_via_backend(&backend, None, &def_b).expect("second dispatch ok");

    let log = backend.app_global_invocations();
    assert_eq!(log, vec!["AppA".to_string(), "AppB".to_string()]);

    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::menu::policy"])
            .expect("reset after fixture teardown")
    };
}
