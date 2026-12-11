//! Regression (a11y-airtight, P0): the CodeArea IME-preedit splice in
//! `accessibility_text()`.
//!
//! (1) family text-selection-position — the splice used to compute the caret
//!     `character` as `graphemes(model-prefix) + graphemes(preedit[..cursor])`,
//!     summing two fragments across a splice boundary that MERGES a grapheme
//!     (a combining-mark preedit joining the prefix's trailing base char). That
//!     OVERCOUNTS: VoiceOver's caret lands one character too far right. The fix
//!     counts characters of the COMPOSED string up to the caret byte.
//!
//! (2) family text-run-u8-packing — the splice's `character_lengths` build was
//!     an UNGUARDED `(n - at) as u8` (no debug_assert even), so a >255-byte
//!     composed grapheme cluster (a combining flood pasted into a preedit)
//!     truncated the length table. The fix splits oversized clusters.
//!
//! Band-aid-immune: (1) reads the PRODUCER's raw `AxTextPosition.character`
//! (unmasked by the publish-side clamp — the overcount here stays IN RANGE, so
//! the clamp cannot hide it); (2) asserts the composed run's `character_lengths`
//! is a legal accesskit packing AND survives the real consumer.
#![forbid(unsafe_code)]

use openapp_widget::AxTextRunDirection as _;
use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{UiEvent, WindowId};
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::code_area_shared;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 160.0,
};

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// Mount a focused, painted `code_area` over `model` with the caret parked at
/// `caret` (mirrors the composition-republish witness harness).
fn mount_focused(
    win: u64,
    model: openapp_text::SharedTextModel<openapp_text::GapBuffer>,
    caret: usize,
) -> (Runtime, WidgetId) {
    openapp_text::caret::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(wid(win));
    let area = code_area_shared(model).accessibility_label("editor");
    let handle = area.handle();
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(area));
    runtime.set_root(id);
    runtime.layout(WIN);
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(id));
    runtime.layout(WIN);
    handle.set_caret(caret);
    let _ = runtime.flush_signals();
    let mut painter = MockPainter::default();
    runtime.paint(&mut painter);
    let _ = runtime.flush_signals();
    (runtime, id)
}

/// Assert `lens` is a legal accesskit `character_lengths` packing of `text`.
fn assert_valid_packing(text: &str, lens: &[u8]) {
    let mut sum = 0usize;
    for &l in lens {
        sum += l as usize;
        assert!(
            sum <= text.len() && text.is_char_boundary(sum),
            "prefix sum {sum} not a char boundary of a {}-byte composed run",
            text.len()
        );
    }
    assert_eq!(
        sum,
        text.len(),
        "character_lengths sum != composed byte length"
    );
}

#[test]
fn ime_splice_caret_does_not_overcount_a_merged_grapheme() {
    on_main(|| {
        // Model "cafe world"; caret after "cafe" (byte 4). A combining-acute
        // preedit MERGES with the trailing 'e' -> composed "café world" (the
        // "e"+combining is ONE grapheme). The caret sits right after "café".
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
            "cafe world".to_string(),
        ));
        let (mut runtime, id) = mount_focused(0xCA31, model, 4);

        let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "\u{0301}".to_string(),
            cursor: Some((2, 2)),
        });
        let _ = runtime.flush_signals();

        // Raw producer position — before any publish-side clamp.
        let content = Widget::accessibility_text(runtime.arena().get(id).unwrap())
            .expect("code_area publishes text semantics while composing");
        let (_, focus) = content.selection.expect("composition caret present");
        assert_eq!(
            focus.character, 4,
            "caret must sit after the MERGED 'café' (character 4), not overcounted \
             to 5 by summing graphemes across the splice boundary"
        );
        // The composed run really did merge (9 chars: c a f é space w o r l d).
        assert_eq!(
            content.runs[focus.run].character_lengths.len(),
            10,
            "composed run has 10 characters (the 'e'+combining is one)"
        );
    });
}

#[test]
fn ime_splice_oversized_composed_cluster_packs_legally() {
    use accesskit::{Node, NodeId, Role, Tree, TreeUpdate};

    on_main(|| {
        // Model "x"; caret at end. A 200-combining-mark preedit merges onto the
        // 'x' -> ONE composed grapheme cluster of 1 + 400 = 401 bytes. The old
        // unguarded `(n - at) as u8` truncated 401 -> 145.
        let model =
            openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("x".to_string()));
        let (mut runtime, id) = mount_focused(0xCA32, model, 1);

        let flood: String = std::iter::repeat_n('\u{0301}', 200).collect();
        let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: flood.clone(),
            cursor: Some((flood.len(), flood.len())),
        });
        let _ = runtime.flush_signals();

        let content = Widget::accessibility_text(runtime.arena().get(id).unwrap())
            .expect("text semantics while composing");
        let run = &content.runs[0];
        assert!(run.text.len() > 255, "composed cluster is >255 bytes");
        assert_valid_packing(&run.text, &run.character_lengths);
        assert!(
            run.character_lengths.len() >= 2,
            "the oversized composed cluster is split into multiple u8 entries"
        );

        // Survives the real consumer as a TextRun child.
        const ROOT: NodeId = NodeId(0);
        const EDITOR: NodeId = NodeId(1);
        const RUN: NodeId = NodeId(2);
        let expected = run.text.clone();
        let run_node = openapp_a11y::__private::ax_text_run_to_accesskit(
            &openapp_a11y::AxTextRun::new(run.text.clone(), run.character_lengths.clone())
                .with_layout_direction(openapp_geo::LayoutDirection::Ltr)
                .with_word_starts(run.word_starts.clone()),
        );
        let mut editor = Node::new(Role::MultilineTextInput);
        editor.set_children(vec![RUN]);
        let mut root = Node::new(Role::Window);
        root.set_children(vec![EDITOR]);
        let update = TreeUpdate {
            nodes: vec![(ROOT, root), (EDITOR, editor), (RUN, run_node)],
            tree: Some(Tree::new(ROOT)),
            tree_id: accesskit::TreeId::ROOT,
            focus: EDITOR,
        };
        let tree = accesskit_consumer::Tree::new(update, true);
        let editor_node = tree.state().root().children().next().expect("editor child");
        let text = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            editor_node.document_range().text()
        }))
        .expect("consumer must not panic on the split composed run");
        assert_eq!(text, expected, "consumer reassembles the composed run");
    });
}
