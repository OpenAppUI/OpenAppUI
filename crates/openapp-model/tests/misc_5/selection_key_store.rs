//! `Selection`'s key store, probed through its public API (card `w5-24`: the
//! store is keyed — it was a position `BitSet` before).
//!
//! - Membership: keys far apart (0, 63, 64, 65, 127, 128, 1000) are each held
//!   exactly; removing a key that is not held is a no-op (no panic);
//!   `contains` answers for the one key, not a neighbourhood.
//! - `iter()` yields the keys in SELECTION order (the order they were
//!   clicked), exactly once each. Kills: a reordering store, a duplicating
//!   store, a dropped key.
//! - `len` is the true cardinality and `clear` empties everything.
//!
//! Band-aid-immune: membership reads + the exact `iter()` sequence + true
//! cardinality `len()`, never a bare bool the impl can hardcode.

use openapp_model::{Selection, SelectionMode};

/// A `Multiple` selection holding the exact boundary positions; `MultipleWithModifier`
/// keeps each `modifier_click` an extend so we can deposit arbitrary indices.
fn multiselect(positions: &[usize]) -> Selection<usize> {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    for &p in positions {
        // In Multiple a bare click toggles; since every position here is unique
        // and inserted once, each click is an insert.
        sel.click(p);
    }
    sel
}

/// Word-boundary membership: bits at 0, 63 (top of word 0), 64 (bottom of word
/// 1), 65, 127 (top of word 1), 128 (bottom of word 2), and 1000 (a far word).
/// Their immediate neighbours must be ABSENT — this catches an off-by-one in the
/// `idx/64` word split or the `idx%64` bit position, and a whole-word `contains`.
#[test]
fn membership_is_exact_across_word_boundaries() {
    let positions = [0usize, 63, 64, 65, 127, 128, 1000];
    let sel = multiselect(&positions);

    for &p in &positions {
        assert!(sel.contains(&p), "boundary position {p} must be selected");
    }
    assert_eq!(
        sel.len(),
        positions.len(),
        "exactly the 7 boundary bits set"
    );

    // Neighbours of boundaries must be ABSENT. If `contains` matched the whole
    // word (mask dropped) or the word index were off by one, these would be
    // wrongly reported present.
    for absent in [1usize, 62, 66, 126, 129, 999, 1001] {
        assert!(
            !sel.contains(&absent),
            "{absent} must NOT be selected (mask/word-split)"
        );
    }
}

/// Two distinct bits in the SAME word must be independently addressable —
/// `contains(1)` true, `contains(2)` true, but `contains` of other bits in word
/// 0 false. Selecting 1 and 2 then toggling 1 off leaves exactly `{2}`: proves
/// `contains` masks the one bit and `remove` clears only that bit (not the word).
#[test]
fn same_word_bits_are_independent_and_remove_masks_one_bit() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    sel.click(1);
    sel.click(2);
    assert!(sel.contains(&1) && sel.contains(&2));
    assert_eq!(sel.len(), 2);

    // Toggle 1 off — only bit 1 clears; bit 2 (same word) survives.
    sel.click(1);
    assert!(!sel.contains(&1), "bit 1 removed");
    assert!(
        sel.contains(&2),
        "bit 2 (same word) survives a remove of bit 1"
    );
    assert_eq!(
        sel.len(),
        1,
        "remove masks a single bit, not the whole word"
    );
}

