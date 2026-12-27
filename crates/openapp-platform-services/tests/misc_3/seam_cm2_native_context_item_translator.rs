//! CM-2 acceptance witness — the `NativeContextItem` → `NSMenu` translator
//! seam (`crate::macos::context_menu`).
//!
//! ## is_red classification: `is_red = true` — greenfield "compile-then-behave".
//!
//! Before CM-2 lands, `openapp_platform_services::macos::context_menu` does
//! not exist: this file FAILS TO COMPILE (E0432 unresolved import of
//! `NativeContextItem`). CM-2 greens it by landing the module + the `pub`
//! seam type — NOT by editing this test. That unresolved-import compile
//! failure IS the RED-for-the-right-reason signal.
//!
//! ## Portable seam and native realization
//!
//! This witness constructs the portable four-field carrier (label, shortcut,
//! enabled, item), keeping canonical keyed row data. The literal and current
//! activation guard are checked from this external crate. Comment-stripped
//! source pins native autoenable suppression, the shared shortcut translator,
//! and DeferredKeyed target wiring through the one realizer. Real AppKit
//! selection is exercised by native_menu_macos_smoke on the actual main thread.
//!
//! ## AP#18 revert-replay.
//!
//! Deleting `src/macos/context_menu.rs` (+ its `pub mod context_menu;` line)
//! → the seam import here fails to resolve (RED). Removing any one of the
//! three source substrings → the corresponding source-presence assertion
//! fails (RED). Restore → GREEN.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertion.
//!
//! Registry: native-context-menu campaign card CM-2.

use std::fs;

use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_platform_services::NativeContextItem;

/// The shipped translator source, resolved relative to this crate's manifest
/// dir so the witness is location-independent.
fn context_menu_src() -> String {
    fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/macos/context_menu.rs"
    ))
    .expect("src/macos/context_menu.rs must be readable")
}

/// Observable 1 — the `NativeContextItem` seam type is nameable from an
/// external crate and constructible via a struct literal over its four public
/// fields. A private / field-renamed type breaks this at compile time.
#[test]
fn native_context_item_is_a_public_struct_literal_seam() {
    let item = NativeContextItem {
        label: "Copy".to_string(),
        shortcut: Some(Shortcut::new(
            Modifiers::CMD,
            Key::Character("C".to_string()),
        )),
        enabled: true,
        item: openapp_platform_services::MenuItem::item(
            "Copy",
            None,
            "test.native.copy",
            openapp_signals::Event::new(),
        ),
    };

    // The four public fields are readable (the widget layer flattens
    // ContextMenuEntry into exactly these).
    assert_eq!(item.label, "Copy");
    assert!(item.shortcut.is_some());
    assert!(item.enabled);
    // The canonical row is typed data and retains its activation guard.
    assert!(item.item.activate());
}

/// Observable 2 — the three load-bearing NSMenu-build behaviors are wired in
/// the production source (source-presence, because the NSMenu build needs the
/// AppKit main thread a `#[test]` worker does not have).
#[test]
fn translator_source_wires_the_three_load_bearing_behaviors() {
    // Card w7-20: comment lines dropped so PROSE (a `Was:` note naming the old
    // helper) cannot green a code-structure assertion.
    let lexed = openapp_test_source::walk::lex(&context_menu_src())
        .expect("source-presence input must lex");
    let src: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    let lexed = openapp_test_source::walk::lex(
        &fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/macos/menu_realize.rs"
        ))
        .expect("src/macos/menu_realize.rs must be readable"),
    )
    .expect("source-presence input must lex");
    let realizer: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");

    // (a) NSMenu autoenables items by default → the explicit per-item
    // setEnabled(bool) is only honored after setAutoenablesItems(false).
    assert!(
        src.contains("setAutoenablesItems(false)"),
        "the translator must call setAutoenablesItems(false) — NSMenu \
         autoenables items by default, which would override the per-item \
         setEnabled(bool) the `enabled` field carries."
    );

    // (b) shortcut → key-equivalent goes through the SHARED translation, not a
    // re-implementation. The one translation is `menu_spec::key_equivalent`,
    // reached through the spec builder's `with_shortcut`, and the realizer sets
    // the mask.
    assert!(
        src.contains(".with_shortcut(item.shortcut.as_ref())")
            && realizer.contains("setKeyEquivalentModifierMask(modifier_flags(spec.mask))"),
        "the translator must REUSE the shared shortcut → (bare key, modifier \
         mask) translation (menu_spec::key_equivalent via with_shortcut) and the \
         one realizer must always set the mask."
    );

    // (c) on_select → NSMenuItem action wired via the SHARED target-action
    // helper (the P4.8 Defect-A class: dropping the closure = click-inert).
    assert!(
        src.contains("NativeAction::DeferredKeyed(item.item.clone())")
            && realizer.contains("NativeAction::DeferredKeyed(item)")
            && realizer.contains("queue_native_context_item(item.clone(), window)")
            && realizer.contains("attach_target_action_to_nsmenuitem"),
        "the translator must wire typed activation via \
         menu_action_helper::attach_target_action_to_nsmenuitem — otherwise \
         the NSMenuItem is click-inert (P4.8 Defect A)."
    );
}
