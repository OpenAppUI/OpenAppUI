//! **A single-line field's text takes its base direction as a label does**
//! (card `w5-134`, the owner's ruling: one value, one order in one window).
//!
//! `TextField` and `RichTextField` shaped their line with a FORCED
//! left-to-right base: a right-to-left base at infinite width gave no glyph
//! geometry. The engine relays a right-to-left line at its own width since
//! w5-105a, so the force went: a field's base is its text's first strong
//! character, else the WINDOW's direction (w5-147's required fallback). The
//! field still STARTS where the window starts (w5-105a).
//!
//! The oracle is the engine itself: `TextLayoutEngine::layout` over the text
//! the field displays, with the field's own resolved style at `Auto` and the
//! window as the fallback — the path a label takes. Read from the focused
//! field's paint (`MockPainter`) and its caret / click / selection queries:
//!
//! 1. ORDER — the caret at every offset stands where the engine's caret for
//!    that offset stands ("12:30 – 13:45" and mixed Arabic, both windows).
//! 2. TYPING — for each prefix of a value typed character by character, the
//!    caret at the end stands where the engine puts the end caret, inside the
//!    content box. (One field per prefix: this paint harness runs no reactive
//!    runtime, and a field appended to through `append_for_test` keeps
//!    painting the line it shaped before.)
//! 3. SELECTION / CLICK — a selection across an Arabic / Latin boundary
//!    covers the engine's boxes of its characters; a click at the middle of
//!    a word lands in that word.
//! 4. CACHE — one field painted in a left-to-right and then in a
//!    right-to-left window re-orders its neutral value: the field's paragraph
//!    cache keys on the direction.
//! 5. MASK — the bullets of a masked value take the WINDOW's direction always
//!    (ruling (a)): their order says nothing about the hidden text.
//!
//! RED before the card: the field orders a neutral value left to right in a
//! right-to-left window and mixed Arabic left to right in either window.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_geo::{LayoutDirection, Size, WidgetId};
use openapp_paint::test_support::mock::PaintCall;
use openapp_text::{
    caret::TextModelRegistryImpl, BytePos, Caret, CaretPos, EditHistory, RichStyle, StyledString,
};
use openapp_text::{LaidOutParagraph, TextLayoutEngine, TextStyle};
use openapp_widget::{Widget, WidgetArena};
use openapp_widgets::{rich_text_field, text_field, RichTextField, TextField};

use crate::common::on_main;

const WIDTH: f32 = 400.0;
const NEUTRAL: &str = "12:30 \u{2013} 13:45";
/// "٣ من ٧" — Arabic-Indic digits around an Arabic word.
const ARABIC: &str = "\u{0663} \u{0645}\u{0646} \u{0667}";
/// A Latin word, an Arabic word, a Latin word: a left-to-right base anywhere.
const MIXED: &str = "Save \u{062D}\u{0641}\u{0638} now";
/// An Arabic word, then two Latin words: a right-to-left base anywhere. (The
/// card's "٣ من ٧" takes one order under either base — the neutrals between
/// its Arabic word and its Arabic-Indic digits resolve right to left — so
/// this value is the one a forced base reorders.)
const ARABIC_FIRST: &str = "\u{062D}\u{0641}\u{0638} Save now";

/// What the legs ask of a field, for both single-line fields.
trait Field {
    fn as_widget(&self) -> &dyn Widget;
    fn caret(&self) -> Caret;
    fn click(&self, at: Point<Committed>) -> bool;
    fn selection(&self) -> Option<Rect<Local>>;
    fn style(&self, theme: &openapp_style::ComputedStyle) -> TextStyle;
    fn display(&self) -> String;
}

impl Field for TextField<EditHistory<openapp_text::GapBuffer>> {
    fn as_widget(&self) -> &dyn Widget {
        self
    }
    fn caret(&self) -> Caret {
        self.probe().caret().expect("caret")
    }
    fn click(&self, at: Point<Committed>) -> bool {
        self.place_caret_at_for_test(at)
    }
    fn selection(&self) -> Option<Rect<Local>> {
        self.selection_local_rect_for_test()
    }
    fn style(&self, theme: &openapp_style::ComputedStyle) -> TextStyle {
        self.resolve_text_style_for_test(theme)
    }
    fn display(&self) -> String {
        self.display_string_for_test()
    }
}

