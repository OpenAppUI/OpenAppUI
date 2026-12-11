//! **A click at the painted caret keeps the caret where it is — in Arabic
//! text too** (card `w5-141`).
//!
//! An editor paints its caret where `caret_rect` says and places a click where
//! the hit test says. For every caret position of an Arabic line the caret is
//! painted, then clicked a quarter pixel to its LEFT (inside the character the
//! caret stands before: in a right-to-left run that character lies left of its
//! leading edge; at the end of the text, left of the line, which the hit test
//! answers with the end). The caret must not move. A left-to-right twin is the
//! control.
//!
//! The fields' paragraph takes a left-to-right base whatever its text (w5-134),
//! so "حفظ التغييرات" in a field is a right-to-left run inside a left-to-right
//! line: its first character stands at the line's RIGHT end, its last at the
//! left end — and a click left of the line lands on the text's end.
//!
//! Driven through the editors' own click path (`place_caret_at_for_test`,
//! `caret_at_point_for_test`) against the painted caret (`MockPainter` /
//! `caret_local_rect_for_test`), for TextField, RichTextField and
//! RichDocArea.
//!
//! RED before the card: the caret stands on a character's LEFT edge whatever
//! its direction, and the hit test reads the line left to right.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::{LayoutDirection, Size, WidgetId};
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_text::{
    caret::TextModelRegistryImpl, BytePos, CaretPos, DocCaret, EditHistory, RichDocModel,
    RichStyle, StyledString,
};
use openapp_widget::{Renderable, Widget, WidgetArena};
use openapp_widgets::{rich_doc_area_shared, rich_text_field, text_field};

use crate::common::on_main;

const ARABIC: &str = "\u{062D}\u{0641}\u{0638} \u{0627}\u{0644}\u{062A}\u{063A}\u{064A}\u{064A}\u{0631}\u{0627}\u{062A}";
const LATIN: &str = "Save changes";
const WIDTH: f32 = 300.0;
/// Where the click lands relative to the painted caret: a quarter pixel left.
const NUDGE: f32 = 0.25;

/// Lay out and paint `field` FOCUSED at [`WIDTH`] in a left-to-right window.
fn paint<W: Renderable + Widget>(
    field: &mut W,
    geometry: &mut openapp_widgets_testkit::FixtureGeometry,
) -> Vec<PaintCall> {
    let width = WIDTH;
    let window = LayoutDirection::Ltr;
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

/// The painted caret: the narrow (< 3 px) `FillRect` of a focused field.
fn caret(calls: &[PaintCall]) -> Option<Rect> {
    calls.iter().rev().find_map(|c| match c {
        PaintCall::FillRect { rect, .. } if rect.size.width < 3.0 => Some(*rect),
        _ => None,
    })
}

/// For every caret position of `value` in a field: paint, click a quarter
/// pixel left of the painted caret, read the caret back.
fn field_sweep<W: Renderable + Widget>(
    name: &str,
    value: &str,
    build: impl Fn() -> W,
    set: impl Fn(&W, usize),
    get: impl Fn(&W) -> usize,
    click: impl Fn(&W, Point) -> bool,
) -> Vec<String> {
    let mut failures = Vec::new();
    for at in 0..=value.chars().count() {
        let mut field = build();
        set(&field, at);
        // Keep the same owner live through the subsequent click and caret read.
        let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
        let Some(r) = caret(&paint(&mut field, &mut geometry)) else {
            failures.push(format!(
                "{name} {value:?}: no caret painted at position {at}"
            ));
            continue;
        };
        let _ = click(
            &field,
            Point::new(r.origin.x - NUDGE, r.origin.y + r.size.height / 2.0),
        );
        let now = get(&field);
        if now != at {
            failures.push(format!(
                "{name} {value:?}: the caret at position {at} is painted at x {:.2}; a click there moves it to {now}",
                r.origin.x
            ));
        }
    }
    failures
}

fn text_field_sweep(value: &str) -> Vec<String> {
    field_sweep(
        "TextField",
        value,
        || {
            openapp_text::install_default_text_model_registry_factory();
            let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(
                value.to_owned(),
            )))
            .build();
            let mut registry = TextModelRegistryImpl::new();
            field.probe().register_model(&mut registry);
            field
        },
        |f, at| f.probe().caret().expect("caret").set_position(CaretPos(at)),
        |f| f.probe().caret().expect("caret").peek_position().0,
        |f, p| f.place_caret_at_for_test(p),
    )
}

