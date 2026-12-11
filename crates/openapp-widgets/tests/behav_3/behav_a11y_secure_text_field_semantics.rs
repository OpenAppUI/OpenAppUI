//! **TextField × A11y (a11y-airtight) — single-run text semantics + the SECURE
//! (`password`) contract.**
//!
//! A non-secure `TextField` gains browse-mode text semantics: ONE `AxTextRun`
//! over its content + live caret/selection (so `supports_text_ranges` flips).
//!
//! A `password(true)` field is the framework's SECURE input. This pins the two
//! ship-gate guarantees at the AX boundary:
//!
//!   * **Masked-value grapheme-count parity, no byte-length leak.** The
//!     published node `value` is one `•` per GRAPHEME CLUSTER of the secret —
//!     equal grapheme count (so an AT announces the right length) but a
//!     different byte length (emoji/ZWJ/combining input never leaks its byte
//!     shape).
//!   * **No content in the tree.** `accessibility_text()` returns `None`, so NO
//!     `TextRun` children are published and the secret substring appears in NO
//!     node of the emitted `TreeUpdate`.
//!
//! AP#18: deleting `accessibility_text()` re-REDs the non-secure single-run
//! test; removing the `if self.password { return None }` guard would publish
//! runs carrying the secret → re-REDs the no-content walk.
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
use openapp_text::EditHistory;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{text_field, TextField, TextFieldBuilder, TextFieldHandle};
use unicode_segmentation::UnicodeSegmentation;

type Model = EditHistory<openapp_text::GapBuffer>;
type Handle = TextFieldHandle<Model>;

const WIN: Size = Size {
    width: 400.0,
    height: 80.0,
};
const RUN_LO: u64 = 1u64 << 62;
const RUN_HI: u64 = 1u64 << 63;

/// A secret spanning multi-codepoint grapheme clusters: ASCII + ZWJ emoji +
/// German sharp-S + a regional-indicator flag = 4 grapheme clusters, 22 bytes.
const SECRET: &str = "p👩‍🚀ß🇯🇵";

fn mount(
    initial: &str,
    configure: impl FnOnce(TextFieldBuilder<Model>) -> TextFieldBuilder<Model>,
) -> (HeadlessHarness<WidgetApp>, Handle) {
    install_default_text_model_registry_factory();
    let builder = configure(text_field(Model::new(openapp_text::GapBuffer::from(
        initial,
    ))));
    let handle = builder.handle();
    let field = builder.build();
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
    (h, handle)
}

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
        .expect("TextField publishes a single-line TextInput node")
        .1
}

fn find_field<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
    if n.role() == accesskit::Role::TextInput {
        return Some(n);
    }
    n.children().find_map(find_field)
}

// ══════════════════════════════════════════════════════════════════════════
// Non-secure: single run + caret/selection through the consumer.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn non_secure_field_publishes_one_run_and_round_trips_selection() {
    on_main(|| {
        let (h, handle) = mount("hello world", |b| b);
        let update = full_tree(&h);

        let run_ids: Vec<_> = field_node(&update)
            .children()
            .iter()
            .copied()
            .filter(|id| id.0 >= RUN_LO && id.0 < RUN_HI)
            .collect();
        assert_eq!(
            run_ids.len(),
            1,
            "a single-line field publishes exactly ONE text run"
        );

        handle.select(0..5); // "hello"
        let update = full_tree(&h);
        let tree = accesskit_consumer::Tree::new(update, true);
        let node = find_field(tree.state().root()).expect("consumer accepts the field");
        assert!(
            node.supports_text_ranges(),
            "the run flips supports_text_ranges"
        );
        assert_eq!(node.text_selection().expect("selection").text(), "hello");
    });
}

// ══════════════════════════════════════════════════════════════════════════
// Secure: masked-value grapheme parity + no byte-length leak.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn secure_field_masks_value_with_grapheme_count_parity_and_no_byte_leak() {
    on_main(|| {
        let field = text_field(Model::new(openapp_text::GapBuffer::from(
            SECRET.to_string(),
        )))
        .password(true)
        .build();
        let node = <TextField<Model> as Widget>::accessibility(&field).expect("publishes a node");
        let masked = node
            .value
            .expect("secure field still publishes a (masked) value");

        assert_eq!(
            masked.graphemes(true).count(),
            SECRET.graphemes(true).count(),
            "the mask has the SAME grapheme count as the secret (announced length is honest)"
        );
        assert!(
            masked.chars().all(|c| c == '\u{2022}'),
            "the mask is entirely U+2022 bullets — no secret glyph survives; got {masked:?}"
        );
        assert_ne!(
            masked.len(),
            SECRET.len(),
            "byte length differs — no byte-length leak"
        );
        assert!(
            !masked.contains(SECRET),
            "the secret is not a substring of the mask"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// Secure: NO text runs, and the secret appears in NO node of the tree.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn secure_field_publishes_no_text_runs() {
    on_main(|| {
        let field = text_field(Model::new(openapp_text::GapBuffer::from(
            SECRET.to_string(),
        )))
        .password(true)
        .build();
        assert!(
            <TextField<Model> as Widget>::accessibility_text(&field).is_none(),
            "a secure field must publish NO text runs (accessibility_text == None)"
        );
    });
}

#[test]
fn secure_field_leaks_no_content_anywhere_in_the_published_tree() {
    on_main(|| {
        let (h, _handle) = mount(SECRET, |b| b.password(true));
        let update = full_tree(&h);

        // No synthetic TextRun children under the field node.
        let run_ids: Vec<_> = field_node(&update)
            .children()
            .iter()
            .copied()
            .filter(|id| id.0 >= RUN_LO && id.0 < RUN_HI)
            .collect();
        assert!(
            run_ids.is_empty(),
            "a secure field emits NO TextRun children"
        );

        // The secret (and each of its non-ASCII codepoints) appears in NO node
        // value across the whole update.
        for (_, node) in &update.nodes {
            if let Some(v) = node.value() {
                assert!(
                    !v.contains(SECRET),
                    "secret leaked verbatim into a node value: {v:?}"
                );
                for probe in ["👩", "🚀", "ß", "🇯", "🇵"] {
                    assert!(
                        !v.contains(probe),
                        "a secret codepoint {probe:?} leaked into a node value: {v:?}"
                    );
                }
            }
        }
    });
}
