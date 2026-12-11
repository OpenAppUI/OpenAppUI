//! **The accessibility text runs follow the text direction** (card
//! `w5-141c`).
//!
//! What an assistive technology does with our text geometry, read through
//! the REAL `accesskit_consumer` exactly as the macOS adapter does it:
//!
//! - VoiceOver's character cursor and the magnifier's caret tracking ask
//!   `accessibilityFrameForRange:` — `accesskit_macos::node::frame_for_range`
//!   = the UNION of `accesskit_consumer::Range::bounding_boxes()`.
//! - A pointer / Voice Control hit asks `Node::text_position_at_point`
//!   (`character_index_at_point`).
//! - A line is the runs chained by `previous_on_line` / `next_on_line`; an AT
//!   selection arrives as `Action::SetTextSelection`, routed by the runtime's
//!   run-owner map to `Widget::set_accessibility_text_selection`.
//!
//! For each editable-text widget × {right-to-left, mixed, left-to-right
//! control} the legs pin:
//!
//! 1. **Runs.** One run per DIRECTION run of each line (resolved bidi level
//!    parity, neutrals included — an AX run is a painted run), each with its
//!    `text_direction`.
//! 2. **Lines.** The runs of one model line are ONE line to the consumer.
//! 3. **Frames.** Every character's `frameForRange` is a real box (a hard
//!    break's is width 0 — the documented contract).
//! 4. **The frame is the painted glyph.** A click in the frame's LEADING
//!    quarter puts the widget's caret before the character, one in its
//!    TRAILING quarter after it (the widget's own glyph-half hit test, w5-141)
//!    — the independent oracle: a frame off its glyph answers another byte.
//!    A logical position AT a direction change inside a line has TWO visual
//!    carets (the end of one run, the start of the other) — and another
//!    position may stand at the same place (the twin). There the oracle is the
//!    PLACE, not the byte (card `w5-141b2`, the caret affinity): the caret the
//!    AT draws — the consumer's degenerate range at the selection focus, i.e.
//!    the published focus run and index — stands at the edge that was clicked.
//! 5. **Hit test.** The consumer's `text_position_at_point` at a frame's centre
//!    answers that character.
//! 6. **Selection round-trip.** An AT selection whose ends lie in different
//!    direction runs selects the right bytes, and the caret publishes back on
//!    them.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::time::Duration;

use crate::common::on_main;
use accesskit::TextDirection::{LeftToRight as L, RightToLeft as R};
use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{EditHistory, RichDocModel, RichStyle, StyledString};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{
    code_area, column, rich_doc_area_shared, rich_text_area, rich_text_field, text_area, text_field,
};

type Model = EditHistory<openapp_text::GapBuffer>;
type H = HeadlessHarness<WidgetApp>;

const WIN: Size = Size {
    width: 600.0,
    height: 300.0,
};

/// One case: a widget showing `text`, and the runs its lines must publish.
struct Case {
    name: &'static str,
    text: &'static str,
    runs: &'static [(&'static str, accesskit::TextDirection)],
    build: fn(&'static str) -> Box<dyn Widget>,
}

fn field(t: &'static str) -> Box<dyn Widget> {
    Box::new(text_field(Model::new(openapp_text::GapBuffer::from(t.to_string()))).build())
}
fn rich_field(t: &'static str) -> Box<dyn Widget> {
    Box::new(rich_text_field(StyledString::with_text(t, RichStyle::plain())).build())
}
fn area(t: &'static str) -> Box<dyn Widget> {
    Box::new(text_area(Model::new(openapp_text::GapBuffer::from(t.to_string()))).build())
}
fn rich_area(t: &'static str) -> Box<dyn Widget> {
    Box::new(rich_text_area(StyledString::with_text(t, RichStyle::plain())).build())
}
fn code(t: &'static str) -> Box<dyn Widget> {
    Box::new(code_area(Model::new(openapp_text::GapBuffer::from(
        t.to_string(),
    ))))
}
fn doc(t: &'static str) -> Box<dyn Widget> {
    let mut m = RichDocModel::new();
    m.push_paragraph(t, RichStyle::plain());
    Box::new(rich_doc_area_shared(openapp_text::SharedRichDocModel::new(
        m,
    )))
}

/// An area whose first strong character is Arabic: the paragraph's base is
/// right-to-left for every line (the painted lines: "line two" stands at the
/// right, the space before "مختلط" joins the Arabic run).
const AREA_RTL: &str = "سطر أول\nline two مختلط\nplain latin";
const AREA_RTL_RUNS: &[(&str, accesskit::TextDirection)] = &[
    ("سطر أول\n", R),
    ("line two", L),
    (" مختلط\n", R),
    ("plain latin", L),
];
/// An area with a left-to-right base and one mixed line.
const AREA_LTR: &str = "line one\nline two مختلط";
const AREA_LTR_RUNS: &[(&str, accesskit::TextDirection)] =
    &[("line one\n", L), ("line two ", L), ("مختلط", R)];

