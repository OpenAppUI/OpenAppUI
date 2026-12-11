//! **openapp-a11y airtight — name/value `None`-omission witnesses.**
//!
//! These tests pin the two GENUINELY-GUARDED `None` branches of
//! [`openapp_a11y::ax_node_to_accesskit`] (`lib.rs:417-419` for `name`,
//! `lib.rs:420-422` for `value`): when `AccessibilityNode.name` /
//! `AccessibilityNode.value` is `None`, the translator must emit **no**
//! `label` / `value` property at all — `label()` / `value()` return `None`,
//! **NOT** `Some("")`. The `if let Some(name) = node.name.as_deref()` guard
//! is load-bearing: it is the difference between "the property is absent"
//! and "the property is present-but-empty-string", which AT clients treat
//! differently (an empty label is not the same as no label).
//!
//! Every assertion reads a real `accesskit::Node` getter (`label()` /
//! `value()`), never a source-presence grep and never a mirror of the
//! production `match`/`if let` inline (TEST DOCTRINE (3) — band-aid-immune).
//! All cases are deterministic, hand-enumerated (no proptest/RNG).
//!
//! # What this file pins
//!
//! - **None/None (Generic):** `name: None, value: None` → `label() == None`
//!   **and** `value() == None`. Both `None` branches are real guards, not
//!   always-emit-empty.
//! - **mixed (name present, value absent):** `name: Some("x"), value: None`
//!   → `label() == Some("x")` **and** `value() == None`. The `value` `None`
//!   branch is independent of the `name` `Some` branch — emitting one does
//!   not force the other.
//! - **companion (name absent, value present):** `name: None,
//!   value: Some("v")` → `label() == None` **and** `value() == Some("v")`.
//!   The `name` `None` branch is independent of the `value` `Some` branch.
//! - **placeholder None-omission:** `state.placeholder: None` → `placeholder()
//!   == None` (the property is absent, not `Some("")`).
//! - **placeholder is NOT the name (a11y-airtight NS-tier):** `name: None,
//!   state.placeholder: Some(hint)` → `label() == None` **and**
//!   `placeholder() == Some(hint)`. The placeholder rides the dedicated
//!   accesskit Placeholder channel; it must NEVER leak into the accessible
//!   NAME (the live-VoiceOver bug: an unlabelled `text_field` announced its
//!   placeholder as its label). An explicit name + a placeholder coexist on
//!   separate channels.
//!
//! # Load-bearing MUTATION ARM (the lib.rs revert that turns these RED)
//!
//! Changing `lib.rs:417` from the guarded
//! `if let Some(name) = node.name.as_deref() { ak.set_label(name); }` to an
//! UNCONDITIONAL `ak.set_label(node.name.as_deref().unwrap_or(""));` makes
//! `label()` return `Some("")` instead of `None` on the `name: None` path —
//! re-REDs `generic_none_name_none_value_omits_both_label_and_value` and
//! `companion_name_none_value_some_omits_label_keeps_value`. The symmetric
//! mutation on `lib.rs:420` (unconditional `set_value(..unwrap_or(""))`)
//! re-REDs `mixed_name_some_value_none_keeps_label_omits_value`.
//!
//! accesskit 0.23 fact: `accesskit::Node` derives only
//! (Clone, Default, PartialEq) — NO Debug — so two Nodes are compared with
//! `==`; here we only read `label()`/`value()` which return
//! `Option<&str>`, comparable directly.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::neutral_node;
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::{AccessibilityNode, AxRole, AxState};

// SEAM-TEST-TAXONOMY: cell=name/value-None-omission×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit leaves BOTH label() and value() == None when name == None AND value == None (Generic neutral node) — the None branches are genuinely guarded, not always-emit-empty-string; load-bearing mutation = changing lib.rs:417 to unconditional `ak.set_label(node.name.as_deref().unwrap_or(""))` makes label() == Some("") → re-RED
#[test]
fn generic_none_name_none_value_omits_both_label_and_value() {
    // Generic role, name: None, value: None, default state (the neutral node).
    let node = neutral_node(AxRole::Generic);
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.label(),
        None,
        "name == None must leave the label property ABSENT (label() == None), \
         NOT present-but-empty (Some(\"\")). The `if let Some(name) = \
         node.name.as_deref()` guard at lib.rs:417 is load-bearing — \
         changing it to an unconditional set_label(..unwrap_or(\"\")) re-REDs \
         this."
    );
    assert_eq!(
        ak.value(),
        None,
        "value == None must leave the value property ABSENT (value() == None), \
         NOT Some(\"\"). The `if let Some(value) = node.value.as_deref()` \
         guard at lib.rs:420 is load-bearing."
    );
}

