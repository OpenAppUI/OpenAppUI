//! `ax_node_to_accesskit` adversarial FUZZ (proptest idiom — the established
//! in-crate fuzz harness; cf. `openapp-text/tests/fuzz_s3_*`).
//!
//! `ax_node_to_accesskit` is a pure, TOTAL function: zero `unwrap`/`expect`/
//! `panic!`/`unreachable!`/`unsafe`, no indexing/slicing, no trapping
//! arithmetic. Its only "external" data are `Option<String>` (Rust strings are
//! always valid UTF-8) and `Option<f64>` sub-fields (forwarded verbatim). So
//! unlike `openapp-text` (whose byte-range surface a libfuzzer pass found a real
//! panic in), there is no crash surface here for a raw-byte libfuzzer to chew
//! on. This proptest target instead hammers the translator with ADVERSARIAL
//! field values and asserts the full invariant bundle after EVERY case:
//!
//!  I1. No panic across construction + every getter read.
//!  I2. `role()` equals the INDEPENDENT hand-coded `common::ROLE_TABLE` row.
//!  I3. `label()` / `value()` round-trip `name` / `value` verbatim
//!      (Some(str) ↔ Some, None ↔ None) — even for NUL / control / RTL /
//!      combining / zero-width / BOM / emoji / multi-KB strings.
//!  I4. `is_disabled` / `is_selected` / `is_expanded` / `is_modal` reflect state
//!      (Tab/ListBoxOption/TreeItem selection is always present; other roles retain false → None).
//!  I5. `live()` equals the `common::LIVE_TABLE` mapping (None → None).
//!  I6. `toggled()` equals the role-aware checked rule (Checkbox/Switch tri-state;
//!      Button only when Some; every other role → None).
//!  I7. Each present numeric sub-field round-trips by BIT equality (`to_bits`,
//!      so NaN/±0 compare correctly); absent sub-fields → None.
//!  I8. `focused` has NO node-level effect — flipping it yields an EQUAL
//!      `accesskit::Node` (checked via PartialEq; skipped only when the numeric
//!      carrier holds a NaN, where `Node` equality is intentionally unreliable).
//!
//! Adversarial strings: empty, ASCII control + NUL, zero-width space, RTL
//! override, combining marks, CJK, emoji, BOM, quote/backslash, random `char`,
//! and multi-kilobyte runs. Adversarial f64: NaN, ±Inf, ±0, MIN, MAX, MIN_POSITIVE,
//! EPSILON, and any `f64`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use accesskit::{Live, Role, Toggled};
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::{AccessibilityNode, AxLiveRegion, AxNumeric, AxRole, AxState, AxToggle};
use proptest::prelude::*;

// ── INDEPENDENT reference rules (hand-coded; never call production) ──

fn expected_role(node: &openapp_a11y::AccessibilityNode) -> Role {
    // Named-Generic promotion (live-VO finding #3): a Generic carrying a name
    // translates to Role::Group so it survives accesskit_consumer's
    // GenericContainer hoisting filter; anonymous Generic stays hoisted.
    if node.role == AxRole::Generic && node.name.is_some() {
        return Role::Group;
    }
    common::ROLE_TABLE
        .iter()
        .find(|(r, _)| *r == node.role)
        .map(|(_, k)| *k)
        .expect("every AxRole has a ROLE_TABLE row")
}

fn expected_live(region: AxLiveRegion) -> Live {
    common::LIVE_TABLE
        .iter()
        .find(|(r, _)| *r == region)
        .map(|(_, k)| *k)
        .expect("every AxLiveRegion has a LIVE_TABLE row")
}

/// Heat 1 / U6-2: the `checked` carry alone decides `toggled`, on every role
/// (`_role` and `_selected` stay in the signature to keep the call site
/// stating that they play no part).
fn expected_toggled(_role: AxRole, checked: Option<AxToggle>, _selected: bool) -> Option<Toggled> {
    checked.map(|t| match t {
        AxToggle::Off => Toggled::False,
        AxToggle::On => Toggled::True,
        AxToggle::Mixed => Toggled::Mixed,
    })
}

