//! P4.8-fix1 Test 2 — `WidgetApp::with_menu_bar(def)` writes through
//! to `openapp_platform_services::menu::registry` for
//! `WindowId::MAIN`.
//!
//! # Mechanism (load-bearing AP#18 witness)
//!
//! The test routes through the REAL production
//! `openapp::WidgetApp::new(body).with_menu_bar(def)` builder chain
//! — NOT the test-substrate `set_menu_bar_via_backend`. The builder's
//! body calls `openapp_platform_services::set_menu_bar(WindowId::MAIN,
//! &def)` synchronously; under `MenuPolicy::Drawn` (the
//! implicit default) that routes to
//! `registry::register_menu_bar(WindowId::MAIN, def.clone())`. The
//! test then reads `registry::get_menu_bar(WindowId::MAIN)` and
//! asserts the def is present + has the canonical "RoundTripApp"
//! label.
//!
//! # Orthogonal to Test 1 + Test 3
//!
//! Test 1 drives the dispatcher via the `MockMenuBackend` test
//! substrate; Test 2 drives the REAL production
//! `set_menu_bar` path (the registry write under
//! `MenuPolicy::Drawn`). Test 1 proves the trait dispatch
//! logic; Test 2 proves the actual production wiring writes through.
//! Both must pass for the fix to be load-bearing.
//!
//! # AP#18 revert-replay
//!
//! Per the P4.8-fix1 card § Sub-deliverable F Test 4:
//!
//! 1. Land the production fix.
//! 2. Run this test: assert PASS.
//! 3. Stash the `.with_menu_bar(def)` call in `crates/openapp/src/widget_app.rs`
//!    (the umbrella `WidgetApp::with_menu_bar` builder body — or
//!    equivalently revert the inner `openapp_widget::WidgetApp::with_menu_bar`
//!    body's `set_menu_bar` call).
//! 4. Re-run this test: assert FAIL (the registry write never lands
//!    — `registry::get_menu_bar(WindowId::MAIN)` returns `None`).
//! 5. Restore the fix.
//! 6. Re-run: assert PASS.

#![forbid(unsafe_code)]

use std::panic;

use openapp::{Widget, WidgetApp};
use openapp_platform::{Key, MenuPolicy, Modifiers, Shortcut, WindowId};
use openapp_platform_services::{menu::registry, set_menu_policy, MenuDef, MenuItem};
use openapp_widget::{PaintCtx, Renderable, WidgetId};

// ───────────────────────────────────────────────────────────────────────
// Single-thread worker harness (mirrors the workspace-root common::on_main
// shape per `tests/common/on_main.rs`; inline here to keep the crate-
// level test self-contained).
// ───────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main as on_worker;

// ───────────────────────────────────────────────────────────────────────
// Minimal empty Widget — the body for `WidgetApp::new(body)`. The body
// content is irrelevant; only the menu-bar registry write under the
// `with_menu_bar` builder is what this test asserts.
// ───────────────────────────────────────────────────────────────────────

struct EmptyWidget;

impl Renderable for EmptyWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp::space::Rect<openapp::space::Committed>,
    ) {
    }
}

impl Widget for EmptyWidget {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyWidget"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
}

