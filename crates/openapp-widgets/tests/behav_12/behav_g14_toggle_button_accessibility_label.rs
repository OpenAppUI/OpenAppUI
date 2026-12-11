//! **GAPS G14 — `ToggleButton::accessibility_label` (icon-only toggle name).**
//!
//! Authored RED-first (the builder is absent on committed source), GREENED by
//! the G14 production wiring in the SAME change, lands GREEN-by-execution.
//!
//! # What this witnesses
//!
//! An ICON-ONLY toggle — the CoWriter-on-OpenApp header B/I/U controls, built
//! as `toggle_button("").icon(owned_icon(OpenIcon::Bold))` with an EMPTY label
//! — must be able to carry an accessible NAME. `ToggleButton::accessibility()`
//! ALWAYS publishes a node (`AxRole::Button` + the checked latch), but its
//! `name` was hard-wired to `Some(self.label.get())`; with an empty label that
//! is `Some("")`, so AT clients announce an *unnamed* toggle. `Button` already
//! ships `.accessibility(role, name)` (button.rs) to name an icon-only push
//! button; `ToggleButton` shipped NEITHER `.accessibility()` NOR
//! `.accessibility_label()`.
//!
//! The band-aid-immune observable is the REAL `openapp_widget::AccessibilityNode`
//! returned by `Widget::accessibility()` — the SAME method the framework's
//! step-10 `publish_ax` invokes through the arena resolver, whose `name` the
//! downstream `ax_node_to_accesskit` translation feeds to AccessKit. NOT a
//! return-value proxy, a trace, or a source grep.
//!
//! # Why this is RED before the wiring
//!
//! GAP — `ToggleButton` carries no `accessibility_name` field and no
//! `.accessibility_label(..)` builder, so `Test 1` below cannot even name the
//! override method: the file fails to COMPILE against committed source
//! (`no method named accessibility_label`). That IS the RED-for-the-right-reason
//! (an absent additive builder). Greens when the field + builder + name
//! resolution (`self.accessibility_name.clone().or_else(|| Some(self.label.get()))`)
//! land.
//!
//! # AP#18 — the literal revert that re-REDs
//!
//! Revert the `accessibility()` name resolution back to the hard-wired
//! `name: Some(self.label.get())` (dropping the `accessibility_name` override):
//! Test 1's icon-only toggle then publishes `name == Some("")` → the
//! `assert_eq!` fires RED again. Reverting the builder / field re-introduces the
//! compile RED.
//!
//! # DO NOT delete or `#[ignore]` this test.
//!
//! It is the G14 ship-gate: an icon-only toggle without an accessible name is an
//! AT regression. Registry pointer: `docs/GAPS.md` §G14 (CoWriter dogfood port).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{toggle_button, ToggleButton};

// ════════════════════════════════════════════════════════════════════════
// Test 1 — the gap: an ICON-ONLY toggle (empty label) carries its a11y name
//          from `.accessibility_label(..)`, NOT the empty label.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn icon_only_toggle_publishes_accessibility_label_as_name() {
    on_main(|| {
        // The CoWriter header B/I/U shape: empty label + a leading icon. The
        // icon is irrelevant to the a11y `name` path (it never reaches
        // `accessibility()`), so the empty label alone reproduces the gap.
        let tb: ToggleButton =
            toggle_button("", openapp_signals::Signal::new(false)).accessibility_label("Bold");
        let node = crate::common::published_root_node(|| tb)
            .expect("ToggleButton::accessibility() always publishes a node (AxRole::Button)");
        assert_eq!(
            node.name.as_deref(),
            Some("Bold"),
            "G14 — an icon-only ToggleButton with an empty label must announce \
             the name supplied via `.accessibility_label(\"Bold\")`, not the \
             empty label. Got {:?}: `accessibility()` hard-wires \
             `name: Some(self.label.get())` (== Some(\"\")). Greens when the \
             `accessibility_name` override is consulted first. AP#18: reverting \
             the resolution to `Some(self.label.get())` re-REDs this.",
            node.name
        );
        // Naming a toggle must NOT strip the button+checked semantics AT relies
        // on: the node stays `AxRole::Button` with the latch exposed as checked.
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::Button,
            "G14 — `.accessibility_label(..)` names the toggle without changing \
             its role; it stays a checkable button."
        );
        assert_eq!(
            node.state.checked,
            Some(openapp_widget::AxToggle::Off),
            "G14 — the off latch is still published as `checked: Some(false)` \
             after naming; the label override must not clobber the checked carry."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// Test 2 — the override WINS over a non-empty label (mirrors Button, where
//          `accessibility_name` takes precedence over label-from-content).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn accessibility_label_overrides_a_set_label() {
    on_main(|| {
        let tb: ToggleButton = toggle_button("visible text", openapp_signals::Signal::new(false))
            .accessibility_label("Screen-reader name");
        let node = crate::common::published_root_node(|| tb)
            .expect("ToggleButton::accessibility() always publishes a node");
        assert_eq!(
            node.name.as_deref(),
            Some("Screen-reader name"),
            "G14 — an explicit `.accessibility_label(..)` overrides the visible \
             label as the announced name (the ARIA name-override case)."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// Test 3 — additive: a toggle with NO override still names from its label
//          (byte-identical to pre-G14 behavior; the guard against a regression
//          that flips the default off).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn no_override_still_names_from_label() {
    on_main(|| {
        let tb: ToggleButton = toggle_button("Italic", openapp_signals::Signal::new(false));
        let node = <ToggleButton as Widget>::accessibility(&tb)
            .expect("ToggleButton::accessibility() always publishes a node");
        assert_eq!(
            node.name.as_deref(),
            Some("Italic"),
            "G14 — a labelled toggle with no `.accessibility_label(..)` still \
             announces its label (unchanged from pre-G14). The new field only \
             OVERRIDES when set; it never suppresses the label fallback."
        );
    });
}
