//! **GAPS G14 follow-on — `.accessibility_label` swept across the control family.**
//!
//! G14 added `ToggleButton::accessibility_label` (its own witness
//! `behav_g14_toggle_button_accessibility_label.rs`). This file extends the same
//! icon-only-nameable surface to the rest of the single-value control family so
//! the AT-name override is CONSISTENT across widgets a caller might build
//! icon-only or need to re-name for a screen reader:
//!
//!   - **always-published, label-derived name** (new field + builder, override
//!     wins over the existing label/None fallback): `Checkbox`, `Switch`,
//!     `MenuButton`, `Slider`, `RadioGroup`.
//!   - **opt-in button-like** (`.accessibility_label` = the shorthand that
//!     publishes a named node with the natural `AxRole::Button`, no role
//!     argument needed): `Button`, `Chip`. Their `.accessibility(role, name)`
//!     stays for the rare non-default role.
//!
//! Band-aid-immune observable = the REAL `openapp_widget::AccessibilityNode`
//! returned by `Widget::accessibility()` (the method the framework's step-10
//! `publish_ax` invokes), NOT a proxy/trace/grep.
//!
//! Authored RED-first (the builders are absent → the file fails to COMPILE with
//! `no method named accessibility_label` on each type). Greened by the G14b
//! wiring in the same change; lands GREEN-by-execution. AP#18 per widget: revert
//! its name resolution back to the hard-wired label/None → the override
//! `assert_eq!` fires RED.
//!
//! DO NOT delete or `#[ignore]`. Registry pointer: `docs/GAPS.md` §G14.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_platform_services::MenuDef;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{
    button, checkbox, chip, menu_button, switch, Button, Checkbox, Chip, MenuButton, RadioGroup,
    Slider, Switch,
};

// ── always-published controls: override wins over the label fallback ──────

#[test]
fn checkbox_accessibility_label_overrides_label() {
    on_main(|| {
        // icon-only / empty-label shape → named via the override.
        let cb: Checkbox = checkbox("", Signal::new(false)).accessibility_label("I agree");
        let node = crate::common::published_root_node(|| cb).expect("Checkbox publishes a node");
        assert_eq!(node.name.as_deref(), Some("I agree"));
        assert_eq!(node.role, openapp_a11y::AxRole::Checkbox, "role unchanged");
        // additive: no override still names from the label.
        let plain: Checkbox = checkbox("Terms", Signal::new(false));
        let pnode = <Checkbox as Widget>::accessibility(&plain).expect("node");
        assert_eq!(
            pnode.name.as_deref(),
            Some("Terms"),
            "label fallback preserved"
        );
    });
}

#[test]
fn switch_accessibility_label_overrides_label() {
    on_main(|| {
        // Switch with no label announces `None` today; the override names it.
        let sw: Switch = switch(Signal::new(false)).accessibility_label("Wi-Fi");
        let node = crate::common::published_root_node(|| sw).expect("Switch publishes a node");
        assert_eq!(node.name.as_deref(), Some("Wi-Fi"));
        assert_eq!(node.role, openapp_a11y::AxRole::Switch, "role unchanged");
        // no-override, no-label → still `None` (empty-aware fallback preserved).
        let bare: Switch = switch(Signal::new(false));
        let bnode = <Switch as Widget>::accessibility(&bare).expect("node");
        assert_eq!(bnode.name, None, "empty-label None fallback preserved");
        // no-override, with-label → still names from the label.
        let labelled: Switch = switch(Signal::new(false)).label("Sync");
        let lnode = <Switch as Widget>::accessibility(&labelled).expect("node");
        assert_eq!(
            lnode.name.as_deref(),
            Some("Sync"),
            "label fallback preserved"
        );
    });
}

#[test]
fn menu_button_accessibility_label_overrides_label() {
    on_main(|| {
        let mb: MenuButton = menu_button(MenuDef::new("File", vec![])).accessibility_label("Menu");
        let node = crate::common::published_root_node(|| mb).expect("MenuButton publishes a node");
        assert_eq!(node.name.as_deref(), Some("Menu"));
        // no override → the MenuDef label.
        let plain: MenuButton = menu_button(MenuDef::new("File", vec![]));
        let pnode = <MenuButton as Widget>::accessibility(&plain).expect("node");
        assert_eq!(
            pnode.name.as_deref(),
            Some("File"),
            "label fallback preserved"
        );
    });
}

