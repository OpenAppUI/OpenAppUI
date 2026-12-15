//! **RichTextField single-line horizontal scroll-to-caret (CARD 5, mirror).**
//!
//! The styled single-line editor shapes its one line at `f32::INFINITY` for
//! valid per-byte caret geometry. Before this card its `text_origin` had NO
//! horizontal scroll: a styled line wider than the box painted from a FIXED
//! origin and clipped at the right edge, so typing past the right edge walked
//! the caret out of the visible box. This mirrors `TextField`'s CARD 5 scroll:
//! an internal scroll offset keeps the caret inside the content box, folded into
//! the SAME paint-stamped `align_offset` cell every x-site (paint origin, caret
//! x, selection, hit-test, IME anchor) already reads.
//!
//! Same band-aid-immune observables as `behav_text_field_hscroll.rs` (a FOCUSED
//! stand-alone paint into a `MockPainter`: the caret `FillRect` x, the
//! `DrawParagraph` origin, and the production hit-test byte).
//!
//! # AP#18 revert-replay
//!
//! Stub the scroll term to zero — restore `let offset = align_off;` (drop the
//! `- scroll` fold) in `RichTextField::paint`, or make `caret_scroll_offset`
//! return `0.0` — and `typing_past_right_edge_keeps_the_caret_in_view` +
//! `navigating_to_start_brings_the_head_back` +
//! `hit_test_maps_a_left_edge_click_through_the_scroll` flip RED;
//! `short_text_is_not_scrolled` stays GREEN (its styled line fits).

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
use openapp_text::{caret::TextModelRegistryImpl, CaretPos, RichStyle, StyledString};
use openapp_widget::{Renderable, Widget, WidgetArena};
use openapp_widgets::{rich_text_field, RichTextField};

use common::on_main;

/// `RichTextField::PADDING` mirrored (6/6/4 L/R/T).
const PAD_L: f32 = 6.0;
const PAD_R: f32 = 6.0;
const PAD_TOP: f32 = 4.0;

/// A narrow field width so a modest ASCII string overflows it.
const WIDTH: f32 = 120.0;

/// Long ASCII line that overflows a 120px box many times over.
const LONG: &str = "The quick brown fox jumps over the lazy dog many times over";

/// A short line that fits comfortably inside the content box.
const SHORT: &str = "Hi";

/// Build a FOCUSED single-line `RichTextField` over `text` with the production
/// caret installed, returning the owned field + the fixed paint arena/id/bounds
/// so a caller can drive multiple paint frames (the scroll offset PERSISTS on
/// the field across frames).
fn focused_field(
    text: &str,
) -> (
    RichTextField<StyledString>,
    impl std::ops::Deref<Target = WidgetArena>,
    WidgetId,
    Rect,
) {
    openapp_text::install_default_text_model_registry_factory();

    let field = rich_text_field(StyledString::with_text(text, RichStyle::plain())).build();

    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);

    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, WIDTH, 40.0);
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, openapp_widget::pseudo::FOCUS);
    (field, arena, widget_id, bounds)
}

