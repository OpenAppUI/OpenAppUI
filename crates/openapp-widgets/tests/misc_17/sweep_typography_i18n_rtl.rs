//! **i18n / BiDi / RTL sweep across the four editable text widgets.**
//!
//! The owner's stated motivation for the whole single-line-alignment fix is
//! blunt: *"there are other languages than English."* This file is the
//! band-aid-immune witness for that claim. It exercises the four editable
//! widgets — [`TextField`], [`RichTextField`] (single-line, shaped at
//! `f32::INFINITY` + a paint-time alignment OFFSET) and [`TextArea`],
//! [`RichTextArea`] (multi-line, finite content width, `LayoutDirection::Auto` so
//! Skia's own paragraph alignment runs) — against real Arabic, Hebrew, Japanese
//! (CJK) and mixed-direction (BiDi) content, and asserts POSITIONS (painted ink
//! x-origin, caret x, resolved byte), never merely "did not panic".
//!
//! # What the two mechanisms are, and why the observables differ
//!
//! * **Single-line fields** shape their one line at `f32::INFINITY` with a forced
//!   `Start` + `Ltr` direction (the only geometry Skia can position glyphs /
//!   carets / hit-tests for at infinite width) and then apply a pure horizontal
//!   OFFSET at paint, computed from the content's TRUE UAX-9 first-strong base
//!   direction ([`openapp_text::paragraph_direction`]) via
//!   `field_paragraph_cache::single_line_align_offset`. An Arabic/Hebrew run
//!   resolves `Rtl`, so `Start` pins it to the RIGHT edge; the offset shifts the
//!   whole painted paragraph (and the caret, which rides `text_origin`) right.
//!   The observable is therefore the **painted paragraph origin.x** and the
//!   **caret x**, both of which move with the offset.
//!
//! * **Multi-line areas** shape at a FINITE content width with
//!   `LayoutDirection::Auto`, so Skia resolves the base direction itself and
//!   right-aligns an RTL paragraph INTERNALLY — the `DrawParagraph` origin stays
//!   pinned at the content origin while the GLYPHS (and the caret that rides
//!   their geometry) move within the box. The observable is therefore the
//!   **caret x** (`para.caret_rect(byte)`), which sits at the right edge for a
//!   right-aligned RTL line and at the left edge for an LTR one.
//!
//! # Non-vacuity by construction (why no arm is a tautology)
//!
//! Every RTL/BiDi arm is DIFFERENTIAL: it compares the RTL (or direction-flipped)
//! frame against the LTR frame produced by the SAME harness at the SAME width, so
//! a regression that left-pinned the RTL run (or dropped the offset / forced the
//! area's direction to `Ltr`) collapses the two onto each other and the assertion
//! fails. The CJK / `text_scale` arms are ratio compares that collapse to `1.0`
//! if the resolved size never reaches the shaper. No arm can pass while the
//! behavior it names is broken.
//!
//! # AP#18 revert-replay (the one-line reverts that flip these RED)
//!
//! * Single-line arms (§A, §B, §F origin) — make
//!   `field_paragraph_cache::single_line_align_offset` `return 0.0;` at its top:
//!   every RTL-right-edge, End-flips-left, and mixed-RTL-base-origin arm flips
//!   RED (the offset is what moves the ink), while the LTR-baseline halves stay
//!   green (their offset is already 0). **Executed and observed RED** (see the
//!   task report), then reverted.
//! * Area arms (§C) — change `TextArea::resolve_text_style` /
//!   `RichTextArea::resolve_text_style`'s `direction: LayoutDirection::Auto` to
//!   `Ltr`: an RTL area stops right-aligning, its byte-0 caret collapses onto the
//!   LTR left-edge caret, and the differential assertion flips RED.
//! * CJK / `text_scale` arms (§D, §E) — re-hardcode the shape to
//!   `DEFAULT_FONT_SIZE` (or drop the `text_scale` multiply): every ratio
//!   collapses to `1.0`.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions to make an unrelated change go green.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::{LayoutDirection, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::{AccessibilityPreferences, ComputedStyle, TextAlign};
use openapp_text::{caret::TextModelRegistryImpl, CaretPos, EditHistory, RichStyle, StyledString};
use openapp_widget::{Renderable, Runtime, Widget, WidgetArena};
use openapp_widgets::{
    column, rich_text_area, rich_text_field, text_area, text_field, RichTextField, TextField,
};

use common::on_main;
use openapp_widget::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

// ─── Fixture strings ─────────────────────────────────────────────────────

