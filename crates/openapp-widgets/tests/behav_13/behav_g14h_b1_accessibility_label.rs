//! **GAPS G14h batch b1 — `.accessibility_label` across the inputs & pickers.**
//!
//! G14/G14b/G14c put `.accessibility_label(impl Into<String>)` on the button-
//! like, single-value, and text/collection controls. This batch finishes the
//! surface across the VALUE/TEXT input + picker family so every widget that
//! publishes a `Widget::accessibility()` node exposes the same one-arg name
//! builder. The typed/selected value stays the node's `value`;
//! `.accessibility_label` sets the field/control NAME (the ARIA label):
//!
//!   - **opt-in role+name** (shorthand publishes with the natural role; a plain
//!     widget with NO a11y builder still publishes nothing):
//!     `NumberField` (→ `AxRole::SpinButton`), `TextArea` (→ `MultilineTextField`),
//!     `RichTextArea` (→ `MultilineTextField`), `TimePicker` (→ `SpinButton`, w3-19).
//!   - **always-published, unnamed** (override the default `None` name; role +
//!     value carry unchanged): `DatePicker` (→ `ComboBox`),
//!     `DateTimePicker` (→ `Generic`), `FontPicker` (→ `ComboBox`, delegated
//!     from the inner combobox), `ColorPicker`/`ColorWell` (→ `ColorWell`).
//!
//! Observable = the REAL `openapp_widget::AccessibilityNode` from
//! `Widget::accessibility(&w)` inside `common::on_main`. Authored RED-first
//! (`no method named accessibility_label`), greened by the same change. AP#18
//! per widget: revert its `accessibility()` gate / name wire. DO NOT delete or
//! `#[ignore]`. Registry pointer: `docs/GAPS.md` §G14.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_a11y::AxRole;
use openapp_paint::Color;
use openapp_signals::Signal;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{
    color_picker, color_well, date_picker, date_time_picker, font_picker, number_field,
    rich_text_area, text_area, time_picker, CalendarDate, DateTime, Time,
};

// ── opt-in inputs: the shorthand publishes with the widget's natural role ──

#[test]
fn number_field_accessibility_label_publishes_named_spinbutton() {
    on_main(|| {
        let nf = number_field(Signal::new(Some(0_i32))).accessibility_label("Quantity");
        let node = crate::common::published_root_node(|| nf)
            .expect("a named NumberField opts into publishing (default AxRole::SpinButton)");
        assert_eq!(node.name.as_deref(), Some("Quantity"));
        assert_eq!(
            node.role,
            AxRole::SpinButton,
            "default role is the HIG-canonical SpinButton"
        );
        // the numeric readout stays the node VALUE (name is the field label).
        assert!(
            node.value.is_some(),
            "the formatted numeric value carries as the node value"
        );
        // Card B RE-DERIVATION: numeric inputs publish BY DEFAULT (unnamed).
        let plain = number_field(Signal::new(Some(0_i32)));
        let plain_node = Widget::accessibility(&plain)
            .expect("plain NumberField publishes by default (Card B flip)");
        assert!(plain_node.name.is_none(), "unnamed until labeled");
    });
}

#[test]
fn text_area_accessibility_label_publishes_named_node() {
    on_main(|| {
        let ta = text_area(EditHistory::new(openapp_text::GapBuffer::from("body")))
            .accessibility_label("Description")
            .build();
        let node = crate::common::published_root_node(|| ta)
            .expect("a named TextArea opts into publishing (default AxRole::MultilineTextField)");
        assert_eq!(node.name.as_deref(), Some("Description"));
        assert_eq!(
            node.role,
            AxRole::MultilineTextField,
            "default role is MultilineTextField"
        );
        assert_eq!(
            node.value.as_deref(),
            Some("body"),
            "the typed text stays the node value"
        );
        // Card B RE-DERIVATION: text inputs publish BY DEFAULT (unnamed).
        let plain = text_area(EditHistory::new(openapp_text::GapBuffer::new())).build();
        let plain_node = Widget::accessibility(&plain)
            .expect("plain TextArea publishes by default (Card B flip)");
        assert!(plain_node.name.is_none(), "unnamed until labeled");
    });
}

