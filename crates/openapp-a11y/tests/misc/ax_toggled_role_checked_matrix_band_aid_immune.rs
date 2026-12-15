//! **openapp-a11y — the full `toggled` truth matrix (heat 1 / U6-2).**
//!
//! `AxState::checked: Option<AxToggle>` is the ONE "is this on" carry. The
//! invariant this file pins over EVERY role: **every `Some` reaches `toggled`,
//! every `None` is absent** — independent of the role and of `selected`.
//!
//! The matrix: `common::all_ax_roles()` × `[None, Some(Off), Some(On),
//! Some(Mixed)]` × `selected ∈ {false, true}`. The expected `Option<Toggled>`
//! of each cell comes from a BY-HAND reference rule (below), never from the
//! production translator, and every assertion reads the real
//! `accesskit::Node::toggled()` getter.
//!
//! # Load-bearing mutations (each re-REDs this file)
//!
//! - Re-introduce any role gate (emit `toggled` only for some roles): the
//!   `Some` cells of the other roles go `None`.
//! - Map `None` to `Mixed` for any role: that role's `None` cells go `Mixed`.
//! - Derive a radio's `toggled` from `selected` again: the RadioButton cells
//!   with `selected != checked` disagree.
//! - Swap or drop an `AxToggle` arm: that column of cells disagrees.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use accesskit::Toggled;
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::AxToggle;

/// BY-HAND reference: the published `toggled` of a `checked` carry. Role and
/// `selected` play no part — that is the invariant.
fn expected_toggled(checked: Option<AxToggle>) -> Option<Toggled> {
    match checked {
        None => None,
        Some(AxToggle::Off) => Some(Toggled::False),
        Some(AxToggle::On) => Some(Toggled::True),
        Some(AxToggle::Mixed) => Some(Toggled::Mixed),
    }
}

const CHECKED: [Option<AxToggle>; 4] = [
    None,
    Some(AxToggle::Off),
    Some(AxToggle::On),
    Some(AxToggle::Mixed),
];

// SEAM-TEST-TAXONOMY: cell=U6-2×one-carry; kind=ship-gate; mechanism=every role × every checked value (None/Off/On/Mixed) × selected false/true through the real accesskit getter: every Some reaches toggled with its own verdict, every None is absent — no role gate, no None→Mixed, no radio-from-selected encoding
#[test]
fn every_some_reaches_toggled_and_every_none_is_absent_on_every_role() {
    let roles = common::all_ax_roles();
    let mut cells = 0usize;
    let mut wrong = Vec::new();
    for role in roles.iter().copied() {
        for checked in CHECKED {
            for selected in [false, true] {
                let mut node = common::node_with_checked(role, checked);
                node.state.selected = selected;
                let actual = ax_node_to_accesskit(&node).toggled();
                let expected = expected_toggled(checked);
                if actual != expected {
                    wrong.push(format!("{role:?} checked={checked:?} selected={selected}: toggled {actual:?}, want {expected:?}"));
                }
                cells += 1;
            }
        }
    }
    assert_eq!(
        cells,
        roles.len() * 8,
        "the matrix covers every role × 4 checked values × 2 selected values"
    );
    assert!(
        wrong.is_empty(),
        "[U6-2 matrix] {} of {cells} cells disagree:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=U6-2×not-checkable; kind=ship-gate; mechanism=a None checked carry (the AxState default) publishes no toggled on any role, selected or not — a plain Button / MenuItem / Heading is never announced as a toggle
#[test]
fn a_default_state_never_publishes_toggled() {
    for role in common::all_ax_roles() {
        for selected in [false, true] {
            let mut node = common::node_with_checked(role, None);
            node.state.selected = selected;
            assert_eq!(
                ax_node_to_accesskit(&node).toggled(),
                None,
                "{role:?} (selected={selected}) with checked == None must carry no toggled property"
            );
        }
    }
}
