//! P1.10.13 L14 seam — caret is actually painted at a position
//! reflecting `caret.position()`.
//!
//! **Producer:** seed model + caret at known position N; trigger paint
//! pass through `MockPainter`.
//!
//! **Consumer:** `TextField::paint` caret rendering at
//! `text_field.rs:908-944` (SA65 — post-fix wiring through
//! `LaidOutParagraph::caret_rect`).
//!
//! # The caret-state-transition this test pins
//!
//! Paint reads `caret.position()` and renders the caret rect at an x
//! coordinate corresponding to that byte offset.
//!
//! # SA65 — DEFERRAL RESOLVED
//!
//! Originally filed as a P1.10.13 L14 "XXX-V0.2" deferral citing a
//! supposed missing `LaidOutParagraph::x_at_glyph_offset` API. The
//! deferral was MISDIAGNOSED — `LaidOutParagraph::caret_rect` (at
//! `crates/openapp-text/src/paragraph.rs:334`) was already public and
//! already in use elsewhere in the workspace (e.g.
//! `crates/openapp-widgets/src/text_area.rs:489` for soft-wrap
//! caret-nav). SA65 wired the existing API into the production
//! TextField + TextArea paint bodies, closing Class E #16 without
//! needing a v0.2 API extension.
//!
//! The v0.1 hardcoded-x sub-test (below) is now a HISTORICAL marker
//! captured as `#[ignore]`d documentation; the forward-looking
//! sub-test is the load-bearing pass.
//!
//! # Mutation-resistance witness
//!
//! Reverting `text_field.rs::paint` to the pre-SA65 form (caret rect x
//! pinned at `text_origin.x` regardless of `caret.position()`) turns
//! the forward-looking sub-test RED: the recorded caret rect at byte
//! offset 3 has the same x as the rect at byte offset 0.
//!
//! # AP#11 BINDING — registry-tracked resolution
//!
//! Tracked in:
//! - `docs/build/questions.md` SA65 ledger entry
//! - `docs/compaction_temp.md` §10 deferrals registry (L14 marked
//!   RESOLVED via SA65; `glyph_offset_at_x` deferral retained — still
//!   needed for L4 click→caret + L5 drag-selection).

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_text::{caret::TextModelRegistryImpl, EditHistory};
use openapp_widget::{Renderable, Widget, WidgetArena};
use openapp_widgets::text_field;

use openapp_widgets_testkit::on_main;

/// Build a TextField, install caret via production register path, set
/// caret position, run layout + paint into a MockPainter, return the
/// recorded call sequence.
fn render_textfield_with_caret_at(
    seed: &str,
    caret_pos: usize,
    bounds_size: Size,
) -> Vec<PaintCall> {
    openapp_text::install_default_text_model_registry_factory();

    let model = EditHistory::new(openapp_text::GapBuffer::from(seed));
    let field = text_field(model).build();

    // Register text model — installs caret via SA49 path.
    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);

    let caret = field
        .probe()
        .caret()
        .expect("L14: caret installed post-register");
    // **Phase 3.1 D1 BINDING.** `set_position` takes `CaretPos`; the
    // test helper's `caret_pos: usize` parameter wraps at the call
    // site. Test consumers stay `usize`-typed for the per-glyph
    // sweep.
    caret.set_position(openapp_text::CaretPos(caret_pos));
    assert!(caret.visible_signal().peek(), "caret visible post-set");

    let mut painter = MockPainter::new();
    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);

    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let _style = style_fixture.computed_style().clone();
    // P3.7b: stand-alone TextField paint — fresh arena+id. TextField's
    // paint body polls the arena's DISABLED bit but the default
    // `is_disabled = Static(false)` keeps the bit at 0, so the
    // disabled overlay does not apply.
    //
    // P3.5.7 closure-sharing protocol §5: post-P3.5.7 the caret-paint
    // branch additionally gates on `(bits & pseudo::FOCUS) != 0`.
    // Without this bit set the caret rect would not paint and the
    // L14 carat-position-vs-pixel-x assertion at the bottom of this
    // file would FAIL. Seed the FOCUS bit via the `__test_set_pseudo_
    // state_bit` helper so the production gate evaluates true under
    // the stand-alone-paint harness.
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
        let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
            openapp_geo::space::Window,
        > = openapp_geo::Rect::new(0.0, 0.0, bounds_size.width, bounds_size.height);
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

