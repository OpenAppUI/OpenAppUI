//! **A soft-wrapped paragraph reads as its painted rows** (card `w5-165`).
//!
//! The platform text-view model, read through the REAL `accesskit_consumer`
//! exactly as the macOS adapter reads it (`accesskit_macos::node::frame_for_range`
//! = the union of `Range::bounding_boxes()`; `Node::text_position_at_point`;
//! `Node::line_range_from_index`): a line is the runs chained by
//! `previous_on_line` / `next_on_line` — VoiceOver's "read line" reads ONE
//! painted row — and a paragraph ends at a run whose value ends with `'\n'`.
//! A soft-wrapped row is therefore its own line, and the paragraph runs on to
//! the hard break.
//!
//! Per wrapping surface (TextArea, RichTextArea, RichDocArea, one RichDocArea
//! cell edit) × {Latin, Arabic, mixed}, plus non-wrapping controls:
//!
//! 1. **Rows.** The consumer's lines spell the text, each lies on ONE painted
//!    row (every character's frame on the line shares its top), a wrapped
//!    paragraph has more than one, and only a model line's end is a paragraph
//!    end.
//! 2. **Frames.** Every character's `frameForRange` is a real box, and — where
//!    the widget's caret answers a click — a click in its leading / trailing
//!    quarter lands before / after it (the w5-141 glyph-half hit test). A byte
//!    at a run start inside a paragraph (a direction change, a soft wrap) has
//!    TWO visual carets (card `w5-141b`'s affinity), so a click on its edge is
//!    not an oracle and is skipped.
//! 3. **Hit.** The consumer's hit test at a frame's centre answers it.
//! 4. **Round trip.** An AT selection from row 1 into row 2, routed as the
//!    runtime routes it, selects the right bytes.
//! 5. **Re-wrap.** After a resize that re-wraps, the published rows follow and
//!    the round trip still lands.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::any::Any;
use std::time::Duration;

use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{DocCaret, EditHistory, RichDocModel, RichStyle, StyledString};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{
    code_area, column, rich_doc_area_shared, rich_text_area, text_area, RichDocArea,
};

type Model = EditHistory<openapp_text::GapBuffer>;
type H = HeadlessHarness<WidgetApp>;

const LATIN: &str = "The quick brown fox jumps over the lazy dog again and again";
const ARABIC: &str = "الثعلب البني السريع يقفز فوق الكلب الكسول مرة بعد مرة";
const MIXED: &str = "Save the file حفظ الملف الآن before closing the window";
const HEIGHT: f32 = 300.0;

#[derive(Clone, Copy, PartialEq)]
enum Surface {
    Area,
    RichArea,
    Doc,
    Cell,
    Code,
}

struct Case {
    name: &'static str,
    surface: Surface,
    text: &'static str,
    width: f32,
    /// The paragraph soft-wraps at `width` (a control does not).
    wraps: bool,
}

const CASES: &[Case] = &[
    Case {
        name: "TextArea Latin",
        surface: Surface::Area,
        text: LATIN,
        width: 200.0,
        wraps: true,
    },
    Case {
        name: "TextArea Arabic",
        surface: Surface::Area,
        text: ARABIC,
        width: 200.0,
        wraps: true,
    },
    Case {
        name: "TextArea mixed",
        surface: Surface::Area,
        text: MIXED,
        width: 200.0,
        wraps: true,
    },
    Case {
        name: "TextArea control",
        surface: Surface::Area,
        text: "short line",
        width: 400.0,
        wraps: false,
    },
    Case {
        name: "RichTextArea Latin",
        surface: Surface::RichArea,
        text: LATIN,
        width: 200.0,
        wraps: true,
    },
    Case {
        name: "RichTextArea mixed",
        surface: Surface::RichArea,
        text: MIXED,
        width: 200.0,
        wraps: true,
    },
    Case {
        name: "RichDocArea Latin",
        surface: Surface::Doc,
        text: LATIN,
        width: 240.0,
        wraps: true,
    },
    Case {
        name: "RichDocArea Arabic",
        surface: Surface::Doc,
        text: ARABIC,
        width: 240.0,
        wraps: true,
    },
    Case {
        name: "RichDocArea mixed",
        surface: Surface::Doc,
        text: MIXED,
        width: 240.0,
        wraps: true,
    },
    Case {
        name: "RichDocArea cell edit",
        surface: Surface::Cell,
        text: "quick brown fox jumps over the dog",
        width: 300.0,
        wraps: true,
    },
    Case {
        name: "CodeArea control (never wraps)",
        surface: Surface::Code,
        text: "x = 1; // a long comment that would wrap if code areas wrapped",
        width: 200.0,
        wraps: false,
    },
];

