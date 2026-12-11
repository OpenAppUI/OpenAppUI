//! **TextArea opt-in vertical alignment of the paragraph block (`vertical_align`).**
//!
//! A base `TextArea` is a `TaffyStyleContribution::IntrinsicFill` leaf — it takes
//! its height straight from the parent. When the box is TALLER than the text
//! (e.g. a one-line composer field stretched to a 34px send-button row), the
//! shaped paragraph has always ridden the TOP of the box, leaving all the empty
//! space below the ink and the text visibly "riding high".
//!
//! `TextAreaBuilder::vertical_align(VerticalAlign::Center | Bottom)` offsets the
//! shaped paragraph BLOCK by `(box_height − content_height)/2` (resp. the full
//! slack), clamped `≥ 0`, so a single line centers in a taller fill box. The
//! default (`Top`) is unchanged. The caret shifts by the SAME offset (it draws
//! against the same `content_origin`), so it never drifts from the ink.
//!
//! # The band-aid-immune observables
//!
//! Every arm drives a FOCUSED stand-alone `text_area(..)` layout+paint into a
//! `MockPainter` (the same harness the vscroll arms use) and reads what the
//! painter actually recorded:
//!
//! * **the ink origin** — the `DrawParagraph` origin y (where the glyphs start).
//! * **the caret rect** — the narrow (`CARET_WIDTH`) `FillRect` a focused area
//!   paints for the collapsed caret; it must sit at the same y as the ink.
//!
//! The box is `BOX_ROWS` rows tall over a single line of ink, so `Top` pins the
//! ink at the box top while `Center` drops it by half the slack and `Bottom` by
//! all of it. The expected offset is computed FROM the measured ink height (not a
//! hardcoded constant), so it survives a font-metric tweak.
//!
//! # AP#18 revert-replay
//!
//! Drop the `+ v_align` term from `TextArea::paint`'s `content_origin.y` (restore
//! `bounds.origin.y - scroll_y`) and:
//!
//! * `center_centers_a_single_line_in_a_tall_box` flips RED (the ink stays pinned
//!   at the top instead of dropping by half the slack);
//! * `bottom_pins_a_single_line_to_the_box_bottom` flips RED likewise.
//!
//! `top_is_unchanged_the_ink_rides_the_box_top` stays GREEN both before and after
//! — the default `Top` folds a `0` offset, so it is byte-identical.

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
use openapp_widgets::{text_area, TextArea, VerticalAlign};

use common::on_main;

/// The default-theme resolved line box: `DEFAULT_FONT_SIZE (14) *
/// LINE_HEIGHT_FACTOR (1.4)` = 19.6px — the height of the single line of ink.
const ROW_H: f32 = 14.0 * 1.4; // 19.6
/// `TextArea::PADDING`'s vertical inset (top == bottom == 8) — the bare
/// widget's internal content padding.
const PAD_V: f32 = 8.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;

/// The box is 4 rows tall over ONE line of ink, so there is ~3 rows of slack to
/// distribute — big enough that `Top` / `Center` / `Bottom` are unmistakably
/// different y's.
const BOX_ROWS: f32 = 4.0;
const BOX_H: f32 = ROW_H * BOX_ROWS; // 78.4

/// Wide enough that "Hello" fits on ONE visual line (no soft wrap).
const WIDTH: f32 = 240.0;

/// Build a FOCUSED single-line-of-text area with the given vertical alignment,
/// returning the owned area + the fixed paint arena / id / bounds. `body` fits on
/// one line; the box (`BOX_H`) is much taller than that line.
fn focused_area(
    body: &str,
    valign: VerticalAlign,
) -> (
    TextArea<EditHistory<openapp_text::GapBuffer>>,
    impl std::ops::Deref<Target = WidgetArena>,
    WidgetId,
    Rect,
) {
    openapp_text::install_default_text_model_registry_factory();

    let area = text_area(EditHistory::new(openapp_text::GapBuffer::from(body)))
        .vertical_align(valign)
        .build();

    // Install the production caret + CaretView via the same hook `insert_dyn`
    // fires, so the caret paints and the resolvers are live.
    let mut registry = TextModelRegistryImpl::new();
    area.probe().register_model(&mut registry);

    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, WIDTH, BOX_H);
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, openapp_widget::pseudo::FOCUS);
    (area, arena, widget_id, bounds)
}

