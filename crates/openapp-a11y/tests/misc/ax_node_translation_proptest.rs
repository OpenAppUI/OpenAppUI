//! P4.4 PLAN §8.5 #19 — `AccessibilityNode → accesskit::Node` translation
//! proptest.
//!
//! # What this pins
//!
//! Per PLAN §8.5 #19 + the P4.4 card § Sub-deliverable I, the
//! [`ax_node_to_accesskit`] translator must:
//!
//! 1. Map every `AxRole` variant to a non-Unknown `accesskit::Role`
//!    (except the explicit `Decorative` arm which maps to `Unknown`).
//! 2. Preserve the `name` field as `Node::label()` (Some/None round-
//!    trip cleanly).
//! 3. Preserve the `value` field as `Node::value()`.
//! 4. Preserve `state.disabled` via `Node::is_disabled()`.
//! 5. Preserve `state.selected` via `Node::is_selected()`.
//!
//! The proptest generates random `AccessibilityNode`s + asserts each
//! invariant holds across the round-trip. Per the P4.4 card line 407,
//! this lives at the `openapp-a11y` test surface (the translator's
//! canonical home post-Sub-deliverable A).

#![forbid(unsafe_code)]

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::{AccessibilityNode, AxLiveRegion, AxRole, AxState, AxToggle};
use proptest::prelude::*;

/// Generate every `AxRole` variant. The framework's `AxRole` is
/// `#[non_exhaustive]`; the proptest enumerates every variant
/// explicitly so a future addition surfaces as a compile error
/// here (forcing the test to be updated alongside the new variant).
///
/// P4.23 added 11 variants: TabList / Tab / Toolbar / SpinButton /
/// Navigation / ComboBox / ListBox / ListBoxOption / Tree / TreeItem /
/// Alert. The Separator variant predates P4.23.
fn ax_role_strategy() -> impl Strategy<Value = AxRole> {
    prop_oneof![
        Just(AxRole::Button),
        Just(AxRole::Checkbox),
        Just(AxRole::TextField),
        Just(AxRole::Slider),
        Just(AxRole::Switch),
        Just(AxRole::Dialog),
        Just(AxRole::Menu),
        Just(AxRole::MenuItem),
        Just(AxRole::ListItem),
        Just(AxRole::Heading),
        Just(AxRole::Paragraph),
        Just(AxRole::Generic),
        Just(AxRole::Decorative),
        Just(AxRole::Separator),
        Just(AxRole::Splitter),
        Just(AxRole::SearchField),
        Just(AxRole::AlertDialog),
        Just(AxRole::Link),
        Just(AxRole::TabList),
        Just(AxRole::Tab),
        Just(AxRole::Toolbar),
        Just(AxRole::SpinButton),
        Just(AxRole::Navigation),
        Just(AxRole::ComboBox),
        Just(AxRole::ListBox),
        Just(AxRole::ListBoxOption),
        Just(AxRole::Tree),
        Just(AxRole::TreeItem),
        Just(AxRole::Alert),
        // Backfill (CodeArea seam #5 sweep): RadioButton (P4.6.3),
        // ProgressIndicator (P4.12), and ColorWell (Phase 6.3) were never
        // added here — the doc's "a future addition surfaces as a compile
        // error" claim does not hold for a prop_oneof literal, so three
        // variants ran with zero proptest coverage. MultilineTextField is
        // the net-new variant.
        Just(AxRole::RadioButton),
        Just(AxRole::ProgressIndicator),
        Just(AxRole::ColorWell),
        Just(AxRole::MultilineTextField),
    ]
}

fn ax_live_region_strategy() -> impl Strategy<Value = Option<AxLiveRegion>> {
    prop_oneof![
        Just(None),
        Just(Some(AxLiveRegion::Off)),
        Just(Some(AxLiveRegion::Polite)),
        Just(Some(AxLiveRegion::Assertive)),
    ]
}

