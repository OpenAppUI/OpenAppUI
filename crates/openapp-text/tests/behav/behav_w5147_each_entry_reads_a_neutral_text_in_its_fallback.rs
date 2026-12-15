//! **Each engine entry reads a neutral text in its fallback direction** (card
//! `w5-147`, behaviour legs; the source arm is
//! `behav_w5147_the_engine_takes_its_fallback_direction`).
//!
//! A text with no strong character ("1 – 2", "12:30 – 13:45") laid out with an
//! `Auto` style stands in the entry's `fallback`: right to left under `Rtl`,
//! left to right under `Ltr`. A strong character wins over the fallback, and
//! an explicit style direction wins over both. One leg per public
//! `TextLayoutEngine::layout*` entry, read back through the built paragraph's
//! glyph boxes.
//!
//! The guard leg (`a_measured_size_does_not_depend_on_the_fallback`) holds the
//! invariant `openapp-widgets`' `typography::MEASURE_FALLBACK` rests on: the
//! places that measure a text without a window (a size, its trim insets) pass
//! a fixed `Ltr`, which is sound only while a paragraph's SIZE and its
//! (top, bottom) TRIM INSETS do not depend on its base direction. Checked per
//! measuring entry the widgets use, on neutral and mixed texts, unbounded and
//! wrapped.
//!
//! AP#18: `resolve_direction` ignoring its fallback (`Auto` → first strong,
//! else `Ltr`) re-REDs the `Rtl` rows of every entry leg.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::any::Any;
use std::rc::Rc;

use openapp_geo::LayoutDirection;
use openapp_geo::Size;
use openapp_paint::{Color, Paragraph as _};
use openapp_text::{
    LaidOutParagraph, ObjectId, ObjectMeasureCache, ObjectMeasureCtx, ParagraphOptions, RichStyle,
    ShapedRunStyle as _, StyledLayoutItem, StyledString, TextLayoutEngine, TextStyle,
};

const SIZE: f32 = 14.0;

fn style(direction: LayoutDirection) -> TextStyle {
    let mut s = TextStyle::plain(SIZE, Color::rgba(0, 0, 0, 255));
    s.direction = direction;
    s
}

fn items_of(text: &str) -> Vec<StyledLayoutItem> {
    vec![StyledLayoutItem::text(
        text.to_owned(),
        RichStyle::default().resolve(),
    )]
}

fn no_object(_id: ObjectId, _payload: &Rc<dyn Any>, _ctx: &ObjectMeasureCtx) -> Size {
    Size {
        width: 0.0,
        height: 0.0,
    }
}

/// `text` laid out by the public entry `entry` with `style` at `width` and
/// `fallback`.
fn laid_out(
    entry: &str,
    text: &str,
    style: &TextStyle,
    width: f32,
    fallback: LayoutDirection,
) -> LaidOutParagraph {
    let eng = TextLayoutEngine::new();
    let opts = ParagraphOptions::default();
    let model = StyledString::with_text(text, RichStyle::default());
    match entry {
        "layout" => eng.layout(text, style, width, fallback),
        "layout_with_paragraph_options" => {
            eng.layout_with_paragraph_options(text, style, width, opts, fallback)
        }
        "layout_styled" => eng.layout_styled(&model, style, width, fallback),
        "layout_styled_with_options" => {
            eng.layout_styled_with_options(&model, style, width, opts, fallback)
        }
        "layout_styled_with_objects" => eng
            .layout_styled_with_objects(
                &model,
                &[],
                style,
                width,
                opts,
                &mut ObjectMeasureCache::new(),
                no_object,
                fallback,
            )
            .into_paragraph(),
        "layout_styled_items" => eng.layout_styled_items(&items_of(text), style, width, fallback),
        "layout_styled_items_with_options" => {
            eng.layout_styled_items_with_options(&items_of(text), style, width, opts, fallback)
        }
        other => panic!("no entry {other}"),
    }
}

