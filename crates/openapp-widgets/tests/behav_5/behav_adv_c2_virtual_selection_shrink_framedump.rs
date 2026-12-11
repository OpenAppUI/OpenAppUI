//! **CARD E (adversarial-conformance) — C2 · live framedump evidence for the
//! virtualized-selection-vs-shrunk-model witnesses.**
//!
//! The programmatic band-aid-immune oracles live in the three sibling files
//! (`behav_adv_c2_virtual_selection_shrink_{virtuallist,listview,tableview}.rs`).
//! This file is the owner-mandated VISUAL evidence: it mounts a real `ListView`
//! / `TableView` in a `HeadlessHarness`, scrolls to the tail window, selects a
//! high row, and dumps a PNG at each load-bearing moment (before shrink /
//! after-shrink-stale-offset / after-reclamp) so the human reviewer can SEE the
//! selection wash clamp to the live rows.
//!
//! One live `HeadlessHarness` per `#[test]` (nextest isolates each test in its
//! own process — the "never two live harnesses in one process" rule holds).
//! The frames are written under the card-E framedump directory; the assertion
//! is only that the PNGs were produced (the real conformance assertions are the
//! sibling op-stream / geometry witnesses).

#![forbid(unsafe_code)]
use std::path::PathBuf;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::{
    ColumnSpec, ColumnWidth, ListModel, Notifier, Selection, TableChange, TableModel, VecModel,
};
use openapp_paint::{Color, Paint};
use openapp_signals::Signal;
use openapp_widget::{Renderable, Sizable, Widget, WidgetApp};
use openapp_widgets::{list_view, table_view, Dimension, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_H: f32 = 24.0;
const N: usize = 100;
const WINDOW: Size = Size {
    width: 320.0,
    height: 260.0,
};
const ROW_FILL: Color = Color::from_rgba_u32(0x30_60_A0_FF);

fn dump_dir() -> PathBuf {
    openapp_platform::headless::dump_dir("adversarial_framedumps/E")
}

// A visible row so the scrolled window + selection wash are legible in the PNG.
struct FillRow;
impl Renderable for FillRow {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Inset a hair so adjacent rows read as separate bands.
        let inset = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(bounds.origin.x + 2.0, bounds.origin.y + 1.0),
            size: Size {
                width: (bounds.size.width - 4.0).max(0.0),
                height: (bounds.size.height - 2.0).max(0.0),
            },
        };
        ctx.painter.fill_rect(inset, &Paint::Solid(ROW_FILL));
    }
}
impl Widget for FillRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn nonempty(path: &std::path::Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.len() > 0)
        .unwrap_or(false)
}

// ─────────────────────────────────────────────────────────────────────────
// ListView — selection wash clamps to the live tail across a shrink.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn framedump_listview_selection_wash_clamps_across_shrink() {
    let (p_before, p_stale, p_reclamp) = on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let model: Rc<VecModel<usize>> = Rc::new((0..N).collect::<Vec<_>>().into());
        let ctrl = ScrollController::new();
        let sel: Signal<Selection<usize>> = Signal::new(Selection::default());

        let model_root = Rc::clone(&model);
        let ctrl_root = ctrl.clone();
        let sel_root = sel.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                list_view(Rc::clone(&model_root), |_v: &usize, _| FillRow)
                    .row_height(ROW_H)
                    .selection(sel_root, |v: &usize| *v)
                    .scroll(ctrl_root.clone())
                    .width(Dimension::Px(300.0))
                    .height(Dimension::Px(220.0)),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 30;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Scroll to the tail window, select a high row (95).
        ctrl.scroll_to_bottom();
        sel.update(|s| s.click(95));
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let p_before = dump_dir().join("listview_1_before_shrink_bottom_row95_selected/frame.png");
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/E/listview_1_before_shrink_bottom_row95_selected",
        )
        .expect("scenario dump");

        // Shrink 100 → 20 with a stale bottom offset: the tail window overhangs
        // the model, so the body clamps to the live rows (the wash must vanish).
        while model.len() > 20 {
            model.remove(model.len() - 1);
        }
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let p_stale = dump_dir().join("listview_2_after_shrink_stale_offset/frame.png");
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/E/listview_2_after_shrink_stale_offset",
        )
        .expect("scenario dump");

        // Re-clamp to the new tail (the wrapping-ScrollArea recovery): the live
        // rows come back on screen; the stale selection 95 stays unpainted.
        ctrl.scroll_to_bottom();
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let p_reclamp = dump_dir().join("listview_3_after_reclamp_live_tail/frame.png");
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/E/listview_3_after_reclamp_live_tail",
        )
        .expect("scenario dump");

        (p_before, p_stale, p_reclamp)
    });

    for p in [&p_before, &p_stale, &p_reclamp] {
        assert!(nonempty(p), "framedump not written: {}", p.display());
    }
}

