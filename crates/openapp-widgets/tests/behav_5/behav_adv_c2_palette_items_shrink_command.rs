//! Adversarial-conformance Card **C** — Filtering-popup highlight-index
//! safety (CommandPalette arm).
//!
//! # Condition class C2 — MID-INTERACTION model mutation
//!
//! The palette is open with a LIVE `selected_index` walked to the last
//! result row; the caller's bound `items` `Signal<Vec<I>>` is then
//! mutated OUT OF BAND (shrunk shorter than the highlight, or reordered)
//! while the popup is up. WIDGETS.md §30 makes `items` REACTIVE ("Items
//! are REACTIVE … re-evaluated on every query/write"), so this is a
//! sanctioned runtime event, not misuse.
//!
//! # Oracle (documented behavior, band-aid-immune)
//!
//! The clamp contract is documented at
//! `crates/openapp-widgets/src/command_palette.rs`:
//!   - `recompute_filtered` (run by `Renderable::layout`, the live per-frame
//!     path, AND by `filtered_for_test`) "clamp[s] selected_index into the
//!     NAVIGABLE window — `min(filtered.len(), max_results)`";
//!   - `select_visual` fires `on_select` with "a BY-VALUE clone of the item
//!     at `filtered[visual_idx]`" and is a "No-op when the index is out of
//!     the filtered range".
//!
//! So after an items shrink + a frame (layout == `recompute_filtered`):
//!   1. `selected_index` is CLAMPED in-bounds (`<= navigable_len()-1`);
//!   2. Enter fires `on_select` for the item now AT that clamped row — a
//!      RENDERED, correct item (never a never-rendered / OOB item);
//!   3. no `get().unwrap()` / OOB panic (the guarded `.get()` funnel).
//!
//! Observables are band-aid-immune: `selected_index_signal().peek()`, the
//! captured `on_select` payload, and (adversarial no-frame arm) the
//! ABSENCE of a fired callback. No-crash alone is NOT the oracle.
//!
//! Faithful-pipeline note: `filtered_for_test()` calls the SAME
//! `recompute_filtered` the wrapper's `Renderable::layout` runs every frame
//! (the template body is laid out by the wrapper, which subscribes `items`
//! — so a caller write to `items` marks the wrapper layout-dirty and the
//! clamp runs before the next Enter). Driving `filtered_for_test()` between
//! the `items.set` and the Enter therefore models "a frame rendered", which
//! is exactly what the live runtime does.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform::{Key, Modifiers, UiEvent as PlatformUiEvent};
// Synthetic events here enter recipient Widget::handle directly.
type UiEvent<S = openapp_geo::space::Committed> = PlatformUiEvent<S>;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::CommandPalette;

/// Distinct-labelled command so the empty-query filtered set is the
/// identity `0..n` (no fuzzy tie-collapse) and `selected_index == item
/// index`.
#[derive(Clone, PartialEq, Debug)]
struct Cmd {
    tag: String,
}
impl Cmd {
    fn set(tags: &[&str]) -> Vec<Cmd> {
        tags.iter().map(|t| Cmd { tag: (*t).into() }).collect()
    }
}
impl std::fmt::Display for Cmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.tag)
    }
}

/// Drive one `UiEvent` through the REAL `PaletteBody::handle` arm (the
/// production ArrowDown / Enter path), mirroring
/// `command_palette_widget_behavior.rs::dispatch_to_body`.
fn dispatch_to_body(palette: &CommandPalette<Cmd>, event: &UiEvent) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    palette.body().handle(&mut ctx, event)
}

