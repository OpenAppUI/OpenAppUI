//! **CARD 3-mirror — `RichTextArea::text_transform` (display-only case fold).**
//!
//! Mirrors `behav_text_field_text_transform.rs` (the TextField REFERENCE) onto
//! the rich, multi-line, STYLED area. A `.text_transform(TextTransform)` area
//! renders the model plaintext case-folded PER STYLED RUN while the bound
//! **model value is untouched** — the same model↔display divergence as
//! `TextField`'s `password` mode, generalized to a rich area. Every witness pins
//! one leg of that contract off the PRODUCTION paint / hit-test path.
//!
//! **Geometry SSOT = a path-consistent CONTROL area.** The area shapes its body
//! through `TextLayoutEngine::layout_styled_items` (the transform path folds each
//! run's text then shapes those items). A CONTROL area built from the *literal*
//! folded string with `TextTransform::None` shapes an IDENTICAL item list, so its
//! painted caret x / selection bbox / ink width are EXACT ground truth for the
//! transform area (immune to any `from_simple_string`-vs-`layout_styled` shaping
//! divergence).
//!
//! * `display_transforms_but_model_unchanged` — the shaped display string is
//!   `HELLO` (proved on the `display_string_for_test` SSOT AND the real
//!   `DrawParagraph` ink width matching a control `HELLO` area and exceeding a
//!   control `hello` area), while `handle.text().with(str::to_owned)` is still `hello`.
//! * `caret_x_maps_through_byte_length_changing_fold` — a `ﬀ→FF` (3→2 byte)
//!   fold shifts the display byte scale; the painted caret lands after `FF`
//!   (control `FFZ` byte 2), NOT at the model byte 3 (the `FFZ` end past `Z`).
//! * `caret_stays_on_boundary_for_grapheme_count_changing_fold` — `ß→SS`
//!   (byte-preserving, 1→2 graphemes) lands the caret interior to `STRASSE`.
//! * `click_maps_to_correct_model_byte` — a click on the folded `HELLO` ink at
//!   `HEL|LO` resolves to MODEL byte 3 (`hel|lo`). LENGTH-PRESERVING only.
//! * `click_round_trips_through_byte_length_changing_fold` — the inverse
//!   (display→model) hit-test on folds where the byte scales DIVERGE: a click on
//!   the folded `FFZ` / `ʼNZ` boundary (using the area's OWN painted caret x)
//!   round-trips to the correct MODEL byte, proving the shared hit-test path
//!   un-folds the resolved display byte instead of feeding it raw to
//!   `byte_to_caret_pos` (which desyncs — `ﬀ→FF` teleports to `CaretPos(0)`,
//!   `ŉ→ʼN` overshoots to `CaretPos(2)`).
//! * `selection_maps_to_folded_display_range` (resolver) +
//!   `selection_highlight_paints_over_folded_glyphs` (paint) — selecting the
//!   single model grapheme `ﬀ` highlights the display `FF` span, not `FFZ`.
//! * `per_run_richstyle_composes_over_transformed_base` — a bold `world` run
//!   under an Uppercase fold shapes `HELLO `+bold`WORLD` — its body ink matches a
//!   control literal-bold `HELLO WORLD` area AND exceeds an all-plain Uppercase
//!   area (the bold survived the fold, composed over the transformed base).
//!
//! # AP#18 revert-replay (each observed RED, then re-applied GREEN) — see the
//! commit message for the per-witness revert list on `rich_text_area.rs`.
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_style::TextTransform;
use openapp_text::{
    caret::TextModelRegistryImpl, BytePos, CaretPos, RichStyle, StyledString, StyledTextModel,
};
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::{rich_text_area, RichTextArea, RichTextAreaHandle, Styled};

use openapp_widgets_testkit::on_main;

/// Production paint geometry constants (`RichTextArea::PADDING`) so the ground-
/// truth anchor matches the paint body's text origin.
const PADDING: Insets = Insets {
    top: 4.0,
    right: 6.0,
    bottom: 4.0,
    left: 6.0,
};

type Area = RichTextArea<StyledString>;
type Handle = RichTextAreaHandle<StyledString>;