/// The (left, right) extent of each whitespace-separated item of `text`, in
/// logical order.
fn items(p: &LaidOutParagraph, text: &str) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                out.push(
                    p.glyph_boxes_for_test(s, i)
                        .iter()
                        .fold((f32::MAX, f32::MIN), |(l, r), b| (l.min(b.0), r.max(b.2))),
                );
                start = None;
            }
            _ => {}
        }
    }
    out
}

fn reads(p: &LaidOutParagraph, text: &str) -> &'static str {
    let it = items(p, text);
    if it.len() >= 2 && it.windows(2).all(|w| w[0].0 >= w[1].1 - 0.5) {
        "right-to-left"
    } else if it.len() >= 2 && it.windows(2).all(|w| w[1].0 >= w[0].1 - 0.5) {
        "left-to-right"
    } else {
        "neither"
    }
}

const ARABIC: &str = "\u{062D}\u{0641}\u{0638} \u{0627}\u{0644}\u{062A}\u{063A}\u{064A}\u{064A}\u{0631}\u{0627}\u{062A}";

/// The rows every entry leg reads: (text, style direction, fallback, want).
fn rows() -> [(&'static str, LayoutDirection, LayoutDirection, &'static str); 8] {
    [
        // A neutral text takes the fallback.
        (
            "1 \u{2013} 2",
            LayoutDirection::Auto,
            LayoutDirection::Rtl,
            "right-to-left",
        ),
        (
            "1 \u{2013} 2",
            LayoutDirection::Auto,
            LayoutDirection::Ltr,
            "left-to-right",
        ),
        (
            "12:30 \u{2013} 13:45",
            LayoutDirection::Auto,
            LayoutDirection::Rtl,
            "right-to-left",
        ),
        (
            "12:30 \u{2013} 13:45",
            LayoutDirection::Auto,
            LayoutDirection::Ltr,
            "left-to-right",
        ),
        // A strong character wins over the fallback.
        (
            ARABIC,
            LayoutDirection::Auto,
            LayoutDirection::Ltr,
            "right-to-left",
        ),
        (
            "Save changes",
            LayoutDirection::Auto,
            LayoutDirection::Rtl,
            "left-to-right",
        ),
        // An explicit style direction wins over both.
        (
            "1 \u{2013} 2",
            LayoutDirection::Ltr,
            LayoutDirection::Rtl,
            "left-to-right",
        ),
        (
            "1 \u{2013} 2",
            LayoutDirection::Rtl,
            LayoutDirection::Ltr,
            "right-to-left",
        ),
    ]
}

