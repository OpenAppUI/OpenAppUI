//! P4.11 — `CommandPalette<I>` widget behavior tests.
//!
//! Covers the four core mechanisms the inline `mod tests` body would
//! have exercised (moved here because libtest workers spawn per-test
//! threads and `openapp-signals`'s thread-affinity assert requires
//! routing through the singleton worker at
//! `crates/openapp-widgets/tests/common/mod.rs::on_main`):
//!
//! 1. D4 BINDING structural witness — the inner widget is a
//!    `Popup<PaletteBody<I>>` with `dismiss_on_escape = true` and
//!    `dismiss_on_outside_click = true`.
//! 2. Typing into the query signal narrows the filtered set via
//!    `PaletteBody::recompute_filtered` (the `rank::rank` consumer).
//! 3. ArrowDown / ArrowUp moves `selected_index` with clamp at the
//!    NAVIGABLE max (`min(filtered.len(), max_results) - 1`) / `0`.
//!    §30 semantics: rows beyond the paint viewport scroll into view
//!    (highlight-into-view), so the clamp extent is the RESULT cap —
//!    the scrolling upgrade of the former bug-#1 visible-window clamp
//!    (symmetric with the combobox bug #10 ArrowDown clamp).
//! 4. `dispatch_select` fires `on_select(I)` BY VALUE (§30), then
//!    closes (visible → false) and clears the query.
//!
//! The PLAN §8.5 #57 V-22 painted-pixel + behavioral E2E lives at
//! `tests/phase4_command_palette_e2e.rs`. This file is the
//! per-mechanism unit-level companion.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    EventCtx, EventResult, InterceptionStack, PaintCtx, Renderable, Runtime, Widget,
};
use openapp_widgets::CommandPalette;
use proptest::prelude::*;

/// Drive a single `UiEvent` through `PaletteBody`'s real
/// `Widget::handle` arm by constructing a test `EventCtx` via the
/// `#[doc(hidden)] pub` 4-arg `EventCtx::new` (the legacy constructor
/// used by `openapp-widget`'s own integration tests). This exercises the
/// PRODUCTION ArrowDown/ArrowUp/Escape arms at command_palette.rs:
/// 667-685 instead of re-implementing their arithmetic in the test body.
fn dispatch_to_body<I: Clone + Send + 'static>(
    palette: &CommandPalette<I>,
    event: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    palette.body().handle(&mut ctx, event)
}

/// Minimal arena-insertable leaf used as the popup's stack-bookkeeping
/// widget id when mounting the palette popup on a `Runtime`.
struct EmptyLeaf;
impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

/// Multi-item fixture for the past-the-visible-window clamp witnesses
/// (bug #1). Each `ManyCmd(n)` has a distinct numeric label so the
/// empty-query filtered set is the identity `0..count` (no fuzzy
/// scoring, no tie collapse) — making `selected_index == item index`
/// and keeping the painted window `take(max_visible_rows)` exact.
#[derive(Clone)]
struct ManyCmd {
    label_owned: String,
}
impl ManyCmd {
    fn vec(count: usize) -> Vec<ManyCmd> {
        (0..count)
            .map(|n| ManyCmd {
                // Fixed-width so no label sorts before another by length;
                // empty query bypasses scoring anyway (identity order).
                label_owned: format!("Command {n:03}"),
            })
            .collect()
    }
}
impl std::fmt::Display for ManyCmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label_owned)
    }
}

#[derive(Clone)]
enum TestCmd {
    Add,
    Quit,
}
impl TestCmd {
    fn label(&self) -> &'static str {
        match self {
            Self::Add => "Add Todo",
            Self::Quit => "Quit",
        }
    }
}
impl std::fmt::Display for TestCmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