/// Arabic "مرحبا" — strong-RTL (UAX-9 first-strong resolves `Rtl`).
const ARABIC: &str = "\u{0645}\u{0631}\u{062D}\u{0628}\u{0627}";
/// Hebrew "שלום" — a SECOND strong-RTL script, a different Unicode block from
/// Arabic, so it independently exercises `paragraph_direction`'s `R` arm (Arabic
/// letters are `AL`; Hebrew letters are `R`).
const HEBREW: &str = "\u{05E9}\u{05DC}\u{05D5}\u{05DD}";
/// Japanese "日本語テキスト" — CJK, LTR, full-width glyphs. A pure-size probe.
const CJK: &str = "\u{65E5}\u{672C}\u{8A9E}\u{30C6}\u{30AD}\u{30B9}\u{30C8}";
/// Mixed run, LTR base (first strong is Latin `L`): "Hello مرحبا".
const MIXED_LTR_BASE: &str = "Hello \u{0645}\u{0631}\u{062D}\u{0628}\u{0627}";
/// Mixed run, RTL base (first strong is Arabic `AL`): "مرحبا Hello".
const MIXED_RTL_BASE: &str = "\u{0645}\u{0631}\u{062D}\u{0628}\u{0627} Hello";

/// The four editable widgets share this padding (`{top:4,right:6,bottom:4,left:6}`).
const PAD_L: f32 = 6.0;
const PAD_R: f32 = 6.0;
const PAD_TOP: f32 = 4.0;
/// The room a line placed against the RIGHT edge leaves its caret (w5-105a:
/// the caret at its end is drawn from its x rightward, `TextField::CARET_WIDTH`).
const CARET_ROOM: f32 = 1.0;

/// Single-line field width for the origin/caret arms — wide enough that short
/// RTL runs never overflow (so the alignment slack is positive).
const FIELD_W: f32 = 360.0;

/// Ratio tolerance for the size arms (Skia is sub-pixel exact at integer sizes).
const EPS: f32 = 0.02;

// ═══════════════════════════════════════════════════════════════════════════
// Shared harness — single-line fields (INFINITY shape + paint offset)
// ═══════════════════════════════════════════════════════════════════════════

/// Build a FOCUSED single-line [`TextField`] over `text` (optional `align`),
/// install the production caret at end-of-text, run layout + paint into a
/// `MockPainter` at width `FIELD_W`, and return the OWNED field + recorded calls.
/// The field is returned so a caller can drive the production hit-test
/// (`place_caret_at_for_test`) against the SAME painted geometry.
// A single-line field starts where the WINDOW starts, so each arm names its
// window.
fn paint_text_field(
    text: &str,
    align: Option<TextAlign>,
    window: LayoutDirection,
) -> (
    crate::editor_geometry_fixture::EditorFixture<TextField<EditHistory<openapp_text::GapBuffer>>>,
    Vec<PaintCall>,
) {
    openapp_text::install_default_text_model_registry_factory();

    let mut b = text_field(EditHistory::new(openapp_text::GapBuffer::from(text)));
    if let Some(a) = align {
        b = b.text_align(a);
    }
    let mut field = b.build();

    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);
    field
        .probe()
        .caret()
        .expect("caret installed post-register")
        .set_position(CaretPos(text.chars().count()));

    let (calls, geometry_owner) = drive_single_line_paint(&mut field, window);
    (
        crate::editor_geometry_fixture::EditorFixture::new(field, geometry_owner),
        calls,
    )
}

/// [`paint_text_field`]'s [`RichTextField`] twin.
fn paint_rich_field(
    text: &str,
    align: Option<TextAlign>,
    window: LayoutDirection,
) -> (
    crate::editor_geometry_fixture::EditorFixture<RichTextField<StyledString>>,
    Vec<PaintCall>,
) {
    openapp_text::install_default_text_model_registry_factory();

    let mut b = rich_text_field(StyledString::with_text(text, RichStyle::plain()));
    if let Some(a) = align {
        b = b.text_align(a);
    }
    let mut field = b.build();

    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);
    field
        .probe()
        .caret()
        .expect("caret installed post-register")
        .set_position(CaretPos(text.chars().count()));

    let (calls, geometry_owner) = drive_single_line_paint(&mut field, window);
    (
        crate::editor_geometry_fixture::EditorFixture::new(field, geometry_owner),
        calls,
    )
}

