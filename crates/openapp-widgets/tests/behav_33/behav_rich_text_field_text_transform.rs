//! **CARD 3-mirror — `RichTextField::text_transform` (display-only case fold).**
//!
//! Mirrors `behav_text_field_text_transform.rs` onto the STYLED single-line
//! editor. A `.text_transform(TextTransform)` rich field renders the case fold
//! of the model plaintext while **each per-run `RichStyle` still composes over
//! the transformed base** and the bound **model value is untouched** — the same
//! model↔display divergence as `password` mode, generalized to a case fold.
//! Every witness pins one leg of that contract off the PRODUCTION paint /
//! hit-test path:
//!
//! * `display_transforms_but_model_unchanged` — the shaped display string is
//!   `HELLO` (proved twice: the `display_string_for_test` SSOT AND the real
//!   `DrawParagraph` ink width matching a plain `HELLO` field), while
//!   `handle.text()` is still `hello`.
//! * `bold_run_composes_over_transformed_base` — a BOLD run keeps its weight
//!   over the FOLDED glyphs: an all-bold Uppercase-`hello` field's shaped ink is
//!   wider than a regular Uppercase-`hello` field's, and both display `HELLO`.
//!   If the transform path collapsed the styled runs to a single base-styled
//!   string, the two widths would be equal — so this proves per-run `RichStyle`
//!   reaches the transformed styled paragraph.
//! * `caret_x_maps_through_byte_length_changing_fold` — a `ﬀ→FF` (3→2 byte)
//!   uppercase fold shifts the display byte scale; the painted caret lands after
//!   `FF` (display byte 2), strictly LEFT of the folded `FFZ` end (model byte 3,
//!   which on the folded paragraph is past `Z`).
//! * `selection_maps_to_folded_display_range` (resolver) +
//!   `selection_highlight_paints_over_folded_glyphs` (paint) — selecting the
//!   single model grapheme `ﬀ` highlights the display `FF` span, not `FFZ`.
//! * `click_round_trips_through_byte_length_changing_fold` — the inverse
//!   (display→model) hit-test on folds where the byte scales DIVERGE: a click on
//!   the folded `FFZ` / `ʼNZ` boundary round-trips to the correct MODEL byte,
//!   proving the shared hit-test path un-folds the resolved display byte instead
//!   of feeding it raw to `byte_to_caret_pos`.
//!
//! # AP#18 revert-replay (each observed RED, then re-applied GREEN)
//!
//! * Revert `RichTextField::display_string` to return `self.plaintext()`
//!   verbatim → `display_transforms_but_model_unchanged` (both arms) flips RED.
//! * Revert the `else if self.text_transform != None` shaping branch in
//!   `RichTextField::paint` (fall back to `layout_styled`) →
//!   `bold_run_composes_over_transformed_base` /
//!   `display_transforms_but_model_unchanged` ink arms flip RED.
//! * Revert the `else if self.text_transform != None` caret-x branch in
//!   `RichTextField::paint` → `caret_x_maps_through_byte_length_changing_fold`
//!   flips RED (caret jumps to the FFZ end).
//! * Drop the `text_transform` branch in `selection_local_rect_for_test` /
//!   the paint `transform_selection_paint_range` (deleted in tt-3, now DisplayMap) branch → the two selection
//!   witnesses flip RED (the highlight spans `FFZ`, not `FF`).
//! * Revert the 9 EditTarget sites to `TextTransform::None` (so `caret_edit`
//!   feeds the raw display byte to `byte_to_caret_pos`) →
//!   `click_round_trips_through_byte_length_changing_fold` flips RED.
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.
//!
//! Harness mirrors `behav_text_field_text_transform.rs` (focused stand-alone
//! paint into a `MockPainter`; production `register_text_model` caret install).

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Color;
use openapp_style::TextTransform;
use openapp_text::{
    caret::TextModelRegistryImpl, BytePos, CaretPos, LaidOutParagraph, RichStyle, StyledString,
};
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::{rich_text_field, RichTextField, RichTextFieldHandle, Styled};

use openapp_widgets_testkit::on_main;