// A removable-row TableModel (mirrors the tableview witness fixture).
#[derive(Clone)]
struct FdTableModel {
    rows: Rc<std::cell::RefCell<Vec<usize>>>,
    columns: Rc<Vec<ColumnSpec<u8>>>,
    notifier: Notifier<TableChange>,
}
impl FdTableModel {
    fn new(n: usize) -> Self {
        Self {
            rows: Rc::new(std::cell::RefCell::new((0..n).collect())),
            columns: Rc::new(vec![ColumnSpec::new(0u8, "A", ColumnWidth::Fixed(280.0))]),
            notifier: Notifier::<TableChange>::new(),
        }
    }
    fn shrink_to(&self, target: usize) {
        let removed;
        {
            let mut r = self.rows.borrow_mut();
            removed = r.len().saturating_sub(target);
            r.truncate(target);
        }
        if removed > 0 {
            self.notifier.notify(&TableChange::RowsRemoved {
                start: target,
                len: removed,
            });
        }
    }
}
impl TableModel for FdTableModel {
    type Item = usize;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        self.rows.borrow().len()
    }
    fn columns_untracked(&self) -> &[ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: u8) -> Option<usize> {
        self.rows.borrow().get(row).copied()
    }
}

impl openapp_model::ModelPublisher for FdTableModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// TableView — selection wash clamps to the live tail across a shrink.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn framedump_tableview_selection_wash_clamps_across_shrink() {
    let (p_before, p_stale, p_reclamp) = on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let model = FdTableModel::new(N);
        let handle = model.clone();
        let ctrl = ScrollController::new();
        let sel: Signal<openapp_model::Selection<usize>> =
            Signal::new(openapp_model::Selection::default());

        let ctrl_root = ctrl.clone();
        let sel_root = sel.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                table_view(model.clone())
                    .row_height(ROW_H)
                    .cell_template(|_r, _c, _i: &usize| FillRow)
                    .selection(sel_root, |table_row| table_row.index())
                    .scroll(ctrl_root.clone())
                    .width(Dimension::Px(300.0))
                    .height(Dimension::Px(220.0)),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 30;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        ctrl.scroll_to_bottom();
        sel.set(openapp_model::Selection::single(95));
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let p_before = dump_dir().join("tableview_1_before_shrink_bottom_row95_selected/frame.png");
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/E/tableview_1_before_shrink_bottom_row95_selected",
        )
        .expect("scenario dump");

        handle.shrink_to(20);
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let p_stale = dump_dir().join("tableview_2_after_shrink_stale_offset/frame.png");
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/E/tableview_2_after_shrink_stale_offset",
        )
        .expect("scenario dump");

        ctrl.scroll_to_bottom();
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let p_reclamp = dump_dir().join("tableview_3_after_reclamp_live_tail/frame.png");
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/E/tableview_3_after_reclamp_live_tail",
        )
        .expect("scenario dump");

        (p_before, p_stale, p_reclamp)
    });

    for p in [&p_before, &p_stale, &p_reclamp] {
        assert!(nonempty(p), "framedump not written: {}", p.display());
    }
}