#[test]
fn slider_accessibility_label_names_a_valueless_control() {
    on_main(|| {
        // Slider names `None` today (it announces via value); the override lets
        // a caller name e.g. a "Volume" slider.
        let s: Slider = Slider::new(Signal::new(0.5)).accessibility_label("Volume");
        let node = crate::common::published_root_node(|| s).expect("Slider publishes a node");
        assert_eq!(node.name.as_deref(), Some("Volume"));
        assert_eq!(node.role, openapp_a11y::AxRole::Slider, "role unchanged");
        // no override → still `None` (unchanged from pre-G14b).
        let plain: Slider = Slider::new(Signal::new(0.5));
        let pnode = <Slider as Widget>::accessibility(&plain).expect("node");
        assert_eq!(pnode.name, None, "None fallback preserved");
    });
}

#[test]
fn radio_group_accessibility_label_names_the_group() {
    on_main(|| {
        let rg: RadioGroup<i32> = RadioGroup::new(Signal::new(0))
            .option(0, "Left")
            .option(1, "Right")
            .accessibility_label("Alignment");
        let node = crate::common::published_root_node(|| rg).expect("RadioGroup publishes a node");
        assert_eq!(node.name.as_deref(), Some("Alignment"));
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::RadioGroup,
            "a11y-airtight — the container is a structural RadioGroup, not a RadioButton"
        );
        // no override → structural container is UNNAMED (a11y-airtight NS-tier:
        // no selected-child label echo). The per-option item nodes carry the
        // labels + selection.
        let plain: RadioGroup<i32> = RadioGroup::new(Signal::new(0))
            .option(0, "Left")
            .option(1, "Right");
        let pnode = <RadioGroup<i32> as Widget>::accessibility(&plain).expect("node");
        assert_eq!(
            pnode.name, None,
            "a11y-airtight — an unlabeled RadioGroup container is unnamed \
             (no selected-child label echo)"
        );
    });
}

// ── opt-in button-like: `.accessibility_label` publishes with default role ──

#[test]
fn button_accessibility_label_publishes_named_node() {
    on_main(|| {
        // The flagship icon-only case: `button("").icon(save).accessibility_label("Save")`.
        let b: Button = button("").accessibility_label("Save");
        let node = crate::common::published_root_node(|| b)
            .expect("a named Button opts into publishing (default AxRole::Button)");
        assert_eq!(node.name.as_deref(), Some("Save"));
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::Button,
            "default role is Button"
        );
        // Name-from-content (GAPS G14i): a plain labeled button now names + publishes
        // itself from its visible label (like `<button>Save</button>`), no a11y call.
        let plain: Button = button("Plain");
        let pnode = <Button as Widget>::accessibility(&plain)
            .expect("a labeled button names itself from its content");
        assert_eq!(pnode.name.as_deref(), Some("Plain"));
    });
}

#[test]
fn chip_accessibility_label_publishes_named_node() {
    on_main(|| {
        // w3-19: the default role follows operability. A removable chip is a
        // Tab stop and a Button…
        let c: Chip = chip("Rust")
            .removable(true)
            .accessibility_label("Remove Rust tag");
        let node = crate::common::published_root_node(|| c)
            .expect("a named Chip opts into publishing (a removable chip is a Button)");
        assert_eq!(node.name.as_deref(), Some("Remove Rust tag"));
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::Button,
            "an operable chip's default role is Button"
        );
        // …an inert tag is static content: a named Generic, like Badge.
        let inert: Chip = chip("Rust").accessibility_label("Rust");
        let inode =
            crate::common::published_root_node(|| inert).expect("a named inert chip publishes");
        assert_eq!(
            inode.role,
            openapp_a11y::AxRole::Generic,
            "an inert chip (no click, not removable) is no Button"
        );
        // Name-from-content (GAPS G14i): a plain labeled chip now names + publishes
        // itself from its visible label, no a11y call.
        let plain: Chip = chip("Rust");
        let pnode = <Chip as Widget>::accessibility(&plain)
            .expect("a labeled chip names itself from its content");
        assert_eq!(pnode.name.as_deref(), Some("Rust"));
    });
}
