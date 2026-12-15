//! **CARD E (adversarial-conformance) — C2 · `ListView` selection vs a model
//! that shrinks BELOW a scrolled-to-bottom window and BELOW the selected index.**
//!
//! Drives the documented §28 contract adversarially: *scroll to the tail
//! window*, select a high row, then shrink the model below both the window and
//! the selection, and repaint (the "tick"). The oracle is `docs/WIDGETS.md`
//! §28:
//!
//! > The selection is NOT auto-remapped when the model mutates — after a removal
//! > that invalidates the selected index the view clamps its **painting** to the
//! > live row range, but re-selection is the app's responsibility.
//!
//! Card `w5-24` (R1) superseded that oracle: the selection is keyed by the
//! MODEL (here each row's item, its number), so a selected row the shrink
//! removes DROPS OUT of the selection — no other row takes its place, and
//! "no phantom" holds by construction (a key the model no longer has is never
//! selected, so nothing past the live tail can paint). This file pins that,
//! plus the keyboard and hit-test OOB-safety the shrink stresses.
//!
//! ## Cells
//!
//! - **LV-1** (vanished selection + no phantom paint): after the shrink the
//!   selection no longer holds the removed row 95 and holds nothing else (no
//!   jump onto a live row), and no `selection_fill()` fill is painted.
//! - **LV-2** (keyboard nav from a stale anchor): a subsequent ArrowDown /
//!   ArrowUp must leave the selection WITHIN `[0, len)`. This is the widget's
//!   own keyboard-clamp intent ("already at the bottom; clamp") — the
//!   defensible, coherent behavior (NO_SPEC: no doc sentence, but list-nav
//!   convention + the code's stated intent make in-range the only coherent
//!   answer).
//! - **LV-3** (mouse hit-test OOB): across the shrunk-then-recomputed window a
//!   MouseDown never routes an out-of-model index into `Selection::click`.
//!
//! ## Band-aid-immune observables
//!
//! `Signal<Selection<usize>>::peek` (real BitSet membership), the
//! `selection_fill()` fill op-stream (MockPainter), a per-frame row
//! materialization counter, and the `EventResult` + post-click selection set.
//! No-crash is never the oracle.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::space::Point;
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use openapp_model::{ListModel, Selection, SelectionMode, VecModel};
use openapp_paint::{Color, Paint};
use openapp_platform::{EventResult, Key, Modifiers};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, InterceptionStack, Renderable, Widget};
use openapp_widgets::{list_view, ListView, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, MockPainter, PaintCall};

const ROW_H: f32 = 24.0;
const N: usize = 100;
const VIEWPORT_ROWS: usize = 10;
const ROW_FILL: Color = Color::from_rgba_u32(0x10_20_30_FF);

fn bounds() -> Rect {
    Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: VIEWPORT_ROWS as f32 * ROW_H,
        },
    }
}

// A row that records the item value it was built for (value==index for a
// tail-removed `VecModel<usize>`) AND paints its own fill (color-separable from
// the selection overlay).
struct SpyRow;
impl Renderable for SpyRow {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(ROW_FILL));
    }
}
impl Widget for SpyRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn shrink_to(model: &Rc<VecModel<usize>>, target: usize) {
    while model.len() > target {
        model.remove(model.len() - 1);
    }
}

// True iff the op-stream contains a selection-overlay fill (any position).
fn any_overlay(mock: &MockPainter) -> bool {
    mock.calls.iter().any(|c| {
        // styleable-adoption family 4 RE-POINT (not a weakening): the selected
        // band is the resolved `selected` surface, filled as a radius-0 rrect.
        matches!(
            c,
            PaintCall::FillRect {
                paint: Paint::Solid(color),
                ..
            } | PaintCall::FillRrect {
                paint: Paint::Solid(color),
                ..
            } if *color == selection_fill()
        )
    })
}

fn dispatch<W: Widget>(scope: &SignalScope, w: &W, e: &UiEvent) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

// Scroll the ListView's shared controller to the tail window. ListView commits
// viewport_size + content_size during paint, so a paint MUST precede this for
// `scroll_to_bottom` to have live metrics.
fn scroll_to_bottom_after_paint(
    lv: &ListView<Rc<VecModel<usize>>, SpyRow>,
    ctrl: &ScrollController,
) {
    let _prime = paint_into_mock(lv, bounds());
    // w5-14b: a detached list declares no viewport (registered at mount) —
    // the fixture stands in for the runtime's extent commit.
    ctrl.set_viewport_size_for_test(bounds().size);
    ctrl.set_content_size_for_test(Size {
        width: bounds().size.width,
        height: N as f32 * ROW_H,
    });
    ctrl.scroll_to_bottom();
}