// SEAM-TEST-TAXONOMY: cell=D4 × L8; kind=mechanism-witness; mechanism=CommandPalette::new constructs Popup<PaletteBody<I>> with dismiss_on_escape=true + dismiss_on_outside_click=true per D4 BINDING — structural witness
#[test]
fn command_palette_wraps_in_popup_with_dismiss_policies() {
    common::on_main(|| {
        // Card CP-command-palette-embed-textfield: the mounted popup drains a
        // real `TextField`, which allocates its `Caret` from the text-model
        // registry at `insert_dyn` — install the factory before `push_popup`.
        openapp_text::caret::install_default_text_model_registry_factory();
        let items: Signal<Vec<TestCmd>> = Signal::new(vec![TestCmd::Add, TestCmd::Quit]);
        let visible = Signal::new(true);
        let palette = CommandPalette::new(visible.clone()).items(items);

        // Secondary STRUCTURAL pin — the mountable popup's dismiss bits
        // carry the card spec's contract values. (phase7.3-popup-arena-
        // migration: the template popup is gone; the dismiss policy now
        // lives on the popup `__into_popup_for_test` builds — the SAME popup
        // `reconcile_mount` pushes on open — so the pin reads the built popup
        // below, after it is minted.)

        // ── D4 BINDING load-bearing witness (ARCH §3.11 L1416/L1494) ──
        //
        // The Popup<W> wrapper must be the LOAD-BEARING dismiss
        // primitive: an Escape that flows through the runtime's
        // popup-stack dispatch arm (the real Popup dismiss path) must
        // drive the palette closed. Parallel popup/dismiss
        // implementations are FORBIDDEN.
        //
        // Mount the palette's popup on a real Runtime, open it, and
        // dispatch Escape at the RUNTIME level (not by calling
        // PaletteBody::handle directly — that bespoke arm is exactly
        // what this guard must NOT depend on). The runtime's
        // popup-stack arm consumes the Escape via `dismiss_topmost_popup`
        // and fires the popup's `on_dismiss` callback.
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(EmptyLeaf) as Box<dyn Widget>);
        runtime.set_root(root_id);

        // PU-6: mount the palette's REAL inner popup on the live route. The
        // deleted `__p4_3_mount` hook drove the palette's BORROWED popup; the
        // production `push_popup<W>` wrapper consumes the popup BY VALUE, so we
        // consume the palette to hand off its owned `Popup<PaletteBody<I>>`
        // (whose `PaletteBody` shares the `visible` signal captured above). The
        // wrapper does the arena insert + focus-scope push itself and returns
        // the `PopupId`.
        visible.set(true);
        let popup = palette.__into_popup_for_test();
        // Structural pin (moved off the deleted template popup): the
        // mountable popup carries the card's dismiss-policy contract.
        assert!(popup.dismiss_on_escape);
        assert!(popup.dismiss_on_outside_click);
        let popup_id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "palette popup mounted on the runtime popup stack"
        );

        let esc = {
            let __w606_input_0 = Key::Escape;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        };
        let result = runtime.dispatch_event(&esc);

        // The Popup primitive handled the Escape via the popup-stack arm.
        assert_eq!(
            result,
            EventResult::Handled,
            "Escape consumed by the runtime popup-stack arm"
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "the Popup primitive dismissed (popup_stack_depth 1 -> 0) — \
             the dismiss flows through Popup, not a bespoke surface"
        );

        // D4 BINDING consequence: dismissing THROUGH the Popup must close
        // the palette. If `visible` is still true after a runtime-level
        // Escape, the palette's real close path is a PARALLEL bespoke
        // arm (PaletteBody::handle's Escape, command_palette.rs:649-661)
        // and the Popup's dismiss callback is dead config — exactly the
        // parallel-implementation D4 BINDING forbids.
        assert!(
            // `visible` is the same `Signal<bool>` cell the palette (and its
            // `PaletteBody`) share; read it directly since the palette was
            // consumed to hand off its owned popup for the live-route mount.
            !visible.peek(),
            "D4 BINDING: an Escape dismissed through the Popup primitive \
             (runtime popup-stack arm) must drive the palette's `visible` \
             signal to false. If this is still true, CommandPalette's \
             dismissal does NOT flow through Popup — it relies on a \
             parallel bespoke PaletteBody::handle Escape arm \
             (command_palette.rs:658), and the Popup's on_dismiss \
             callback (command_palette.rs:218, a no-op closure) \
             is dead config. Parallel popup/dismiss implementations are \
             FORBIDDEN per ARCH §3.11 D4 BINDING."
        );

        // No trailing unmount (PU-6): the Esc dispatch above already dismissed
        // the popup via the canonical teardown (depth 1→0) — an explicit
        // trailing dismiss would double-pop. `popup_id` is bound only to
        // document what was mounted.
        let _ = popup_id;
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=PaletteBody::recompute_filtered narrows results when query is set via rank scoring consultation
#[test]
fn typing_narrows_filtered_set() {
    common::on_main(|| {
        let items: Signal<Vec<TestCmd>> = Signal::new(vec![TestCmd::Add, TestCmd::Quit]);
        let visible = Signal::new(true);
        let palette = CommandPalette::new(visible).items(items);
        // Initial filtered set: identity (empty query).
        assert_eq!(palette.filtered_for_test().len(), 2);

        // Advance selected_index to the LAST index (1) BEFORE narrowing,
        // so the re-clamp half of the invariant is exercised. The
        // original test left selected_index at 0, where the re-clamp
        // (0.min(0) == 0) is a no-op and dropping it would be invisible.
        palette.set_selected_index_for_test(Some(1));
        assert_eq!(palette.cursor_signal().peek(), Some(1));

        // Type 'q' — should narrow to Quit only (Add Todo has no 'q').
        palette.set_query_for_test(String::from("q"));
        let filtered = palette.filtered_for_test();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0], 1); // Quit index

        // Re-clamp witness (command_palette.rs:406-412): after narrowing
        // to a single-element filtered set, recompute_filtered must
        // re-clamp the stale selected_index (was 1) into the new range
        // -> 1.min(len-1) = 1.min(0) = 0. If the re-clamp is dropped,
        // selected_index stays 1 (out of range) and this fails RED.
        assert_eq!(
            palette.cursor_signal().peek(),
            Some(0),
            "re-clamp: a stale selected_index (1) must be clamped into \
             the shrunk filtered range (len 1 -> max index 0). Dropping \
             the re-clamp at command_palette.rs:409-411 leaves it at 1."
        );

        // A no-match query clears selection: there is no row zero to select.
        palette.set_selected_index_for_test(Some(0)); // single item -> index 0 is the max
        palette.set_query_for_test(String::from("zzzznomatch"));
        assert_eq!(palette.filtered_for_test().len(), 0);
        assert_eq!(
            palette.cursor_signal().peek(),
            None,
            "empty results must have no selected row"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=PaletteBody KeyDown ArrowDown advances selected_index then clamps at min(filtered.len(), max_visible_rows)-1 (the VISIBLE window, never the full filtered count — bug #1); ArrowUp uses saturating_sub
#[test]
fn arrow_keys_move_selection() {
    common::on_main(|| {
        let items: Signal<Vec<TestCmd>> = Signal::new(vec![TestCmd::Add, TestCmd::Quit]);
        let visible = Signal::new(true);
        let palette = CommandPalette::new(visible).items(items);
        palette.filtered_for_test(); // prime (2 visible items)
        let sel = palette.cursor_signal();
        assert_eq!(sel.peek(), Some(0));

        // Drive the REAL PaletteBody::handle ArrowDown/ArrowUp arms
        // (command_palette.rs:667-685) — NOT a re-implementation of the
        // formula in the test body. The production arm CLAMPS at the
        // VISIBLE-window max `min(len, max_visible_rows) - 1` (here
        // min(2, 10) - 1 == 1 == len - 1, since the filtered set fits the
        // window); if it wrapped `(cur+1)%len` (FindBar semantics) the
        // second ArrowDown below would land on 0 and fail RED. The
        // dedicated past-window clamp (bug #1) is exercised by
        // `arrow_down_clamps_at_visible_window_not_full_filtered` below.
        assert_eq!(
            dispatch_to_body(&palette, &{
                let __w606_input_0 = Key::ArrowDown;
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
        assert_eq!(sel.peek(), Some(1), "ArrowDown: 0 -> 1");

        // Second ArrowDown CLAMPS at len-1 (does NOT wrap to 0). This is
        // the deliberate inverse of FindBar wrap semantics (ARCH §9.9
        // contrast). Under a `(cur+1)%len` perturbation this would be 0.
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
        assert_eq!(
            sel.peek(),
            Some(1),
            "second ArrowDown CLAMPS at len-1=1 (palette clamps where \
             FindBar wraps); a `(cur+1)%len` wrap would yield 0 -> RED"
        );

        // ArrowUp uses saturating_sub.
        dispatch_to_body(&palette, &{
            let __w606_input_0 = Key::ArrowUp;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(sel.peek(), Some(0), "ArrowUp: 1 -> 0");

        // Second ArrowUp saturates at 0.
        dispatch_to_body(&palette, &{
            let __w606_input_0 = Key::ArrowUp;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(sel.peek(), Some(0), "ArrowUp saturates at 0 (no underflow)");

        // Empty-results guard (command_palette.rs:670 `if len > 0`):
        // narrow to a no-match query so filtered.len()==0, then dispatch
        // ArrowDown. The `len > 0` guard must prevent `(0+1).min(0-1)`
        // (usize underflow panic in debug). selected_index is unchanged.
        palette.set_query_for_test(String::from("zzzznomatch"));
        assert_eq!(
            palette.filtered_for_test().len(),
            0,
            "no-match query empties the filtered set"
        );
        let before = palette.cursor_signal().peek();
        assert_eq!(before, None, "empty results clear selection");
        let r = dispatch_to_body(&palette, &{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            r,
            EventResult::Handled,
            "ArrowDown on empty set is still Handled (no panic)"
        );
        assert_eq!(
            palette.cursor_signal().peek(),
            before,
            "ArrowDown on an empty filtered set must NOT move selection \
             (the `len > 0` guard at command_palette.rs:670 prevents \
             min(len-1) from underflowing when len==0)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Bug #1 (§30-upgraded) — ArrowDown must clamp at `min(filtered.len(),
// max_results) - 1`, never the full filtered count. Under the §30
// scrolling results viewport every navigable row is REACHABLE (the
// highlight scrolls into view), but rows past the `max_results` cap are
// never painted, so a highlight walked past the cap would strand
// keyboard users exactly as the pre-scroll bug #1 did. Mirrors the
// SHIPPED combobox bug #10 ArrowDown clamp + recompute re-clamp.
// ─────────────────────────────────────────────────────────────────────────

/// Helper: build a visible palette over `count` distinct items with the
/// given `max_visible_rows`, primed so `filtered` is the identity set.
fn many_palette(count: usize, max_visible_rows: usize) -> CommandPalette<ManyCmd> {
    let items: Signal<Vec<ManyCmd>> = Signal::new(ManyCmd::vec(count));
    let visible = Signal::new(true);
    let palette = CommandPalette::new(visible)
        .items(items)
        .max_results(max_visible_rows);
    // Empty query → identity filtered set of length `count`.
    let filtered = palette.filtered_for_test();
    assert_eq!(
        filtered.len(),
        count,
        "empty-query filtered set must be the identity (length == item count)"
    );
    for (i, &idx) in filtered.iter().enumerate() {
        assert_eq!(idx, i, "identity order: filtered[{i}] must equal {i}");
    }
    palette
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=PaletteBody KeyDown ArrowDown clamps selected_index at min(filtered.len(), max_visible_rows)-1 — the PAINTED window, NOT the full filtered count (bug #1, symmetric with combobox bug #10). 25 items, window 10: 20 ArrowDowns must NOT escape index 9.
#[test]
fn arrow_down_clamps_at_visible_window_not_full_filtered() {
    common::on_main(|| {
        const COUNT: usize = 25;
        const WINDOW: usize = 10;
        let palette = many_palette(COUNT, WINDOW);
        let sel = palette.cursor_signal();
        assert_eq!(sel.peek(), Some(0), "fresh palette starts at index 0");

        // Press ArrowDown 20× — far past both the window edge (9) and the
        // count of distinct in-window rows. The selection must NEVER
        // exceed the painted window's last index (WINDOW - 1 == 9), and
        // it must ALWAYS remain inside the painted `take(WINDOW)` set.
        for press in 1..=20 {
            assert_eq!(
                dispatch_to_body(&palette, &{
                    let __w606_input_0 = Key::ArrowDown;
                    let key: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Handled,
                "ArrowDown #{press} handled"
            );
            let cur = sel.peek();
            // The painted set is `filtered.iter().take(max_visible_rows)`
            // (command_palette.rs:617); a selected_index >= WINDOW is not
            // among the painted `visual_idx`s, so its highlight is never
            // drawn (paint compares `visual_idx == sel`). The selection
            // must therefore stay strictly inside the window `[0, WINDOW)`
            // — equivalently `<= WINDOW - 1`, the last visible row index.
            assert!(
                cur.is_some_and(|index| index < WINDOW),
                "ArrowDown #{press}: selected_index {cur:?} walked PAST the \
                 painted window (last visible index {}, window [0, {})). \
                 The buggy clamp `(cur+1).min(len-1)` lets it reach {} \
                 (len-1); it must clamp at \
                 `min(len, max_visible_rows) - 1` == {} \
                 (command_palette.rs:699).",
                WINDOW - 1,
                WINDOW,
                COUNT - 1,
                WINDOW - 1
            );
        }

        // It must have actually advanced to the window edge (not stuck).
        assert_eq!(
            sel.peek(),
            Some(WINDOW - 1),
            "after 20 ArrowDowns the selection rests on the LAST visible \
             row (index {}), not the last filtered row (index {})",
            WINDOW - 1,
            COUNT - 1
        );

        // Enter must select a VISIBLE item: the item at the selected
        // (in-window) index — index 9 of the identity filtered set.
        let chosen: Rc<RefCell<Option<usize>>> = Rc::new(RefCell::new(None));
        let chosen_cb = chosen.clone();
        // Re-wire on_select on a fresh palette in the same state (builder
        // consumes self) to capture which item Enter fires.
        let items2: Signal<Vec<ManyCmd>> = Signal::new(ManyCmd::vec(COUNT));
        let visible2 = Signal::new(true);
        let palette2 = CommandPalette::new(visible2)
            .items(items2)
            .max_results(WINDOW);
        let _sub_palette2_activated = palette2.activated().subscribe(move |cmd: &ManyCmd| {
            // Parse the index back out of "Command NNN".
            let n: usize = cmd
                .label_owned
                .trim_start_matches("Command ")
                .parse()
                .unwrap();
            *chosen_cb.borrow_mut() = Some(n);
        });
        palette2.filtered_for_test();
        for _ in 0..20 {
            dispatch_to_body(&palette2, &{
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
            palette2.cursor_signal().peek(),
            Some(WINDOW - 1),
            "second palette also rests at the window edge"
        );
        assert_eq!(
            dispatch_to_body(&palette2, &{
                let __w606_input_0 = Key::Enter;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }),
            EventResult::Handled,
            "Enter handled"
        );
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        let fired = *chosen.borrow();
        assert_eq!(
            fired,
            Some(WINDOW - 1),
            "Enter must fire a VISIBLE (in-painted-window) item. Got item \
             {fired:?}; with the bug, walking to index {} fires off-screen \
             item {} which has no mouse fallback.",
            COUNT - 1,
            COUNT - 1
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=EDGE — when filtered.len() == max_visible_rows exactly, every row is painted so ArrowDown clamps at len-1 == max_visible_rows-1 (no behavioral change vs the old code; the two formulas coincide here).
#[test]
fn arrow_down_exactly_max_visible_rows_clamps_at_last_row() {
    common::on_main(|| {
        const N: usize = 8;
        let palette = many_palette(N, N); // count == window
        let sel = palette.cursor_signal();
        for _ in 0..20 {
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
            sel.peek(),
            Some(N - 1),
            "count == max_visible_rows: clamp at the last (fully painted) \
             row index {} — min(N, N) - 1",
            N - 1
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=EDGE — fewer items than max_visible_rows: the whole set is painted; ArrowDown clamps at filtered.len()-1 (unchanged), proving the fix is min() not a hard cap at max_visible_rows-1.
#[test]
fn arrow_down_fewer_than_max_clamps_at_filtered_len() {
    common::on_main(|| {
        const COUNT: usize = 3;
        const WINDOW: usize = 10;
        let palette = many_palette(COUNT, WINDOW);
        let sel = palette.cursor_signal();
        for _ in 0..20 {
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
            sel.peek(),
            Some(COUNT - 1),
            "fewer items than window: clamp at filtered.len()-1 ({}), NOT \
             at a hard max_visible_rows-1 ({}). The fix is \
             `min(len, max_visible_rows) - 1`, so with len < window the \
             clamp is len-1.",
            COUNT - 1,
            WINDOW - 1
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=EDGE — ArrowUp from the window edge walks back toward 0 (the top is unaffected by the visible-window clamp; ArrowUp uses saturating_sub and the top row is always painted). Confirms the fix is one-sided (ArrowDown only) and ArrowUp still saturates at 0.
#[test]
fn arrow_up_from_window_edge_returns_to_top() {
    common::on_main(|| {
        const COUNT: usize = 25;
        const WINDOW: usize = 10;
        let palette = many_palette(COUNT, WINDOW);
        let sel = palette.cursor_signal();
        // Walk to the window edge.
        for _ in 0..20 {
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
        assert_eq!(sel.peek(), Some(WINDOW - 1));
        // Walk all the way back up; never underflow, land on 0.
        for _ in 0..20 {
            dispatch_to_body(&palette, &{
                let __w606_input_0 = Key::ArrowUp;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            assert!(
                sel.peek().is_some_and(|index| index < WINDOW),
                "ArrowUp stays within the painted window"
            );
        }
        assert_eq!(sel.peek(), Some(0), "ArrowUp saturates at the top row (0)");
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=recompute_filtered re-clamp (command_palette.rs:433) — a stale selected_index left past the NEW visible window after the filtered set changes must be pulled back to `min(len, max_visible_rows) - 1`, not `len - 1`. Mirrors combobox bug #10 recompute re-clamp (combobox.rs:181-189).
#[test]
fn recompute_filtered_reclamps_to_visible_window() {
    common::on_main(|| {
        const WINDOW: usize = 10;
        // Start with a SMALL set (3 items) and a query that selects them
        // all, then force selected_index to a value that is valid for the
        // BIG set but past the window. We simulate the stale-index path by
        // driving the BIG set first, walking to the window edge, then
        // narrowing — the re-clamp must keep the index in-window.
        let items: Signal<Vec<ManyCmd>> = Signal::new(ManyCmd::vec(25));
        let visible = Signal::new(true);
        let palette = CommandPalette::new(visible)
            .items(items)
            .max_results(WINDOW);
        palette.filtered_for_test();
        // Directly set selected_index to a value past the window but valid
        // for the 25-item filtered set — emulating an arrival via any
        // path. recompute_filtered (called by filtered_for_test) must
        // re-clamp it into the visible window.
        palette.set_selected_index_for_test(Some(24));
        let filtered = palette.filtered_for_test();
        assert_eq!(filtered.len(), 25, "still 25 items (empty query)");
        assert_eq!(
            palette.cursor_signal().peek(),
            Some(WINDOW - 1),
            "recompute_filtered must re-clamp a stale selected_index (24) \
             that sits past the painted window down to the last VISIBLE \
             row index ({}). The buggy re-clamp `cur.min(len-1)` leaves it \
             at 24 (a never-painted row); the fix clamps to \
             `min(len, max_visible_rows) - 1` (command_palette.rs:433).",
            WINDOW - 1
        );
    });
}

proptest! {
    // SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=INVARIANT — for ANY (item_count, arrow_presses, max_visible_rows), after `arrow_presses` ArrowDowns the selected_index is ALWAYS <= min(item_count, max_visible_rows) - 1 (and >= 0). Proves the past-window clamp holds across the full parameter space, not just the 25/10 repro.
    #[test]
    fn prop_arrow_down_never_escapes_visible_window(
        item_count in 1_usize..40,
        arrow_presses in 0_usize..60,
        max_visible_rows in 1_usize..20,
    ) {
        common::on_main(move || {
            let palette = {
                let items: Signal<Vec<ManyCmd>> = Signal::new(ManyCmd::vec(item_count));
                let visible = Signal::new(true);
                let p = CommandPalette::new(visible).items(items).max_results(max_visible_rows);
                p.filtered_for_test();
                p
            };
            let sel = palette.cursor_signal();
            let visible_max = item_count.min(max_visible_rows).saturating_sub(1);
            for _ in 0..arrow_presses {
                dispatch_to_body(&palette, &{
    let __w606_input_0 = Key::ArrowDown; let key: Key = __w606_input_0;
    openapp_platform::input_recipe::KeyDown { key, modifiers: Modifiers::default(), repeat: false, }.build()
});
                let cur = sel.peek();
                prop_assert!(
                    cur.is_some_and(|index| index <= visible_max),
                    "selected_index {:?} escaped the visible window: \
                     count={}, max_visible={}, allowed max={}",
                    cur, item_count, max_visible_rows, visible_max
                );
            }
            // If we pressed enough times, we must have reached the edge.
            if arrow_presses >= visible_max {
                prop_assert_eq!(
                    sel.peek(), Some(visible_max),
                    "enough presses ({}) must land exactly on the window \
                     edge ({})", arrow_presses, visible_max
                );
            }
            Ok(())
        })?;
    }
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=PaletteBody::dispatch_select invokes on_select callback then sets visible=false and clears query — Enter contract
#[test]
fn enter_dispatches_callback_and_closes() {
    common::on_main(|| {
        let items: Signal<Vec<TestCmd>> = Signal::new(vec![TestCmd::Add, TestCmd::Quit]);
        let visible = Signal::new(true);
        let chosen: Rc<RefCell<Option<&'static str>>> = Rc::new(RefCell::new(None));
        let chosen_for_cb = chosen.clone();
        let palette = CommandPalette::new(visible).items(items);
        let _sub_palette_activated = palette.activated().subscribe(move |cmd: &TestCmd| {
            let label: &'static str = match cmd {
                TestCmd::Add => "Add",
                TestCmd::Quit => "Quit",
            };
            *chosen_for_cb.borrow_mut() = Some(label);
        });
        palette.filtered_for_test();
        // Dispatch select on selected_index=0 (Add).
        palette.body().__p4_11_dispatch_select_for_test();
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(*chosen.borrow(), Some("Add"));
        // Visibility flipped + query cleared.
        assert!(!palette.visible_signal().peek());
        assert!(palette.query_signal().peek().is_empty());
    });
}
