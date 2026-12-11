//! **w6-04a2b — one caret rule over the six editors: a caret is painted iff
//! the editor has the focus (empty or not), and it is the theme's
//! `caret_width` wide.**
//!
//! The roster: TextField, TextArea, RichTextField, RichTextArea, CodeArea and
//! RichDocArea, each the window's only editor, × empty / non-empty × focused /
//! not. What the editor painted for its caret is isolated by painting the
//! same state twice — the caret's blink `visible` on, then off (read through
//! the runtime's one `CaretView` of the editor) — and diffing the frames: the
//! diff IS the caret bar, and nothing else moves.
//!
//! - **Rule (G2):** the diff is non-empty ⇔ the editor is focused.
//! - **Width (G3):** a painted caret is `caret_width` logical px wide — `1.0`
//!   at the stock theme, and `3.0` under a theme that declares 3.0 (the width
//!   is the theme's, not a constant) — at scale 1 and 2. The width is the
//!   bar's INK COVERAGE across a row (the row's summed frame delta over a fully
//!   covered pixel's delta), not its pixel bbox: a bar at a fractional x
//!   anti-aliases over one more pixel at the same width.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::{Frame, HeadlessHarness};
use openapp_platform::WindowId;
use openapp_style::ThemeSpec;
use openapp_text::{
    DocCaret, EditHistory, RichDocModel, RichStyle, SharedRichDocModel, StyledString,
};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{
    code_area, rich_doc_area_shared, rich_text_area, rich_text_field, text_area, text_field,
    with_theme,
};
use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 360.0,
    height: 120.0,
};

/// Leading spaces: the caret sits at the text's start (the push editors' caret
/// starts there and is not moved), and a space paints no ink under the bar.
const TEXT: &str = "   typo";

const EDITORS: [&str; 6] = [
    "TextField",
    "TextArea",
    "RichTextField",
    "RichTextArea",
    "CodeArea",
    "RichDocArea",
];

fn editor(kind: usize, empty: bool) -> Box<dyn Widget> {
    let text = if empty { "" } else { TEXT };
    match kind {
        0 => Box::new(text_field(EditHistory::new(openapp_text::GapBuffer::from(text))).build()),
        1 => Box::new(text_area(EditHistory::new(openapp_text::GapBuffer::from(text))).build()),
        2 => Box::new(rich_text_field(StyledString::with_text(text, RichStyle::plain())).build()),
        3 => Box::new(rich_text_area(StyledString::with_text(text, RichStyle::plain())).build()),
        4 => Box::new(code_area(EditHistory::new(openapp_text::GapBuffer::from(
            text,
        )))),
        _ => {
            let mut m = RichDocModel::new();
            if !empty {
                m.insert_text(DocCaret::start(), text);
            }
            Box::new(rich_doc_area_shared(SharedRichDocModel::new(m)))
        }
    }
}

