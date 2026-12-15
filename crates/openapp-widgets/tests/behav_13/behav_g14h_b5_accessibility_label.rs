//! **GAPS G14h (batch b5) — `.accessibility_label` across the display &
//! misc-control family.**
//!
//! Extends the uniform `.accessibility_label(impl Into<String>)` name-override
//! surface (landed for the button / control / input families in G14b–G14g) to
//! the display + miscellaneous widgets so a caller can always re-name any
//! AccessKit-publishing widget for a screen reader, and the builder is
//! CONSISTENT across the catalog:
//!
//!   - **opt-in, name-only shorthand** (`.accessibility_label` publishes a
//!     named node with the widget's natural role — no role argument; a plain
//!     widget with no a11y builder still publishes NO node):
//!       * `Badge`  → [`AxRole::Generic`]   (decorative annotation)
//!       * `Avatar` → [`AxRole::Image`]     (name fallback = the rendered name;
//!         live-VO follow-up — an avatar IS imagery, announces "…, image")
//!       * `ImageWidget`  → [`AxRole::Image`]     (informative image — the alt-texted
//!         imagery role; live-VO follow-up, was `Generic`)
//!       * `Text`   → [`AxRole::Paragraph`] (name fallback = the text content;
//!         NOTE: as of the GAPS G14 name-from-content flip, non-empty `Text`
//!         also publishes WITHOUT any builder — only empty text stays `None`)
//!   - **always-published, unnamed-by-default** (new `accessibility_name`
//!     field + builder; the override wins, else the prior `None` name — these
//!     announce via the node `value`):
//!       * `LcdDisplay`  → [`AxRole::Paragraph`]
//!       * `ProgressBar` → [`AxRole::ProgressIndicator`]  (both branches)
//!       * `Dial`        → [`AxRole::Slider`]
//!       * `RangeSlider` → [`AxRole::Slider`]
//!
//! Band-aid-immune observable = the REAL `openapp_widget::AccessibilityNode`
//! returned by `Widget::accessibility()` (the method the framework's step-10
//! `publish_ax` invokes), NOT a proxy/trace/grep. Each test asserts the
//! override sets `name`, the role is UNCHANGED, and (where applicable) the
//! widget's prior content-name / `None` fallback still holds with no override.
//!
//! Authored RED-first (the builders are absent → the file fails to COMPILE with
//! `no method named accessibility_label` on each type). Greened by the b5
//! wiring in the same change; lands GREEN-by-execution. AP#18 per widget:
//! revert its name resolution back to the hard-wired `None` / content →
//! the override `assert_eq!` fires RED.
//!
//! DO NOT delete or `#[ignore]`. Registry pointer: `docs/GAPS.md` §G14.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_widgets::Accessible as _;
use std::sync::Arc;

use common::on_main;
use openapp_a11y::AxRole;
use openapp_paint::ImageSource;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::{
    avatar, lcd_display, range_slider, text, Avatar, Badge, Dial, ImageWidget, LcdDisplay,
    ProgressBar, RangeSlider, Text,
};

// ── opt-in shorthand: `.accessibility_label` publishes with the natural role ──

#[test]
fn badge_accessibility_label_publishes_named_generic_node() {
    on_main(|| {
        // Named → opts into publishing with the natural decorative role.
        let b: Badge = Badge::label("NEW").accessibility_label("New items");
        let node = crate::common::published_root_node(|| b)
            .expect("a named Badge opts into publishing (default AxRole::Generic)");
        assert_eq!(node.name.as_deref(), Some("New items"));
        assert_eq!(node.role, AxRole::Generic, "default role is Generic");
        // G14j name-from-content: a plain label badge names itself.
        let plain: Badge = Badge::label("NEW");
        let pnode = <Badge as Widget>::accessibility(&plain)
            .expect("a plain label Badge default-publishes (name-from-content)");
        assert_eq!(pnode.name.as_deref(), Some("NEW"));
        assert_eq!(pnode.role, AxRole::Generic, "default role is Generic");
        // truly-empty contracts: a dot badge (nothing to say) and an
        // empty-label badge → None.
        let dot: Badge = Badge::dot();
        assert!(
            <Badge as Widget>::accessibility(&dot).is_none(),
            "plain dot badge (no content) → None"
        );
        let empty: Badge = Badge::label("");
        assert!(
            <Badge as Widget>::accessibility(&empty).is_none(),
            "empty-label badge (no content) → None"
        );
    });
}