fn build(case: &'static Case) -> Box<dyn Widget> {
    match case.surface {
        Surface::Area => Box::new(
            text_area(Model::new(openapp_text::GapBuffer::from(
                case.text.to_string(),
            )))
            .build(),
        ),
        Surface::RichArea => {
            Box::new(rich_text_area(StyledString::with_text(case.text, RichStyle::plain())).build())
        }
        Surface::Doc => {
            let mut m = RichDocModel::new();
            m.push_paragraph(case.text, RichStyle::plain());
            Box::new(rich_doc_area_shared(openapp_text::SharedRichDocModel::new(
                m,
            )))
        }
        Surface::Cell => {
            let mut m = RichDocModel::new();
            m.insert_table_block(DocCaret::start(), 1, 2);
            Box::new(rich_doc_area_shared(openapp_text::SharedRichDocModel::new(
                m,
            )))
        }
        Surface::Code => Box::new(code_area(Model::new(openapp_text::GapBuffer::from(
            case.text.to_string(),
        )))),
    }
}

fn mount(case: &'static Case) -> H {
    install_default_text_model_registry_factory();
    let cell = case.surface == Surface::Cell;
    // Scale 1: the AX frames (physical) and the click points (logical) share units.
    let mut h = {
        let __w606_mount_app = WidgetApp::new(move || {
            if cell {
                // The table host is the root: the cell rect reader downcasts it.
                WidgetApp::root(build(case))
            } else {
                WidgetApp::root(column().child(build(case)))
            }
        });
        let __w606_mount_size = Size {
            width: case.width,
            height: HEIGHT,
        };
        let __w606_mount_scale = 1.0;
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
    if cell {
        // Enter a live cell edit on cell (0, 0) and type the paragraph into it:
        // the widget's AX text surface becomes the cell buffer.
        let rect =
            with_root_doc(&h, |a| a.table_cell_rect_for_test(1, 0, 0)).expect("table cell rect");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = (rect.origin.x + rect.size.width / 2.0).into();
            let __w606_input_2 = (rect.origin.y + rect.size.height / 2.0).into();
            let h: &mut H = __w606_input_0;
            let x: f64 = __w606_input_1;
            let y: f64 = __w606_input_2;

            let pos = Point::new(x as f32, y as f32);
            h.advance(Duration::from_millis(800));
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: case.text.into(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    h
}

fn with_root_doc<R>(h: &H, f: impl FnOnce(&RichDocArea) -> R) -> R {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let root = rt.root().expect("root set");
    let arena = rt.arena();
    f((arena.get(root).unwrap() as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .expect("the root is a RichDocArea"))
}

fn with_editor<R>(h: &H, f: impl FnOnce(&accesskit_consumer::Node<'_>) -> R) -> R {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let tree = accesskit_consumer::Tree::new(rt.publish_full_ax_tree().into_accesskit(), true);
    fn find<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
        if n.supports_text_ranges() {
            return Some(n);
        }
        n.children().find_map(find)
    }
    let editor = find(tree.state().root()).expect("one text-range node in the window");
    f(&editor)
}

/// What the consumer sees: each character (its text, `frameForRange`), the
/// consumer's lines, the paragraph count, and the byte of every run start.
struct Ax {
    chars: Vec<(String, Option<accesskit::Rect>)>,
    lines: Vec<String>,
    paragraphs: usize,
    run_starts: Vec<usize>,
}

fn read_ax(h: &H) -> Ax {
    with_editor(h, |editor| {
        let runs: Vec<String> = editor
            .children()
            .filter(|c| c.role() == accesskit::Role::TextRun)
            .map(|c| c.data().value().unwrap_or("").to_string())
            .collect();
        let mut run_starts = Vec::new();
        let mut at = 0;
        for r in &runs {
            run_starts.push(at);
            at += r.len();
        }
        let total: usize = editor
            .children()
            .filter(|c| c.role() == accesskit::Role::TextRun)
            .map(|c| c.data().character_lengths().len())
            .sum();
        let mut chars = Vec::with_capacity(total);
        let mut pos = editor.document_start();
        for _ in 0..total {
            let end = pos.forward_to_character_end();
            let mut r = pos.to_degenerate_range();
            r.set_end(end);
            chars.push((
                r.text(),
                r.bounding_boxes().into_iter().reduce(|a, b| a.union(b)),
            ));
            pos = end;
        }
        let mut lines = Vec::new();
        for i in 0..256 {
            match editor.line_range_from_index(i) {
                // The consumer answers one more, EMPTY line at the document end.
                Some(r) if r.is_degenerate() && r.start().is_document_end() => break,
                Some(r) => lines.push(r.text()),
                None => break,
            }
        }
        let mut paragraphs = 0;
        let mut p = editor.document_start();
        while !p.is_document_end() && paragraphs < 256 {
            p = p.forward_to_paragraph_end();
            paragraphs += 1;
        }
        Ax {
            chars,
            lines,
            paragraphs,
            run_starts,
        }
    })
}

/// The text the AT believes precedes the caret.
fn caret_prefix(h: &H) -> Option<String> {
    with_editor(h, |editor| {
        let focus = editor.text_selection_focus()?;
        let mut r = editor.document_start().to_degenerate_range();
        r.set_end(focus);
        Some(r.text())
    })
}

/// Each character's byte span in `text` (accesskit characters are graphemes;
/// every fixture character is one scalar).
fn spans(text: &str) -> Vec<(usize, usize)> {
    text.char_indices()
        .map(|(b, c)| (b, b + c.len_utf8()))
        .collect()
}

/// The rows / paragraph leg's findings for one published state.
fn rows_findings(case: &Case, ax: &Ax, wrong: &mut Vec<String>) {
    let name = case.name;
    if ax.lines.concat() != case.text {
        wrong.push(format!(
            "{name}: the consumer's lines {:?} do not spell the text",
            ax.lines
        ));
        return;
    }
    if case.wraps && ax.lines.len() < 2 {
        wrong.push(format!(
            "{name}: a wrapped paragraph reads as {} line(s) — its painted rows are not lines",
            ax.lines.len()
        ));
    }
    if !case.wraps && ax.lines.len() != 1 {
        wrong.push(format!(
            "{name}: a non-wrapping line reads as {} lines",
            ax.lines.len()
        ));
    }
    let model_lines = case.text.split('\n').count();
    if ax.paragraphs != model_lines {
        wrong.push(format!(
            "{name}: {} paragraphs, want {model_lines} (a soft wrap is not a paragraph end)",
            ax.paragraphs
        ));
    }
    // Every line lies on ONE painted row: its characters' frames share a top.
    let mut at = 0;
    for (i, line) in ax.lines.iter().enumerate() {
        let n = line.chars().count();
        let tops: Vec<Option<f64>> = ax.chars[at..at + n]
            .iter()
            .map(|(_, f)| f.map(|f| f.y0))
            .collect();
        at += n;
        let Some(Some(first)) = tops.first().copied() else {
            wrong.push(format!("{name}: line {i} {line:?} has no frames"));
            continue;
        };
        if tops
            .iter()
            .any(|t| t.is_none_or(|t| (t - first).abs() > 0.5))
        {
            wrong.push(format!(
                "{name}: line {i} {line:?} does not lie on one painted row (tops {tops:?})"
            ));
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D4 × L9; kind=behavior; mechanism=a soft-wrapped paragraph in TextArea / RichTextArea / RichDocArea (document and cell edit) reads, through the real accesskit consumer, as one line per painted row (each line's characters share one row top) and ONE paragraph; non-wrapping controls read as one line
#[test]
fn a_wrapped_paragraph_reads_as_its_painted_rows() {
    on_main(|| {
        let mut wrong = Vec::new();
        for case in CASES {
            let h = mount(case);
            rows_findings(case, &read_ax(&h), &mut wrong);
        }
        assert!(wrong.is_empty(), "[w5-165] rows:\n{}", wrong.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D4 × L9; kind=behavior; mechanism=every character of a wrapped paragraph has a non-empty accessibilityFrameForRange (the union of the consumer's Range::bounding_boxes) that IS its painted glyph — a click in its leading / trailing quarter lands before / after it — on every row, run-start bytes (two carets, w5-141b) skipped
#[test]
fn every_characters_frame_is_its_glyph_on_every_row() {
    on_main(|| {
        let mut wrong = Vec::new();
        for case in CASES {
            let mut h = mount(case);
            let ax = read_ax(&h);
            let sp = spans(case.text);
            if ax.chars.len() != sp.len() {
                wrong.push(format!(
                    "{}: {} AX characters, want {}",
                    case.name,
                    ax.chars.len(),
                    sp.len()
                ));
                continue;
            }
            // Which run each character belongs to decides its direction only
            // through the frame's own geometry; the click oracle reads the
            // leading edge from the run's text direction below.
            let rtl_of = |b: usize| -> bool {
                let c = case.text[b..].chars().next().unwrap();
                matches!(unicode_bidi_class(c), Some(true))
            };
            for (i, ((t, frame), (s, e))) in ax.chars.iter().zip(&sp).enumerate() {
                let Some(f) = frame else {
                    wrong.push(format!("{}: char[{i}] {t:?} has no frame", case.name));
                    continue;
                };
                if f.width() < 1.0 {
                    wrong.push(format!(
                        "{}: char[{i}] {t:?} frame {:.1}..{:.1} is empty",
                        case.name, f.x0, f.x1
                    ));
                    continue;
                }
                // The cell edit's AX caret follows the AT, not a click.
                if case.surface == Surface::Cell || t.trim().is_empty() {
                    continue;
                }
                let q = f.width() / 4.0;
                let y = (f.y0 + f.y1) / 2.0;
                let (lead, trail) = if rtl_of(*s) {
                    (f.x1 - q, f.x0 + q)
                } else {
                    (f.x0 + q, f.x1 - q)
                };
                for (x, byte, side) in [(lead, *s, "leading"), (trail, *e, "trailing")] {
                    if ax.run_starts.contains(&byte) && byte != 0 {
                        continue; // two visual carets (w5-141b)
                    }
                    if f.x0 < 0.0 || f.x1 > f64::from(case.width) {
                        // Scrolled out of (or cut by) the window — the CodeArea
                        // control's line runs past it: a click there is not a
                        // clean oracle; the frame is still pinned non-empty
                        // above and by the hit leg.
                        continue;
                    }
                    {
                        let __w606_input_0 = &mut h;
                        let __w606_input_1 = x;
                        let __w606_input_2 = y;
                        let h: &mut H = __w606_input_0;
                        let x: f64 = __w606_input_1;
                        let y: f64 = __w606_input_2;

                        let pos = Point::new(x as f32, y as f32);
                        h.advance(Duration::from_millis(800));
                        h.dispatch_event(
                            &openapp_platform::input_recipe::MouseDown {
                                pos,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                        );
                        h.dispatch_event(
                            &openapp_platform::input_recipe::MouseUp {
                                pos,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                        {
                            let __w606_frame_count: u64 = 2;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                    };
                    let want = &case.text[..byte];
                    match caret_prefix(&h) {
                        Some(p) if p == want => {}
                        other => wrong.push(format!(
                            "{}: char[{i}] {t:?} frame {:.1}..{:.1} @y {:.1}: a click in its {side} quarter put the caret after {other:?}, want after {want:?}",
                            case.name, f.x0, f.x1, y
                        )),
                    }
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "[w5-165] frames vs glyphs:\n{}",
            wrong.join("\n")
        );
    });
}

/// `Some(true)` for a strong right-to-left character (Arabic letters here),
/// `Some(false)` for a strong left-to-right one, `None` for a neutral.
fn unicode_bidi_class(c: char) -> Option<bool> {
    match c {
        '\u{0600}'..='\u{06FF}' => Some(true),
        c if c.is_alphabetic() => Some(false),
        _ => None,
    }
}

// SEAM-TEST-TAXONOMY: cell=D4 × L9; kind=behavior; mechanism=the consumer's text_position_at_point at each character frame's centre answers that character on every row of a wrapped paragraph
#[test]
fn a_hit_at_a_frames_centre_answers_it_on_every_row() {
    on_main(|| {
        let mut wrong = Vec::new();
        for case in CASES {
            let h = mount(case);
            let ax = read_ax(&h);
            for (i, ((t, frame), (s, _))) in ax.chars.iter().zip(spans(case.text)).enumerate() {
                let Some(f) = frame else {
                    wrong.push(format!(
                        "{}: char[{i}] {t:?} has no frame to hit",
                        case.name
                    ));
                    continue;
                };
                let centre = accesskit::Point::new((f.x0 + f.x1) / 2.0, (f.y0 + f.y1) / 2.0);
                let got = with_editor(&h, |editor| {
                    let p = editor.text_position_at_point(centre);
                    let mut r = editor.document_start().to_degenerate_range();
                    r.set_end(p);
                    r.text()
                });
                if got != case.text[..s] {
                    wrong.push(format!("{}: char[{i}] {t:?}: the centre hit answered after {got:?}, want after {:?}", case.name, &case.text[..s]));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "[w5-165] centre hit:\n{}",
            wrong.join("\n")
        );
    });
}

/// Drive an AT `SetTextSelection` from line 0's second character to line 1's
/// third, exactly as the runtime routes it (run-owner map →
/// `set_accessibility_text_selection`), and report a finding if the caret does
/// not land after `want`.
fn round_trip(case: &Case, h: &mut H, wrong: &mut Vec<String>, when: &str) {
    let ax = read_ax(h);
    if ax.lines.len() < 2 {
        wrong.push(format!(
            "{} ({when}): only {} line(s) — no row 2 to select into",
            case.name,
            ax.lines.len()
        ));
        return;
    }
    let line0 = ax.lines[0].chars().count();
    let (a, b) = (1usize, line0 + 2);
    let sel = with_editor(h, |editor| {
        let mut pa = editor.document_start();
        for _ in 0..a {
            pa = pa.forward_to_character_end();
        }
        let mut pb = editor.document_start();
        for _ in 0..b {
            pb = pb.forward_to_character_end();
        }
        let mut r = pa.to_degenerate_range();
        r.set_end(pb);
        r.to_text_selection()
    });
    {
        let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        let owners = {
            let st = rt.ax_state_for_test();
            (
                st.ax_text_run_owner().get(&sel.anchor.node).copied(),
                st.ax_text_run_owner().get(&sel.focus.node).copied(),
            )
        };
        let (Some((aw, arun)), Some((fw, frun))) = owners else {
            wrong.push(format!(
                "{} ({when}): the selection's run nodes have no owner",
                case.name
            ));
            return;
        };
        assert_eq!(aw, fw, "fixture: one widget");
        openapp_widgets_testkit::queue_ax_selection(
            rt,
            match aw {
                openapp_widget::AxTextOwner::Primary(id) => id,
                _ => panic!("fixture must remain primary"),
            },
            openapp_widget::AxTextPosition::new(arun, sel.anchor.character_index),
            openapp_widget::AxTextPosition::new(frun, sel.focus.character_index),
        );
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let want: String = case.text.chars().take(b).collect();
    match caret_prefix(h) {
        Some(p) if p == want => {}
        other => wrong.push(format!("{} ({when}): an AT selection into row 2 put the caret after {other:?}, want after {want:?}", case.name)),
    }
}

// SEAM-TEST-TAXONOMY: cell=D4 × L9; kind=behavior; mechanism=an AT SetTextSelection from row 1 into row 2 of a wrapped paragraph, routed as the runtime routes it, selects the right bytes and publishes back on them
#[test]
fn an_at_selection_from_row_one_into_row_two_round_trips() {
    on_main(|| {
        let mut wrong = Vec::new();
        for case in CASES.iter().filter(|c| c.wraps) {
            let mut h = mount(case);
            round_trip(case, &mut h, &mut wrong, "as mounted");
        }
        assert!(
            wrong.is_empty(),
            "[w5-165] round trip:\n{}",
            wrong.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D4 × L9; kind=behavior; mechanism=a window resize that re-wraps a paragraph (narrower: it still wraps, onto other rows) re-publishes its rows (the consumer's lines follow the new painted rows, each on one row) and an AT selection into row 2 still lands — the inbound mapping reads the carving that was published
#[test]
fn a_rewrap_republishes_the_rows() {
    on_main(|| {
        let mut wrong = Vec::new();
        for case in CASES
            .iter()
            .filter(|c| c.wraps && c.surface != Surface::Cell)
        {
            let mut h = mount(case);
            let before = read_ax(&h).lines;
            // Narrower, so the paragraph still wraps — onto other rows.
            let narrower = case.width - 50.0;
            h.resize(Size {
                width: narrower,
                height: HEIGHT,
            });
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let ax = read_ax(&h);
            if ax.lines == before {
                wrong.push(format!(
                    "{}: the rows did not change after the re-wrap ({:?})",
                    case.name, before
                ));
            }
            let rewrapped = Case {
                name: case.name,
                surface: case.surface,
                text: case.text,
                width: narrower,
                wraps: true,
            };
            rows_findings(&rewrapped, &ax, &mut wrong);
            round_trip(case, &mut h, &mut wrong, "after the re-wrap");
        }
        assert!(wrong.is_empty(), "[w5-165] re-wrap:\n{}", wrong.join("\n"));
    });
}