/// Lay out `field` at `FIELD_W × 40` and paint it FOCUSED into a fresh
/// `MockPainter`, returning the recorded calls. Shared by both single-line
/// widgets (their `Renderable::layout` + `Widget::paint` signatures match).
fn drive_single_line_paint<W: Renderable + Widget>(
    field: &mut W,
    window: LayoutDirection,
) -> (Vec<PaintCall>, openapp_widgets_testkit::FixtureGeometry) {
    let bounds_size = Size {
        width: FIELD_W,
        height: 40.0,
    };
    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);

    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let _style = style_fixture.computed_style().clone();

    let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
    let mut painter = MockPainter::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, openapp_widget::pseudo::FOCUS);
    {
        let mut paint_ctx = style_fixture
            .clone()
            .scale_factor(1.0)
            .direction(window)
            .context(&mut painter as &mut dyn Painter, widget_id, &arena);
        crate::editor_geometry_fixture::prepare_and_paint(
            field,
            &mut geometry_owner,
            &mut paint_ctx,
            bounds,
            bounds_size,
        );
    }
    (painter.calls, geometry_owner)
}

/// The x-origin of the first `DrawParagraph` — where the painter drew the ink.
fn paragraph_origin_x(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_origin)
        .map(|p| p.x)
        .expect("no DrawParagraph recorded — the field never shaped its text")
}

/// The intrinsic width of the first `DrawParagraph` — the shaped-glyph box.
fn ink_width(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_intrinsic_size)
        .map(|s| s.width)
        .expect("no DrawParagraph recorded")
}

/// The x of the narrow (<3px) caret `FillRect` a focused single-line field
/// paints. The background is a `FillRrect` and a collapsed caret paints no
/// selection, so the only thin `FillRect` is the caret.
fn caret_x(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .rev()
        .find_map(|c| match c {
            PaintCall::FillRect { rect, .. } if rect.size.width < 3.0 => Some(rect.origin.x),
            _ => None,
        })
        .expect("no narrow caret FillRect recorded — the focused field drew no caret")
}

// ═══════════════════════════════════════════════════════════════════════════
// Shared harness — multi-line areas (finite width, Skia Auto-direction align)
// ═══════════════════════════════════════════════════════════════════════════

/// Area harness geometry — wide enough that the short RTL runs never wrap, so a
/// right-aligned line has real slack.
const AREA_W: f32 = 400.0;
const AREA_H: f32 = 120.0;

/// Paint a FOCUSED [`TextArea`] over `text` (optional `align`) with the caret at
/// USV position `caret_pos`, and return the x of the caret's `FillRect`.
///
/// `TextArea` has zero padding, so the content spans `[0, AREA_W]`: a Start-LTR
/// caret at position 0 sits at ≈0; a Start-RTL (right-aligned) caret at position
/// 0 sits at ≈`AREA_W`.
fn text_area_caret_x(text: &str, align: Option<TextAlign>, caret_pos: usize) -> f32 {
    openapp_text::install_default_text_model_registry_factory();

    let mut b = text_area(EditHistory::new(openapp_text::GapBuffer::from(text)));
    if let Some(a) = align {
        b = b.text_align(a);
    }
    // The caret is reachable only via the `TextAreaHandle` (`caret()` lives on the
    // handle, not the widget). The builder's `handle()` shares the caret `Rc`
    // `build()` moves into the widget, so a `set_position` on it drives the SAME
    // caret the paint reads. Grab it BEFORE `build()` consumes the builder.
    let handle = b.handle();
    let mut area = b.build();

    let mut registry = TextModelRegistryImpl::new();
    area.probe().register_model(&mut registry);
    handle
        .caret()
        .expect("caret installed post-register")
        .set_position(CaretPos(caret_pos));

    area_caret_x_of(&mut area)
}

/// [`text_area_caret_x`]'s [`RichTextArea`] twin. `RichTextArea` has 6px L/R
/// padding, so the content spans `[PAD_L, AREA_W - PAD_R]`.
fn rich_area_caret_x(text: &str, align: Option<TextAlign>, caret_pos: usize) -> f32 {
    openapp_text::install_default_text_model_registry_factory();

    let mut b = rich_text_area(StyledString::with_text(text, RichStyle::plain()));
    if let Some(a) = align {
        b = b.text_align(a);
    }
    let mut area = b.build();

    let mut registry = TextModelRegistryImpl::new();
    area.probe().register_model(&mut registry);
    area.probe()
        .caret()
        .expect("caret installed post-register")
        .set_position(CaretPos(caret_pos));

    area_caret_x_of(&mut area)
}