#[test]
fn rich_text_area_accessibility_label_publishes_named_node() {
    on_main(|| {
        let rta = rich_text_area(StyledString::with_text("body", RichStyle::default()))
            .accessibility_label("Notes")
            .build();
        let node = crate::common::published_root_node(|| rta).expect(
            "a named RichTextArea opts into publishing (default AxRole::MultilineTextField)",
        );
        assert_eq!(node.name.as_deref(), Some("Notes"));
        assert_eq!(
            node.role,
            AxRole::MultilineTextField,
            "default role is MultilineTextField"
        );
        // Card B RE-DERIVATION: text inputs publish BY DEFAULT (unnamed).
        let plain = rich_text_area(StyledString::with_text("", RichStyle::default())).build();
        let plain_node = Widget::accessibility(&plain)
            .expect("plain RichTextArea publishes by default (Card B flip)");
        assert!(plain_node.name.is_none(), "unnamed until labeled");
    });
}

#[test]
fn time_picker_accessibility_label_publishes_named_group() {
    on_main(|| {
        let tp =
            time_picker(Signal::new(Time::from_hms(9, 30, 0))).accessibility_label("Start time");
        let node = crate::common::published_root_node(|| tp)
            .expect("a named TimePicker publishes (default AxRole::SpinButton)");
        assert_eq!(node.name.as_deref(), Some("Start time"));
        assert_eq!(
            node.role,
            AxRole::SpinButton,
            "default role is the focusable SpinButton (w3-19: a Tab stop publishes a focusable role)"
        );
        // the formatted time stays the node VALUE + the SpinButton numeric carry
        // survives (state.numeric is populated).
        assert_eq!(
            node.value.as_deref(),
            // As the default locale (en-US) writes it.
            Some("9:30\u{202F}AM"),
            "value carries the time"
        );
        assert!(
            node.state.numeric.is_some(),
            "the hour SpinButton numeric range still rides the node state"
        );
        // Card F RE-DERIVATION: pickers publish BY DEFAULT (unnamed).
        let plain = time_picker(Signal::new(Time::from_hms(0, 0, 0)));
        let plain_node = Widget::accessibility(&plain)
            .expect("plain TimePicker publishes by default (Card F flip)");
        assert!(plain_node.name.is_none(), "unnamed until labeled");
    });
}

// ── always-published pickers: override the default `None` name ─────────────

#[test]
fn date_picker_accessibility_label_names_the_control() {
    on_main(|| {
        let dp = date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 4, 1))))
            .accessibility_label("Due date");
        let node = crate::common::published_root_node(|| dp)
            .expect("DatePicker always publishes an AxRole::ComboBox node");
        assert_eq!(node.name.as_deref(), Some("Due date"));
        assert_eq!(node.role, AxRole::ComboBox, "role unchanged");
        assert!(
            node.value.is_some(),
            "the trigger label stays the node value"
        );
        // no override → still unnamed (announces via value), unchanged from pre-G14h.
        let plain = date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 4, 1))));
        let pnode = Widget::accessibility(&plain).expect("node");
        assert_eq!(pnode.name, None, "None name fallback preserved");
        assert_eq!(
            pnode.role,
            AxRole::ComboBox,
            "role unchanged without a name"
        );
    });
}

