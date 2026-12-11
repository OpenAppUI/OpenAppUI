//! **Exhaustive `AxLiveRegion` → `accesskit::Live` table witness
//! (band-aid-immune).**
//!
//! Pins the *complete*, deterministic `AxLiveRegion → accesskit::Live`
//! mapping in [`openapp_a11y::ax_node_to_accesskit`]'s live-region arm
//! (`lib.rs:435-442`). The existing `ax_translation_checked_numeric_live.rs`
//! pins the `Off` and `Assertive` arms by hand; the **`Polite`** arm has
//! historically only been exercised by the RNG-sampled
//! `ax_node_translation_proptest.rs` — so a `Polite => Live::Off` mutation
//! would survive whenever the proptest happened not to draw `Polite`. This
//! file makes every politeness level deterministic: it walks the entire
//! `common::LIVE_TABLE` (the INDEPENDENT hand-coded reference — never
//! produced by calling the production translator) on every run.
//!
//! Every assertion reads the REAL `accesskit::Node::live()` getter — never
//! a source-string grep, never a re-statement of the production match arm
//! inline (TEST DOCTRINE (3) — band-aid-immune). `accesskit::Node` has no
//! `Debug`; we never `{:?}` a `Node` (we compare the `Live` enum, which IS
//! `Debug`).
//!
//! # What this file pins
//!
//! - **Full table (`live_table_maps_exhaustively`):** for every
//!   `(region, expected)` in `common::LIVE_TABLE`, a node with
//!   `state.live_region == Some(region)` translates to
//!   `live() == Some(expected)`. This is the row-complete witness — all
//!   three rows on every run, no sampling.
//! - **Off-vs-None distinction (`live_region_none_emits_no_live` +
//!   `off_is_some_live_off_not_none`):** `live_region == None` produces a
//!   node with `live() == None` (the property is *absent*), whereas
//!   `Some(AxLiveRegion::Off)` produces `live() == Some(Live::Off)` (the
//!   property is *present* and explicitly off). The translator distinguishes
//!   the two shapes even though `lib.rs:204-206` documents them as
//!   semantically equivalent for v0.1.
//! - **[3]-exhaustiveness anchor (`all_live_regions_covers_three`):** the
//!   table walk is tied to `common::all_live_regions()` so the witness fails
//!   to compile / fails the count if a fourth `AxLiveRegion` variant ships
//!   without an accompanying table row.
//!
//! # Load-bearing MUTATION ARMS (the `lib.rs` reverts that turn this RED)
//!
//! - `lib.rs:438` `AxLiveRegion::Polite => accesskit::Live::Polite` reverted
//!   to `=> accesskit::Live::Off` REDs the `Polite` row of
//!   `live_table_maps_exhaustively` on **every** run (today only an RNG draw
//!   in the proptest catches it).
//! - `lib.rs:437` `AxLiveRegion::Off => accesskit::Live::Off` dropped /
//!   swapped REDs the `Off` row of `live_table_maps_exhaustively` and
//!   `off_is_some_live_off_not_none`.
//! - `lib.rs:439` `AxLiveRegion::Assertive => accesskit::Live::Assertive`
//!   swapped REDs the `Assertive` row.
//! - Removing the outer `if let Some(live) = node.state.live_region { …
//!   ak.set_live(mapped); }` guard (`lib.rs:435-442`) so `set_live` always
//!   runs (or never runs) REDs the table rows AND/OR
//!   `live_region_none_emits_no_live`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use accesskit::Live;
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::{AccessibilityNode, AxLiveRegion, AxRole};

/// Build an `AxRole::Alert` node carrying `state.live_region == Some(region)`,
/// everything else neutral. Starts from `common::neutral_node` (so the
/// node's non-live fields stay in lockstep with the shared oracle's notion
/// of "neutral") and overrides only the live-region bit.
fn alert_with_live(region: AxLiveRegion) -> AccessibilityNode {
    let mut node = common::neutral_node(AxRole::Alert);
    node.state.live_region = Some(region);
    node
}

