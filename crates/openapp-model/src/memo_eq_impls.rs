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
//! non-`Clone` type can never be a `derived` output.
//!
//! Adding a public value type to this crate? Add it here in the same change.

use openapp_geo::{reflexive_eq, MemoEq};

use crate::cell_value::{CellKind, CellValue};
use crate::grid::{CellAddr, CellRect};
use crate::list::ListChange;
use crate::selection::SelectionMode;
use crate::table::{ColumnWidth, SortOrder};

// `CellAddr` (`Eq`, all-`u32`) — blessed here so a `derived(|| (block, addr))`
// output (RichDocArea's G115 published live cell) memoizes on total equality.
reflexive_eq!(
    CellAddr,
    // Card `w7-11`: THE cell rectangle (moved here from openapp-grid's engine
    // with the type) — `Eq`, all-`u32`.
    CellRect,
    CellKind,
    ListChange,
    SelectionMode,
    crate::PageLimits,
    crate::PageRetention,
    crate::PageSide,
    crate::PageReceipt,
    crate::PageAdmissionError,
    SortOrder
);

impl<T: MemoEq, C: MemoEq> MemoEq for crate::Page<T, C> {
    fn memo_eq(&self, other: &Self) -> bool {
        self.items.memo_eq(&other.items)
            && self.next.memo_eq(&other.next)
            && self.previous.memo_eq(&other.previous)
            && self.total.memo_eq(&other.total)
    }
}
impl<Q: MemoEq, C: MemoEq> MemoEq for crate::PageRequest<Q, C> {
    fn memo_eq(&self, other: &Self) -> bool {
        self.query.memo_eq(&other.query)
            && self.continuation.memo_eq(&other.continuation)
            && self.limit == other.limit
            && self.side == other.side
    }
}

// `ColumnSort<Id>` — `Eq` over an `Eq` column id, so a `derived` over a
// table's sort memoizes on total equality.
impl<Id: Eq> openapp_geo::ReflexiveEq for crate::table::ColumnSort<Id> {}

// `Selection<K>` (card `w5-24`) — `Eq` over `Eq` keys (set equality, see its
// `PartialEq`), so a `derived` over a selection memoizes on total equality.
impl<K: Clone + Eq + std::hash::Hash + 'static> openapp_geo::ReflexiveEq
    for crate::selection::Selection<K>
{
}

/// Variant-wise; the `Float` payload goes through [`f64::memo_eq`] so a `NaN`
/// cell is reflexive, and a variant change always compares unequal.
impl MemoEq for CellValue {
    fn memo_eq(&self, other: &Self) -> bool {
        use CellValue::*;
        match (self, other) {
            (Text(a), Text(b)) => a.memo_eq(b),
            (Int(a), Int(b)) => a.memo_eq(b),
            (Float(a), Float(b)) => a.memo_eq(b),
            (Bool(a), Bool(b)) => a.memo_eq(b),
            _ => false,
        }
    }
}

/// Variant-wise; `Fixed`'s `f32` goes through the float impl.
impl MemoEq for ColumnWidth {
    fn memo_eq(&self, other: &Self) -> bool {
        use ColumnWidth::*;
        match (self, other) {
            (Fixed(a), Fixed(b)) => a.memo_eq(b),
            (Flex(a), Flex(b)) => a.memo_eq(b),
            (Auto, Auto) => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_value_float_is_reflexive_on_nan() {
        assert!(CellValue::Float(f64::NAN).memo_eq(&CellValue::Float(f64::NAN)));
        assert!(!CellValue::Float(f64::NAN).memo_eq(&CellValue::Int(0)));
    }

    #[test]
    fn column_width_is_reflexive_on_nan() {
        assert!(ColumnWidth::Fixed(f32::NAN).memo_eq(&ColumnWidth::Fixed(f32::NAN)));
        assert!(!ColumnWidth::Fixed(f32::NAN).memo_eq(&ColumnWidth::Auto));
    }
}