/// Verbatim f64 equality including NaN / ±0 (getter must echo the exact bits).
fn bits_eq(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits()
}

// ── Adversarial generators ──

fn nasty_string() -> impl Strategy<Value = String> {
    let nasty_char = prop_oneof![
        Just('\u{0}'), // NUL
        Just('\n'),
        Just('\t'),
        Just('\u{200B}'), // zero-width space
        Just('\u{202E}'), // RTL override
        Just('\u{0301}'), // combining acute
        Just('\u{FEFF}'), // BOM
        Just('中'),       // 3-byte CJK
        Just('😀'),       // 4-byte emoji
        Just('"'),
        Just('\\'),
        Just(' '),
        any::<char>(),
    ];
    prop_oneof![
        6 => prop::collection::vec(nasty_char, 0..16).prop_map(|v| v.into_iter().collect::<String>()),
        1 => (1usize..4096).prop_map(|n| "x".repeat(n)), // multi-KB run
        1 => Just(String::new()),
    ]
}

fn nasty_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(f64::NEG_INFINITY),
        Just(0.0_f64),
        Just(-0.0_f64),
        Just(f64::MIN),
        Just(f64::MAX),
        Just(f64::MIN_POSITIVE),
        Just(f64::EPSILON),
        any::<f64>(),
    ]
}

fn ax_role() -> impl Strategy<Value = AxRole> {
    (0usize..31).prop_map(|i| common::all_ax_roles()[i])
}

fn ax_numeric() -> impl Strategy<Value = AxNumeric> {
    (
        prop::option::of(nasty_f64()),
        prop::option::of(nasty_f64()),
        prop::option::of(nasty_f64()),
        prop::option::of(nasty_f64()),
    )
        .prop_map(|(value, min, max, step)| {
            AxNumeric::default()
                .with_value(value)
                .with_min(min)
                .with_max(max)
                .with_step(step)
        })
}

fn ax_live() -> impl Strategy<Value = Option<AxLiveRegion>> {
    prop::option::of((0usize..3).prop_map(|i| common::all_live_regions()[i]))
}

prop_compose! {
    fn ax_state()(
        focused in any::<bool>(),
        selected in any::<bool>(),
        checked in prop::option::of(prop_oneof![Just(AxToggle::Off), Just(AxToggle::On), Just(AxToggle::Mixed)]),
        disabled in any::<bool>(),
        required in any::<bool>(),
        expanded in any::<Option<bool>>(),
        is_modal in any::<bool>(),
        live_region in ax_live(),
        numeric in prop::option::of(ax_numeric()),
        position_in_set in prop::option::of(any::<usize>()),
        size_of_set in prop::option::of(any::<usize>()),
        level in prop::option::of(any::<usize>()),
        // a11y-airtight NS-tier — fuzz the placeholder string too (incl.
        // control chars / empty) so the set_placeholder path is exercised for
        // panic-safety, not just defaulted to None.
        placeholder in prop::option::of("[\\PC ]{0,40}"),
        // phase7.7 GR3-e — fuzz the grid-cell address carriers (incl. usize
        // extremes) so the set_row_index / set_column_index stamping path is
        // exercised for panic-safety.
        row_index in prop::option::of(any::<usize>()),
        col_index in prop::option::of(any::<usize>()),
        row_span in prop::option::of(any::<usize>()),
        col_span in prop::option::of(any::<usize>()),
    ) -> AxState {
        AxState::default()
            .with_focused(focused)
            .with_selected(selected)
            .with_checked(checked)
            .with_disabled(disabled)
            // U4-4: true/false mapping is pinned by the deterministic flag witness.
            .with_read_only(false)
            .with_required(required)
            .with_expanded(expanded)
            .with_is_modal(is_modal)
            .with_live_region(live_region)
            .with_numeric(numeric)
            .with_position_in_set(position_in_set)
            .with_size_of_set(size_of_set)
            .with_level(level)
            .with_placeholder(placeholder)
            .with_row_index(row_index)
            .with_col_index(col_index)
            .with_row_span(row_span)
            .with_col_span(col_span)
    }
}