fn entry_leg(entry: &str) {
    let mut failures = Vec::new();
    for (text, direction, fallback, want) in rows() {
        let p = laid_out(entry, text, &style(direction), f32::INFINITY, fallback);
        let got = reads(&p, text);
        if got != want {
            failures.push(format!(
                "{entry}({text:?}, style {direction:?}, fallback {fallback:?}) reads {got}, want {want} — items {:?}",
                items(&p, text)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-147 {entry}]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=TextLayoutEngine::layout reads an Auto-styled neutral text in its fallback's direction, a strong character over the fallback, an explicit style direction over both
#[test]
fn layout_reads_a_neutral_text_in_its_fallback() {
    entry_leg("layout");
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=TextLayoutEngine::layout_with_paragraph_options reads an Auto-styled neutral text in its fallback's direction, a strong character over the fallback, an explicit style direction over both
#[test]
fn layout_with_paragraph_options_reads_a_neutral_text_in_its_fallback() {
    entry_leg("layout_with_paragraph_options");
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=TextLayoutEngine::layout_styled reads an Auto-styled neutral text in its fallback's direction, a strong character over the fallback, an explicit style direction over both
#[test]
fn layout_styled_reads_a_neutral_text_in_its_fallback() {
    entry_leg("layout_styled");
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=TextLayoutEngine::layout_styled_with_options reads an Auto-styled neutral text in its fallback's direction, a strong character over the fallback, an explicit style direction over both
#[test]
fn layout_styled_with_options_reads_a_neutral_text_in_its_fallback() {
    entry_leg("layout_styled_with_options");
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=TextLayoutEngine::layout_styled_with_objects reads an Auto-styled neutral text in its fallback's direction, a strong character over the fallback, an explicit style direction over both
#[test]
fn layout_styled_with_objects_reads_a_neutral_text_in_its_fallback() {
    entry_leg("layout_styled_with_objects");
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=TextLayoutEngine::layout_styled_items reads an Auto-styled neutral text in its fallback's direction, a strong character over the fallback, an explicit style direction over both
#[test]
fn layout_styled_items_reads_a_neutral_text_in_its_fallback() {
    entry_leg("layout_styled_items");
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=TextLayoutEngine::layout_styled_items_with_options reads an Auto-styled neutral text in its fallback's direction, a strong character over the fallback, an explicit style direction over both
#[test]
fn layout_styled_items_with_options_reads_a_neutral_text_in_its_fallback() {
    entry_leg("layout_styled_items_with_options");
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=guard for openapp-widgets' MEASURE_FALLBACK (a fixed Ltr where a text is measured without a window): per measuring entry the widgets use (layout_with_paragraph_options — the measure memo and the trim insets; layout_styled_items_with_options — the styled measure; the from_simple_string fast path — a label's size), a paragraph's intrinsic size and its (top, bottom) text-box trim insets are equal under the Ltr and the Rtl fallback, on neutral and mixed texts, unbounded and wrapped
#[test]
fn a_measured_size_does_not_depend_on_the_fallback() {
    let texts = [
        "1 \u{2013} 2",
        "12:30 \u{2013} 13:45",
        "Price: 12 \u{0634}\u{064A}\u{0643}\u{0644} today",
        "\u{05E9}\u{05DC}\u{05D5}\u{05DD} 123 world (draft)",
        "3 files \u{2014} \u{062D}\u{0641}\u{0638} \u{0627}\u{0644}\u{062A}\u{063A}\u{064A}\u{064A}\u{0631}\u{0627}\u{062A} \u{2014} 2 left",
    ];
    let ink = Color::rgba(0, 0, 0, 255);
    let measured = |entry: &str, text: &str, width: f32, fallback: LayoutDirection| {
        let p = match entry {
            "from_simple_string" => LaidOutParagraph::from_simple_string(text, SIZE, ink, fallback),
            _ => laid_out(entry, text, &style(LayoutDirection::Auto), width, fallback),
        };
        (p.intrinsic_size(), p.text_box_trim_insets())
    };
    let mut failures = Vec::new();
    for entry in [
        "layout_with_paragraph_options",
        "layout_styled_items_with_options",
        "from_simple_string",
    ] {
        for width in [f32::INFINITY, 90.0] {
            if entry == "from_simple_string" && width.is_finite() {
                continue; // the fast path is single-line, unbounded
            }
            for text in texts {
                let (ltr_size, ltr_trim) = measured(entry, text, width, LayoutDirection::Ltr);
                let (rtl_size, rtl_trim) = measured(entry, text, width, LayoutDirection::Rtl);
                let near = |a: f32, b: f32| (a - b).abs() <= 0.01;
                // Not vacuous: (0, 0) is the no-trim answer, equal under any
                // fallback.
                if ltr_trim == (0.0, 0.0) {
                    failures.push(format!(
                        "{entry}({text:?}, width {width}): no trim insets to compare"
                    ));
                }
                if !(near(ltr_size.width, rtl_size.width) && near(ltr_size.height, rtl_size.height))
                {
                    failures.push(format!("{entry}({text:?}, width {width}): size {ltr_size:?} under Ltr, {rtl_size:?} under Rtl"));
                }
                if !(near(ltr_trim.0, rtl_trim.0) && near(ltr_trim.1, rtl_trim.1)) {
                    failures.push(format!(
                        "{entry}({text:?}, width {width}): trim insets {ltr_trim:?} under Ltr, {rtl_trim:?} under Rtl"
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-147 guard] a measured size depends on the fallback — MEASURE_FALLBACK's fixed Ltr is unsound there\n{}",
        failures.join("\n")
    );
}
