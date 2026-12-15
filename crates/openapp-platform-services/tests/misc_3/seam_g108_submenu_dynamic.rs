//! **G108 — a reactive row source for a submenu (`MenuItem::submenu_dynamic`).**
//!
//! `MenuDef` rows are frozen at build time, so an "Open Recent" submenu could
//! not update live — the consumer (CoWriterOA) rebuilt the whole bar at
//! menu-open via a `thread_local` shared between the native bar and its
//! in-header File menu. G108 adds [`MenuItem::submenu_dynamic`], whose items
//! are carried by a `ReadSignal<Vec<MenuItem>>`; the native NSMenu path
//! re-materialises just that submenu's items when the signal changes (never the
//! whole bar).
//!
//! These are the STRUCTURAL (cross-platform) witnesses over the `MenuDef`
//! model + the accelerator surface; the live NSMenu item count following a
//! `set()` is pinned on the real AppKit main thread by
//! `tests/native_menu_macos_smoke.rs` (`native_submenu_item_count_follows_a_set`).

use std::cell::Cell;
use std::rc::Rc;

use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{guarded_effect, Signal, SignalRuntime};

/// A ⌘<c> accelerator on the concrete Command modifier.
fn cmd(c: &str) -> Shortcut {
    Shortcut::new(Modifiers::CMD, Key::Character(c.to_string()))
}

/// An enabled action row carrying `sc`.
fn action(label: &str, sc: Shortcut) -> MenuItem {
    MenuItem::item(
        label,
        Some(sc),
        "u48.fixture.crates.openapp-platform-services.tests.misc_3.seam_g108_submenu_dynamic.rs:30",
        openapp_signals::Event::new(),
    )
}

/// Read the CURRENT items of a dynamic submenu by reading its signal — this
/// subscribes the surrounding reactive scope, exactly as the native rebuild
/// effect does.
fn dyn_items(item: &MenuItem) -> Vec<MenuItem> {
    match item {
        MenuItem::SubmenuDynamic { items, .. } => items.get(),
        other => panic!("expected SubmenuDynamic, got {other:?}"),
    }
}

fn label_of(item: &MenuItem) -> Option<String> {
    match item {
        MenuItem::Action { label, .. } => Some(label.peek()),
        _ => None,
    }
}

/// Collect every `Action` shortcut in a slice of rows — the model-level
/// "accelerator registry" the witnesses assert against.
fn shortcuts_of(items: &[MenuItem]) -> Vec<Shortcut> {
    items
        .iter()
        .filter_map(|it| match it {
            MenuItem::Action {
                shortcut: Some(sc), ..
            } => Some(sc.clone()),
            _ => None,
        })
        .collect()
}

fn key_is(sc: &Shortcut, c: &str) -> bool {
    sc.key == Key::Character(c.to_string())
}

// SEAM-TEST-TAXONOMY: cell=G108 × L1; kind=mechanism-witness; mechanism=MenuItem::submenu_dynamic carries a ReadSignal<Vec<MenuItem>> whose current value the model reflects — item titles follow a set() on the source signal
#[test]
fn dynamic_submenu_titles_follow_the_signal() {
    // Vec<MenuItem> is !Send (Rc<dyn Fn> callbacks) → new_shared_payload.
    let sig =
        Signal::new_shared_payload(vec![action("a.txt", cmd("1")), action("b.txt", cmd("2"))]);
    let item = MenuItem::submenu_dynamic("Open Recent", sig.clone());

    let titles: Vec<String> = dyn_items(&item).iter().filter_map(label_of).collect();
    assert_eq!(titles, vec!["a.txt".to_string(), "b.txt".to_string()]);

    sig.set(vec![action("c.txt", cmd("3"))]);
    let titles: Vec<String> = dyn_items(&item).iter().filter_map(label_of).collect();
    assert_eq!(titles, vec!["c.txt".to_string()]);
}

// SEAM-TEST-TAXONOMY: cell=G108 × L1; kind=mechanism-witness; mechanism=an effect over the dynamic submenu's items re-fires ONCE per source set() and NOT once per frame (flush without a set) — the reactive contract the native NSMenu rebuild rides on
#[test]
fn dynamic_submenu_rebuild_fires_once_per_set_not_per_frame() {
    let sig = Signal::new_shared_payload(vec![action("a", cmd("1"))]);
    let item = MenuItem::submenu_dynamic("Open Recent", sig.clone());

    let count = Rc::new(Cell::new(0u32));
    let c2 = Rc::clone(&count);
    let item_for_effect = item.clone();
    // The native path subscribes exactly one effect over the items signal and
    // rebuilds the submenu on change. Model the same contract here with the
    // public accessor.
    let _handle = guarded_effect(move || {
        let _ = dyn_items(&item_for_effect); // items.get() → subscribes this effect
        c2.set(c2.get() + 1);
    });

    assert_eq!(count.get(), 1, "effect runs once at registration");

    // Frames with no set(): the effect must NOT re-run.
    SignalRuntime::flush();
    SignalRuntime::flush();
    assert_eq!(count.get(), 1, "no set → no rebuild across frames");

    sig.set(vec![action("b", cmd("2"))]);
    SignalRuntime::flush();
    assert_eq!(count.get(), 2, "exactly one rebuild per set()");

    sig.set(vec![action("c", cmd("3"))]);
    SignalRuntime::flush();
    assert_eq!(count.get(), 3, "and one more per further set()");

    // Keep the handle alive to end-of-test (dropping disposes the effect).
    drop(_handle);
}

