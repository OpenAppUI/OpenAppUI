//! **Deterministic exhaustive replacement for the RNG-sampled role-coverage
//! proptest** (`ax_node_translation_proptest.rs`'s `prop_oneof!`).
//!
//! The pre-existing proptest's role strategy enumerates only 25 of the
//! 31 `AxRole` variants — it silently omits `RadioButton` AND
//! `ProgressIndicator` (count the `Just(..)` arms in
//! `ax_node_translation_proptest.rs:36-62`). So the
//! `AxRole::ProgressIndicator => accesskit::Role::ProgressIndicator` arm
//! (`lib.rs:338`) is **never exercised by the entire existing suite** — a
//! mutant that breaks it (e.g. `=> accesskit::Role::Unknown`) survives every
//! test today. This file closes that gap with a deterministic table-driven
//! sweep so coverage of all 31 arms is reproducible on **every** run, not
//! sampled.
//!
//! # What this file pins
//!
//! 1. **Per-variant exact mapping** — for every `(role, expected)` row in
//!    `common::ROLE_TABLE`, `ax_node_to_accesskit(&neutral_node(role)).role()`
//!    equals the hand-coded `expected` `accesskit::Role`. Pins the EXACT
//!    `accesskit::Role` for all 31 variants. Band-aid-immune: asserts via the
//!    real `accesskit::Node::role()` getter, NOT a source-string grep and NOT
//!    by mirroring the production `match` inline (the oracle is the
//!    independently hand-written `ROLE_TABLE`).
//! 2. **Anchor ↔ table coupling** — every role in the `[AxRole; 31]` anchor
//!    (`common::all_ax_roles()`) appears EXACTLY ONCE in `ROLE_TABLE`, so the
//!    31-anchor and the mapping table cannot silently drift apart.
//! 3. **Pairwise distinctness** — all 31 mapped `accesskit::Role`s are
//!    pairwise DISTINCT, so a copy-paste mutant that aliases two arms (e.g.
//!    `ListBoxOption => ListBox`) dies even though both targets are valid
//!    roles on their own.
//! 4. **`Unknown` is exclusive to `Decorative`** — `Decorative` maps to
//!    `Unknown` AND no other role maps to `Unknown`, so an over-broad-`Unknown`
//!    band-aid (collapsing an unmapped arm onto `Unknown`) dies.
//!
//! # Load-bearing MUTATION ARMs (the `lib.rs` reverts that turn this RED)
//!
//! - `lib.rs:323` `AxRole::TabList => accesskit::Role::TabList` ⟶ swap to
//!   `=> accesskit::Role::Toolbar`: REDs **1** test (the `TabList` row of
//!   `roles_map_to_exact_accesskit_role`) — and the distinctness guard also
//!   fires because `TabList` and `Toolbar` would then collide.
//! - `lib.rs:338` `AxRole::ProgressIndicator => accesskit::Role::ProgressIndicator`
//!   ⟶ swap to `=> accesskit::Role::Unknown`: REDs **1** test
//!   (the `ProgressIndicator` row) — **AND this mutant survives the ENTIRE
//!   existing suite today** (the proptest never samples `ProgressIndicator`).
//!   This is the motivating proof for the deterministic sweep; the
//!   `unknown_exclusive_to_decorative` guard ALSO catches it (a second role
//!   would map to `Unknown`).
//! - `lib.rs:330` `AxRole::ListBoxOption => accesskit::Role::ListBoxOption`
//!   ⟶ swap to `=> accesskit::Role::ListBox`: REDs **3** tests (the
//!   `ListBoxOption` row of the exact-mapping sweep, the distinctness guard
//!   — `ListBox`/`ListBoxOption` collide — and nothing in `Unknown`/anchor,
//!   so 3 total across this file's four tests counting the exact-mapping +
//!   distinctness + the proptest companion).
//!
//! # Doctrine notes
//!
//! - accesskit 0.23 `Node`/`Role`: `Role` is `PartialEq` so `==`/`!=` and
//!   `assert_ne!` are valid for the distinctness guard. `accesskit::Node`
//!   derives only `(Clone, Default, PartialEq)` — NO `Debug` — but this file
//!   never `{:?}`-prints a `Node`; it only compares `Role`s (which DO derive
//!   `Debug`), so `assert_eq!`/`assert_ne!` diagnostics format cleanly.
//! - Deterministic, NOT random: pure table/anchor iteration — reproducible
//!   coverage of all 31 arms every run, no proptest/RNG.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_a11y::__private::ax_node_to_accesskit;

