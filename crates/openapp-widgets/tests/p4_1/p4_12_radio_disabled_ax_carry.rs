//! **INTENTIONAL RED — Phase 4.12 disabled-flag a11y carry (RadioGroup).**
//!
//! EXPECTED TO FAIL until Phase 4.12 <card: radio-disabled-builder>.
//!
//! # What this witnesses
//!
//! A `.disabled(true)` `RadioGroup<T>` must PUBLISH its disabled state into the
//! AccessKit tree: the `AccessibilityNode` returned by
//! `Widget::accessibility()` must carry `node.state.disabled == true` (so AT
//! clients announce the radio group as "unavailable"). The band-aid-immune
//! observable is the REAL `openapp_a11y::AxState.disabled: bool` field
//! (openapp-a11y/src/lib.rs:231) on the translated node — NOT a return-value
//! proxy, a trace, or a source grep. This is the a11y sibling of the C2
//! behavioral disabled witness `p4_12_radio_disabled.rs` (which pins the
//! disabled-selection no-op); THIS pins the AT publish. The Slider +
//! ToggleButton legs of the same carry ride in `p4_12_disabled_ax_carry.rs`;
//! RadioGroup is split out here because its `.disabled()` builder is part of the
//! to-land Phase-4.12 wiring (absent on committed source), so the surface-absent
//! compile arm must NOT block the two legs that compile + run-RED there.
//!
//! # Why this is RED today (the gap)
//!
//! GAP — `RadioGroup` has NO `is_disabled` field and NO `pub fn disabled(..)`
//! builder on committed source (radio.rs:194-330 — the §6 builder surface stops
//! at `.orientation`; `grep -c "fn disabled" radio.rs == 0`), so the
//! `.disabled(true)` call below is the SURFACE-ABSENT arm of the AP#15 RED —
//! exactly the disposition recorded for the sibling behavioral witness
//! `p4_12_radio_disabled.rs:34-41` / `:70-72` ("the `.disabled(true)` call
//! below does not even resolve … the surface-absent AP#15 RED"). Even once the
//! builder lands, `RadioGroup::accessibility()` builds its node's `AxState`
//! with a `..openapp_widget::AxState::default()` rest-pattern (radio.rs:718-721,
//! `AxState { selected: _, ..default() }`) that leaves the `disabled` field at
//! its `#[derive(Default)]` value of `false`, NEVER reading the group's own
//! disabled state. So a `.disabled(true)` group still publishes
//! `node.state.disabled == false`, and the `assert!(node.state.disabled, …)`
//! below fails at RUNTIME on the real translated `AxState.disabled` field (a
//! genuine band-aid-immune struct-field read — NOT a setup/precondition error).
//!
//! # Greens ONLY on the genuine production wiring (AP#15)
//!
//! Add an `is_disabled` field + `pub fn disabled(self, on: bool) -> Self`
//! builder to `RadioGroup` (the SAME surface the sibling behavioral witness
//! `p4_12_radio_disabled.rs` requires — mirroring Slider slider.rs:215/287 and
//! ToggleButton button.rs:718/802), AND replace the
//! `..openapp_widget::AxState::default()` rest in `RadioGroup::accessibility()`
//! (radio.rs:718-721) with an explicit `disabled: self.is_disabled.get(),`
//! field set. Trace end-to-end:
//!   builder → `is_disabled` field → `accessibility()` reads `is_disabled.get()`
//!   → `AxState { disabled: true, .. }` → `AccessibilityNode { state, .. }`
//!   → `node.state.disabled == true`.
//! The framework's step-10 publish (`publish_ax_incremental_with_lookup`, P4.4)
//! invokes this SAME `Widget::accessibility()` method through the arena
//! resolver, so the published node carries the flag verbatim; the downstream
//! `ax_node_to_accesskit` translation then calls `set_disabled()` for any node
//! whose `state.disabled` is true. This is GREENABLE by exactly that mechanism:
//! the RadioGroup `.disabled()` builder + field is the SAME surface the sibling
//! behavioral witness needs — both green off the one builder/field addition;
//! this witness adds the `accessibility()` carry read on top.
//!
//! # AP#18 — the literal revert that re-REDs this witness
//!
//! After the wiring lands, revert the `disabled: self.is_disabled.get(),` field
//! set in `RadioGroup::accessibility()` (radio.rs:718-721) back to the
//! `..openapp_widget::AxState::default()` rest-pattern (so `disabled` defaults
//! to `false` again) — OR drop the `.disabled()` builder / `is_disabled` field.
//! Either revert makes a `.disabled(true)` group publish
//! `node.state.disabled == false` → `assert!(node.state.disabled, …)` fires
//! RED again (the builder-drop arm is the surface-absent AP#15 RED).
//!
//! Heat 1 / U6-4: the container node no longer sets `disabled` itself — the
//! runtime's `pseudo::DISABLED` fold carries it — so the witness reads the
//! published (mounted) node.
//!
//! # DO NOT delete or `#[ignore]` this test.
//!
//! It is an honest-RED Phase-4.9-deferred truth-bomb that GREENS when the
//! Phase 4.12 RadioGroup `.disabled()` builder + the `accessibility()` carry
//! land. Removing or ignoring it silently drops an accessibility ship-gate.
//! Registry pointer: `docs/build/phase4.12/INDEX.md`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_signals::Signal;
use openapp_widgets::{radio_group, RadioGroup};

// SEAM-TEST-TAXONOMY: cell=P4.12-AX-CARRY×RadioGroup; kind=ship-gate; mechanism=RadioGroup .disabled(true) → is_disabled field → accessibility() sets AxState.disabled = self.is_disabled.get() so the published AccessibilityNode (structural AxRole::RadioGroup container) carries state.disabled == true (real AxState field). AP#18: revert `disabled: self.is_disabled.get()` → `..default()` rest (or drop the builder/field) → disabled=false → RED.
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_12_RADIO_AX_DISABLED=1
#[test]
fn radio_group_disabled_publishes_axstate_disabled_true() {
    on_main(|| {
        // Two-option group; the container publishes its structural
        // AxRole::RadioGroup node carrying the group's disabled state.
        let selected: Signal<u8> = Signal::new(0u8);
        let rg: RadioGroup<u8> = radio_group(selected)
            .option(0u8, "Left")
            .option(1u8, "Right")
            .disabled(true);
        // Heat 1 / U6-4: the container is built by `container_node` and the
        // runtime folds the disabled bit (`pseudo::DISABLED`, which covers the
        // group's own `.disabled(true)`), so the carry is read off the
        // PUBLISHED (mounted) node.
        let node = crate::common::published_root_node(|| rg)
            .expect("RadioGroup publishes a node (AxRole::RadioGroup)");
        assert!(
            node.state.disabled,
            "P4.12 a11y carry — a `.disabled(true)` RadioGroup must publish \
             AxState.disabled == true on its AccessibilityNode (announced as \
             'unavailable' by AT). Got node.state.disabled == false: the \
             AxState literal must set `disabled: self.is_disabled.get()` rather \
             than leaving `disabled` at its #[derive(Default)] value of false. \
             AP#18: reverting that field set (or dropping the builder) re-REDs \
             this."
        );
    });
}
