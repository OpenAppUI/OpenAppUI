//! **CARD E (adversarial-conformance) — C2 · `TableView` single-selection vs a
//! model that shrinks BELOW a scrolled-to-bottom body window and BELOW the
//! selected row.**
//!
//! `TableView` layers columns + a sticky header on the `VirtualList` substrate
//! and carries a `Signal<Option<usize>>` single-row selection (the `ListView`
//! pattern). §29 documents no auto-remap sentence of its own, but the widget is
//! the row-index-keyed sibling of the §28 `ListView` and its code mirrors that
//! contract exactly: the `selected` Signal is written ONLY by click / arrow /
//! a11y action, and paint fills the selection wash only for rows inside the
//! LIVE-`row_count`-clamped window (`first_row..last_row.min(row_count)`). So
//! the C2 obligations by §28 parity are:
//!
//! - card `w5-24` (R1) superseded "selected value retained": the selection is
//!   keyed (here, the table being unbound, by row position), so a selected
//!   row the shrink removes DROPS OUT of it — no jump onto a live row, and no
//!   phantom by construction;
//! - **paint clamps** to the live body window — no phantom selection wash for a
//!   row past the tail;
//! - **`body_row_at` never resolves an out-of-model row** — a MouseDown after
//!   the shrink never routes a stale index into `selected`;
//! - **the a11y item collection tracks the live `row_count`**.
//!
//! ## Cells
//!
//! - **TV-1**: the removed row drops out of the selection + no selection wash
//!   after shrink.
//! - **TV-2**: keyboard nav from a stale selection must land within
//!   `[0, live row_count)` (the shared ArrowUp/Down stale-anchor probe).
//! - **TV-3**: clicks after shrink never select an out-of-model row; the a11y
//!   collection's `total` + item positions track the live `row_count`.
//!
//! ## Band-aid-immune observables
//!
//! `Signal<Option<usize>>::peek`, the `selection_fill()` fill op-stream
//! (MockPainter), `EventResult` + post-click `selected`, and
//! `Widget::accessibility_items()` `total`/`position`. No-crash is not the
//! oracle.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::space::Point;
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};
use openapp_paint::Paint;
use openapp_platform::{EventResult, Key, Modifiers};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Renderable, Widget};
use openapp_widgets::{table_view, ScrollController, TableView};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, MockPainter, PaintCall};

const ROW_H: f32 = 22.0;
const N: usize = 100;
const VIEWPORT_ROWS: usize = 10;

/// The stock table's sticky header band (`Theme::light()`, the cascade the
/// fixtures paint under).
fn header_h() -> f32 {
    table_view(ShrinkModel::new(0))
        .cell_template(|_r, _c, _i: &usize| PlainCell)
        .header_height(&openapp_style::ComputedStyle::from_theme(
            &openapp_style::Theme::light(),
        ))
}

fn bounds() -> Rect {
    Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: header_h() + VIEWPORT_ROWS as f32 * ROW_H,
        },
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

