//! **The stock-label fast path keeps the text's direction** (card `w5-105a`,
//! pair 1).
//!
//! `LaidOutParagraph::from_simple_string` and its weighted / family twins are
//! the fast path every plain widget label is shaped by. `TextStyle`'s contract
//! for `LayoutDirection::Auto` is that the base direction comes from the text
//! (UAX-9 first strong). The fast path set no direction at all, so Skia's
//! default left-to-right base ordered every MIXED right-to-left label wrong:
//! the FindBar counter "٣ من ٧" (3 of 7) read "7 of 3", and "الصف ٣ من ٧"
//! (row 3 of 7) put the 7 at the far right.
//!
//! The legs:
//! - a right-to-left label's characters stand right-to-left in logical order,
//!   each with glyph geometry (Skia positions no glyph of a right-to-left line
//!   laid out inside an infinite width — the fast path's measuring width);
//! - its ink starts at the paragraph's left edge and ends at its intrinsic
//!   width, which is the width today's build measures (neighbours placed by
//!   that width do not move);
//! - a left-to-right label is built exactly as before: every glyph, the size,
//!   and the paint cache key equal a raw Skia paragraph built the old way;
//! - WORK: a right-to-left label is laid out twice (once to measure, once at
//!   its own width), a left-to-right label once.
//!
//! - pair 1b: an ENGINE paragraph laid out at infinite width (every entry that
//!   returns a paragraph; plain and bold) paints right-to-left text and has its
//!   geometry; WORK: relaid only when right-to-left AND infinite.
//!
//! RED before the card: the fast path never sets a direction; the engine at
//! infinite width positions no right-to-left glyph (an invisible label).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![deny(unsafe_code)]

use openapp_paint::{Color, Paragraph as _};
use openapp_text::LaidOutParagraph;
use skia_safe::textlayout::{
    FontCollection, ParagraphBuilder, ParagraphStyle, RectHeightStyle, RectWidthStyle, TextStyle,
};

const SIZE: f32 = 12.0;

fn black() -> Color {
    Color::rgba(0, 0, 0, 255)
}

/// FSI … PDI, as Fluent isolates a placeable.
fn iso(s: &str) -> String {
    format!("\u{2068}{s}\u{2069}")
}

/// The right-to-left labels: (name, text). Every visible character of each
/// is right-to-left or a single digit, so logical order is right-to-left
/// order.
fn rtl_labels() -> Vec<(&'static str, String)> {
    vec![
        (
            "the FindBar counter (Arabic-Indic digits)",
            format!("{} من {}", iso("\u{0663}"), iso("\u{0667}")),
        ),
        (
            "the FindBar counter (Latin digits, `ar`)",
            format!("{} من {}", iso("3"), iso("7")),
        ),
        (
            "the row readout",
            format!("الصف {} من {}", iso("\u{0663}"), iso("\u{0667}")),
        ),
        ("a pure Arabic label", "حفظ التغييرات".to_owned()),
    ]
}

type Build = fn(&str) -> LaidOutParagraph;