#[test]
fn datetime_picker_accessibility_label_names_the_group() {
    // w5-160 — a widget whose subject is its DECLARED name is read from the
    // published tree (mounted); a widget read directly is constructed in
    // its own `detached_build` (phase7.3 06c §3).
    on_main(|| {
        let node = crate::common::published_root_node(|| {
            date_time_picker(Signal::new(DateTime::new(
                CalendarDate::from_ymd(2026, 4, 1),
                Time::from_hms(9, 30, 0),
            )))
            .accessibility_label("Event starts")
        })
        .expect("DateTimePicker always publishes an AxRole::Generic group node");
        assert_eq!(node.name.as_deref(), Some("Event starts"));
        assert_eq!(node.role, AxRole::Generic, "role unchanged");
        // no override → still unnamed, unchanged from pre-G14h.
        let plain = openapp_widget::build_arena::detached_build(|| {
            date_time_picker(Signal::new(DateTime::new(
                CalendarDate::from_ymd(2026, 4, 1),
                Time::from_hms(0, 0, 0),
            )))
        });
        let pnode = Widget::accessibility(&plain).expect("node");
        assert_eq!(pnode.name, None, "None name fallback preserved");
        assert_eq!(pnode.role, AxRole::Generic, "role unchanged without a name");
    });
}

#[test]
fn font_picker_accessibility_label_names_the_combobox() {
    on_main(|| {
        // The picker's node IS its Combobox's: mounted, the wrapper publishes
        // nothing and the Combobox carries the picker's declared name (w5-160).
        let node = crate::common::published_tree(|| {
            font_picker(Signal::new(String::new())).accessibility_label("Font family")
        })
        .into_iter()
        .find(|node| node.role == AxRole::ComboBox)
        .expect("FontPicker republishes the inner combobox's AxRole::ComboBox node");
        assert_eq!(node.name.as_deref(), Some("Font family"));
        assert_eq!(
            node.role,
            AxRole::ComboBox,
            "role unchanged (a font picker IS a combobox)"
        );
        // no override → delegated node stays unnamed, unchanged from pre-G14h.
        let plain = font_picker(Signal::new(String::new()));
        let pnode = Widget::accessibility(&plain).expect("node");
        assert_eq!(
            pnode.name, None,
            "None name fallback preserved (inner combobox unnamed)"
        );
        assert_eq!(
            pnode.role,
            AxRole::ComboBox,
            "role unchanged without a name"
        );
    });
}

#[test]
fn color_picker_accessibility_label_names_the_well() {
    on_main(|| {
        let cp = color_picker(Signal::new(Color::rgb(0x20, 0x80, 0xC0)))
            .accessibility_label("Fill color");
        let node = crate::common::published_root_node(|| cp)
            .expect("ColorPicker always publishes an AxRole::ColorWell node");
        assert_eq!(node.name.as_deref(), Some("Fill color"));
        assert_eq!(node.role, AxRole::ColorWell, "role unchanged");
        assert!(
            node.value.is_some(),
            "the live hex string stays the node value"
        );
        // no override → still unnamed, unchanged from pre-G14h.
        let plain = color_picker(Signal::new(Color::rgb(0x20, 0x80, 0xC0)));
        let pnode = Widget::accessibility(&plain).expect("node");
        assert_eq!(pnode.name, None, "None name fallback preserved");
        assert_eq!(
            pnode.role,
            AxRole::ColorWell,
            "role unchanged without a name"
        );
    });
}

#[test]
fn color_well_accessibility_label_names_the_well() {
    on_main(|| {
        let well = color_well(Signal::new(Some(Color::rgb(0x20, 0x80, 0xC0))))
            .accessibility_label("Stroke color");
        let node = crate::common::published_root_node(|| well)
            .expect("ColorWell always publishes an AxRole::ColorWell node");
        assert_eq!(node.name.as_deref(), Some("Stroke color"));
        assert_eq!(node.role, AxRole::ColorWell, "role unchanged");
        // the self-managed panel `expanded` state still rides the node.
        assert_eq!(
            node.state.expanded,
            Some(false),
            "the closed-panel expanded state carries unchanged"
        );
        // no override → still unnamed, unchanged from pre-G14h.
        let plain = color_well(Signal::new(Some(Color::rgb(0x20, 0x80, 0xC0))));
        let pnode = Widget::accessibility(&plain).expect("node");
        assert_eq!(pnode.name, None, "None name fallback preserved");
        assert_eq!(
            pnode.role,
            AxRole::ColorWell,
            "role unchanged without a name"
        );
    });
}