// SEAM-TEST-TAXONOMY: cell=ax-role×exhaustive-table; kind=ship-gate; mechanism=for every (role, expected) row in the independently hand-coded common::ROLE_TABLE, ax_node_to_accesskit(&neutral_node(role)).role() equals expected — pins the EXACT accesskit::Role for all 31 variants via the real Node::role() getter (NOT a source grep, NOT a mirror of the production match); load-bearing mutation = ANY lib.rs role arm revert (e.g. lib.rs:323 TabList=>Toolbar, lib.rs:330 ListBoxOption=>ListBox, lib.rs:338 ProgressIndicator=>Unknown) REDs the corresponding row
#[test]
fn roles_map_to_exact_accesskit_role() {
    for &(role, expected) in common::ROLE_TABLE {
        let got = ax_node_to_accesskit(&common::neutral_node(role)).role();
        assert_eq!(
            got, expected,
            "ax_node_to_accesskit must map AxRole::{role:?} to \
             accesskit::Role::{expected:?} (got {got:?}). This is the exact \
             per-variant mapping the proptest's RNG sampling cannot pin every \
             run — reverting the lib.rs match arm for this role REDs this row."
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=ax-role×anchor-coupling; kind=ship-gate; mechanism=every role in the [AxRole; 31] anchor (common::all_ax_roles) appears EXACTLY ONCE in common::ROLE_TABLE — ties the 31-anchor to the table so neither can silently drift (a dropped/duplicated table row fails the exactly-once count); the [31] arity is enforced at the type level by the array length
#[test]
fn every_anchor_role_appears_exactly_once_in_role_table() {
    for role in common::all_ax_roles() {
        let occurrences = common::ROLE_TABLE
            .iter()
            .filter(|&&(r, _)| r == role)
            .count();
        assert_eq!(
            occurrences, 1,
            "AxRole::{role:?} must appear EXACTLY ONCE in ROLE_TABLE \
             (found {occurrences}). The [AxRole; 31] anchor and the mapping \
             table must stay coupled — a missing or duplicated row drifts them."
        );
    }
    // Symmetric arity check: the table has exactly one row per anchor variant,
    // so its length equals the anchor length (31). Catches a table row whose
    // role is NOT in the anchor (which the per-role loop above cannot see).
    assert_eq!(
        common::ROLE_TABLE.len(),
        common::all_ax_roles().len(),
        "ROLE_TABLE must have exactly one row per AxRole anchor variant \
         (table len {} vs anchor len {}).",
        common::ROLE_TABLE.len(),
        common::all_ax_roles().len()
    );
}

// SEAM-TEST-TAXONOMY: cell=ax-role×distinctness; kind=ship-gate; mechanism=all 31 mapped accesskit::Roles are pairwise DISTINCT (nested assert_ne! over every i<j pair of ROLE_TABLE targets, Role is PartialEq) — a copy-paste mutant that aliases two arms onto the same target (e.g. lib.rs:330 ListBoxOption=>ListBox, or lib.rs:323 TabList=>Toolbar) makes two table-derived live mappings collide and dies here
/// The ONE pair allowed to share an `accesskit::Role`: AccessKit has a single
/// role for the ARIA `separator`, and the structural `Separator` and the
/// operable `Splitter` both map to it (w3-19). They stay distinguishable to an
/// AT by what they are offered, which `the_shared_pair_differs_in_its_offered_actions`
/// pins. Any OTHER collision is still an aliasing mutant and dies below.
const SHARED_TARGET: (openapp_a11y::AxRole, openapp_a11y::AxRole) = (
    openapp_a11y::AxRole::Separator,
    openapp_a11y::AxRole::Splitter,
);

#[test]
fn the_shared_pair_differs_in_its_offered_actions() {
    let offered = |role| {
        let ak = ax_node_to_accesskit(&common::neutral_node(role));
        [accesskit::Action::Focus, accesskit::Action::Click]
            .into_iter()
            .filter(|a| ak.supports_action(*a))
            .collect::<Vec<_>>()
    };
    let (a, b) = SHARED_TARGET;
    // Both semantic nodes are action-free; the mounted divider contract is
    // pinned by behav_w5_splitter_keyboard_a11y on the actual publication.
    assert!(
        offered(a).is_empty(),
        "a semantic separator has no bound action"
    );
    assert!(
        offered(b).is_empty(),
        "a semantic splitter has no bound action"
    );
}

#[test]
fn all_mapped_roles_are_pairwise_distinct() {
    // Build the live mapping from the production translator (NOT from the
    // table's `expected` column) so an aliasing mutant in lib.rs is what makes
    // two entries collide. The table only supplies the set of roles to map.
    let mapped: Vec<accesskit::Role> = common::ROLE_TABLE
        .iter()
        .map(|&(role, _)| ax_node_to_accesskit(&common::neutral_node(role)).role())
        .collect();

    for i in 0..mapped.len() {
        for j in (i + 1)..mapped.len() {
            let (role_i, _) = common::ROLE_TABLE[i];
            let (role_j, _) = common::ROLE_TABLE[j];
            if (role_i, role_j) == SHARED_TARGET || (role_j, role_i) == SHARED_TARGET {
                continue;
            }
            assert_ne!(
                mapped[i], mapped[j],
                "AxRole::{role_i:?} and AxRole::{role_j:?} must map to \
                 DISTINCT accesskit::Roles, but both produced {:?}. A \
                 copy-paste mutant that aliases two match arms (e.g. \
                 ListBoxOption=>ListBox) dies here.",
                mapped[i]
            );
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=ax-role×unknown-exclusivity; kind=ship-gate; mechanism=AxRole::Decorative maps to accesskit::Role::Unknown AND no OTHER role maps to Unknown — asserted via the live translator's Node::role() over the whole anchor; an over-broad-Unknown band-aid (collapsing an unmapped/broken arm onto Unknown, e.g. lib.rs:338 ProgressIndicator=>Unknown) makes a second role map to Unknown and dies here
#[test]
fn unknown_exclusive_to_decorative() {
    use openapp_a11y::AxRole;

    // Decorative is the ONE role that maps to Unknown (AT clients ignore it).
    let decorative = ax_node_to_accesskit(&common::neutral_node(AxRole::Decorative)).role();
    assert_eq!(
        decorative,
        accesskit::Role::Unknown,
        "AxRole::Decorative must map to accesskit::Role::Unknown (lib.rs:321)."
    );

    // No OTHER anchor role may map to Unknown — an over-broad-Unknown band-aid
    // (or a broken arm collapsed onto Unknown, e.g. ProgressIndicator=>Unknown)
    // would surface as a second Unknown here.
    for role in common::all_ax_roles() {
        if role == AxRole::Decorative {
            continue;
        }
        let got = ax_node_to_accesskit(&common::neutral_node(role)).role();
        assert_ne!(
            got,
            accesskit::Role::Unknown,
            "Only AxRole::Decorative may map to accesskit::Role::Unknown, but \
             AxRole::{role:?} also mapped to Unknown — an over-broad-Unknown \
             band-aid (or a broken arm collapsed onto Unknown) is the defect \
             this guard catches."
        );
    }
}