// SEAM-TEST-TAXONOMY: cell=name/value-None-omission×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit emits label() == Some("x") for name == Some("x") while leaving value() == None for value == None — the value None branch is INDEPENDENT of the name Some branch (emitting label does not force value); load-bearing mutation = changing lib.rs:420 to unconditional set_value(..unwrap_or("")) makes value() == Some("") → re-RED
#[test]
fn mixed_name_some_value_none_keeps_label_omits_value() {
    let node = AccessibilityNode::new(AxRole::Button).with_name(Some("x".to_string()));
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.label(),
        Some("x"),
        "name == Some(\"x\") must publish label() == Some(\"x\")."
    );
    assert_eq!(
        ak.value(),
        None,
        "value == None must leave value() == None EVEN WHEN name is Some — \
         the value None branch is independent of the name Some branch. \
         Changing lib.rs:420 to unconditional set_value(..unwrap_or(\"\")) \
         makes value() == Some(\"\") → re-RED."
    );
}

// SEAM-TEST-TAXONOMY: cell=name/value-None-omission×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit leaves label() == None for name == None while emitting value() == Some("v") for value == Some("v") — the name None branch is INDEPENDENT of the value Some branch (emitting value does not force label); load-bearing mutation = changing lib.rs:417 to unconditional set_label(..unwrap_or("")) makes label() == Some("") → re-RED
#[test]
fn companion_name_none_value_some_omits_label_keeps_value() {
    let node = AccessibilityNode::new(AxRole::TextField).with_value(Some("v".to_string()));
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.label(),
        None,
        "name == None must leave label() == None EVEN WHEN value is Some — \
         the name None branch is independent of the value Some branch. \
         Changing lib.rs:417 to unconditional set_label(..unwrap_or(\"\")) \
         makes label() == Some(\"\") → re-RED (the headline mutation arm)."
    );
    assert_eq!(
        ak.value(),
        Some("v"),
        "value == Some(\"v\") must publish value() == Some(\"v\")."
    );
}

// SEAM-TEST-TAXONOMY: cell=placeholder-None-omission×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit leaves placeholder() == None when state.placeholder == None (neutral node) — the guard is genuine, not always-emit-empty; load-bearing mutation = making the emit unconditional (set_placeholder(..unwrap_or(""))) makes placeholder() == Some("") → re-RED
#[test]
fn placeholder_none_omits_placeholder_property() {
    // A neutral node carries `state.placeholder == None` (AxState::default).
    let node = neutral_node(AxRole::TextField);
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.placeholder(),
        None,
        "state.placeholder == None must leave the placeholder property ABSENT \
         (placeholder() == None), NOT present-but-empty (Some(\"\")). The \
         `if let Some(placeholder) = node.state.placeholder.as_deref()` guard \
         in ax_node_to_accesskit is load-bearing — removing it (or making the \
         emit unconditional) re-REDs this."
    );
}

// SEAM-TEST-TAXONOMY: cell=placeholder-Some-is-NOT-name×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit routes state.placeholder to accesskit set_placeholder (placeholder()==Some) while name==None leaves label()==None — the placeholder is a HINT channel, NEVER the accessible NAME (the NS-tier VoiceOver bug: placeholder leaked into label); load-bearing mutation = deleting the set_placeholder block drops placeholder()→None → re-RED; folding placeholder back into name would make label()==Some → re-RED
#[test]
fn placeholder_some_publishes_to_placeholder_channel_not_label() {
    // The canonical NS-tier shape: a placeholder-only field. `name` is None
    // (no explicit label / labelled_by), `state.placeholder` carries the hint.
    let node = AccessibilityNode::new(AxRole::TextField)
        .with_value(Some(String::new()))
        .with_state(AxState::default().with_placeholder(Some("you@example.com".to_string())));
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.placeholder(),
        Some("you@example.com"),
        "state.placeholder == Some(hint) must publish placeholder() == \
         Some(hint) via accesskit set_placeholder."
    );
    assert_eq!(
        ak.label(),
        None,
        "the placeholder must NOT leak into the accessible NAME — with name == \
         None the label property stays ABSENT even though a placeholder is \
         published. This is the NS-tier regression: VoiceOver used to announce \
         the placeholder as the field's label. Folding the placeholder back \
         into `name` (the old zero-API name floor) re-REDs this."
    );
}

// SEAM-TEST-TAXONOMY: cell=placeholder×explicit-name-coexist×translator-unit; kind=ship-gate; mechanism=an explicit label and a placeholder are INDEPENDENT channels — label()==Some(explicit) AND placeholder()==Some(hint) coexist (the explicit name never suppresses the hint, and the hint never overwrites the name)
#[test]
fn explicit_name_and_placeholder_coexist_on_separate_channels() {
    let node = AccessibilityNode::new(AxRole::TextField)
        .with_name(Some("Email address".to_string()))
        .with_value(Some(String::new()))
        .with_state(AxState::default().with_placeholder(Some("you@example.com".to_string())));
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.label(),
        Some("Email address"),
        "an explicit name publishes label() unchanged even when a placeholder \
         is also present."
    );
    assert_eq!(
        ak.placeholder(),
        Some("you@example.com"),
        "the placeholder publishes on its own channel independent of the name."
    );
}