prop_compose! {
    fn ax_node()(
        role in ax_role(),
        name in prop::option::of(nasty_string()),
        value in prop::option::of(nasty_string()),
        state in ax_state(),
    ) -> AccessibilityNode {
        AccessibilityNode::new(role).with_name(name).with_value(value).with_state(state)
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 20_000, ..ProptestConfig::default() })]

    // SEAM-TEST-TAXONOMY: cell=ax-fuzz×total-function; kind=fuzz; mechanism=ax_node_to_accesskit never panics + every accesskit::Node getter round-trips the AccessibilityNode field across 20k adversarial (NaN/Inf/NUL/RTL/combining/emoji/multi-KB) inputs; the full invariant bundle (I1–I8) holds after every case
    #[test]
    fn ax_node_to_accesskit_total_and_invariant_preserving(node in ax_node()) {
        // I1: this call (and the getter reads below) must not panic.
        let ak = ax_node_to_accesskit(&node);

        // I2: role.
        prop_assert_eq!(ak.role(), expected_role(&node));

        // I3: name/value round-trip verbatim.
        prop_assert_eq!(ak.label(), node.name.as_deref());
        prop_assert_eq!(ak.value(), node.value.as_deref());

        // I4: flag state.
        prop_assert_eq!(ak.is_disabled(), node.state.disabled);
        prop_assert_eq!(
            ak.is_selected(),
            if matches!(node.role, AxRole::Tab | AxRole::ListBoxOption | AxRole::TreeItem) {
                Some(node.state.selected)
            } else {
                node.state.selected.then_some(true)
            }
        );
        prop_assert_eq!(ak.is_expanded(), node.state.expanded);
        prop_assert_eq!(ak.is_modal(), node.state.is_modal);

        // I5: live region.
        prop_assert_eq!(ak.live(), node.state.live_region.map(expected_live));

        // I6: role-aware toggled.
        prop_assert_eq!(ak.toggled(), expected_toggled(node.role, node.state.checked, node.state.selected));

        // I7: numeric sub-fields round-trip by bits (NaN/±0 safe).
        let n = node.state.numeric;
        match n.and_then(|c| c.value) {
            Some(v) => prop_assert!(ak.numeric_value().map(|g| bits_eq(g, v)).unwrap_or(false)),
            None => prop_assert_eq!(ak.numeric_value(), None),
        }
        match n.and_then(|c| c.min) {
            Some(v) => prop_assert!(ak.min_numeric_value().map(|g| bits_eq(g, v)).unwrap_or(false)),
            None => prop_assert_eq!(ak.min_numeric_value(), None),
        }
        match n.and_then(|c| c.max) {
            Some(v) => prop_assert!(ak.max_numeric_value().map(|g| bits_eq(g, v)).unwrap_or(false)),
            None => prop_assert_eq!(ak.max_numeric_value(), None),
        }
        match n.and_then(|c| c.step) {
            Some(v) => prop_assert!(ak.numeric_value_step().map(|g| bits_eq(g, v)).unwrap_or(false)),
            None => prop_assert_eq!(ak.numeric_value_step(), None),
        }

        // I9: valid public ordinals encode zero-based; cardinality stays exact.
        prop_assert_eq!(ak.position_in_set(), node.state.position_in_set.and_then(|v| v.checked_sub(1)));
        prop_assert_eq!(ak.size_of_set(), node.state.size_of_set);
        prop_assert_eq!(ak.level(), node.state.level.and_then(|v| v.checked_sub(1)));
        prop_assert_eq!(ak.row_span(),node.state.row_span);
        prop_assert_eq!(ak.column_span(),node.state.col_span);

        // I8: focused has no node-level effect. Node PartialEq is unreliable when
        // the numeric carrier holds a NaN (NaN != NaN), so skip only that case.
        let numeric_has_nan = n.is_some_and(|c| {
            [c.value, c.min, c.max, c.step]
                .into_iter()
                .flatten()
                .any(f64::is_nan)
        });
        if !numeric_has_nan {
            let mut flipped = node.clone();
            flipped.state.focused = !node.state.focused;
            prop_assert!(ax_node_to_accesskit(&flipped) == ak);
        }
    }
}
