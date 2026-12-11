//! Phase 6.2-AppShellFoundations — AIRTIGHT regression witness for flex
//! container (`Row` / `Column`) gap finitization.
//!
//! This is the residual same-bug-class as the Grid finitize cluster
//! (`harden_p62_grid_finitize_and_clamp`, ledger grid_gap-4): the flex gap
//! path stored `Row::gap` / `Column::gap` RAW, so a non-finite / negative
//! computed gap (e.g. a gap derived from a `NaN`/`+Inf` calculation) would
//! leak a non-finite position — or a backward overlap — into the committed
//! bounds reaching paint. The fix floors the gap at the builder ingestion
//! boundary (`is_finite() ? max(0.0) : 0.0`), the `Grid::gap` `finitize_length`
//! idiom applied to the flex path.
//!
//! Every assertion reads a GENUINE downstream observable — a child's absolute
//! origin/size from `runtime.bounds_for_test_support()` after a REAL
//! `Runtime::layout(viewport)` — NOT a return value, NOT source text. The
//! harness mirrors `harden_p62_grid_finitize_and_clamp::production_child_rects`
//! (`on_main` + `SignalScope` + `Runtime` + `bounds_for_test_support`).
//!
//! AP#18 revert-replay: reverting the `Row::gap` / `Column::gap` floor re-leaks
//! `origin == NaN/inf` for the NaN/Inf gap cases and re-overlaps child 1 onto
//! child 0 for the negative-gap case — each assertion fails on the unfixed
//! builder.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use crate::common::{on_main, test_box};
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, Widget, WidgetId};
use openapp_widgets::{column, row};

/// Lay `root` out on the production connected solve and return its direct
/// children's committed rects, in `children()` order. Must run under `on_main`.
fn child_rects(root: impl FnOnce() -> Box<dyn Widget>, viewport: Size) -> Vec<Rect> {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(11).unwrap()));
        let root = runtime.scope_run(root);
        let (root_id, _h) = runtime.insert_dyn_scoped(root);
        runtime.set_root(root_id);
        runtime.layout(viewport);

        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("flex root present in arena")
            .children(&mut child_ids);

        let bounds = runtime.bounds_for_test_support();
        child_ids.iter().filter_map(|id| bounds.get(*id)).collect()
    })
}

fn assert_all_finite(rects: &[Rect], ctx: &str) {
    assert!(!rects.is_empty(), "{ctx}: expected committed child rects");
    for r in rects {
        assert!(
            r.origin.x.is_finite()
                && r.origin.y.is_finite()
                && r.size.width.is_finite()
                && r.size.height.is_finite(),
            "{ctx}: non-finite child rect leaked through the flex solve: {r:?}"
        );
    }
}

#[test]
fn row_gap_nan_yields_finite_child_origins() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    row()
                        .gap(f32::NAN)
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            Size {
                width: 300.0,
                height: 100.0,
            },
        );
        // RED on the unfixed builder: a NaN gap makes child 1's x == NaN.
        assert_all_finite(&rects, "row gap=NaN");
    });
}

#[test]
fn row_gap_inf_yields_finite_child_origins() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    row()
                        .gap(f32::INFINITY)
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            Size {
                width: 300.0,
                height: 100.0,
            },
        );
        // RED on the unfixed builder: an +Inf gap makes child 1's x == inf.
        assert_all_finite(&rects, "row gap=+Inf");
    });
}

#[test]
fn row_gap_negative_does_not_overlap() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    row()
                        .gap(-50.0)
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            Size {
                width: 300.0,
                height: 100.0,
            },
        );
        assert_all_finite(&rects, "row gap=-50");
        assert!(rects.len() >= 2, "need two children to check overlap");
        let first_right = rects[0].origin.x + rects[0].size.width;
        // RED on the unfixed builder: gap=-50 pulls child 1 left by 50 →
        // origin.x < first_right (a backward overlap). Floored to 0 → adjacent.
        assert!(
            rects[1].origin.x >= first_right - 0.5,
            "negative row gap overlapped child 1 (x={}) onto child 0 (right={})",
            rects[1].origin.x,
            first_right
        );
    });
}

#[test]
fn column_gap_nan_yields_finite_child_origins() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    column()
                        .gap(f32::NAN)
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            Size {
                width: 100.0,
                height: 300.0,
            },
        );
        assert_all_finite(&rects, "column gap=NaN");
    });
}

#[test]
fn column_gap_negative_does_not_overlap() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    column()
                        .gap(-50.0)
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            Size {
                width: 100.0,
                height: 300.0,
            },
        );
        assert_all_finite(&rects, "column gap=-50");
        assert!(rects.len() >= 2, "need two children to check overlap");
        let first_bottom = rects[0].origin.y + rects[0].size.height;
        assert!(
            rects[1].origin.y >= first_bottom - 0.5,
            "negative column gap overlapped child 1 (y={}) onto child 0 (bottom={})",
            rects[1].origin.y,
            first_bottom
        );
    });
}
