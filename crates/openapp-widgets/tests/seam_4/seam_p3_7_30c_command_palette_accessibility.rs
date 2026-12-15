//! **P3.7.30c-B — CommandPalette × A11y Matrix-1 closure (row 88).**
//!
//! Audit Matrix-1 cell `CommandPalette × A11y` was `✗
//! [P3.7-PHASE4-FOLD-GAP-J]` pre-P3.7.30c. The card § "2.3 P3.7.30c"
//! lifts it to `✓ 1 [P3.7.30c-B]` via this witness.
//!
//! # Mechanism
//!
//! `CommandPalette<I>` is a composition pair (Path A v0.1) — see
//! `crates/openapp-widgets/src/command_palette.rs:739-749` +
//! `:853-868`:
//!
//! - **Outer wrapper** `CommandPalette<I>::accessibility()` returns
//!   `Some(AccessibilityNode { role: <opt-in>, name, state: { is_modal:
//!   true, .. } })` when `.accessibility(role, name)` was called AND
//!   visibility = `true`. Returns `None` when invisible.
//! - **Inner body** `PaletteBody<I>::accessibility()` returns
//!   `Some(AccessibilityNode { role: AxRole::ListBox, value:
//!   Some(query), .. })` when visible.
//!
//! Per the P3.7.30c card § AxRole-enum check + the spec § 4 Pitfalls
//! #1: the spec-suggested `AxRole::SearchBox` + `AxRole::Option`
//! variants do NOT exist in `openapp-a11y::AxRole` (v0.1 closed enum at
//! `crates/openapp-a11y/src/lib.rs:91-154`). The Path-A v0.1 mapping
//! is:
//!
//! - Outer palette → `AxRole::Dialog` (modal overlay; `state.is_modal =
//!   true`).
//! - Inner body → `AxRole::ListBox` (the AccessKit container for
//!   selectable rows). The query string is published as the ListBox's
//!   `value` so AT clients can announce the in-flight filter.
//! - Per-row `AxRole::ListBoxOption` publishing is NOT in v0.1 — the
//!   palette ships ListBox-container-only per
//!   `PaletteBody::accessibility` rustdoc. A v0.2 follow-on can add
//!   per-row publish if AT-row-readout demands it.
//!
//! These deviations are documented in the impl doc per the spec §4
//! Pitfall #1 rule.
//!
//! # AP#18 load-bearing analysis
//!
//! Revert `CommandPalette::accessibility(role, name)` builder setter
//! line `self.accessibility_role = Some(role);` →
//! `Widget::accessibility` returns `None` → the positive outer
//! assertion `.expect("visible + opted-in palette → Some")` flips RED.
//! Revert `PaletteBody::accessibility` arm
//! `Some(AccessibilityNode { role: openapp_a11y::AxRole::ListBox, …`
//! → the inner ListBox assertion flips RED. Revert the
//! `state.is_modal = true` assignment on the outer →
//! `node.state.is_modal` reads `false` → the modal assertion flips
//! RED. Each line is individually load-bearing per AP#18.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{command_palette, PaletteBody};

// ─── Stub Display-item fixture ──────────────────────────────────────────

#[derive(Clone)]
struct CmdStub {
    label: String,
}

impl std::fmt::Display for CmdStub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-CommandPalette; kind=mechanism-witness; mechanism=CommandPalette::accessibility() publish (outer Dialog role with is_modal=true when visible+opted-in; AxRole::SearchBox unavailable in v0.1 closed enum → Dialog used per spec §4 Pitfall #1)
#[test]
fn command_palette_outer_publishes_dialog_with_modal_state_when_visible_and_opted_in() {
    on_main(|| {
        let items: Signal<Vec<CmdStub>> = Signal::new(vec![CmdStub {
            label: "Save".into(),
        }]);
        let visible: Signal<bool> = Signal::new(true);
        let palette = command_palette(visible)
            .items(items)
            .accessibility_role(AxRole::Dialog)
            .accessibility_label("Command palette");
        let node = crate::common::published_root_node(|| palette)
            .expect("visible + opted-in CommandPalette → Some(node) per P4.23 contract");
        assert_eq!(
            node.role,
            AxRole::Dialog,
            "P3.7.30c-B — CommandPalette outer wrapper publishes Dialog \
             role (v0.1 Path A). Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(node.name.as_deref(), Some("Command palette"));
        assert!(
            node.state.is_modal,
            "P3.7.30c-B — CommandPalette is a modal overlay (escape / \
             outside-click dismiss); state.is_modal must be true per \
             P4.23 spec § #COMP-1."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-CommandPalette; kind=mechanism-witness; mechanism=PaletteBody::accessibility() publish (inner AxRole::ListBox descendant with query string carried as value when visible — composition leg per #COMP-1)
#[test]
fn command_palette_body_publishes_listbox_with_query_value_when_visible() {
    on_main(|| {
        let items: Signal<Vec<CmdStub>> = Signal::new(vec![CmdStub {
            label: "Save".into(),
        }]);
        let visible: Signal<bool> = Signal::new(true);
        let palette = command_palette(visible)
            .items(items)
            .accessibility_role(AxRole::Dialog)
            .accessibility_label("Command palette");
        // Drive a query write so the body's value carries the filter.
        palette.set_query_for_test("sav".into());
        let body_node = <PaletteBody<CmdStub> as Widget>::accessibility(palette.body())
            .expect("visible PaletteBody → Some(node) per #COMP-1 composition leg");
        assert_eq!(
            body_node.role,
            AxRole::ListBox,
            "P3.7.30c-B — PaletteBody publishes ListBox role per v0.1 \
             mapping (AxRole::SearchBox not in closed enum). Got role \
             = {role:?}.",
            role = body_node.role,
        );
        assert_eq!(
            body_node.value.as_deref(),
            Some("sav"),
            "P3.7.30c-B — PaletteBody must publish the live query \
             string as the ListBox value so AT clients announce the \
             in-flight filter. Got value = {value:?}.",
            value = body_node.value,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-CommandPalette; kind=mechanism-witness; mechanism=CommandPalette::accessibility() returns None when visibility=false (overlay AT-invisible when closed; mirrors phase4 publish test pattern)
#[test]
fn command_palette_outer_returns_none_when_not_visible() {
    on_main(|| {
        let items: Signal<Vec<CmdStub>> = Signal::new(Vec::new());
        let visible: Signal<bool> = Signal::new(false);
        let palette = command_palette(visible)
            .items(items)
            .accessibility_role(AxRole::Dialog)
            .accessibility_label("Command palette");
        assert!(
            crate::common::published_root_node(|| palette).is_none(),
            "P3.7.30c-B — Invisible CommandPalette must NOT publish an \
             AccessKit node (overlay AT-invisible when closed)."
        );
    });
}