const CASES: &[Case] = &[
    Case {
        name: "TextField Arabic",
        text: "مرحبا",
        runs: &[("مرحبا", R)],
        build: field,
    },
    Case {
        name: "TextField mixed",
        text: "Save حفظ",
        runs: &[("Save ", L), ("حفظ", R)],
        build: field,
    },
    Case {
        name: "TextField Latin",
        text: "abc",
        runs: &[("abc", L)],
        build: field,
    },
    Case {
        name: "RichTextField Arabic",
        text: "مرحبا",
        runs: &[("مرحبا", R)],
        build: rich_field,
    },
    Case {
        name: "RichTextField mixed",
        text: "Save حفظ",
        runs: &[("Save ", L), ("حفظ", R)],
        build: rich_field,
    },
    Case {
        name: "RichTextField Latin",
        text: "abc",
        runs: &[("abc", L)],
        build: rich_field,
    },
    Case {
        name: "TextArea right-to-left base",
        text: AREA_RTL,
        runs: AREA_RTL_RUNS,
        build: area,
    },
    Case {
        name: "TextArea left-to-right base",
        text: AREA_LTR,
        runs: AREA_LTR_RUNS,
        build: area,
    },
    Case {
        name: "TextArea Latin",
        text: "alpha\nbeta",
        runs: &[("alpha\n", L), ("beta", L)],
        build: area,
    },
    Case {
        name: "RichTextArea right-to-left base",
        text: AREA_RTL,
        runs: AREA_RTL_RUNS,
        build: rich_area,
    },
    Case {
        name: "RichTextArea left-to-right base",
        text: AREA_LTR,
        runs: AREA_LTR_RUNS,
        build: rich_area,
    },
    Case {
        name: "RichTextArea Latin",
        text: "alpha\nbeta",
        runs: &[("alpha\n", L), ("beta", L)],
        build: rich_area,
    },
    Case {
        name: "CodeArea mixed",
        text: "x = \"حفظ\";",
        runs: &[("x = \"", L), ("حفظ", R), ("\";", L)],
        build: code,
    },
    Case {
        name: "CodeArea Latin",
        text: "let y = 1;",
        runs: &[("let y = 1;", L)],
        build: code,
    },
    Case {
        name: "RichDocArea Arabic",
        text: "مرحبا",
        runs: &[("مرحبا", R)],
        build: doc,
    },
    Case {
        name: "RichDocArea mixed",
        text: "Save حفظ",
        runs: &[("Save ", L), ("حفظ", R)],
        build: doc,
    },
    Case {
        name: "RichDocArea Latin",
        text: "plain",
        runs: &[("plain", L)],
        build: doc,
    },
];

fn mount(case: &Case) -> H {
    install_default_text_model_registry_factory();
    let w = (case.build)(case.text);
    // Scale 1: the AX frames (physical) and the click points (logical) share units.
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(column().child(w)));
        let __w606_mount_size = WIN;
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
    h
}

/// What the consumer sees of the one text-range node in the window.
struct Ax {
    /// The run nodes, in document order: value, direction, starts a line.
    runs: Vec<(String, Option<accesskit::TextDirection>, bool)>,
    /// One entry per accesskit character: its text and `frameForRange`.
    chars: Vec<(String, Option<accesskit::Rect>)>,
    /// The consumer's lines, in order.
    lines: Vec<String>,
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

fn read_ax(h: &H) -> Ax {
    with_editor(h, |editor| {
        let runs: Vec<_> = editor
            .children()
            .filter(|c| c.role() == accesskit::Role::TextRun)
            .map(|c| {
                (
                    c.data().value().unwrap_or("").to_string(),
                    c.text_direction(),
                    c.data().previous_on_line().is_none(),
                )
            })
            .collect();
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
            let frame = r.bounding_boxes().into_iter().reduce(|a, b| a.union(b));
            chars.push((r.text(), frame));
            pos = end;
        }
        let mut lines = Vec::new();
        for i in 0..64 {
            match editor.line_range_from_index(i) {
                // The consumer answers one more, EMPTY line at the document
                // end (its end-of-document position); it holds no model text.
                Some(r) if r.is_degenerate() && r.start().is_document_end() => break,
                Some(r) => lines.push(r.text()),
                None => break,
            }
        }
        Ax { runs, chars, lines }
    })
}

