//! A document paragraph that released its shaped state must answer and
//! paint exactly as one that never did, and the released state must be
//! bounded by the thread's budget.
use super::*;
use crate::caret::BytePos;
use crate::rich_style::RichStyle;
use crate::{set_shaped_paragraph_budget, shaped_paragraph_usage};
use openapp_geo::space::{Committed, Point as SpacePoint};
use openapp_paint::{Color, Painter as _, Paragraph as _};

const TEXTS: [&str; 6] = [
    "The quick brown fox jumps over the lazy dog and keeps running far past the right edge.",
    "Affinity, ligatures (fi fl ffi) and an é: déjà vu.",
    "مرحبا بالعالم، هذا سطر عربي طويل يكفي ليلتف على سطرين في هذا العرض الضيق.",
    "漢字かな交じり文 with Latin, wrapped across more than one visual row at this width.",
    "one\ttwo\tthree",
    "",
];

fn model(repeats: usize) -> RichDocModel {
    let mut model = RichDocModel::new();
    for round in 0..repeats {
        for text in TEXTS {
            model.push_paragraph(&format!("{text} {round}"), RichStyle::plain());
        }
    }
    model
}

fn laid_out(model: &RichDocModel) -> DocLayoutIndex {
    let mut index = DocLayoutIndex::new();
    index.relayout(model, &TextStyle::plain(14.0, Color::rgb(0, 0, 0)), 220.0);
    index
}

/// Everything a reader can ask one block, as plain values.
fn answers(block: &BlockLayout) -> String {
    let shaped = block.shaped().expect("paragraph block");
    let len = shaped.text.len();
    let bytes: Vec<usize> = (0..=len)
        .filter(|byte| shaped.text.is_char_boundary(*byte))
        .collect();
    let carets: Vec<_> = bytes
        .iter()
        .map(|byte| shaped.caret_rect(BytePos(*byte)))
        .collect();
    let hits: Vec<_> = (0..12)
        .flat_map(|x| (0..6).map(move |y| (x as f32 * 20.0, y as f32 * 9.0)))
        .map(|(x, y)| shaped.hit_test(openapp_geo::space::Point::new(x, y)))
        .collect();
    let lines: Vec<_> = (0..shaped.line_count())
        .map(|line| (shaped.line_range(line), shaped.line_box(line)))
        .collect();
    format!(
        "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
        (block.y, block.height),
        shaped.intrinsic_size(),
        shaped.ink_bounds(),
        lines,
        carets,
        shaped.selection_rects(0..len),
        hits,
        shaped.cluster_ink(0..len),
    )
}

fn pixels(block: &BlockLayout) -> Vec<u8> {
    let shaped = block.shaped().expect("paragraph block");
    let surface = skia_safe::surfaces::raster_n32_premul((240, 96)).unwrap();
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    painter.draw_recorded_paragraph(&shaped.recorded(), SpacePoint::<Committed>::new(4.0, 4.0));
    let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
    let mut rgba = vec![0; 240 * 96 * 4];
    let info = skia_safe::ImageInfo::new(
        (240, 96),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    assert!(surface.read_pixels(&info, &mut rgba, 240 * 4, (0, 0)));
    rgba
}

fn shaped_count(index: &DocLayoutIndex) -> usize {
    index
        .entries()
        .iter()
        .filter(|block| block.shaped().is_some_and(|shaped| shaped.is_shaped()))
        .count()
}

/// Runs `body` with the thread's budget set to `bytes`.
fn with_budget<R: Send + 'static>(bytes: usize, body: impl FnOnce() -> R + Send + 'static) -> R {
    openapp_test_worker::on_main(move || {
        let previous = set_shaped_paragraph_budget(bytes);
        let result = body();
        set_shaped_paragraph_budget(previous);
        result
    })
}

#[test]
fn released_paragraphs_answer_and_paint_like_shaped_ones() {
    let (reference_answers, reference_pixels) = with_budget(usize::MAX, || {
        let index = laid_out(&model(3));
        assert_eq!(shaped_count(&index), index.entries().len());
        (
            index.entries().iter().map(answers).collect::<Vec<_>>(),
            index.entries().iter().map(pixels).collect::<Vec<_>>(),
        )
    });
    with_budget(0, move || {
        let before = shaped_paragraph_usage();
        let index = laid_out(&model(3));
        // With no budget only the paragraph shaped last is still held.
        assert_eq!(shaped_count(&index), 1);
        assert!(shaped_paragraph_usage().releases > before.releases);
        let reshapes = shaped_paragraph_usage().reshapes;
        for (position, block) in index.entries().iter().enumerate() {
            assert_eq!(
                answers(block),
                reference_answers[position],
                "block {position}"
            );
            assert!(
                pixels(block) == reference_pixels[position],
                "block {position} pixels"
            );
        }
        assert!(shaped_paragraph_usage().reshapes > reshapes);
        // Reading in the other order releases and reshapes again: same answers.
        for (position, block) in index.entries().iter().enumerate().rev() {
            assert_eq!(
                answers(block),
                reference_answers[position],
                "block {position} again"
            );
        }
    });
}

#[test]
fn the_budget_bounds_what_stays_shaped() {
    with_budget(64 * 1024, || {
        let index = laid_out(&model(40));
        let usage = shaped_paragraph_usage();
        assert!(usage.bytes <= usage.budget, "{usage:?}");
        let shaped = shaped_count(&index);
        assert!(shaped > 1 && shaped < index.entries().len(), "{shaped}");
        // The paragraphs read last are the ones kept.
        let first = index.entries()[0].shaped().unwrap();
        assert!(!first.is_shaped());
        first.caret_rect(BytePos(1));
        assert!(first.is_shaped());
        assert!(shaped_paragraph_usage().bytes <= usage.budget);
    });
}

#[test]
fn dropping_a_document_returns_its_bytes() {
    with_budget(usize::MAX, || {
        let before = shaped_paragraph_usage().bytes;
        let index = laid_out(&model(4));
        assert!(shaped_paragraph_usage().bytes > before);
        drop(index);
        assert_eq!(shaped_paragraph_usage().bytes, before);
    });
}

#[test]
fn a_paragraph_without_a_recipe_is_never_released() {
    with_budget(0, || {
        let label = LaidOutParagraph::from_simple_string(
            "label",
            14.0,
            Color::rgb(0, 0, 0),
            crate::LayoutDirection::Ltr,
        );
        let index = laid_out(&model(2));
        assert_eq!(shaped_count(&index), 1);
        assert!(label.is_shaped());
    });
}

#[test]
fn size_and_line_queries_never_shape_a_released_paragraph_again() {
    with_budget(0, || {
        let index = laid_out(&model(3));
        let reshapes = shaped_paragraph_usage().reshapes;
        for block in index.entries() {
            let shaped = block.shaped().expect("paragraph block");
            let lines = shaped.line_count();
            assert!(lines >= 1);
            let bottom = (0..lines)
                .map(|line| shaped.line_box(line))
                .map(|(top, height)| top + height)
                .fold(0.0, f32::max);
            assert!(bottom <= shaped.height() + 0.5);
            assert_eq!(shaped.intrinsic_size().height, shaped.height());
        }
        assert_eq!(shaped_paragraph_usage().reshapes, reshapes);
        assert_eq!(shaped_count(&index), 1);
    });
}
