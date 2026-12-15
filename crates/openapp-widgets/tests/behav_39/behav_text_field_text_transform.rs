//! **CARD 3 — `TextField::text_transform` (display-only case fold).**
//!
//! A `.text_transform(TextTransform)` field renders `transform.apply(&text)`
//! glyphs while the bound **model value is untouched** — the same model↔display
//! divergence as `password` mode, generalized to a case fold. Every witness here
//! pins one leg of that contract off the PRODUCTION paint / hit-test path:
//!
//! * `display_transforms_but_model_unchanged` — the shaped display string is
//!   `HELLO` (proved twice: the `display_string_for_test` SSOT AND the real
//!   `DrawParagraph` ink width matching a plain `HELLO` field), while
//!   `handle.text()` is still `hello`.
//! * `caret_x_maps_through_byte_length_changing_fold` — a `ﬀ→FF` (3→2 byte)
//!   uppercase fold shifts the display byte scale; the painted caret lands after
//!   `FF` (display byte 2), NOT at the model byte 3 (which on the folded `FFZ`
//!   paragraph is the END, past `Z`).
//! * `caret_stays_on_boundary_for_grapheme_count_changing_fold` — `ß→SS`
//!   (byte-preserving, 1→2 graphemes) still lands the caret on a real display
//!   glyph boundary interior to `STRASSE`.
//! * `click_maps_to_correct_model_byte` — a click on the folded `HELLO` ink at
//!   the `HEL|LO` boundary resolves to MODEL byte 3 (`hel|lo`). LENGTH-PRESERVING
//!   only (display byte == model byte).
//! * `click_round_trips_through_byte_length_changing_fold` — the inverse
//!   (display→model) hit-test on folds where the byte scales DIVERGE: a click on
//!   the folded `FFZ` / `ʼNZ` boundary round-trips to the correct MODEL byte,
//!   proving the shared hit-test path un-folds the resolved display byte instead
//!   of feeding it raw to `byte_to_caret_pos` (which desyncs — `ﬀ→FF` teleports to
//!   `CaretPos(0)`, `ŉ→ʼN` overshoots to `CaretPos(2)`).
//! * `selection_maps_to_folded_display_range` (resolver) + `selection_highlight_paints_over_folded_glyphs`
//!   (paint) — selecting the single model grapheme `ﬀ` highlights the display
//!   `FF` span, not the whole `FFZ`.
//!
//! # AP#18 revert-replay (each observed RED, then re-applied GREEN)
//!
//! * Revert `TextField::display_string` to return `self.plaintext()` verbatim
//!   (drop the `text_transform` fold) → `display_transforms_but_model_unchanged`
//!   (both arms) + `caret_x_maps_through_byte_length_changing_fold` +
//!   `click_maps_to_correct_model_byte` flip RED — the display stops folding.
//! * Revert the `else if self.text_transform != None` caret-x branch in
//!   `TextField::paint` (feed the raw `model.caret_pos_to_byte` into the folded
//!   `para.caret_rect`) → `caret_x_maps_through_byte_length_changing_fold` flips
//!   RED (caret jumps to the FFZ end).
//! * Drop the `text_transform` branch in `text_field_selection_local_rect` /
//!   the paint `transform_selection_paint_range` (deleted in tt-3, now DisplayMap) branch → the two selection
//!   witnesses flip RED (the highlight spans `FFZ`, not `FF`).
//! * Revert `caret_edit::display_byte_to_model_byte` (deleted in tt-3, now DisplayMap) to feed the RAW display byte
//!   (drop the `transform_display_byte_to_model_byte` (deleted in tt-3, now DisplayMap) inverse) →
//!   `click_round_trips_through_byte_length_changing_fold` flips RED (the click on
//!   `FF|Z` teleports to `CaretPos(0)`).
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.
//!
//! Harness mirrors `text_field_password_caret_x.rs` (focused stand-alone paint
//! into a `MockPainter`; production `register_text_model` caret install).

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Color;
use openapp_style::TextTransform;
use openapp_text::{
    caret::TextModelRegistryImpl, BytePos, CaretPos, EditHistory, LaidOutParagraph,
};
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::{text_field, Styled, TextField, TextFieldHandle};

use openapp_widgets_testkit::on_main;

/// Production paint geometry constants (`TextField::DEFAULT_FONT_SIZE` /
/// `PADDING`) so the ground-truth paragraph + anchor match the paint body's.
const DEFAULT_FONT_SIZE: f32 = 14.0;
const PADDING: Insets = Insets {
    top: 4.0,
    right: 6.0,
    bottom: 4.0,
    left: 6.0,
};

type Field = TextField<EditHistory<openapp_text::GapBuffer>>;
type Handle = TextFieldHandle<EditHistory<openapp_text::GapBuffer>>;

/// How to configure the caret before the paint pass.
enum CaretSetup {
    /// Collapsed caret at USV position.
    Position(usize),
    /// Anchored selection `start..end` (USV).
    Selection(usize, usize),
}

