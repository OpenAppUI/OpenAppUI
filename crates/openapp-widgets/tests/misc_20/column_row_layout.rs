//! PLAN §8.2 widgets #3 — Column/Row gap + alignment proptest.
//!
//! Random child intrinsic sizes; vertical Column with random gap;
//! `AlignItems` modes (Start/Center/End/Stretch) produce documented
//! bounding rects. Per the P1.8 card §"Tests required" + Q25, the
//! generators are tile-grid / parameter-grid (not rejection-sampling
//! — that hangs the shrinker).
//!
//! The harness drives Phase-1 widgets through the `__test-support`
//! variant of `LayoutCtxExt::flex` so child rects are observable.
//!
//! Foreign-type discipline: `taffy::TaffyTree` references are
//! confined to `tests/common/mod.rs`; this file names only
//! `openapp-*` types. Q18 exemption applies (__test-support gate).

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_layout::AlignItems;
use openapp_widgets::{column, row};
use proptest::prelude::*;

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use common::{lay_out_column, lay_out_row, on_main, test_box, ColumnRowLayout};

// Tolerance for layout-engine output. Taffy rounds to whole pixels by
// default (its `use_rounding` field defaults to `true`); successive
// rounded boundaries can drift up to ~1.0 px each, so we allow a 2.0
// px window for stacked-position assertions. Cross-axis assertions
// (centering, stretch) don't compound across multiple rounded
// boundaries and tolerate the smaller 1.0 window.
const EPS_STACK: f32 = 2.0;
const EPS_CROSS: f32 = 1.0;

proptest! {
    #![proptest_config(ProptestConfig {
        // Phase-1 budget: 32 cases per test is the workspace pin per
        // existing P1.4/P1.5 hit-test/dispatch proptest harnesses.
        cases: 32,
        // Default failure_persistence — proptest writes regression
        // seeds to `tests/proptest-regressions/` if a case fails.
        ..ProptestConfig::default()
    })]

    /// PLAN §8.2 widgets #3 — Column with `AlignItems::Start` lays
    /// children out vertically at `origin.x = 0`, with each successive
    /// child stacked below the previous by `prev.height + gap`.
    #[test]
    fn column_lays_out_children_with_gap_and_alignment_start(
        n in 1usize..6,
        gap in 0.0f32..50.0,
        widths in proptest::collection::vec(10.0f32..200.0, 6),
        heights in proptest::collection::vec(10.0f32..200.0, 6),
        container_w in 100.0f32..1000.0,
    ) {
        let count = n.min(widths.len()).min(heights.len());
        let widths_for_test = widths.clone();
        let heights_for_test = heights.clone();
        let layout: ColumnRowLayout = on_main(move || {
            let col = move || {
                let mut col = column().gap(gap).align(AlignItems::Start);
                for i in 0..count {
                    col = col.child(test_box(widths_for_test[i], heights_for_test[i]));
                }
                col
            };
            lay_out_column(col, BoxConstraints {
                min: Size::default(),
                // Use a finite max-height (Taffy's `Definite` available-
                // space requires it). The Column's main axis is height;
                // we pin a generous 5000.0 ceiling so the children
                // don't get clamped.
                max: Size { width: container_w, height: 5000.0 },
            })
        });

        let rects = layout.child_rects();
        prop_assert_eq!(rects.len(), count,
            "expected {} children, got {}", count, rects.len());
        // For AlignItems::Start: every child's origin.x == 0 (no
        // padding configured; left-edge alignment).
        for r in rects {
            prop_assert!(r.origin.x.abs() < EPS_CROSS,
                "expected origin.x = 0, got {}", r.origin.x);
        }
        // Children stack: child[i+1].origin.y == child[i].origin.y +
        // child[i].size.height + gap. Taffy whole-pixel rounding may
        // shift the boundary by up to ~1 px per rounded coordinate;
        // EPS_STACK absorbs the compounded drift.
        for pair in rects.windows(2) {
            let expected = pair[0].origin.y + pair[0].size.height + gap;
            let actual = pair[1].origin.y;
            prop_assert!((actual - expected).abs() < EPS_STACK,
                "child stack drift: expected origin.y = {}, got {}",
                expected, actual);
        }
    }

    /// Cross-axis alignment `AlignItems::Center` centers a short child
    /// vertically inside a row whose tallest child sets the cross-axis
    /// extent. Child[0] is tall; child[1] is short → child[1].origin.y
    /// = (tall - short) / 2 (within EPS).
    #[test]
    fn row_align_items_center_centers_short_children(
        tall in 60.0f32..200.0,
        short in 10.0f32..50.0,
    ) {
        let layout = on_main(move || {
            let row = move || row()
                .align(AlignItems::Center)
                .child(test_box(50.0, tall))
                .child(test_box(50.0, short));
            lay_out_row(row, BoxConstraints {
                min: Size::default(),
                max: Size { width: 1000.0, height: tall },
            })
        });

        let rects = layout.child_rects();
        prop_assert_eq!(rects.len(), 2);
        // Short child's origin.y is centered in the cross-axis range
        // [0, tall]: (tall - short) / 2.
        let expected_y = (tall - short) / 2.0;
        let actual_y = rects[1].origin.y;
        prop_assert!((actual_y - expected_y).abs() < EPS_CROSS,
            "expected origin.y = {}, got {}", expected_y, actual_y);
    }

    /// `AlignItems::Stretch` makes every child's cross-axis size match
    /// the container's cross-axis size. For a Column, that's the width;
    /// every child's `size.width` should equal `container_w`.
    ///
    /// sizing-ssot-32 note: post-S3 this Stretch mode is ALSO what a BARE
    /// `column()` (no `.align(..)`) now does by default (`DEFAULT_FLEX_CROSS_
    /// ALIGN = Stretch`). This arm keeps the explicit `.align(Stretch)` spelling
    /// and its assertions are unchanged.
    #[test]
    fn column_align_items_stretch_fills_cross_axis(
        widths in proptest::collection::vec(10.0f32..50.0, 1..5),
        container_w in 100.0f32..500.0,
    ) {
        let widths_for_test = widths.clone();
        let layout = on_main(move || {
            let widths_for_closure = widths_for_test.clone();
            let col = move || {
                let mut col = column().align(AlignItems::Stretch);
                for w in widths_for_closure.iter().copied() {
                    col = col.child(test_box(w, 30.0));
                }
                col
            };
            lay_out_column(col, BoxConstraints {
                min: Size::default(),
                max: Size { width: container_w, height: 5000.0 },
            })
        });

        let rects = layout.child_rects();
        // Stretch makes every child's width == container_w (within EPS).
        // Note: with the leaf style fixed to `Length(child_constraints
        // .max.width)`, the child's own `size.width` reports the leaf
        // dimension, not necessarily the stretched cross-axis width.
        // P1.7's bridge sizes leaves to their constraint max — Stretch
        // applies on top via `align_self`. The Phase-1 path reports
        // the child's intrinsic size in a definite leaf, so under
        // Stretch the leaf's computed cross-axis size matches the
        // container width.
        for r in rects {
            prop_assert!((r.size.width - container_w).abs() < EPS_CROSS,
                "stretched child size.width = {} (expected {})",
                r.size.width, container_w);
        }
    }
}