/// Lay out `area` at `AREA_W × AREA_H`, paint it FOCUSED, and return the x of the
/// single 1px-wide caret `FillRect`. Shared by both area widgets.
fn area_caret_x_of<W: Renderable + Widget>(area: &mut W) -> f32 {
    let bounds_size = Size {
        width: AREA_W,
        height: AREA_H,
    };
    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);

    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let _style = style_fixture.computed_style().clone();

    let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
    let mut painter = MockPainter::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, openapp_widget::pseudo::FOCUS);
    {
        let mut paint_ctx = style_fixture.clone().scale_factor(1.0).context(
            &mut painter as &mut dyn Painter,
            widget_id,
            &arena,
        );
        crate::editor_geometry_fixture::prepare_and_paint(
            area,
            &mut geometry_owner,
            &mut paint_ctx,
            bounds,
            bounds_size,
        );
    }
    let carets: Vec<Rect> = painter
        .rect_fill_calls()
        .map(|(r, _)| r)
        .filter(|r| (r.size.width - 1.0).abs() < 0.01)
        .collect();
    assert_eq!(
        carets.len(),
        1,
        "expected exactly one 1px-wide caret FillRect; got {carets:?}"
    );
    carets[0].origin.x
}

// ═══════════════════════════════════════════════════════════════════════════
// Shared harness — runtime ink (font-size / text_scale ratios)
// ═══════════════════════════════════════════════════════════════════════════

/// Mount a plain [`TextField`] over `text` (with `font_size` override applied)
/// as the `Runtime` root under `theme`, run a real layout + paint, and return the
/// recorded `DrawParagraph` intrinsic size (THE INK). The field is wrapped in a
/// `column()` so the surrounding box does not bind the observable (the ink is the
/// shaped-glyph box, independent of the box the field is stretched into).
fn field_ink(seed: u64, text: &str, font_size: Option<f32>, theme: ComputedStyle) -> Size {
    openapp_text::install_default_text_model_registry_factory();

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let owned = String::from(text);
    let root: Box<dyn Widget> = runtime.scope_run(|| {
        let b = text_field(EditHistory::new(openapp_text::GapBuffer::from(owned)));
        let f = match font_size {
            Some(s) => b.font_size(s).build(),
            None => b.build(),
        };
        Box::new(column().child(f))
    });
    runtime.set_theme(theme);
    let (root_id, _h) = runtime.insert_dyn_scoped(root);
    runtime.set_root(root_id);

    runtime.layout(Size {
        width: 600.0,
        height: 300.0,
    });
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    let ink = painter
        .paragraph_calls()
        .map(|(_, s)| s)
        .next()
        .expect("no DrawParagraph recorded — the field never shaped its text");
    drop(runtime);
    ink
}

/// [`field_ink`] under the live accessibility `text_scale`, resetting the prefs
/// afterward so a sibling test on the shared worker cannot inherit the scale.
fn field_ink_at_scale(scale: f32, seed: u64, text: &str) -> Size {
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = scale;
    AccessibilityPreferences::set_system_for_test(prefs);
    let ink = field_ink(seed, text, None, ComputedStyle::root_default());
    AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
    ink
}

// ═══════════════════════════════════════════════════════════════════════════
// §A — Single-line RTL default-align sits at the RIGHT edge
//        (TextField + RichTextField × Arabic + Hebrew)
// ═══════════════════════════════════════════════════════════════════════════