/// Run one genuine layout + paint frame and return the recorded calls.
fn paint_frame(
    area: &mut TextArea<EditHistory<openapp_text::GapBuffer>>,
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
    area.geometry()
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
    area.prepare_geometry(&geometry_ctx, bounds);
    area.paint(&mut paint_ctx, bounds);
    painter.calls
}

/// The y-origin of the first `DrawParagraph` — where the painter drew the ink.
fn paragraph_origin_y(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_origin)
        .map(|p| p.y)
        .expect("no DrawParagraph recorded — the area never shaped its text")
}

/// The intrinsic HEIGHT of the shaped paragraph (one line for a one-line body).
fn ink_height(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(PaintCall::paragraph_intrinsic_size)
        .map(|s| s.height)
        .expect("no DrawParagraph recorded")
}

/// The narrow (`CARET_WIDTH`) caret `FillRect` a focused area paints. The
/// background is a `FillRrect` and a collapsed caret paints no selection, so the
/// only thin `FillRect` is the caret.
fn caret_rect(calls: &[PaintCall]) -> Rect {
    calls
        .iter()
        .rev()
        .find_map(|c| match c {
            PaintCall::FillRect { rect, .. } if rect.size.width < 3.0 => Some(*rect),
            _ => None,
        })
        .expect("no narrow caret FillRect recorded — the focused area drew no caret")
}

/// **Arm 1 — the default (`Top`) rides `PADDING.top` (regression guard).**
///
/// A one-line body in a 4-row box with NO `.vertical_align(..)` call: the ink
/// origin sits at `bounds.top + TextArea::PADDING.top` (the bare widget's
/// internal content padding — the "bare widget is the finished article" pass)
/// and the caret sits there too.
#[test]
fn top_is_unchanged_the_ink_rides_the_box_top() {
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
            let (mut area, arena, id, bounds) = focused_area("Hello", VerticalAlign::Top);
            let caret = area.probe().caret().expect("caret installed");
            caret.set_position(CaretPos("Hello".chars().count()));

            let calls = paint_frame(&mut area, &arena, id, bounds);
            let ink_h = ink_height(&calls);
            let origin_y = paragraph_origin_y(&calls);
            let cr = caret_rect(&calls);

            eprintln!(
                "[TA-valign] top: ink_h {ink_h} origin_y {origin_y} caret_y {}",
                cr.origin.y
            );

            // Fixture sanity: the box is genuinely taller than one line of ink.
            assert!(
                bounds.size.height > ink_h + ROW_H,
                "fixture: the box ({}) must be well taller than one line ({ink_h})",
                bounds.size.height
            );
            let expected = bounds.origin.y + PAD_V;
            assert!(
                (origin_y - expected).abs() < 1.0,
                "Top must pin the ink at bounds.top + PADDING.top ({expected}); got {origin_y}"
            );
            assert!(
                (cr.origin.y - expected).abs() < 1.0,
                "Top's caret must sit at bounds.top + PADDING.top ({expected}); got {}",
                cr.origin.y
            );
        });
    });
}

/// **Arm 2 — `Center` centers the single line in the tall box (THE headline).**
///
/// The ink origin drops by half the slack `(box_h − ink_h)/2`, and the caret
/// shifts with it (a single line's caret sits at the paragraph top).
#[test]
fn center_centers_a_single_line_in_a_tall_box() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let (mut area, arena, id, bounds) = focused_area("Hello", VerticalAlign::Center);
            let caret = area.probe().caret().expect("caret installed");
            caret.set_position(CaretPos("Hello".chars().count()));

            let calls = paint_frame(&mut area, &arena, id, bounds);
            let ink_h = ink_height(&calls);
            let origin_y = paragraph_origin_y(&calls);
            let cr = caret_rect(&calls);

            // Expected offset computed FROM the measured ink height, not a
            // hardcoded constant — survives a font-metric tweak.
            let expected = bounds.origin.y + (bounds.size.height - ink_h) / 2.0;

            eprintln!(
                "[TA-valign] center: ink_h {ink_h} origin_y {origin_y} expected {expected} caret_y {}",
                cr.origin.y
            );

            assert!(
                (origin_y - expected).abs() < 1.0,
                "Center must offset the ink by half the slack — expected origin y {expected}, \
                 got {origin_y}. A top-pinned origin ({}) means the vertical-align term never \
                 folded into content_origin.",
                bounds.origin.y
            );
            // And the ink genuinely MOVED off the top (guards against a
            // coincidental zero-slack fixture).
            assert!(
                origin_y > bounds.origin.y + ROW_H,
                "Center must drop the ink well below the box top ({}); got {origin_y}",
                bounds.origin.y
            );
            // The caret tracks the centered line (single line ⇒ caret at the
            // paragraph's own top).
            assert!(
                (cr.origin.y - origin_y).abs() < 1.5,
                "the caret must shift WITH the centered ink — ink origin {origin_y}, \
                 caret y {}. A caret still at the top means it drifted off the text.",
                cr.origin.y
            );
        });
    });
}

