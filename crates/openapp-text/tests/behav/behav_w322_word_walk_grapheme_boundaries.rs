//! **A word step never lands inside a grapheme cluster** (card `w3-22`).
//!
//! UAX-29 word segmentation and UAX-29 grapheme clustering disagree on a
//! PREPEND character: `𑵆` (U+11D46 MASARAM GONDI REPHA, Grapheme_Cluster_Break
//! = Prepend) binds to the character after it, so `𑵆{` is ONE cluster
//! `[0, 5)`, while the word walk cuts between the letter and the bracket at
//! byte 4. MoveRight then MoveWordLeft landed the caret on byte 4 — inside
//! the cluster (found by Codex through the seed-dependent proptest
//! `caret::tests::caret_position_is_always_a_grapheme_boundary`).
//!
//! These witnesses pin the exact input and its neighbours DETERMINISTICALLY,
//! at every layer that walks words: the free walks (`prev_word_boundary`,
//! `next_word_boundary`), the word ranges (`word_range_at`,
//! `word_range_for_click` — double-click), and `Caret::move_word_left` /
//! `move_word_right` over a registered model.
//!
//! The oracle is independent of the code under test: grapheme boundaries come
//! straight from `unicode_segmentation::grapheme_indices(true)`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::{
    next_word_boundary, prev_word_boundary, word_range_at, word_range_for_click, Caret, CaretPos,
    TextModel,
};
use unicode_segmentation::UnicodeSegmentation;

/// The exact input, then the neighbours the proptest would find next.
const FIXTURES: &[(&str, &str)] = &[
    (
        "the exact input: a Prepend letter + punctuation",
        "\u{11D46}{",
    ),
    ("the exact input inside words", "ab\u{11D46}{cd"),
    ("the exact input between spaces", " \u{11D46}{ "),
    (
        "another Prepend (Malayalam dot reph) + punctuation",
        "\u{0D4E}{",
    ),
    (
        "a Prepend format char (Arabic number sign) + punctuation",
        "x\u{0600}.y",
    ),
    ("a supplementary-plane letter + punctuation", "\u{1D400}."),
    ("a combining sequence + punctuation", "e\u{0301}."),
    (
        "an emoji ZWJ sequence + a space",
        "\u{1F469}\u{200D}\u{1F4BB} x",
    ),
];

/// Every grapheme boundary of `text`, `0` and `text.len()` included.
fn grapheme_boundaries(text: &str) -> Vec<usize> {
    let mut v: Vec<usize> = text.grapheme_indices(true).map(|(i, _)| i).collect();
    v.push(text.len());
    v
}

fn on_boundary(text: &str, byte: usize) -> bool {
    grapheme_boundaries(text).contains(&byte)
}

#[test]
fn every_word_walk_lands_on_a_grapheme_boundary() {
    let mut bad = Vec::new();
    for (what, text) in FIXTURES {
        for from in grapheme_boundaries(text) {
            let left = prev_word_boundary(text, from);
            let right = next_word_boundary(text, from);
            if !on_boundary(text, left) {
                bad.push(format!(
                    "{what} {text:?}: prev_word_boundary({from}) = {left}"
                ));
            }
            if !on_boundary(text, right) {
                bad.push(format!(
                    "{what} {text:?}: next_word_boundary({from}) = {right}"
                ));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "a word step landed INSIDE a grapheme cluster (grapheme boundaries from \
         unicode-segmentation):\n  {}",
        bad.join("\n  ")
    );
}

#[test]
fn a_word_range_never_splits_a_grapheme() {
    let mut bad = Vec::new();
    for (what, text) in FIXTURES {
        // `word_range_at` takes any byte (raw containment);
        // `word_range_for_click` takes a caret position — a grapheme boundary.
        let ranges = (0..=text.len())
            .map(|byte| ("word_range_at", byte, word_range_at(text, byte)))
            .chain(
                grapheme_boundaries(text)
                    .into_iter()
                    .map(|at| ("word_range_for_click", at, word_range_for_click(text, at))),
            );
        for (walk, at, r) in ranges {
            if !on_boundary(text, r.start) || !on_boundary(text, r.end) {
                bad.push(format!("{what} {text:?}: {walk}({at}) = {r:?}"));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "a word range (double-click select-word) cut a grapheme cluster:\n  {}",
        bad.join("\n  ")
    );
}

// ─────────────────────────────────────────────────────────────────────────
// The caret over a registered model — the proptest's own path. The signal
// runtime pins the first thread that touches it, so every Caret body runs on
// one worker thread.
// ─────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

/// The caret's byte offset in `text` after `moves` from the document start.
fn caret_byte_after(text: &'static str, moves: fn(&Caret, &TextModelRegistryImpl)) -> usize {
    on_main(move || {
        let mut registry = TextModelRegistryImpl::new();
        let model: Box<dyn TextModel> = Box::new(openapp_text::GapBuffer::from(text.to_string()));
        let id = registry.register(model);
        let caret = Caret::new(id);
        moves(&caret, &registry);
        let pos = caret.position_value();
        registry
            .with(id, |m| m.caret_pos_to_byte(CaretPos(pos.0)).0)
            .expect("the model is registered")
    })
}

#[test]
fn move_word_left_after_move_right_stays_on_the_cluster() {
    let text = "\u{11D46}{";
    assert_eq!(
        text.len(),
        5,
        "fixture: a 4-byte Prepend letter + a 1-byte bracket"
    );
    assert_eq!(
        grapheme_boundaries(text),
        vec![0, 5],
        "fixture: ONE cluster"
    );
    let byte = caret_byte_after(text, |c, r| {
        c.move_right(r);
        c.move_word_left(r);
    });
    assert!(
        on_boundary(text, byte),
        "MoveRight then MoveWordLeft over {text:?} left the caret on byte {byte}, \
         inside the cluster [0, 5)"
    );
}

#[test]
fn move_word_right_stays_on_the_cluster() {
    let text = "\u{11D46}{";
    let byte = caret_byte_after(text, |c, r| c.move_word_right(r));
    assert!(
        on_boundary(text, byte),
        "MoveWordRight over {text:?} left the caret on byte {byte}, inside the \
         cluster [0, 5)"
    );
}
