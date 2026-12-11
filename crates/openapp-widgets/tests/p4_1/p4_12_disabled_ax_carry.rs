//! **INTENTIONAL RED — Phase 4.12 disabled-flag a11y carry (Slider / ToggleButton).**
//!
//! EXPECTED TO FAIL until Phase 4.12 <card: disabled-ax-carry>.
//!
//! # What this witnesses
//!
//! A `.disabled(true)` Slider / ToggleButton must PUBLISH its disabled state
//! into the AccessKit tree: the `AccessibilityNode` returned by
//! `Widget::accessibility()` must carry `node.state.disabled == true` (so AT
//! clients announce the control as "unavailable"). The band-aid-immune
//! observable is the REAL `openapp_a11y::AxState.disabled: bool` field
//! (openapp-a11y/src/lib.rs:231) on the translated node — NOT a return-value
//! proxy, a trace, or a source grep. This is the a11y sibling of the C1/C2
//! paint/behavioral disabled witnesses (`p4_12_slider_disabled.rs`,
//! `p4_12_toggle_button_disabled.rs`): those pin the painted dim + the
//! behavioral no-op; THIS pins the AT publish. The
//! Checkbox/Switch/NumberField a11y carry already greens through translation
//! (`ax_widget_round_through_translation.rs:380-424` Group C2); Phase 4.9
//! authored NO a11y-carry witness for Slider / ToggleButton (it ROUTED both to
//! Phase 4.12 — see `p4_9_2_controls_disabled.rs:22-39`).
//!
//! The RadioGroup leg of this same carry rides in the dedicated single-test
//! binary `p4_12_radio_disabled_ax_carry.rs`. RadioGroup's `.disabled()`
//! builder + `is_disabled` field are part of the to-land Phase-4.12 wiring (the
//! sibling `p4_12_radio_disabled.rs` <card: radio-disabled-builder>), absent on
//! committed source today; its surface-absent AP#15 arm is isolated there so it
//! never blocks the two legs that COMPILE + run-RED here (Slider + ToggleButton
//! already ship `is_disabled` + `.disabled()` — slider.rs:215/287,
//! button.rs:718/802).
//!
//! # Why this is RED today (the gap)
//!
//! GAP — each widget's `Widget::accessibility()` builds its `AxState` with a
//! `..openapp_widget::AxState::default()` rest-pattern that leaves the
//! `disabled` field at its `#[derive(Default)]` value of `false`, NEVER
//! reading the widget's own disabled state:
//!   - Slider:       slider.rs:883-886 (`AxState { numeric: Some(_), ..default() }`)
//!   - ToggleButton: button.rs:1072-1075 (`AxState { checked: Some(_), ..default() }`)
//!     So even a `.disabled(true)` control publishes `node.state.disabled == false`.
//!     Each `assert!(node.state.disabled, …)` below therefore fails at RUNTIME on
//!     the real translated `AxState.disabled` field (a genuine band-aid-immune
//!     struct-field read — NOT a compile/setup/precondition error). Both controls
//!     ship the `is_disabled` field + `.disabled()` builder (slider.rs:215/287,
//!     button.rs:718/802), so both legs COMPILE and are runtime-RED today.
//!
//! # Greens ONLY on the genuine production wiring (AP#15)
//!
//! Replace each widget's `..openapp_widget::AxState::default()` rest with an
//! explicit `disabled: self.is_disabled.get(),` field set in the `AxState`
//! literal. Trace end-to-end:
//!   builder → `is_disabled` field → `accessibility()` reads `is_disabled.get()`
//!   → `AxState { disabled: true, .. }` → `AccessibilityNode { state, .. }`
//!   → `node.state.disabled == true`.
//! The framework's step-10 publish (`publish_ax_incremental_with_lookup`, P4.4)
//! invokes this SAME `Widget::accessibility()` method through the arena
//! resolver, so the published node carries the flag verbatim; the downstream
//! `ax_node_to_accesskit` translation then calls `set_disabled()` for any node
//! whose `state.disabled` is true. This is GREENABLE by exactly that mechanism.
//!
//! # AP#18 — the literal revert that re-REDs each witness
//!
//! After the wiring lands, revert either widget's
//! `disabled: self.is_disabled.get(),` field set back to the
//! `..openapp_widget::AxState::default()` rest-pattern (so `disabled` defaults
//! to `false` again) — OR revert its `.disabled()` builder / `is_disabled`
//! field. Either revert makes that widget publish `node.state.disabled == false`
//! for a `.disabled(true)` control → the corresponding
//! `assert!(node.state.disabled, …)` fires RED again.
//!
//! # DO NOT delete or `#[ignore]` this test.
//!
//! It is an honest-RED Phase-4.9-deferred truth-bomb that GREENS when the
//! Phase 4.12 disabled-flag a11y-carry production wiring lands on Slider +
//! ToggleButton. Removing or ignoring it silently drops an accessibility
//! ship-gate. Registry pointer: `docs/build/phase4.12/INDEX.md`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::{toggle_button, Slider, ToggleButton};

