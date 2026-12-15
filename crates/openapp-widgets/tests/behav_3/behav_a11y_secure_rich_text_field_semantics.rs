//! **RichTextField × A11y (a11y-airtight) — single-run text semantics + the
//! SECURE (`password`) contract.**
//!
//! The `RichTextField` sibling of `behav_a11y_secure_text_field_semantics`.
//! Pins the non-secure single run and the two secure guarantees (masked-value
//! grapheme parity with no byte-length leak; no text runs / no content anywhere
//! in the published tree).
//!
//! DO NOT `#[ignore]`, delete, or weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{RichStyle, StyledString};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{rich_text_field, RichTextField};
use unicode_segmentation::UnicodeSegmentation;

const WIN: Size = Size {
    width: 400.0,
    height: 80.0,
};
const RUN_LO: u64 = 1u64 << 62;
const RUN_HI: u64 = 1u64 << 63;
const SECRET: &str = "p👩‍🚀ß🇯🇵";

fn full_tree(h: &HeadlessHarness<WidgetApp>) -> accesskit::TreeUpdate {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit()
}

fn field_node(update: &accesskit::TreeUpdate) -> &accesskit::Node {
    &update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::TextInput)
        .expect("RichTextField publishes a single-line TextInput node")
        .1
}

fn run_children(node: &accesskit::Node) -> Vec<accesskit::NodeId> {
    node.children()
        .iter()
        .copied()
        .filter(|id| id.0 >= RUN_LO && id.0 < RUN_HI)
        .collect()
}

fn secure_field_mounted() -> HeadlessHarness<WidgetApp> {
    install_default_text_model_registry_factory();
    let field = rich_text_field(StyledString::with_text(SECRET, RichStyle::plain()))
        .password(true)
        .build();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(field));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

#[test]
fn non_secure_field_publishes_one_run() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let field =
            rich_text_field(StyledString::with_text("hello world", RichStyle::plain())).build();
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(field));
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let update = full_tree(&h);
        assert_eq!(
            run_children(field_node(&update)).len(),
            1,
            "one run for a single-line field"
        );
        let tree = accesskit_consumer::Tree::new(update, true);
        fn find<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
            if n.role() == accesskit::Role::TextInput {
                return Some(n);
            }
            n.children().find_map(find)
        }
        let node = find(tree.state().root()).expect("consumer accepts the field");
        assert!(node.supports_text_ranges());
    });
}

#[test]
fn secure_field_masks_value_with_grapheme_parity_and_no_byte_leak() {
    on_main(|| {
        let field = rich_text_field(StyledString::with_text(SECRET, RichStyle::plain()))
            .password(true)
            .build();
        let node = <RichTextField<StyledString> as Widget>::accessibility(&field)
            .expect("publishes a node");
        let masked = node
            .value
            .expect("secure field still publishes a masked value");
        assert_eq!(
            masked.graphemes(true).count(),
            SECRET.graphemes(true).count(),
            "mask has the same grapheme count as the secret"
        );
        assert!(
            masked.chars().all(|c| c == '\u{2022}'),
            "mask is all bullets; got {masked:?}"
        );
        assert_ne!(
            masked.len(),
            SECRET.len(),
            "byte length differs — no byte-length leak"
        );
    });
}

#[test]
fn secure_field_publishes_no_text_runs() {
    on_main(|| {
        let field = rich_text_field(StyledString::with_text(SECRET, RichStyle::plain()))
            .password(true)
            .build();
        assert!(
            <RichTextField<StyledString> as Widget>::accessibility_text(&field).is_none(),
            "a secure rich field publishes NO text runs"
        );
    });
}

#[test]
fn secure_field_leaks_no_content_in_the_published_tree() {
    on_main(|| {
        let h = secure_field_mounted();
        let update = full_tree(&h);
        assert!(
            run_children(field_node(&update)).is_empty(),
            "no TextRun children"
        );
        for (_, node) in &update.nodes {
            if let Some(v) = node.value() {
                assert!(!v.contains(SECRET), "secret leaked verbatim: {v:?}");
                for probe in ["👩", "🚀", "ß", "🇯", "🇵"] {
                    assert!(
                        !v.contains(probe),
                        "secret codepoint {probe:?} leaked: {v:?}"
                    );
                }
            }
        }
    });
}
