//! **Menu buildout Tier 3b — action-palette projection witnesses.**
//!
//! `action_palette_items_keyed(visible)` / `action_palette(visible)` project
//! the Tier-3a action registry into the §30 `CommandPalette`. Pinned
//! here:
//!
//! 1. OPEN snapshots the registry: enabled actions only, sorted by
//!    title (then id), with the shortcut glyphs in the row's `Display`
//!    text;
//! 2. while OPEN, an `enabled_when` flip re-snapshots live; while
//!    CLOSED, new registrations do NOT touch the items signal until
//!    the next open;
//! 3. the palette's matcher matches the action id as a keyword (typing
//!    "demo.p" finds "Ping"), and selecting a row fires the registered
//!    behavior through `run_action`.

#[allow(unused_imports)]
use crate::common;

use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_platform_services::{register_action, ActionDef};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widgets::action_palette::{action_palette, action_palette_items_keyed};

use crate::common::on_main;

fn cmd_shortcut(c: &str) -> Shortcut {
    Shortcut::new(
        Modifiers::NONE.with_cmd(true),
        Key::Character(c.to_string()),
    )
}

// SEAM-TEST-TAXONOMY: cell=D8×L4; kind=behavioral-witness; mechanism=opening the palette snapshots the registry (enabled-only, title-sorted, shortcut glyphs in Display); gate flips re-snapshot while open; closed-palette registrations defer to the next open
#[test]
fn open_snapshots_registry_and_reacts_to_gates() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        let gate = Signal::new(false);
        register_action(ActionDef::new("t.zeta", "Zeta"));
        register_action(ActionDef::new("t.alpha", "Alpha").shortcut(cmd_shortcut("a")));
        register_action(ActionDef::new("t.gated", "Gated").enabled_when(gate.clone()));

        let visible = Signal::new(false);
        // The projection effect lives as long as `items` (the ONE entry
        // point since w3-01 item 5 — nothing parks it app-lifetime).
        let items = action_palette_items_keyed(visible.clone());
        assert!(items.peek().is_empty(), "no snapshot before the first open");

        // OPEN → enabled-only, title-sorted snapshot.
        visible.set(true);
        SignalRuntime::flush();
        let snap = items.peek();
        assert_eq!(
            snap.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(),
            vec!["Alpha", "Zeta"],
            "open must snapshot ENABLED actions sorted by title"
        );
        // "Alpha   ⌘A" on macOS; the row carries the HOST rendering of the
        // chord (Shortcut `Display` is platform-aware since plat-08).
        assert_eq!(
            snap[0].to_string(),
            format!("Alpha   {}", cmd_shortcut("a")),
            "the row's Display text carries the shortcut glyphs"
        );
        assert_eq!(snap[1].to_string(), "Zeta");

        // Gate flip WHILE OPEN → live re-snapshot includes Gated.
        gate.set(true);
        SignalRuntime::flush();
        assert_eq!(
            items.peek().len(),
            3,
            "an enabled_when flip while open must re-snapshot"
        );

        // CLOSE, then register a new action: the items signal must NOT
        // move until the next open.
        visible.set(false);
        SignalRuntime::flush();
        let closed_len = items.peek().len();
        register_action(ActionDef::new("t.late", "Late"));
        SignalRuntime::flush();
        assert_eq!(
            items.peek().len(),
            closed_len,
            "closed-palette registrations defer to the next open"
        );
        visible.set(true);
        SignalRuntime::flush();
        assert_eq!(
            items.peek().len(),
            4,
            "the next open picks up registrations made while closed"
        );
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L4; kind=behavioral-witness; mechanism=the palette matcher matches the action id as a keyword and Enter-select fires the registered behavior via run_action
#[test]
fn matcher_matches_id_and_select_fires_run_action() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        let hits = Signal::new(0_i32);
        register_action(ActionDef::new("demo.ping", "Ping").shortcut(cmd_shortcut("p"))).listen({
            let hits = hits.clone();
            move |_| hits.update(|n| *n += 1)
        });

        let visible = Signal::new(false);
        let palette = action_palette(visible.clone());
        visible.set(true);
        SignalRuntime::flush();

        // Type an ID fragment — the custom matcher's keyword axis must
        // rank the row in (Display-text-only matching would miss it).
        palette.set_query_for_test("demo.p".to_string());
        SignalRuntime::flush();
        assert_eq!(
            palette.filtered_for_test(),
            vec![0],
            "typing an id fragment must match the action via the keyword axis"
        );

        // Enter-select fires the registered behavior (the seam lives on
        // the popup's PaletteBody, per command_palette_widget_behavior).
        palette.body().__p4_11_dispatch_select_for_test();
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            hits.peek(),
            1,
            "selecting the row must run_action the registration"
        );
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
    });
}