/// Production paint geometry constants (`RichTextField::DEFAULT_FONT_SIZE` /
/// `PADDING`) so the ground-truth paragraph + anchor match the paint body's.
const DEFAULT_FONT_SIZE: f32 = 14.0;
const PADDING: Insets = Insets {
    top: 4.0,
    right: 6.0,
    bottom: 4.0,
    left: 6.0,
};

type Field = RichTextField<StyledString>;
type Handle = RichTextFieldHandle<StyledString>;

/// A `bold` `RichStyle`.
fn bold() -> RichStyle {
    RichStyle::default().with_bold(true)
}

/// How to configure the caret before the paint pass.
enum CaretSetup {
    /// Collapsed caret at USV position.
    Position(usize),
    /// Anchored selection `start..end` (USV).
    Selection(usize, usize),
}

/// Build a `text_transform` `RichTextField` over `model`, install the caret via
/// the production register path, configure it, run one layout + paint pass into
/// a `MockPainter`. Returns the (live, same-thread) field + handle + recorded
/// calls so the caller can further drive `place_caret_at_for_test` /
/// `selection_local_rect_for_test` against the warm geometry.
fn build_and_paint(
    model: StyledString,
    transform: TextTransform,
    setup: CaretSetup,
    focused: bool,
    bounds_size: Size,
) -> (Field, Handle, Vec<PaintCall>) {
    openapp_text::install_default_text_model_registry_factory();

    let builder = rich_text_field(model).text_transform(transform);
    let handle = builder.handle();
    let mut field = builder.build();

    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);

    let caret = field
        .probe()
        .caret()
        .expect("caret installed post-register");
    match setup {
        CaretSetup::Position(p) => caret.set_position(CaretPos(p)),
        CaretSetup::Selection(a, b) => {
            caret.set_position(CaretPos(a));
            caret.set_selection(CaretPos(a)..CaretPos(b));
        }
    }

    let mut painter = MockPainter::new();
    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);
    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let style = style_fixture.computed_style().clone();

    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // Both drawing inputs are explicit.
    let arena = WidgetArena::for_detached_paint(
        widget_id,
        if focused {
            openapp_widget::pseudo::FOCUS
        } else {
            0
        },
    );
    let mut paint_ctx = style_fixture.clone().scale_factor(1.0).context(
        &mut painter as &mut dyn openapp_paint::Painter,
        widget_id,
        &arena,
    );
    openapp_widgets_testkit::prepare_widget_geometry(&mut field, bounds);
    let app_theme = openapp_style::Theme::light();
    let geometry_ctx = {
        let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
            openapp_geo::space::Window,
        > = detached_canvas_viewport(bounds);
        let __geometry_ctx_migration_0_theme: &openapp_style::ComputedStyle = &style;
        let __geometry_ctx_migration_0_app_theme: &openapp_style::Theme = &app_theme;
        let __geometry_ctx_migration_0_arena: &openapp_widget::WidgetArena = &arena;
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
    geometry_ctx.prepare_detached(&field, bounds);
    field.paint(&mut paint_ctx, bounds);

    (field, handle, painter.calls)
}

/// Convenience: single-style seed.
fn styled(text: &str, style: RichStyle) -> StyledString {
    StyledString::with_text(text, style)
}

/// The narrow caret fill_rect (width < 10px) among the recorded calls.
fn find_caret_rect(calls: &[PaintCall]) -> Option<Rect> {
    calls.iter().rev().find_map(|c| match c {
        PaintCall::FillRect { rect, .. } if rect.size.width < 10.0 => Some(*rect),
        _ => None,
    })
}

/// Union of ALL wide fill_rects (>= 10px) — the selection-highlight span.
fn selection_highlight_bbox(calls: &[PaintCall]) -> Option<Rect> {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut found = false;
    for c in calls {
        if let PaintCall::FillRect { rect, .. } = c {
            if rect.size.width >= 10.0 {
                min_x = min_x.min(rect.origin.x);
                max_x = max_x.max(rect.origin.x + rect.size.width);
                found = true;
            }
        }
    }
    found.then(|| openapp_geo::space::Rect::new(min_x, 0.0, max_x - min_x, 0.0))
}

/// The first shaped-paragraph ink width recorded.
fn ink_width(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(|c| match c {
            PaintCall::DrawParagraph { intrinsic_size, .. } => Some(intrinsic_size.width),
            _ => None,
        })
        .expect("field shaped a paragraph")
}

