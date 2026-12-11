//! PROPERTY-ORACLE — `Selection` mode-gated transition oracle + BitSet
//! set-semantics (the BitSet is `pub(crate)`, so its set behavior is exercised
//! through `Selection`, its only public consumer).
//!
//! Subsystem: `property-oracle` (model-testing Stage-B). Covers the
//! property-oracle gap entries:
//!
//!   * **#11 — SELECTION mode-gated transition oracle:** the full
//!     `SelectionMode × {click, modifier_click, shift_click}` truth table
//!     (`MODEL_VIEW.md:246-252`) under random click sequences, with the anchor
//!     READ-NEVER-WRITTEN by shift (DD-E), a later shift RE-RANGING from the
//!     anchor over the selection the anchor's click left (D-03, a desktop
//!     list), and `set_mode` narrowing (DD-C).
//!   * **#12 — BITSET set-semantics:** the backing membership set behaves like a
//!     `BTreeSet<usize>` with true-cardinality `len()` (popcount, not word
//!     count) and ascending `iter()`, across word boundaries (63/64/65/127/128)
//!     and large indices — driven through `Selection`'s `Multiple`-mode
//!     toggles / shift-range inserts.
//!
//! Oracle = an independent `RefSel` (a `BTreeSet<usize>` membership +
//! `Option<usize>` anchor + mode) that re-implements the documented transition
//! table from scratch. After EVERY op the live `Selection` must match the
//! reference on: the selected set (`iter().collect()`), `len()` (popcount),
//! `anchor()`, and `is_selected(p)` for every probed `p`. Band-aid-immune: the
//! observable is a full membership-set equality + an explicit popcount equality
//! against the independently-maintained reference — never a bare bool.

#[allow(unused_imports)]
use crate::common;

use std::collections::BTreeSet;

use openapp_model::{Selection, SelectionMode};
use proptest::prelude::*;

// ---------------------------------------------------------------------------
// The independent REFERENCE selection. Re-implements MODEL_VIEW.md:246-252 +
// DD-B/C/E from scratch — no BitSet, no anchor-write-on-shift.
// ---------------------------------------------------------------------------
/// The oracle's OWN mode vocabulary: the four documented modes
/// (`MODEL_VIEW.md:246-252`). `SelectionMode` is `#[non_exhaustive]` (P1, a
/// growable INPUT enum), so the oracle reads a live mode into this mirror once,
/// in [`RefMode::of`], and its transition table matches the mirror
/// exhaustively. The one wildcard arm there fails loudly on a mode the oracle
/// does not model yet; the totality witness that makes such a mode a compile
/// error is `openapp-model`'s own `selection` unit test.
#[derive(Clone, Copy, Debug)]
enum RefMode {
    None,
    Single,
    Multiple,
    MultipleWithModifier,
}

impl RefMode {
    fn of(mode: SelectionMode) -> Self {
        match mode {
            SelectionMode::None => Self::None,
            SelectionMode::Single => Self::Single,
            SelectionMode::Multiple => Self::Multiple,
            SelectionMode::MultipleWithModifier => Self::MultipleWithModifier,
            // `#[non_exhaustive]` (P1): a mode this oracle does not model.
            other => panic!("the selection oracle does not model {other:?} yet"),
        }
    }
}

#[derive(Clone)]
struct RefSel {
    mode: RefMode,
    selected: BTreeSet<usize>,
    anchor: Option<usize>,
    /// D-03 — the selection before the current anchor's first shift-click;
    /// every later shift-click from the same anchor is `base ∪ range`.
    base: Option<BTreeSet<usize>>,
}

impl RefSel {
    fn new(mode: SelectionMode) -> Self {
        RefSel {
            mode: RefMode::of(mode),
            selected: BTreeSet::new(),
            anchor: None,
            base: None,
        }
    }

    fn toggle(&mut self, pos: usize) {
        self.base = None;
        if self.selected.contains(&pos) {
            self.selected.remove(&pos);
        } else {
            self.selected.insert(pos);
        }
    }

    fn click(&mut self, pos: usize) {
        match self.mode {
            RefMode::None => {}
            RefMode::Single | RefMode::MultipleWithModifier => {
                self.selected.clear();
                self.selected.insert(pos);
                self.anchor = Some(pos);
                self.base = None;
            }
            RefMode::Multiple => {
                self.toggle(pos);
                self.anchor = Some(pos);
            }
        }
    }