// SEAM-TEST-TAXONOMY: cell=ax-live-8×live-table-exhaustive; kind=ship-gate; mechanism=for every (region, expected) row in common::LIVE_TABLE, ax_node_to_accesskit on an Alert node with state.live_region == Some(region) yields live() == Some(expected) — the FULL deterministic table (Off/Polite/Assertive) on every run, asserted via the real accesskit::Node::live() getter against the INDEPENDENT hand-coded LIVE_TABLE (never the production fn); load-bearing mutation = lib.rs:438 Polite=>Live::Off REDs the Polite row EVERY run (today only an RNG proptest draw catches it); swapping the Off (lib.rs:437) or Assertive (lib.rs:439) arm REDs those rows
#[test]
fn live_table_maps_exhaustively() {
    for &(region, expected) in common::LIVE_TABLE {
        let node = alert_with_live(region);
        let got = ax_node_to_accesskit(&node).live();
        assert_eq!(
            got,
            Some(expected),
            "ax-live-8: AxLiveRegion::{region:?} must translate to \
             accesskit::Live::{expected:?} via set_live — the full \
             deterministic table row. Reverting the lib.rs match arm for \
             this region (e.g. Polite => Live::Off at lib.rs:438) REDs this \
             row on every run."
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=ax-live-8×off-vs-none; kind=ship-gate; mechanism=a node with live_region == None (AxState::default via common::neutral_node) yields live() == None — the live property is ABSENT, never Some(_); load-bearing mutation = removing the `if let Some(live) = node.state.live_region` guard so set_live always fires (or hard-coding a Live on the None path) REDs this
#[test]
fn live_region_none_emits_no_live() {
    // neutral_node sets state: AxState::default(), i.e. live_region == None.
    let node = common::neutral_node(AxRole::Alert);
    assert_eq!(
        node.state.live_region, None,
        "precondition: common::neutral_node must leave live_region == None \
         (the AxState::default neutral shape)."
    );
    let got = ax_node_to_accesskit(&node).live();
    assert_eq!(
        got, None,
        "ax-live-8 (Off ≡ None, the absence half): live_region == None must \
         leave the accesskit live property ABSENT (live() == None) — the \
         translator must not call set_live. Got {got:?}."
    );
}

// SEAM-TEST-TAXONOMY: cell=ax-live-8×off-vs-none; kind=ship-gate; mechanism=the Off-vs-None distinction — Some(AxLiveRegion::Off) yields live() == Some(Live::Off) (property PRESENT + explicitly off) while None yields live() == None (property ABSENT); the two shapes are documented as semantically equivalent (lib.rs:204-206) but the translator emits structurally distinct nodes; load-bearing mutation = dropping the Off arm (lib.rs:437) so Off no longer produces Some(Live::Off) REDs this
#[test]
fn off_is_some_live_off_not_none() {
    let off_live = ax_node_to_accesskit(&alert_with_live(AxLiveRegion::Off)).live();
    assert_eq!(
        off_live,
        Some(Live::Off),
        "ax-live-8: Some(AxLiveRegion::Off) must map to Some(Live::Off) — \
         the live property is PRESENT and explicitly Off (NOT absent). \
         Dropping the Off arm at lib.rs:437 REDs this."
    );

    let none_live = ax_node_to_accesskit(&common::neutral_node(AxRole::Alert)).live();
    assert_eq!(
        none_live, None,
        "ax-live-8: live_region == None must leave live() ABSENT."
    );

    // The whole point of the distinction: the two shapes are NOT the same
    // accesskit node-property state.
    assert_ne!(
        off_live, none_live,
        "ax-live-8 (Off-vs-None): Some(AxLiveRegion::Off) (=> Some(Live::Off)) \
         and live_region == None (=> None) must be DISTINCT live() values — \
         Off is present-and-off, None is absent."
    );
}

// SEAM-TEST-TAXONOMY: cell=ax-live-8×exhaustiveness-anchor; kind=ship-gate; mechanism=ties the table walk to common::all_live_regions() — every AxLiveRegion variant the oracle enumerates has exactly one row in common::LIVE_TABLE and translates to a Live for which live() is Some; if a fourth variant ships without a table row this RED-flags the count, keeping live_table_maps_exhaustively genuinely exhaustive
#[test]
fn all_live_regions_covers_three() {
    let regions = common::all_live_regions();
    assert_eq!(
        regions.len(),
        common::LIVE_TABLE.len(),
        "ax-live-8 exhaustiveness: common::all_live_regions() (the [3] \
         variant anchor) and common::LIVE_TABLE must have the same length — \
         a new AxLiveRegion variant needs a new table row."
    );

    // Each enumerated variant has exactly one LIVE_TABLE row AND round-trips
    // to a present (Some) live property through the translator.
    for region in regions {
        let row = common::LIVE_TABLE
            .iter()
            .find(|(r, _)| *r == region)
            .unwrap_or_else(|| panic!("ax-live-8: AxLiveRegion::{region:?} has no LIVE_TABLE row"));
        let got = ax_node_to_accesskit(&alert_with_live(region)).live();
        assert_eq!(
            got,
            Some(row.1),
            "ax-live-8: every enumerated AxLiveRegion variant must translate \
             to its LIVE_TABLE-declared Live (a present live() property)."
        );
    }
}