fn rich_field_sweep(value: &str) -> Vec<String> {
    field_sweep(
        "RichTextField",
        value,
        || {
            openapp_text::install_default_text_model_registry_factory();
            let field = rich_text_field(StyledString::with_text(value, RichStyle::plain())).build();
            let mut registry = TextModelRegistryImpl::new();
            field.probe().register_model(&mut registry);
            field
        },
        |f, at| f.probe().caret().expect("caret").set_position(CaretPos(at)),
        |f| f.probe().caret().expect("caret").peek_position().0,
        |f, p| f.place_caret_at_for_test(p),
    )
}

/// The RichDocArea twin: one paragraph, every char boundary.
fn doc_sweep(value: &str) -> Vec<String> {
    let mut failures = Vec::new();
    let bounds = Rect::new(0.0, 0.0, WIDTH, 200.0);
    for b in value.char_indices().map(|(i, _)| i).chain([value.len()]) {
        let mut m = RichDocModel::new();
        m.push_paragraph(value, RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m));
        let mut geo = openapp_widgets_testkit::FixtureGeometry::default();
        let want = DocCaret {
            block: 0,
            pos: BytePos(b),
        };
        area.handle().set_caret(want);
        geo.prepare(&mut area, bounds);
        {
            let mut painter = MockPainter::new();
            let theme = openapp_style::Theme::light();
            let arena = WidgetArena::new();
            let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
            let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut painter as &mut dyn Painter,
                &theme,
                1.0,
                id,
                &arena,
            );
            area.paint(&mut ctx, bounds);
        }
        let Some(r) = area.probe().caret_local_rect() else {
            failures.push(format!("RichDocArea {value:?}: no caret rect at byte {b}"));
            continue;
        };
        let got = area.caret_at_point_for_test(Point::new(
            r.origin.x - NUDGE,
            r.origin.y + r.size.height / 2.0,
        ));
        if got != Some(want) {
            failures.push(format!(
                "RichDocArea {value:?}: the caret at byte {b} is painted at x {:.2}; a click there answers {got:?}",
                r.origin.x
            ));
        }
    }
    failures
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=for every caret position of an Arabic line in TextField, RichTextField and RichDocArea, a click a quarter pixel left of the PAINTED caret (inside the character the caret stands before, or left of the line at the text's end) keeps the caret where it is — the caret stands on its character's leading edge and the hit test answers by the character's direction
#[test]
fn in_arabic_a_click_at_the_painted_caret_keeps_it() {
    on_main(|| {
        let mut failures = Vec::new();
        failures.extend(text_field_sweep(ARABIC));
        failures.extend(rich_field_sweep(ARABIC));
        failures.extend(doc_sweep(ARABIC));
        assert!(
            failures.is_empty(),
            "[w5-141] a click at the painted caret moves it in Arabic text: {} positions\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=CONTROL — the same sweep on a Latin line, clicked a quarter pixel RIGHT of the painted caret (inside the character the caret stands before; at the end, right of the line): the caret stays
#[test]
fn in_latin_a_click_at_the_painted_caret_keeps_it() {
    on_main(|| {
        // The Latin twin nudges RIGHT: a left-to-right character lies right of
        // its leading edge. Mirror the value's positions through a wrapper
        // that shifts the click by two nudges.
        let mut failures = Vec::new();
        for (name, sweep) in [
            ("TextField", text_field_sweep_ltr as fn(&str) -> Vec<String>),
            ("RichTextField", rich_field_sweep_ltr),
        ] {
            let f = sweep(LATIN);
            if !f.is_empty() {
                failures.push(format!("{name}:\n{}", f.join("\n")));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-141 control]\n{}",
            failures.join("\n")
        );
    });
}

fn text_field_sweep_ltr(value: &str) -> Vec<String> {
    field_sweep(
        "TextField",
        value,
        || {
            openapp_text::install_default_text_model_registry_factory();
            let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(
                value.to_owned(),
            )))
            .build();
            let mut registry = TextModelRegistryImpl::new();
            field.probe().register_model(&mut registry);
            field
        },
        |f, at| f.probe().caret().expect("caret").set_position(CaretPos(at)),
        |f| f.probe().caret().expect("caret").peek_position().0,
        |f, p| f.place_caret_at_for_test(Point::new(p.x + 2.0 * NUDGE, p.y)),
    )
}

fn rich_field_sweep_ltr(value: &str) -> Vec<String> {
    field_sweep(
        "RichTextField",
        value,
        || {
            openapp_text::install_default_text_model_registry_factory();
            let field = rich_text_field(StyledString::with_text(value, RichStyle::plain())).build();
            let mut registry = TextModelRegistryImpl::new();
            field.probe().register_model(&mut registry);
            field
        },
        |f, at| f.probe().caret().expect("caret").set_position(CaretPos(at)),
        |f| f.probe().caret().expect("caret").peek_position().0,
        |f, p| f.place_caret_at_for_test(Point::new(p.x + 2.0 * NUDGE, p.y)),
    )
}