impl Field for RichTextField<StyledString> {
    fn as_widget(&self) -> &dyn Widget {
        self
    }
    fn caret(&self) -> Caret {
        self.probe().caret().expect("caret")
    }
    fn click(&self, at: Point<Committed>) -> bool {
        self.place_caret_at_for_test(at)
    }
    fn selection(&self) -> Option<Rect<Local>> {
        self.selection_local_rect_for_test()
    }
    fn style(&self, theme: &openapp_style::ComputedStyle) -> TextStyle {
        self.resolve_text_style_for_test(theme)
    }
    fn display(&self) -> String {
        self.display_string_for_test()
    }
}

const KINDS: [&str; 2] = ["TextField", "RichTextField"];

struct OwnedField {
    field: Box<dyn Field>,
    geometry: openapp_widgets_testkit::FixtureGeometry,
}
impl std::ops::Deref for OwnedField {
    type Target = dyn Field;
    fn deref(&self) -> &Self::Target {
        &*self.field
    }
}
fn field(kind: &str, value: &str, password: bool) -> OwnedField {
    openapp_text::install_default_text_model_registry_factory();
    let mut registry = TextModelRegistryImpl::new();
    let field: Box<dyn Field> = match kind {
        "TextField" => {
            let f = text_field(EditHistory::new(openapp_text::GapBuffer::from(
                value.to_owned(),
            )))
            .password(password)
            .build();
            f.probe().register_model(&mut registry);
            Box::new(f)
        }
        _ => {
            let f = rich_text_field(StyledString::with_text(value, RichStyle::plain()))
                .password(password)
                .build();
            f.probe().register_model(&mut registry);
            Box::new(f)
        }
    };
    OwnedField {
        field,
        geometry: Default::default(),
    }
}

fn fixture() -> openapp_widgets_testkit::PaintFixture {
    openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light())
}

/// Paint with one retained fixture authority across direction flips and clicks.
fn paint(owned: &mut OwnedField, window: LayoutDirection) -> Vec<PaintCall> {
    let _size = Size {
        width: WIDTH,
        height: 40.0,
    };
    let fixture = fixture();
    let style = fixture.computed_style().clone();
    let bounds = Rect::<Committed>::new(0.0, 0.0, WIDTH, 40.0);
    let app_theme = std::rc::Rc::new(openapp_style::Theme::light());
    owned.geometry.publish_with_theme(
        owned.field.as_widget(),
        bounds,
        style.clone(),
        app_theme.clone(),
        window,
        openapp_widget::pseudo::FOCUS,
    );
    openapp_signals::SignalRuntime::settle_derived();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(id, openapp_widget::pseudo::FOCUS);
    // The detached canvas is independently declared in native Window space.
    openapp_widget::GeometryCtx::new_detached(
        &style,
        &app_theme,
        &arena,
        id,
        openapp_geo::Rect::new(0.0, 0.0, WIDTH, 40.0),
        1.0,
        window,
    )
    .prepare_detached(owned.field.as_widget(), bounds);
    owned
        .geometry
        .paint_into_mock(owned.field.as_widget())
        .calls
}

/// The painted caret (the narrow fill of a focused field's collapsed caret)
/// and the painted line's origin.
fn caret_and_origin(calls: &[PaintCall]) -> (Option<f32>, Option<Point<Committed>>) {
    let caret = calls.iter().rev().find_map(|c| match c {
        PaintCall::FillRect { rect, .. } if rect.size.width < 3.0 => Some(rect.origin.x),
        _ => None,
    });
    (caret, calls.iter().find_map(PaintCall::paragraph_origin))
}

/// The engine's paragraph for what `field` displays: the field's own style at
/// `Auto`, the window as the fallback — a label's path.
fn oracle(field: &dyn Field, window: LayoutDirection) -> (String, LaidOutParagraph) {
    let mut style = field.style(fixture().computed_style());
    style.direction = LayoutDirection::Auto;
    let text = field.display();
    let p = TextLayoutEngine::new().layout(&text, &style, f32::INFINITY, window);
    (text, p)
}

fn byte_of(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(b, _)| b)
}

/// The caret's x at char offset `at`, relative to the painted line's origin.
fn field_caret_x(field: &mut OwnedField, at: usize, window: LayoutDirection) -> Option<f32> {
    field.caret().set_position(CaretPos(at));
    let calls = paint(field, window);
    match caret_and_origin(&calls) {
        (Some(x), Some(o)) => Some(x - o.x),
        _ => None,
    }
}

