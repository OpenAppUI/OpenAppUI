//! ══════════════════════════════════════════════════════════════════════════
//! GR6 / p7-7-50 — `SheetView` virtualization + `Subscription`-driven repaint.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! The band-aid-immune BEHAVIORAL companion to the source-presence frozen witness
//! (`behav_gr6_frozen_panes_paint.rs`, whose SheetView-present arm p7-7-50 greens).
//! Where that file asserts the widget TYPE is present, this file drives the real
//! paint path and asserts the two load-bearing OBSERVABLES via captured paint
//! output + a typed-value render side-channel:
//!
//!   1. **Virtualization** — a `SheetView` over a `1_000_000 × 1_000_000`
//!      `SparseGridModel`, painted into a small viewport, emits a BOUNDED number
//!      of cell rects (≈ the visible 2D window, tens of cells), NOT ~10¹². A paint
//!      that walked the model's address space instead of GR2's `VisibleGrid`
//!      window would never return; the bounded captured `FillRect` count is the
//!      proof the paint rides the window.
//!   2. **`Subscription`-driven repaint** — (a) a `set_cell` re-read carries the
//!      NEW value on the next paint (the model DATA edge reaches the render), and
//!      (b) `set_cell` marks the widget paint-dirty through the model's
//!      `Subscription` channel (`has_pending()` flips true synchronously inside
//!      the emit, via `mark_pending_paint_*`, NOT a `Signal::set`).
//!
//! ── AP#18 revert-replay (the card's binding arms) ───────────────────────────
//!   • VIRTUALIZATION: replace the `GridWindow::compute` window loop in
//!     `sheet_view.rs::paint` with a naive `0..DEFAULT_ROW_COUNT × 0..DEFAULT_COL_COUNT`
//!     walk → the `FillRect` vec grows toward 10¹² → the bounded-count assertion
//!     re-REDs (OOM / never returns). Restore → GREEN.
//!   • SUBSCRIPTION: drop the `self.model.subscribe(...)` edge in
//!     `register_children` → `set_cell` marks nothing → `has_pending()` stays
//!     false → the pending assertion re-REDs. Restore → GREEN.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT add `#[ignore]`, comment out, or weaken/invert these assertions. Green
//! ONLY by the p7-7-50 production wiring.
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, GR6/p7-7-50.
//! ══════════════════════════════════════════════════════════════════════════

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::{Renderable, Runtime, WidgetArena};
use openapp_widgets::SheetView;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// A small viewport — a handful of visible rows/cols, so a 1M×1M sheet's window
/// is tens of cells, never the address space.
const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 400.0,
        height: 300.0,
    },
};

/// Drive `view.paint` once into a fresh `MockPainter`, returning its recorded
/// call sequence. Callers explicitly prepare the detached fixture first.
fn paint_calls(view: &SheetView) -> Vec<PaintCall> {
    let arena = WidgetArena::new();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut painter = MockPainter::new();
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &openapp_style::Theme::light(),
            1.0,
            id,
            &arena,
        );
        view.paint(&mut ctx, BOUNDS);
    }
    painter.calls
}

/// The captured per-cell rect count = the number of `FillRect` (cell substrate)
/// emissions.
fn cell_rect_count(calls: &[PaintCall]) -> usize {
    calls
        .iter()
        .filter(|c| matches!(c, PaintCall::FillRect { .. }))
        .count()
}