/// Run one genuine layout + paint frame and return the recorded calls. Re-running
/// is safe: the paragraph cache + scroll offset live on the field and persist
/// across frames; only the taffy tree is rebuilt per frame.
fn paint_frame(
    field: &mut RichTextField<StyledString>,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    arena: &WidgetArena,
    widget_id: WidgetId,
    bounds: Rect,
) -> Vec<PaintCall> {
    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let style = style_fixture.computed_style().clone();

    // D9 — re-prepare the paint-owned geometry BEFORE every capture, mirroring
    // the mounted runtime (a bare `Caret::set_position` bumps the widget-
    // invalidation clock via the subscribed CaretView, so `prepare_text_geometry`
    // re-homes the scroll each frame; verified by D6, see
    // docs/build/main-green/LEDGER.md R4 §1 "D6 HANDOFF TO D9"). Without it the
    // paint-owned fallback prepares ONCE and frame 2 reuses frame-1's baked
    // scroll. Prepared against this fixture's OWN focused arena so the FOCUS-gated
    // caret still paints — completing the text detached-fixture geometry migration
    // R4 round-1 deferred, WITHOUT weakening any assertion.
    // Bind the committed bounds the runtime binds at mount so the click path
    // (`place_at` reads `layout_bounds`) resolves a byte — the paint-owned
    // fallback used to bind this the first time it prepared, but preparing here
    // skips that fallback, so bind it explicitly (the testkit
    // `prepare_widget_geometry` seam does the same via `bind_geometry`).
    assert!(field.geometry().is_some(), "geometry declaration");
    geo.publish(field, bounds);
    let app_theme = openapp_style::Theme::light();
    let gctx = {
        let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
            openapp_geo::space::Window,
        > = detached_canvas_viewport(bounds);
        let __geometry_ctx_migration_0_theme: &openapp_style::ComputedStyle = &style;
        let __geometry_ctx_migration_0_app_theme: &openapp_style::Theme = &app_theme;
        let __geometry_ctx_migration_0_arena: &openapp_widget::WidgetArena = arena;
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
    field.prepare_geometry(&gctx, bounds);

    let mut painter = MockPainter::new();
    let mut paint_ctx = style_fixture.clone().scale_factor(1.0).context(
        &mut painter as &mut dyn Painter,
        widget_id,
        arena,
    );
    field.paint(&mut paint_ctx, bounds);
    painter.calls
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

/// The x of the narrow (`CARET_WIDTH`) caret `FillRect` a focused field paints.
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

/// **Arm 1 — typing past the right edge keeps the caret INSIDE the content box.**
///
/// **RED before the fix:** the end caret sits at `PADDING.left + ink` ≈ 400 (far
/// right of the 120px box) and the origin stays pinned at `PADDING.left`.
#[test]
fn typing_past_right_edge_keeps_the_caret_in_view() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let (mut field, arena, id, bounds) = focused_field(LONG);
            let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let caret = field.probe().caret().expect("caret installed");
            caret.set_position(CaretPos(LONG.chars().count())); // caret at end

            let calls = paint_frame(&mut field, &mut field_geo, &arena, id, bounds);
            let ink = ink_width(&calls);
            let origin = paragraph_origin_x(&calls);
            let cx = caret_x(&calls);
            let content_right = WIDTH - PAD_R;

            eprintln!(
                "[RTF-hscroll] arm1: ink {ink} origin {origin} caret {cx} content_right {content_right}"
            );

            assert!(
                ink > WIDTH,
                "fixture sanity: the long line must overflow the field (ink {ink} > {WIDTH})"
            );
            assert!(
                cx <= content_right + 1.0 && cx >= PAD_L - 1.0,
                "the end-of-text caret must stay INSIDE the content box \
                 [{PAD_L}, {content_right}] as the line overflows; got caret x {cx}. \
                 A caret at ~{} means the field never scrolled to the caret.",
                PAD_L + ink
            );
            assert!(
                cx >= content_right - 12.0,
                "the caret must sit AT the right content edge when at end-of-overflow \
                 (got {cx}, expected near {content_right})"
            );
            assert!(
                origin < PAD_L - 1.0,
                "an overflowing line with the caret at end must scroll its head LEFT \
                 of PADDING.left ({PAD_L}); got origin {origin}."
            );
        });
    });
}