// ─────────────────────────────────────────────────────────────────────────
// CELL 1 — items shrink SHORTER than the highlight, faithful pipeline.
// Oracle: selected_index clamps in-bounds; Enter fires on_select for the
// (rendered, correct) item now at the clamped row; no OOB.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn command_palette_items_shrink_clamps_and_enter_selects_rendered_item() {
    common::on_main(|| {
        let items: Signal<Vec<Cmd>> = Signal::new(Cmd::set(&["a", "b", "c", "d", "e"]));
        let visible = Signal::new(true);
        let captured: Rc<RefCell<Option<Cmd>>> = Rc::new(RefCell::new(None));
        let cap = captured.clone();
        let palette = CommandPalette::new(visible).items(items.clone());
        let _sub_palette_activated = palette
            .activated()
            .subscribe(move |c: &Cmd| *cap.borrow_mut() = Some(c.clone()));

        // Prime + walk the highlight to the LAST row (index 4).
        assert_eq!(palette.filtered_for_test().len(), 5);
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
            Some(4),
            "highlight walked to the last (5th) row"
        );

        // ── ADVERSITY: shrink the bound items to 2 rows while open. ──
        items.set(Cmd::set(&["a", "b"]));

        // A frame renders: the wrapper lays out the template body, which runs
        // `recompute_filtered` (== `filtered_for_test`) and clamps the stale
        // highlight into the NEW navigable window.
        let filtered = palette.filtered_for_test();
        assert_eq!(filtered.len(), 2, "items shrank to 2 rows");
        let sel = palette.cursor_signal().peek();
        assert!(
            sel.is_some_and(|index| index <= 1),
            "ORACLE (recompute_filtered clamp): a stale selected_index (4) \
             must clamp into the shrunk navigable window [0, 2) — got {sel:?}. \
             An unclamped index strands the highlight on a never-painted row \
             and makes Enter a dead no-op."
        );
        // The documented clamp is `cur.min(navigable-1)` == 4.min(1) == 1.
        assert_eq!(
            sel,
            Some(1),
            "clamp lands on the LAST navigable row (index 1), not 0 and not 4"
        );

        // Enter must select the RENDERED item at the clamped row (index 1 -> "b").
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
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            captured.borrow().as_ref(),
            Some(&Cmd { tag: "b".into() }),
            "ORACLE (select_visual): Enter fires on_select for the item now at \
             the clamped, rendered row (filtered[1] -> \"b\") — never a \
             never-rendered or OOB item."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CELL 2 — items REORDER (same length) under a highlight.
// Oracle: no doc mandates identity-preservation; the defensible coherent
// behavior is POSITIONAL — the highlight stays on its row index and Enter
// fires whatever item now occupies that row (which is exactly what paint
// renders on that row). Assert positional coherence + no OOB. NO_SPEC
// doctrine proposal: palette selection is positional, not identity-keyed.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn command_palette_items_reorder_keeps_positional_coherence() {
    common::on_main(|| {
        let items: Signal<Vec<Cmd>> = Signal::new(Cmd::set(&["a", "b", "c", "d", "e"]));
        let visible = Signal::new(true);
        let captured: Rc<RefCell<Option<Cmd>>> = Rc::new(RefCell::new(None));
        let cap = captured.clone();
        let palette = CommandPalette::new(visible).items(items.clone());
        let _sub_palette_activated = palette
            .activated()
            .subscribe(move |c: &Cmd| *cap.borrow_mut() = Some(c.clone()));

        palette.filtered_for_test();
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
        assert_eq!(palette.cursor_signal().peek(), Some(4));

        // ── ADVERSITY: reorder the items (reverse) — same length. ──
        items.set(Cmd::set(&["e", "d", "c", "b", "a"]));
        let filtered = palette.filtered_for_test();
        assert_eq!(filtered.len(), 5, "reorder preserves length");
        assert_eq!(
            palette.cursor_signal().peek(),
            Some(4),
            "same-length reorder leaves the highlight on its row (in-bounds, \
             no clamp needed)"
        );

        // The item now at the last row (position 4) is "a" (reversed).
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
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            captured.borrow().as_ref(),
            Some(&Cmd { tag: "a".into() }),
            "POSITIONAL coherence: Enter fires the item now occupying the \
             highlighted row (filtered[4] -> reversed[4] == \"a\"), matching \
             what paint renders on that row. No identity-tracking is \
             documented; positional is the defensible behavior."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CELL 3 — adversarial NO-FRAME arm: Enter arrives in the SAME synchronous
// step as the shrink, with no intervening layout/paint (no clamp).
// Oracle: the guarded `.get()` funnel MUST prevent any OOB panic AND must
// NOT fire on_select for a phantom (deleted) row. The de-facto no-frame
// behavior is a benign no-op Enter. This is the band-aid-immune proof that
// the crash-surface (`get().unwrap` OOB / wrong-item fire) is closed even
// when the layout clamp has not yet run.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn command_palette_items_shrink_no_frame_enter_is_guarded_noop() {
    common::on_main(|| {
        let items: Signal<Vec<Cmd>> = Signal::new(Cmd::set(&["a", "b", "c", "d", "e"]));
        let visible = Signal::new(true);
        let captured: Rc<RefCell<Option<Cmd>>> = Rc::new(RefCell::new(None));
        let cap = captured.clone();
        let palette = CommandPalette::new(visible).items(items.clone());
        let _sub_palette_activated = palette
            .activated()
            .subscribe(move |c: &Cmd| *cap.borrow_mut() = Some(c.clone()));

        palette.filtered_for_test();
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
        assert_eq!(palette.cursor_signal().peek(), Some(4));

        // ── ADVERSITY: shrink AND fire Enter with NO intervening frame. ──
        // (No `filtered_for_test()` / layout between — the clamp cannot run.)
        items.set(Cmd::set(&["a", "b"]));

        // The stale `selected_index` is still 4; the template body's cached
        // `filtered` is still the old [0..5]. Enter goes through the guarded
        // `select_visual` funnel: `items_snapshot.get(item_idx)` where
        // item_idx=4 is now out of the 2-item snapshot -> `None` -> no-op.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            dispatch_to_body(&palette, &{
                let __w606_input_0 = Key::Enter;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            })
        }));
        assert!(
            r.is_ok(),
            "no-frame Enter after a shrink must NOT panic (the `.get()` funnel \
             guards every index; `get().unwrap` OOB is the crash this closes)"
        );
        assert_eq!(r.unwrap(), EventResult::Handled);
        assert!(
            captured.borrow().is_none(),
            "no-frame Enter on a stale-high highlight must NOT fire on_select \
             for a phantom (deleted) row — the item at the stale filtered \
             index is out of the shrunk snapshot, so the funnel no-ops. \
             (Live, a frame always clamps first — see CELL 1.)"
        );
    });
}
