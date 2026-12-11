//! Cross-window isolation (P2 #5) — `action_palette`'s registry
//! projection effect is OWNED by the widget, not parked app-lifetime.
//!
//! Pre-fix every `action_palette()` call pushed its projection
//! `root_effect`'s handle into the append-only thread-local
//! `PROJECTION_KEEPERS` — no removal path, effect homed in the
//! never-disposed default scope. A closed window's palette projection
//! kept re-running (every gate/visibility flip from surviving windows)
//! and writing its orphaned items signal forever; the keeper grew
//! monotonically per open/close cycle.
//!
//! Fix: `action_palette` routes through `action_palette_items_keyed`
//! and stores the `EffectHandle` on the `CommandPalette` itself —
//! dropping the palette (its window's arena teardown) disposes the
//! effect. w3-01 item 5 then DELETED the keeper and the unkeyed
//! `action_palette_items` escape hatch: the keyed entry point is the only
//! one, so the leak has no source left (the source arm below).

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_platform_services::{register_action, ActionDef};
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widgets::{action_palette, action_palette_items_keyed};

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=xwin-action-palette-projection-effect-dies-with-the-widget
#[test]
fn projection_effect_is_widget_owned_and_dies_on_drop() {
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
        register_action(ActionDef::new("xwin.demo", "Demo Action"));
        let scope = SignalScope::new();
        scope.run(|| {
            // Two windows' palettes: each OWNS its projection effect, so
            // dropping the palette disposes it (pre-fix each call parked one
            // app-lifetime keeper entry that nothing could dispose).
            let visible_a = Signal::new(false);
            let visible_b = Signal::new(false);
            let pal_a = action_palette(visible_a);
            let pal_b = action_palette(visible_b);
            let with_palettes = SignalRuntime::effect_count();

            // Live arm (the keyed seam action_palette rides): while the
            // handle is HELD the projection snapshots on open.
            let visible_c = Signal::new(false);
            let items_c = action_palette_items_keyed(visible_c.clone());
            // A plain signal clone: it reads the last rows after `items_c` drops.
            let rows_c = (*items_c).clone();
            visible_c.set(true);
            SignalRuntime::flush();
            assert_eq!(
                items_c.peek().len(),
                1,
                "a held projection handle keeps the effect live"
            );

            // Death arm: DROP the handle — the effect is disposed, so a
            // registry change + re-open no longer re-snapshots (pre-fix
            // the keeper-parked effect re-ran forever).
            drop(items_c);
            register_action(ActionDef::new("xwin.demo2", "Second Action"));
            visible_c.set(false);
            SignalRuntime::flush();
            visible_c.set(true);
            SignalRuntime::flush();
            assert_eq!(
                rows_c.peek().len(),
                1,
                "a dropped projection handle must dispose the effect — \
                 the re-open would have snapshotted 2 actions if it were \
                 still alive"
            );

            // Dropping both palettes disposes at least their two projection
            // effects (the rest of a palette's effects are owned by the
            // enclosing scope). Pre-fix the two keeper entries kept the
            // projections alive for the whole thread.
            drop(pal_a);
            drop(pal_b);
            SignalRuntime::flush();
            let after_drop = SignalRuntime::effect_count();
            assert!(
                after_drop + 2 <= with_palettes,
                "dropping two palettes must dispose their two projection \
                 effects: live effects went {with_palettes} → {after_drop}. \
                 Nothing parks a projection app-lifetime any more (w3-01 \
                 item 5 deleted the keeper)"
            );
        });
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

/// **w3-01 item 5 — no `openapp-widgets` source parks an `EffectHandle` in a
/// grow-only thread-local.**
///
/// A `pub fn` that parks its effect in a keeper the caller cannot reach leaks
/// by construction: every call adds one effect that nothing disposes, it keeps
/// re-running for the life of the thread, and it writes a signal whose reader
/// may be long gone (the cross-window defect above). An effect's lifetime
/// belongs to a handle the caller owns — `action_palette_items_keyed`.
///
/// Source-presence (AP#15): the scan is comment-blind over PRODUCTION lines.
///
/// # DO NOT delete / `#[ignore]` / weaken.
#[test]
fn no_widget_source_parks_an_effect_handle_in_a_thread_local_keeper() {
    let mut offenders: Vec<String> = Vec::new();
    for rel in crate::scan::all_source_files() {
        let text = std::fs::read_to_string(crate::scan::widgets_src().join(&rel))
            .unwrap_or_else(|e| panic!("read {rel}: {e}"));
        let lines = crate::scan::production_lines(&text);
        // A `thread_local!` block, up to its closing brace: does its body name
        // `EffectHandle`? (The handle is the only thing whose parking leaks an
        // effect; a thread-local holding anything else is not this defect.)
        let mut depth = 0usize;
        let mut start = 0usize;
        let mut body = String::new();
        for (number, code) in &lines {
            if depth == 0 {
                if !code.contains("thread_local!") {
                    continue;
                }
                start = *number;
                body.clear();
            }
            body.push_str(code);
            depth += code.matches('{').count();
            depth = depth.saturating_sub(code.matches('}').count());
            if depth == 0 && !body.is_empty() {
                if body.contains("EffectHandle") {
                    offenders.push(format!("{rel}:{start}"));
                }
                body.clear();
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} thread-local effect keeper(s) — an effect parked here outlives every \
         caller and nothing can dispose it (w3-01 item 5): {}. Hand the \
         `EffectHandle` to the caller instead (`action_palette_items_keyed`).",
        offenders.len(),
        offenders.join(", ")
    );
}