// ════════════════════════════════════════════════════════════════════════════
// 1 — VIRTUALIZATION: the paint rides the 2D window, not the address space.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn sheet_view_virtualizes_paint_to_visible_window() {
    let (rects, seen) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // A 1M × 1M address space with a single occupied cell inside the
            // top-left window. A non-virtualized paint would iterate 10¹²
            // addresses and never return.
            let model: SparseGridModel = SparseGridModel::new();
            model.set_cell(CellAddr::new(3, 2), CellContent::Value(CellValue::Int(42)));

            // Side-channel: record every CellValue the typed-value formatter is
            // asked to render (proves the pillar-1 render path + the live read).
            let seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
            let seen_w = Rc::clone(&seen);
            let mut view = SheetView::new(model).column_formatter(move |v| {
                let s = v.to_string();
                seen_w.borrow_mut().push(s.clone());
                s
            });

            let _geometry_view = common::prepare_widget_geometry(&mut view, BOUNDS);
            let calls = paint_calls(&view);
            (cell_rect_count(&calls), seen.borrow().clone())
        })
    });

    // The window over a 400×300 viewport (20px rows, 80px cols) is ~16×6 cells.
    assert!(
        rects > 0,
        "SheetView must paint the visible cell substrate; got zero rects"
    );
    assert!(
        rects < 2_000,
        "SheetView must paint only the visible 2D window (tens of cells), not the \
         10¹² address space; captured {rects} cell rects"
    );

    // The typed-value fast path rendered the occupied cell's value.
    assert!(
        seen.iter().any(|s| s == "42"),
        "the occupied cell (3,2) = Int(42) must render through the per-column \
         formatter; formatter saw {seen:?}"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// 2 — REPAINT CARRIES THE NEW VALUE: a `set_cell` re-read reaches the render.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn sheet_view_repaint_reflects_updated_cell_value() {
    let (before, after) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model: SparseGridModel = SparseGridModel::new();
            model.set_cell(CellAddr::new(3, 2), CellContent::Value(CellValue::Int(42)));

            let seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
            let seen_w = Rc::clone(&seen);
            let mut view = SheetView::new(model).column_formatter(move |v| {
                let s = v.to_string();
                seen_w.borrow_mut().push(s.clone());
                s
            });

            // First paint renders 42.
            let _geometry_view = common::prepare_widget_geometry(&mut view, BOUNDS);
            let _ = paint_calls(&view);
            let before = seen.borrow().clone();

            // Mutate the SAME model the paint path reads, then repaint.
            view.model()
                .set_cell(CellAddr::new(3, 2), CellContent::Value(CellValue::Int(99)));
            seen.borrow_mut().clear();
            common::refresh_widget_geometry(&view, BOUNDS);
            let _ = paint_calls(&view);
            let after = seen.borrow().clone();

            (before, after)
        })
    });

    assert!(
        before.iter().any(|s| s == "42"),
        "first paint must render the original value 42; saw {before:?}"
    );
    assert!(
        after.iter().any(|s| s == "99"),
        "after set_cell(.., 99) the repaint must render the NEW value 99 (the \
         paint re-reads live model state); saw {after:?}"
    );
    assert!(
        !after.iter().any(|s| s == "42"),
        "the repaint must NOT still render the stale value 42; saw {after:?}"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// 3 — MODEL-OWNED PUBLICATION: `set_cell` marks the widget paint-dirty (D3).
// ════════════════════════════════════════════════════════════════════════════
//
// RE-POINTED for model-owned publication (docs/model-publication-plan.md,
// "Scope and removals" → "SparseGridModel and SheetView/formula projections:
// remove widget geometry revision, captured-window paint listener and per-formula
// listener/revision."; model-publication-report.md: "Sheet's private geometry
// revision and mounted model subscription are gone"). Before that wave SheetView
// installed a `GridChange` subscription in `register_children` that called
// `mark_pending_paint_*` on every model change; a DETACHED-arena fixture could
// therefore observe `has_pending()` flip on a bare `set_cell` with no prior read.
// The plan DELIBERATELY removed that adapter: `SparseGridModel` now owns reactive
// publication through `ModelReactivity`, and SheetView tracks it through its
// ordinary `model.cell()` reads during paint (under the runtime's per-window
// widget-tracking + subscription-owner scopes). A `set_cell` then publishes the
// model's content channel, marking SheetView's subscribed widget paint-dirty
// through the runtime's NORMAL signal path — synchronously, inside the mutation's
// publish, with NO per-widget listener and NO window-attributed
// `mark_pending_paint`.
//
// Proven through the PUBLIC API in a mounted `Runtime`: frame 1 paints the
// SheetView (its tracked `model.cell()` reads subscribe the content channel to
// THIS window), then a `set_cell` on the SAME model flips `has_pending()` true
// SYNCHRONOUSLY and attributes the owed repaint to this window via
// `owner_has_pending_widget_dirty` (the per-window wake channel that replaces the
// removed `mark_pending_paint_for` adapter). This is the SheetView leg of the
// same model-owned-publication wake proven end-to-end by
// `behav_gr6_sheet_paste_repaints_live::cmd_v_paste_paints_the_pasted_value_on_the_next_tick`.
#[test]
fn sheet_view_set_cell_marks_pending_paint_via_subscription() {
    let (pre, post_pending, post_owner_dirty) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed one occupied cell so frame 1's paint definitely performs a
            // tracked `model.cell()` read (subscribing the content channel).
            let model: SparseGridModel = SparseGridModel::new();
            model.set_cell(CellAddr::new(1, 1), CellContent::Value(CellValue::Int(1)));
            let view = SheetView::new(model);

            let window = WindowId::from_raw(NonZeroU64::new(782).unwrap());
            let owner = window.raw().get();
            let mut runtime = Runtime::new(window);
            // insert_dyn + set_root, then tick once: the full first-frame paint
            // runs SheetView::paint under the per-window widget-tracking +
            // subscription-owner scopes, so its `model.cell()` reads subscribe
            // the model's content channel to THIS window (the model-owned
            // publication seam — NO register_children subscription).
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(view));
            runtime.set_root(root_id);
            {
                let mut p = MockPainter::new();
                runtime.tick(&[], BOUNDS.size, &mut p);
            }

            // Drain any unrelated pending work so `pre` is a clean baseline.
            SignalRuntime::flush();
            let pre = SignalRuntime::has_pending();

            // The model mutation publishes the content channel SYNCHRONOUSLY,
            // reached through the mounted widget's public `model()` accessor.
            {
                let arena = runtime.arena();
                let w = arena.get(root_id).expect("root mounted");
                let sheet = (w as &dyn std::any::Any)
                    .downcast_ref::<SheetView>()
                    .expect("root is a SheetView");
                sheet
                    .model()
                    .set_cell(CellAddr::new(3, 2), CellContent::Value(CellValue::Int(99)));
            }
            let post_pending = SignalRuntime::has_pending();
            let post_owner_dirty = SignalRuntime::owner_has_pending_widget_dirty(owner);

            (pre, post_pending, post_owner_dirty)
        })
    });

    assert!(
        !pre,
        "baseline: nothing pending before the model mutation (flushed)"
    );
    assert!(
        post_owner_dirty,
        "the owed repaint must be attributed to THIS window: after frame 1's paint subscribed \
         the model's content channel under the window's subscription-owner scope, set_cell's \
         publish makes owner_has_pending_widget_dirty(owner) true (the per-window wake channel \
         that replaces the removed mark_pending_paint_for adapter; \
         docs/model-publication-plan.md)."
    );
    assert!(
        post_pending,
        "set_cell must mark the SheetView paint-dirty through the model's \
         ModelReactivity publication, NOT a re-introduced subscription adapter — \
         has_pending() must flip true synchronously inside the emit"
    );
}