const EPS: f32 = 1.5;

/// A uniform plain styled model.
fn styled(text: &str) -> StyledString {
    StyledString::with_text(text, RichStyle::plain())
}

/// A styled model whose `[bold_from..len]` byte range is BOLD (the rest plain) —
/// exercises the per-run RichStyle composition under a transform.
fn styled_bold_suffix(text: &str, bold_from: usize) -> StyledString {
    let mut m = StyledString::with_text(text, RichStyle::plain());
    m.set_style(
        BytePos(bold_from)..BytePos(text.len()),
        RichStyle::plain().with_bold(true),
    );
    m
}

/// How to configure the caret before the paint pass.
enum CaretSetup {
    /// Collapsed caret at USV position.
    Position(usize),
    /// Anchored selection `start..end` (USV).
    Selection(usize, usize),
}

/// Build a `text_transform` `RichTextArea`, install the caret via the production
/// register path, configure it, run one layout + paint pass into a `MockPainter`.
/// Returns the (live, same-thread) area + handle + recorded calls so the caller
/// can further drive `place_caret_at_for_test` / `selection_local_rect_for_test`
/// against the warm geometry.
fn build_and_paint(
    model: StyledString,
    transform: TextTransform,
    setup: CaretSetup,
    focused: bool,
    bounds_size: Size,
) -> (Area, Handle, Vec<PaintCall>) {
    openapp_text::install_default_text_model_registry_factory();

    let builder = rich_text_area(model).text_transform(transform);
    let handle = builder.handle();
    let mut area = builder.build();

    let mut registry = TextModelRegistryImpl::new();
    area.probe().register_model(&mut registry);

    let caret = area.probe().caret().expect("caret installed post-register");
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
    openapp_widgets_testkit::prepare_widget_geometry(&mut area, bounds);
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
    geometry_ctx.prepare_detached(&area, bounds);
    area.paint(&mut paint_ctx, bounds);

    (area, handle, painter.calls)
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

/// The body-ink width — the shaped `DrawParagraph` intrinsic width.
fn ink_width(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(|c| match c {
            PaintCall::DrawParagraph { intrinsic_size, .. } => Some(intrinsic_size.width),
            _ => None,
        })
        .expect("area shaped a paragraph")
}

/// Painted caret x (widget coords) of a control (or transform) area at `setup`.
fn painted_caret_x(model: StyledString, transform: TextTransform, at: usize, size: Size) -> f32 {
    let (_a, _h, calls) = build_and_paint(model, transform, CaretSetup::Position(at), true, size);
    find_caret_rect(&calls).expect("caret painted").origin.x
}

// ─────────────────────────────────────────────────────────────────────────

/// Display folds to `HELLO`; the model value stays `hello`. Proved on BOTH the
/// `display_string` SSOT AND the real shaped-ink width against control areas.
#[test]
fn display_transforms_but_model_unchanged() {
    on_main(|| {
        let size = Size {
            width: 360.0,
            height: 120.0,
        };

        let (area, handle, calls) = build_and_paint(
            styled("hello"),
            TextTransform::Uppercase,
            CaretSetup::Position(0),
            true,
            size,
        );

        assert_eq!(
            area.display_string_for_test(),
            "HELLO",
            "text_transform(Uppercase) must fold the DISPLAY string"
        );
        assert_eq!(
            handle.text().with(str::to_owned),
            "hello",
            "the MODEL value must be untouched (handle.text().with(str::to_owned) returns raw input)"
        );

        let folded_ink = ink_width(&calls);

        let (_a2, _h2, upper_calls) = build_and_paint(
            styled("HELLO"),
            TextTransform::None,
            CaretSetup::Position(0),
            true,
            size,
        );
        let plain_upper_ink = ink_width(&upper_calls);

        let (_a3, _h3, lower_calls) = build_and_paint(
            styled("hello"),
            TextTransform::None,
            CaretSetup::Position(0),
            true,
            size,
        );
        let plain_lower_ink = ink_width(&lower_calls);

        assert!(
            (folded_ink - plain_upper_ink).abs() <= EPS,
            "Uppercase-folded ink width {folded_ink} must match a control HELLO area {plain_upper_ink}"
        );
        assert!(
            folded_ink > plain_lower_ink + EPS,
            "folded HELLO ink {folded_ink} must be wider than plain hello ink {plain_lower_ink} \
             (proves the fold reached the shaped paragraph, not just a test accessor)"
        );
    });
}

/// A byte-length-changing fold (`ﬀ` U+FB00, 3 bytes → `FF`, 2 bytes) shifts the
/// display byte scale. Caret at model USV 1 (after `ﬀ`) must land after `FF`
/// (control `FFZ` byte 2), NOT at the model byte 3 (the `FFZ` end past `Z`).
#[test]
fn caret_x_maps_through_byte_length_changing_fold() {
    on_main(|| {
        let size = Size {
            width: 320.0,
            height: 120.0,
        };

        let (area, handle, calls) = build_and_paint(
            styled("\u{FB00}z"),
            TextTransform::Uppercase,
            CaretSetup::Position(1),
            true,
            size,
        );
        assert_eq!(area.display_string_for_test(), "FFZ");
        assert_eq!(
            handle.text().with(str::to_owned),
            "\u{FB00}z",
            "model keeps the ligature"
        );

        let caret_x = find_caret_rect(&calls).expect("caret painted").origin.x;

        // Path-consistent ground truth: a control "FFZ" area's caret at the SAME
        // display bytes. Correct = after "FF" (byte 2); buggy = the end (byte 3).
        let want_x = painted_caret_x(styled("FFZ"), TextTransform::None, 2, size);
        let buggy_end_x = painted_caret_x(styled("FFZ"), TextTransform::None, 3, size);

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

/// A grapheme-count-changing fold (`ß→SS`, byte-preserving, 1→2 graphemes) lands
/// the caret on a real display boundary interior to `STRASSE`. Caret at model
/// USV 5 (after `ß` in `straße`) → display byte 6 (after the second `S`).
#[test]
fn caret_stays_on_boundary_for_grapheme_count_changing_fold() {
    on_main(|| {
        let size = Size {
            width: 360.0,
            height: 120.0,
        };

        let (area, handle, calls) = build_and_paint(
            styled("stra\u{00DF}e"),
            TextTransform::Uppercase,
            CaretSetup::Position(5),
            true,
            size,
        );
        assert_eq!(area.display_string_for_test(), "STRASSE");
        assert_eq!(
            handle.text().with(str::to_owned),
            "stra\u{00DF}e",
            "model keeps the eszett"
        );

        let caret_x = find_caret_rect(&calls).expect("caret painted").origin.x;

        let want_x = painted_caret_x(styled("STRASSE"), TextTransform::None, 6, size);
        let end_x = painted_caret_x(styled("STRASSE"), TextTransform::None, 7, size);
        let start_x = painted_caret_x(styled("STRASSE"), TextTransform::None, 0, size);

        assert!(
            (caret_x - want_x).abs() <= EPS,
            "caret must land on the display boundary after the SS (byte 6): want {want_x}, got {caret_x}"
        );
        assert!(
            caret_x > start_x + EPS && caret_x < end_x - EPS,
            "caret must be interior to STRASSE (start {start_x}, end {end_x}); got {caret_x}"
        );
    });
}

/// A click on the folded `HELLO` ink at the `HEL|LO` boundary resolves to MODEL
/// byte 3 (`hel|lo`). The click x is computed off the FOLDED display geometry
/// (a path-consistent control `HELLO` area). LENGTH-PRESERVING (display == model).
#[test]
fn click_maps_to_correct_model_byte() {
    on_main(|| {
        let size = Size {
            width: 360.0,
            height: 120.0,
        };

        let (area, _handle, _calls) = build_and_paint(
            styled("hello"),
            TextTransform::Uppercase,
            CaretSetup::Position(0),
            true,
            size,
        );

        // The HEL|LO boundary x from a control HELLO area (identical geometry).
        let click_x = painted_caret_x(styled("HELLO"), TextTransform::None, 3, size);
        let click_y = PADDING.top + 2.0; // bounds.origin.y == 0; inside line 0.
        let moved = area.place_caret_at_for_test(openapp_geo::space::Point::new(click_x, click_y));
        assert!(moved, "click resolved to a caret position");

        let caret = area.probe().caret().expect("caret installed");
        assert_eq!(
            caret.position_value(),
            CaretPos(3),
            "a click on the folded HEL|LO boundary must land on MODEL byte 3 (hel|lo)"
        );
    });
}

/// **Inverse hit-test (display→model) on BYTE-LENGTH-CHANGING folds.** Uses the
/// area's OWN painted caret x as the click point (immune to shaping quirks): the
/// forward paint map places the caret at the folded display boundary; clicking
/// there must round-trip through the display→model inverse to the correct MODEL
/// position.
#[test]
fn click_round_trips_through_byte_length_changing_fold() {
    /// Build a folded area with the caret at target model USV `target`, read the
    /// painted caret x, move the caret to 0, click there, return
    /// `(display, model, resolved_caret)`.
    fn round_trip(
        model: StyledString,
        tf: TextTransform,
        target: usize,
        click_y: f32,
        size: Size,
    ) -> (String, String, CaretPos) {
        let (area, handle, calls) =
            build_and_paint(model, tf, CaretSetup::Position(target), true, size);
        let caret_x = find_caret_rect(&calls)
            .expect("caret painted at the target model position")
            .origin
            .x;
        let caret = area.probe().caret().expect("caret installed");
        // Move away so the click has to RESOLVE back to the target (not stay put).
        caret.set_position(CaretPos(0));
        let moved = area.place_caret_at_for_test(openapp_geo::space::Point::new(caret_x, click_y));
        assert!(moved, "click resolved to a caret position");
        (
            area.display_string_for_test(),
            handle.text().with(str::to_owned),
            caret.position_value(),
        )
    }

    on_main(|| {
        let size = Size {
            width: 320.0,
            height: 120.0,
        };
        let click_y = PADDING.top + 2.0; // bounds.origin.y == 0

        // ── Shrinking fold: model "ﬀz" → display "FFZ". ──
        let (disp, model, cp) = round_trip(
            styled("\u{FB00}z"),
            TextTransform::Uppercase,
            1,
            click_y,
            size,
        );
        assert_eq!(disp, "FFZ");
        assert_eq!(model, "\u{FB00}z", "model keeps the ligature");
        assert_eq!(
            cp,
            CaretPos(1),
            "a click on the FF|Z boundary (display byte 2) must round-trip to MODEL \
             byte 3 (after ﬀ) = CaretPos(1), NOT snap into the 3-byte ﬀ at CaretPos(0)"
        );

        // ── Growing fold: model "ŉz" → display "ʼNZ". ──
        let (disp2, model2, cp2) = round_trip(
            styled("\u{0149}z"),
            TextTransform::Uppercase,
            1,
            click_y,
            size,
        );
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
/// display `FF` span, NOT the whole `FFZ`. Pins the selection RESOLVER mapping.
#[test]
fn selection_maps_to_folded_display_range() {
    on_main(|| {
        let size = Size {
            width: 320.0,
            height: 120.0,
        };

        let (area, _handle, _calls) = build_and_paint(
            styled("\u{FB00}z"),
            TextTransform::Uppercase,
            CaretSetup::Selection(0, 1), // select the ﬀ
            true,
            size,
        );
        assert_eq!(area.display_string_for_test(), "FFZ");

        let rect = area
            .selection_local_rect_for_test()
            .expect("selection bbox resolved on the warm cache");

        // Ground truth from a control FFZ area selecting the display FF vs FFZ.
        let want_ff = control_selection_width(styled("FFZ"), 0, 2, size);
        let whole_ffz = control_selection_width(styled("FFZ"), 0, 3, size);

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
/// highlight covers the display `FF` span, not `FFZ`. Pins the paint body's
/// `transform_selection_paint_range` (deleted in tt-3, now DisplayMap) branch.
#[test]
fn selection_highlight_paints_over_folded_glyphs() {
    on_main(|| {
        let size = Size {
            width: 320.0,
            height: 120.0,
        };

        let (area, _handle, calls) = build_and_paint(
            styled("\u{FB00}z"),
            TextTransform::Uppercase,
            CaretSetup::Selection(0, 1),
            true,
            size,
        );
        assert_eq!(area.display_string_for_test(), "FFZ");

        let bbox =
            selection_highlight_bbox(&calls).expect("a selection highlight fill_rect was painted");

        let want_ff = control_selection_width(styled("FFZ"), 0, 2, size);
        let whole_ffz = control_selection_width(styled("FFZ"), 0, 3, size);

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

/// **Per-run RichStyle composes over the transformed base.** A bold run under an
/// Uppercase fold must keep its weight: the styled structure survives the case
/// fold. Proved on the body ink — the folded bold-run area's ink matches a
/// control literal-bold area (None) AND exceeds an all-plain Uppercase area.
///
/// The bold-vs-plain advance delta is only ~0.15px per glyph in the test font,
/// so a SHORT bold run cannot clear the geometry-noise floor; the run here is a
/// long ~34-glyph suffix, whose cumulative bold widening (~5px) clears `EPS`
/// with margin. The `mixed` prefix/suffix split also pins that the run stays
/// ALIGNED to the transformed text (a dropped or misaligned run collapses the
/// bold suffix onto the plain width).
#[test]
fn per_run_richstyle_composes_over_transformed_base() {
    on_main(|| {
        let size = Size {
            width: 700.0,
            height: 120.0,
        };

        // "prefix " (bytes 0..7) plain + a long BOLD suffix (bytes 7..).
        const CONTENT: &str = "prefix the quick brown fox jumps over it";
        const BOLD_FROM: usize = 7;

        let (area, handle, folded_calls) = build_and_paint(
            styled_bold_suffix(CONTENT, BOLD_FROM),
            TextTransform::Uppercase,
            CaretSetup::Position(0),
            true,
            size,
        );
        assert_eq!(
            area.display_string_for_test(),
            CONTENT.to_uppercase(),
            "the whole line folds to uppercase"
        );
        assert_eq!(
            handle.text().with(str::to_owned),
            CONTENT,
            "model keeps its case + runs"
        );
        let folded_bold_ink = ink_width(&folded_calls);

        // Control: the LITERAL uppercase string with the SAME bold suffix, no fold.
        let upper = CONTENT.to_uppercase();
        let (_a2, _h2, control_calls) = build_and_paint(
            styled_bold_suffix(&upper, BOLD_FROM),
            TextTransform::None,
            CaretSetup::Position(0),
            true,
            size,
        );
        let control_bold_ink = ink_width(&control_calls);

        // Control: the SAME text Uppercase-folded but ALL PLAIN (no bold run).
        let (_a3, _h3, plain_calls) = build_and_paint(
            styled(CONTENT),
            TextTransform::Uppercase,
            CaretSetup::Position(0),
            true,
            size,
        );
        let plain_folded_ink = ink_width(&plain_calls);

        assert!(
            (folded_bold_ink - control_bold_ink).abs() <= EPS,
            "the Uppercase-folded bold-run area's ink {folded_bold_ink} must match a \
             literal-bold uppercase area {control_bold_ink} — the bold run must \
             compose over the TRANSFORMED base (same glyphs, same weight)"
        );
        assert!(
            folded_bold_ink > plain_folded_ink + EPS,
            "the folded BOLD-run ink {folded_bold_ink} must exceed the all-plain \
             folded ink {plain_folded_ink} — a dropped or misaligned run style \
             would collapse the bold suffix onto the plain width"
        );
    });
}

/// Control selection width: build a NO-transform area, select the DISPLAY USV
/// range `start..end`, paint, and return the painted highlight bbox width. Used
/// as path-consistent ground truth for the folded selection witnesses.
fn control_selection_width(model: StyledString, start: usize, end: usize, size: Size) -> f32 {
    let (_a, _h, calls) = build_and_paint(
        model,
        TextTransform::None,
        CaretSetup::Selection(start, end),
        true,
        size,
    );
    selection_highlight_bbox(&calls)
        .expect("control selection highlight painted")
        .size
        .width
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
