//! Card `COMBOBOX-CLAMP` (bug #10) — the `Key::ArrowDown` arm of
//! `Combobox::handle` must clamp the highlight to the VISIBLE dropdown
//! window (`max_results`), not the FULL filtered count.
//!
//! BUG (combobox.rs ArrowDown arm, ~line 1037): the highlight advance
//! computes `(c + 1).min(len - 1)` where `len` is the FULL filtered
//! index count. But the body paints only the first `max_results`
//! filtered rows (`combobox.rs:300` `.take(max_results)`) and sizes the
//! popup to `indices.len().min(max_results)` with NO ScrollController.
//! So once the highlight advances past `max_results - 1`:
//!   * the highlighted row is NEVER RENDERED (no `row_bounds` entry — it
//!     is off the bottom of the un-scrollable popup),
//!   * the visible accent-bg highlight disappears entirely, and
//!   * `dispatch_enter` reads `indices.get(hi)` and fires `on_select`
//!     for a NEVER-RENDERED, UNCLICKABLE original index.
//!
//! `recompute_filtered`'s clamp (combobox.rs:176-182) has the same
//! defect: it clamps `cur >= len` against the full filtered `len`, so a
//! held highlight beyond the visible window survives a re-filter.
//!
//! These witnesses drive the PRODUCTION `Widget::handle` KeyDown
//! ArrowDown arm + the production `dispatch_enter` selection path (the
//! same helpers the §8.5 #35 freeform matrix uses). Harness mirrors
//! `combobox_arrowup_parity.rs::dispatch`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform::{Key, Modifiers};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::Combobox;

/// Six options that all match the empty query (no filter) — so the
/// filtered count is 6, comfortably larger than the `max_results = 3`
/// visible window the witnesses set.
fn opts6() -> Signal<Vec<String>> {
    Signal::new(vec![
        String::from("Row0"),
        String::from("Row1"),
        String::from("Row2"),
        String::from("Row3"),
        String::from("Row4"),
        String::from("Row5"),
    ])
}

const MAX_RESULTS: usize = 3;

/// Drive a real `Widget::handle` through a freshly-built
/// `EventCtx` — the production event-dispatch path. Mirrors
/// `combobox_arrowup_parity.rs::dispatch`.
fn dispatch<W: Widget + ?Sized>(widget: &W, event: &UiEvent) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    widget.handle(&mut ctx, event)
}

// WITNESS (a): the highlight must never advance past the LAST VISIBLE
// row. With 6 matches and `max_results = 3`, the rendered window is
// rows [0..3) so the deepest legal highlight is index `MAX_RESULTS - 1`
// (= 2). Pressing ArrowDown `MAX_RESULTS + 3` (= 6) times must leave the
// highlight clamped at 2, NOT walk off into the never-rendered tail
// (the buggy arm reaches index 5 = full `len - 1`).
#[test]
fn arrowdown_highlight_clamps_to_visible_window() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options = opts6();
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone())
            .max_results(MAX_RESULTS);
        let hi = combo.cursor_signal();

        // Sanity: all 6 options pass the empty query.
        assert_eq!(combo.filtered_for_test().len(), 6);

        // Card CB-combobox-embed-textfield: list nav lives on the mounted
        // `ComboboxBody` (pal-4 routes nav keys to the dropdown body). Drive the
        // shared-signal body — the production ArrowDown path.
        let mut body = combo.fresh_body_for_test();
        let size = common::solved_size(
            openapp_geo::BoxConstraints {
                min: openapp_geo::Size::default(),
                max: openapp_geo::Size {
                    width: 200.0,
                    height: 600.0,
                },
            },
            || combo.fresh_body_for_test(),
        );
        let _geometry = prepare_body(&mut body, size);
        for _ in 0..(MAX_RESULTS + 3) {
            let _ = dispatch(&body, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
        }

        let landed = hi.peek();
        assert_eq!(
            landed,
            Some(MAX_RESULTS - 1),
            "ArrowDown must clamp the highlight to the LAST VISIBLE row \
             (max_results - 1 = {}); the buggy arm clamps against the full \
             filtered len (5) and walks the highlight off the bottom of the \
             un-scrollable popup into a never-rendered row (landed at {:?})",
            MAX_RESULTS - 1,
            landed
        );
    });
}