/// Ground-truth caret x (widget coords) at DISPLAY byte `display_byte`, measured
/// against a plain paragraph shaped from `display`. Used ONLY for ASCII display
/// strings, where the styled-path advances match the simple-path advances.
fn display_caret_x(display: &str, display_byte: usize, bounds: Rect) -> f32 {
    let para = LaidOutParagraph::from_simple_string(
        display,
        DEFAULT_FONT_SIZE,
        Color::rgb(0, 0, 0),
        openapp_geo::LayoutDirection::Ltr,
    );
    bounds.origin.x + PADDING.left + para.caret_rect(BytePos(display_byte)).origin.x
}

/// Ground-truth width of the DISPLAY byte range `start..end` in `display`.
fn display_range_width(display: &str, start: usize, end: usize) -> f32 {
    let para = LaidOutParagraph::from_simple_string(
        display,
        DEFAULT_FONT_SIZE,
        Color::rgb(0, 0, 0),
        openapp_geo::LayoutDirection::Ltr,
    );
    let rects = para.selection_rects(start..end);
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    for r in &rects {
        min_x = min_x.min(r.origin.x);
        max_x = max_x.max(r.origin.x + r.size.width);
    }
    (max_x - min_x).max(0.0)
}

const EPS: f32 = 1.5;

// ─────────────────────────────────────────────────────────────────────────

/// Display folds to `HELLO`; the model value stays `hello`. Proved on BOTH the
/// `display_string` SSOT AND the real shaped-ink width (an Uppercase-`hello`
/// rich field's `DrawParagraph` intrinsic width == a plain `HELLO` field's, and
/// both exceed the plain-`hello` width — the fold reaches the actual styled
/// paragraph).
#[test]
fn display_transforms_but_model_unchanged() {
    on_main(|| {
        let bounds_size = Size {
            width: 360.0,
            height: 40.0,
        };

        let (field, handle, calls) = build_and_paint(
            styled("hello", RichStyle::default()),
            TextTransform::Uppercase,
            CaretSetup::Position(0),
            true,
            bounds_size,
        );

        assert_eq!(
            field.display_string_for_test(),
            "HELLO",
            "text_transform(Uppercase) must fold the DISPLAY string"
        );
        assert_eq!(
            handle.text(),
            "hello",
            "the MODEL value must be untouched (handle.text() returns raw input)"
        );

        let folded_ink = ink_width(&calls);

        let (_f2, _h2, plain_upper_calls) = build_and_paint(
            styled("HELLO", RichStyle::default()),
            TextTransform::None,
            CaretSetup::Position(0),
            true,
            bounds_size,
        );
        let plain_upper_ink = ink_width(&plain_upper_calls);

        let (_f3, _h3, plain_lower_calls) = build_and_paint(
            styled("hello", RichStyle::default()),
            TextTransform::None,
            CaretSetup::Position(0),
            true,
            bounds_size,
        );
        let plain_lower_ink = ink_width(&plain_lower_calls);

        assert!(
            (folded_ink - plain_upper_ink).abs() <= EPS,
            "Uppercase-folded ink width {folded_ink} must match a plain HELLO field {plain_upper_ink}"
        );
        assert!(
            folded_ink > plain_lower_ink + EPS,
            "folded HELLO ink {folded_ink} must be wider than plain hello ink {plain_lower_ink} \
             (proves the fold reached the shaped paragraph, not just a test accessor)"
        );
    });
}