#[test]
fn avatar_accessibility_label_overrides_name_fallback() {
    on_main(|| {
        let a: Avatar = avatar("Alice Cooper").accessibility_label("Alice's avatar");
        let node = crate::common::published_root_node(|| a)
            .expect("a named Avatar opts into publishing (default AxRole::Image)");
        assert_eq!(node.name.as_deref(), Some("Alice's avatar"));
        assert_eq!(node.role, AxRole::Image, "default role is Image");
        // no override, but opted in via `.accessibility_role(role)` → the
        // rendered name drives the AT label (prior content-name fallback).
        let fallback: Avatar = avatar("Alice Cooper").accessibility_role(AxRole::Generic);
        let fnode = crate::common::published_root_node(|| fallback).expect("opted-in → Some");
        assert_eq!(
            fnode.name.as_deref(),
            Some("Alice Cooper"),
            "name-from-content fallback preserved"
        );
        // G14j name-from-content: a plain named avatar names itself.
        let plain: Avatar = avatar("Alice Cooper");
        let pnode = <Avatar as Widget>::accessibility(&plain)
            .expect("a plain named Avatar default-publishes (name-from-content)");
        assert_eq!(pnode.name.as_deref(), Some("Alice Cooper"));
        assert_eq!(pnode.role, AxRole::Image, "default role is Image");
        // truly-empty contract: empty name + no builder → None.
        let empty: Avatar = avatar("");
        assert!(
            <Avatar as Widget>::accessibility(&empty).is_none(),
            "empty-name plain avatar (nothing to name) → None"
        );
    });
}

#[test]
fn image_accessibility_label_publishes_named_informative_node() {
    on_main(|| {
        // A trivial non-empty byte source — ImageWidget doesn't decode at build time.
        let src = ImageSource::Bytes(Arc::from(b"PNG_PLACEHOLDER".to_vec().into_boxed_slice()));
        let img: ImageWidget = ImageWidget::new(src).accessibility_label("Profile photo");
        let node = crate::common::published_root_node(|| img)
            .expect("a named ImageWidget opts into publishing (default AxRole::Image)");
        assert_eq!(node.name.as_deref(), Some("Profile photo"));
        assert_eq!(
            node.role,
            AxRole::Image,
            "informative-image default role is ImageWidget (alt-texted imagery)"
        );
        assert!(node.value.is_none(), "an image carries no node value");
        // opt-in contract preserved: no a11y builder → None (no path leak).
        let plain_src =
            ImageSource::Bytes(Arc::from(b"PNG_PLACEHOLDER".to_vec().into_boxed_slice()));
        let plain: ImageWidget = ImageWidget::new(plain_src);
        assert!(
            <ImageWidget as Widget>::accessibility(&plain).is_none(),
            "plain image stays opt-out (publishes no node)"
        );
    });
}

#[test]
fn text_accessibility_label_overrides_content_name() {
    on_main(|| {
        let t: Text = text("Hello, world!").accessibility_label("Greeting");
        let node = crate::common::published_root_node(|| t)
            .expect("a named Text opts into publishing (default AxRole::Paragraph)");
        assert_eq!(node.name.as_deref(), Some("Greeting"));
        assert_eq!(node.role, AxRole::Paragraph, "default role is Paragraph");
        assert_eq!(
            node.value.as_deref(),
            Some("Hello, world!"),
            "the content stays the node value"
        );
        // no override, opted in via `.accessibility_role(role)` → name from
        // content (ARIA name-from-content fallback).
        let fallback: Text = text("Hello, world!").accessibility_role(AxRole::Paragraph);
        let fnode = crate::common::published_root_node(|| fallback).expect("opted-in → Some");
        assert_eq!(
            fnode.name.as_deref(),
            Some("Hello, world!"),
            "name-from-content fallback preserved"
        );
        // GAPS G14 name-from-content flip: plain NON-EMPTY text now names +
        // publishes itself from its content (see behav_g14_text_name_from_content);
        // only truly-empty text with no builder stays None.
        let plain: Text = text("Hello, world!");
        let pnode = <Text as Widget>::accessibility(&plain)
            .expect("plain non-empty text names itself from content");
        assert_eq!(pnode.name.as_deref(), Some("Hello, world!"));
        assert_eq!(pnode.role, AxRole::Paragraph);
        let empty: Text = text("");
        assert!(
            <Text as Widget>::accessibility(&empty).is_none(),
            "empty text with no builder has nothing to name → None"
        );
    });
}