// ─────────────────────────────────────────────────────────────────────────
// Cell LV-1 — the removed row drops out of the keyed selection (card `w5-24`,
// R1): no jump onto a live row, and no phantom overlay.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn shrink_below_window_drops_the_vanished_selection_and_paints_no_phantom() {
    let (overlay_before, sel_before, overlay_after, still_95, sel_len_after) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model: Rc<VecModel<usize>> = Rc::new((0..N).collect::<Vec<_>>().into());
            let controller = ScrollController::new();
            let sel = Signal::new(Selection::new(SelectionMode::Single));
            let mut lv = list_view(Rc::clone(&model), |_v: &usize, _| SpyRow)
                .row_height(ROW_H)
                .selection(sel.clone(), |v: &usize| *v)
                .scroll(controller.clone());

            // b46801d00 builds the visible window in prepare_geometry, not paint;
            // bind + prepare geometry the sanctioned way, then refresh before each
            // frame (after the scroll + the model shrink) so the selection overlay
            // window reflects the live offset/len.
            let _bounds_source = crate::common::prepare_widget_geometry(&mut lv, bounds());
            scroll_to_bottom_after_paint(&lv, &controller);
            // Select row 95 — inside the scrolled tail window [90,100).
            sel.update(|s| s.click(95));

            // Frame before the shrink: the overlay for row 95 reaches paint.
            crate::common::refresh_widget_geometry(&lv, bounds());
            let mock_before: MockPainter = paint_into_mock(&lv, bounds());
            let overlay_before = any_overlay(&mock_before);
            let sel_before = sel.peek().contains(&95);

            // Shrink 100 → 20: below the window (90) and below the selection (95).
            shrink_to(&model, 20);
            assert_eq!(model.len(), 20, "setup: model shrank to 20 rows");

            // The tick (repaint) — recomputes window + overlay off the LIVE len.
            crate::common::refresh_widget_geometry(&lv, bounds());
            let mock_after: MockPainter = paint_into_mock(&lv, bounds());
            let overlay_after = any_overlay(&mock_after);

            let sel_after = sel.peek();
            let still_95 = sel_after.contains(&95);
            let sel_len_after = sel_after.len();

            (
                overlay_before,
                sel_before,
                overlay_after,
                still_95,
                sel_len_after,
            )
        })
    });

    // Preconditions.
    assert!(
        sel_before,
        "precondition: row 95 selected before the shrink"
    );
    assert!(
        overlay_before,
        "precondition: the selection overlay for row 95 reaches PAINT in the tail window"
    );

    // Card `w5-24` (R1): the removed row drops out — no jump onto the last live
    // row (the positional clamp this cell used to pin), and so no phantom.
    assert!(!still_95, "the removed row 95 is no longer selected");
    assert_eq!(
        sel_len_after, 0,
        "nothing else is selected: no live row took its place"
    );
    assert!(
        !overlay_after,
        "no selection fill paints: nothing past the live tail, nothing retargeted"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Cell LV-2 — keyboard nav from a STALE anchor must land within [0, live len).
// The widget's ArrowDown/ArrowUp arms clamp the DELTA ("already at the bottom;
// clamp") but start from the unclamped anchor, so a stale anchor 95 on a
// 20-row model keeps the selection at 95 (out of model). Adversarial probe.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn arrow_nav_from_stale_anchor_must_stay_in_model_range() {
    let (after_down, after_up, len_after) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model: Rc<VecModel<usize>> = Rc::new((0..N).collect::<Vec<_>>().into());
            let controller = ScrollController::new();
            let sel = Signal::new(Selection::new(SelectionMode::Single));
            let lv = list_view(Rc::clone(&model), |_v: &usize, _| SpyRow)
                .row_height(ROW_H)
                .selection(sel.clone(), |v: &usize| *v)
                .scroll(controller.clone());

            scroll_to_bottom_after_paint(&lv, &controller);
            sel.update(|s| s.click(95)); // anchor = 95

            shrink_to(&model, 20);
            assert_eq!(model.len(), 20);
            let _tick = paint_into_mock(&lv, bounds());

            // A user presses ArrowDown expecting to move DOWN the (now 20-row)
            // list. The resulting selection must be a LIVE row index.
            dispatch(
                &scope,
                &lv,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowDown,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            let after_down: Option<usize> = sel.peek().anchor().copied();

            // ArrowUp from wherever we landed — still must be in range.
            dispatch(
                &scope,
                &lv,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowUp,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            let after_up: Option<usize> = sel.peek().anchor().copied();
            let len_after = sel.peek().len();

            (after_down, after_up, len_after)
        })
    });

    let down = after_down.expect("LV-2: ArrowDown leaves a selection anchor");
    assert!(
        down < 20,
        "LV-2: after ArrowDown on a 20-row model, the selection anchor must be a LIVE row \
         index < 20 — got {down}. The arrow arm clamps the +1 delta but not the STALE anchor \
         (95), so it re-selects the out-of-model index 95. Proposal: clamp the anchor to \
         `len-1` before applying the delta (the widget's own 'already at the bottom; clamp' \
         intent, `list_view.rs` KeyDown arm)."
    );
    let up = after_up.expect("LV-2: ArrowUp leaves a selection anchor");
    assert!(
        up < 20,
        "LV-2: after ArrowUp the selection anchor must be a LIVE row index < 20, got {up}."
    );
    assert_eq!(len_after, 1, "LV-2: single-selection stays cardinality 1");
}