/// **Arm 2 — navigating back to the start brings the head into view.**
///
/// **RED before the fix:** both frames pin the origin at `PADDING.left`, so
/// frame-2's origin does not move right of frame-1's.
#[test]
fn navigating_to_start_brings_the_head_back() {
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
            let (mut field, arena, id, bounds) = focused_field(LONG);
            let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let caret = field.probe().caret().expect("caret installed");

            caret.set_position(CaretPos(LONG.chars().count()));
            let f1 = paint_frame(&mut field, &mut field_geo, &arena, id, bounds);
            let origin1 = paragraph_origin_x(&f1);

            let caret = field.probe().caret().expect("caret installed");
            caret.set_position(CaretPos(0));
            let f2 = paint_frame(&mut field, &mut field_geo, &arena, id, bounds);
            let origin2 = paragraph_origin_x(&f2);
            let cx2 = caret_x(&f2);

            eprintln!("[RTF-hscroll] arm2: origin1 {origin1} origin2 {origin2} caret2 {cx2}");

            assert!(
                origin2 > origin1 + 20.0,
                "navigating from end to start must slide the ink origin RIGHT (bring \
                 the head back); got origin1 {origin1} origin2 {origin2}. Equal means \
                 the field never scrolled."
            );
            assert!(
                (origin2 - PAD_L).abs() < 1.0,
                "with the caret at the START the origin must be back at PADDING.left \
                 ({PAD_L}); got {origin2}"
            );
            assert!(
                (cx2 - PAD_L).abs() < 2.0,
                "the caret at the start of the line sits at the left content edge \
                 ({PAD_L}); got {cx2}"
            );
        });
    });
}

/// **Arm 3 — a styled line that FITS is never scrolled (regression guard).**
#[test]
fn short_text_is_not_scrolled() {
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
            let (mut field, arena, id, bounds) = focused_field(SHORT);
            let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let caret = field.probe().caret().expect("caret installed");
            caret.set_position(CaretPos(SHORT.chars().count()));

            let calls = paint_frame(&mut field, &mut field_geo, &arena, id, bounds);
            let ink = ink_width(&calls);
            let origin = paragraph_origin_x(&calls);
            let cx = caret_x(&calls);

            eprintln!("[RTF-hscroll] arm3: ink {ink} origin {origin} caret {cx}");

            assert!(
                ink < WIDTH - PAD_L - PAD_R,
                "fixture sanity: the short line must FIT the content box (ink {ink})"
            );
            assert!(
                (origin - PAD_L).abs() < 1.0,
                "a fitting line must NOT scroll — the ink origin stays at PADDING.left \
                 ({PAD_L}); got {origin}."
            );
            assert!(
                cx > PAD_L + 4.0 && cx < WIDTH - PAD_R,
                "the end caret tracks the (unscrolled) ink right edge inside the box; \
                 got {cx}"
            );
        });
    });
}

/// **Arm 4 (hit-test) — a click maps through the scroll offset.**
///
/// **RED before the fix:** `pad_left` carries no scroll, so a left-edge click
/// maps to paragraph-local x ≈ 2 → byte ~0.
#[test]
fn hit_test_maps_a_left_edge_click_through_the_scroll() {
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
            let (mut field, arena, id, bounds) = focused_field(LONG);
            let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let caret = field.probe().caret().expect("caret installed");
            caret.set_position(CaretPos(LONG.chars().count())); // caret at end → scrolled

            let _ = paint_frame(&mut field, &mut field_geo, &arena, id, bounds);

            let clicked = field.place_caret_at_for_test(openapp_geo::space::Point::new(
                PAD_L + 2.0,
                PAD_TOP + 8.0,
            ));
            assert!(clicked, "the click must resolve to a byte");
            // Canonical synchronous read (not the settle-based `position()`
            // projection) — docs/selection-text-inventory.md, "Settlement and
            // command semantics".
            let byte = field.probe().caret().expect("caret").peek_position().0;

            eprintln!("[RTF-hscroll] arm4: left-edge click byte {byte}");
            assert!(
                byte > 20,
                "a click at the LEFT content edge of a right-scrolled field must land \
                 on a LATE byte (the glyph visible there after the head scrolled off), \
                 not the start; got byte {byte}. A byte near 0 means the hit-test did \
                 not receive the scroll offset."
            );
            assert!(
                byte < LONG.len(),
                "sanity: the left-edge click lands before the end ({}); got {byte}",
                LONG.len()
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