/// Find the narrow caret fill_rect call (width < 10px) in the
/// recorded call list. The caret rect is narrow (~2px wide) compared
/// to the background fill_rect (full bounds width).
fn find_caret_rect(calls: &[PaintCall]) -> Option<Rect> {
    for call in calls.iter().rev() {
        if let PaintCall::FillRect { rect, .. } = call {
            if rect.size.width < 10.0 {
                return Some(*rect);
            }
        }
    }
    None
}

/// **L14 sub-test — the pre-SA65 v0.1 hardcoded-x defect is RETIRED.**
///
/// Historical context: pre-SA65 the TextField paint body rendered the
/// caret at a hardcoded `text_origin.x` regardless of `caret.position()`,
/// so the caret rects for byte offset 0 and byte offset 3 shared an
/// IDENTICAL x. This sub-test used to pin that defect verbatim
/// (`assert_eq!`) and was `#[ignore]`d. SA65 fixed the paint body to wire
/// `LaidOutParagraph::caret_rect`, so the two rects now differ — the old
/// `assert_eq!` became a permanently-inverted stale witness (the
/// `39bad1320` ignore-sweep surfaced it RED). Per the "no `#[ignore]` on
/// main" policy the witness is REASSERTED to the post-SA65 reality: caret
/// x MUST depend on `caret.position()`, so the offset-0 and offset-3 rects
/// are no longer equal. The strict `x3 > x0` ordering + explicit
/// mutation-resistance live in the forward-looking companion
/// `seam_caret_rendered_at_pixel_position_matching_caret_position`.
#[test]
fn seam_caret_rendered_at_pixel_position_v0_1_hardcoded_x() {
    on_main(|| {
        let bounds_size = Size {
            width: 320.0,
            height: 40.0,
        };

        let calls_at_0 = render_textfield_with_caret_at("abcdef", 0, bounds_size);
        let calls_at_3 = render_textfield_with_caret_at("abcdef", 3, bounds_size);

        let caret_rect_0 =
            find_caret_rect(&calls_at_0).expect("L14: caret fill_rect found in render at pos 0");
        let caret_rect_3 =
            find_caret_rect(&calls_at_3).expect("L14: caret fill_rect found in render at pos 3");

        // REASSERTED post-SA65: the caret x now tracks
        // `caret.position()`,
        // so the offset-0 and offset-3 rects must NO LONGER share an x.
        // Reverting the SA65 paint fix (caret re-pinned at `text_origin.x`)
        // flips this RED.
        assert_ne!(
            caret_rect_0.origin.x, caret_rect_3.origin.x,
            "REASSERTED post-SA65: TextField caret x MUST depend on \
             caret.position() — the pre-SA65 hardcoded `text_origin.x` \
             defect (text_field.rs:908-918) is retired. Got an identical \
             x_at_0 == x_at_3 == {}, i.e. the caret is not tracking position.",
            caret_rect_0.origin.x
        );
    });
}

/// **L14 forward-looking pin — caret rect x reflects `caret.position()`.**
///
/// SA65 un-ignored this as the load-bearing pass. The production
/// paint body now calls `LaidOutParagraph::caret_rect` and translates
/// by `text_origin`; the recorded caret rect for byte offset 3 MUST
/// have a strictly larger x than the rect for byte offset 0 (the
/// "abcdef" seed renders all monospace-width-ish glyphs, so this is
/// a strict inequality, not just `>=`).
///
/// Mutation-resistance: reverting the SA65 paint fix (caret_rect x
/// pinned at `text_origin.x`) turns this RED — `caret_rect_3.origin.x
/// == caret_rect_0.origin.x` and the strict inequality fails.
#[test]
fn seam_caret_rendered_at_pixel_position_matching_caret_position() {
    on_main(|| {
        let bounds_size = Size {
            width: 320.0,
            height: 40.0,
        };

        let calls_at_0 = render_textfield_with_caret_at("abcdef", 0, bounds_size);
        let calls_at_3 = render_textfield_with_caret_at("abcdef", 3, bounds_size);

        let caret_rect_0 = find_caret_rect(&calls_at_0).expect("caret rect at 0");
        let caret_rect_3 = find_caret_rect(&calls_at_3).expect("caret rect at 3");

        assert!(
            caret_rect_3.origin.x > caret_rect_0.origin.x,
            "SA65 BINDING — caret rendered at byte offset 3 MUST be \
             visually right of caret at byte offset 0. Pre-SA65: both \
             rendered at `text_origin.x`. Production fix wires \
             `LaidOutParagraph::caret_rect` into the TextField paint \
             body. Got x_at_0={}, x_at_3={}.",
            caret_rect_0.origin.x,
            caret_rect_3.origin.x
        );
    });
}
