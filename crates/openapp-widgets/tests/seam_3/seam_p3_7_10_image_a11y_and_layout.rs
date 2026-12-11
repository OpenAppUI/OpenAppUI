//! Image accessibility and layout contracts. Native metadata determines a
//! flexible box; a tight parent allocation still wins. Reactive-source and
//! engine aspect coverage live in conf_3/behav_w311_image_*.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_geo::{BoxConstraints, Size};
use openapp_paint::ImageSource;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::ImageWidget;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// A real 48x24 encoded bitmap: intrinsic geometry cannot be pinned by junk.
fn dummy_image_source() -> ImageSource {
    ImageSource::Bytes(
        openapp_paint::test_support::fixtures::sample_png_bytes(48, 24, [30, 150, 220, 255]).into(),
    )
}

// ─── T12: A11y opt-in ─────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Image::accessibility() returns AccessibilityNode { role, name, value: None, state: default } when accessibility(role, name) builder was called — per crates/openapp-widgets/src/image.rs Widget::accessibility impl
#[test]
fn image_publishes_accesskit_node_when_opted_in_with_alt_text() {
    crate::common::on_main(|| {
        let img = ImageWidget::new(dummy_image_source())
            .accessibility_role(AxRole::Generic)
            .accessibility_label("Profile photo of Alice");
        let node = crate::common::published_root_node(|| img).expect("opted-in → Some(node)");
        assert_eq!(node.role, AxRole::Generic);
        assert_eq!(
            node.name.as_deref(),
            Some("Profile photo of Alice"),
            "P3.7.10 — Image accessibility name (alt-text equivalent) must \
             propagate to the AccessibilityNode. Got {:?}.",
            node.name,
        );
        assert!(
            node.value.is_none(),
            "P3.7.10 — Image AccessibilityNode.value must be None (no \
             semantic value for an image; alt-text goes in `name`). Got \
             {:?}.",
            node.value,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Image::accessibility(AxRole::Decorative, None) emits a Decorative-role node that AccessKit clients ignore — the ARIA `role="presentation"` equivalent
#[test]
fn image_decorative_role_emits_decorative_accesskit_node() {
    crate::common::on_main(|| {
        let img = ImageWidget::new(dummy_image_source()).accessibility_role(AxRole::Decorative);
        let node = crate::common::published_root_node(|| img).expect("opted-in → Some(node)");
        assert_eq!(
            node.role,
            AxRole::Decorative,
            "P3.7.10 — accessibility(AxRole::Decorative, ...) must emit a \
             Decorative-role node. AccessKit clients ignore Decorative \
             nodes (mapped to accesskit::Role::Unknown per \
             crates/openapp-a11y/src/lib.rs:177).",
        );
        assert!(node.name.is_none());
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Image::accessibility() returns None when accessibility builder NOT called (opt-in negative pin)
#[test]
fn image_publishes_no_accesskit_node_when_not_opted_in() {
    let img = ImageWidget::new(dummy_image_source());
    let node = <ImageWidget as Widget>::accessibility(&img);
    assert!(
        node.is_none(),
        "P3.7.10 — default Image (no .accessibility() call) must skip \
         AT publishing. The framework does NOT auto-derive a name from \
         the ImageSource path (that would leak filesystem paths to AT \
         clients). Got Some({:?}).",
        node,
    );
}

// ─── T13: Layout contract pin ─────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D2×L3; kind=mechanism-witness; mechanism=native geometry constrained by parent allocation
#[test]
fn image_layout_respects_native_size_and_tight_parent_constraints() {
    on_main(|| {
        let img = || ImageWidget::new(dummy_image_source());
        let allocation = Size {
            width: 320.0,
            height: 240.0,
        };
        let flexible = BoxConstraints {
            min: Size::default(),
            max: allocation,
        };
        assert_eq!(
            openapp_widgets_testkit::Solve::new(flexible).size(img),
            Size {
                width: 48.0,
                height: 24.0
            },
            "a flexible allocation uses native dimensions before paint"
        );
        let tight = BoxConstraints {
            min: allocation,
            max: allocation,
        };
        assert_eq!(
            openapp_widgets_testkit::Solve::new(tight).size(img),
            allocation,
            "an explicit parent allocation wins on both outer axes"
        );
    });
}