// SEAM-TEST-TAXONOMY: cell=G108 × L1; kind=mechanism-witness; mechanism=a row dropped from the source signal drops its accelerator from the model's collected shortcut set — no stale accelerator after a rebuild
#[test]
fn removed_items_accelerators_are_gone_after_a_set() {
    let sig = Signal::new_shared_payload(vec![action("New", cmd("n")), action("Old", cmd("o"))]);
    let item = MenuItem::submenu_dynamic("File Recent", sig.clone());

    let before = shortcuts_of(&dyn_items(&item));
    assert!(before.iter().any(|s| key_is(s, "n")), "New/⌘N present");
    assert!(before.iter().any(|s| key_is(s, "o")), "Old/⌘O present");

    // Drop "Old" from the source.
    sig.set(vec![action("New", cmd("n"))]);
    let after = shortcuts_of(&dyn_items(&item));
    assert!(
        after.iter().any(|s| key_is(s, "n")),
        "kept ⌘N still present"
    );
    assert!(
        !after.iter().any(|s| key_is(s, "o")),
        "removed row's ⌘O accelerator is gone"
    );
}

// SEAM-TEST-TAXONOMY: cell=G108 × L1; kind=mechanism-witness; mechanism=submenu_dynamic is an interactive row (is_enabled == true) like the static Submenu, never a disabled/no-op target
#[test]
fn dynamic_submenu_is_an_enabled_interactive_row() {
    let sig = Signal::new_shared_payload(vec![action("x", cmd("x"))]);
    let item = MenuItem::submenu_dynamic("Open Recent", sig);
    assert!(item.is_enabled(), "a dynamic submenu is always interactive");
    assert!(!item.is_checked(), "a dynamic submenu carries no checkmark");
    // It nests inside a MenuDef like any other row.
    let def = MenuDef::new("File", vec![item]);
    assert_eq!(def.items.len(), 1);
}

// SEAM-TEST-TAXONOMY: cell=G108 × L4; kind=behavioural; mechanism=card w7-20 (D6) — a tray installed with a dynamic submenu re-applies its menu once per set() on the row source (the installed item's re-install effect follows the rows), never per frame; RED on 02b5d574f — the tray materialised an install-time snapshot
/// **Card `w7-20` (D6) — the tray leg.** The menu-bar leg above pins one
/// rebuild per `set()`; a tray's menu goes live through the SAME contract,
/// owned by the installed item (the `TrayHandle`'s re-install effect, card
/// `w5-164`): a `set()` on the row source re-applies the tray menu once, and a
/// frame without a `set()` re-applies nothing.
#[test]
fn a_tray_dynamic_submenu_follows_its_rows() {
    use openapp_platform_services::{MockTrayService, TrayConfig, TrayOp, TrayService};
    let sig = Signal::new_shared_payload(vec![action("a.txt", cmd("1"))]);
    let menu = MenuDef::new(
        "Tray",
        vec![MenuItem::submenu_dynamic("Open Recent", sig.clone())],
    );
    let tray = MockTrayService::new();
    let handle = tray
        .install(TrayConfig::new().with_menu(menu))
        .expect("mock install");
    let menu_applies = || {
        tray.handle()
            .ops()
            .iter()
            .filter(|op| matches!(op, TrayOp::Update(c) if c.menu.is_some()))
            .count()
    };

    let before = menu_applies();
    SignalRuntime::flush();
    SignalRuntime::flush();
    assert_eq!(
        menu_applies(),
        before,
        "no set → no tray re-apply across frames"
    );

    sig.set(vec![action("b.txt", cmd("2"))]);
    SignalRuntime::flush();
    assert_eq!(
        menu_applies(),
        before + 1,
        "w7-20 D6: a set() on a tray's dynamic-submenu rows must re-apply the tray menu \
         once (the installed item follows its rows) — the tray kept an install-time snapshot"
    );

    sig.set(vec![action("c.txt", cmd("3"))]);
    SignalRuntime::flush();
    assert_eq!(
        menu_applies(),
        before + 2,
        "and once more per further set()"
    );
    drop(handle);
}