// SEAM-TEST-TAXONOMY: cell=P4.8-fix1 × L7; kind=ship-gate; mechanism=WidgetApp::with_menu_bar(def) writes through to registry::get_menu_bar(WindowId::MAIN) at construction time (the production-shape AP#11 wiring); revert-replay drops the with_menu_bar call → registry::get_menu_bar returns None → test FAILs
#[test]
fn p4_8_fix1_with_menu_bar_writes_through_to_registry() {
    on_worker(|| {
        // Reset both the policy cell + the registry so this test is
        // independent of any prior test in the same process.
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
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owner");
            registry
                .reset_selected(&["openapp_platform_services::menu::registry"])
                .expect("reset after teardown")
        };
        // Implicit default IS Drawn; the explicit call here
        // is defensive — it pins the value to a known state for the
        // assertion (calling set_menu_policy with the same policy is
        // idempotent under the OnceLock-backed cell semantics).
        set_menu_policy(MenuPolicy::Drawn).expect("first set_menu_policy call succeeds");

        // Build a MenuDef exercising per-field fidelity: an enabled
        // Action carrying a Cmd+Q shortcut, a Disabled section-header
        // item, and a Submenu whose item vec is EMPTY (the framework
        // does NOT auto-hide empty menus — menu.rs:99-102). The registry
        // stores the full MenuDef clone (menu.rs:483), so every field is
        // assertable on the read-back without an NSMenu instance.
        let def = MenuDef::new(
            "RoundTripApp",
            vec![
                MenuItem::item("Quit", Some(Shortcut::new(
                        Modifiers::CMD,
                        Key::Character("Q".to_string()),
                    )), "u48.fixture.crates.openapp.tests.misc_4.seam_p4_8_fix1_with_menu_bar_registry_roundtrip.rs:113", openapp_signals::Event::new()),
                MenuItem::disabled("Recent"),
                MenuItem::submenu(MenuDef::new("Empty", vec![])),
            ],
        );

        // The act-under-test: construct the umbrella `openapp::WidgetApp`
        // and invoke `with_menu_bar(def)` — the REAL production
        // builder chain, NOT the `set_menu_bar_via_backend`
        // test substrate. The builder body calls
        // `openapp_platform_services::set_menu_bar(WindowId::MAIN,
        // &def)`; under `Drawn` that routes to
        // `registry::register_menu_bar(MAIN, def.clone())`.
        let body = || WidgetApp::root(EmptyWidget);
        let _app = WidgetApp::new(body).with_menu_bar(def);

        // ASSERT — the registry contains the def for `WindowId::MAIN`.
        // Pre-fix this `expect()` panics with "with_menu_bar must
        // register the def synchronously"; post-fix it reads back.
        let read = registry::get_menu_bar(WindowId::MAIN)
            .expect("with_menu_bar must register the def synchronously");
        assert_eq!(read.label.peek(), "RoundTripApp");

        // Per-field fidelity (R2-INV7): assert the MenuItem→registry
        // translation is field-faithful, not merely count-preserving.
        // A perturbation that drops setEnabled(false), swaps a label,
        // strips a shortcut, or auto-hides the empty submenu would keep
        // a count/root-label assertion green — these assertions catch it.
        assert_eq!(
            read.items.len(),
            3,
            "registry must round-trip all three items, not collapse/auto-hide any"
        );

        match &read.items[0] {
            MenuItem::Action {
                label,
                shortcut,
                enabled,
                ..
            } => {
                assert_eq!(
                    label.peek(),
                    "Quit",
                    "Action label must round-trip verbatim"
                );
                let sc = shortcut
                    .as_ref()
                    .expect("Action's Cmd+Q shortcut must round-trip (not be stripped)");
                assert_eq!(
                    sc.key,
                    Key::Character("Q".to_string()),
                    "shortcut key must round-trip as Q"
                );
                assert_eq!(
                    sc.modifiers,
                    Modifiers::CMD,
                    "shortcut modifiers must round-trip as CMD"
                );
                assert!(
                    *enabled,
                    "the enabled Action must round-trip as enabled=true"
                );
            }
            other => panic!("items[0] must be an Action, got {other:?}"),
        }

        assert!(
            matches!(&read.items[1], MenuItem::Disabled { label, .. } if label.peek() == "Recent"),
            "items[1] must round-trip as Disabled{{label:\"Recent\"}}, got {:?}",
            read.items[1]
        );

        match &read.items[2] {
            MenuItem::Submenu(d) => assert!(
                d.items.is_empty(),
                "empty submenu must round-trip as empty (the framework does NOT \
                 auto-hide empty menus per menu.rs:99-102), got {:?}",
                d.items
            ),
            other => panic!("items[2] must be a Submenu, got {other:?}"),
        }
    });
}
