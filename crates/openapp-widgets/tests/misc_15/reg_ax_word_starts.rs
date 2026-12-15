//! Regression (a11y-airtight, family text-run-u8-packing / word-nav, P2):
//! `CodeArea::accessibility_text()` populates each run's `word_starts` (UAX-29
//! word-segment starts as CHARACTER indices), and the translator forwards them
//! to `accesskit::Node::set_word_starts`. Before this, NO producer ever emitted
//! word boundaries, so VoiceOver word-by-word navigation was dead (it silently
//! collapsed to character navigation).
//!
//! Band-aid-immune: asserts the published `AxTextRun.word_starts` values AND the
//! forwarded `accesskit::Node.word_starts()` — real observables, and that the
//! boundaries match the SAME UAX-29 engine (`split_word_bound_indices`) the
//! editor's `⌥`-word motion uses.
#![forbid(unsafe_code)]

use openapp_widget::AxTextRunDirection as _;
use openapp_widget::Widget;
use openapp_widgets::code_area;
use unicode_segmentation::UnicodeSegmentation;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

#[test]
fn accessibility_text_emits_uax29_word_starts_per_run() {
    on_main(|| {
        // Two lines. Line 0's run is "foo bar\n" (runs carry the trailing hard
        // break) — UAX-29 segments "foo"|" "|"bar"|"\n" start at characters
        // 0, 3, 4, 7. Line 1 "x y" — "x"|" "|"y" start at 0, 1, 2.
        let area = code_area(openapp_text::GapBuffer::from("foo bar\nx y".to_string()));
        let content = Widget::accessibility_text(&area).expect("text semantics");

        assert_eq!(
            content.runs[0].word_starts,
            vec![0u8, 3, 4, 7],
            "line 0 word starts (char indices) must partition on UAX-29 boundaries \
         including the trailing line break"
        );
        assert_eq!(
            content.runs[1].word_starts,
            vec![0u8, 1, 2],
            "line 1 word starts"
        );

        for run in &content.runs {
            // Contract: sorted ascending, first is the run start, every entry is a
            // valid character index.
            let chars = run.character_lengths.len();
            assert!(
                run.word_starts.windows(2).all(|w| w[0] < w[1]),
                "word_starts must be strictly sorted"
            );
            if !run.text.is_empty() {
                assert_eq!(
                    run.word_starts.first(),
                    Some(&0),
                    "first word starts at char 0"
                );
            }
            assert!(
                run.word_starts.iter().all(|&s| (s as usize) <= chars),
                "every word start is a valid character index"
            );
        }
    });
}

#[test]
fn word_starts_forwarded_to_accesskit_node() {
    on_main(|| {
        let area = code_area(openapp_text::GapBuffer::from("hello world".to_string()));
        let content = Widget::accessibility_text(&area).expect("text semantics");
        let run = &content.runs[0];
        assert!(!run.word_starts.is_empty(), "producer emitted word starts");

        let node = openapp_a11y::__private::ax_text_run_to_accesskit(
            &openapp_a11y::AxTextRun::new(run.text.clone(), run.character_lengths.clone())
                .with_layout_direction(openapp_geo::LayoutDirection::Ltr)
                .with_word_starts(run.word_starts.clone()),
        );
        assert_eq!(
            node.word_starts(),
            run.word_starts.as_slice(),
            "the translator forwards word_starts to the accesskit node verbatim"
        );

        // The boundaries agree with the SAME UAX-29 engine the editor's word motion
        // uses (character indices of each segment start).
        let expected: Vec<u8> = run
            .text
            .split_word_bound_indices()
            .map(|(b, _)| run.text[..b].graphemes(true).count() as u8)
            .collect();
        assert_eq!(
            run.word_starts, expected,
            "word starts match editor ⌥-motion boundaries"
        );
    });
}
