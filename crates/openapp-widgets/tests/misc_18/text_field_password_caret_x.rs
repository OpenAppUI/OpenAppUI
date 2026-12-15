//! bug #6 (MED) — plain `TextField` password caret x measured against the
//! BULLET paragraph, not the model.
//!
//! The plain `TextField::paint` body shapes the displayed paragraph from
//! `password_glyphs()` (one `•` = U+2022 = 3 UTF-8 bytes per grapheme
//! cluster) but, pre-fix, fed the caret query a byte offset
//! (`model.caret_pos_to_byte`) computed against the REAL model text (1 byte
//! per ASCII char). That model BytePos lands MID-bullet (a non-char-boundary
//! in the bullet paragraph) → `LaidOutParagraph::caret_rect` returns the
//! empty rect → the painted caret x collapses to 0 / the left text edge /
//! inside the first bullet, NOT after the last bullet.
//!
//! `RichTextField` fixed the identical bug in p6-05a with a dedicated
//! `password_caret_x` (deleted in tt-3, now DisplayMap) helper (count clusters before the caret, scale by
//! `BULLET_BYTES = 3`, measure via `selection_rects`). This witness pins the
//! plain `TextField` to the same contract.
//!
//! The existing `text_field_password_redaction.rs` asserts only the bullet
//! COUNT; this witness asserts the painted caret X.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `self.password` branch in `text_field.rs::paint` (back to the
//! naive `model.caret_pos_to_byte` → `para.caret_rect` path) re-REDs
//! `password_caret_at_end_lands_after_last_bullet` and
//! `password_caret_advances_between_positions`: the end caret collapses to the
//! left edge / first-bullet interior instead of landing after the last bullet.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.
//!
//! Harness mirrors `seam_caret_rendered_at_position.rs` (focused stand-alone
//! paint into a `MockPainter`, narrow-rect caret extraction).

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Color;
use openapp_text::{caret::TextModelRegistryImpl, CaretPos, EditHistory, LaidOutParagraph};
use openapp_widget::{Renderable, Widget, WidgetArena};
use openapp_widgets::text_field;

use openapp_widgets_testkit::on_main;

/// Mirror the production paint geometry constants (`TextField::DEFAULT_FONT_SIZE`
/// / `PADDING`) so the ground-truth bullet paragraph + anchor match the paint
/// body's.
const DEFAULT_FONT_SIZE: f32 = 14.0;
const PADDING: Insets = Insets {
    top: 4.0,
    right: 6.0,
    bottom: 4.0,
    left: 6.0,
};

