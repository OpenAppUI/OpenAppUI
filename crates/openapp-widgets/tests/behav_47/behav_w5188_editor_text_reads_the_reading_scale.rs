//! **w5-188 — editor text is content: all six editors take the system reading
//! scale (`AccessibilityPreferences::text_scale`) once, sized runs included.**
//!
//! TextField, TextArea, RichTextField, RichTextArea, CodeArea and RichDocArea,
//! each the window's only widget, are painted at `text_scale` 1.0 and 1.5. The
//! text's INK — the bounding box of the frame diff between the editor holding
//! its text and the same editor empty, at the same scale — must be 1.5× as wide
//! and ~1.5× as tall at 1.5: the reading scale reached the text the user reads.
//!
//! The rich editors also carry a SIZED run (`font_size` 30 on the whole text):
//! a run's own size is content too, so it scales with the reading scale like
//! the base it overrides.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size};
use openapp_platform::headless::Frame;
use openapp_style::AccessibilityPreferences;
use openapp_text::{
    DocCaret, EditHistory, RichDocModel, RichStyle, SharedRichDocModel, StyledString,
};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{
    code_area, rich_doc_area_shared, rich_text_area, rich_text_field, text_area, text_field,
};
use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 600.0,
    height: 300.0,
};
const TEXT: &str = "Reading scale";
const SCALE: f32 = 1.5;
/// The ink box's edges sit on whole pixels: a pixel of rounding per edge.
const WIDTH_EPS: f32 = 0.04;
const HEIGHT_EPS: f32 = 0.12;
/// A sized run's model size.
const RUN: f32 = 30.0;

/// The case: an editor kind, with or without a sized run over its text.
#[derive(Clone, Copy)]
struct Case {
    name: &'static str,
    kind: usize,
    sized: bool,
}

const CASES: [Case; 9] = [
    Case {
        name: "TextField",
        kind: 0,
        sized: false,
    },
    Case {
        name: "TextArea",
        kind: 1,
        sized: false,
    },
    Case {
        name: "RichTextField",
        kind: 2,
        sized: false,
    },
    Case {
        name: "RichTextArea",
        kind: 3,
        sized: false,
    },
    Case {
        name: "CodeArea",
        kind: 4,
        sized: false,
    },
    Case {
        name: "RichDocArea",
        kind: 5,
        sized: false,
    },
    Case {
        name: "RichTextField (a 30 px run)",
        kind: 2,
        sized: true,
    },
    Case {
        name: "RichTextArea (a 30 px run)",
        kind: 3,
        sized: true,
    },
    Case {
        name: "RichDocArea (a 30 px run)",
        kind: 5,
        sized: true,
    },
];

fn editor(case: Case, filled: bool) -> Box<dyn Widget> {
    let text = if filled { TEXT } else { "" };
    let run = if case.sized {
        RichStyle::plain().with_font_size(Some(RUN))
    } else {
        RichStyle::plain()
    };
    match case.kind {
        0 => Box::new(text_field(EditHistory::new(openapp_text::GapBuffer::from(text))).build()),
        1 => Box::new(text_area(EditHistory::new(openapp_text::GapBuffer::from(text))).build()),
        2 => Box::new(rich_text_field(StyledString::with_text(text, run)).build()),
        3 => Box::new(rich_text_area(StyledString::with_text(text, run)).build()),
        4 => Box::new(code_area(EditHistory::new(openapp_text::GapBuffer::from(
            text,
        )))),
        _ => {
            let mut m = RichDocModel::new();
            let end = m.insert_text(DocCaret::start(), text);
            if case.sized && filled {
                m.set_run_font_size(DocCaret::start(), end, Some(RUN));
            }
            Box::new(rich_doc_area_shared(SharedRichDocModel::new(m)))
        }
    }
}

/// The window with the editor (holding its text or empty) at `scale`.
fn frame(case: Case, filled: bool, scale: f32) -> Frame {
    openapp_text::install_default_text_model_registry_factory();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(editor(case, filled)));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = scale;
    h.env().set_accessibility_prefs(prefs);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.snapshot()
}

