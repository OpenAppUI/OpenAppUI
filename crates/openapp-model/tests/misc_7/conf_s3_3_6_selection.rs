//! §3.6 CONFORMANCE — Selection model (MODEL_VIEW.md §6, lines 263–285;
//! checklist section I).
//!
//! Every item is CONFORMANT per the STAGE-1 audit, so each test GREEN-asserts
//! the doc contract on the public `Selection<I>` / `SelectionMode` surface.
//!
//! The doc-claimed `Selection<I>` "carries mode, selected BitSet, anchor"; the
//! BitSet field is private (it is an implementation detail — DD-A), so the
//! membership claim is asserted through the public `is_selected` / `len` /
//! `iter` accessors that read it, per the PR#14 "assert the behavioral
//! consequence" idiom. `I = usize` is used throughout (the List seam identity).

use openapp_model::{Selection, SelectionMode};

// ── I. Selection model ──────────────────────────────────────────────────────

/// DOC: `SelectionMode` enum has 4 variants — None, Single, Multiple,
/// MultipleWithModifier (MODEL_VIEW.md §6:275–281). Conformant — all four
/// constructible, pairwise distinct, and each carried by a `Selection`.
/// `SelectionMode` is `#[non_exhaustive]` (P1), so the exhaustive-match
/// totality witness lives in the crate's own unit tests
/// (`selection::mode_totality`).
#[test]
fn conf_i_selectionmode_four_variants() {
    let modes = [
        SelectionMode::None,
        SelectionMode::Single,
        SelectionMode::Multiple,
        SelectionMode::MultipleWithModifier,
    ];
    for (i, a) in modes.iter().enumerate() {
        for b in &modes[i + 1..] {
            assert_ne!(a, b, "the four documented modes are distinct");
        }
        assert_eq!(
            Selection::<usize>::new(*a).mode(),
            *a,
            "a Selection carries its mode"
        );
    }
}

/// DOC: `Selection<I>` carries a mode + a selected membership set + an anchor
/// (MODEL_VIEW.md §6:271–274). Conformant — the public surface exposes the mode,
/// the membership (via is_selected/len/iter), and the anchor.
#[test]
fn conf_i_selection_carries_mode_membership_and_anchor() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    assert_eq!(sel.mode(), SelectionMode::Multiple, "mode is carried");
    assert!(sel.is_empty(), "fresh selection has empty membership");
    assert_eq!(sel.anchor().copied(), None, "fresh selection has no anchor");

    // Drive a click so membership + anchor populate, then read them back.
    sel.click(3);
    assert!(
        sel.contains(&3),
        "membership set tracks the clicked position"
    );
    assert_eq!(sel.len(), 1, "cardinality reflects the membership set");
    assert_eq!(sel.iter().collect::<Vec<_>>(), vec![3]);
    assert_eq!(
        sel.anchor().copied(),
        Some(3),
        "anchor records the last click"
    );
}

/// DOC: Single mode — a click REPLACES the selection (MODEL_VIEW.md §6:277).
/// Conformant.
#[test]
fn conf_i_single_mode_click_replaces() {
    let mut sel = Selection::<usize>::new(SelectionMode::Single);
    sel.click(2);
    sel.click(5);
    assert!(!sel.contains(&2), "the prior selection is replaced");
    assert!(sel.contains(&5));
    assert_eq!(sel.len(), 1, "Single holds at most one item");
}

/// DOC: Multiple mode — a click TOGGLES the clicked item (MODEL_VIEW.md
/// §6:278). Conformant.
#[test]
fn conf_i_multiple_mode_click_toggles() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    sel.click(1);
    sel.click(2);
    assert!(sel.contains(&1) && sel.contains(&2), "both accumulate");
    sel.click(1); // toggle off
    assert!(!sel.contains(&1), "a second click toggles the item off");
    assert!(sel.contains(&2));
}

/// DOC: MultipleWithModifier — bare clicks REPLACE; a modifier-click toggles
/// into the set (MODEL_VIEW.md §6:279–280). Conformant.
#[test]
fn conf_i_multiple_with_modifier_bare_replaces_modifier_extends() {
    let mut sel = Selection::<usize>::new(SelectionMode::MultipleWithModifier);
    sel.click(1);
    sel.modifier_click(2); // extend
    assert!(
        sel.contains(&1) && sel.contains(&2),
        "modifier-click extends"
    );
    sel.click(5); // bare click replaces
    assert!(
        !sel.contains(&1) && !sel.contains(&2),
        "a bare click replaces the set"
    );
    assert!(sel.contains(&5));
}

/// DOC: None mode — selection disabled; every transition is a no-op
/// (MODEL_VIEW.md §6:276). Conformant.
#[test]
fn conf_i_none_mode_disables_selection() {
    let mut sel = Selection::<usize>::new(SelectionMode::None);
    sel.click(1);
    sel.modifier_click(2);
    sel.shift_click(3, 0..usize::MAX);
    assert!(sel.is_empty(), "in None mode every transition is a no-op");
    assert_eq!(sel.anchor().copied(), None);
}

/// DOC: Clone fidelity — `Selection` derives Clone, resting on BitSet::Clone +
/// I::Copy; a clone is an independent faithful copy (MODEL_VIEW.md §6:283, I
/// checklist). Conformant — the clone preserves membership + anchor and is
/// independent of the original.
#[test]
fn conf_i_clone_is_independent_faithful_copy() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    sel.click(4);
    sel.modifier_click(7);
    let snapshot = sel.clone();
    // Mutate the original; the snapshot must not change (independence).
    sel.click(4); // toggle off in the original
    assert!(snapshot.contains(&4), "clone preserved membership");
    assert!(snapshot.contains(&7));
    assert_eq!(
        snapshot.mode(),
        SelectionMode::Multiple,
        "clone preserved mode"
    );
    assert!(
        !sel.contains(&4),
        "the original mutated independently of the clone"
    );
}

/// DOC: cross-view selection sync is done by sharing a `Signal<Selection<I>>`,
/// not by sharing the model; this composes via the Clone-able value type
/// (MODEL_VIEW.md §6:283–285, I checklist). The Signal wrapper is an
/// openapp-signals concern, not openapp-model's; the model-layer contract this
/// rests on is that `Selection<I>` is a self-contained Clone value carrying no
/// model reference. Conformant — assert that contract: a Selection holds no
/// model handle (it is constructed with only a mode) and clones standalone.
#[test]
fn conf_i_selection_is_view_side_self_contained_value() {
    // Constructed from a mode alone — no ListModel/TableModel reference is
    // required or accepted, proving selection lives view-side, not model-side.
    let sel = Selection::<usize>::default();
    // Default is an empty Single selection (the common list default).
    assert_eq!(sel.mode(), SelectionMode::Single);
    assert!(sel.is_empty());
    // It is a plain Clone value (what a `Signal<Selection<I>>` wrapper requires).
    let _shared_copy = sel.clone();
}