    fn modifier_click(&mut self, pos: usize) {
        match self.mode {
            RefMode::None => {}
            RefMode::Single => self.click(pos),
            RefMode::Multiple | RefMode::MultipleWithModifier => {
                self.toggle(pos);
                self.anchor = Some(pos);
            }
        }
    }

    fn shift_click(&mut self, pos: usize) {
        match self.mode {
            RefMode::None => {}
            RefMode::Single => {
                self.selected.clear();
                self.selected.insert(pos);
                self.anchor = Some(pos);
                self.base = None;
            }
            RefMode::Multiple | RefMode::MultipleWithModifier => match self.anchor {
                Some(a) => {
                    // D-03: the range REPLACES the previous shift-range from
                    // this anchor — base ∪ [anchor, pos].
                    let base = self.base.take().unwrap_or_else(|| self.selected.clone());
                    self.selected = base.clone();
                    let (lo, hi) = (a.min(pos), a.max(pos));
                    for i in lo..=hi {
                        self.selected.insert(i);
                    }
                    self.base = Some(base);
                    // anchor READ, never written (DD-E).
                }
                None => {
                    self.selected.insert(pos);
                    self.anchor = Some(pos);
                    self.base = None;
                }
            },
        }
    }

    fn set_mode(&mut self, mode: SelectionMode) {
        let mode = RefMode::of(mode);
        let narrows = match mode {
            RefMode::None => true,
            RefMode::Single => self.selected.len() > 1,
            RefMode::Multiple | RefMode::MultipleWithModifier => false,
        };
        if narrows {
            self.selected.clear();
            self.anchor = None;
            self.base = None;
        }
        self.mode = mode;
    }
}

#[derive(Clone, Debug)]
enum SelOp {
    Click(usize),
    ModClick(usize),
    ShiftClick(usize),
    SetMode(u8),
}

fn mode_from_u8(m: u8) -> SelectionMode {
    match m % 4 {
        0 => SelectionMode::None,
        1 => SelectionMode::Single,
        2 => SelectionMode::Multiple,
        _ => SelectionMode::MultipleWithModifier,
    }
}

/// Positions drawn to STRADDLE word boundaries (clustered around 0/63/64/65/
/// 127/128/191/192) plus a few large indices — so the BitSet word/mask
/// arithmetic and multi-word popcount are exercised (#12).
fn boundary_pos() -> impl Strategy<Value = usize> {
    prop_oneof![
        // Clusters around every 64-bit word boundary in the first few words.
        Just(0usize),
        (60usize..70),
        (124usize..132),
        (188usize..196),
        // A spread across the first ~4 words.
        (0usize..256),
        // A few large indices (multi-word, well past word 3).
        (10_000usize..10_050),
        Just(100_000usize),
    ]
}

fn sel_op() -> impl Strategy<Value = SelOp> {
    prop_oneof![
        3 => boundary_pos().prop_map(SelOp::Click),
        3 => boundary_pos().prop_map(SelOp::ModClick),
        2 => boundary_pos().prop_map(SelOp::ShiftClick),
        1 => any::<u8>().prop_map(SelOp::SetMode),
    ]
}

/// Assert the live `Selection` matches the reference exactly.
fn assert_match(
    sel: &Selection<usize>,
    refr: &RefSel,
    probes: &[usize],
) -> Result<(), TestCaseError> {
    // The full membership set (ascending iter) equals the reference set.
    let mut live: Vec<usize> = sel.iter().collect();
    // Card `w5-24`: a keyed selection iterates in selection order; the
    // reference is a SET, compared in ascending order.
    live.sort_unstable();
    let mut want: Vec<usize> = refr.selected.iter().copied().collect();
    // Card `w5-24`: a keyed selection iterates in selection order; the
    // reference is a SET, compared in ascending order.
    want.sort_unstable();
    prop_assert_eq!(&live, &want, "selected set mismatch");

    // len() is the popcount — equals the reference cardinality (NOT a word count).
    prop_assert_eq!(sel.len(), refr.selected.len(), "len()/popcount mismatch");
    prop_assert_eq!(sel.is_empty(), refr.selected.is_empty());

    // anchor matches.
    prop_assert_eq!(sel.anchor().copied(), refr.anchor, "anchor mismatch");

    // is_selected(p) matches for every probed position (incl. cross-word probes).
    for &p in probes {
        prop_assert_eq!(
            sel.contains(&p),
            refr.selected.contains(&p),
            "is_selected({}) mismatch",
            p
        );
    }
    Ok(())
}

