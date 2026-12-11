//! **A single-line field's caret stays inside the field** (card `w5-105a`).
//!
//! A single-line field starts where its WINDOW starts (the owner's ruling Q2),
//! so a Latin value in a right-to-left window stands against the field's
//! RIGHT edge. The caret is drawn from its x rightward, `CARET_WIDTH` wide:
//! flush against the right edge, the caret at the end of the line stood
//! outside the field (measured: the FindBar's query caret at [359, 360) in a
//! field ending at 359). The alignment leaves the caret its room
//! (`single_line_align_offset`: a line placed against the right edge stops a
//! caret's width short of it; a centred line never comes closer).
//!
//! The invariant, not a pixel: for Start, Center and End, in a left-to-right
//! and a right-to-left window, at a slack (the content width the line leaves
//! free) of 0, half a caret, one caret and two carets, the caret at EVERY
//! offset of the value lies inside the field's content box. Read from the
//! focused field's painted caret (`MockPainter`), for `TextField` and
//! `RichTextField`.
//!
//! RED before the fix: a line against the right edge put its end caret at the
//! content's right edge, one caret outside.
//!
//! A slack below one caret is not the alignment's to answer: no placement of
//! the line keeps its end caret inside, so the field's REVEAL (the
//! keep-the-caret-in-view scroll) must move the line — the second test. Both
//! fields reveal through the one `field_paragraph_cache::reveal_scroll`, which
//! counts the caret's width (card `w5-142`; before it, both fields' copies
//! counted the caret's x only — TextField's end caret stood 1 px into its
//! border, RichTextField's outside the field).
//!
//! The content box is each field's own, read from its paint: where a Start
//! line begins in a wide field (the declared border plus the padding).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::{LayoutDirection, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_style::TextAlign;
use openapp_text::{caret::TextModelRegistryImpl, CaretPos, EditHistory, RichStyle, StyledString};
use openapp_widget::{Renderable, Styled as _, Widget, WidgetArena};
use openapp_widgets::{rich_text_field, text_field};

use crate::common::on_main;

/// The fields' caret width.
const CARET: f32 = 1.0;
const VALUE: &str = "Hello";

/// Lay out and paint `field` FOCUSED at `width` in a window of `window`.
fn paint<W: Renderable + Widget>(
    field: &mut W,
    width: f32,
    window: LayoutDirection,
) -> Vec<PaintCall> {
    let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
    let _size = Size {
        width,
        height: 40.0,
    };
    let app_theme = std::rc::Rc::new(openapp_style::Theme::light());
    let fixture = openapp_widgets_testkit::PaintFixture::new(&app_theme);
    let style = fixture.computed_style().clone();
    let mut painter = MockPainter::new();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(id, openapp_widget::pseudo::FOCUS);
    let bounds = Rect::new(0.0, 0.0, width, 40.0);
    // Publish the exact focus, direction and cascade used by this fixture.
    geometry.publish_with_theme(
        field,
        bounds,
        style.clone(),
        app_theme.clone(),
        window,
        openapp_widget::pseudo::FOCUS,
    );
    openapp_signals::SignalRuntime::settle_derived();
    let geometry_ctx = openapp_widget::GeometryCtx::new_detached(
        &style,
        &app_theme,
        &arena,
        id,
        openapp_geo::Rect::new(0.0, 0.0, width, 40.0),
        1.0,
        window,
    );
    geometry_ctx.prepare_detached(field, bounds);
    openapp_signals::SignalRuntime::settle_derived();
    {
        let mut ctx = fixture.clone().scale_factor(1.0).direction(window).context(
            &mut painter as &mut dyn Painter,
            id,
            &arena,
        );
        geometry.paint_body(&mut ctx, field);
    }
    painter.calls
}

/// The painted caret: the narrow (< 3 px) `FillRect` of a focused field with
/// a collapsed caret.
fn caret(calls: &[PaintCall]) -> Option<Rect> {
    calls.iter().rev().find_map(|c| match c {
        PaintCall::FillRect { rect, .. } if rect.size.width < 3.0 => Some(*rect),
        _ => None,
    })
}

