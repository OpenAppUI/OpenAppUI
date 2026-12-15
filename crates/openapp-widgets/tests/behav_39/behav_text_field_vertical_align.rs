//! **TextField opt-in vertical alignment of the line (`vertical_align`).**
//!
//! A `TextField`'s `Renderable::layout` reserves a ONE-ROW intrinsic height, but
//! a parent can stretch the box (a fixed-height row, a taller sibling). Before
//! this option the single line always painted at `bounds.top + PADDING.top` — so
//! in a taller box the text rode high with all the empty space below it.
//!
//! `TextFieldBuilder::vertical_align(VerticalAlign::Center | Bottom)` places the
//! field's RESERVED LINE BOX within the PADDED content box `[PADDING.top, box_h −
//! PADDING.bottom]`: `Center` splits the slack evenly, `Bottom` pins to the
//! bottom (respecting the bottom pad). The default (`Top`) is unchanged.
//!
//! # The line box is the caret bar, NOT the tight shaped ink
//!
//! The field reserves a line box of `resolved_font_size × LINE_HEIGHT_FACTOR`
//! (`1.4` by default) for its intrinsic height AND draws the caret bar to span
//! exactly that box. The shaped paragraph's own intrinsic height is the font's
//! NATURAL line box (`≈ font` for the default face) — strictly SHORTER than the
//! reserved `1.4×` box. Vertical alignment therefore centers the RESERVED LINE
//! BOX (== the caret bar), so the caret sits symmetrically in the content box.
//!
//! Centering the shorter shaped ink instead (the pre-fix behavior) left the
//! taller caret bar — pinned at the same top as the ink — hanging BELOW the
//! centered ink, riding the box's bottom edge. That asymmetry is what
//! [`center_caret_is_vertically_symmetric`] pins.
//!
//! # The band-aid-immune observables
//!
//! Each arm drives a FOCUSED stand-alone `text_field(..)` paint into a
//! `MockPainter` (the same harness `behav_text_field_hscroll.rs` uses) and reads:
//!
//! * **the ink origin** — the `DrawParagraph` origin y;
//! * **the caret rect** — the narrow (`CARET_WIDTH`) `FillRect` a focused field
//!   paints, whose height is the reserved line box and whose top rides the ink.
//!
//! The box is `BOX_H` (well over one row) so `Top` / `Center` / `Bottom` land at
//! clearly-different y's; the expected placement is computed FROM the measured
//! caret-bar height + the known padding, so it survives a font-metric tweak.
//!
//! # AP#18 revert-replay
//!
//! In `TextField::paint`, restore the vertical-align basis from the reserved line
//! box (`caret_height`) back to the shaped paragraph intrinsic
//! (`para.intrinsic_size().height`) in the `v_off` computation, and
//! `center_caret_is_vertically_symmetric` flips RED (the taller caret bar rides
//! low again — its bottom gap shrinks below its top gap), together with
//! `center_centers_the_reserved_line_box` and
//! `bottom_pins_the_reserved_line_box`. `top_is_unchanged` stays GREEN (the
//! default `Top` resolves `v_off == PADDING.top` regardless of the basis,
//! byte-identical).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::WidgetId;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_signals::SignalScope;
use openapp_text::{caret::TextModelRegistryImpl, CaretPos, EditHistory};
use openapp_widget::{Renderable, Widget, WidgetArena};
use openapp_widgets::{text_field, TextField, VerticalAlign};

use common::on_main;

/// `TextField::PADDING` mirrored for the content-rect math (top/bottom = 4/4).
const PAD_TOP: f32 = 4.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;
const PAD_BOTTOM: f32 = 4.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;

/// A comfortable width so the short body fits on one line (no scroll).
const WIDTH: f32 = 200.0;

/// The box is 60px tall over a one-row (~27.6px incl. padding) intrinsic — so
/// there is ~32px of slack for `Center` / `Bottom` to distribute.
const BOX_H: f32 = 60.0;

/// Build a FOCUSED field with the given vertical alignment.
fn focused_field(
    text: &str,
    valign: VerticalAlign,
) -> (
    TextField<EditHistory<openapp_text::GapBuffer>>,
    impl std::ops::Deref<Target = WidgetArena>,
    WidgetId,
    Rect,
) {
    openapp_text::install_default_text_model_registry_factory();

    let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(text)))
        .vertical_align(valign)
        .build();

    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);

    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, WIDTH, BOX_H);
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, openapp_widget::pseudo::FOCUS);
    (field, arena, widget_id, bounds)
}