/// Assert an RTL `text` under DEFAULT (`Start`) alignment sits at the RIGHT edge
/// of a single-line field, while an LTR string left-pins — the "there are other
/// languages than English" defect, generalised over both single-line widgets and
/// both RTL scripts.
///
/// `calls_for(text, align, window)` is the widget-specific painter
/// (`paint_text_field` / `paint_rich_field`, `.1`).
///
/// The RTL run is painted in an RTL window — where an Arabic or Hebrew
/// interface shows it — and the same run in an LTR window LEFT-pins (the field
/// is a control).
fn assert_rtl_field_right_edges(
    label: &str,
    rtl_text: &str,
    calls_for: impl Fn(&str, Option<TextAlign>, LayoutDirection) -> Vec<PaintCall>,
) {
    let ltr = calls_for("Hello", None, LayoutDirection::Ltr);
    let rtl = calls_for(rtl_text, None, LayoutDirection::Rtl);
    let rtl_in_ltr = calls_for(rtl_text, None, LayoutDirection::Ltr);
    let rtl_in_ltr_origin = paragraph_origin_x(&rtl_in_ltr);
    assert!(
        (rtl_in_ltr_origin - PAD_L).abs() < 2.0,
        "{label}: the RTL run ({rtl_text:?}) in a LEFT-to-right window must LEFT-pin at \
         PADDING.left ({PAD_L}) — a field starts where its window starts (w5-105a Q2); \
         got {rtl_in_ltr_origin}"
    );

    let ltr_origin = paragraph_origin_x(&ltr);
    let rtl_origin = paragraph_origin_x(&rtl);
    let rtl_ink = ink_width(&rtl);
    let rtl_right = rtl_origin + rtl_ink;
    let content_right = FIELD_W - PAD_R;

    eprintln!(
        "[i18n-rtl §A {label}] ltr_origin {ltr_origin} rtl_origin {rtl_origin} \
         rtl_ink {rtl_ink} rtl_right {rtl_right} content_right {content_right}"
    );
    assert!(
        (ltr_origin - PAD_L).abs() < 2.0,
        "{label}: an LTR string under default (Start) alignment must LEFT-pin at \
         PADDING.left ({PAD_L}); got {ltr_origin}"
    );
    assert!(
        rtl_ink > 5.0,
        "{label}: fixture sanity — the RTL run must have shaped real ink (got \
         {rtl_ink}); a degenerate ink would make the right-edge compare vacuous"
    );
    assert!(
        rtl_origin > ltr_origin + 20.0,
        "{label}: an RTL string ({rtl_text:?}) under DEFAULT alignment must sit \
         RIGHT of an LTR string's left-pinned origin — Start resolves to the RIGHT \
         edge under an RTL base direction; got rtl {rtl_origin} vs ltr \
         {ltr_origin}. Equal means the field LEFT-pinned the RTL run (the i18n \
         defect). AP#18: `single_line_align_offset` returning 0.0 flips this RED."
    );
    assert!(
        (rtl_right - (content_right - CARET_ROOM)).abs() < 2.0,
        "{label}: the RTL run's right edge must sit at the content right edge less \
         the caret's room (width - PADDING.right - {CARET_ROOM} = {}); got {rtl_right} (origin \
         {rtl_origin} + ink {rtl_ink})",
        content_right - CARET_ROOM
    );
}

#[test]
fn rtl_text_field_default_align_sits_at_right_edge() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            assert_rtl_field_right_edges("TextField/Arabic", ARABIC, |t, a, w| {
                paint_text_field(t, a, w).1
            });
            assert_rtl_field_right_edges("TextField/Hebrew", HEBREW, |t, a, w| {
                paint_text_field(t, a, w).1
            });
        });
    });
}

#[test]
fn rtl_rich_text_field_default_align_sits_at_right_edge() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            assert_rtl_field_right_edges("RichTextField/Arabic", ARABIC, |t, a, w| {
                paint_rich_field(t, a, w).1
            });
            assert_rtl_field_right_edges("RichTextField/Hebrew", HEBREW, |t, a, w| {
                paint_rich_field(t, a, w).1
            });
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// §B — Start / End resolve AGAINST the content direction (single-line)
//        Under RTL, Start == right and End == left (the mirror of LTR)
// ═══════════════════════════════════════════════════════════════════════════

/// Under an RTL base, `End` is the LOGICAL end = the LEFT edge (the mirror of
/// `Start`), and under an LTR base `End` is the RIGHT edge. This pins that the
/// alignment is resolved *relative to direction*, not to a fixed screen side —
/// so the SAME `.text_align(End)` produces OPPOSITE ink positions for LTR vs RTL
/// content.
// End resolves against the WINDOW's direction — the RTL arms are painted in an
// RTL window.
fn assert_end_resolves_against_direction(
    label: &str,
    calls_for: impl Fn(&str, Option<TextAlign>, LayoutDirection) -> Vec<PaintCall>,
) {
    // LTR + End → ink's RIGHT edge at the content right edge.
    let ltr_end = calls_for("Hello", Some(TextAlign::End), LayoutDirection::Ltr);
    let ltr_end_origin = paragraph_origin_x(&ltr_end);
    let ltr_end_right = ltr_end_origin + ink_width(&ltr_end);
    let content_right = FIELD_W - PAD_R;

    // RTL + End → ink's LEFT edge at the content left edge (PADDING.left).
    let rtl_end = calls_for(ARABIC, Some(TextAlign::End), LayoutDirection::Rtl);
    let rtl_end_origin = paragraph_origin_x(&rtl_end);

    // RTL + Start (default) → ink's RIGHT edge at the content right edge — the
    // opposite of RTL + End, proving End actually flipped the run.
    let rtl_start = calls_for(ARABIC, None, LayoutDirection::Rtl);
    let rtl_start_origin = paragraph_origin_x(&rtl_start);

    eprintln!(
        "[i18n-rtl §B {label}] ltr_end_right {ltr_end_right} (want {content_right}); \
         rtl_end_origin {rtl_end_origin} (want ~{PAD_L}); rtl_start_origin \
         {rtl_start_origin}"
    );
    assert!(
        (ltr_end_right - (content_right - CARET_ROOM)).abs() < 2.0,
        "{label}: `.text_align(End)` on LTR content must pin the ink's RIGHT edge \
         to the content right edge less the caret's room ({}); got {ltr_end_right}",
        content_right - CARET_ROOM
    );
    assert!(
        (rtl_end_origin - PAD_L).abs() < 2.0,
        "{label}: `.text_align(End)` on RTL content must pin the ink's LEFT edge to \
         PADDING.left ({PAD_L}) — End is the LOGICAL end, which is the LEFT edge \
         under RTL; got origin {rtl_end_origin}. A right-pinned origin means End \
         was resolved to a fixed screen side instead of against the base direction."
    );
    assert!(
        rtl_start_origin > rtl_end_origin + 20.0,
        "{label}: for RTL content, Start ({rtl_start_origin}) and End \
         ({rtl_end_origin}) must land on OPPOSITE edges — Start right, End left; \
         got Start not meaningfully right of End. Equal means the align keyword was \
         inert against the direction."
    );
}