/// The `TextField` over [`VALUE`] with its caret at `at`, painted.
fn text_field_calls(
    align: TextAlign,
    at: usize,
    width: f32,
    window: LayoutDirection,
) -> Vec<PaintCall> {
    openapp_text::install_default_text_model_registry_factory();
    let mut field = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        VALUE.to_owned(),
    )))
    .text_align(align)
    .build();
    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);
    field
        .probe()
        .caret()
        .expect("caret")
        .set_position(CaretPos(at));
    paint(&mut field, width, window)
}

/// The `RichTextField` twin of [`text_field_calls`].
fn rich_field_calls(
    align: TextAlign,
    at: usize,
    width: f32,
    window: LayoutDirection,
) -> Vec<PaintCall> {
    openapp_text::install_default_text_model_registry_factory();
    let mut field = rich_text_field(StyledString::with_text(VALUE, RichStyle::plain()))
        .text_align(align)
        .build();
    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);
    field
        .probe()
        .caret()
        .expect("caret")
        .set_position(CaretPos(at));
    paint(&mut field, width, window)
}

const ALL_SLACKS: [(&str, f32); 4] = [
    ("0", 0.0),
    ("half a caret", CARET / 2.0),
    ("one caret", CARET),
    ("two carets", 2.0 * CARET),
];

fn sweep(
    name: &str,
    calls_for: fn(TextAlign, usize, f32, LayoutDirection) -> Vec<PaintCall>,
    slacks: &[(&str, f32)],
) -> Vec<String> {
    // The value's ink width and the field's content inset (its declared
    // border plus its padding: where a Start line in a left-to-right window
    // begins), from a field wide enough for any alignment.
    let wide = calls_for(TextAlign::Start, 0, 400.0, LayoutDirection::Ltr);
    let ink = wide
        .iter()
        .find_map(PaintCall::paragraph_intrinsic_size)
        .map(|s| s.width)
        .expect("the field drew its value");
    let inset = wide
        .iter()
        .find_map(|c| match c {
            PaintCall::DrawParagraph { origin, .. } => Some(origin.x),
            _ => None,
        })
        .expect("the field drew its value");
    let (pad_l, pad_r) = (inset, inset);
    let mut failures = Vec::new();
    for align in [TextAlign::Start, TextAlign::Center, TextAlign::End] {
        for window in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for &(slack_name, slack) in slacks {
                let width = pad_l + ink + slack + pad_r;
                let content = (pad_l, width - pad_r);
                for at in 0..=VALUE.chars().count() {
                    match caret(&calls_for(align, at, width, window)) {
                        Some(r) if r.origin.x >= content.0 - 0.01 && r.origin.x + r.size.width <= content.1 + 0.01 => {}
                        got => failures.push(format!(
                            "{name} {align:?} in a {window:?} window, slack {slack_name}: the caret at offset {at} is {got:?}; \
                             the content box is x {:.2}..{:.2}",
                            content.0, content.1
                        )),
                    }
                }
            }
        }
    }
    failures
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a single-line field's caret at every offset lies inside the field's content box — Start / Center / End × a left-to-right and a right-to-left window × a slack of 0, half a caret, one caret and two carets for TextField, of one and two carets for RichTextField (below one caret its reveal answers: the second test)
#[test]
fn the_caret_at_every_offset_stays_inside_the_field() {
    on_main(|| {
        let mut failures = sweep("TextField", text_field_calls, &ALL_SLACKS);
        failures.extend(sweep("RichTextField", rich_field_calls, &ALL_SLACKS[2..]));
        assert!(
            failures.is_empty(),
            "[w5-105a caret room] {} carets outside the field\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a RichTextField whose line leaves less than a caret's width of slack (0, half a caret) reveals its end caret inside the field, as TextField does — Start / Center / End × both window directions
#[test]
fn a_rich_field_keeps_its_end_caret_inside_when_the_line_leaves_less_than_a_caret() {
    on_main(|| {
        let failures = sweep("RichTextField", rich_field_calls, &ALL_SLACKS[..2]);
        assert!(
            failures.is_empty(),
            "[w5-105a → w5-142] RichTextField's reveal does not count the caret's width: {} end carets outside the field\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}