/// Where the AT draws the caret: the consumer's degenerate range at the
/// selection focus (`accessibilityFrameForRange` of length 0 — the focus
/// run's edge at the focus index), its x.
fn caret_frame_x(h: &H) -> Option<f64> {
    with_editor(h, |editor| {
        let focus = editor.text_selection_focus()?;
        let boxes = focus.to_degenerate_range().bounding_boxes();
        boxes.into_iter().reduce(|a, b| a.union(b)).map(|r| r.x0)
    })
}

/// The text before the consumer's selection focus (the caret) — the bytes
/// the AT believes precede the caret.
fn caret_prefix(h: &H) -> Option<String> {
    with_editor(h, |editor| {
        let focus = editor.text_selection_focus()?;
        let mut r = editor.document_start().to_degenerate_range();
        r.set_end(focus);
        Some(r.text())
    })
}

/// Each accesskit character's `(start, end)` byte span and its expected run's
/// direction.
fn char_spans(case: &Case) -> Vec<(usize, usize, accesskit::TextDirection)> {
    let mut out = Vec::new();
    let mut at = 0;
    for (run, dir) in case.runs {
        for c in run.chars() {
            out.push((at, at + c.len_utf8(), *dir));
            at += c.len_utf8();
        }
    }
    assert_eq!(
        at,
        case.text.len(),
        "fixture: {}'s runs spell its text",
        case.name
    );
    out
}

/// The bytes AT a direction change inside a line (a run that does not end
/// its line, followed by another run) — positions with two visual carets.
fn direction_changes(case: &Case) -> Vec<usize> {
    let mut at = 0;
    let mut out = Vec::new();
    for (k, (run, _)) in case.runs.iter().enumerate() {
        at += run.len();
        if k + 1 < case.runs.len() && !run.ends_with('\n') {
            out.push(at);
        }
    }
    out
}

fn model_lines(text: &str) -> Vec<String> {
    text.split_inclusive('\n').map(str::to_string).collect()
}

