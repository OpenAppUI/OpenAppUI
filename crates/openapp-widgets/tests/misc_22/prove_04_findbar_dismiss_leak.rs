//! PROVE-IT — BUG #04 [P2] — `dismiss_find_bar` leaks the embedded
//! search/replace `TextField`s (arena slots + caret/text-model signals)
//! once per Cmd+F → Esc cycle.
//!
//! ## What this asserts (Style-A RED witness — pins the CORRECT post-fix
//! behavior)
//!
//! Drive the GENUINE realistic path: build a `Runtime` with a focusable
//! `TextField` document, then press **Cmd+F** (surface the find bar) and
//! **Esc** (dismiss it) `N = 20` times — exactly the keystrokes a real
//! app user produces. Sample `arena().len()` (the live arena slot count)
//! and `SignalRuntime::signal_count()` BEFORE the first surface and AFTER
//! every cycle. The correct, leak-free contract is: surfacing then
//! dismissing the find bar is **net-zero** on both columns — after N
//! full cycles the arena and signal-graph cardinalities return to the
//! pre-find-bar baseline (bounded; no per-cycle growth).
//!
//! ## Predicted origin/main (b2227b214) outcome — RED
//!
//! `Runtime::surface_find_bar` (`crates/openapp-widget/src/runtime.rs`
//! ~:9557) `insert_dyn`s the `FindBarBody` carrier, and its
//! `register_children` fires `FindBar::overlay_register_children`
//! (`crates/openapp-widgets/src/find_bar.rs:1227-1240`), which DRAINS
//! BOTH the embedded search AND replace `TextField`s into the arena as
//! two STANDALONE nodes via `insert_dyn` (no `parent_of` link back to the
//! body). `Runtime::dismiss_find_bar` (`runtime.rs:9776-9782`) removes
//! ONLY the body id: `self.arena.remove(popup_id.widget_id())`. And
//! `WidgetArena::remove` (`arena.rs:1521`) is NON-RECURSIVE — it prunes
//! the removed node from its *parent* via the `parent_of` reverse map but
//! never descends into the removed node's own descendants. The two
//! drained `TextField` slots therefore SURVIVE each dismiss, plus the
//! caret/text-model `Signal` cells each field's `insert_dyn`-fired
//! `register_text_model` minted. Net leak ≈ **+2 arena slots (and the
//! field signals) per Cmd+F → Esc cycle**, so after N=20 cycles the arena
//! has grown ~+40 above baseline and the post-cycle == baseline assertion
//! FAILS — RED for exactly the cited reason.
//!
//! ## Why this is NOT a tautology
//!
//! The assertion is the leak-free invariant (`after == before`), the
//! OPPOSITE of what buggy main produces; nothing here forces a failure.
//! The trigger is the real public Cmd+F / Esc event path through
//! `Runtime::dispatch_event` (the same arms a keyboard produces) — not a
//! direct call into the private `dismiss_find_bar` / the leaking
//! `arena.remove` line, and not a synthetic slot poke. If the framework
//! actually tore the embedded fields down on dismiss (the fix:
//! route the unmount through the recursive `remove_widget` /
//! `children()`-walking teardown instead of the bare `arena.remove`),
//! this test would PASS — which is precisely why a GREEN here is real
//! evidence the bug is gone, and a RED here is real evidence it is
//! present. The baseline is captured live (not a magic constant), so the
//! test self-calibrates to the harness's own widget count.
//!
//! ## Honesty / EXONERATION clause
//!
//! If, on a realistic surface+dismiss cycle, the arena slot count DOES
//! return to baseline (e.g. a teardown path this analysis missed already
//! reclaims the drained fields), this test GOES GREEN and the bug is
//! EXONERATED — a real and valuable finding, not a test failure to be
//! patched around.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