// A removable-row TableModel: `rows` is a shared `Vec<usize>` (value==index) an
// external handle can shrink; the substrate is the change channel the mounted
// view subscribes to. `RowsRemoved` is emitted synchronously on shrink.
#[derive(Clone)]
struct ShrinkModel {
    rows: Rc<RefCell<Vec<usize>>>,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl ShrinkModel {
    fn new(n: usize) -> Self {
        let columns = vec![ColumnSpec::new(Col::A, "A", ColumnWidth::Fixed(120.0))];
        Self {
            rows: Rc::new(RefCell::new((0..n).collect())),
            columns: Rc::new(columns),
            notifier: Notifier::<TableChange>::new(),
        }
    }
    fn shrink_to(&self, target: usize) {
        let removed;
        {
            let mut r = self.rows.borrow_mut();
            let start = target.min(r.len());
            removed = r.len() - start;
            r.truncate(target);
        }
        if removed > 0 {
            self.notifier.notify(&TableChange::RowsRemoved {
                start: target,
                len: removed,
            });
        }
    }
    fn len(&self) -> usize {
        self.rows.borrow().len()
    }
}
impl TableModel for ShrinkModel {
    type Item = usize;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.rows.borrow().len()
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<usize> {
        self.rows.borrow().get(row).copied()
    }
}

impl openapp_model::ModelPublisher for ShrinkModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

// A leaf cell (paints nothing — the observable is the selection wash + hit-test,
// not cell ink).
struct PlainCell;
impl Renderable for PlainCell {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PlainCell {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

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

fn scroll_to_bottom_after_paint(
    tv: &mut TableView<ShrinkModel>,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    ctrl: &ScrollController,
) {
    let _prime = prepare_and_paint(tv, geo, bounds());
    // w5-14b: a detached table declares no viewport (registered at mount) —
    // the fixture stands in for the runtime's extent commit (the body below
    // the header; the rows).
    ctrl.set_viewport_size_for_test(Size {
        width: bounds().size.width,
        height: bounds().size.height - header_h(),
    });
    ctrl.set_content_size_for_test(Size {
        width: bounds().size.width,
        height: N as f32 * ROW_H,
    });
    ctrl.scroll_to_bottom();
}

// ─────────────────────────────────────────────────────────────────────────
// Cell TV-1 — the removed row drops out (card `w5-24`, R1): no jump, no wash.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn shrink_below_window_drops_the_vanished_selection_and_paints_no_phantom() {
    let (overlay_before, sel_before, overlay_after, sel_after) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = ShrinkModel::new(N);
            let handle = model.clone();
            let controller = ScrollController::new();
            let mut tv = table_view(model)
                .row_height(ROW_H)
                .cell_template(|_r, _c, _i: &usize| PlainCell)
                .scroll(controller.clone());
            let mut tv_geo = openapp_widgets_testkit::FixtureGeometry::default();

            scroll_to_bottom_after_paint(&mut tv, &mut tv_geo, &controller);
            tv.set_selection_for_test(openapp_model::Selection::single(95)); // inside the tail window [90,100)

            let mock_before: MockPainter = prepare_and_paint(&mut tv, &mut tv_geo, bounds());
            let overlay_before = any_overlay(&mock_before);
            let sel_before = tv.selection_signal().peek().first().copied();

            handle.shrink_to(20);
            assert_eq!(handle.len(), 20, "setup: table shrank to 20 rows");

            let mock_after: MockPainter = prepare_and_paint(&mut tv, &mut tv_geo, bounds());
            let overlay_after = any_overlay(&mock_after);
            let sel_after = tv.selection_signal().peek().first().copied();