/// Build a focused password `TextField`, install caret via the production
/// register path, set the caret position, run layout + paint into a
/// `MockPainter`, return the recorded calls.
fn render_password_textfield_with_caret_at(
    seed: &str,
    caret_pos: usize,
    bounds_size: Size,
) -> Vec<PaintCall> {
    openapp_text::install_default_text_model_registry_factory();

    let model = EditHistory::new(openapp_text::GapBuffer::from(seed));
    let field = text_field(model).password(true).build();

    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);

    let caret = field
        .probe()
        .caret()
        .expect("caret installed post-register");
    caret.set_position(CaretPos(caret_pos));
    assert!(caret.visible_signal().peek(), "caret visible post-set");

    let mut painter = MockPainter::new();
    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);

    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let _style = style_fixture.computed_style().clone();

    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, openapp_widget::pseudo::FOCUS);
    let mut paint_ctx = style_fixture.clone().scale_factor(1.0).context(
        &mut painter as &mut dyn openapp_paint::Painter,
        widget_id,
        &arena,
    );
    // Explicit detached preparation uses the SAME focus/theme inputs as paint.
    let geometry_source = openapp_signals::Signal::new(Some(bounds));
    field
        .geometry()
        .expect("geometry declaration")
        .bind(geometry_source.read_only());
    let geometry_ctx = {
        // Explicit detached canvas uses the same numeric allocation.
        let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
            openapp_geo::space::Window,
        > = openapp_geo::Rect::new(
            bounds.origin.x,
            bounds.origin.y,
            bounds.size.width,
            bounds.size.height,
        );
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

/// The narrow caret fill_rect (width < 10px) among the recorded calls.
fn find_caret_rect(calls: &[PaintCall]) -> Option<Rect> {
    calls.iter().rev().find_map(|c| match c {
        PaintCall::FillRect { rect, .. } if rect.size.width < 10.0 => Some(*rect),
        _ => None,
    })
}

/// Ground-truth caret x AFTER `n_bullets` bullets, measured against a paragraph
/// shaped from `total_bullets` bullets (the field's full redacted glyph stream),
/// in widget coordinates. This shapes the SAME paragraph the production
/// `password_caret_x` (deleted in tt-3, now DisplayMap) measures and takes the right edge of the leading
/// `n_bullets` span — pinning the model-vs-bullet byte-scale fix.
fn bullet_caret_x(n_bullets: usize, total_bullets: usize, bounds: Rect) -> f32 {
    if n_bullets == 0 {
        return bounds.origin.x + PADDING.left;
    }
    let bullets: String = "\u{2022}".repeat(total_bullets);
    let para = LaidOutParagraph::from_simple_string(
        &bullets,
        DEFAULT_FONT_SIZE,
        Color::rgb(0, 0, 0),
        openapp_geo::LayoutDirection::Ltr,
    );
    let end = n_bullets * '\u{2022}'.len_utf8();
    let right = para
        .selection_rects(0..end)
        .iter()
        .map(|r| r.origin.x + r.size.width)
        .fold(f32::NEG_INFINITY, f32::max)
        .max(0.0);
    bounds.origin.x + PADDING.left + right
}

/// The caret x at the END of an `n_bullets`-bullet field (all N bullets precede
/// the caret).
fn bullet_para_end_caret_x(n_bullets: usize, bounds: Rect) -> f32 {
    bullet_caret_x(n_bullets, n_bullets, bounds)
}

/// bug #6 — caret at the END of a 2-char password field must land after the
/// LAST (2nd) bullet, ≈ 2× bullet advance, NOT at 0 / inside the first bullet.
///
/// Pre-fix: paint feeds the model BytePos(2) (real text "ab" = 2 bytes) into the
/// 6-byte bullet paragraph; BytePos(2) is mid-first-bullet (a non-char boundary)
/// → `caret_rect` returns the empty rect → caret x collapses to the left edge /
/// first-bullet interior — far left of the true 2-bullet end x.
#[test]
fn password_caret_at_end_lands_after_last_bullet() {
    on_main(|| {
        let bounds_size = Size {
            width: 360.0,
            height: 40.0,
        };
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);

        // "ab" → 2 bullets. Caret at end = CaretPos(2).
        let calls = render_password_textfield_with_caret_at("ab", 2, bounds_size);
        let caret_rect = find_caret_rect(&calls).expect("password caret painted");

        let want_x = bullet_para_end_caret_x(2, bounds);
        let first_bullet_x = bullet_para_end_caret_x(1, bounds);
        let eps = 1.5_f32;

        assert!(
            (caret_rect.origin.x - want_x).abs() <= eps,
            "password caret at end must land at the bullet-space end x {want_x} \
             (after both bullets); got {}. (Buggy model-BytePos→bullet-para path \
             lands near/inside the first bullet x {first_bullet_x}.)",
            caret_rect.origin.x
        );
        // The single discriminating inequality the bug fails: the caret must be
        // strictly RIGHT of the first bullet.
        assert!(
            caret_rect.origin.x > first_bullet_x - eps,
            "password caret at end must be right of the first bullet (x {}); got {}",
            first_bullet_x,
            caret_rect.origin.x
        );
    });
}

/// bug #6 — the caret advances through bullet-space as the position moves: the
/// caret after 3 bullets is strictly right of the caret after 1 bullet, and both
/// land at the leading-span right edge of the full 4-bullet field paragraph.
#[test]
fn password_caret_advances_between_positions() {
    on_main(|| {
        let bounds_size = Size {
            width: 320.0,
            height: 40.0,
        };
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);

        // "abcd" → 4 bullets.
        let x1 = find_caret_rect(&render_password_textfield_with_caret_at(
            "abcd",
            1,
            bounds_size,
        ))
        .expect("caret at 1")
        .origin
        .x;
        let x3 = find_caret_rect(&render_password_textfield_with_caret_at(
            "abcd",
            3,
            bounds_size,
        ))
        .expect("caret at 3")
        .origin
        .x;

        assert!(
            x3 > x1,
            "password caret at bullet 3 must be right of bullet 1: x1={x1}, x3={x3}"
        );

        let eps = 1.5_f32;
        assert!(
            (x1 - bullet_caret_x(1, 4, bounds)).abs() <= eps,
            "caret after 1 bullet must be at the 1-of-4 bullet x {}; got {x1}",
            bullet_caret_x(1, 4, bounds)
        );
        assert!(
            (x3 - bullet_caret_x(3, 4, bounds)).abs() <= eps,
            "caret after 3 bullets must be at the 3-of-4 bullet x {}; got {x3}",
            bullet_caret_x(3, 4, bounds)
        );
    });
}
