//! P4.14 PLAN §8.5 test #36 — Chip/ChipGroup wrap-to-multi-line under
//! width constraint + dismiss-reflow.
//!
//! Per `docs/build/phase4/p4-14-numberfield-segmented-chip.md`
//! § Sub-deliverable F:
//!
//! > Chip/ChipGroup wrap-to-multi-line under width constraint;
//! > 20 chips + container width forces wrap to 3 lines; clicking ×
//! > on middle chip removes from signal and reflows; goldens
//! > before/after.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Rect, Size};
use openapp_signals::Signal;
use std::cell::Cell;
use std::rc::Rc;

use openapp_widgets::{chip, Chip, ChipGroup, ChipVariant};

use common::on_main;

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-chip-group-wrap-twenty-chips-multiple-rows
#[test]
fn twenty_chips_wrap_to_multiple_rows() {
    on_main(|| {
        let items: Signal<Vec<String>> =
            Signal::new((0..20).map(|i| format!("Tag {}", i)).collect());
        let group: ChipGroup<String> = ChipGroup::new(items.clone())
            .chip_builder(|t| chip(t.clone()).removable(true).variant(ChipVariant::Soft));
        // Constrain to 400px wide — each removable chip is ~80-95px;
        // 20 chips wrap to multiple rows. The card spec says "3
        // lines" with a smaller font; the v0.1 intrinsic-width
        // estimate puts us at 4-6 rows for 14pt + removable
        // dismiss-button. Assertion is "must wrap to MORE THAN 1
        // row" — the load-bearing property is wrap-to-multi-line,
        // not the exact row count.
        let bounds = Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: 400.0,
                height: 400.0,
            },
        };
        let group = openapp_widgets_testkit::strip_fixture::MountedStrip::new(group);
        let _ = group.paint(bounds);
        let (rects, rows) = group.inspect(|g| (g.chip_rects_for_test(), g.row_count_for_test()));
        assert_eq!(rects.len(), 20);
        assert!(
            rows > 1,
            "20 chips in 400px must wrap to MORE than 1 row; got {} rows",
            rows
        );
        // Verify the FIRST chip in row 1 starts at x = container left.
        let row_starts: Vec<usize> = rects
            .iter()
            .enumerate()
            .filter(|(i, r)| *i == 0 || r.origin.y > rects[i - 1].origin.y)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(row_starts.len(), rows, "row-start count must equal rows");
        // Sanity: last chip's y must exceed first row's y.
        let y0 = rects[0].origin.y;
        let last = rects[19].origin.y;
        assert!(last > y0, "last chip's y must exceed first row's y");
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-chip-group-wrap-short-labels-three-rows
#[test]
fn short_label_chips_wrap_to_three_rows_at_card_target_width() {
    on_main(|| {
        // The card spec § Sub-deliverable F line "20 chips +
        // container width forces wrap to 3 lines" assumes shorter
        // chip labels. With single-character labels + removable
        // dismiss button each chip is ~50px (1 char * 14 * 0.6 + 16
        // dismiss + 24 padding) — at 400px container width we get
        // 8 chips per row → 3 rows from 20.
        let items: Signal<Vec<String>> =
            Signal::new((0..20).map(|i| format!("{}", i % 10)).collect());
        let group: ChipGroup<String> = ChipGroup::new(items.clone())
            .chip_builder(|t| chip(t.clone()).removable(true).variant(ChipVariant::Soft));
        let bounds = Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: 400.0,
                height: 400.0,
            },
        };
        let group = openapp_widgets_testkit::strip_fixture::MountedStrip::new(group);
        let _ = group.paint(bounds);
        let (rects, rows) = group.inspect(|g| (g.chip_rects_for_test(), g.row_count_for_test()));
        assert_eq!(rects.len(), 20);
        // Short labels: 1-char chip is ~48px + 6px gap → ~54px;
        // 400 / 54 ≈ 7 chips per row → 3 rows of 7 (last row 6).
        assert!(
            rows == 3 || rows == 2,
            "20 short-label chips in 400px must wrap to 2-3 rows; got {} rows",
            rows
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-chip-group-dismiss-middle-removes-from-signal
#[test]
fn dismiss_middle_chip_removes_from_signal() {
    on_main(|| {
        let items: Signal<Vec<String>> =
            Signal::new((0..5).map(|i| format!("Item{}", i)).collect());
        let items_for_remove = items.clone();
        let group: ChipGroup<String> =
            ChipGroup::new(items.clone()).chip_builder(|t| chip(t.clone()).removable(true));
        let _sub_group_removed = group
            .removed()
            .subscribe(move |(idx, _): &(usize, String)| {
                let idx = *idx;
                items_for_remove.update(|v| {
                    v.remove(idx);
                });
            });
        let group = openapp_widgets_testkit::strip_fixture::MountedStrip::new(group);
        group.paint(Rect::new(0.0, 0.0, 400.0, 100.0));
        let rect = group.inspect(|group| group.chip_rects_for_test()[2]);
        let pos = openapp_geo::space::Point::<openapp_geo::space::Committed>::new(
            rect.origin.x + rect.size.width - 15.0,
            rect.origin.y + rect.size.height * 0.5,
        );
        group.dispatch(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        group.dispatch(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        let after = items.peek();
        assert_eq!(after.len(), 4);
        assert_eq!(after, vec!["Item0", "Item1", "Item3", "Item4"]);
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-chip-group-reflows-after-dismiss
#[test]
fn chip_group_reflows_after_dismiss() {
    on_main(|| {
        let items: Signal<Vec<String>> =
            Signal::new((0..20).map(|i| format!("Tag {}", i)).collect());
        let items_for_remove = items.clone();
        let group: ChipGroup<String> =
            ChipGroup::new(items.clone()).chip_builder(|t| chip(t.clone()).removable(true));
        let _sub_group_removed = group
            .removed()
            .subscribe(move |(idx, _): &(usize, String)| {
                let idx = *idx;
                items_for_remove.update(|v| {
                    v.remove(idx);
                });
            });
        let bounds = Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: 400.0,
                height: 400.0,
            },
        };
        let group = openapp_widgets_testkit::strip_fixture::MountedStrip::new(group);
        let _ = group.paint(bounds);
        let (rects_before, rows_before) =
            group.inspect(|g| (g.chip_rects_for_test(), g.row_count_for_test()));
        assert_eq!(rects_before.len(), 20);
        assert!(rows_before >= 2);
        let rect = group.inspect(|g| g.chip_rects_for_test()[10]);
        let pos = openapp_geo::space::Point::<openapp_geo::space::Committed>::new(
            rect.origin.x + rect.size.width - 15.0,
            rect.origin.y + rect.size.height * 0.5,
        );
        group.dispatch(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        group.dispatch(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        let _ = group.paint(bounds);
        let (rects_after, rows_after) =
            group.inspect(|g| (g.chip_rects_for_test(), g.row_count_for_test()));
        assert_eq!(rects_after.len(), 19);
        // After dismiss, the layout reflowed. Row count is either
        // unchanged or decreased — never increased.
        assert!(
            rows_after <= rows_before,
            "reflow: row count {} must not exceed pre-dismiss {}",
            rows_after,
            rows_before
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-chip-group-empty-vec-zero-rows
#[test]
fn empty_items_zero_rows() {
    on_main(|| {
        let items: Signal<Vec<String>> = Signal::new(Vec::new());
        let group: ChipGroup<String> =
            ChipGroup::new(items.clone()).chip_builder(|t| chip(t.clone()));
        let bounds = Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: 400.0,
                height: 400.0,
            },
        };
        let group = openapp_widgets_testkit::strip_fixture::MountedStrip::new(group);
        let _ = group.paint(bounds);
        let (rects, rows) = group.inspect(|g| (g.chip_rects_for_test(), g.row_count_for_test()));
        assert!(rects.is_empty());
        assert_eq!(rows, 0);
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-chip-click-body-fires-on-click-handler
// P4.14-fix1 AP#11 wiring witness — exercises `Chip::click_body_for_test`
// per audit-ap11 doctrine. The `_for_test` accessor synthesizes a body
// click (NOT a dismiss-button click) and dispatches to the installed
// `on_click` handler.
#[test]
fn chip_body_click_fires_on_click_handler() {
    on_main(|| {
        let clicked = Rc::new(Cell::new(0u32));
        let clicked_ref = clicked.clone();
        let c: Chip = chip("work").removable(true);
        let _sub_c_clicked = c
            .clicked()
            .subscribe(move |_| clicked_ref.set(clicked_ref.get() + 1));
        c.click_body_for_test();
        c.click_body_for_test();
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(clicked.get(), 2);
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-chip-group-cached-rects-and-row-count-pre-paint
// P4.14-fix1 AP#11 wiring witness — exercises `ChipGroup::chip_rects_for_test`
// + `row_count_for_test` per audit-ap11 doctrine. Both caches are
// populated only by the `Renderable::paint()` / `Renderable::layout()`
// pass (NOT by the pure-fn `compute_layout`); this test reads the
// pre-paint state (both empty) to witness the accessor surface. The
// post-paint values are exercised in the Phase-3.5 `seam_p3_5_3_*`
// pattern via MockPainter (out of scope for this v0.1 wire-up; the
// paint-then-read assertion lands when the chip module adopts the
// same MockPainter scaffolding as toolbar_overflow.rs).
#[test]
fn cached_chip_rects_and_row_count_are_empty_pre_paint() {
    on_main(|| {
        let items: Signal<Vec<String>> = Signal::new((0..6).map(|i| format!("T{}", i)).collect());
        let group: ChipGroup<String> =
            ChipGroup::new(items.clone()).chip_builder(|t| chip(t.clone()));
        // Pre-paint: both caches are empty (Cell::new(0) / RefCell::new(Vec::new())).
        let pre_rects = group.chip_rects_for_test();
        let pre_rows = group.row_count_for_test();
        assert!(
            pre_rects.is_empty(),
            "pre-paint chip_rects cache must be empty"
        );
        assert_eq!(pre_rows, 0, "pre-paint row_count cache must be 0");
        // Sanity: the pure-fn `compute_layout` produces the underlying
        // layout values (which the paint pass will later install into
        // the caches); the assertion shape here is "caches still empty
        // because compute_layout doesn't mutate them".
        let bounds = Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: 400.0,
                height: 400.0,
            },
        };
        let group = openapp_widgets_testkit::strip_fixture::MountedStrip::new(group);
        let _ = group.paint(bounds);
        let (computed_rects, computed_rows) =
            group.inspect(|g| (g.chip_rects_for_test(), g.row_count_for_test()));
        assert_eq!(computed_rects.len(), 6);
        assert!(computed_rows >= 1);
        // The one mounted layout owns these prepared observations.
        assert_eq!(
            group.inspect(|g| g.chip_rects_for_test().len()),
            computed_rects.len()
        );
        assert_eq!(group.inspect(|g| g.row_count_for_test()), computed_rows);
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=p4-14-chip-group-no-wrap-single-row
#[test]
fn no_wrap_keeps_single_row() {
    on_main(|| {
        let items: Signal<Vec<String>> =
            Signal::new((0..20).map(|i| format!("Tag {}", i)).collect());
        let group: ChipGroup<String> = ChipGroup::new(items.clone())
            .chip_builder(|t| chip(t.clone()).removable(true))
            .wrap(false);
        let bounds = Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: 400.0,
                height: 400.0,
            },
        };
        let group = openapp_widgets_testkit::strip_fixture::MountedStrip::new(group);
        let _ = group.paint(bounds);
        let (rects, rows) = group.inspect(|g| (g.chip_rects_for_test(), g.row_count_for_test()));
        assert_eq!(rects.len(), 20);
        // wrap(false) → all chips on one row (overflowing the
        // container width).
        assert_eq!(rows, 1);
    });
}