            (overlay_before, sel_before, overlay_after, sel_after)
        })
    });

    assert_eq!(
        sel_before,
        Some(95),
        "precondition: row 95 selected before shrink"
    );
    assert!(
        overlay_before,
        "precondition: the selection wash for row 95 reaches PAINT"
    );

    assert_eq!(
        sel_after, None,
        "the removed row 95 dropped out; no live row took its place"
    );
    assert!(
        !overlay_after,
        "no selection wash paints: nothing past the live tail, nothing retargeted"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Cell TV-2 — keyboard nav from a stale selection must stay in [0, row_count).
// Same stale-anchor arithmetic as ListView: ArrowDown from Some(95) on a 20-row
// table keeps 95 (the +1-delta clamp starts from the unclamped selection).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn arrow_nav_from_stale_selection_must_stay_in_model_range() {
    let (after_down, after_up) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = ShrinkModel::new(N);
            let handle = model.clone();
            let controller = ScrollController::new();
            let mut tv = table_view(model)
                .row_height(ROW_H)
                .cell_template(|_r, _c, _i: &usize| PlainCell)
                .scroll(controller.clone());
            let mut tv_geo = openapp_widgets_testkit::FixtureGeometry::default();

            scroll_to_bottom_after_paint(&mut tv, &mut tv_geo, &controller);
            tv.set_selection_for_test(openapp_model::Selection::single(95));

            handle.shrink_to(20);
            let _tick = prepare_and_paint(&mut tv, &mut tv_geo, bounds());

            dispatch(
                &scope,
                &tv,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowDown,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            let after_down = tv.selection_signal().peek().first().copied();
            dispatch(
                &scope,
                &tv,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowUp,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            let after_up = tv.selection_signal().peek().first().copied();

            (after_down, after_up)
        })
    });

    let down = after_down.expect("TV-2: ArrowDown leaves a selection");
    assert!(
        down < 20,
        "TV-2: after ArrowDown on a 20-row table, `selected` must be a LIVE row index < 20 — got \
         {down}. The KeyDown arm clamps the +1 delta but not the STALE selection (95), so it \
         re-sets Some(95). Proposal: clamp `cur` to `row_count-1` before the delta match \
         (`table_view.rs` KeyDown arm)."
    );
    let up = after_up.expect("TV-2: ArrowUp leaves a selection");
    assert!(
        up < 20,
        "TV-2: after ArrowUp `selected` must be a LIVE row index < 20, got {up}."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Cell TV-3 — clicks after shrink never select an out-of-model row, and the
// a11y item collection tracks the live row_count.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn clicks_after_shrink_stay_in_model_and_a11y_tracks_live_count() {
    // Card `w6-05a` re-point: the table is the window's root in the production
    // runtime; a click's body row is the one the runtime resolves through the
    // table's item host (keys over the LIVE rows), and the runtime commits the
    // shrunken extent the detached fixture used to stand in for.
    let (selected_indices, any_oob, ax_total, ax_positions_ok, max_pos) = on_main(|| {
        let model = ShrinkModel::new(N);
        let handle = model.clone();
        let controller = ScrollController::new();
        let tv = table_view(model)
            .row_height(ROW_H)
            .cell_template(|_r, _c, _i: &usize| PlainCell)
            .scroll(controller.clone());
        let selection = tv.selection_signal().clone();
        // Seeded before the mount (card w7-18a: the table's selection goes out
        // read-only); the scroll to the bottom below keeps row 95 in the tail
        // window [90,100) as before.
        tv.set_selection_for_test(openapp_model::Selection::single(95));
        let mut probe = crate::common::runtime_probe::RuntimeProbe::mount(
            tv,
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

        handle.shrink_to(20);
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        controller.scroll_to_bottom(); // re-clamp to the new 20-row extent
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };

        // Sweep clicks across the whole body region (below the header).
        let mut selected_indices = Vec::new();
        let mut any_oob = false;
        let mut y = header_h() + ROW_H / 2.0;
        while y <= header_h() + VIEWPORT_ROWS as f32 * ROW_H + ROW_H {
            // The harness's click through the runtime.
            let _ = probe.harness_mut().click_at(Point::new(10.0, y));
            if let Some(idx) = selection.peek().first().copied() {
                if idx >= 20 {
                    any_oob = true;
                }
                selected_indices.push(idx);
            }
            y += ROW_H / 2.0;
        }

        let root = probe.root_id();
        let rt = probe
            .harness_mut()
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("MAIN runtime");
        let ax = rt
            .arena()
            .get(root)
            .and_then(|w| w.accessibility_items())
            .expect("TableView publishes item nodes");
        let ax_total = ax.total;
        let positions: Vec<usize> = ax.items.iter().map(|it| it.position).collect();
        let ax_positions_ok = positions.iter().all(|p| *p < 20);
        let max_pos = positions.iter().copied().max();

        (
            selected_indices,
            any_oob,
            ax_total,
            ax_positions_ok,
            max_pos,
        )
    });

    assert!(
        !any_oob,
        "TV-3: a MouseDown must never route an out-of-model row into `selected` after a shrink — \
         every resolved click index must be < live row_count 20. Observed: {selected_indices:?}."
    );
    assert!(
        selected_indices.iter().any(|i| *i < 20),
        "TV-3: after re-clamping to the new tail, clicks in the recomputed window must select a \
         live row (not dead-zoned), got {selected_indices:?}."
    );
    assert_eq!(
        ax_total, 20,
        "TV-3: accessibility_items().total must equal the live row_count 20, got {ax_total}."
    );
    assert!(
        ax_positions_ok,
        "TV-3: no a11y item may enumerate a position >= live row_count 20 (max seen {max_pos:?})."
    );
}

// Detached collection fixtures explicitly prepare before consuming geometry.
fn prepare_and_paint(
    widget: &mut dyn openapp_widget::Widget,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> common::MockPainter {
    geo.prepare(widget, bounds);
    paint_into_mock(&*widget, bounds)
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