/// A BOLD run keeps its weight over the FOLDED glyphs — per-run `RichStyle`
/// composes over the transformed base. An all-bold Uppercase-`hello` field's
/// shaped ink is strictly wider than a regular Uppercase-`hello` field's (bold
/// advances are wider), and both display `HELLO`. If the transform path dropped
/// the styled runs to a single base-styled string, the two widths would be
/// EQUAL.
#[test]
fn bold_run_composes_over_transformed_base() {
    on_main(|| {
        let bounds_size = Size {
            width: 360.0,
            height: 40.0,
        };

        let (field_bold, handle_bold, bold_calls) = build_and_paint(
            styled("hello", bold()),
            TextTransform::Uppercase,
            CaretSetup::Position(0),
            true,
            bounds_size,
        );
        assert_eq!(field_bold.display_string_for_test(), "HELLO");
        assert_eq!(
            handle_bold.text(),
            "hello",
            "the bold run's MODEL text is untouched by the fold"
        );
        let bold_ink = ink_width(&bold_calls);

        let (field_reg, _h, reg_calls) = build_and_paint(
            styled("hello", RichStyle::default()),
            TextTransform::Uppercase,
            CaretSetup::Position(0),
            true,
            bounds_size,
        );
        assert_eq!(field_reg.display_string_for_test(), "HELLO");
        let reg_ink = ink_width(&reg_calls);

        assert!(
            bold_ink > reg_ink + EPS,
            "an all-bold Uppercase-hello field's ink {bold_ink} must be wider than the regular \
             Uppercase-hello field's {reg_ink} — the per-run bold RichStyle must compose over \
             the TRANSFORMED base (equal widths ⇒ the styled runs were dropped to base only)"
        );
    });
}

/// A byte-length-changing fold (`ﬀ` U+FB00, 3 bytes → `FF`, 2 bytes) shifts the
/// display byte scale. Caret at model USV 1 (after `ﬀ`, before `z`) must land
/// after `FF` in the display `FFZ` (display byte 2), strictly LEFT of the model
/// byte 3 — which on the 3-byte `FFZ` paragraph is the END, past `Z`.
#[test]
fn caret_x_maps_through_byte_length_changing_fold() {
    on_main(|| {
        let bounds_size = Size {
            width: 320.0,
            height: 40.0,
        };
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);

        // model "ﬀz" (2 USV) — caret AFTER ﬀ = CaretPos(1).
        let (field, handle, calls) = build_and_paint(
            styled("\u{FB00}z", RichStyle::default()),
            TextTransform::Uppercase,
            CaretSetup::Position(1),
            true,
            bounds_size,
        );
        assert_eq!(field.display_string_for_test(), "FFZ");
        assert_eq!(handle.text(), "\u{FB00}z", "model keeps the ligature");

        let caret_x = find_caret_rect(&calls).expect("caret painted").origin.x;

        // Correct: after "FF" (display byte 2). Buggy (raw model byte 3): the
        // end of "FFZ" (after Z).
        let want_x = display_caret_x("FFZ", 2, bounds);
        let buggy_end_x = display_caret_x("FFZ", 3, bounds);

        assert!(
            (caret_x - want_x).abs() <= EPS,
            "caret must map model-byte-3 → display-byte-2 (after FF): want {want_x}, got {caret_x}"
        );
        assert!(
            caret_x < buggy_end_x - EPS,
            "caret must be left of the FFZ end x {buggy_end_x} (raw model byte 3); got {caret_x}"
        );
    });
}

/// Selecting the single model grapheme `ﬀ` (model USV 0..1) highlights the
/// display `FF` span (display bytes 0..2), NOT the whole `FFZ`. Pins the
/// `text_transform` mapping in the selection-rect resolver.
#[test]
fn selection_maps_to_folded_display_range() {
    on_main(|| {
        let bounds_size = Size {
            width: 320.0,
            height: 40.0,
        };

        let (field, _handle, _calls) = build_and_paint(
            styled("\u{FB00}z", RichStyle::default()),
            TextTransform::Uppercase,
            CaretSetup::Selection(0, 1), // select the ﬀ
            true,
            bounds_size,
        );
        assert_eq!(field.display_string_for_test(), "FFZ");

        let rect = field
            .selection_local_rect_for_test()
            .expect("selection bbox resolved on the warm cache");

        let want_ff = display_range_width("FFZ", 0, 2); // "FF"
        let whole_ffz = display_range_width("FFZ", 0, 3); // "FFZ"

        assert!(
            (rect.size.width - want_ff).abs() <= EPS,
            "selection of the model ﬀ must span the display FF (width {want_ff}); got {}",
            rect.size.width
        );
        assert!(
            rect.size.width < whole_ffz - EPS,
            "selection must NOT span the whole FFZ (width {whole_ffz}); got {}",
            rect.size.width
        );
    });
}