fn paint_frame(
    field: &mut TextField<EditHistory<openapp_text::GapBuffer>>,
    arena: &WidgetArena,
    widget_id: WidgetId,
    bounds: Rect,
) -> Vec<PaintCall> {
    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let _style = style_fixture.computed_style().clone();

    let mut painter = MockPainter::new();
    let mut paint_ctx = style_fixture.clone().scale_factor(1.0).context(
        &mut painter as &mut dyn Painter,
        widget_id,
        arena,
    );
    // Explicit detached preparation uses the SAME focus/theme inputs as paint.
    let geometry_source = openapp_signals::Signal::new(Some(bounds));
    field
        .geometry()
        .expect("geometry declaration")
        .bind(geometry_source.read_only());
    let geometry_ctx = {
        let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
            openapp_geo::space::Window,
        > = detached_canvas_viewport(bounds);
        let __geometry_ctx_migration_0_theme: &openapp_style::ComputedStyle = &paint_ctx.theme;
        let __geometry_ctx_migration_0_app_theme: &openapp_style::Theme = paint_ctx.app_theme();
        let __geometry_ctx_migration_0_arena: &openapp_widget::WidgetArena = paint_ctx.arena;
        let __geometry_ctx_migration_0_widget_id: openapp_geo::WidgetId = widget_id;
        let __geometry_ctx_migration_0_scale_factor: f32 = 1.0;
        let __geometry_ctx_migration_0_direction: openapp_geo::LayoutDirection =
            openapp_geo::LayoutDirection::Ltr;
        openapp_widget::GeometryCtx::new_detached(
            __geometry_ctx_migration_0_theme,
            __geometry_ctx_migration_0_app_theme,
            __geometry_ctx_migration_0_arena,
            __geometry_ctx_migration_0_widget_id,
            __geometry_ctx_migration_0_viewport,
            __geometry_ctx_migration_0_scale_factor,
            __geometry_ctx_migration_0_direction,
        )
    };
    field.prepare_geometry(&geometry_ctx, bounds);
    field.paint(&mut paint_ctx, bounds);
    painter.calls
}

fn paragraph_origin_y(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_origin)
        .map(|p| p.y)
        .expect("no DrawParagraph recorded — the field never shaped its text")
}

fn ink_height(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_intrinsic_size)
        .map(|s| s.height)
        .expect("no DrawParagraph recorded")
}

/// The narrow (`CARET_WIDTH`) caret `FillRect` a focused field paints.
fn caret_rect(calls: &[PaintCall]) -> Rect {
    calls
        .iter()
        .rev()
        .find_map(|c| match c {
            PaintCall::FillRect { rect, .. } if rect.size.width < 3.0 => Some(*rect),
            _ => None,
        })
        .expect("no narrow caret FillRect recorded — the focused field drew no caret")
}

/// **Arm 1 — the default (`Top`) anchors the LINE BOX at `PADDING.top`; the
/// tighter shaped INK is centered INSIDE that line box.**
///
/// The caret (== the line box) still rides `PADDING.top` exactly as before.
/// The glyph ink is no longer top-pinned inside the line box: anchoring it at
/// the line-box top dropped ALL the leading below the glyphs, so a natural-
/// height field's text read ~3px high against sibling 28px controls (the
/// Support-Desk "subject text isn't centered" finding). The ink now sits at
/// `line_box_top + (line_box_h − ink_h)/2`.
#[test]
fn top_is_unchanged() {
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
            let (mut field, arena, id, bounds) = focused_field("Hello", VerticalAlign::Top);
            let caret = field.probe().caret().expect("caret installed");
            caret.set_position(CaretPos("Hello".chars().count()));

            let calls = paint_frame(&mut field, &arena, id, bounds);
            let origin_y = paragraph_origin_y(&calls);
            let ink_h = ink_height(&calls);
            let cr = caret_rect(&calls);
            let expected_caret = bounds.origin.y + PAD_TOP;
            let expected_ink = expected_caret + (cr.size.height - ink_h) / 2.0;

            eprintln!(
                "[TF-valign] top: origin_y {origin_y} expected_ink {expected_ink} caret_y {}",
                cr.origin.y
            );

            assert!(
                (cr.origin.y - expected_caret).abs() < 1.0,
                "Top's caret (line box) must sit at bounds.top + PADDING.top \
                 ({expected_caret}); got {}",
                cr.origin.y
            );
            assert!(
                (origin_y - expected_ink).abs() < 1.0,
                "Top must center the shaped ink inside the line box at {expected_ink}; \
                 got {origin_y} (line-box-top-pinned ink is the pre-fix ~3px-high defect)"
            );
        });
    });
}