// SEAM-TEST-TAXONOMY: cell=D4 × L9; kind=behavior; mechanism=each editable-text widget publishes one TextRun per bidi direction run of each line with its text_direction (resolved level parity, neutrals included), and the runs of one model line are one consumer line (previous_on_line / next_on_line chain)
#[test]
fn a_line_publishes_one_run_per_direction_and_stays_one_line() {
    on_main(|| {
        let mut wrong = Vec::new();
        for case in CASES {
            let h = mount(case);
            let ax = read_ax(&h);
            let got: Vec<(String, Option<accesskit::TextDirection>)> =
                ax.runs.iter().map(|(t, d, _)| (t.clone(), *d)).collect();
            let want: Vec<(String, Option<accesskit::TextDirection>)> = case
                .runs
                .iter()
                .map(|(t, d)| (t.to_string(), Some(*d)))
                .collect();
            if got != want {
                wrong.push(format!("{}: runs {got:?}, want {want:?}", case.name));
            }
            if ax.lines != model_lines(case.text) {
                wrong.push(format!(
                    "{}: lines {:?}, want the model lines {:?}",
                    case.name,
                    ax.lines,
                    model_lines(case.text)
                ));
            }
        }
        assert!(
            wrong.is_empty(),
            "[w5-141c] runs / lines:\n{}",
            wrong.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D4 × L9; kind=behavior; mechanism=every character's accessibilityFrameForRange (union of the consumer's Range::bounding_boxes) is a real box that IS its painted glyph: a click in the frame's leading quarter puts the widget caret before the character, one in its trailing quarter after it (the w5-141 glyph-half hit test); at a direction change the AT's caret (the degenerate range at the selection focus) stands at the clicked edge (w5-141b2); a hard break's frame is width 0
#[test]
fn every_characters_frame_is_its_painted_glyph() {
    on_main(|| {
        let mut wrong = Vec::new();
        for case in CASES {
            let mut h = mount(case);
            let ax = read_ax(&h);
            let spans = char_spans(case);
            let changes = direction_changes(case);
            if ax.chars.len() != spans.len() {
                wrong.push(format!(
                    "{}: {} AX characters, want {}",
                    case.name,
                    ax.chars.len(),
                    spans.len()
                ));
                continue;
            }
            for (i, ((t, frame), (s, e, dir))) in ax.chars.iter().zip(&spans).enumerate() {
                if t == "\n" {
                    if let Some(f) = frame {
                        if f.width() > 0.5 {
                            wrong.push(format!(
                                "{}: the hard break's frame is {:.1} wide, want 0",
                                case.name,
                                f.width()
                            ));
                        }
                    }
                    continue;
                }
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
                let q = f.width() / 4.0;
                let y = (f.y0 + f.y1) / 2.0;
                let (lead, trail) = if *dir == R {
                    (f.x1 - q, f.x0 + q)
                } else {
                    (f.x0 + q, f.x1 - q)
                };
                // The frame's edges on each side, by its run's direction.
                let (lead_edge, trail_edge) = if *dir == R {
                    (f.x1, f.x0)
                } else {
                    (f.x0, f.x1)
                };
                for (x, byte, side, edge) in [
                    (lead, *s, "leading", lead_edge),
                    (trail, *e, "trailing", trail_edge),
                ] {
                    {
                        let __w606_input_0 = &mut h;
                        let __w606_input_1 = x;
                        let __w606_input_2 = y;
                        let h: &mut H = __w606_input_0;
                        let x: f64 = __w606_input_1;
                        let y: f64 = __w606_input_2;

                        let pos = Point::new(x as f32, y as f32);
                        // Far apart in time: every click is a single click.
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
                    if changes.contains(&byte) {
                        // Two visual carets and a possible twin (w5-141b2):
                        // the place is the oracle — the AT's caret at the
                        // clicked edge.
                        match caret_frame_x(&h) {
                            Some(cx) if (cx - edge).abs() <= 0.75 => {}
                            other => wrong.push(format!(
                                "{}: char[{i}] {t:?} frame {:.1}..{:.1}: a click in its {side} quarter (x {:.1}, a direction change) puts the AT's caret at x {:?}, want at the clicked edge x {edge:.1} (caret after {:?})",
                                case.name, f.x0, f.x1, x, other, caret_prefix(&h)
                            )),
                        }
                        continue;
                    }
                    let want = &case.text[..byte];
                    match caret_prefix(&h) {
                        Some(p) if p == want => {}
                        other => wrong.push(format!(
                            "{}: char[{i}] {t:?} frame {:.1}..{:.1}: a click in its {side} quarter (x {:.1}) put the caret after {:?}, want after {want:?}",
                            case.name, f.x0, f.x1, x, other
                        )),
                    }
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "[w5-141c] frames vs the painted glyphs:\n{}",
            wrong.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D4 × L9; kind=behavior; mechanism=the consumer's text_position_at_point at each character frame's centre (the pointer / Voice Control hit path, character_index_at_point) answers that character
#[test]
fn a_hit_at_a_frames_centre_answers_its_character() {
    on_main(|| {
        let mut wrong = Vec::new();
        for case in CASES {
            let h = mount(case);
            let ax = read_ax(&h);
            let spans = char_spans(case);
            for (i, ((t, frame), (s, _, _))) in ax.chars.iter().zip(&spans).enumerate() {
                if t == "\n" {
                    continue;
                }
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
                if got != case.text[..*s] {
                    wrong.push(format!(
                        "{}: char[{i}] {t:?}: a hit at its frame's centre answered after {got:?}, want after {:?}",
                        case.name,
                        &case.text[..*s]
                    ));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "[w5-141c] consumer hit test:\n{}",
            wrong.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D4 × L9; kind=behavior; mechanism=an AT SetTextSelection whose ends lie in different direction runs, routed as the runtime routes it (run-owner map → set_accessibility_text_selection), selects the right bytes and publishes back on them
#[test]
fn an_at_selection_across_direction_runs_round_trips() {
    on_main(|| {
        let mut wrong = Vec::new();
        for case in CASES.iter().filter(|c| c.runs.iter().any(|(_, d)| *d == R)) {
            let mut h = mount(case);
            let spans = char_spans(case);
            // From the second character of the first run to the second-to-last
            // character of the last run (different runs whenever there are two).
            let (a, b) = (1usize, spans.len() - 2);
            let sel = with_editor(&h, |editor| {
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
                        "{}: the selection's run nodes have no owner",
                        case.name
                    ));
                    continue;
                };
                assert_eq!(aw, fw, "fixture: one widget");
                let w: WidgetId = match aw {
                    openapp_widget::AxTextOwner::Primary(id) => id,
                    _ => panic!("fixture must remain primary"),
                };
                openapp_widgets_testkit::queue_ax_selection(
                    rt,
                    w,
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
            let want = &case.text[..spans[b].0];
            match caret_prefix(&h) {
                Some(p) if p == want => {}
                other => wrong.push(format!(
                    "{}: an AT selection to char {b} put the caret after {other:?}, want after {want:?}",
                    case.name
                )),
            }
        }
        assert!(
            wrong.is_empty(),
            "[w5-141c] selection round-trip:\n{}",
            wrong.join("\n")
        );
    });
}
