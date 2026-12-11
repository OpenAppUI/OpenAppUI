//! [`MemoEq`](openapp_geo::MemoEq) declarations for this crate's public value
//! types — what makes them usable as an `openapp_signals::derived` output.
//!
//! `derived` memoizes on a **total** equality (reflexive, `NaN` included)
//! rather than `PartialEq`, because `NaN != NaN` permanently defeated the memo
//! (adversarial finding P1). [`reflexive_eq!`](openapp_geo::reflexive_eq)
//! declares an [`Eq`] type (it will not accept a float-bearing one);
//! [`memo_eq_fields!`](openapp_geo::memo_eq_fields) compares a float-bearing
//! struct **field-wise**, pinning the field list against drift.
//!
//! The candidate set is exactly this crate's `pub` types that are
//! `Clone + PartialEq` — `derived`'s bound is `T: Clone + MemoEq`, so a
//! non-`Clone` type can never be a `derived` output. That excludes
//! `GridEditController` / `ReactiveCells` / `CellEditorMount` (controllers and
//! registries, not values) and `GridWindow<'_>` (a `Copy` BORROWED view with no
//! `PartialEq` at all).
//!
//! # Why this crate is in the tier at all
//!
//! A grid app's most natural `derived` is over a SELECTION — "how many cells
//! are selected", "is the active cell inside a frozen band", "what is the
//! visible row range" — and the values those closures return are
//! [`Selection2D`](crate::engine::Selection2D) /
//! [`VisibleGrid`](crate::engine::VisibleGrid), owned HERE (the cell address,
//! `openapp_model::CellAddr`, is blessed in openapp-model). The orphan rule forbids an
//! application implementing a framework trait for a framework type, so if this
//! crate stayed silent those closures would be locked out of plain `derived`
//! with no app-side repair — exactly the N2/P1 reach defect the partition gate
//! (`openapp/tests/fix_n2p1_framework_types_flow_through_plain_derived.rs`)
//! exists to catch.
//!
//! # The two declarations that are NOT here
//!
//! [`AxisMetrics`](crate::engine::AxisMetrics) and
//! [`Selection2D`](crate::engine::Selection2D) hold PRIVATE fields, which
//! `memo_eq_fields!`'s exhaustive destructuring cannot name from this module.
//! Their declarations live beside their structs — in `engine/axis.rs` and
//! `engine/selection.rs` — and are exercised by the tests at the bottom of this
//! file so the split does not become a hiding place.
//!
//! Adding a public value type to this crate? Add it here in the same change.

use openapp_geo::{memo_eq_fields, reflexive_eq};

use crate::engine::selection::SelectionAxis;
use crate::engine::{CellDirection, Frozen, FrozenLayout, VisibleGrid};

// Float-free and `Eq`: the derived `==` is already total.
reflexive_eq!(
    SelectionAxis,
    // Card `w7-11`: `CellRect` is openapp-model's now; its `MemoEq` is
    // declared there.
    CellDirection,
    Frozen,
);

// `VisibleGrid` earns the marker on its own `Eq` even though its fields are
// `Range<usize>` / `Option<CellAddr>` — the blanket
// `impl<T: ReflexiveEq> MemoEq for T` needs the marker on the WHOLE type, not
// on each field, so no `Range` impl is required anywhere. The umbrella does
// not export the engine's visible window, so the impl stays off the
// documented surface (no public API line names a type no app can name).
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for VisibleGrid {}

// `FrozenLayout` carries eight `Rect`/`Point` fields — that is `f32`, so `==`
// goes irreflexive the moment a viewport extent is `NaN` (a zero-extent
// division upstream is all it takes). Field-wise, with every field public and
// therefore nameable from here.
memo_eq_fields!(FrozenLayout {
    corner,
    frozen_row,
    frozen_col,
    body,
    corner_band,
    frozen_row_band,
    frozen_col_band,
    body_band,
    corner_offset,
    frozen_row_offset,
    frozen_col_offset,
    body_offset
});

#[cfg(test)]
mod tests {
    use openapp_geo::space::{Local, Point, Rect};
    use openapp_geo::{MemoEq, Size};

    use crate::engine::{AxisMetrics, CellDirection, Selection2D, VisibleGrid};
    use openapp_model::CellAddr;

    fn nan_rect() -> Rect<Local> {
        Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: f32::NAN,
                height: 10.0,
            },
        }
    }

    fn grid(rows: std::ops::Range<usize>, cols: std::ops::Range<usize>) -> VisibleGrid {
        VisibleGrid {
            rows,
            cols,
            pinned: None,
        }
    }

    #[test]
    fn frozen_layout_is_reflexive_on_a_nan_band() {
        let g = grid(0..2, 0..2);
        let l = crate::engine::FrozenLayout {
            corner: g.clone(),
            frozen_row: g.clone(),
            frozen_col: g.clone(),
            body: g.clone(),
            corner_band: nan_rect(),
            frozen_row_band: nan_rect(),
            frozen_col_band: nan_rect(),
            body_band: nan_rect(),
            corner_offset: Point::new(0.0, 0.0),
            frozen_row_offset: Point::new(0.0, 0.0),
            frozen_col_offset: Point::new(0.0, 0.0),
            body_offset: Point::new(0.0, 0.0),
        };
        // `PartialEq` says a NaN-banded layout differs from ITSELF — which is
        // the whole of finding P1. `MemoEq` must not.
        assert!(l != l, "precondition: the NaN band makes `==` irreflexive");
        assert!(l.memo_eq(&l));

        // No over-suppression: a genuinely changed sibling field is still seen
        // ACROSS the NaN.
        let moved = crate::engine::FrozenLayout {
            body_offset: Point::new(7.0, 0.0),
            ..l.clone()
        };
        assert!(!l.memo_eq(&moved));
    }

    #[test]
    fn axis_metrics_is_reflexive_on_a_nan_extent() {
        // Declared IN `engine/axis.rs` (private fields); pinned from here so
        // the out-of-file declaration cannot silently disappear.
        let mut a = AxisMetrics::new(4, 20.0);
        a.set_extent(1, f32::NAN);
        assert!(
            a != a,
            "precondition: the NaN override makes `==` irreflexive"
        );
        assert!(a.memo_eq(&a));

        let mut b = a.clone();
        b.set_extent(2, 33.0);
        assert!(!a.memo_eq(&b), "a changed sibling track is still seen");
    }

    #[test]
    fn selection_2d_reaches_the_tier() {
        // Declared IN `engine/selection.rs` (private fields). Float-free, so
        // the interesting property is only that it IS in the tier — the app
        // closure `derived(move || sheet.selection())` compiles.
        let mut s = Selection2D::default();
        s.click(CellAddr::new(1, 1));
        assert!(s.memo_eq(&s.clone()));

        let mut t = s.clone();
        t.move_active(CellDirection::Down, false);
        assert!(!s.memo_eq(&t));
    }

    #[test]
    fn visible_grid_and_the_eq_leaves_reach_the_tier() {
        let g = grid(0..3, 2..5);
        assert!(g.memo_eq(&g.clone()));
        assert!(!g.memo_eq(&grid(0..3, 2..6)));
        assert!(CellAddr::new(0, 0).memo_eq(&CellAddr::default()));
    }
}