// ════════════════════════════════════════════════════════════════════════
// === a11y carry — `.disabled(true)` → published AxState.disabled == true
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P4.12-AX-CARRY×Slider; kind=ship-gate; mechanism=Slider .disabled(true) → is_disabled field → accessibility() must set AxState.disabled = self.is_disabled.get() so the published AccessibilityNode carries state.disabled == true (real AxState field, openapp-a11y/src/lib.rs:231). RED today: slider.rs:885 `..AxState::default()` leaves disabled=false. AP#18: revert `disabled: self.is_disabled.get()` → `..default()` rest → disabled=false → RED.
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_12_SLIDER_AX_DISABLED=1
#[test]
fn slider_disabled_publishes_axstate_disabled_true() {
    on_main(|| {
        let s = Slider::new(Signal::new(0.5)).disabled(true);
        let node = <Slider as Widget>::accessibility(&s)
            .expect("Slider::accessibility() publishes a node (AxRole::Slider)");
        assert!(
            node.state.disabled,
            "P4.12 a11y carry — a `.disabled(true)` Slider must publish \
             AxState.disabled == true on its AccessibilityNode (announced as \
             'unavailable' by AT). Got node.state.disabled == false: \
             slider.rs:883-886 builds `AxState {{ numeric: Some(_), \
             ..AxState::default() }}`, leaving `disabled` at its \
             #[derive(Default)] value of false (never reads \
             `self.is_disabled.get()`). Greens when the AxState literal sets \
             `disabled: self.is_disabled.get()`. AP#18: reverting that field \
             set back to the `..default()` rest re-REDs this."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=P4.12-AX-CARRY×ToggleButton; kind=ship-gate; mechanism=ToggleButton .disabled(true) → is_disabled field → accessibility() must set AxState.disabled = self.is_disabled.get() so the published AccessibilityNode (AxRole::Button) carries state.disabled == true. RED today: button.rs:1074 `..AxState::default()` leaves disabled=false. AP#18: revert `disabled: self.is_disabled.get()` → `..default()` rest → disabled=false → RED.
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_12_TOGGLE_AX_DISABLED=1
#[test]
fn toggle_button_disabled_publishes_axstate_disabled_true() {
    on_main(|| {
        let tb: ToggleButton = toggle_button("Bold", Signal::new(false)).disabled(true);
        let node = <ToggleButton as Widget>::accessibility(&tb)
            .expect("ToggleButton::accessibility() publishes a node (AxRole::Button)");
        assert!(
            node.state.disabled,
            "P4.12 a11y carry — a `.disabled(true)` ToggleButton must publish \
             AxState.disabled == true on its AccessibilityNode (announced as \
             'unavailable' by AT). Got node.state.disabled == false: \
             button.rs:1072-1075 builds `AxState {{ checked: Some(_), \
             ..AxState::default() }}`, leaving `disabled` at its \
             #[derive(Default)] value of false (never reads \
             `self.is_disabled.get()`). Greens when the AxState literal sets \
             `disabled: self.is_disabled.get()`. AP#18: reverting that field \
             set back to the `..default()` rest re-REDs this."
        );
    });
}