/// **Arm 3 — `Bottom` pins the single line to the box bottom minus the pad.**
///
/// The ink origin drops by the full PADDED slack, so the line's bottom sits at
/// `box_bottom − PADDING.bottom` (the bare widget's internal content padding).
#[test]
fn bottom_pins_a_single_line_to_the_box_bottom() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let (mut area, arena, id, bounds) = focused_area("Hello", VerticalAlign::Bottom);
            let caret = area.probe().caret().expect("caret installed");
            caret.set_position(CaretPos("Hello".chars().count()));

            let calls = paint_frame(&mut area, &arena, id, bounds);
            let ink_h = ink_height(&calls);
            let origin_y = paragraph_origin_y(&calls);
            let cr = caret_rect(&calls);

            let expected = bounds.origin.y + (bounds.size.height - PAD_V - ink_h);

            eprintln!(
                "[TA-valign] bottom: ink_h {ink_h} origin_y {origin_y} expected {expected} caret_y {}",
                cr.origin.y
            );

            assert!(
                (origin_y - expected).abs() < 1.0,
                "Bottom must offset the ink by the full padded slack — expected origin y \
                 {expected}, got {origin_y}"
            );
            // The line's bottom sits ~at box_bottom − PADDING.bottom.
            assert!(
                (origin_y + ink_h - (bounds.origin.y + bounds.size.height - PAD_V)).abs() < 1.0,
                "Bottom must sit the line's bottom edge ({}) at box_bottom − PADDING.bottom ({})",
                origin_y + ink_h,
                bounds.origin.y + bounds.size.height - PAD_V
            );
            assert!(
                (cr.origin.y - origin_y).abs() < 1.5,
                "the caret must shift WITH the bottom-aligned ink; ink {origin_y}, caret {}",
                cr.origin.y
            );
        });
    });
}

/// **Arm 4 (regression lock) — `Center`'s caret is VERTICALLY SYMMETRIC.**
///
/// The sibling `TextField` centered its shorter shaped ink while drawing a taller
/// fixed `1.4×` caret bar, so its centered caret rode the box bottom (fixed in
/// `behav_text_field_vertical_align::center_caret_is_vertically_symmetric`).
/// `TextArea` does NOT share that defect: it is LINE-AWARE — the caret is framed
/// to the shaped line's own `line_box_for_byte` box, the SAME box whose height
/// (`para.intrinsic_size().height`) drives the centering — so the caret and the
/// centered line co-size and the caret sits symmetrically. This arm LOCKS that
/// so a future refactor toward the field's fixed-bar model cannot silently
/// reintroduce the asymmetry here. `TextArea` draws at `bounds.origin` (no
/// padding), so symmetry is measured within the FULL box.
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
            let (mut area, arena, id, bounds) = focused_area("Hello", VerticalAlign::Center);
            let caret = area.probe().caret().expect("caret installed");
            caret.set_position(CaretPos("Hello".chars().count()));

            let calls = paint_frame(&mut area, &arena, id, bounds);
            let cr = caret_rect(&calls);

            let top_gap = cr.origin.y - bounds.origin.y;
            let bottom_gap =
                (bounds.origin.y + bounds.size.height) - (cr.origin.y + cr.size.height);

            eprintln!(
                "[TA-valign] center-symmetry: caret [{}, {}] box [{}, {}] top_gap {top_gap} \
                 bottom_gap {bottom_gap}",
                cr.origin.y,
                cr.origin.y + cr.size.height,
                bounds.origin.y,
                bounds.origin.y + bounds.size.height
            );

            assert!(
                top_gap > 0.0 && bottom_gap > 0.0,
                "the caret must sit inside the box — top_gap {top_gap}, bottom_gap {bottom_gap}"
            );
            assert!(
                (top_gap - bottom_gap).abs() < 1.5,
                "Center's caret must be vertically SYMMETRIC — top_gap {top_gap} vs bottom_gap \
                 {bottom_gap}. An asymmetry means a fixed caret bar taller than the line box \
                 crept back in (the TextField pre-fix defect class)."
            );
        });
    });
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