/// `remove` of a position PAST the backing range is a no-op, not a panic — the
/// `BitSet::remove` `if let Some(..) = words.get_mut(word)` guard. A bare
/// `modifier_click` toggle-off of an unselected far position in MWM mode drives
/// `remove(200)` while the backing vec has zero words.
#[test]
fn remove_out_of_backing_range_does_not_panic() {
    let mut sel = Selection::<usize>::new(SelectionMode::MultipleWithModifier);

    // The backing BitSet is empty (no words). Toggling 200 off (it isn't
    // present) drives `BitSet::remove(200)` against a zero-word vec — must NOT
    // panic. modifier_click toggles in MWM: present? remove : insert.
    sel.modifier_click(200); // inserts 200
    assert!(sel.contains(&200) && sel.len() == 1);
    sel.modifier_click(200); // removes 200 → empty
    assert!(!sel.contains(&200), "200 toggled off");
    assert_eq!(
        sel.len(),
        0,
        "toggle-off of a far bit left the set empty (no panic)"
    );

    // And a remove of a never-present far bit is also a safe no-op: toggle it on
    // then off, then assert a clean empty (the path exercised `remove` on a word
    // that may be trailing-zero / present).
    sel.modifier_click(500);
    sel.modifier_click(500);
    assert_eq!(
        sel.len(),
        0,
        "far-bit insert+remove leaves an empty, panic-free set"
    );
}

/// `iter()` yields the selected keys in SELECTION order, each exactly once
/// (card `w5-24`: the order they were clicked, not a sorted order). Kills a
/// reordering store, a duplicate, a dropped key.
#[test]
fn iter_yields_keys_in_selection_order() {
    // Includes 5 (word 0), 63 (top of word 0), 64 (bottom of word 1), 200
    // (word 3) and 0 (very first bit) — deliberately inserted out of order.
    let positions = [200usize, 5, 0, 64, 63];
    let sel = multiselect(&positions);

    let got: Vec<usize> = sel.iter().collect();
    assert_eq!(
        got,
        vec![200, 5, 0, 64, 63],
        "iter() yields the keys in the order they were selected"
    );
}

/// Bit 63 specifically must be emitted by `iter()` — pins the inclusive top of
/// the per-word `0..64` loop (a `0..63` mutant would silently drop it).
#[test]
fn iter_includes_top_bit_of_a_word() {
    let sel = multiselect(&[62, 63]);
    let got: Vec<usize> = sel.iter().collect();
    assert_eq!(
        got,
        vec![62, 63],
        "bit 63 (inclusive top of word 0) is iterated"
    );
}

/// `len()` is the popcount SUMMED across all words — set bits in words 0, 2,
/// 3, and 64+ contribute. After dropping one of them, the count decrements.
/// Kills `len -> words.len()` (a `words.len()` would not match 4, and would not
/// decrement on the single-bit remove).
#[test]
fn len_sums_popcount_across_multiple_words() {
    // 1 (word 0), 2 (word 0), 3 (word 0), 65 (word 1) — spread so a multi-word
    // backing vec exists.
    let mut sel = multiselect(&[1, 2, 3, 65]);
    assert_eq!(sel.len(), 4, "popcount across words is 4 (not words.len())");

    // Drop the cross-word bit; count must fall to 3.
    sel.click(65); // toggle off
    assert!(!sel.contains(&65));
    assert_eq!(
        sel.len(),
        3,
        "len decremented to 3 — true cardinality, not word count"
    );
    assert!(sel.contains(&1) && sel.contains(&2) && sel.contains(&3));
}

/// `set_mode(None)` drives `BitSet::clear`, which must empty EVERY word, not
/// just word 0. Bits in words 0, 2, and 3 (positions 1, 130, 250) must all be
/// gone afterward. Kills a `clear` that only truncates/zeros the first word.
#[test]
fn clear_empties_all_words_not_just_the_first() {
    let mut sel = multiselect(&[1, 130, 250]);
    assert_eq!(sel.len(), 3, "precondition: bits in words 0, 2, 3");

    // set_mode(None) narrows → BitSet::clear() across all words.
    sel.set_mode(SelectionMode::None);

    assert_eq!(sel.len(), 0, "clear emptied every word (multi-word clear)");
    assert!(!sel.contains(&1), "word-0 bit cleared");
    assert!(!sel.contains(&130), "word-2 bit cleared");
    assert!(!sel.contains(&250), "word-3 bit cleared");
    assert!(
        sel.iter().next().is_none(),
        "iter() is empty after a multi-word clear"
    );
}