fn builders() -> [(&'static str, Build); 3] {
    [
        ("from_simple_string", |t| {
            LaidOutParagraph::from_simple_string(
                t,
                SIZE,
                black(),
                openapp_geo::LayoutDirection::Ltr,
            )
        }),
        ("from_simple_string_weighted", |t| {
            LaidOutParagraph::from_simple_string_weighted(
                t,
                SIZE,
                black(),
                openapp_text::FontWeight::Bold,
                openapp_geo::LayoutDirection::Ltr,
            )
        }),
        ("from_simple_string_in_family", |t| {
            LaidOutParagraph::from_simple_string_in_family(
                t,
                SIZE,
                black(),
                "",
                openapp_geo::LayoutDirection::Ltr,
            )
        }),
    ]
}

/// Every visible character of `text` with the left edge of its glyph box
/// (`None` when the paragraph has no geometry for it).
fn glyph_lefts(p: &LaidOutParagraph, text: &str) -> Vec<(char, Option<f32>)> {
    text.char_indices()
        .filter(|(_, c)| !c.is_whitespace() && !matches!(c, '\u{2066}'..='\u{2069}'))
        .map(|(i, c)| {
            (
                c,
                p.glyph_boxes_for_test(i, i + c.len_utf8())
                    .first()
                    .map(|b| b.0),
            )
        })
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=a right-to-left label shaped by the stock-label fast path (all three constructors) has glyph geometry for every character and stands right-to-left in logical order — the FindBar counter, the row readout, a pure Arabic label
#[test]
fn a_right_to_left_label_reads_right_to_left() {
    let mut failures = Vec::new();
    for (bname, build) in builders() {
        for (lname, text) in rtl_labels() {
            let p = build(&text);
            let lefts = glyph_lefts(&p, &text);
            if let Some((c, _)) = lefts.iter().find(|(_, x)| x.is_none()) {
                failures.push(format!(
                    "{bname}, {lname}: '{c}' has no glyph geometry — {lefts:?}"
                ));
                continue;
            }
            let xs: Vec<f32> = lefts.iter().map(|(_, x)| x.unwrap_or_default()).collect();
            if !xs.windows(2).all(|w| w[0] > w[1]) {
                failures.push(format!(
                    "{bname}, {lname}: the characters do not stand right-to-left in logical order — {lefts:?}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-105a order]\n{}",
        failures.join("\n")
    );
}

/// A raw Skia paragraph built the way the fast path built it before the card:
/// no direction, laid out at infinite width, over the default font manager,
/// in R15's line box (origin/main: every text line gets the normalised 1.2 em
/// box, half-leading centred).
fn raw_old_way(text: &str) -> skia_safe::textlayout::Paragraph {
    let mut fc = FontCollection::new();
    fc.set_default_font_manager(skia_safe::FontMgr::new(), None);
    let mut ts = TextStyle::new();
    ts.set_font_size(SIZE);
    ts.set_height(openapp_text::NORMALISED_LINE_HEIGHT);
    ts.set_height_override(true);
    ts.set_half_leading(true);
    ts.set_color(skia_safe::Color::from_argb(255, 0, 0, 0));
    let mut b = ParagraphBuilder::new(&ParagraphStyle::new(), fc);
    b.push_style(&ts);
    b.add_text(text);
    let mut p = b.build();
    p.layout(f32::INFINITY);
    p
}

/// The legs that compare against [`raw_old_way`] shape over the host font
/// manager, as that build does. Test builds otherwise install the bundled
/// test faces on the first layout (origin/main ldev-04), and the comparison
/// would measure the font swap instead of the direction rule.
#[allow(unsafe_code)]
fn on_the_host_fonts() {
    // SAFETY: nextest is process-per-test — no concurrent env readers, and the
    // variable cannot leak into a sibling test (main's documented escape hatch,
    // conf_bundled_test_font_metrics).
    unsafe { std::env::set_var("OPENAPP_TEST_FONT", "system") };
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=a right-to-left fast-path label's ink starts at the paragraph's left edge and ends at its intrinsic width, and that width equals today's measure — a label placed by its width does not move against its neighbours
#[test]
fn the_ink_starts_where_the_box_starts() {
    on_the_host_fonts();
    let mut failures = Vec::new();
    for (lname, text) in rtl_labels() {
        let p = LaidOutParagraph::from_simple_string(
            &text,
            SIZE,
            black(),
            openapp_geo::LayoutDirection::Ltr,
        );
        let width = p.intrinsic_size().width;
        let boxes = p.glyph_boxes_for_test(0, text.len());
        let (left, right) = boxes
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, r), b| (l.min(b.0), r.max(b.2)));
        if boxes.is_empty() {
            failures.push(format!("{lname}: no ink at all"));
            continue;
        }
        if left.abs() > 0.01 {
            failures.push(format!(
                "{lname}: the ink starts at x {left}, not at the paragraph's left edge"
            ));
        }
        if right > width + 0.01 {
            failures.push(format!(
                "{lname}: the ink ends at x {right}, past the intrinsic width {width}"
            ));
        }
        let before = raw_old_way(&text).max_intrinsic_width();
        if (width - before).abs() > 0.01 {
            failures.push(format!(
                "{lname}: the intrinsic width is {width}, today's build measures {before}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-105a ink edge]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=a left-to-right fast-path label (Latin, Latin with numbers, a text with no strong character) is built exactly as before the card — every glyph box, the size and the paint cache key equal a raw Skia paragraph built the old way
#[test]
fn a_left_to_right_label_is_built_as_before() {
    on_the_host_fonts();
    let mut failures = Vec::new();
    for text in ["Save changes", "Row 3 of 1,234", "Find — 12:30", "12:30"] {
        let p = LaidOutParagraph::from_simple_string(
            text,
            SIZE,
            black(),
            openapp_geo::LayoutDirection::Ltr,
        );
        let raw = raw_old_way(text);
        for (i, c) in text.char_indices() {
            let got: Vec<(f32, f32, f32, f32)> = p.glyph_boxes_for_test(i, i + c.len_utf8());
            let u = text[..i].encode_utf16().count();
            let want: Vec<(f32, f32, f32, f32)> = raw
                .get_rects_for_range(
                    u..u + c.len_utf16(),
                    RectHeightStyle::Tight,
                    RectWidthStyle::Tight,
                )
                .iter()
                .map(|b| (b.rect.left, b.rect.top, b.rect.right, b.rect.bottom))
                .collect();
            if got != want {
                failures.push(format!(
                    "{text:?} '{c}': glyph box {got:?}, the old build {want:?}"
                ));
            }
        }
        let size = p.intrinsic_size();
        if size.width != raw.max_intrinsic_width() || size.height != raw.height() {
            failures.push(format!(
                "{text:?}: size {size:?}, the old build {} × {}",
                raw.max_intrinsic_width(),
                raw.height()
            ));
        }
        let key = openapp_text::ShapingKey::new(
            &openapp_text::TextStyle::plain(SIZE, Color::rgba(0, 0, 0, 255)),
            &openapp_text::ParagraphOptions::default(),
            openapp_geo::LayoutDirection::Ltr,
        )
        .paint_cache_key(text, f32::INFINITY);
        if p.cache_key() != Some(key.clone()) {
            failures.push(format!(
                "{text:?}: paint cache key {:?}, the old build {key:?}",
                p.cache_key()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-105a latin as before]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=WORK, not time — a right-to-left fast-path label is laid out a second time at its own width exactly once per build (all three constructors); a left-to-right label never
#[test]
fn only_a_right_to_left_label_is_laid_out_twice() {
    let _ = LaidOutParagraph::take_right_to_left_relayouts_for_test();
    for (_, build) in builders() {
        for text in ["Save changes", "Row 3 of 1,234", "12:30"] {
            let _ = build(text);
        }
    }
    let latin = LaidOutParagraph::take_right_to_left_relayouts_for_test();
    let mut builds = 0;
    for (_, build) in builders() {
        for (_, text) in rtl_labels() {
            let _ = build(&text);
            builds += 1;
        }
    }
    let rtl = LaidOutParagraph::take_right_to_left_relayouts_for_test();
    assert_eq!(
        (latin, rtl),
        (0, builds),
        "[w5-105a work] second layouts: {latin} for 9 left-to-right builds (want 0), {rtl} for {builds} right-to-left builds (want one each)"
    );
}

// ── Pair 1b: the engine at infinite width ────────────────────────────────────
//
// The engine (`TextLayoutEngine`) resolves `LayoutDirection::Auto` from the text
// and lays out at the caller's width. At an infinite width — a widget label
// whose cascade is not plain (a letter spacing, a decoration, a family) goes
// there — a right-to-left paragraph got NO glyph positions and painted NO ink:
// the label was invisible. The same rule as the fast path applies, in the same
// one place.

type EngineBuild = fn(&str, bool, f32) -> LaidOutParagraph;

fn engine_style(bold: bool) -> openapp_text::TextStyle {
    let mut style = openapp_text::TextStyle::plain(SIZE, black());
    if bold {
        style.weight = openapp_text::FontWeight::Bold;
    }
    style
}

fn engine_builders() -> [(&'static str, EngineBuild); 4] {
    [
        ("layout", |t, bold, w| {
            openapp_text::TextLayoutEngine::new().layout(
                t,
                &engine_style(bold),
                w,
                openapp_geo::LayoutDirection::Ltr,
            )
        }),
        (
            "layout_with_paragraph_options (a tab stop)",
            |t, bold, w| {
                let text = format!("{t}\t{t}");
                openapp_text::TextLayoutEngine::new().layout_with_paragraph_options(
                    &text,
                    &engine_style(bold),
                    w,
                    openapp_text::ParagraphOptions::default().with_tab_width(Some(48.0)),
                    openapp_geo::LayoutDirection::Ltr,
                )
            },
        ),
        ("layout_styled_items", |t, bold, w| {
            openapp_text::TextLayoutEngine::new().layout_styled_items(
                &[openapp_text::StyledLayoutItem::text(
                    t.to_owned(),
                    openapp_text::ResolvedRunStyle::default(),
                )],
                &engine_style(bold),
                w,
                openapp_geo::LayoutDirection::Ltr,
            )
        }),
        ("layout_styled_items (a tab stop)", |t, bold, w| {
            openapp_text::TextLayoutEngine::new().layout_styled_items_with_options(
                &[openapp_text::StyledLayoutItem::text(
                    format!("{t}\t{t}"),
                    openapp_text::ResolvedRunStyle::default(),
                )],
                &engine_style(bold),
                w,
                openapp_text::ParagraphOptions::default().with_tab_width(Some(48.0)),
                openapp_geo::LayoutDirection::Ltr,
            )
        }),
    ]
}

/// Ink pixels the paragraph paints on a white raster at (4, 4).
fn ink_pixels(p: &LaidOutParagraph) -> usize {
    use openapp_paint::Painter as _;
    let (w, h) = (640, 48);
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("raster surface");
    surface.canvas().clear(skia_safe::Color::WHITE);
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    painter.draw_paragraph(
        p,
        openapp_geo::space::Point::<openapp_geo::space::Committed>::new(4.0, 4.0),
    );
    let mut surface = openapp_paint::test_support::drain_test_painter(painter)
        .expect("test painter yields its surface");
    let image = surface.image_snapshot();
    let pixels = image.peek_pixels().expect("raster pixels");
    let bytes = pixels.bytes().expect("pixel bytes");
    bytes
        .chunks_exact(4)
        .filter(|px| px[0] < 160 || px[1] < 160 || px[2] < 160)
        .count()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=a right-to-left engine paragraph laid out at infinite width (layout, a tab stop, styled items with and without a tab; plain and bold) paints ink and has glyph geometry standing right-to-left — it was invisible
#[test]
fn an_engine_paragraph_at_infinite_width_is_painted() {
    let mut failures = Vec::new();
    for (bname, build) in engine_builders() {
        for bold in [false, true] {
            for (lname, text) in rtl_labels() {
                let p = build(&text, bold, f32::INFINITY);
                let ink = ink_pixels(&p);
                if ink == 0 {
                    failures.push(format!("{bname}, bold {bold}, {lname}: paints no ink"));
                }
                let lefts = glyph_lefts(&p, &text);
                if let Some((c, _)) = lefts.iter().find(|(_, x)| x.is_none()) {
                    failures.push(format!(
                        "{bname}, bold {bold}, {lname}: '{c}' has no glyph geometry"
                    ));
                    continue;
                }
                let xs: Vec<f32> = lefts.iter().map(|(_, x)| x.unwrap_or_default()).collect();
                if !xs.windows(2).all(|w| w[0] > w[1]) {
                    failures.push(format!("{bname}, bold {bold}, {lname}: not right-to-left in logical order — {lefts:?}"));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-105a engine at infinite width]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=WORK — an engine paragraph is laid out a second time only when its base is right-to-left AND its width is infinite: once per such build; never at a finite width; never for Latin
#[test]
fn an_engine_paragraph_is_relaid_only_when_right_to_left_at_infinite_width() {
    let counter = format!("{} من {}", iso("\u{0663}"), iso("\u{0667}"));
    let mut got = Vec::new();
    for (bname, build) in engine_builders() {
        let _ = LaidOutParagraph::take_right_to_left_relayouts_for_test();
        let _ = build(&counter, false, f32::INFINITY);
        let rtl_infinite = LaidOutParagraph::take_right_to_left_relayouts_for_test();
        let _ = build(&counter, false, 300.0);
        let rtl_finite = LaidOutParagraph::take_right_to_left_relayouts_for_test();
        let _ = build("Save changes", false, f32::INFINITY);
        let latin = LaidOutParagraph::take_right_to_left_relayouts_for_test();
        got.push((bname, rtl_infinite, rtl_finite, latin));
    }
    assert!(
        got.iter().all(|&(_, a, b, c)| (a, b, c) == (1, 0, 0)),
        "[w5-105a engine work] (entry, second layouts: RTL at ∞, RTL at 300 px, Latin at ∞) = {got:?}; want (1, 0, 0) each"
    );
}

// ── The source arm: no paragraph bypasses the rule ───────────────────────────

// Follow actual module declarations and cfg(test) boundaries. A production
// module is never exempted merely because its filename resembles a test.
#[path = "rtl_source_guard.rs"]
mod rtl_source_guard;

/// Every shipping-reachable native layout caller, including the indent API.
fn skia_layout_callers() -> std::collections::BTreeMap<(String, String), rtl_source_guard::Calls> {
    rtl_source_guard::callers(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"))
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=every openapp-text function that calls Skia's Paragraph::layout either returns a paragraph and settles it through settle_right_to_left, or is a named measuring probe that returns a width; closed both ways; no crate outside openapp-text builds a Skia paragraph
#[test]
fn no_paragraph_bypasses_the_right_to_left_rule() {
    // (file, function): why it may lay out without settling.
    let measuring: &[(&str, &str, &str)] = &[
        (
            "layout.rs",
            "measure_intrinsic_max_width",
            "returns the max-intrinsic width",
        ),
        (
            "layout.rs",
            "measure_unwrapped_advance",
            "returns an advance",
        ),
        (
            "layout.rs",
            "measure_styled_unwrapped_advance",
            "returns an advance",
        ),
        (
            "layout.rs",
            "tab_gap_placeholder_height",
            "returns a placeholder height",
        ),
        (
            "layout.rs",
            "css_min_content_width",
            "returns the min-content width",
        ),
        (
            "layout.rs",
            "styled_min_content_width",
            "returns the min-content width",
        ),
        (
            "layout.rs",
            "iterate_wrapped_tab_gaps",
            "re-lays at the caller's width; the caller settles after it",
        ),
        (
            "paragraph.rs",
            "settle_right_to_left_with_indent",
            "the rule itself, including zero indentation",
        ),
        (
            "doc_layout.rs",
            "natural_line_ratio",
            "calls an engine entry (settled there) for a Latin probe",
        ),
    ];
    let callers = skia_layout_callers();
    let mut findings = Vec::new();
    for ((file, func), body) in &callers {
        if !body.lays_out {
            continue;
        }
        let named = measuring.iter().any(|(f, n, _)| f == file && n == func);
        let delegated = body.engine_layout
            && !body.native_layout
            && rtl_source_guard::engine_settles(&callers, "layout");
        if !named && !body.settles && !delegated {
            findings.push(format!(
                "{file} {func}: lays a Skia paragraph out and neither settles it (settle_right_to_left or settle_right_to_left_with_indent) nor is a named measuring probe"
            ));
        }
    }
    for (file, func, why) in measuring {
        if !callers.contains_key(&(file.to_string(), func.to_string())) {
            findings.push(format!(
                "{file} {func} ({why}): on the roster but lays nothing out — remove it"
            ));
        }
    }
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .to_path_buf();
    for entry in std::fs::read_dir(&crates).expect("read crates").flatten() {
        let src = entry.path().join("src");
        if entry.file_name() == "openapp-text" || !src.is_dir() {
            continue;
        }
        let mut stack = vec![src];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).expect("read dir").flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let text = std::fs::read_to_string(&p).expect("read");
                    let lexed = openapp_test_source::walk::lex(&text)
                        .expect("source-presence input must lex");
                    let code: String = lexed
                        .without_comments()
                        .lines()
                        .collect::<Vec<_>>()
                        .join("\n");
                    if code.contains("textlayout::ParagraphBuilder")
                        || code.contains("textlayout::{")
                    {
                        findings.push(format!(
                            "{}: builds a Skia paragraph outside openapp-text",
                            p.display()
                        ));
                    }
                }
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-105a source arm]\n{}",
        findings.join("\n")
    );
}