/// Build a `text_transform` `TextField`, install the caret via the production
/// register path, configure it, run one layout + paint pass into a
/// `MockPainter`. Returns the (live, same-thread) field + handle + recorded
/// calls so the caller can further drive `place_caret_at_for_test` /
/// `selection_local_rect_for_test` against the warm geometry.
fn build_and_paint(
    seed: &str,
    transform: TextTransform,
    setup: CaretSetup,
    focused: bool,
    bounds_size: Size,
) -> (Field, Handle, Vec<PaintCall>) {
    openapp_text::install_default_text_model_registry_factory();

    let builder =
        text_field(EditHistory::new(openapp_text::GapBuffer::from(seed))).text_transform(transform);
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

/// The narrow caret fill_rect (width < 10px) among the recorded calls.
fn find_caret_rect(calls: &[PaintCall]) -> Option<Rect> {
    calls.iter().rev().find_map(|c| match c {
        PaintCall::FillRect { rect, .. } if rect.size.width < 10.0 => Some(*rect),
        _ => None,
    })
}

/// Union of ALL wide fill_rects (>= 10px) — the selection-highlight span (the
/// background is a fill_rrect, and the hidden caret does not paint while a
/// selection is active, so the wide fill_rects are the highlight boxes).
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

/// Ground-truth caret x (widget coords) at DISPLAY byte `display_byte`, measured
/// against a paragraph shaped from `display` — the SAME paragraph the production
/// paint body shapes for a default (no-typography-override) field.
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
/// `display_string` SSOT AND the real shaped-ink width (a plain `HELLO` field's
/// `DrawParagraph` intrinsic width == the Uppercase-`hello` field's, and both
/// exceed the plain-`hello` width — the fold reaches the actual paragraph).
#[test]
fn display_transforms_but_model_unchanged() {
    on_main(|| {
        let bounds_size = Size {
            width: 360.0,
            height: 40.0,
        };

        let (field, handle, calls) = build_and_paint(
            "hello",
            TextTransform::Uppercase,
            CaretSetup::Position(0),
            true,
            bounds_size,
        );

        // The DISPLAY is folded, the MODEL is not.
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

        // Production-ink cross-check: the shaped paragraph width matches a plain
        // `HELLO` field and differs from a plain `hello` field.
        let ink_width = |calls: &[PaintCall]| -> f32 {
            calls
                .iter()
                .find_map(|c| match c {
                    PaintCall::DrawParagraph { intrinsic_size, .. } => Some(intrinsic_size.width),
                    _ => None,
                })
                .expect("field shaped a paragraph")
        };
        let folded_ink = ink_width(&calls);

        let (_f2, _h2, plain_upper_calls) = build_and_paint(
            "HELLO",
            TextTransform::None,
            CaretSetup::Position(0),
            true,
            bounds_size,
        );
        let plain_upper_ink = ink_width(&plain_upper_calls);

        let (_f3, _h3, plain_lower_calls) = build_and_paint(
            "hello",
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

/// A byte-length-changing fold (`ﬀ` U+FB00, 3 bytes → `FF`, 2 bytes) shifts the
/// display byte scale. Caret at model USV 1 (after `ﬀ`, before `z`) must land
/// after `FF` in the display `FFZ` (display byte 2), NOT at the model byte 3 —
/// which on the 3-byte `FFZ` paragraph is the END, past `Z`.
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
            "\u{FB00}z",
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
        // Discriminating inequality: strictly LEFT of the FFZ end (a full `Z`
        // advance), which the raw-model-byte path fails.
        assert!(
            caret_x < buggy_end_x - EPS,
            "caret must be left of the FFZ end x {buggy_end_x} (raw model byte 3); got {caret_x}"
        );
    });
}

/// A grapheme-count-changing fold (`ß→SS`, byte-preserving, 1→2 graphemes) still
/// lands the caret on a real display glyph boundary interior to `STRASSE`. Caret
/// at model USV 5 (after `ß` in `straße`) → display byte 6 (after the second
/// `S`, before `E`).
#[test]
fn caret_stays_on_boundary_for_grapheme_count_changing_fold() {
    on_main(|| {
        let bounds_size = Size {
            width: 360.0,
            height: 40.0,
        };
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);

        // "straße" = s t r a ß e → 6 USV. Caret after ß = CaretPos(5).
        let (field, handle, calls) = build_and_paint(
            "stra\u{00DF}e",
            TextTransform::Uppercase,
            CaretSetup::Position(5),
            true,
            bounds_size,
        );
        assert_eq!(field.display_string_for_test(), "STRASSE");
        assert_eq!(handle.text(), "stra\u{00DF}e", "model keeps the eszett");

        let caret_x = find_caret_rect(&calls).expect("caret painted").origin.x;

        let want_x = display_caret_x("STRASSE", 6, bounds); // after "STRASS"
        let end_x = display_caret_x("STRASSE", 7, bounds); // after "STRASSE"
        let start_x = display_caret_x("STRASSE", 0, bounds);

        assert!(
            (caret_x - want_x).abs() <= EPS,
            "caret must land on the display boundary after the SS (byte 6): want {want_x}, got {caret_x}"
        );
        // On a boundary strictly INTERIOR to STRASSE (not collapsed to the start,
        // not at the end).
        assert!(
            caret_x > start_x + EPS && caret_x < end_x - EPS,
            "caret must be interior to STRASSE (start {start_x}, end {end_x}); got {caret_x}"
        );
    });
}

/// A click on the folded `HELLO` ink at the `HEL|LO` glyph boundary resolves to
/// MODEL byte 3 (`hel|lo`). The click x is computed off the FOLDED display
/// geometry — reverting the display fold reshapes the cache to `hello`, so the
/// same (wider) x lands past `hel`.
#[test]
fn click_maps_to_correct_model_byte() {
    on_main(|| {
        let bounds_size = Size {
            width: 360.0,
            height: 40.0,
        };
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);

        let (field, _handle, _calls) = build_and_paint(
            "hello",
            TextTransform::Uppercase,
            CaretSetup::Position(0),
            true,
            bounds_size,
        );

        // Click at the HEL|LO boundary (display byte 3) of the folded ink. The
        // `y` sits just inside the text line (padding top + a couple px) so the
        // hit-test resolves within the line, not below it (which clamps to end).
        let click_x = display_caret_x("HELLO", 3, bounds);
        let click_y = bounds.origin.y + PADDING.top + 2.0;
        let moved = field.place_caret_at_for_test(openapp_geo::space::Point::new(click_x, click_y));
        assert!(moved, "click resolved to a caret position");

        let caret = field.probe().caret().expect("caret installed");
        assert_eq!(
            caret.position_value(),
            CaretPos(3),
            "a click on the folded HEL|LO boundary must land on MODEL byte 3 (hel|lo)"
        );
    });
}

