//! Adversarial-conformance Card **C** — Filtering-popup highlight-index
//! safety (ActionPalette arm).
//!
//! # Condition class C2 — MID-INTERACTION model mutation
//!
//! `action_palette(visible)` projects the action registry into a §30
//! `CommandPalette`. Its documented live-shrink trigger is an
//! `enabled_when` gate flip WHILE OPEN: `action_palette.rs` — "while OPEN,
//! whenever any listed action's `enabled_when` gate flips … the effect …
//! re-runs" and "Disabled actions are filtered out". So a gate flip is the
//! sanctioned path by which the item pool shrinks under a live
//! `selected_index`.
//!
//! # Oracle (documented behavior, band-aid-immune)
//!
//! After the highlight is walked to the last row and a listed action's
//! gate flips OFF (removing it from the pool), a rendered frame
//! (`recompute_filtered` clamp) must:
//!   1. CLAMP `selected_index` into the shrunk navigable window;
//!   2. make Enter fire `on_select` -> `run_action` for the RENDERED action
//!      now at that row — NEVER the removed action, never an OOB index.
//!
//! Observables are band-aid-immune: `selected_index_signal().peek()` and
//! per-action fire counters (the registered behaviors), which prove WHICH
//! action actually ran. No-crash alone is NOT the oracle.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_platform::{Key, Modifiers, UiEvent as PlatformUiEvent};
// Synthetic events here enter recipient Widget::handle directly.
type UiEvent<S = openapp_geo::space::Committed> = PlatformUiEvent<S>;
use openapp_platform_services::{register_action, ActionDef};
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::action_palette::{action_palette, CommandEntry};
use openapp_widgets::CommandPalette;

fn dispatch_to_body(palette: &CommandPalette<CommandEntry>, event: &UiEvent) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    palette.body().handle(&mut ctx, event)
}

// ─────────────────────────────────────────────────────────────────────────
// CELL — ActionPalette pool shrinks via a gate flip under a last-row
// highlight; Enter fires the RENDERED action, not the removed one.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn action_palette_gate_flip_shrink_clamps_and_enter_fires_rendered_action() {
    common::on_main(|| {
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

        // Per-action fire counters — the band-aid-immune observable (WHICH
        // registered behavior actually ran).
        let one_hits = Signal::new(0_i32);
        let two_hits = Signal::new(0_i32);
        let three_hits = Signal::new(0_i32);
        let gate = Signal::new(true);

        // Titles sort: "One" < "Three" < "Two".
        // V2 signals are owning handles (no `Copy`): each action closure takes
        // its own clone of the SAME counter cell, so the assertions below read
        // exactly what the invoked action bumped.
        let one_c = one_hits.clone();
        register_action(ActionDef::new("z.one", "One")).listen(move |_| one_c.update(|n| *n += 1));
        let two_c = two_hits.clone();
        register_action(ActionDef::new("z.two", "Two")).listen(move |_| two_c.update(|n| *n += 1));
        let three_c = three_hits.clone();
        register_action(ActionDef::new("z.three", "Three").enabled_when(gate.clone()))
            .listen(move |_| three_c.update(|n| *n += 1));

        let visible = Signal::new(false);
        let palette = action_palette(visible.clone());

        // OPEN -> snapshot enabled+sorted: [One, Three, Two] (gate on).
        visible.set(true);
        SignalRuntime::flush();
        let filtered = palette.filtered_for_test();
        assert_eq!(filtered.len(), 3, "gate on: 3 enabled actions listed");

        // Walk the highlight to the LAST row (index 2 == "Two").
        for _ in 0..10 {
            dispatch_to_body(&palette, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
        }
        assert_eq!(
            palette.cursor_signal().peek(),
            Some(2),
            "highlight rests on the last row (index 2)"
        );

        // ── ADVERSITY: flip the gate OFF -> "Three" leaves the pool. ──
        gate.set(false);
        SignalRuntime::flush();

        // A frame renders: recompute_filtered clamps the stale highlight.
        let filtered = palette.filtered_for_test();
        assert_eq!(
            filtered.len(),
            2,
            "gate off: pool shrank to 2 (One, Two), Three filtered out"
        );
        let sel = palette.cursor_signal().peek();
        assert_eq!(
            sel,
            Some(1),
            "ORACLE (recompute_filtered clamp): stale selected_index (2) \
             clamps into the shrunk window [0, 2) -> last navigable row 1"
        );

        // Enter fires on_select -> run_action for the RENDERED row (index 1).
        // Sorted [One, Two]: index 1 == "Two".
        assert_eq!(
            dispatch_to_body(&palette, &{
                let __w606_input_0 = Key::Enter;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }),
            EventResult::Handled
        );
        SignalRuntime::flush();
        assert_eq!(
            two_hits.peek(),
            1,
            "ORACLE: Enter fired the RENDERED action at the clamped row (\"Two\")"
        );
        assert_eq!(
            three_hits.peek(),
            0,
            "the REMOVED action (\"Three\", gated off) must NEVER be the one \
             Enter fires — no stale-index selection of a de-listed action"
        );
        assert_eq!(one_hits.peek(), 0, "only the highlighted row fired");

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
