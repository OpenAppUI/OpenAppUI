//! Gaps `selection.rs:204 shift reverse+eq`, `:199 shift Single`, `:214 shift
//! no-anchor` — the shift-extend paths the existing forward-only witness
//! (`p5m_selection_shift_extend_anchor`) leaves untested.
//!
//! `shift_click` in a multi-select mode (`:204-219`) builds the contiguous
//! `[min(anchor,pos), max(anchor,pos)]` range:
//!
//! ```ignore
//! let a: usize = anchor.into();
//! let (lo, hi) = (a.min(pos), a.max(pos));
//! for i in lo..=hi { self.selected.insert(i); }
//! ```
//!
//! Covered:
//!
//! - **Reverse direction** (anchor > pos): `click(7); shift_click(3)` must fill
//!   `{3,4,5,6,7}`, `len()==5`, anchor STILL 7. Kills `min`/`max` swapped (an
//!   empty `lo..=hi` when `lo > hi`) — the forward test cannot see this because
//!   forward keeps `lo <= hi` either way.
//! - **Equal endpoints** (anchor == pos): `click(4); shift_click(4)` → `{4}`,
//!   `len()==1`. Kills inclusive→exclusive `lo..hi` (would empty the set when
//!   `lo == hi`).
//! - **Single mode** (`:199`): `click(2); shift_click(9)` REPLACES → `{9}`,
//!   anchor moves to 9. Kills deletion of the `clear`/`insert`/`anchor`-write in
//!   the Single arm (a missing clear leaves `{2,9}`; a missing insert leaves
//!   `{}`; a missing anchor write leaves anchor at 2).
//! - **No-anchor degrade** (`:214`): a `shift_click` with no prior click inserts
//!   `pos` alone AND records the anchor, so a *second* `shift_click` then extends
//!   a real range. Kills deletion of the `insert`/`anchor` in the `None` arm
//!   and a `default 0` anchor (which would fill `[0..=pos]`).

use openapp_model::{Selection, SelectionMode};

/// Reverse-direction shift (anchor 7 > pos 3) fills the same `{3..=7}` range and
/// leaves the anchor at 7 — proving `min`/`max` order the endpoints.
#[test]
fn shift_click_backward_fills_range_and_keeps_anchor() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    sel.click(7);
    assert_eq!(sel.anchor().copied(), Some(7), "click(7) anchors at 7");
    assert!(sel.contains(&7) && sel.len() == 1);

    sel.shift_click(3, 0..usize::MAX); // anchor (7) > pos (3): reverse

    for i in 3..=7 {
        assert!(sel.contains(&i), "{i} in the reverse range [3..=7]");
    }
    assert_eq!(
        sel.len(),
        5,
        "reverse shift fills exactly five positions {{3,4,5,6,7}}"
    );
    assert_eq!(
        sel.anchor().copied(),
        Some(7),
        "anchor unchanged by shift (DD-E), still 7"
    );
}

/// Shift to the anchor itself (anchor == pos == 4) keeps exactly `{4}` —
/// inclusive `lo..=hi` over a single point.
#[test]
fn shift_click_to_anchor_keeps_single_element() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    sel.click(4);
    assert!(sel.contains(&4) && sel.len() == 1);

    sel.shift_click(4, 0..usize::MAX); // lo == hi == 4

    assert!(
        sel.contains(&4),
        "the single anchor position stays selected"
    );
    assert_eq!(
        sel.len(),
        1,
        "inclusive range over one point is exactly {{4}}"
    );
    assert_eq!(sel.anchor().copied(), Some(4));
}

/// `MultipleWithModifier` shift-extend uses the same range path as `Multiple` —
/// reverse direction also fills `[lo..=hi]`. Covers the
/// `Multiple | MultipleWithModifier` arm for the reverse case under MWM.
#[test]
fn shift_click_backward_under_multiple_with_modifier() {
    let mut sel = Selection::<usize>::new(SelectionMode::MultipleWithModifier);
    sel.click(7);
    sel.shift_click(3, 0..usize::MAX);

    assert_eq!(sel.len(), 5, "MWM reverse shift fills {{3..=7}}");
    assert!((3..=7).all(|i| sel.contains(&i)));
    assert_eq!(
        sel.anchor().copied(),
        Some(7),
        "MWM shift keeps the anchor too"
    );
}

/// In `Single` mode, `shift_click` REPLACES (clear + insert pos) and MOVES the
/// anchor to pos — distinct from the multi-select range path.
#[test]
fn shift_click_in_single_replaces_and_moves_anchor() {
    let mut sel = Selection::<usize>::new(SelectionMode::Single);
    sel.click(2);
    assert_eq!(sel.anchor().copied(), Some(2));

    sel.shift_click(9, 0..usize::MAX);

    assert!(sel.contains(&9), "Single shift selects 9");
    assert!(
        !sel.contains(&2),
        "Single shift REPLACED (cleared) the prior 2"
    );
    assert_eq!(sel.len(), 1, "Single shift keeps cardinality 1");
    assert_eq!(
        sel.anchor().copied(),
        Some(9),
        "Single shift WRITES the anchor to 9"
    );
}

/// A `shift_click` with NO prior anchor inserts `pos` alone and records the
/// anchor at `pos` (the `None` arm). A SECOND shift then extends a real range
/// from that anchor — proving the anchor was genuinely written (kills a missing
/// anchor write and a `default 0` anchor, which would have filled `[0..=pos]`).
#[test]
fn shift_click_with_no_anchor_seeds_then_extends() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    // No click first — anchor is None.
    assert_eq!(sel.anchor().copied(), None);

    sel.shift_click(6, 0..usize::MAX); // None arm: insert 6, anchor := 6
    assert!(sel.contains(&6), "no-anchor shift selects pos");
    assert_eq!(
        sel.len(),
        1,
        "no-anchor shift inserts exactly pos (not a [0..=6] range)"
    );
    assert!(
        !sel.contains(&0),
        "anchor was 6, not a default 0 (no [0..=6] fill)"
    );
    assert_eq!(
        sel.anchor().copied(),
        Some(6),
        "no-anchor shift RECORDS the anchor at pos"
    );

    sel.shift_click(9, 0..usize::MAX); // now a real anchor at 6 → fill [6..=9]
    for i in 6..=9 {
        assert!(
            sel.contains(&i),
            "{i} filled by the second shift from anchor 6"
        );
    }
    assert_eq!(
        sel.len(),
        4,
        "second shift fills {{6,7,8,9}} from the seeded anchor"
    );
    assert_eq!(
        sel.anchor().copied(),
        Some(6),
        "anchor stays 6 (read-only on the range path)"
    );
}