/// **Arm 2 — `Center` centers the RESERVED LINE BOX (the caret bar) in the
/// padded content box.**
///
/// The centered block is the reserved line box (`resolved_font_size × 1.4` — the
/// caret bar height `cr.size.height`), NOT the shorter shaped ink. So the line's
/// top drops by `(content_box_h − line_box_h)/2` and the caret rides that top.
#[test]
fn center_centers_the_reserved_line_box() {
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
            let (mut field, arena, id, bounds) = focused_field("Hello", VerticalAlign::Center);
            let caret = field.probe().caret().expect("caret installed");
            caret.set_position(CaretPos("Hello".chars().count()));

            let calls = paint_frame(&mut field, &arena, id, bounds);
            let ink_h = ink_height(&calls);
            let origin_y = paragraph_origin_y(&calls);
            let cr = caret_rect(&calls);
            // The reserved line box == the painted caret-bar height (font-robust:
            // read it back off the caret, never a hardcoded metric).
            let line_box_h = cr.size.height;

            // Fixture — card `w5-172`: the reserved line box (caret bar) IS the
            // shaped line (the one line-height rule), so the caret can no longer
            // ride low against a shorter ink.
            assert!(
                (line_box_h - ink_h).abs() < 0.01,
                "fixture: the caret bar ({line_box_h}) must be the shaped line box \
                 ({ink_h}) — one line box (w5-172)"
            );

            // Aligned within the PADDED content box, then + PADDING.top. The
            // CARET (line box) takes the centered anchor; the tighter shaped
            // INK is additionally centered INSIDE the line box.
            let content_box_h = bounds.size.height - PAD_TOP - PAD_BOTTOM;
            let expected_caret = bounds.origin.y + PAD_TOP + (content_box_h - line_box_h) / 2.0;
            // w5-172: the ink rides the line box exactly as at `Top` (the label
            // door's CapBand placement inside the line box).
            let expected_ink = expected_caret + top_ink_offset();

            eprintln!(
                "[TF-valign] center: ink_h {ink_h} line_box_h {line_box_h} origin_y {origin_y} \
                 expected_ink {expected_ink} caret_y {}",
                cr.origin.y
            );

            assert!(
                (cr.origin.y - expected_caret).abs() < 1.0,
                "Center must center the RESERVED LINE BOX (the caret bar) at \
                 {expected_caret}; got caret {}",
                cr.origin.y
            );
            assert!(
                (origin_y - expected_ink).abs() < 1.0,
                "Center's shaped ink must be centered inside the line box at \
                 {expected_ink}; got {origin_y}"
            );
            // Genuinely moved down off the top pad.
            assert!(
                origin_y > bounds.origin.y + PAD_TOP + 5.0,
                "Center must drop the line below PADDING.top; got {origin_y}"
            );
        });
    });
}

/// **Arm 3 (THE headline) — `Center`'s caret bar is VERTICALLY SYMMETRIC in the
/// padded content box.**
///
/// The user-visible invariant: a focused, centered single-line field's caret
/// sits with equal gap above and below inside the content box — it does NOT ride
/// the bottom edge. Pre-fix, the taller caret bar (top-pinned to the centered
/// SHORTER ink) hung below the ink, so its bottom gap was smaller than its top
/// gap by exactly `caret_bar − ink` (`≈ 5.6px` at the default 14pt/1.4 metrics).
///
/// **AP#18 revert-replay anchor:** switch the `v_off` basis in `TextField::paint`
/// back to `para.intrinsic_size().height` and this flips RED (top gap − bottom
/// gap ≈ `caret_bar − ink` > the 1px tolerance).
#[test]
fn center_caret_is_vertically_symmetric() {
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
            let (mut field, arena, id, bounds) = focused_field("Hello", VerticalAlign::Center);
            let caret = field.probe().caret().expect("caret installed");
            caret.set_position(CaretPos("Hello".chars().count()));

            let calls = paint_frame(&mut field, &arena, id, bounds);
            let cr = caret_rect(&calls);

            // Symmetry measured within the PADDED content box (the usable region;
            // the 4/4 padding is symmetric, so the DIFFERENCE is padding-invariant).
            let content_top = bounds.origin.y + PAD_TOP;
            let content_bottom = bounds.origin.y + bounds.size.height - PAD_BOTTOM;
            let top_gap = cr.origin.y - content_top;
            let bottom_gap = content_bottom - (cr.origin.y + cr.size.height);

            eprintln!(
                "[TF-valign] center-symmetry: caret [{}, {}] content [{content_top}, \
                 {content_bottom}] top_gap {top_gap} bottom_gap {bottom_gap}",
                cr.origin.y,
                cr.origin.y + cr.size.height
            );

            // Both gaps positive — the caret bar sits INSIDE the content box (not
            // overhanging either edge).
            assert!(
                top_gap > 0.0 && bottom_gap > -0.5,
                "the caret bar must sit inside the content box — top_gap {top_gap}, \
                 bottom_gap {bottom_gap} (a negative bottom gap means it overhangs)"
            );
            // The symmetry: equal air above and below.
            assert!(
                (top_gap - bottom_gap).abs() < 1.0,
                "Center's caret bar must be vertically SYMMETRIC — top_gap {top_gap} vs \
                 bottom_gap {bottom_gap} (diff {}). A larger top gap means the taller caret \
                 bar is riding the box bottom (the pre-fix defect).",
                (top_gap - bottom_gap).abs()
            );
        });
    });
}