/// The text's ink box at `scale`: the frame diff of the editor holding its
/// text vs empty (same scale, same chrome).
fn ink_at(case: Case, scale: f32) -> Option<Rect> {
    frame(case, true, scale)
        .diff(&frame(case, false, scale))
        .bbox_logical()
}

#[test]
fn every_editors_text_takes_the_reading_scale_once() {
    on_main(|| {
        let mut findings = Vec::new();
        for case in CASES {
            let (Some(base), Some(scaled)) = (ink_at(case, 1.0), ink_at(case, SCALE)) else {
                findings.push(format!(
                    "{}: its text painted no ink (the measurement would be vacuous)",
                    case.name
                ));
                continue;
            };
            let (w, h) = (
                scaled.size.width / base.size.width,
                scaled.size.height / base.size.height,
            );
            if (w - SCALE).abs() > WIDTH_EPS || (h - SCALE).abs() > HEIGHT_EPS {
                findings.push(format!(
                    "{}: at text_scale {SCALE} its text's ink is {w:.3}x as wide and {h:.3}x as tall ({:?} -> {:?}) — the reading scale must reach it once",
                    case.name, base.size, scaled.size
                ));
            }
        }
        assert!(
            findings.is_empty(),
            "w5-188 — editor text reads the reading scale:\n  {}",
            findings.join("\n  ")
        );
    });
}

/// Geometry publication is independent evidence from the raster ink box.
fn caret_height_at(case: Case, scale: f32) -> f32 {
    openapp_text::install_default_text_model_registry_factory();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(editor(case, true)));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = scale;
    h.env().set_accessibility_prefs(prefs);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let id = *h.tab_order().first().expect("editor focus stop");
    let window = h.window_id();
    h.app_mut().runtime_mut(window).unwrap().set_focus(Some(id));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.app()
        .runtime(window)
        .unwrap()
        .focused_caret_window_rect_for_test()
        .expect("mounted editor publishes caret geometry")
        .size
        .height
}

#[test]
fn measured_caret_line_height_takes_the_reading_scale_once() {
    on_main(|| {
        for case in CASES {
            let base = caret_height_at(case, 1.0);
            let scaled = caret_height_at(case, SCALE);
            assert!(
                base > 0.0 && (scaled / base - SCALE).abs() < HEIGHT_EPS,
                "{}: measured line height {base} -> {scaled}, expected scale {SCALE}",
                case.name
            );
        }
    });
}

#[test]
fn paged_reading_scale_reflows_text_without_resizing_the_page() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), TEXT);
        let area = rich_doc_area_shared(SharedRichDocModel::new(model)).paged(true);
        let handle = area.handle();
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
            let __w606_mount_size = Size {
                width: 1000.0,
                height: 1200.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let mut prefs = AccessibilityPreferences::default();
        h.env().set_accessibility_prefs(prefs);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let id = *h.tab_order().first().expect("paged editor focus stop");
        let window = h.window_id();
        h.app_mut().runtime_mut(window).unwrap().set_focus(Some(id));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let base_height = h
            .app()
            .runtime(window)
            .unwrap()
            .focused_caret_window_rect_for_test()
            .expect("paged editor publishes caret geometry")
            .size
            .height;
        let page = handle.page_rect(0).expect("first page");
        prefs.text_scale = SCALE;
        h.env().set_accessibility_prefs(prefs);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        // Require the mounted paged text to reflow while its paper remains fixed.
        let scaled_height = h
            .app()
            .runtime(window)
            .unwrap()
            .focused_caret_window_rect_for_test()
            .expect("scaled paged editor publishes caret geometry")
            .size
            .height;
        assert!(
            base_height > 0.0 && (scaled_height / base_height - SCALE).abs() < HEIGHT_EPS,
            "paged text line height {base_height} -> {scaled_height}, expected scale {SCALE}"
        );
        assert_eq!(
            handle.page_rect(0).expect("first page at scale"),
            page,
            "reading scale changes text geometry, never PageSetup geometry"
        );
    });
}
