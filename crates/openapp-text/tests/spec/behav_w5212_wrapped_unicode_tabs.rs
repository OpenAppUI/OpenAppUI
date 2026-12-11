//! w5-212: row-local stops and cap trimming cross non-ASCII/style boundaries.
#![cfg(feature = "skia")]
use openapp_geo::LayoutDirection;
use openapp_paint::{Color, Paragraph as _};
use openapp_text::{
    BytePos, ParagraphOptions, ResolvedRunStyle, StyledLayoutItem, TextLayoutEngine, TextStyle,
};
fn style(size: f32) -> TextStyle {
    TextStyle::plain(size, Color::rgb(0, 0, 0)).with_font_family("Menlo".into())
}

// SEAM-TEST-TAXONOMY: cell=TEXT×WrappedTab; kind=ship-gate; mechanism=last tab after Hebrew and earlier placeholders lands on the row-local stop in both plain and styled full-cover geometry
#[test]
fn wrapped_unicode_and_earlier_tabs_keep_row_local_stops() {
    let e = TextLayoutEngine::new();
    let mut base = style(13.0);
    let adv = e.measure_intrinsic_max_width("aaaaaaaaaa", &base) / 10.0;
    let opts = ParagraphOptions::default().with_tab_width(Some(40.0));
    let mut checked = 0;
    let mut bad = Vec::new();
    for align in [
        openapp_text::TextAlign::Start,
        openapp_text::TextAlign::Center,
        openapp_text::TextAlign::End,
    ] {
        base.align = align;
        for source in ["אבג\tbb cc\tZ", "aa\tbb\tאבג cc\tZ"] {
            let z = source.len() - 1;
            for cols in [8.0, 10.0, 12.0, 14.0, 16.0] {
                let width = 40.0 + cols * adv;
                let items = [StyledLayoutItem::text(source, ResolvedRunStyle::default())];
                for (label, p) in [
                    (
                        "plain",
                        e.layout_with_paragraph_options(
                            source,
                            &base,
                            width,
                            opts,
                            LayoutDirection::Ltr,
                        ),
                    ),
                    (
                        "styled",
                        e.layout_styled_items_with_options(
                            &items,
                            &base,
                            width,
                            opts,
                            LayoutDirection::Ltr,
                        ),
                    ),
                ] {
                    let before = p.caret_rect(BytePos(z - 1));
                    let after = p.caret_rect(BytePos(z));
                    if after.origin.y <= p.caret_rect(BytePos(0)).origin.y + 1.0
                        || (before.origin.y - after.origin.y).abs() > 1.0
                    {
                        continue;
                    }
                    checked += 1;
                    let row = (0..p.line_count())
                        .find(|&r| p.line_range(r).contains(&z))
                        .unwrap();
                    let range = p.line_range(row);
                    let left = p
                        .glyph_boxes_for_test(range.start, range.end)
                        .iter()
                        .map(|b| b.0)
                        .fold(f32::INFINITY, f32::min);
                    let stop =
                        left + (((before.origin.x - left).max(0.0) / 40.0).floor() + 1.0) * 40.0;
                    if (after.origin.x - stop).abs() > 0.5 {
                        bad.push(format!("{label} {align:?} {source:?} width={width:.3}: pen={:.3}, after={:.3}, stop={stop:.3}, row_y={:.3}",before.origin.x,after.origin.x,after.origin.y));
                    }
                }
            }
        }
    }
    assert!(
        checked >= 4,
        "precondition: exercise wrapped tabs in both shapers: checked={checked}"
    );
    assert!(
        bad.is_empty(),
        "w5-212: wrapped tab attributed to wrong row:\n{}",
        bad.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=TEXT×TrimRunIndex; kind=ship-gate; mechanism=large cap run after UTF8 Hebrew participates in cap trimming exactly like the same standalone run
#[test]
fn cap_trim_includes_the_large_style_run_after_non_ascii() {
    let e = TextLayoutEngine::new();
    let base = style(13.0);
    let big = ResolvedRunStyle::default().with_size(Some(40.0));
    let items = [
        StyledLayoutItem::text("אבג", ResolvedRunStyle::default()),
        StyledLayoutItem::text("H", big.clone()),
    ];
    let mixed = e.layout_styled_items(&items, &base, f32::INFINITY, LayoutDirection::Ltr);
    let reference = e.layout_styled_items(
        &[StyledLayoutItem::text("H", big)],
        &base,
        f32::INFINITY,
        LayoutDirection::Ltr,
    );
    let band = |p: &openapp_text::LaidOutParagraph| {
        let (top, bottom) = p.text_box_trim_insets();
        p.height() - top - bottom
    };
    eprintln!(
        "mixed band={}, standalone band={}, mixed trim={:?}, reference trim={:?}",
        band(&mixed),
        band(&reference),
        mixed.text_box_trim_insets(),
        reference.text_box_trim_insets()
    );
    assert!(
        (band(&mixed) - band(&reference)).abs() <= 0.1,
        "w5-212: large run after non-ASCII must contribute its cap band; mixed={}, standalone={}",
        band(&mixed),
        band(&reference)
    );
}