/// **Arm 4 — `Bottom` pins the reserved line box's bottom to the box bottom
/// (minus pad), so the caret bottom sits at `box_bottom − PADDING.bottom`.**
#[test]
fn bottom_pins_the_reserved_line_box() {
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
            let (mut field, arena, id, bounds) = focused_field("Hello", VerticalAlign::Bottom);
            let caret = field.probe().caret().expect("caret installed");
            caret.set_position(CaretPos("Hello".chars().count()));

            let calls = paint_frame(&mut field, &arena, id, bounds);
            let ink_h = ink_height(&calls);
            let origin_y = paragraph_origin_y(&calls);
            let cr = caret_rect(&calls);
            let line_box_h = cr.size.height;

            let content_box_h = bounds.size.height - PAD_TOP - PAD_BOTTOM;
            let expected_caret = bounds.origin.y + PAD_TOP + (content_box_h - line_box_h);
            // w5-172: the ink rides the line box exactly as at `Top`.
            let expected_ink = expected_caret + top_ink_offset();

            eprintln!(
                "[TF-valign] bottom: ink_h {ink_h} line_box_h {line_box_h} origin_y {origin_y} \
                 expected_ink {expected_ink} caret_y {}",
                cr.origin.y
            );

            assert!(
                (cr.origin.y - expected_caret).abs() < 1.0,
                "Bottom must bottom-anchor the RESERVED LINE BOX at {expected_caret}; \
                 got caret {}",
                cr.origin.y
            );
            // The caret bar's BOTTOM sits at box_bottom − PADDING.bottom.
            let want_bottom = bounds.origin.y + bounds.size.height - PAD_BOTTOM;
            assert!(
                ((cr.origin.y + cr.size.height) - want_bottom).abs() < 1.0,
                "Bottom must sit the caret bar's bottom ({}) at box_bottom − PADDING.bottom \
                 ({want_bottom})",
                cr.origin.y + cr.size.height
            );
            assert!(
                (origin_y - expected_ink).abs() < 1.0,
                "Bottom's shaped ink must be centered inside the bottom-anchored line box \
                 at {expected_ink}; got {origin_y}"
            );
        });
    });
}

/// Card `w5-172` — where a `Top` field's shaped ink sits inside its line box
/// (paragraph origin − caret top): the label door's CapBand placement. An
/// alignment moves the line box; the ink rides it at this same offset.
fn top_ink_offset() -> f32 {
    let (mut field, arena, id, bounds) = focused_field("Hello", VerticalAlign::Top);
    let caret = field.probe().caret().expect("caret installed");
    caret.set_position(CaretPos("Hello".chars().count()));
    let calls = paint_frame(&mut field, &arena, id, bounds);
    paragraph_origin_y(&calls) - caret_rect(&calls).origin.y
}

// Explicit detached test canvas: its supplied allocation also declares the
// canvas origin and dimensions. This is not a mounted/native-window fallback.
fn detached_canvas_viewport(
    canvas: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> openapp_geo::Rect {
    openapp_geo::Rect::new(
        canvas.origin.x,
        canvas.origin.y,
        canvas.size.width,
        canvas.size.height,
    )
}
