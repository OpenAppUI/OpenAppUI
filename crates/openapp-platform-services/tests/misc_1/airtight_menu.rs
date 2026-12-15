//! AIRTIGHT integration coverage — `openapp_platform_services::menu`
//! (Phase 5.0-platform-services H1 hardening pass).
//!
//! # Module under test
//!
//! `crates/openapp-platform-services/src/menu.rs` — the P4.8 menu-bar data
//! types ([`MenuDef`] / [`MenuItem`]), the [`MenuBackend`] test-substrate
//! trait + its `MockMenuBackend` recording double, the process-global
//! `MenuPolicy` setter [`set_menu_policy`], the policy-keyed dispatchers
//! [`set_menu_bar`] / `set_menu_bar_via_backend`, and the per-window
//! in-canvas `registry` consumed by `openapp-widgets`'s `MenuBar` widget.
//!
//! # Why a fresh airtight file (existing coverage was ~73%)
//!
//! The in-source `#[cfg(test)]` block + `tests/menu_backend_app_global_dispatch.rs`
//! already cover: the three `set_menu_policy` arms (first / idempotent /
//! conflict), the `MenuItem::action` constructor (`enabled = true`),
//! `MenuDef::new`, the registry roundtrip, and the Native dispatch
//! (mock `set_app_global` + the policy-conflict rejection + repeated
//! accumulation). This file does NOT duplicate those; it fills the genuine
//! gaps:
//!
//!   - the THREE other `MenuItem` constructors (`separator` / `submenu` /
//!     `disabled`) + their variant + field readback;
//!   - the hand-written `Debug` impls for every `MenuItem` variant + `MenuDef`
//!     (the callback is deliberately elided as `<Rc<dyn Fn>>`);
//!   - `Clone` of `MenuDef` / `MenuItem` — including deep nested submenu trees
//!     and the `Rc<dyn Fn>` shared-callback refcount semantics;
//!   - the BAND-AID-IMMUNE typed activation proof — the stored `Rc<dyn Fn()>` is
//!     destructured out and INVOKED, and a real `Rc<Cell<u32>>` the closure
//!     captures is observed to mutate (a hard-coded `|| {}` stub of the
//!     constructor body would leave the cell untouched → the assertion fails);
//!   - the `Shortcut` payload carried by an `Action`;
//!   - `MockMenuBackend::default()` + its `Debug` + the empty-log initial state;
//!   - `set_menu_bar_via_backend`'s UNcovered routing arms — `Drawn` +
//!     `Some(window)` → `set_per_window`, `Native` + `Some(window)` (the window is DROPPED),
//!     and the catch-all error arm (`Drawn` + `None`);
//!   - the PRODUCTION `set_menu_bar` `Drawn` arm — its observable is
//!     the per-window `registry` entry it registers (read back via
//!     `registry::get_menu_bar`), NOT a return-value proxy;
//!   - the registry's full surface — `clear_all_for_test`, replace-existing,
//!     multi-window isolation, miss → `None`, clear-then-miss.
//!
//! # macOS-FFI-only code NOT covered here (out of headless scope)
//!
//! The `MenuPolicy::Native` production arm of `set_menu_bar` and the live
//! typed activation firing both live in the `#[cfg(target_os = "macos")]`
//! `crate::macos::menu` NSMenu backend (a DIFFERENT file, objc2 FFI). Those
//! cannot run headless in CI; the manual macOS witness is the `#[ignore]`-gated
//! `plan_8_5_17_manual_macos_real_nsmenu_integration` in
//! `menu_backend_app_global_dispatch.rs`. This file covers the pure-Rust
//! surface only (constructors / variants / derives / dispatch routing /
//! registry / policy).
//!
//! # AP#15 band-aid immunity
//!
//! Every assertion reads a PRODUCTION observable: the `MockMenuBackend`
//! op-log `Vec`s (`app_global_invocations` / `per_window_invocations`), the
//! `registry` `HashMap` read back through `registry::get_menu_bar`, the
//! frozen `MenuPolicy` consequence on later dispatch, and the `Rc<Cell<u32>>`
//! a real typed activation closure mutates. None of these is a bare return value
//! or a hand-rolled bool — a hard-coded stub of the SUT fails them.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;

