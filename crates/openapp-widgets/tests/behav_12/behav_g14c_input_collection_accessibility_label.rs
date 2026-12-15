//! **GAPS G14 follow-on (c) — `.accessibility_label` on the input/collection
//! widgets, completing the uniform surface.**
//!
//! G14/G14b put `.accessibility_label(impl Into<String>)` on the button-like +
//! single-value controls. This finishes the sweep across the text-input and
//! collection widgets so EVERY widget that publishes an accessible node exposes
//! the same one-arg name builder:
//!
//!   - **opt-in role+name** (shorthand publishes with the natural role — no role
//!     argument; a plain widget with no a11y builder still publishes nothing):
//!     `TextField` (→ `AxRole::TextField`), `RichTextField` (→ `TextField`),
//!     `Combobox` (→ `AxRole::ComboBox`).
//!   - **always-published, unnamed** (new field; override the `None` name):
//!     `Dropdown` (→ `AxRole::ComboBox`, `value` = selected label).
//!
//! For all four the typed text / selected option remains the node's `value`;
//! `.accessibility_label` sets the field/control NAME (the ARIA label). Observable
//! = the REAL `openapp_widget::AccessibilityNode` from `Widget::accessibility()`.
//!
//! Authored RED-first (`no method named accessibility_label`), greened by the
//! same change. AP#18 per widget: revert its `accessibility()` gate / name wire.
//! DO NOT delete or `#[ignore]`. Registry pointer: `docs/GAPS.md` §G14.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_signals::Signal;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{combobox, dropdown, rich_text_field, text_field, Combobox, Dropdown};

// ── opt-in text/combo: shorthand publishes with the natural role ──────────

#[test]
fn text_field_accessibility_label_publishes_named_node() {
    on_main(|| {
        let tf = text_field(EditHistory::new(openapp_text::GapBuffer::from("hi")))
            .accessibility_label("Email")
            .build();
        let node = crate::common::published_root_node(|| tf)
            .expect("a named TextField opts into publishing (default AxRole::TextField)");
        assert_eq!(node.name.as_deref(), Some("Email"));
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::TextField,
            "default role is TextField"
        );
        // the typed text stays the node VALUE (name is the field label).
        assert_eq!(node.value.as_deref(), Some("hi"), "value carries the text");
        // a11y-default-names Card B RE-DERIVATION: text inputs now PUBLISH
        // BY DEFAULT (web parity) — a plain field emits an UNNAMED
        // TextField node (a11y_audit flags the missing name; an explicit
        // label or a labelled_by edge names it — a placeholder is NOT a name,
        // it rides the AX Placeholder channel, a11y-airtight NS-tier).
        let plain = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();
        let plain_node = plain
            .accessibility()
            .expect("plain text field publishes by default (Card B flip)");
        assert_eq!(plain_node.role, openapp_a11y::AxRole::TextField);
        assert!(
            plain_node.name.is_none(),
            "no explicit label + no placeholder → unnamed (audit-flagged)"
        );
    });
}

#[test]
fn rich_text_field_accessibility_label_publishes_named_node() {
    on_main(|| {
        let rtf = rich_text_field(StyledString::with_text("body", RichStyle::default()))
            .accessibility_label("Notes")
            .build();
        let node = crate::common::published_root_node(|| rtf)
            .expect("a named RichTextField opts into publishing (default AxRole::TextField)");
        assert_eq!(node.name.as_deref(), Some("Notes"));
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::TextField,
            "default role is TextField"
        );
        // a11y-default-names Card B RE-DERIVATION: publishes by default,
        // unnamed until a label edge / explicit name (a placeholder is NOT a
        // name — it rides the AX Placeholder channel, a11y-airtight NS-tier).
        let plain = rich_text_field(StyledString::with_text("", RichStyle::default())).build();
        let plain_node = plain
            .accessibility()
            .expect("plain rich text field publishes by default (Card B flip)");
        assert_eq!(plain_node.role, openapp_a11y::AxRole::TextField);
        assert!(plain_node.name.is_none(), "unnamed until labeled");
    });
}

#[test]
fn combobox_accessibility_label_publishes_named_node() {
    on_main(|| {
        let cb: Combobox<i32> =
            combobox::<i32>(Signal::new(String::new())).accessibility_label("Country");
        let node = crate::common::published_root_node(|| cb)
            .expect("a named Combobox opts into publishing (default AxRole::ComboBox)");
        assert_eq!(node.name.as_deref(), Some("Country"));
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::ComboBox,
            "default role is ComboBox"
        );
        // Card F RE-DERIVATION: pickers publish BY DEFAULT (unnamed until a
        // label edge / explicit name — a placeholder is NOT a name, it rides
        // the AX Placeholder channel, a11y-airtight NS-tier).
        let plain: Combobox<i32> = combobox::<i32>(Signal::new(String::new()));
        let plain_node = <Combobox<i32> as Widget>::accessibility(&plain)
            .expect("plain combobox publishes by default (Card F flip)");
        assert_eq!(plain_node.role, openapp_a11y::AxRole::ComboBox);
        assert!(plain_node.name.is_none(), "unnamed until labeled");
    });
}

// ── always-published Dropdown: override the default `None` name ────────────

#[test]
fn dropdown_accessibility_label_names_the_control() {
    on_main(|| {
        let dd: Dropdown<i32> = dropdown(Signal::new(0)).accessibility_label("Font size");
        let node = crate::common::published_root_node(|| dd)
            .expect("Dropdown always publishes an AxRole::ComboBox node");
        assert_eq!(node.name.as_deref(), Some("Font size"));
        assert_eq!(node.role, openapp_a11y::AxRole::ComboBox, "role unchanged");
        // no override → still unnamed (announces via value), unchanged from pre-G14.
        let plain: Dropdown<i32> = dropdown(Signal::new(0));
        let pnode = <Dropdown<i32> as Widget>::accessibility(&plain).expect("node");
        assert_eq!(pnode.name, None, "None name fallback preserved");
    });
}
