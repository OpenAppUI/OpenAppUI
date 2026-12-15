//! **B-LV-PHANTOM — `ListView` selection overlay must not paint past the
//! model's live end.** Confirmed defect (list_view.rs selection-overlay loop).
//!
//! ## What this pins (band-aid-immune)
//!
//! The selection-overlay loop computes `first_visible`/`last_visible` from
//! viewport geometry alone. Historically it clamped NEITHER edge to
//! `model.len()` and had no per-iteration `i < len` guard, so a STALE selection
//! index that outlives a shrunken model painted a floating
//! `selection_fill()` rect with no row under it.
//!
//! Repro (the assertion): a `VecModel` of 5 rows, `row_height` 24, viewport
//! tall enough to show all 5. Select index 4 (a REAL `Selection<usize>` write),
//! then `remove(4)` + `remove(3)` → the model shrinks to 3 live rows while the
//! view-side selection still holds the now-out-of-range index 4. A repaint
//! must NOT emit an overlay `FillRect` at content-y `4 * 24 = 96` — there is no
//! row 4 to highlight.
//!
//! Control arm (must stay GREEN through the fix): a VALID in-range selection
//! (index 1) STILL paints its overlay at content-y `1 * 24 = 24`. This proves
//! the fix clamps the phantom tail WITHOUT killing legitimate overlays — a
//! blanket "paint nothing" band-aid fails this arm.
//!
//! ## Harness shape
//!
//! Bodies route through the `on_main` single-worker serializer (the
//! `task_7cb0d392` main-thread-signals flake guard). The model is an
//! `Rc<VecModel<..>>` so a clone drives `remove(..)` after the `ListView`
//! consumes it (the blanket `Rc<M>: ListModel` impl, `list.rs:164`). Each phase
//! pumps a paint frame through the production `ListView::paint` path (no manual
//! metric priming — paint commits `viewport_size`/`content_size` itself), which
//! recomputes the visible window + selection overlay from the LIVE `model.len()`
//! every frame.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `min(model_len)` clamp on `last_visible` (back to the raw
//! geometry ceil) re-paints the phantom overlay at y=96 and re-REDs the primary
//! assertion. Do NOT weaken, ignore, invert, or delete this witness to pass.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::{ListModel, VecModel};
use openapp_paint::Paint;
use openapp_signals::SignalScope;
use openapp_widgets::{list_view, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, MockPainter, PaintCall};

const ROW_H: f32 = 24.0;

// A tiny leaf row widget (the item_template builds it). It paints nothing so
// the ONLY `selection_fill()` fills in the buffer are the selection
// overlays under test.
struct SpyRow;
impl openapp_widget::Renderable for SpyRow {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for SpyRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// Count overlay fills whose top edge sits at `content_top - offset` (offset 0
// here → content-space == window-space) with the overlay color.
fn overlay_at(mock: &MockPainter, content_top: f32) -> bool {
    mock.calls.iter().any(|c| match c {
        // styleable-adoption family 4 RE-POINT (not a weakening): the selected
        // band is the resolved `selected` surface, filled as a radius-0 rrect.
        PaintCall::FillRect {
            rect,
            paint: Paint::Solid(color),
        }
        | PaintCall::FillRrect {
            rect,
            paint: Paint::Solid(color),
            ..
        } => {
            *color == selection_fill()
                && (rect.origin.y - content_top).abs() < 0.5
                && (rect.size.height - ROW_H).abs() < 0.5
        }
        _ => false,
    })
}

// Viewport tall enough to show all 5 initial rows — so the phantom is a
// geometry-vs-model divergence, NOT an off-screen row.
fn bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: 5.0 * ROW_H,
        },
    }
}

// ─────────────────────────────────────────────────────────────────────────
// PRIMARY — a stale selection index past the shrunken model paints NO overlay.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn stale_selection_index_past_model_len_paints_no_phantom_overlay() {
    let (phantom_at_96, overlay_before_removal) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model: Rc<VecModel<usize>> = Rc::new((0..5usize).collect::<Vec<_>>().into());
            let controller = ScrollController::new();
            let lv_sel = openapp_signals::Signal::new(openapp_model::Selection::default());
            let lv = list_view(Rc::clone(&model), |_v: &usize, _| SpyRow)
                .selection(lv_sel.clone(), |v: &usize| *v)
                .row_height(ROW_H)
                .scroll(controller.clone());

            // Commit the paint metrics + select the LAST row (index 4) via the
            // view-side selection signal (default SelectionMode::Single).
            let _prime = paint_into_mock(&lv, bounds());
            lv_sel.update(|s| s.click(4));

            // Sanity: with the full 5-row model, row 4's overlay DOES paint at
            // content-y 96 (the divergence only appears after the shrink).
            let mock_before: MockPainter = paint_into_mock(&lv, bounds());
            let overlay_before_removal = overlay_at(&mock_before, 4.0 * ROW_H);

            // Shrink the model to 3 live rows. The view-side selection still
            // holds index 4 (stale — MODEL_VIEW.md: the selection Signal is not
            // auto-reconciled against model removals).
            model.remove(4);
            model.remove(3);
            assert_eq!(
                model.len(),
                3,
                "setup: the model shrinks to 3 live rows after two removals"
            );

            // Repaint. The overlay loop must clamp to the live model end — no
            // phantom fill at content-y 96 (there is no row 4).
            let mock_after: MockPainter = paint_into_mock(&lv, bounds());
            let phantom_at_96 = overlay_at(&mock_after, 4.0 * ROW_H);

            (phantom_at_96, overlay_before_removal)
        })
    });

    assert!(
        overlay_before_removal,
        "setup precondition: with the full 5-row model, selecting index 4 paints its \
         overlay at content-y 96 — the selection reaches PAINT."
    );
    assert!(
        !phantom_at_96,
        "B-LV-PHANTOM: after the model shrinks to 3 rows, a STALE selection index 4 must \
         NOT paint a floating `selection_fill()` rect at content-y 96 — there is no \
         row 4 under it. The overlay loop must clamp `last_visible` to `model.len()` (mirror \
         virtual_list/widget.rs + table_view.rs). Reverting the clamp re-paints the phantom \
         and re-REDs."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// CONTROL — a VALID in-range selection STILL paints (the clamp is a tail
// bound, not a blanket suppression).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn valid_in_range_selection_still_paints_overlay_after_shrink() {
    let overlay_at_24 = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model: Rc<VecModel<usize>> = Rc::new((0..5usize).collect::<Vec<_>>().into());
            let controller = ScrollController::new();
            let lv_sel = openapp_signals::Signal::new(openapp_model::Selection::default());
            let lv = list_view(Rc::clone(&model), |_v: &usize, _| SpyRow)
                .selection(lv_sel.clone(), |v: &usize| *v)
                .row_height(ROW_H)
                .scroll(controller.clone());

            let _prime = paint_into_mock(&lv, bounds());
            // Select index 1 — comfortably inside the post-shrink model (len 3).
            lv_sel.update(|s| s.click(1));

            model.remove(4);
            model.remove(3);
            assert_eq!(model.len(), 3, "setup: model shrinks to 3 rows");

            let mock: MockPainter = paint_into_mock(&lv, bounds());
            overlay_at(&mock, 1.0 * ROW_H)
        })
    });

    assert!(
        overlay_at_24,
        "B-LV-PHANTOM control: a VALID in-range selection (index 1) must STILL paint its \
         overlay at content-y 24 after the shrink. A blanket 'paint no overlay' band-aid \
         fails here — the fix is a `min(model_len)` tail clamp, not suppression."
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