#[test]
fn text_field_end_align_resolves_against_direction() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            assert_end_resolves_against_direction("TextField", |t, a, w| {
                paint_text_field(t, a, w).1
            });
        });
    });
}

#[test]
fn rich_text_field_end_align_resolves_against_direction() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            assert_end_resolves_against_direction("RichTextField", |t, a, w| {
                paint_rich_field(t, a, w).1
            });
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// §C — Multi-line areas: RTL default-align places the caret at the RIGHT edge
//        (TextArea + RichTextArea, Auto direction → Skia right-aligns)
// ═══════════════════════════════════════════════════════════════════════════

/// A multi-line area shapes at a FINITE content width with `LayoutDirection::Auto`,
/// so Skia resolves the base direction and right-aligns an RTL paragraph itself.
/// The `DrawParagraph` origin does not move (the paragraph fills the content box);
/// what moves is the GLYPH geometry, so the caret at USV position 0 — logically
/// BEFORE the first character — sits at the visual RIGHT for an RTL line and at
/// the visual LEFT for an LTR line.
///
/// `caret_x_for(text, align, pos)` is the widget-specific caret probe.
/// `[content_left, content_right]` is the widget's content span.
fn assert_area_rtl_caret_right(
    label: &str,
    rtl_text: &str,
    content_left: f32,
    content_right: f32,
    caret_x_for: impl Fn(&str, Option<TextAlign>, usize) -> f32,
) {
    // Caret at position 0 (before the first logical char).
    let ltr = caret_x_for("Hello", None, 0);
    let rtl = caret_x_for(rtl_text, None, 0);

    let mid = (content_left + content_right) / 2.0;
    eprintln!(
        "[i18n-rtl §C {label}] pos-0 caret: ltr {ltr} rtl {rtl} \
         (content [{content_left},{content_right}] mid {mid})"
    );
    assert!(
        ltr < content_left + (content_right - content_left) * 0.25,
        "{label}: an LTR line's position-0 caret must sit near the content LEFT \
         edge ({content_left}); got {ltr}"
    );
    assert!(
        rtl > mid,
        "{label}: an RTL line ({rtl_text:?}) under DEFAULT alignment must be \
         right-aligned by Skia (LayoutDirection::Auto), so its position-0 caret \
         (before the first logical char, which is at the visual RIGHT) sits in the \
         RIGHT half of the content box (> {mid}); got {rtl}. A left caret means the \
         area shaped with a forced Ltr direction and never right-aligned the RTL \
         run. AP#18: `resolve_text_style`'s `direction: Auto` → `Ltr` flips this RED."
    );
    assert!(
        rtl > ltr + 100.0,
        "{label}: the RTL position-0 caret ({rtl}) must sit far RIGHT of the LTR \
         one ({ltr}) — the whole point of BiDi alignment; got a gap under 100px, \
         which means the two directions rendered at the same edge."
    );
}

#[test]
fn rtl_text_area_default_align_places_caret_at_right_edge() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            // Base TextArea: zero padding, content spans [0, AREA_W].
            assert_area_rtl_caret_right("TextArea/Arabic", ARABIC, 0.0, AREA_W, text_area_caret_x);
            assert_area_rtl_caret_right("TextArea/Hebrew", HEBREW, 0.0, AREA_W, text_area_caret_x);
        });
    });
}

