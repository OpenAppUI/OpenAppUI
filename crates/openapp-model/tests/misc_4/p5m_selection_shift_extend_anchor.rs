//! W-50.4 — shift-extend builds the contiguous range from the stored anchor
//! [BitSet range + anchor read].
//!
//! Band-aid-immune observable: in `Multiple`, `click(2)` records `anchor = 2`
//! and selects `{2}`; `shift_click(5)` then fills the contiguous `[2..=5]`
//! range. Read off the backing BitSet: `is_selected(2) && is_selected(3) &&
//! is_selected(4) && is_selected(5) && len() == 4`, AND `anchor() == Some(2)`
//! (the anchor is **unchanged** by `shift_click`, DD-E). The `{2,3,4,5}`
//! membership can only arise from reading the real stored anchor and filling
//! `[min, max]`.
//!
//! RED against: a stub with no anchor state (cannot produce `{2,3,4,5}` — no `2`
//! to anchor on); an impl that inserts only `pos` (gives `len()==2`, missing 3
//! and 4); an impl that moves the anchor on shift (fails `anchor()==Some(2)`).
//!
//! Greened by: `click` records `anchor = Some(2)`; `shift_click` reads the
//! anchor and inserts every position in `[min(anchor,pos), max(anchor,pos)]`
//! without moving it (`docs/MODEL_VIEW.md:246-252` + DD-E).

use openapp_model::{Selection, SelectionMode};

#[test]
fn shift_click_fills_contiguous_range_from_anchor_without_moving_it() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);

    sel.click(2);
    assert_eq!(sel.anchor().copied(), Some(2), "click(2) records anchor 2");
    assert!(sel.contains(&2) && sel.len() == 1, "click(2) selects {{2}}");

    sel.shift_click(5, 0..usize::MAX);

    // The full contiguous [2..=5] range is now selected.
    assert!(sel.contains(&2), "2 in range");
    assert!(sel.contains(&3), "3 filled by shift-extend");
    assert!(sel.contains(&4), "4 filled by shift-extend");
    assert!(sel.contains(&5), "5 in range");
    assert_eq!(sel.len(), 4, "contiguous [2..=5] is exactly four positions");

    // shift_click READS the anchor, never WRITES it (DD-E).
    assert_eq!(
        sel.anchor().copied(),
        Some(2),
        "shift_click leaves the anchor at 2 (read-only)"
    );
}