/// The frames of `kind` in the given state with the caret's blink `visible`
/// on and off — their diff is exactly the painted caret bar. `caret_width`
/// declares the theme's width through a scoped theme (`None`: the stock).
fn caret_frames(
    kind: usize,
    empty: bool,
    focused: bool,
    scale: f32,
    caret_width: Option<f32>,
) -> (Frame, Frame) {
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || match caret_width {
        None => WidgetApp::root(editor(kind, empty)),
        Some(width) => WidgetApp::root(with_theme(
            ThemeSpec::light().with_caret_width(width),
            editor(kind, empty),
        )),
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        let __w606_mount_scale = scale;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let id: WidgetId = *h
        .tab_order()
        .first()
        .unwrap_or_else(|| panic!("{}: nothing focusable", EDITORS[kind]));
    if focused {
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .set_focus(Some(id));
    }
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let visible = |h: &HeadlessHarness<WidgetApp>| {
        h.app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .arena()
            .caret_view_for(id, |v| v.visible_writer_for_test())
            .unwrap_or_else(|| panic!("{}: mounts no caret view", EDITORS[kind]))
    };
    // The caret's paint reads its blink untracked (the runtime damages only
    // the sliver on a blink tick), so each state repaints the whole window.
    let repaint = |h: &mut HeadlessHarness<WidgetApp>| {
        h.app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .mark_window_paint_dirty_for_test();
        h.faults().force_full_clear_next();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    visible(&h)(true);
    repaint(&mut h);
    let on: Frame = h.snapshot();
    visible(&h)(false);
    repaint(&mut h);
    let off: Frame = h.snapshot();
    (on, off)
}

/// The per-pixel delta (largest channel) between the two frames.
fn delta(on: &Frame, off: &Frame, x: u32, y: u32) -> u32 {
    let (a, b) = (on.pixel(x, y), off.pixel(x, y));
    (0..3)
        .map(|c| (i32::from(a[c]) - i32::from(b[c])).unsigned_abs())
        .max()
        .unwrap_or(0)
}

/// The rows the bar covers and, per row, its summed delta and its largest
/// single-pixel delta.
fn bar_rows(on: &Frame, off: &Frame) -> Vec<(u32, u32)> {
    (0..on.height())
        .map(|y| {
            let row: Vec<u32> = (0..on.width()).map(|x| delta(on, off, x, y)).collect();
            (
                row.iter().sum::<u32>(),
                row.iter().copied().max().unwrap_or(0),
            )
        })
        .filter(|&(sum, _)| sum > 0)
        .collect()
}

/// How many changed pixels the caret's diff has.
fn changed(on: &Frame, off: &Frame) -> usize {
    on.diff(off).changed_pixels()
}

/// The bar's painted width in PHYSICAL px: the median row's summed delta over
/// `full` — a fully covered pixel's delta.
fn coverage_width(on: &Frame, off: &Frame, full: u32) -> f32 {
    let mut widths: Vec<f32> = bar_rows(on, off)
        .iter()
        .map(|&(sum, _)| sum as f32 / full as f32)
        .collect();
    if widths.is_empty() {
        return 0.0;
    }
    widths.sort_by(f32::total_cmp);
    widths[widths.len() / 2]
}

#[test]
fn a_caret_is_painted_iff_the_editor_has_the_focus() {
    on_main(|| {
        let mut findings = Vec::new();
        for (kind, name) in EDITORS.iter().enumerate() {
            for empty in [false, true] {
                for focused in [true, false] {
                    let (on, off) = caret_frames(kind, empty, focused, 1.0, None);
                    let changed = changed(&on, &off);
                    let painted = changed > 0;
                    if painted != focused {
                        findings.push(format!(
                            "{name} ({}, {}): caret {} ({changed} px) — a caret is painted iff the editor is focused",
                            if empty { "empty" } else { "non-empty" },
                            if focused { "focused" } else { "unfocused" },
                            if painted { "PAINTED" } else { "NOT painted" },
                        ));
                    }
                }
            }
        }
        assert!(
            findings.is_empty(),
            "w6-04a2b G2 — one caret rule:\n  {}",
            findings.join("\n  ")
        );
    });
}

#[test]
fn every_editors_caret_is_the_themes_caret_width_at_1x_and_2x() {
    on_main(|| {
        // The ruled stock value (G3: one theme metric `caret_width` = 1.0), and
        // a declared 3.0 — a bar that wide fully covers at least one pixel per
        // row, which calibrates a fully covered pixel's delta.
        let stock = 1.0f32;
        let declared = 3.0f32;
        let mut findings = Vec::new();
        for (kind, name) in EDITORS.iter().enumerate() {
            for scale in [1.0f32, 2.0] {
                let (wide_on, wide_off) = caret_frames(kind, false, true, scale, Some(declared));
                let full = bar_rows(&wide_on, &wide_off)
                    .iter()
                    .map(|&(_, max)| max)
                    .max()
                    .unwrap_or(0);
                if full == 0 {
                    findings.push(format!("{name} at {scale}x: no caret painted under a theme declaring caret_width {declared}"));
                    continue;
                }
                let (on, off) = caret_frames(kind, false, true, scale, None);
                for (want, (on, off)) in [(stock, (&on, &off)), (declared, (&wide_on, &wide_off))] {
                    let width = coverage_width(on, off, full) / scale;
                    if (width - want).abs() > 0.15 {
                        findings.push(format!(
                            "{name} at {scale}x: caret {width:.2} logical px wide (ink coverage) — the theme declares caret_width {want}",
                        ));
                    }
                }
            }
        }
        assert!(
            findings.is_empty(),
            "w6-04a2b G3 — one caret width, the theme's:\n  {}",
            findings.join("\n  ")
        );
    });
}