#[test]
fn rtl_rich_text_area_default_align_places_caret_at_right_edge() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            // RichTextArea: 6px L/R padding, content spans [PAD_L, AREA_W - PAD_R].
            assert_area_rtl_caret_right(
                "RichTextArea/Arabic",
                ARABIC,
                PAD_L,
                AREA_W - PAD_R,
                rich_area_caret_x,
            );
            assert_area_rtl_caret_right(
                "RichTextArea/Hebrew",
                HEBREW,
                PAD_L,
                AREA_W - PAD_R,
                rich_area_caret_x,
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// §D — A CJK string shapes at the resolved size
// ═══════════════════════════════════════════════════════════════════════════

/// A CJK (Japanese) run must scale with `.font_size(..)` exactly like Latin text
/// — the shaper reaches full-width glyphs the same as proportional ones. The
/// ratio collapses to `1.0` if paint re-hardcodes `DEFAULT_FONT_SIZE`.
#[test]
fn cjk_field_shapes_at_the_resolved_font_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let theme = ComputedStyle::root_default();
            let default = field_ink(0xE001, CJK, None, theme.clone());
            let big = field_ink(0xE002, CJK, Some(24.0), theme);

            eprintln!("[i18n-rtl §D] CJK ink: 14pt {default:?} -> 24pt {big:?}");
            assert!(
                default.width > 20.0,
                "fixture sanity: the CJK run must shape real ink at 14pt (got \
                 {}); a degenerate width would make the ratio vacuous",
                default.width
            );
            let r = big.width / default.width;
            assert!(
                (r - 24.0 / 14.0).abs() < 0.05,
                "a CJK string under `.font_size(24.0)` must shape 24/14× as wide as \
                 the 14pt default (ratio ≈ {:.3}); got {r} ({} vs {}). 1.0 means the \
                 resolved size never reached the shaper for CJK content.",
                24.0 / 14.0,
                big.width,
                default.width
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// §E — The accessibility text_scale resizes an RTL field like an LTR one
// ═══════════════════════════════════════════════════════════════════════════

/// The macOS "larger text" preference must resize an Arabic field by the SAME
/// factor it resizes a Latin field — the low-vision accessibility path is
/// language-agnostic. Both ratios must equal the scale; if the RTL field were
/// left frozen, its ratio would diverge from the LTR one.
#[test]
fn text_scale_resizes_an_rtl_field_like_an_ltr_field() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let scale = 1.5_f32;

            let ltr_1x = field_ink_at_scale(1.0, 0xE011, "Hello");
            let ltr_15x = field_ink_at_scale(scale, 0xE012, "Hello");
            let rtl_1x = field_ink_at_scale(1.0, 0xE013, ARABIC);
            let rtl_15x = field_ink_at_scale(scale, 0xE014, ARABIC);

            let ltr_r = ltr_15x.width / ltr_1x.width;
            let rtl_r = rtl_15x.width / rtl_1x.width;
            eprintln!("[i18n-rtl §E] text_scale {scale}: ltr ratio {ltr_r} rtl ratio {rtl_r}");
            assert!(
                rtl_1x.width > 5.0,
                "fixture sanity: the RTL field must shape real ink at 1.0× (got {})",
                rtl_1x.width
            );
            assert!(
                (ltr_r - scale).abs() < EPS,
                "sanity: the LTR field must scale by {scale}×; got {ltr_r}"
            );
            assert!(
                (rtl_r - scale).abs() < EPS,
                "an Arabic field at text_scale={scale} must scale by {scale}× (got \
                 {rtl_r}) — the same as the Latin field ({ltr_r}). A frozen RTL \
                 field would leave a low-vision Arabic user with unscaled text \
                 while their Latin UI grew."
            );
            assert!(
                (rtl_r - ltr_r).abs() < EPS,
                "the RTL and LTR scale factors must MATCH ({rtl_r} vs {ltr_r}) — \
                 accessibility scaling is language-agnostic"
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// §F — Mixed LTR+RTL (BiDi) content does not panic and the caret is placed sanely
// ═══════════════════════════════════════════════════════════════════════════

/// A mixed run's Start-alignment offset follows the UAX-9 first-strong base
/// direction: "Hello مرحبا" (Latin first) resolves LTR and left-pins, while
/// "مرحبا Hello" (Arabic first) resolves RTL and right-shifts. On BOTH, the
/// end-of-text caret must land inside the content box (a "sane" placement) and a
/// centre click must resolve to a valid byte without panicking.
///
/// `calls_for` / `place_center` are the widget-specific painter + hit-test.
///
/// Placed by the WINDOW — the Latin-first run in an LTR window, the Arabic-first
/// run in an RTL window (where each is typed).
fn assert_mixed_bidi_sane(
    label: &str,
    calls_for: impl Fn(&str, Option<TextAlign>, LayoutDirection) -> Vec<PaintCall>,
    place_center: impl Fn(&str, LayoutDirection) -> Option<usize>,
) {
    let content_left = PAD_L;
    let content_right = FIELD_W - PAD_R;

    // LTR base: Start left-pins (offset 0).
    let ltr_base = calls_for(MIXED_LTR_BASE, None, LayoutDirection::Ltr);
    let ltr_origin = paragraph_origin_x(&ltr_base);
    let ltr_ink = ink_width(&ltr_base);
    let ltr_caret = caret_x(&ltr_base);

    // RTL base: Start right-shifts (offset = slack).
    let rtl_base = calls_for(MIXED_RTL_BASE, None, LayoutDirection::Rtl);
    let rtl_origin = paragraph_origin_x(&rtl_base);
    let rtl_caret = caret_x(&rtl_base);

    eprintln!(
        "[i18n-rtl §F {label}] LTR-base: origin {ltr_origin} ink {ltr_ink} caret \
         {ltr_caret}; RTL-base: origin {rtl_origin} caret {rtl_caret}; content \
         [{content_left},{content_right}]"
    );

    // 1. Real ink shaped (not a degenerate/empty paragraph).
    assert!(
        ltr_ink > 20.0,
        "{label}: fixture sanity — the mixed run must shape real ink; got {ltr_ink}"
    );

    // 2. Base direction reaches the offset: LTR-base left-pins, RTL-base shifts right.
    assert!(
        (ltr_origin - content_left).abs() < 2.0,
        "{label}: a mixed run with an LTR base ({MIXED_LTR_BASE:?}) must LEFT-pin \
         at PADDING.left ({content_left}) under Start; got {ltr_origin}"
    );
    assert!(
        rtl_origin > ltr_origin + 20.0,
        "{label}: a mixed run with an RTL base ({MIXED_RTL_BASE:?}) must sit RIGHT \
         of the LTR-base origin — its first-strong char is Arabic, so Start \
         resolves RTL; got rtl {rtl_origin} vs ltr {ltr_origin}. Equal means the \
         BiDi base direction never reached the alignment offset."
    );

    // 3. The caret is placed SANELY — inside the content box on both bases.
    for (base, cx) in [("LTR-base", ltr_caret), ("RTL-base", rtl_caret)] {
        assert!(
            cx.is_finite() && cx >= content_left - 1.0 && cx <= content_right + 1.0,
            "{label}/{base}: the end-of-text caret must land inside the content box \
             [{content_left},{content_right}] (a sane placement); got {cx}. An \
             out-of-box or non-finite caret would be the degenerate x=0 / NaN bug \
             the forced-Ltr shaping exists to prevent."
        );
    }

    // 4. A centre click resolves to a valid byte — no panic in the BiDi hit-test.
    for (text, window) in [
        (MIXED_LTR_BASE, LayoutDirection::Ltr),
        (MIXED_RTL_BASE, LayoutDirection::Rtl),
    ] {
        let byte = place_center(text, window);
        let byte =
            byte.unwrap_or_else(|| panic!("{label}: centre click on {text:?} resolved no byte"));
        assert!(
            byte <= text.len(),
            "{label}: the resolved caret byte {byte} for {text:?} must be within \
             the text length ({}) — a BiDi hit-test that ran off the end would be a \
             panic-or-corruption bug",
            text.len()
        );
    }
}

#[test]
fn mixed_bidi_text_field_paints_and_places_caret_sanely() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            assert_mixed_bidi_sane(
                "TextField",
                |t, a, w| paint_text_field(t, a, w).1,
                |t, w| {
                    let (field, _c) = paint_text_field(t, None, w);
                    field
                        .place_caret_at_for_test(openapp_geo::space::Point::new(
                            FIELD_W / 2.0,
                            PAD_TOP + 8.0,
                        ))
                        .then(|| {
                            field
                                .probe()
                                .caret()
                                .expect("caret")
                                .position_signal()
                                .get()
                                .0
                        })
                },
            );
        });
    });
}

#[test]
fn mixed_bidi_rich_text_field_paints_and_places_caret_sanely() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            assert_mixed_bidi_sane(
                "RichTextField",
                |t, a, w| paint_rich_field(t, a, w).1,
                |t, w| {
                    let (field, _c) = paint_rich_field(t, None, w);
                    field
                        .place_caret_at_for_test(openapp_geo::space::Point::new(
                            FIELD_W / 2.0,
                            PAD_TOP + 8.0,
                        ))
                        .then(|| {
                            field
                                .probe()
                                .caret()
                                .expect("caret")
                                .position_signal()
                                .get()
                                .0
                        })
                },
            );
        });
    });
}