use openapp_platform::{Key, MenuPolicy, Modifiers, PlatformError, Shortcut, WindowId};
use openapp_platform_services::{
    menu::{registry, set_menu_bar_via_backend},
    set_menu_bar, set_menu_policy, MenuBackend, MenuDef, MenuItem, MockMenuBackend,
};

// ───────────────────────────────────────────────────────────────────────────
// Test-harness serialization
//
// `set_menu_policy` writes a PROCESS-GLOBAL `OnceLock<Mutex<Option<MenuPolicy>>>`
// cell, and the in-canvas `registry` is a THREAD-LOCAL HashMap. cargo runs the
// integration tests in this file on multiple OS threads concurrently. Any test
// that touches the global policy cell must hold `H1_POLICY_LOCK` for its full
// body and reset the cell on both sides, exactly as the existing menu tests do
// (their `POLICY_LOCK`). Registry tests are thread-local and need no lock, but
// each clears its own thread's registry first for isolation.
// ───────────────────────────────────────────────────────────────────────────

/// Serializes the process-global menu-policy cell across this file's
/// policy-mutating tests (mirrors the existing `POLICY_LOCK` idiom). A
/// poisoned lock is recovered via `into_inner` so one panicking test does not
/// cascade-fail the rest.
static H1_POLICY_LOCK: Mutex<()> = Mutex::new(());

/// A second, distinct `WindowId` for multi-window isolation assertions
/// (`WindowId::MAIN` is id 1; this is id 2 — the first runtime-assigned id).
fn h1_second_window() -> WindowId {
    WindowId::from_raw(NonZeroU64::new(2).expect("2 is non-zero"))
}