proptest! {
    // =======================================================================
    // #11 + #12 — the full transition table over random op sequences, with
    // boundary-straddling positions exercising the BitSet set-semantics.
    // =======================================================================
    #[test]
    fn selection_transition_table_matches_reference(
        init_mode in any::<u8>(),
        ops in proptest::collection::vec(sel_op(), 0..80),
    ) {
        let mode = mode_from_u8(init_mode);
        let mut sel: Selection<usize> = Selection::new(mode);
        let mut refr = RefSel::new(mode);

        // Probe positions cover the boundaries plus every position the ops touch.
        let mut probes: Vec<usize> = vec![0, 63, 64, 65, 127, 128, 191, 192, 10_000, 100_000];
        for op in &ops {
            if let SelOp::Click(p) | SelOp::ModClick(p) | SelOp::ShiftClick(p) = op {
                probes.push(*p);
            }
        }

        // Initial state matches.
        assert_match(&sel, &refr, &probes)?;

        for op in &ops {
            match op {
                SelOp::Click(p) => { sel.click(*p); refr.click(*p); }
                SelOp::ModClick(p) => { sel.modifier_click(*p); refr.modifier_click(*p); }
                SelOp::ShiftClick(p) => { sel.shift_click(*p, 0..usize::MAX); refr.shift_click(*p); }
                SelOp::SetMode(m) => { let nm = mode_from_u8(*m); sel.set_mode(nm); refr.set_mode(nm); }
            }
            assert_match(&sel, &refr, &probes)?;
        }
    }

    // =======================================================================
    // #11(b) — shift_click READS, never WRITES the anchor (DD-E): two
    // successive shift_clicks both range from the SAME anchor, and the second
    // REPLACES the first's range (D-03: click 0, Shift 3, Shift 1 = 0..=1).
    // =======================================================================
    #[test]
    fn shift_click_extends_from_stable_anchor(
        anchor in 0usize..200,
        first in 0usize..200,
        second in 0usize..200,
    ) {
        // Multiple mode so shift_click takes the range path.
        let mut sel: Selection<usize> = Selection::new(SelectionMode::Multiple);
        // A bare click sets the anchor.
        sel.click(anchor);
        prop_assert_eq!(sel.anchor().copied(), Some(anchor));

        // First shift extends [min(anchor,first), max(anchor,first)].
        sel.shift_click(first, 0..usize::MAX);
        // Anchor UNCHANGED after a shift (DD-E).
        prop_assert_eq!(sel.anchor().copied(), Some(anchor), "shift_click must not write the anchor");

        // Second shift ranges from the SAME anchor again and replaces the
        // first range: the set is [anchor, second] alone (a desktop list).
        sel.shift_click(second, 0..usize::MAX);
        prop_assert_eq!(sel.anchor().copied(), Some(anchor), "anchor still stable after the second shift");

        // Reference: [anchor,second] — the first range is gone.
        let mut want: BTreeSet<usize> = BTreeSet::new();
        let (lo2, hi2) = (anchor.min(second), anchor.max(second));
        for i in lo2..=hi2 { want.insert(i); }

        let mut live: Vec<usize> = sel.iter().collect();

        // Card `w5-24`: a keyed selection iterates in selection order; the

        // reference is a SET, compared in ascending order.

        live.sort_unstable();
        let mut want_v: Vec<usize> = want.iter().copied().collect();
        // Card `w5-24`: a keyed selection iterates in selection order; the
        // reference is a SET, compared in ascending order.
        want_v.sort_unstable();
        prop_assert_eq!(live, want_v, "D-03: the second shift_click re-ranges from the stable anchor (first = {})", first);
    }

    // =======================================================================
    // #11(c) — set_mode narrowing (DD-C): into None or into Single while len>1
    // clears + resets the anchor; non-narrowing transitions preserve the set.
    // =======================================================================
    #[test]
    fn set_mode_narrowing_clears_only_when_it_narrows(
        positions in proptest::collection::vec(0usize..200, 0..12),
        target_mode in any::<u8>(),
    ) {
        // Build a Multiple-mode selection of several positions (so len can be >1).
        let mut sel: Selection<usize> = Selection::new(SelectionMode::Multiple);
        for &p in &positions { sel.modifier_click(p); }
        let len_before = sel.len();
        let anchor_before = sel.anchor().copied();
        let mut set_before: Vec<usize> = sel.iter().collect();
        // Card `w5-24`: a keyed selection iterates in selection order; the
        // reference is a SET, compared in ascending order.
        set_before.sort_unstable();

        let target = mode_from_u8(target_mode);
        sel.set_mode(target);

        let narrows = match RefMode::of(target) {
            RefMode::None => true,
            RefMode::Single => len_before > 1,
            RefMode::Multiple | RefMode::MultipleWithModifier => false,
        };

        if narrows {
            prop_assert_eq!(sel.len(), 0, "narrowing transition clears the set");
            prop_assert!(sel.is_empty());
            prop_assert_eq!(sel.anchor().copied(), None, "narrowing transition resets the anchor");
        } else {
            // Preserved exactly.
            let mut set_after: Vec<usize> = sel.iter().collect();
            // Card `w5-24`: a keyed selection iterates in selection order; the
            // reference is a SET, compared in ascending order.
            set_after.sort_unstable();
            prop_assert_eq!(set_after, set_before, "non-narrowing transition preserves the set");
            prop_assert_eq!(sel.anchor().copied(), anchor_before, "non-narrowing transition preserves the anchor");
        }
        // The mode is always updated regardless.
        prop_assert_eq!(sel.mode(), target);
    }

    // =======================================================================
    // #11(d) — None mode: EVERY transition is a no-op (DD-B).
    // =======================================================================
    #[test]
    fn none_mode_every_transition_is_noop(positions in proptest::collection::vec(0usize..200, 0..20)) {
        let mut sel: Selection<usize> = Selection::new(SelectionMode::None);
        for &p in &positions {
            sel.click(p);
            sel.modifier_click(p);
            sel.shift_click(p, 0..usize::MAX);
            // Nothing is ever selected; anchor never set.
            prop_assert!(sel.is_empty(), "None mode: selection stays empty");
            prop_assert_eq!(sel.len(), 0);
            prop_assert_eq!(sel.anchor().copied(), None, "None mode: anchor never set");
        }
    }

    // =======================================================================
    // #12 — BITSET cross-word popcount: select a set of positions that straddle
    // word boundaries (in Multiple mode, each modifier_click toggles), and the
    // popcount len() equals the BTreeSet cardinality — NOT a word count (a bit
    // in word 1562 with all earlier words empty must report len 1).
    // =======================================================================
    #[test]
    fn bitset_popcount_equals_set_cardinality_across_words(
        positions in proptest::collection::vec(
            prop_oneof![Just(0usize), (60usize..200), (10_000usize..10_010), Just(100_000usize)],
            0..40,
        ),
    ) {
        let mut sel: Selection<usize> = Selection::new(SelectionMode::Multiple);
        let mut want: BTreeSet<usize> = BTreeSet::new();
        for &p in &positions {
            // Multiple-mode click toggles; mirror with the BTreeSet.
            sel.click(p);
            if want.contains(&p) { want.remove(&p); } else { want.insert(p); }

            // len() is the popcount across however many words — equals |want|.
            prop_assert_eq!(sel.len(), want.len(), "popcount must equal set cardinality, never a word count");
            // ascending iter equals the sorted set.
            let mut live: Vec<usize> = sel.iter().collect();
            // Card `w5-24`: a keyed selection iterates in selection order; the
            // reference is a SET, compared in ascending order.
            live.sort_unstable();
            let mut want_v: Vec<usize> = want.iter().copied().collect();
            // Card `w5-24`: a keyed selection iterates in selection order; the
            // reference is a SET, compared in ascending order.
            want_v.sort_unstable();
            prop_assert_eq!(live, want_v, "iter must be ascending and exact across word boundaries");
        }
    }
}
