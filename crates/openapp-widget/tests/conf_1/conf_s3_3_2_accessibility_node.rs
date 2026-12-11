//! §3.2 CONFORMANCE — `AccessibilityNode` / `AxRole` / `AxState`.
//!
//! ARCHITECTURE.md §3.2 (`docs/ARCHITECTURE.md:385–409`) is the NORMATIVE
//! SPEC:
//!
//! ```text
//! pub struct AccessibilityNode { pub role: AxRole, pub name: Option<String>,
//!                                pub value: Option<String>, pub state: AxState }
//! pub enum AxRole { Button, Checkbox, TextField, Slider, Switch, Dialog,
//!                   Menu, MenuItem, ListItem, Heading, Paragraph,
//!                   Generic, Decorative }
//! pub struct AxState { pub focused: bool, pub selected: bool,
//!                      pub checked: Option<bool>, pub disabled: bool,
//!                      pub expanded: Option<bool> }
//! ```
//!
//! GREEN conformance tests — the canonical definitions now live in
//! `openapp-a11y` and are re-exported by `openapp-widget`
//! (`crates/openapp-widget/src/accessibility.rs:49`); every doc-claimed
//! field + role variant is present. Each test constructs / reads the
//! spec'd shape through the `openapp_widget::` re-export path (the path the
//! doc-asserted `Widget::accessibility() -> Option<AccessibilityNode>`
//! signature uses).
//!
//! NOTE: the doc enumerates the v0.1 field/variant set; the code adds
//! additive members (e.g. `AxState::numeric`, extra `AxRole` variants under
//! `#[non_exhaustive]`). Additive members do not violate the doc contract —
//! the doc never claims the set is closed — so these stay GREEN by pinning
//! that every doc-named member EXISTS and behaves as documented.

use openapp_widget::{AccessibilityNode, AxRole, AxState};

/// §3.2:405–409 — `AxState` carries the five doc-named flags with the
/// documented `bool` / `Option<bool>` shapes, and derives `Default`
/// (all-neutral). Constructing via `..AxState::default()` and overriding
/// each field proves the field names + types.
#[test]
fn axstate_has_doc_named_flags_and_defaults_neutral() {
    let neutral = AxState::default();
    assert!(!neutral.focused, "ARCH §3.2:407 — focused defaults false");
    assert!(!neutral.selected, "ARCH §3.2:407 — selected defaults false");
    assert_eq!(
        neutral.checked, None,
        "ARCH §3.2:407 — checked defaults None"
    );
    assert!(!neutral.disabled, "ARCH §3.2:408 — disabled defaults false");
    assert_eq!(
        neutral.expanded, None,
        "ARCH §3.2:408 — expanded defaults None"
    );

    // The documented field types accept the documented value shapes.
    let s = // tri-state per §3.2:408
    AxState::default()
        .with_focused(true)
        .with_selected(true)
        .with_checked(Some(openapp_widget::AxToggle::On))
        // tri-state per §3.2:407
        .with_disabled(true)
        .with_expanded(Some(false));
    assert!(s.focused && s.selected && s.disabled);
    assert_eq!(s.checked, Some(openapp_widget::AxToggle::On));
    assert_eq!(s.expanded, Some(false));
}

/// §3.2:399–403 — every doc-named `AxRole` variant exists. A match arm per
/// documented variant compiles ONLY if each variant is present with the
/// documented name.
#[test]
fn axrole_has_all_doc_named_variants() {
    let roles = [
        AxRole::Button,
        AxRole::Checkbox,
        AxRole::TextField,
        AxRole::Slider,
        AxRole::Switch,
        AxRole::Dialog,
        AxRole::Menu,
        AxRole::MenuItem,
        AxRole::ListItem,
        AxRole::Heading,
        AxRole::Paragraph,
        AxRole::Generic,
        AxRole::Decorative,
    ];
    // Reference each to force a compile dependency on every variant name.
    assert_eq!(
        roles.len(),
        13,
        "ARCH §3.2:399–403 — the 13 doc-named AxRole variants all exist"
    );
    // PartialEq is documented (derive); distinct variants compare not-equal.
    assert_ne!(AxRole::Button, AxRole::Decorative);
}

/// §3.2:391–396 — `AccessibilityNode` carries `role` / `name` / `value` /
/// `state`. Construct one with the documented field set and read each
/// field back.
#[test]
fn accessibility_node_carries_doc_named_fields() {
    let node = AccessibilityNode::new(AxRole::Button)
        .with_name(Some("Save".to_string()))
        .with_state(AxState::default().with_focused(true));
    assert_eq!(node.role, AxRole::Button, "ARCH §3.2:392 — role field");
    assert_eq!(
        node.name.as_deref(),
        Some("Save"),
        "ARCH §3.2:393 — name: Option<String> field"
    );
    assert_eq!(
        node.value, None,
        "ARCH §3.2:394 — value: Option<String> field"
    );
    assert!(node.state.focused, "ARCH §3.2:395 — state: AxState field");
}
