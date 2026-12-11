//! Regression (a11y-airtight, family text-run-u8-packing, P0): a grapheme
//! cluster longer than `u8::MAX` bytes (a Zalgo combining flood, a long ZWJ
//! emoji) must NOT overflow the `u8` `character_lengths` packing in
//! `CodeArea::accessibility_text()`. The producer splits any oversized cluster
//! into consecutive `<=255`-byte segments on UTF-8 char boundaries, so the
//! published run always satisfies the accesskit contract:
//!   (a) `sum(character_lengths) == run.text.len()`,
//!   (b) every entry `<= 255`,
//!   (c) every prefix sum lands on a UTF-8 char boundary.
//! In BOTH debug and release: the old `(next - at) as u8` truncated (`261`->`5`)
//! and the only guard was a `debug_assert` stripped in release, shipping a
//! corrupt length table that the macOS adapter computes every text-range query
//! off of. Run this file under `--release` too (the invariant holds identically
//! because the fix is a real split, not an assertion).
//!
//! Promotes the hunt probes `_a11yhunt_codearea_u8_grapheme_ov7x.rs` and
//! `_a11yhunt_u8clen_l1probe.rs` (inverted from pinning the break to asserting
//! the fix).
#![forbid(unsafe_code)]

use openapp_widget::{AxTextRunDirection as _, Widget};
use openapp_widgets::code_area;
use proptest::prelude::*;
use unicode_segmentation::UnicodeSegmentation;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Assert `lens` is a valid accesskit `character_lengths` packing of `text`.
fn assert_valid_packing(text: &str, lens: &[u8]) {
    let mut sum = 0usize;
    for &l in lens {
        // (b) every entry is a NON-EMPTY segment. The `<= 255` ceiling is
        // structural to `u8`; the real packing hazard is a zero-length entry
        // (an empty split segment desyncs the accesskit character cursor) or a
        // truncated segment — the latter is caught by the `sum == len` check
        // (a) below, this pins the former on a real observable.
        assert!(l > 0, "character_lengths entry must be a non-empty segment");
        sum += l as usize;
        // (c) every prefix sum lands on a UTF-8 char boundary (the accesskit
        // consumer slices `value` here; a mid-char cut panics it in-process).
        assert!(
            sum <= text.len() && text.is_char_boundary(sum),
            "prefix sum {sum} is not a UTF-8 char boundary of a {}-byte run",
            text.len()
        );
    }
    // (a) sum == byte length.
    assert_eq!(
        sum,
        text.len(),
        "character_lengths sum ({sum}) != run byte length ({})",
        text.len()
    );
}

/// Base `'e'` + `n` U+0301 (COMBINING ACUTE ACCENT, 2 bytes each) = ONE
/// extended grapheme cluster of `1 + 2n` bytes.
fn zalgo(marks: usize) -> String {
    let mut s = String::from("e");
    for _ in 0..marks {
        s.push('\u{0301}');
    }
    s
}

#[test]
fn oversized_grapheme_cluster_packs_into_legal_u8_segments() {
    on_main(|| {
        // 200 marks -> 1 + 400 = 401 bytes in a SINGLE grapheme cluster.
        let line = zalgo(200);
        assert_eq!(line.graphemes(true).count(), 1, "one grapheme cluster");
        assert!(
            line.len() > 255,
            "cluster is > u8::MAX bytes ({})",
            line.len()
        );

        let area = code_area(openapp_text::GapBuffer::from(line.clone()));
        let content = Widget::accessibility_text(&area).expect("CodeArea publishes text semantics");
        let run = &content.runs[0];

        // The published run is a LEGAL packing — sum, <=255, on char boundaries —
        // in every build profile (no debug_assert tripwire, no truncation).
        assert_valid_packing(&run.text, &run.character_lengths);
        // A 401-byte cluster needs at least two entries (one u8 can't hold 401).
        assert!(
            run.character_lengths.len() >= 2,
            "an oversized cluster must be split into multiple entries, got {}",
            run.character_lengths.len()
        );
        // Every split segment carries real bytes: a truncating `as u8` cast of an
        // oversized 401-byte cluster would have produced a bogus small remainder
        // (261 -> 5) or a zero-length entry. A greedy char-boundary split never
        // emits an empty segment, so `> 0` on every entry pins the real split.
        assert!(
            run.character_lengths.iter().all(|&l| l > 0),
            "every split segment is non-empty"
        );
        // The reassembled byte total still matches the 401-byte cluster — no bytes
        // were dropped or duplicated by the split.
        let total: usize = run.character_lengths.iter().map(|&l| l as usize).sum();
        assert_eq!(
            total,
            run.text.len(),
            "the split segments reconstitute the full cluster byte length"
        );
    });
}

#[test]
fn oversized_cluster_run_survives_the_accesskit_consumer() {
    on_main(|| {
        use accesskit::{Node, NodeId, Role, Tree, TreeUpdate};

        let line = zalgo(200);
        let area = code_area(openapp_text::GapBuffer::from(line));
        let content = Widget::accessibility_text(&area).expect("text semantics");
        let run = &content.runs[0];
        let expected = run.text.clone();

        // Wrap the published run as a TextRun child of a MultilineTextInput and feed
        // it to the REAL consumer — the exact structure the macOS adapter drives.
        const ROOT: NodeId = NodeId(0);
        const EDITOR: NodeId = NodeId(1);
        const RUN: NodeId = NodeId(2);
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

        // Reassembling every character-range slice must not panic and must
        // reconstruct the run value exactly (proptest target #3).
        let reassembled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // Whole-run text via the consumer's own document range.
            editor_node.document_range().text()
        }))
        .expect("consumer must not panic slicing a legal packing");
        assert_eq!(
            reassembled, expected,
            "the consumer reassembles the run value from the legal packing"
        );
    });
}

fn adversarial_piece() -> impl Strategy<Value = String> {
    prop_oneof![
        // plain ascii (incl. spaces + newlines to force multi-run lines)
        "[a-z A-Z0-9\n]{0,6}".prop_map(|s| s),
        // arbitrary scalar (control chars, multi-byte, etc.)
        any::<char>().prop_map(|c| c.to_string()),
        // combining flood -> potentially >255-byte single cluster
        (0usize..260).prop_map(zalgo),
        // ZWJ family emoji (one grapheme, several scalars)
        Just("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}".to_string()),
        // regional-indicator flag pair (one grapheme, two 4-byte scalars)
        Just("\u{1F1FA}\u{1F1F8}".to_string()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    /// Packing totality over adversarial Unicode: EVERY published run of an
    /// arbitrary CodeArea buffer satisfies the accesskit packing contract.
    #[test]
    fn character_lengths_packing_is_total_over_adversarial_unicode(
        pieces in prop::collection::vec(adversarial_piece(), 0..8)
    ) {
        on_main(move || {
            let buffer: String = pieces.concat();
            let area = code_area(openapp_text::GapBuffer::from(buffer));
            let content = Widget::accessibility_text(&area).expect("text semantics");
            for run in &content.runs {
                assert_valid_packing(&run.text, &run.character_lengths);
            }
        });
    }
}
