//! **No width is read off the end caret** (card `w5-141`, census group B).
//!
//! `caret_rect(len).origin.x` is where the caret stands after the last
//! character. For left-to-right text that equals the text's width, and eleven
//! readers used it as one — Menu's shortcut column and ten DevTools rows. For
//! right-to-left or mixed text it is not a width: after the card the end caret
//! of "حفظ" stands at the text's LEFT end (the trailing edge of its last
//! character), and even before it an Arabic label measured its right-aligned
//! caret position (286.35 in a 300-px box) instead of its width (25.90).
//!
//! The width is `intrinsic_size().width` — measured equal to the end caret's x
//! on left-to-right text, trailing whitespace included ("Save " 35.80 =
//! 35.80). A source arm (AP#15, source presence) holds that no production site
//! in openapp-widgets or openapp-devtools reads `.origin.x` off a caret at the
//! text's length. A behaviour leg holds the reason on the paragraph itself.
//!
//! RED before the card: the eleven sites.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{BytePos, LaidOutParagraph};

/// Every `caret_rect(<args>)` in `src` (test modules cut off) whose argument
/// names the text's length (`len()` / `text_byte_len()`) and whose result is
/// read as `.origin.x` — `(line, snippet)`.
fn end_caret_widths(src: &str) -> Vec<(usize, String)> {
    let cut = src.find("#[cfg(test)]\nmod tests").unwrap_or(src.len());
    let src = &src[..cut];
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = src[from..].find("caret_rect(") {
        let open = from + i + "caret_rect".len();
        let mut depth = 0usize;
        let mut close = None;
        for (j, c) in src[open..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + j);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else { break };
        let args = &src[open + 1..close];
        let after: String = src[close + 1..]
            .chars()
            .filter(|c| !c.is_whitespace())
            .take(9)
            .collect();
        let line_start = src[..from + i].rfind('\n').map_or(0, |n| n + 1);
        let is_def = src[line_start..from + i].contains("fn ");
        if !is_def
            && (args.contains("len()") || args.contains("text_byte_len()"))
            && after.starts_with(".origin.x")
        {
            let line = src[..from + i].matches('\n').count() + 1;
            out.push((line, src[line_start..close + 1].trim().to_owned()));
        }
        from = close + 1;
    }
    out
}

fn rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).expect("src dir") {
        let p = e.expect("entry").path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=no production site of openapp-widgets or openapp-devtools reads a width as `caret_rect(<the text's length>).origin.x` — the end caret of right-to-left text stands at its left end; the width is `intrinsic_size().width`
#[test]
fn no_production_site_reads_a_width_off_the_end_caret() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut failures = Vec::new();
    for krate in ["openapp-widgets", "openapp-devtools"] {
        let mut files = Vec::new();
        rs_files(&root.join(krate).join("src"), &mut files);
        files.sort();
        let workspace = xtask::walk::workspace_root(&root).expect("width audit workspace");
        let source = root.join(krate).join("src/lib.rs");
        let test_only: std::collections::BTreeSet<_> =
            xtask::feature_test_inventory::test_only_module_sources(&workspace, &source)
                .expect("width audit compiler module graph")
                .into_iter()
                .collect();
        for f in files {
            if test_only.contains(&f.canonicalize().expect("width audit source")) {
                continue;
            }
            let src = std::fs::read_to_string(&f).expect("read");
            for (line, snippet) in end_caret_widths(&src) {
                failures.push(format!(
                    "{krate}/src/{}:{line}  {snippet}",
                    f.strip_prefix(root.join(krate).join("src"))
                        .unwrap()
                        .display()
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-141 B] {} sites read a width off the end caret — right-to-left text ends at its LEFT end; use intrinsic_size().width\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=the width the eleven readers need is intrinsic_size().width: equal to the end caret's x on left-to-right text (trailing space included), and on Arabic the text's ink width while the end caret stands elsewhere
#[test]
fn the_width_of_a_label_is_its_intrinsic_width_not_its_end_caret() {
    let ink = Color::rgba(0, 0, 0, 255);
    let mut failures = Vec::new();
    for text in ["Save", "Save ", "\u{2318}\u{21E7}S"] {
        let p = LaidOutParagraph::from_simple_string(
            text,
            14.0,
            ink,
            openapp_geo::LayoutDirection::Ltr,
        );
        let w = p.intrinsic_size().width;
        let end = p.caret_rect(BytePos(text.len())).origin.x;
        if (w - end).abs() > 0.5 {
            failures.push(format!("{text:?}: intrinsic width {w:.2}, end caret {end:.2} — the replacement must measure the same on left-to-right text"));
        }
    }
    let arabic = "\u{062D}\u{0641}\u{0638}";
    let p =
        LaidOutParagraph::from_simple_string(arabic, 14.0, ink, openapp_geo::LayoutDirection::Ltr);
    let w = p.intrinsic_size().width;
    let boxes = p.glyph_boxes_for_test(0, arabic.len());
    let (l, r) = boxes
        .iter()
        .fold((f32::MAX, f32::MIN), |(l, r), g| (l.min(g.0), r.max(g.2)));
    if (w - (r - l)).abs() > 0.5 {
        failures.push(format!(
            "{arabic:?}: intrinsic width {w:.2}, the ink spans {l:.2}..{r:.2}"
        ));
    }
    assert!(
        failures.is_empty(),
        "[w5-141 B width]\n{}",
        failures.join("\n")
    );
}

/// The right end (origin x + intrinsic width) of the LAST paragraph a
/// one-row Menu draws — its shortcut, right-aligned in the row.
fn shortcut_right_end(key: &str) -> f32 {
    use openapp_platform::{Key, Modifiers, Shortcut};
    let menu = openapp_widgets::Menu::new(vec![openapp_platform_services::MenuItem::item("Save", Some(Shortcut::new(Modifiers::CMD, Key::Character(key.to_owned()))), "u48.fixture.crates.openapp-widgets.tests.behav_30.behav_w5141_no_width_is_read_off_the_end_caret.rs:128", openapp_signals::Event::new())]);
    let mock = crate::common::paint_into_mock(
        &menu,
        openapp_geo::space::Rect::<openapp_geo::space::Committed>::new(0.0, 0.0, 200.0, 40.0),
    );
    mock.calls
        .iter()
        .rev()
        .find_map(|c| match c {
            openapp_paint::test_support::mock::PaintCall::DrawParagraph {
                origin,
                intrinsic_size,
            } => Some(origin.x + intrinsic_size.width),
            _ => None,
        })
        .expect("the shortcut paragraph")
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=Menu's right-aligned shortcut column: a shortcut whose key is an Arabic letter ("⌘ح", a right-to-left paragraph) ends at the same trailing inset as "⌘S" — its width is measured, not read off its end caret
#[test]
fn an_arabic_shortcut_ends_where_a_latin_one_does() {
    crate::common::on_main(|| {
        let latin = shortcut_right_end("S");
        let arabic = shortcut_right_end("\u{062D}");
        assert!(
            (latin - arabic).abs() <= 0.5,
            "[w5-141 B Menu] the shortcut \"⌘ح\" ends at x {arabic:.2}, \"⌘S\" at {latin:.2} — the column is aligned on a width read off the end caret"
        );
    });
}