// ── `on_main` single-worker serializer ───────────────────────────────────────
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`,
// a `debug_assert_eq` keyed to the FIRST thread that touches it). Running the
// whole body — `Runtime` construction, every `dispatch_event`, AND the
// `SignalRuntime::signal_count()` reads — on ONE dedicated worker thread keeps
// every signal touch single-threaded so the thread-affinity flake
// (task_7cb0d392, shared across this crate's soak witnesses) cannot fire. This
// is the canonical template from `behav_p5_3_for_each_churn_no_leak.rs`.

use openapp_widgets_testkit::on_main;

// ── Harness (mirrors seam_p3_5_10_findbar_cmd_f_toggle_close.rs) ──────────────

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Build a `Runtime` whose root is a focusable document `TextField` — the
/// realistic "a window with text in it" an app presents Cmd+F over.
fn make_runtime_with_text_field(window_id: WindowId, content: &str) -> Runtime {
    install_defaults();
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(Size {
        width: 200.0,
        height: 30.0,
    });
    runtime
}

/// `N` surface+dismiss cycles. Buggy main grows the arena ~+2 slots/cycle;
/// 20 makes the leak ~+40 (huge relative to baseline), so a near-miss
/// off-by-one cannot accidentally mask it.
const CYCLES: usize = 20;

// ─────────────────────────────────────────────────────────────────────────────
// THE WITNESS — arena slot count is the deterministic +2/cycle column.
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn prove_04_cmd_f_then_esc_cycles_do_not_leak_arena_slots() {
    on_main(|| {
        let window_id = WindowId::from_raw(NonZeroU64::new(0x0004_0401).expect("nz"));
        let mut rt = make_runtime_with_text_field(window_id, "hello world hello");

        // Baseline = the steady state with NO find bar surfaced (live,
        // self-calibrating — NOT a magic constant).
        assert!(
            rt.find_bar_mut().is_none(),
            "precondition: no find bar surfaced before the first Cmd+F"
        );
        let baseline_arena = rt.arena().len();

        for cycle in 0..CYCLES {
            // Cmd+F → surface the find bar (drains the embedded search +
            // replace TextFields into the arena as standalone nodes).
            let _ = rt.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("f".to_string()),
                    modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert!(
                rt.find_bar_mut().is_some(),
                "cycle {cycle}: Cmd+F must surface the find bar (the realistic trigger)"
            );

            // Esc → dismiss. On buggy main this removes ONLY the body id;
            // the two drained TextField slots leak.
            let _ = rt.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Escape,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert!(
                rt.find_bar_mut().is_none(),
                "cycle {cycle}: Esc must dismiss the find bar (the realistic trigger)"
            );
        }

        // CORRECT post-fix contract: surface+dismiss is net-zero on the
        // arena. Buggy origin/main has grown ~+2 slots/cycle (~+40 here),
        // so this equality FAILS RED for the cited non-recursive-remove
        // reason. The fix (recursive teardown of the body's drained
        // children on dismiss) returns it to baseline → GREEN.
        let after_arena = rt.arena().len();
        assert_eq!(
            after_arena,
            baseline_arena,
            "BUG #04: {CYCLES} Cmd+F→Esc cycles leaked {leaked} arena slots \
             (baseline {baseline_arena}, after {after_arena}). \
             `dismiss_find_bar` removes only the FindBarBody id via the \
             non-recursive `arena.remove`, orphaning the embedded search + \
             replace TextField slots drained by `overlay_register_children` \
             (~2 per cycle). Expected net-zero: surface+dismiss must reclaim \
             every node it mounted.",
            leaked = after_arena.saturating_sub(baseline_arena),
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// CORROBORATING WITNESS — the signal-graph column. Each drained TextField's
// `insert_dyn` fires `register_text_model`, minting caret/text-model Signal
// cells; the leaked field slots never tear those down, so signal_count grows
// per cycle too. Asserted separately (and second) so an arena-only fix that
// missed the signal sidecar would still be caught here.
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn prove_04_cmd_f_then_esc_cycles_do_not_leak_field_signals() {
    on_main(|| {
        let window_id = WindowId::from_raw(NonZeroU64::new(0x0004_0402).expect("nz"));
        let mut rt = make_runtime_with_text_field(window_id, "hello world hello");

        assert!(rt.find_bar_mut().is_none(), "precondition: no find bar yet");
        // The command registry's revision and the menu membership signal are
        // thread-lifetime cells, minted on their first use (the first find-bar
        // surface registers commands). Mint them before the baseline: the leak
        // this test pins is per cycle, not that one-time pair.
        let _ = openapp_platform_services::registered_actions();
        let _ = rt.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let _ = rt.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert!(rt.find_bar_mut().is_none(), "warm-up cycle dismissed");
        SignalRuntime::drain_graveyard();
        let baseline_signals = SignalRuntime::signal_count();

        for cycle in 0..CYCLES {
            let _ = rt.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("f".to_string()),
                    modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            assert!(
                rt.find_bar_mut().is_some(),
                "cycle {cycle}: Cmd+F must surface the find bar"
            );
            let _ = rt.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Escape,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert!(
                rt.find_bar_mut().is_none(),
                "cycle {cycle}: Esc must dismiss the find bar"
            );
        }

        // V2: last-handle reclaim is DEFERRED to the graveyard drain (flush
        // end); this event-only loop never runs a frame flush, so drain
        // deterministically before the count read. The net-zero assertion —
        // the leak this test pins — is unchanged.
        SignalRuntime::drain_graveyard();
        let after_signals = SignalRuntime::signal_count();
        assert_eq!(
            after_signals,
            baseline_signals,
            "BUG #04: {CYCLES} Cmd+F→Esc cycles leaked {leaked} signal cells \
             (baseline {baseline_signals}, after {after_signals}). The drained \
             search/replace TextFields' caret/text-model Signals are never torn \
             down because their arena slots are orphaned by the non-recursive \
             dismiss removal. Expected net-zero.",
            leaked = after_signals.saturating_sub(baseline_signals),
        );
    });
}