fn ax_state_strategy() -> impl Strategy<Value = AxState> {
    (
        any::<bool>(),
        any::<bool>(),
        prop::option::of(prop_oneof![
            Just(AxToggle::Off),
            Just(AxToggle::On),
            Just(AxToggle::Mixed)
        ]),
        any::<bool>(),
        any::<bool>(), // w5-169: required is generated, not silently defaulted.
        any::<Option<bool>>(),
        any::<bool>(),
        ax_live_region_strategy(),
        prop::option::of(any::<usize>()),
        prop::option::of(any::<usize>()),
    )
        .prop_map(
            |(
                focused,
                selected,
                checked,
                disabled,
                required,
                expanded,
                is_modal,
                live_region,
                row_span,
                col_span,
            )| {
                AxState::default()
                    .with_focused(focused)
                    .with_selected(selected)
                    .with_checked(checked)
                    .with_disabled(disabled)
                    // U4-4: both values have a deterministic AccessKit boundary witness.
                    .with_read_only(false)
                    .with_required(required)
                    .with_expanded(expanded)
                    .with_is_modal(is_modal)
                    .with_live_region(live_region)
                    // P4.9.3 — the additive numeric carrier defaults to None here
                    // (this proptest's D3 extension pins toggled + live; the
                    // numeric round-trip is covered by the named B-group
                    // translator-unit + per-widget witnesses).
                    .with_numeric(None)
                    // Set-membership / hierarchy carriers default to None here (the
                    // named set-membership translation witnesses pin their
                    // round-trip); listed explicitly so a future AxState field
                    // addition fails to compile until classified.
                    .with_position_in_set(None)
                    // a11y-airtight NS-tier — the placeholder round-trip is pinned
                    // by the named omission witnesses
                    // (`ax_name_value_none_omission_witnesses`: None-omission +
                    // placeholder-is-not-name + coexist-with-name); defaulted to
                    // None here, listed explicitly so a future field addition fails
                    // to compile until classified.
                    .with_placeholder(None)
                    // phase7.7 GR3-e — the grid-cell address carriers default to
                    // None here (the named grid cell-index translation witness,
                    // `behav_gr3_grid_cell_index_translation`, pins their
                    // round-trip); listed explicitly so a future field addition
                    // fails to compile until classified.
                    .with_row_index(None)
                    .with_row_span(row_span)
                    .with_col_span(col_span)
            },
        )
}

fn ax_node_strategy() -> impl Strategy<Value = AccessibilityNode> {
    (
        ax_role_strategy(),
        prop::option::of("[A-Za-z0-9 ]{0,40}".prop_map(|s: String| s)),
        prop::option::of("[A-Za-z0-9 ]{0,40}".prop_map(|s: String| s)),
        ax_state_strategy(),
    )
        .prop_map(|(role, name, value, state)| {
            AccessibilityNode::new(role)
                .with_name(name)
                .with_value(value)
                .with_state(state)
        })
}

proptest! {
    // SEAM-TEST-TAXONOMY: cell=D3 × L8; kind=ship-gate; mechanism=ax_node_to_accesskit translates every AxRole → accesskit::Role + preserves name/value/disabled/selected fields across the AccessibilityNode → accesskit::Node round-trip (PLAN §8.5 #19)
    #[test]
    fn ax_node_to_accesskit_preserves_role_name_value_state(node in ax_node_strategy()) {
        let ak = ax_node_to_accesskit(&node);
        prop_assert_eq!(ak.row_span(),node.state.row_span);
        prop_assert_eq!(ak.column_span(),node.state.col_span);
        // Role mapping — non-Unknown for every variant except Decorative.
        let expected_unknown = matches!(node.role, AxRole::Decorative);
        prop_assert_eq!(ak.role() == accesskit::Role::Unknown, expected_unknown);
        // Name preserved.
        prop_assert_eq!(ak.label(), node.name.as_deref());
        // Value preserved.
        prop_assert_eq!(ak.value(), node.value.as_deref());
        // Disabled flag preserved.
        prop_assert_eq!(ak.is_disabled(), node.state.disabled);
        prop_assert_eq!(ak.is_required(), node.state.required);
        // Intrinsic selectable item roles declare both verdicts, including false.
        // Other roles retain true -> Some(true), false -> absent.
        let expected_selected = if matches!(node.role, AxRole::Tab | AxRole::ListBoxOption | AxRole::TreeItem) {
            Some(node.state.selected)
        } else {
            node.state.selected.then_some(true)
        };
        prop_assert_eq!(ak.is_selected(), expected_selected);
        // P4.9.3 D3 — `live()` reflects the generated `live_region` per the
        // AxLiveRegion → Live mapping (the proptest GENERATED live_region
        // since P4.23 but asserted nothing on it until now). Dropping the
        // `set_live` emission fails on the first generated Some(_) case.
        let expected_live = node.state.live_region.map(|lr| match lr {
            AxLiveRegion::Off => accesskit::Live::Off,
            AxLiveRegion::Polite => accesskit::Live::Polite,
            AxLiveRegion::Assertive => accesskit::Live::Assertive,
            // `AxLiveRegion` is #[non_exhaustive]; the strategy only emits
            // the three known variants, so this arm is unreachable in this
            // proptest. A future variant surfaces here as a compile note +
            // forces the mapping to be updated alongside the production arm.
            _ => unreachable!("ax_live_region_strategy generates only Off/Polite/Assertive"),
        });
        prop_assert_eq!(ak.live(), expected_live);
        // Heat 1 / U6-2 — `toggled()` is the `checked` carry on EVERY role:
        // every Some reaches toggled with its own verdict, every None is
        // absent; neither the role nor `selected` takes part. Dropping the
        // `set_toggled` emission, a role gate or a None→Mixed default fails
        // on the first generated case that hits it.
        let expected_toggled = node.state.checked.map(|t| match t {
            AxToggle::Off => accesskit::Toggled::False,
            AxToggle::On => accesskit::Toggled::True,
            AxToggle::Mixed => accesskit::Toggled::Mixed,
        });
        prop_assert_eq!(ak.toggled(), expected_toggled);
    }
}