/// Production-paint sibling of the resolver witness: the PAINTED selection
/// highlight (the wide fill_rects) covers the display `FF` span, not `FFZ`. Pins
/// the paint body's `transform_selection_paint_range` (deleted in tt-3, now DisplayMap) branch.
#[test]
fn selection_highlight_paints_over_folded_glyphs() {
    on_main(|| {
        let bounds_size = Size {
            width: 320.0,
            height: 40.0,
        };

        let (field, _handle, calls) = build_and_paint(
            styled("\u{FB00}z", RichStyle::default()),
            TextTransform::Uppercase,
            CaretSetup::Selection(0, 1),
            true,
            bounds_size,
        );
        assert_eq!(field.display_string_for_test(), "FFZ");

        let bbox =
            selection_highlight_bbox(&calls).expect("a selection highlight fill_rect was painted");

        let want_ff = display_range_width("FFZ", 0, 2);
        let whole_ffz = display_range_width("FFZ", 0, 3);

        assert!(
            (bbox.size.width - want_ff).abs() <= EPS,
            "painted highlight must span the display FF (width {want_ff}); got {}",
            bbox.size.width
        );
        assert!(
            bbox.size.width < whole_ffz - EPS,
            "painted highlight must NOT span the whole FFZ (width {whole_ffz}); got {}",
            bbox.size.width
        );
    });
}

/// **Inverse hit-test (display→model) on BYTE-LENGTH-CHANGING folds.** Clicks on
/// folds where the display byte scale diverges from the model's and pins that
/// the click round-trips to the CORRECT model boundary — the inverse map the
/// shared hit-test path (`caret_edit::place_at` → `display_byte_to_model_byte` (deleted in tt-3, now DisplayMap))
/// must apply via the field's threaded `text_transform`.
///
/// **Geometry SSOT = the field's OWN painted caret.** We build the folded field
/// with the caret at the TARGET model position, paint, and read the painted
/// caret x. We then move the caret to 0 and click at exactly that x, so the
/// round-trip is immune to any styled-path shaping quirk (the click and the
/// caret share one geometry).
#[test]
fn click_round_trips_through_byte_length_changing_fold() {
    fn round_trip(
        seed: &str,
        tf: TextTransform,
        target: usize,
        click_y: f32,
        size: Size,
    ) -> (String, String, CaretPos) {
        let (field, handle, calls) = build_and_paint(
            styled(seed, RichStyle::default()),
            tf,
            CaretSetup::Position(target),
            true,
            size,
        );
        let caret_x = find_caret_rect(&calls)
            .expect("caret painted at the target model position")
            .origin
            .x;
        let caret = field.probe().caret().expect("caret installed");
        // Move away so the click has to RESOLVE back to the target (not stay put).
        caret.set_position(CaretPos(0));
        let moved = field.place_caret_at_for_test(openapp_geo::space::Point::new(caret_x, click_y));
        assert!(moved, "click resolved to a caret position");
        (
            field.display_string_for_test(),
            handle.text().to_string(),
            caret.position_value(),
        )
    }

    on_main(|| {
        let size = Size {
            width: 320.0,
            height: 40.0,
        };
        let click_y = PADDING.top + 2.0; // bounds.origin.y == 0

        // ── Shrinking fold: model "ﬀz" → display "FFZ". ──
        let (disp, model, cp) = round_trip("\u{FB00}z", TextTransform::Uppercase, 1, click_y, size);
        assert_eq!(disp, "FFZ");
        assert_eq!(model, "\u{FB00}z", "model keeps the ligature");
        assert_eq!(
            cp,
            CaretPos(1),
            "a click on the FF|Z boundary (display byte 2) must round-trip to MODEL \
             byte 3 (after ﬀ) = CaretPos(1), NOT snap into the 3-byte ﬀ at CaretPos(0)"
        );

        // ── Growing fold: model "ŉz" → display "ʼNZ". ──
        let (disp2, model2, cp2) =
            round_trip("\u{0149}z", TextTransform::Uppercase, 1, click_y, size);
        assert_eq!(disp2, "\u{02BC}NZ", "ŉ upper-folds to ʼ + N (2→3 bytes)");
        assert_eq!(model2, "\u{0149}z", "model keeps the ŉ");
        assert_eq!(
            cp2,
            CaretPos(1),
            "a click on the ʼN|Z boundary (display byte 3) must round-trip to MODEL \
             byte 2 (after ŉ) = CaretPos(1), NOT the model END at CaretPos(2)"
        );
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
