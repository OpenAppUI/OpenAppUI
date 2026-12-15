//! P4.8-fix1 Test 1 — production-shape `MenuDef` routes through the
//! mock backend under `MenuPolicy::Drawn`.
//!
//! # Mechanism
//!
//! `MockMenuBackend` records every `set_per_window` / `set_app_global`
//! invocation. This test constructs the EXACT same `MenuDef` shape
//! `examples/counter::build_app` passes to
//! `WidgetApp::with_menu_bar` (File + Edit + the four canonical
//! actions) and drives it through the production-shape dispatcher via
//! `set_menu_bar_via_backend(&mock, Some(WindowId::MAIN), &def)`.
//! Under `MenuPolicy::Drawn` + a Some(window) target, the
//! dispatcher MUST route to `MockMenuBackend::set_per_window` exactly
//! once with `label = "OpenApp"`; zero `set_app_global` invocations
//! land.
//!
//! # Orthogonal to Tests 2 + 3
//!
//! Test 1 drives the dispatcher logic via the test-substrate
//! `MockMenuBackend`. Test 2 drives the REAL production
//! `set_menu_bar` path (the registry write). Test 3 asserts the
//! painted-pixel witness in a headless harness. The three tests
//! cover three independent failure surfaces — dispatch routing,
//! registry-write through, and visible-pixel rendering.
//!
//! # AP#15 / AP#18 framing
//!
//! Test 1 may STAY GREEN under AP#18 revert (stashing the
//! `with_menu_bar` builder call in `examples/counter`) — Test 1 calls
//! `set_menu_bar_via_backend` directly, bypassing the
//! `with_menu_bar` builder entirely. This is expected and OK per the
//! P4.8-fix1 card §3 Sub-deliverable F Test 4 step 4. Test 2 + Test
//! 3 are the load-bearing AP#18 witnesses.

#![forbid(unsafe_code)]

use openapp_platform::{MenuPolicy, WindowId};
use openapp_platform_services::{
    set_menu_bar_via_backend, set_menu_policy, MenuDef, MenuItem, MockMenuBackend,
};

// SEAM-TEST-TAXONOMY: cell=P4.8-fix1 × L1; kind=mechanism-witness; mechanism=production-shape MenuDef construction routed through set_menu_bar_via_backend records exactly one set_per_window invocation against the user-supplied MockMenuBackend under MenuPolicy::Drawn
#[test]
fn p4_8_fix1_mock_records_counter_menu_def_under_platform_native() {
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
    set_menu_policy(MenuPolicy::Drawn).expect("first set_menu_policy call succeeds");

    // PRODUCTION-SHAPE construction: identical to what counter passes
    // to `with_menu_bar` at `examples/counter/src/lib.rs:build_app`.
    let def = MenuDef::new(
        "OpenApp",
        vec![
            MenuItem::submenu(MenuDef::new(
                "File",
                vec![
                    MenuItem::item("New", None, "u48.fixture.crates.openapp.tests.misc_3.seam_p4_8_fix1_mock_dispatch.rs:57", openapp_signals::Event::new()),
                    MenuItem::separator(),
                    MenuItem::item("Quit", None, "u48.fixture.crates.openapp.tests.misc_3.seam_p4_8_fix1_mock_dispatch.rs:59", openapp_signals::Event::new()),
                ],
            )),
            MenuItem::submenu(MenuDef::new(
                "Edit",
                vec![
                    MenuItem::item("Copy", None, "u48.fixture.crates.openapp.tests.misc_3.seam_p4_8_fix1_mock_dispatch.rs:65", openapp_signals::Event::new()),
                    MenuItem::item("Paste", None, "u48.fixture.crates.openapp.tests.misc_3.seam_p4_8_fix1_mock_dispatch.rs:66", openapp_signals::Event::new()),
                    MenuItem::separator(),
                    MenuItem::disabled("Preferences…"),
                ],
            )),
        ],
    );

    let mock = MockMenuBackend::new();
    set_menu_bar_via_backend(&mock, Some(WindowId::MAIN), &def)
        .expect("Drawn + Some(window) dispatches to set_per_window");

    // ASSERT: exactly one per-window invocation, label = "OpenApp".
    let invs = mock.per_window_invocations();
    assert_eq!(
        invs.len(),
        1,
        "expected exactly one set_per_window dispatch under \
         Drawn + Some(window); got {invs:?}"
    );
    assert_eq!(
        invs[0].0,
        WindowId::MAIN,
        "set_per_window must receive the WindowId argument from the dispatcher"
    );
    assert_eq!(
        invs[0].1, "OpenApp",
        "set_per_window must receive the def's top-level label"
    );

    // ASSERT: zero app-global invocations under Drawn.
    assert!(
        mock.app_global_invocations().is_empty(),
        "Drawn arm must NOT touch set_app_global; got {:?}",
        mock.app_global_invocations()
    );
}
