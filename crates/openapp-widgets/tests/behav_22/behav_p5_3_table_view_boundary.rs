//! TableView model mutation publishes existing signal channels without allocating per-update bridges or enqueuing reactive subtree rebuilds.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::{Renderable, Runtime, Widget, WidgetId};
use openapp_widgets::table_view;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_H: f32 = 22.0;
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 300.0,
};

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

// A test-local TableModel whose change channel is the public TableSubstrate
// (the same Notifier<TableChange> a real RowsModel owns). Clone-able + Rc-backed
// so a witness can keep an EXTERNAL handle to emit through the SAME registry the
// mounted TableView subscribes to.
#[derive(Clone)]
struct EmitModel {
    rows: Rc<std::cell::Cell<usize>>,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl EmitModel {
    fn new(rows: usize) -> Self {
        let columns = vec![ColumnSpec::new(Col::A, "A", ColumnWidth::Fixed(100.0))];
        Self {
            rows: Rc::new(std::cell::Cell::new(rows)),
            columns: Rc::new(columns),
            notifier: Notifier::<TableChange>::new(),
        }
    }
    /// Insert `len` rows at `start` + notify synchronously (the wiring a real
    /// table mutator performs): emits `RowsInserted` INSIDE this call.
    fn insert_rows(&self, start: usize, len: usize) {
        self.rows.set(self.rows.get() + len);
        self.notifier
            .notify(&TableChange::RowsInserted { start, len });
    }
}
impl TableModel for EmitModel {
    type Item = usize;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.rows.get()
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<usize> {
        if row < self.rows.get() {
            Some(row)
        } else {
            None
        }
    }
}

impl openapp_model::ModelPublisher for EmitModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

// A leaf cell (paints nothing — the boundary witness is about channels, not ink).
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

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _e: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ChannelSnapshot {
    /// w6-05b2-ii — the table's mounted rows (`ItemRow` nodes).
    rows: usize,
    signal: usize,
    derived: usize,
    effect: usize,
    rebuild_queue: usize,
}

#[test]
fn bt4_model_publication_uses_existing_signals_without_rebuild_queue() {
    let (before, after, had_pending_pre, had_pending_after_emit, count_after_mount) =
        on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
                let mut painter = MockPainter::new();

                // External handle onto the SAME change registry the mounted model
                // owns (Rc-backed Clone).
                let model = EmitModel::new(5);
                let external = model.clone();
                let count_before_mount = external.notifier.listener_count();
                assert_eq!(
                    count_before_mount, 0,
                    "BT4 precondition: zero listeners before mount."
                );

                let scroll = openapp_widgets::ScrollController::new();
                let tv = table_view(model)
                    .scroll(scroll.clone())
                    .row_height(ROW_H)
                    .cell_template(|_row, _col, _item: &usize| PlainCell);
                let (table_id, _h) = rt.insert_dyn_scoped(Box::new(tv));
                rt.set_root(table_id);

                // Mounting does not install a precise model listener.
                let count_after_mount = external.notifier.listener_count();

                let queue = rt.reactive_rebuild_queue_clone_for_test();

                // Settle, drain any unrelated pending, then snapshot the baseline.
                rt.tick(&[], VIEWPORT, &mut painter);
                rt.tick(&[], VIEWPORT, &mut painter);
                SignalRuntime::flush();

                let snap =
                    |rt: &Runtime, queue: &Rc<std::cell::RefCell<Vec<WidgetId>>>| ChannelSnapshot {
                        rows: rt
                            .find(openapp_platform::query::Query::type_name("ItemRow"))
                            .len(),
                        signal: SignalRuntime::signal_count(),
                        derived: SignalRuntime::derived_count(),
                        effect: SignalRuntime::effect_count(),
                        rebuild_queue: queue.borrow().len(),
                    };
                let before = snap(&rt, &queue);
                assert_eq!(scroll.content_size_signal().peek().height, 5.0 * ROW_H);

                // ── Emit a RowsInserted through the Subscription channel ──────
                let had_pending_pre = SignalRuntime::has_pending();
                external.insert_rows(5, 3);
                // The listener fired SYNCHRONOUSLY inside the emit → pending_paint.
                let had_pending_after_emit = SignalRuntime::has_pending();

                // Pump 2 frames so the repaint settles, then re-snapshot.
                rt.tick(&[], VIEWPORT, &mut painter);
                rt.tick(&[], VIEWPORT, &mut painter);
                let after = snap(&rt, &queue);
                assert_eq!(
                    scroll.content_size_signal().peek().height,
                    8.0 * ROW_H,
                    "model publication refreshes the table content extent"
                );

                (
                    before,
                    after,
                    had_pending_pre,
                    had_pending_after_emit,
                    count_after_mount,
                )
            })
        });

    assert_eq!(
        count_after_mount, 0,
        "BT4: the view tracks model publication instead of owning a precise listener."
    );

    // Model publication synchronously schedules subscribed work.
    assert!(
        !had_pending_pre,
        "BT4 precondition: nothing pending right before the model mutation."
    );
    assert!(
        had_pending_after_emit,
        "BT4: publishing insertion must synchronously schedule the subscribed view."
    );

    // Updates reuse existing publication cells and do not rebuild widget
    // subtrees. w6-05b2-ii — a table's rows are mounted nodes, each with its
    // one item-state cell (a `Signal` and its read `derived`): the rows the
    // insertion brings into the band add exactly theirs, and the publication
    // itself adds none.
    let new_rows = after.rows.saturating_sub(before.rows);
    assert!(
        new_rows > 0,
        "BT4 setup: the insertion brings rows into the band (mounted rows {} → {})",
        before.rows,
        after.rows
    );
    assert_eq!(
        after.signal - before.signal,
        new_rows,
        "BT4 (D3): a model mutation must create NO `Signal` cell beyond the item state of \
         each row it mounts — signal_count moved {} → {} for {new_rows} new row(s). \
         Publication reuses the existing model-owned channels.",
        before.signal,
        after.signal
    );
    assert_eq!(
        after.derived - before.derived,
        new_rows,
        "BT4 (D3): a model mutation must create NO `derived` cell beyond the item state of \
         each row it mounts — derived_count moved {} → {} for {new_rows} new row(s).",
        before.derived,
        after.derived
    );
    assert_eq!(
        after.effect, before.effect,
        "BT4 (D3): a model mutation must create NO `effect` cell — effect_count moved {} → {}.",
        before.effect, after.effect
    );
    assert_eq!(
        after.rebuild_queue, before.rebuild_queue,
        "BT4 (D3): a model mutation must enqueue NO reactive rebuild — the \
         `reactive_rebuild_queue` length moved {} → {} (the dynamic/for_each substrate must \
         stay untouched). Routing the repaint through the rebuild queue moves this → re-RED.",
        before.rebuild_queue, after.rebuild_queue
    );
}