// WITNESS (b): Enter after walking ArrowDown past the visible window
// must select a VISIBLE (rendered) option — i.e. one of the first
// `max_results` filtered rows. The buggy arm leaves the highlight at
// index 5, so `dispatch_enter` reads `indices.get(5)` and fires
// `on_select` for "Row5", which is NEVER PAINTED (it is off the bottom
// of the un-scrollable popup) and therefore UNCLICKABLE.
#[test]
fn enter_after_arrowdown_selects_a_visible_option() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options = opts6();

        // Capture the label `on_select` fires with.
        let picked: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let picked_w = picked.clone();

        let combo = Combobox::new(text)
            .options(options.clone())
            .option_label(|s: &String| s.clone())
            .max_results(MAX_RESULTS);
        let _sub_combo_selected = combo.selected().subscribe(move |s: &String| {
            *picked_w.borrow_mut() = Some(s.clone());
        });

        // The visible (rendered) window: the first `max_results` filtered
        // rows mapped back to their option labels. These are the ONLY
        // rows the body paints (combobox.rs:300 `.take(max_results)`) and
        // the ONLY rows that get a `row_bounds` entry — i.e. the only
        // options a user can actually see + click.
        let filtered = combo.filtered_for_test();
        let opt_snapshot = options.peek();
        let visible_labels: Vec<String> = filtered
            .iter()
            .take(MAX_RESULTS)
            .map(|&orig| opt_snapshot[orig].clone())
            .collect();

        // Card CB-combobox-embed-textfield: nav + select live on the mounted
        // `ComboboxBody` (shared signals). Walk past the visible window, then
        // Enter — `dispatch_enter` fires `on_select` for the highlighted row.
        let mut body = combo.fresh_body_for_test();
        let size = common::solved_size(
            openapp_geo::BoxConstraints {
                min: openapp_geo::Size::default(),
                max: openapp_geo::Size {
                    width: 200.0,
                    height: 600.0,
                },
            },
            || combo.fresh_body_for_test(),
        );
        let _geometry = prepare_body(&mut body, size);
        for _ in 0..(MAX_RESULTS + 3) {
            let _ = dispatch(&body, &{
                let __w606_input_0 = Key::ArrowDown;
                let key: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
        }
        let _ = dispatch(&body, &{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        let selected = picked.borrow().clone();
        assert!(
            selected.is_some(),
            "Enter on a highlighted combobox must fire on_select"
        );
        let selected = selected.unwrap();
        assert!(
            visible_labels.contains(&selected),
            "Enter must select a VISIBLE (rendered, clickable) option — one of \
             {:?}; the buggy ArrowDown clamp walked the highlight off the \
             bottom of the un-scrollable popup so Enter selected the \
             never-rendered {:?}",
            visible_labels,
            selected
        );
    });
}

// WITNESS (c): the `recompute_filtered` clamp (combobox.rs:176-182) must
// pull a HELD out-of-window highlight back to the last visible row when
// the filter re-runs. This pins the SYMMETRIC half of the fix
// independently of the ArrowDown arm: a highlight beyond `max_results`
// (set here directly through the shared signal, e.g. stale state from a
// wider prior filter) must be clamped to `max_results - 1` on the next
// recompute — NOT to the full filtered `len - 1`. `filtered_for_test`
// runs `recompute_filtered` against a fresh body that shares the
// Combobox's `highlighted_index` signal handle, so the clamp writes
// through to the signal we read.
// Card `w6-05b1` CONTRACT CHANGE (ruling F8, named in the card report): the
// highlight is the candidate's POOL index; a held highlight whose candidate is
// outside the visible window is CLEARED (it never survives into a
// never-rendered row, and is never retargeted onto a row the user did not
// highlight).
#[test]
fn recompute_filtered_clears_a_held_highlight_outside_the_visible_window() {
    common::on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options = opts6();
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone())
            .max_results(MAX_RESULTS);
        let hi = combo.cursor_signal();

        // Sanity: 6 options pass the empty query.
        assert_eq!(combo.filtered_for_test().len(), 6);

        // Plant a held highlight BEYOND the visible window (index 5 is a
        // never-rendered row; only [0..3) are painted).
        combo.set_highlighted_index_for_test(Some(5));

        // Re-run the filter. `filtered_for_test` builds a fresh body
        // (sharing the highlighted_index signal) and runs
        // `recompute_filtered`, whose clamp must pull the highlight back.
        let _ = combo.filtered_for_test();

        assert_eq!(
            hi.peek(),
            None,
            "recompute_filtered must clear a held highlight whose candidate (pool \
             index 5) is outside the visible window [0..{MAX_RESULTS}); the buggy \
             clamp uses the full filtered len so a Some(5) highlight survives into \
             a never-rendered row"
        );
    });
}

// Keyboard reveal consumes actual popup viewport geometry even without paint.
// Keep one explicit owner for the body for the entire key/model sequence.
// Heat 3 / U5-1 b2: `size` is what the connected solve commits for a twin body
// (`common::solved_size`); was `lay_out_leaf(body, ..)` on this one.
fn prepare_body(body: &mut dyn Widget, size: openapp_geo::Size) -> common::FixtureGeometry {
    let mut geometry = common::FixtureGeometry::default();
    geometry.prepare(
        body,
        openapp_geo::space::Rect::new(0.0, 0.0, size.width, size.height),
    );
    geometry
}