/// Within a pixel: the same engine, the same text, the same style.
const NEAR: f32 = 1.0;

fn order_failures(kind: &str, value: &str, window: LayoutDirection, password: bool) -> Vec<String> {
    let mut f = field(kind, value, password);
    let _ = paint(&mut f, window); // warm the geometry
    let (text, want) = oracle(&*f, window);
    let mut out = Vec::new();
    for at in 0..=text.chars().count() {
        let expect = want.caret_rect(BytePos(byte_of(&text, at))).origin.x;
        match field_caret_x(&mut f, at, window) {
            Some(got) if (got - expect).abs() <= NEAR => {}
            got => out.push(format!(
                "{kind}{} {value:?} in a {window:?} window: the caret at offset {at} stands at {got:?} from the line's \
                 origin; the engine puts it at {expect:.2}",
                if password { " (masked)" } else { "" }
            )),
        }
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=a single-line field's caret at every offset of a neutral value ("12:30 – 13:45") and of mixed Arabic stands where the engine's caret for that offset stands — the field's base is first strong, else the window's, as a label's
#[test]
fn the_field_orders_its_text_as_the_engine_does() {
    on_main(|| {
        let mut failures = Vec::new();
        for kind in KINDS {
            for value in [NEUTRAL, ARABIC, MIXED, ARABIC_FIRST] {
                for window in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                    failures.extend(order_failures(kind, value, window, false));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-134 order]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=for each prefix of a neutral value and of mixed Arabic typed character by character, a single-line field's end caret stands where the engine puts the end caret of that text and inside the field
#[test]
fn after_each_typed_character_the_caret_stands_at_the_texts_end() {
    on_main(|| {
        let mut failures = Vec::new();
        for kind in KINDS {
            for value in [NEUTRAL, MIXED, ARABIC_FIRST] {
                for window in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                    for n in 1..=value.chars().count() {
                        let typed: String = value.chars().take(n).collect();
                        let mut f = field(kind, &typed, false);
                        let _ = paint(&mut f, window);
                        let (text, want) = oracle(&*f, window);
                        let expect = want.caret_rect(BytePos(text.len())).origin.x;
                        f.caret().set_position(CaretPos(n));
                        let calls = paint(&mut f, window);
                        match caret_and_origin(&calls) {
                            (Some(x), Some(o)) if (x - o.x - expect).abs() <= NEAR && (0.0..WIDTH).contains(&x) => {}
                            got => failures.push(format!(
                                "{kind} in a {window:?} window, typed {text:?}: the end caret is {got:?} (caret x, line \
                                 origin); the engine puts it {expect:.2} from the origin"
                            )),
                        }
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-134 typing]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=in a single-line field holding "Save حفظ now" or "حفظ Save now", a selection across the Latin / Arabic boundary spans the engine's boxes of the selected characters, and a click at the middle of each word places the caret inside that word, in both windows
#[test]
fn a_selection_and_a_click_follow_the_texts_order() {
    on_main(|| {
        let mut failures = Vec::new();
        for value in [MIXED, ARABIC_FIRST] {
            let words: Vec<(usize, usize)> = {
                let mut out = Vec::new();
                let mut start = None;
                for (i, c) in value.chars().chain([' ']).enumerate() {
                    match (c == ' ', start) {
                        (false, None) => start = Some(i),
                        (true, Some(s)) => {
                            out.push((s, i));
                            start = None;
                        }
                        _ => {}
                    }
                }
                out
            };
            for kind in KINDS {
                for window in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                    let mut f = field(kind, value, false);
                    let calls = paint(&mut f, window);
                    let origin = caret_and_origin(&calls)
                        .1
                        .expect("the field drew its value");
                    let (text, want) = oracle(&*f, window);
                    // The selection of the first two words: across the boundary.
                    let (s, e) = (words[0].0, words[1].1);
                    f.caret().set_selection(CaretPos(s)..CaretPos(e));
                    let _ = paint(&mut f, window);
                    let boxes = want.selection_rects(byte_of(&text, s)..byte_of(&text, e));
                    let left = boxes.iter().map(|r| r.origin.x).fold(f32::MAX, f32::min) + origin.x;
                    let right = boxes
                        .iter()
                        .map(|r| r.origin.x + r.size.width)
                        .fold(f32::MIN, f32::max)
                        + origin.x;
                    match f.selection() {
                    Some(r) if (r.origin.x - left).abs() <= NEAR && (r.origin.x + r.size.width - right).abs() <= NEAR => {}
                    got => failures.push(format!(
                        "{kind} {value:?} in a {window:?} window: the selection of chars {s}..{e} spans {got:?}; the engine's boxes \
                         span x {left:.2}..{right:.2}"
                    )),
                }
                    // A click at the middle of each word.
                    for &(ws, we) in &words {
                        let gb = want.glyph_boxes_for_test(byte_of(&text, ws), byte_of(&text, we));
                        let (l, r) = gb
                            .iter()
                            .fold((f32::MAX, f32::MIN), |(l, r), b| (l.min(b.0), r.max(b.2)));
                        let (t, b) = gb
                            .iter()
                            .fold((f32::MAX, f32::MIN), |(t, bo), g| (t.min(g.1), bo.max(g.3)));
                        let at = Point::new(origin.x + (l + r) / 2.0, origin.y + (t + b) / 2.0);
                        f.caret().set_position(CaretPos(if ws == 0 {
                            value.chars().count()
                        } else {
                            0
                        }));
                        let _ = f.click(at);
                        let got = f.caret().peek_position().0;
                        if !(ws..=we).contains(&got) {
                            failures.push(format!(
                            "{kind} {value:?} in a {window:?} window: a click at the middle of word chars {ws}..{we} ({at:?}) \
                             put the caret at {got}"
                        ));
                        }
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-134 selection / click]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=ONE single-line field holding a neutral value, painted in a left-to-right and then in a right-to-left window (and back): its caret order follows each window — the field's paragraph cache keys on the direction, never serving the line shaped for the other window
#[test]
fn a_field_re_orders_its_neutral_value_when_the_window_turns() {
    on_main(|| {
        let mut failures = Vec::new();
        for kind in KINDS {
            let mut f = field(kind, NEUTRAL, false);
            for window in [
                LayoutDirection::Ltr,
                LayoutDirection::Rtl,
                LayoutDirection::Ltr,
            ] {
                let _ = paint(&mut f, window);
                let (text, want) = oracle(&*f, window);
                for at in [0, text.chars().count()] {
                    let expect = want.caret_rect(BytePos(byte_of(&text, at))).origin.x;
                    match field_caret_x(&mut f, at, window) {
                        Some(got) if (got - expect).abs() <= NEAR => {}
                        got => failures.push(format!(
                            "{kind}, one field, then a {window:?} window: the caret at offset {at} stands at {got:?}; the \
                             engine puts it at {expect:.2} — the field kept the line shaped for the other window"
                        )),
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-134 cache]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=a masked single-line field's bullets take the WINDOW's direction whatever the hidden text (ruling (a)): a Latin value in a right-to-left window and an Arabic value in a left-to-right window order their bullets as the window does — the order leaks no script
#[test]
fn a_masked_values_bullets_take_the_windows_direction() {
    on_main(|| {
        let mut failures = Vec::new();
        for kind in KINDS {
            for (hidden, window) in [
                ("secret", LayoutDirection::Rtl),
                ("\u{0633}\u{0631}\u{064A}", LayoutDirection::Ltr),
                ("secret", LayoutDirection::Ltr),
                ("\u{0633}\u{0631}\u{064A}", LayoutDirection::Rtl),
            ] {
                let mut f = field(kind, hidden, true);
                let _ = paint(&mut f, window);
                let n = f.display().chars().count();
                let start = field_caret_x(&mut f, 0, window);
                let end = field_caret_x(&mut f, n, window);
                let reads_rtl = matches!((start, end), (Some(s), Some(e)) if e < s);
                if reads_rtl != window.is_rtl() {
                    failures.push(format!(
                        "{kind} masking {hidden:?} in a {window:?} window: the start caret at {start:?}, the end caret at \
                         {end:?} — the bullets read {}, not as the window",
                        if reads_rtl { "right to left" } else { "left to right" }
                    ));
                }
            }
            // The bullets also stand where the engine orders them.
            for window in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                failures.extend(order_failures(kind, "secret", window, true));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-134 mask]\n{}",
            failures.join("\n")
        );
    });
}
