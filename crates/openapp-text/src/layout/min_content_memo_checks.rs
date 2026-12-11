//! The remembered min-content probe answers what the probe answers.
use super::*;
use crate::ResolvedRunStyle;
use openapp_paint::Color;

fn text(text: &str, bold: bool) -> StyledLayoutItem {
    StyledLayoutItem::Text {
        text: text.to_string(),
        style: ResolvedRunStyle {
            bold,
            ..Default::default()
        },
    }
}

fn probe(engine: &TextLayoutEngine, items: &[StyledLayoutItem], base: &TextStyle) -> f32 {
    styled_min_content_width(&engine.font_collection, items, base)
}

#[test]
fn a_remembered_answer_equals_the_probe_and_is_asked_once() {
    let engine = TextLayoutEngine::new();
    let base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    let items = [text("alpha ", false), text("extraordinarily", true)];
    let expected = probe(&engine, &items, &base);
    assert_eq!(engine.styled_min_content(&items, &base), expected);
    assert_eq!(engine.min_content.borrow().len(), 1);
    assert_eq!(engine.styled_min_content(&items, &base), expected);
    assert_eq!(engine.min_content.borrow().len(), 1);
}

#[test]
fn every_input_of_the_probe_tells_entries_apart() {
    let engine = TextLayoutEngine::new();
    let base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    let larger = TextStyle::plain(32.0, Color::rgb(0, 0, 0));
    // Same concatenated text throughout: a different run style, a different
    // run boundary and a different base must each get their own answer.
    let cases: [(Vec<StyledLayoutItem>, &TextStyle); 4] = [
        (vec![text("extra", false), text("ordinarily", false)], &base),
        (vec![text("extra", true), text("ordinarily", true)], &base),
        (vec![text("extraordin", true), text("arily", false)], &base),
        (
            vec![text("extra", false), text("ordinarily", false)],
            &larger,
        ),
    ];
    for (items, base) in &cases {
        engine.styled_min_content(items, base);
    }
    assert_eq!(engine.min_content.borrow().len(), cases.len());
    let mut answers = Vec::new();
    for (items, base) in &cases {
        let answer = engine.styled_min_content(items, base);
        assert_eq!(answer, probe(&engine, items, base));
        answers.push(answer);
    }
    assert!(answers[1] > answers[0], "bold is wider: {answers:?}");
    assert!(
        answers[3] > answers[0],
        "a larger base is wider: {answers:?}"
    );
}

#[test]
fn a_layout_through_the_memo_matches_one_without_it() {
    let base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    let items = [
        text("short words then ", false),
        text("anunbreakablyverylongtoken", true),
        text(" and more words after it", false),
    ];
    let warm = TextLayoutEngine::new();
    let lines = |engine: &TextLayoutEngine, width: f32| {
        let laid = engine.layout_styled_items_with_options(
            &items,
            &base,
            width,
            // A line cap (never reached here) keeps the layout asking the
            // probe: an uncapped paragraph of text runs measures itself.
            ParagraphOptions {
                max_lines: Some(99),
                ..Default::default()
            },
            crate::LayoutDirection::Ltr,
        );
        (0..laid.line_count())
            .map(|line| laid.line_range(line))
            .collect::<Vec<_>>()
    };
    // The warm engine answers every width after the first from the memo.
    for width in [400.0, 60.0, 120.0, 30.0, 250.0] {
        assert_eq!(
            lines(&warm, width),
            lines(&TextLayoutEngine::new(), width),
            "width {width}"
        );
    }
    assert_eq!(warm.min_content.borrow().len(), 1);
}

/// A paragraph of text runs, laid out at any width and laid out again
/// without a width limit when its widest line did not fit, reports the width
/// the probe measures, so a layout need not shape the text a second time; and
/// laying it out again at the floor gives the lines of a fresh layout there.
/// (A layout that breaks a too-long word, or a zero width, makes Skia measure
/// the pieces, not the word: the second layout is what the floor is read
/// from.)
#[test]
fn a_laid_out_paragraph_reports_the_probes_min_content() {
    let engine = TextLayoutEngine::new();
    let base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    let cases: Vec<Vec<StyledLayoutItem>> = vec![
        vec![
            text("short words then ", false),
            text("anunbreakablyverylongtoken", true),
            text(" tail", false),
        ],
        vec![
            text("extraordin", true),
            text("arily long words in a sentence that wraps", false),
        ],
        vec![text(
            "日本語のテキストと한국어 텍스트 mixed with Latin",
            false,
        )],
        vec![text("שלום עולם, זהו טקסט בעברית עם מספרים 123", false)],
        vec![text(
            "line one\nline two is longer\n\nsupercalifragilistic",
            false,
        )],
        vec![text(
            "a-b-c hyphen-ated/path and https://example.com/a/b?c=d",
            false,
        )],
        vec![text("emoji 😀👍🏽 and flags 🇩🇪🇯🇵 inline", false)],
        vec![text("   leading   spaces  ", false)],
        vec![text("", false)],
    ];
    let options = [
        ParagraphOptions::default(),
        ParagraphOptions {
            line_height: Some(1.8),
            ..Default::default()
        },
    ];
    let lines = |p: &skia_safe::textlayout::Paragraph| -> Vec<_> {
        p.get_line_metrics()
            .iter()
            .map(|l| (l.start_index, l.end_index, l.width, l.left, l.baseline))
            .collect()
    };
    let mut raised = 0;
    for items in &cases {
        let want = probe(&engine, items, &base);
        for opts in &options {
            assert!(laid_out_knows_min_content(items, opts));
            for width in [400.0f32, 120.0, 40.0, 5.0, 0.0] {
                let build = || {
                    build_styled_skia_paragraph(&engine.font_collection, items, &base, opts, false)
                };
                let mut twice = build();
                twice.layout(width);
                if twice.max_intrinsic_width() > width {
                    twice.layout(f32::INFINITY);
                }
                assert_eq!(twice.min_intrinsic_width(), want, "width {width}");
                let floor = want * 1.001 + 1.0;
                if floor > width {
                    twice.layout(floor);
                    let mut once = build();
                    once.layout(floor);
                    assert_eq!(lines(&twice), lines(&once), "width {width}");
                    assert_eq!(twice.height(), once.height());
                    raised += 1;
                }
            }
        }
    }
    assert!(
        raised > 20,
        "only {raised} layouts were raised to their floor"
    );
}

/// A line cap or a placeholder makes the laid-out number a different one,
/// so those still ask the probe.
#[test]
fn a_capped_or_placeholder_paragraph_still_asks_the_probe() {
    let capped = ParagraphOptions {
        max_lines: Some(2),
        ..Default::default()
    };
    assert!(!laid_out_knows_min_content(&[text("a b", false)], &capped));
    let engine = TextLayoutEngine::new();
    let base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    let items = [text("some words that wrap at a narrow width", false)];
    engine.layout_styled_items_with_options(
        &items,
        &base,
        60.0,
        capped,
        crate::LayoutDirection::Ltr,
    );
    assert_eq!(engine.min_content.borrow().len(), 1, "the probe ran");
    engine.layout_styled_items_with_options(
        &[text("other words that wrap at a narrow width", false)],
        &base,
        60.0,
        ParagraphOptions::default(),
        crate::LayoutDirection::Ltr,
    );
    assert_eq!(
        engine.min_content.borrow().len(),
        1,
        "no probe for plain runs"
    );
}