// ═══════════════════════════════════════════════════════════════════════════
// MenuItem constructors — the three NOT exercised by existing tests, plus the
// variant + field readback that proves each stores the right shape.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=constructor-witness; mechanism=MenuItem::separator builds the Separator unit variant
#[test]
fn menu_item_separator_constructor_builds_separator_variant() {
    let item = MenuItem::separator();
    assert!(
        matches!(item, MenuItem::Separator),
        "MenuItem::separator() must build the Separator variant; got {item:?}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=constructor-witness; mechanism=MenuItem::disabled stores the label in the Disabled variant via Into<String>
#[test]
fn menu_item_disabled_constructor_stores_label() {
    let item = MenuItem::disabled("Recent Files");
    match item {
        MenuItem::Disabled { label, .. } => assert_eq!(label.peek(), "Recent Files"),
        other => panic!("MenuItem::disabled must build Disabled; got {other:?}"),
    }
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=constructor-witness; mechanism=MenuItem::submenu wraps a MenuDef in the Submenu variant, label + items preserved
#[test]
fn menu_item_submenu_constructor_wraps_menudef() {
    let inner = MenuDef::new("File", vec![MenuItem::separator()]);
    let item = MenuItem::submenu(inner);
    match item {
        MenuItem::Submenu(def) => {
            assert_eq!(def.label.peek(), "File");
            assert_eq!(def.items.len(), 1);
            assert!(matches!(def.items[0], MenuItem::Separator));
        }
        other => panic!("MenuItem::submenu must build Submenu; got {other:?}"),
    }
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=constructor-witness; mechanism=MenuItem::action stores the Some(Shortcut) payload in the Action variant
#[test]
fn menu_item_action_stores_shortcut_payload() {
    let sc = Shortcut::new(Modifiers::CMD, Key::Character("N".to_string()));
    let item = MenuItem::item(
        "New",
        Some(sc.clone()),
        "u48.fixture.crates.openapp-platform-services.tests.misc_1.airtight_menu.rs:146",
        openapp_signals::Event::new(),
    );
    match item {
        MenuItem::Action {
            label,
            shortcut,
            enabled,
            ..
        } => {
            assert_eq!(label.peek(), "New");
            assert!(enabled, "action() always builds enabled = true");
            assert_eq!(
                shortcut,
                Some(sc),
                "action() must carry the exact Some(Shortcut) it was given"
            );
        }
        other => panic!("MenuItem::action must build Action; got {other:?}"),
    }
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=constructor-witness; mechanism=MenuItem::action with None shortcut leaves the shortcut field None
#[test]
fn menu_item_action_none_shortcut_is_none() {
    let item = MenuItem::item(
        "Quit",
        None,
        "u48.fixture.crates.openapp-platform-services.tests.misc_1.airtight_menu.rs:169",
        openapp_signals::Event::new(),
    );
    match item {
        MenuItem::Action { shortcut, .. } => {
            assert!(shortcut.is_none(), "None shortcut must remain None");
        }
        other => panic!("expected Action; got {other:?}"),
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// on_select — BAND-AID-IMMUNE callback proof.
//
// The pure-Rust dispatch path never invokes typed activation (that lives in the
// macOS NSMenu FFI backend). To prove the constructor actually STORES the
// caller's closure — not a discarded / hard-coded `|| {}` — we destructure
// the stored `Rc<dyn Fn()>` out and invoke it, observing a real
// `Rc<Cell<u32>>` the closure captured. A constructor that dropped/replaced
// the closure leaves the cell at 0 → these assertions fail.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=band-aid-immune-callback-witness; mechanism=the typed row event stored, when invoked, mutates the caller-captured Rc<Cell<u32>>
#[test]
fn action_callback_is_the_caller_closure_and_fires_observably() {
    let fired: Rc<Cell<u32>> = Rc::new(Cell::new(0));
    let fired_in = Rc::clone(&fired);
    let item = {
        let __u48_label = "Save";
        let __u48_shortcut = None;
        let __u48_callback = move || {
            fired_in.set(fired_in.get() + 1);
        };
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(
            __u48_label,
            __u48_shortcut,
            "u48.fixture.crates.openapp-platform-services.tests.misc_1.airtight_menu.rs:194",
            __u48_sink,
        )
    };

    // The constructor must NOT have invoked the closure.
    assert_eq!(
        fired.get(),
        0,
        "MenuItem::action must NOT call on_select at construction time"
    );

    // Destructure the stored callback and invoke it — exactly what the NSMenu
    // backend does on click. A hard-coded `|| {}` stub leaves the cell at 0.
    assert!(item.activate());
    assert!(item.activate());
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        fired.get(),
        2,
        "the retained event subscription must be the caller's closure — invoking it \
         twice must bump the captured Cell to 2; a dropped/stubbed callback \
         leaves it at 0"
    );
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=clone-share-witness; mechanism=cloning a MenuDef shares the Action's Rc<dyn Fn()> (one closure, both clones fire the same Cell)
#[test]
fn cloned_menudef_shares_the_same_action_callback() {
    let fired: Rc<Cell<u32>> = Rc::new(Cell::new(0));
    let fired_in = Rc::clone(&fired);
    let def = MenuDef::new(
        "Edit",
        vec![{
            let __u48_label = "Undo";
            let __u48_shortcut = None;
            let __u48_callback = move || {
                fired_in.set(fired_in.get() + 1);
            };
            let __u48_sink = openapp_signals::Event::new();
            __u48_sink.listen(move |_| __u48_callback());
            MenuItem::item(
                __u48_label,
                __u48_shortcut,
                "u48.fixture.crates.openapp-platform-services.tests.misc_1.airtight_menu.rs:230",
                __u48_sink,
            )
        }],
    );
    // Clone is cheap (Rc refcount bump) — the cloned callback is the SAME Rc.
    let cloned = def.clone();

    assert!(def.items[0].activate());
    assert!(cloned.items[0].activate());
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        fired.get(),
        2,
        "the clone shares the original's typed event; firing both must reach \
         the one captured Cell"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Debug impls — hand-written for MenuItem (every arm) + MenuDef.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=derive-witness; mechanism=MenuItem::Action Debug renders label/shortcut/enabled and ELIDES the callback as <Rc<dyn Fn>>
#[test]
fn debug_action_renders_fields_and_elides_callback() {
    let item = MenuItem::item(
        "New",
        None,
        "u48.fixture.crates.openapp-platform-services.tests.misc_1.airtight_menu.rs:264",
        openapp_signals::Event::new(),
    );
    let dbg = format!("{item:?}");
    assert!(
        dbg.contains("Action"),
        "Action Debug must name the variant: {dbg}"
    );
    assert!(
        dbg.contains("\"New\""),
        "Action Debug must show the label: {dbg}"
    );
    assert!(
        dbg.contains("enabled: true"),
        "Action Debug must show enabled: {dbg}"
    );
    assert!(
        dbg.contains("id: ActionId("),
        "Was: elided a callback. Action Debug must show its stable identity: {dbg}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=derive-witness; mechanism=MenuItem::Separator Debug renders the bare variant name
#[test]
fn debug_separator_renders_bare_name() {
    assert_eq!(format!("{:?}", MenuItem::separator()), "Separator");
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=derive-witness; mechanism=MenuItem::Disabled Debug renders the label field
#[test]
fn debug_disabled_renders_label() {
    let dbg = format!("{:?}", MenuItem::disabled("Header"));
    assert!(
        dbg.contains("Disabled"),
        "Disabled Debug must name the variant: {dbg}"
    );
    assert!(
        dbg.contains("\"Header\""),
        "Disabled Debug must show the label: {dbg}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=derive-witness; mechanism=MenuItem::Submenu Debug is a debug_tuple wrapping the inner MenuDef Debug
#[test]
fn debug_submenu_wraps_inner_menudef() {
    let item = MenuItem::submenu(MenuDef::new("File", vec![MenuItem::separator()]));
    let dbg = format!("{item:?}");
    assert!(
        dbg.contains("Submenu"),
        "Submenu Debug must name the variant: {dbg}"
    );
    assert!(
        dbg.contains("MenuDef"),
        "Submenu Debug must nest the MenuDef: {dbg}"
    );
    assert!(
        dbg.contains("\"File\""),
        "Submenu Debug must show the inner label: {dbg}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=derive-witness; mechanism=MenuDef Debug renders label + the items vector (each item's Debug)
#[test]
fn debug_menudef_renders_label_and_items() {
    let def = MenuDef::new(
        "App",
        vec![MenuItem::disabled("Recent"), MenuItem::separator()],
    );
    let dbg = format!("{def:?}");
    assert!(
        dbg.contains("MenuDef"),
        "MenuDef Debug must name the struct: {dbg}"
    );
    assert!(
        dbg.contains("\"App\""),
        "MenuDef Debug must show the label: {dbg}"
    );
    assert!(
        dbg.contains("Disabled"),
        "MenuDef Debug must render its items: {dbg}"
    );
    assert!(
        dbg.contains("Separator"),
        "MenuDef Debug must render its items: {dbg}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=derive-witness; mechanism=MenuDef::fmt WRITES into the formatter — the output is non-empty and structured (a `-> Ok(())` no-write stub yields the empty string)
// KILLS menu.rs:117 `<Debug for MenuDef>::fmt -> Ok(Default::default())` (the
// no-write mutant returns Ok without ever touching the formatter → empty
// output). This asserts the rendered string is non-empty AND carries the
// struct-shaped `MenuDef { ` prefix the real debug_struct path emits, both of
// which the empty-output mutant fails.
#[test]
fn debug_menudef_writes_nonempty_structured_output() {
    let def = MenuDef::new("File", vec![MenuItem::separator()]);
    let dbg = format!("{def:?}");
    assert!(
        !dbg.is_empty(),
        "MenuDef::fmt must WRITE to the formatter — a no-write stub yields \"\""
    );
    assert!(
        dbg.starts_with("MenuDef {"),
        "MenuDef Debug must emit the debug_struct prefix `MenuDef {{`: {dbg}"
    );
    assert!(
        dbg.contains("label:") && dbg.contains("items:"),
        "MenuDef Debug must name both struct fields: {dbg}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Clone — deep nested submenu trees survive structurally.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=derive-witness; mechanism=cloning a nested MenuDef (submenu of submenu) preserves every label/variant at every depth
#[test]
fn clone_preserves_deep_nested_submenu_structure() {
    let original = MenuDef::new(
        "Root",
        vec![
            MenuItem::submenu(MenuDef::new(
                "File",
                vec![
                    MenuItem::item("New", None, "u48.fixture.crates.openapp-platform-services.tests.misc_1.airtight_menu.rs:386", openapp_signals::Event::new()),
                    MenuItem::separator(),
                    MenuItem::submenu(MenuDef::new(
                        "Open Recent",
                        vec![MenuItem::disabled("(none)")],
                    )),
                ],
            )),
            MenuItem::disabled("Spacer"),
        ],
    );
    let cloned = original.clone();

    assert_eq!(cloned.label.peek(), "Root");
    assert_eq!(cloned.items.len(), 2);

    // Depth 1: File submenu.
    let file = match &cloned.items[0] {
        MenuItem::Submenu(d) => d,
        other => panic!("items[0] must be Submenu(File); got {other:?}"),
    };
    assert_eq!(file.label.peek(), "File");
    assert_eq!(file.items.len(), 3);
    assert!(matches!(file.items[0], MenuItem::Action { .. }));
    assert!(matches!(file.items[1], MenuItem::Separator));

    // Depth 2: Open Recent submenu inside File.
    let recent = match &file.items[2] {
        MenuItem::Submenu(d) => d,
        other => panic!("File.items[2] must be Submenu(Open Recent); got {other:?}"),
    };
    assert_eq!(recent.label.peek(), "Open Recent");
    match &recent.items[0] {
        MenuItem::Disabled { label, .. } => assert_eq!(label.peek(), "(none)"),
        other => panic!("deepest item must be Disabled((none)); got {other:?}"),
    }

    // Depth 1 sibling.
    assert!(matches!(cloned.items[1], MenuItem::Disabled { .. }));
}

// ═══════════════════════════════════════════════════════════════════════════
// MenuDef::new — empty items vector + Into<String> from owned String.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=constructor-witness; mechanism=MenuDef::new accepts an owned String label and an empty items vec (no auto-hide)
#[test]
fn menudef_new_accepts_owned_string_and_empty_items() {
    let label: String = String::from("Window");
    let def = MenuDef::new(label, Vec::new());
    assert_eq!(def.label.peek(), "Window");
    assert!(
        def.items.is_empty(),
        "empty items vec is preserved (no auto-hide)"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// MockMenuBackend — Default / new / Debug / empty-log initial state.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=derive-witness; mechanism=MockMenuBackend::default and ::new both yield empty op-logs; Debug renders the struct name
#[test]
fn mock_backend_default_and_new_start_empty() {
    let via_new = MockMenuBackend::new();
    let via_default = MockMenuBackend::default();
    assert!(via_new.app_global_invocations().is_empty());
    assert!(via_new.per_window_invocations().is_empty());
    assert!(via_default.app_global_invocations().is_empty());
    assert!(via_default.per_window_invocations().is_empty());

    let dbg = format!("{via_new:?}");
    assert!(
        dbg.contains("MockMenuBackend"),
        "MockMenuBackend Debug must name the struct: {dbg}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=mechanism-witness; mechanism=calling MenuBackend::set_app_global / set_per_window directly on the mock records into the two distinct op-logs in order
#[test]
fn mock_backend_trait_methods_record_into_distinct_logs() {
    let mock = MockMenuBackend::new();
    let def_a = MenuDef::new("A", vec![]);
    let def_b = MenuDef::new("B", vec![]);

    // Drive the trait surface directly (no policy involved) — both methods
    // return Ok(()) and push into their own log.
    mock.set_app_global(&def_a).expect("set_app_global Ok");
    mock.set_per_window(WindowId::MAIN, &def_b)
        .expect("set_per_window Ok");

    assert_eq!(mock.app_global_invocations(), vec!["A".to_string()]);
    assert_eq!(
        mock.per_window_invocations(),
        vec![(WindowId::MAIN, "B".to_string())],
        "set_per_window records the (WindowId, label) pair"
    );
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=mechanism-witness; mechanism=set_per_window keyed by two distinct WindowIds records both pairs with their own ids
#[test]
fn mock_backend_per_window_keeps_distinct_window_ids() {
    let mock = MockMenuBackend::new();
    let w2 = h1_second_window();
    mock.set_per_window(WindowId::MAIN, &MenuDef::new("main", vec![]))
        .expect("ok");
    mock.set_per_window(w2, &MenuDef::new("second", vec![]))
        .expect("ok");

    assert_eq!(
        mock.per_window_invocations(),
        vec![
            (WindowId::MAIN, "main".to_string()),
            (w2, "second".to_string()),
        ],
        "each set_per_window must record its OWN WindowId, in call order"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// set_menu_bar_via_backend — the routing arms NOT covered by existing tests.
//
// Existing tests cover: (Native, None) → set_app_global. This file covers
// the Drawn per-window arm, the Native-drops-window
// arm, and the catch-all error arm (Drawn + None).
// All of these hold H1_POLICY_LOCK + reset the policy cell.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=dispatch-routing-witness; mechanism=Drawn + Some(window) routes set_menu_bar_via_backend to MenuBackend::set_per_window (NOT app_global)
#[test]
fn via_backend_platform_native_some_routes_to_per_window() {
    let _g = H1_POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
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
    // Implicit default is Drawn; assert it WITHOUT a set call so the
    // current_policy() default branch is exercised.
    let mock = MockMenuBackend::new();
    let def = MenuDef::new("PN", vec![]);
    set_menu_bar_via_backend(&mock, Some(WindowId::MAIN), &def)
        .expect("Drawn + Some(window) must dispatch Ok");

    assert_eq!(
        mock.per_window_invocations(),
        vec![(WindowId::MAIN, "PN".to_string())],
        "Drawn + Some(window) routes to set_per_window"
    );
    assert!(
        mock.app_global_invocations().is_empty(),
        "Drawn must NOT touch set_app_global"
    );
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

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=behavioral-witness; mechanism=Windows-port Wave 2 (svc-06) — off macOS `set_menu_bar` under Native registers the def into the in-canvas registry (degrades to the drawn bar) instead of returning MenuPolicyUnsupported
#[cfg(not(target_os = "macos"))]
#[test]
fn app_global_off_macos_degrades_to_registry() {
    let _g = H1_POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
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
    set_menu_policy(MenuPolicy::Native).expect("first set is Ok");

    let def = MenuDef::new("File", vec![]);
    set_menu_bar(WindowId::MAIN, &def)
        .expect("Native off macOS must degrade to the drawn bar, not error");
    assert!(
        registry::has_menu_bar(WindowId::MAIN),
        "the degraded install populates the in-canvas registry (the MenuBar widget's source)"
    );
    assert_eq!(
        registry::get_menu_bar(WindowId::MAIN).map(|d| d.label.peek()),
        Some("File".to_string())
    );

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

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=dispatch-routing-witness; mechanism=Native + Some(window) routes to set_app_global and DROPS the Some(window) (the `(Native, _)` arm)
#[test]
fn via_backend_app_global_some_drops_window_and_routes_app_global() {
    let _g = H1_POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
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
    set_menu_policy(MenuPolicy::Native).expect("first set is Ok");

    let mock = MockMenuBackend::new();
    set_menu_bar_via_backend(&mock, Some(WindowId::MAIN), &MenuDef::new("AG", vec![]))
        .expect("Native dispatch must succeed even with Some(window)");

    assert_eq!(
        mock.app_global_invocations(),
        vec!["AG".to_string()],
        "the `(Native, _)` arm matches regardless of the window — app_global fires"
    );
    assert!(
        mock.per_window_invocations().is_empty(),
        "the Some(window) is DROPPED under Native"
    );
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

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=negative-path-witness; mechanism=Drawn + None hits the catch-all → Unsupported{menu-bar-without-window}; no backend method fires
#[test]
fn via_backend_platform_native_none_is_unsupported() {
    let _g = H1_POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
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
    // implicit Drawn default.
    let mock = MockMenuBackend::new();
    let r = set_menu_bar_via_backend(&mock, None, &MenuDef::new("X", vec![]));
    assert!(
        matches!(
            r,
            Err(PlatformError::Unsupported {
                capability: "menu-bar-without-window",
                ..
            })
        ),
        "Drawn + None has no per-window target → Unsupported; got {r:?}"
    );
    assert!(
        mock.app_global_invocations().is_empty() && mock.per_window_invocations().is_empty(),
        "the error arm must NOT call any backend method"
    );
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

// ═══════════════════════════════════════════════════════════════════════════
// set_menu_bar (PRODUCTION) — the Drawn arm registers into the
// per-window registry. The band-aid-immune observable is the registry entry
// read back through registry::get_menu_bar, NOT the Ok(()) return value.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=production-consequence-witness; mechanism=set_menu_bar under Drawn registers the def into the per-window registry (read back via get_menu_bar)
#[test]
fn set_menu_bar_platform_native_registers_into_registry() {
    let _g = H1_POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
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

    // implicit Drawn default — DRIVE production set_menu_bar.
    let def = MenuDef::new(
        "App",
        vec![
            MenuItem::item(
                "New",
                None,
                "u48.fixture.crates.openapp-platform-services.tests.misc_1.airtight_menu.rs:674",
                openapp_signals::Event::new(),
            ),
            MenuItem::separator(),
        ],
    );
    set_menu_bar(WindowId::MAIN, &def).expect("Drawn set_menu_bar must be Ok");

    // The load-bearing observable: the def is now readable from the registry
    // for that window. A set_menu_bar that returned Ok but registered nothing
    // leaves get_menu_bar at None → this fails.
    let read = registry::get_menu_bar(WindowId::MAIN)
        .expect("Drawn set_menu_bar must register the def into the registry");
    assert_eq!(read.label.peek(), "App");
    assert_eq!(read.items.len(), 2);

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

// ═══════════════════════════════════════════════════════════════════════════
// registry — full surface: replace-existing, multi-window isolation,
// miss → None, clear-then-miss, clear_all_for_test.
// (Existing tests cover only register → get → clear roundtrip for MAIN.)
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=mechanism-witness; mechanism=register_menu_bar twice for the same window REPLACES the prior entry (insert overwrites)
#[test]
fn registry_register_replaces_existing_entry() {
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
    let win = WindowId::MAIN;
    registry::register_menu_bar(win, MenuDef::new("First", vec![]));
    registry::register_menu_bar(win, MenuDef::new("Second", vec![MenuItem::separator()]));

    let read = registry::get_menu_bar(win).expect("entry present");
    assert_eq!(
        read.label.peek(),
        "Second",
        "second register must REPLACE the first"
    );
    assert_eq!(read.items.len(), 1);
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
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=mechanism-witness; mechanism=two distinct windows hold independent registry entries; clearing one leaves the other intact
#[test]
fn registry_isolates_distinct_windows() {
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
    let w1 = WindowId::MAIN;
    let w2 = h1_second_window();
    registry::register_menu_bar(w1, MenuDef::new("W1", vec![]));
    registry::register_menu_bar(w2, MenuDef::new("W2", vec![]));

    assert_eq!(
        registry::get_menu_bar(w1).expect("w1 present").label.peek(),
        "W1"
    );
    assert_eq!(
        registry::get_menu_bar(w2).expect("w2 present").label.peek(),
        "W2"
    );

    // Clearing w1 must NOT disturb w2.
    registry::clear_menu_bar(w1);
    assert!(registry::get_menu_bar(w1).is_none(), "w1 cleared");
    assert_eq!(
        registry::get_menu_bar(w2)
            .expect("w2 still present")
            .label
            .peek(),
        "W2",
        "clearing w1 must leave w2 intact"
    );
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
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=miss-path-witness; mechanism=get_menu_bar on an unregistered window returns None
#[test]
fn registry_get_unregistered_window_is_none() {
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
    assert!(
        registry::get_menu_bar(h1_second_window()).is_none(),
        "an unregistered window must read back None"
    );
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=mechanism-witness; mechanism=clear_menu_bar on an absent window is a harmless no-op (remove of a missing key)
#[test]
fn registry_clear_absent_window_is_noop() {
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
    // Removing a key that was never inserted must not panic and must leave the
    // registry empty.
    registry::clear_menu_bar(h1_second_window());
    assert!(registry::get_menu_bar(h1_second_window()).is_none());
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=mechanism-witness; mechanism=clear_all_for_test empties EVERY window entry at once
#[test]
fn registry_clear_all_empties_every_entry() {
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
    let w1 = WindowId::MAIN;
    let w2 = h1_second_window();
    registry::register_menu_bar(w1, MenuDef::new("A", vec![]));
    registry::register_menu_bar(w2, MenuDef::new("B", vec![]));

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
    assert!(
        registry::get_menu_bar(w1).is_none(),
        "clear_all must drop w1"
    );
    assert!(
        registry::get_menu_bar(w2).is_none(),
        "clear_all must drop w2"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// MenuPolicy reset semantics — reset_menu_policy_for_test re-opens the cell so
// a DIFFERENT policy can be installed afterward (proving the reset clears the
// frozen value, not just no-ops). Complements the existing freeze tests.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=test-support-mechanism-witness; mechanism=reset_menu_policy_for_test re-opens the frozen cell so a previously-conflicting policy now installs Ok
#[test]
fn reset_menu_policy_reopens_the_cell_for_a_new_policy() {
    let _g = H1_POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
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
    set_menu_policy(MenuPolicy::Native).expect("first install Ok");

    // Without a reset, Native -> Drawn would conflict-error.
    assert!(
        set_menu_policy(MenuPolicy::Drawn).is_err(),
        "a conflicting policy must error while Native is frozen"
    );

    // Reset re-opens the cell; the previously-conflicting policy now installs.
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
    assert!(
        set_menu_policy(MenuPolicy::Drawn).is_ok(),
        "after reset, the cell is None again and Drawn installs Ok"
    );

    // And it actually GOVERNS dispatch now (consequence, not just is_ok):
    // Drawn + Some(window) routes to set_per_window.
    let mock = MockMenuBackend::new();
    set_menu_bar_via_backend(&mock, Some(WindowId::MAIN), &MenuDef::new("Z", vec![]))
        .expect("dispatch Ok");
    assert_eq!(
        mock.per_window_invocations(),
        vec![(WindowId::MAIN, "Z".to_string())],
        "the freshly-installed Drawn policy must govern dispatch"
    );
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

// ═══════════════════════════════════════════════════════════════════════════
// platform_tag — the `backend` field of the window-less menu-bar refusal, and
// the payload of a conflicting set_menu_policy call.
//
// These tests pin the EXACT payloads: the live OS tag `platform_tag()` emits
// (a mutant returning `"xyzzy"` / `""` fails), and the requested + committed
// policies a MenuPolicyConflict carries.
// ═══════════════════════════════════════════════════════════════════════════

/// The live OS tag `platform_tag()` must emit on THIS host ("macos" on a Mac,
/// "linux" / "windows" elsewhere). Spelled out per host, not derived, so the
/// empty-string and "xyzzy" mutants still fail everywhere (linux-port lsvc-01).
const HOST_TAG: &str = if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(target_os = "windows") {
    "windows"
} else if cfg!(target_os = "linux") {
    "linux"
} else {
    "other"
};

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=error-payload-witness; mechanism=set_menu_policy CONFLICT error carries the requested and the committed policy
#[test]
fn set_menu_policy_conflict_error_carries_both_policies() {
    let _g = H1_POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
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
    set_menu_policy(MenuPolicy::Drawn).expect("first install Ok");

    // Conflicting second call → a conflict naming both policies.
    let err = set_menu_policy(MenuPolicy::Native)
        .expect_err("a conflicting policy must error while Drawn is frozen");
    assert_eq!(
        err.requested,
        MenuPolicy::Native,
        "the rejected policy is the conflicting one"
    );
    assert_eq!(
        err.committed,
        MenuPolicy::Drawn,
        "the committed policy stays in force"
    );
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

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=error-payload-witness; mechanism=the window-less menu-bar refusal carries platform_tag() == the live OS tag ("macos" on a Mac)
// KILLS `platform_tag -> "xyzzy"`: the Drawn + None arm of set_menu_bar_via_backend
// builds its `backend` field from `platform_tag()`. Asserting the exact live tag
// (`HOST_TAG`) fails the "xyzzy" mutant.
#[test]
fn windowless_menu_bar_refusal_carries_live_platform_tag() {
    let _g = H1_POLICY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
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
    set_menu_policy(MenuPolicy::Drawn).expect("first install Ok");

    let err = set_menu_bar_via_backend(&MockMenuBackend::new(), None, &MenuDef::new("X", vec![]))
        .expect_err("Drawn + no window has no target");
    match err {
        PlatformError::Unsupported {
            capability,
            backend,
        } => {
            assert_eq!(capability, "menu-bar-without-window");
            assert_eq!(
                backend, HOST_TAG,
                "platform_tag() must emit the live OS tag, not a mutated \
                 literal; got {backend:?}"
            );
        }
        other => panic!("expected Unsupported; got {other:?}"),
    }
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