/// **Inverse hit-test (display→model) on BYTE-LENGTH-CHANGING folds.** The
/// `click_maps_to_correct_model_byte` witness only exercises the LENGTH-PRESERVING
/// `hello→HELLO` fold (display byte == model byte), so it cannot catch the
/// display→model desync. This one clicks on folds where the display byte scale
/// diverges from the model's and pins that the click round-trips to the CORRECT
/// model boundary — the inverse map the shared hit-test path
/// (`caret_edit::place_at` → `display_byte_to_model_byte` (deleted in tt-3, now DisplayMap) →
/// `transform_display_byte_to_model_byte` (deleted in tt-3, now DisplayMap)) must apply.
///
/// **Geometry SSOT = the field's OWN painted caret.** We build the folded field
/// with the caret at the TARGET model position, paint, and read the painted caret
/// x (which the CORRECT paint-direction map — unaffected by this bug — places at
/// the folded display boundary). We then move the caret to 0 and click at exactly
/// that x. Using the field's own cached paragraph for both the reference x and
/// the hit-test keeps the round-trip immune to the `from_simple_string` shaping
/// quirks that mis-place `z` after a combining mark / modifier letter — the click
/// and the caret share one geometry.
///
/// Two directions:
/// * **Shrinking** — model `ﬀz` (ﬀ = U+FB00, 3 model bytes) displays `FFZ`. Caret
///   after `ﬀ` = `CaretPos(1)` = model byte 3 = display byte 2 (after `FF`). The
///   buggy raw path feeds display byte 2 to `byte_to_caret_pos`, snapping INTO the
///   3-byte `ﬀ` → `CaretPos(0)` (teleports to the start).
/// * **Growing** — model `ŉz` (ŉ = U+0149, 2 model bytes) upper-folds to `ʼNz`
///   (`ʼ` U+02BC modifier apostrophe + `N` = 3 display bytes). Caret after `ŉ` =
///   `CaretPos(1)` = model byte 2 = display byte 3 (before `z`). The buggy raw
///   path feeds display byte 3 → model END → `CaretPos(2)` (past `z`).
///
/// (The issue's cited growing example `İ→i̇` is geometrically degenerate for a
/// CLICK witness — the combining dot U+0307 has zero advance, so display bytes 1
/// and 3 collapse to one x and the hit-test cannot distinguish them; `ŉ→ʼN` uses
/// SPACING glyphs to pin the identical display>model desync unambiguously.)
#[test]
fn click_round_trips_through_byte_length_changing_fold() {
    /// Build a folded field with the caret at target model USV `target`, read the
    /// painted caret x, move the caret to 0, click there, and return
    /// `(display, model, resolved_caret)`.
    fn round_trip(
        seed: &str,
        tf: TextTransform,
        target: usize,
        click_y: f32,
        size: Size,
    ) -> (String, String, CaretPos) {
        let (field, handle, calls) =
            build_and_paint(seed, tf, CaretSetup::Position(target), true, size);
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

/// Selecting the single model grapheme `ﬀ` (model USV 0..1) highlights the
/// display `FF` span (display bytes 0..2), NOT the whole `FFZ`. Pins the
/// `text_field_selection_local_rect` resolver mapping.
#[test]
fn selection_maps_to_folded_display_range() {
    on_main(|| {
        let bounds_size = Size {
            width: 320.0,
            height: 40.0,
        };

        let (field, _handle, _calls) = build_and_paint(
            "\u{FB00}z",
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
            "\u{FB00}z",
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