// ─────────────────────────────────────────────────────────────────────────
// Cell LV-3 — mouse hit-test never routes an out-of-model index into the
// selection. After the shrink + a re-clamp of the controller to the new tail,
// clicks across the recomputed window resolve only LIVE rows; a click that
// resolves no row is Ignored and leaves the selection untouched.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn clicks_after_shrink_never_select_an_out_of_model_row() {
    // Card `w6-05a` re-point: the list is the window's root in the production
    // runtime; a click's row is the one the runtime resolves through the
    // list's item host (keys over the LIVE model), and the runtime commits the
    // shrunken extent the detached fixture used to stand in for.
    let (selected_indices, any_oob) = on_main(|| {
        let model: Rc<VecModel<usize>> = Rc::new((0..N).collect::<Vec<_>>().into());
        let controller = ScrollController::new();
        let sel = Signal::new(Selection::new(SelectionMode::Single));
        let lv = list_view(Rc::clone(&model), |_v: &usize, _| SpyRow)
            .row_height(ROW_H)
            .selection(sel.clone(), |v: &usize| *v)
            .scroll(controller.clone());
        let mut probe = crate::common::runtime_probe::RuntimeProbe::mount(
            lv,
            bounds().size,
            openapp_style::Theme::light(),
        );
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        controller.scroll_to_bottom();
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        sel.update(|s| s.click(95));

        // Shrink to 20, then re-clamp to the new tail.
        shrink_to(&model, 20);
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        controller.scroll_to_bottom(); // clamps against the new 20-row extent
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };

        // Sweep clicks across (and just past) the whole viewport; record every
        // resulting selection anchor. NONE may be >= live len 20.
        let mut selected_indices = Vec::new();
        let mut any_oob = false;
        let mut y = ROW_H / 2.0;
        while y <= VIEWPORT_ROWS as f32 * ROW_H + ROW_H {
            // The harness's click through the runtime.
            let _ = probe.harness_mut().click_at(Point::new(10.0, y));
            if let Some(idx) = sel.peek().anchor().copied() {
                if idx >= 20 {
                    any_oob = true;
                }
                selected_indices.push(idx);
            }
            y += ROW_H / 2.0;
        }
        (selected_indices, any_oob)
    });

    assert!(
        !any_oob,
        "LV-3: a MouseDown must never route an out-of-model row index into the selection after \
         a shrink — every resolved click index must be < live len 20. Observed selections: \
         {selected_indices:?}."
    );
    // Sanity: the re-clamped tail window IS clickable (the shrink did not
    // permanently dead-zone the view) — at least one live row got selected.
    assert!(
        selected_indices.iter().any(|i| *i < 20),
        "LV-3: after re-clamping to the new tail, clicks in the recomputed window must select a \
         live row (the view is not dead-zoned), got {selected_indices:?}."
    );
}

/// Card `w3-03`: the stock SELECTED-row fill in this fixture — the quiet
/// inactive selection (`Theme::derived_selection_inactive`: `on_background` at
/// the owner's 0x18, translucent), since the fixture paints under
/// `Theme::light()` without focusing the view. (The retired
/// `SELECTION_OVERLAY_COLOR` grey was theme-blind.)
fn selection_fill() -> openapp_paint::Color {
    let t = openapp_style::Theme::light();
    t.derived_selection_inactive().resolve(&t)
}