// ── always-published, unnamed by default: override wins, else prior `None` ──

#[test]
fn lcd_display_accessibility_label_names_the_readout() {
    on_main(|| {
        let l: LcdDisplay = lcd_display("42").accessibility_label("Temperature");
        let node = crate::common::published_root_node(|| l).expect("LcdDisplay publishes a node");
        assert_eq!(node.name.as_deref(), Some("Temperature"));
        assert_eq!(node.role, AxRole::Paragraph, "role unchanged");
        assert_eq!(
            node.value.as_deref(),
            Some("42"),
            "the readout stays the node value"
        );
        // no override → still unnamed (announces via value), unchanged.
        let plain: LcdDisplay = lcd_display("42");
        let pnode = <LcdDisplay as Widget>::accessibility(&plain).expect("node");
        assert_eq!(pnode.name, None, "unnamed `None` fallback preserved");
        assert_eq!(pnode.role, AxRole::Paragraph, "role unchanged");
    });
}

#[test]
fn progress_bar_accessibility_label_names_both_branches() {
    on_main(|| {
        // Determinate branch carries the override name (numeric readout stays).
        let p: ProgressBar = ProgressBar::new(Signal::new(0.42)).accessibility_label("Upload");
        let node = crate::common::published_root_node(|| p).expect("ProgressBar publishes a node");
        assert_eq!(node.name.as_deref(), Some("Upload"));
        assert_eq!(node.role, AxRole::ProgressIndicator, "role unchanged");
        // Indeterminate branch carries the override name too (value == "busy").
        let busy: ProgressBar =
            ProgressBar::new(Signal::new(openapp_widgets::Progress::Indeterminate))
                .accessibility_label("Sync");
        let bnode = crate::common::published_root_node(|| busy).expect("node");
        assert_eq!(bnode.name.as_deref(), Some("Sync"));
        assert_eq!(
            bnode.value.as_deref(),
            Some("busy"),
            "busy readout preserved"
        );
        // no override → still unnamed, unchanged.
        let plain: ProgressBar = ProgressBar::new(Signal::new(0.42));
        let pnode = <ProgressBar as Widget>::accessibility(&plain).expect("node");
        assert_eq!(pnode.name, None, "unnamed `None` fallback preserved");
        assert_eq!(pnode.role, AxRole::ProgressIndicator, "role unchanged");
    });
}

#[test]
fn dial_accessibility_label_names_a_valueless_control() {
    on_main(|| {
        let d: Dial = Dial::new(Signal::new(0.5)).accessibility_label("Volume");
        let node = crate::common::published_root_node(|| d).expect("Dial publishes a node");
        assert_eq!(node.name.as_deref(), Some("Volume"));
        assert_eq!(node.role, AxRole::Slider, "role unchanged");
        // no override → still unnamed (announces via value/numeric), unchanged.
        let plain: Dial = Dial::new(Signal::new(0.5));
        let pnode = <Dial as Widget>::accessibility(&plain).expect("node");
        assert_eq!(pnode.name, None, "unnamed `None` fallback preserved");
        assert_eq!(pnode.role, AxRole::Slider, "role unchanged");
    });
}

#[test]
fn range_slider_accessibility_label_names_the_range() {
    on_main(|| {
        let r: RangeSlider =
            range_slider(Signal::new((0.2, 0.8))).accessibility_label("Price range");
        let node = crate::common::published_root_node(|| r).expect("RangeSlider publishes a node");
        assert_eq!(node.name.as_deref(), Some("Price range"));
        assert_eq!(node.role, AxRole::Slider, "role unchanged");
        // no override → still unnamed (announces via value/numeric), unchanged.
        let plain: RangeSlider = range_slider(Signal::new((0.2, 0.8)));
        let pnode = <RangeSlider as Widget>::accessibility(&plain).expect("node");
        assert_eq!(pnode.name, None, "unnamed `None` fallback preserved");
        assert_eq!(pnode.role, AxRole::Slider, "role unchanged");
    });
}
