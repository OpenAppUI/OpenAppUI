//! Gap `selection.rs:85 mode + 102 is_empty + 233 Default` — the three pure
//! accessors that no prior test pins.
//!
//! - `mode()` (`:85`) returns the stored mode unchanged. Asserted for ALL FOUR
//!   variants so a constant-returning stub (`mode() -> Single`) cannot pass.
//! - `is_empty()` (`:102`) delegates to the BitSet popcount: `true` on a fresh
//!   selection, `false` after a click, `true` again after toggling the only
//!   item off. A `const true`/`const false` stub cannot trace all three.
//! - `Default` (`:233-238`) is an empty `Single` selection — proven by behavior
//!   (a click REPLACES, the Single rule) plus the empty/anchor preconditions.
//!   Kills `Single -> None` (a click would no-op, leaving len 0) and
//!   `Single -> Multiple` (two clicks would accumulate to len 2).
//!
//! Kills: `mode`/`is_empty` returning a constant; `Default` building `None` or
//! `Multiple` instead of `Single`.

use openapp_model::{Selection, SelectionMode};

/// `mode()` returns the exact stored mode for every variant — defeats a
/// constant-returning stub.
#[test]
fn mode_returns_each_of_the_four_variants() {
    for m in [
        SelectionMode::None,
        SelectionMode::Single,
        SelectionMode::Multiple,
        SelectionMode::MultipleWithModifier,
    ] {
        let sel = Selection::<usize>::new(m);
        assert_eq!(sel.mode(), m, "mode() must echo the constructed mode {m:?}");
    }
}

/// `is_empty()` traces empty → non-empty → empty across a toggle cycle.
#[test]
fn is_empty_tracks_membership_across_toggle_cycle() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);

    assert!(sel.is_empty(), "fresh selection is empty");

    sel.click(3);
    assert!(!sel.is_empty(), "after click(3) the selection is non-empty");

    // Toggle 3 back off in Multiple mode → empty again.
    sel.click(3);
    assert!(
        sel.is_empty(),
        "after toggling the only item off, empty again (is_empty is not constant)"
    );
}

/// `Selection::default()` is an EMPTY `Single` selection: empty set, no anchor,
/// and a click REPLACES (the load-bearing Single behavior).
#[test]
fn default_is_an_empty_single_selection() {
    let mut sel = Selection::<usize>::default();

    // Empty + no anchor on construction.
    assert!(sel.is_empty(), "default starts empty");
    assert_eq!(sel.len(), 0, "default cardinality 0");
    assert_eq!(sel.anchor().copied(), None, "default has no anchor");
    assert_eq!(sel.mode(), SelectionMode::Single, "default mode is Single");

    // Behavioral proof that the mode is Single, not None and not Multiple:
    // a click selects exactly one (kills `Single -> None`, which would no-op),
    // and a second click REPLACES rather than accumulating (kills
    // `Single -> Multiple`, which would leave len 2).
    sel.click(2);
    assert!(
        sel.contains(&2) && sel.len() == 1,
        "default is selecting (not None)"
    );

    sel.click(5);
    assert!(sel.contains(&5), "second click selects 5");
    assert!(
        !sel.contains(&2),
        "default Single REPLACES (not Multiple): 2 dropped"
    );
    assert_eq!(sel.len(), 1, "default Single keeps cardinality at 1");
}
