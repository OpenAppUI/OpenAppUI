//! **TextField single-line horizontal scroll-to-caret (CARD 5).**
//!
//! A single-line field shapes its one line at `f32::INFINITY` so the FULL text
//! lays out with correct per-byte caret geometry. Before this card, the drawn
//! `text_origin` had NO horizontal scroll: a line wider than the box painted
//! from a FIXED origin (`PADDING.left` + the alignment offset) and CLIPPED at
//! the right edge — so as the user typed past the right edge the caret walked
//! straight out of the visible box and vanished. The tail of a long value was
//! un-navigable: the caret could sit at x = 400 in a 120px box.
//!
//! This card adds an internal horizontal scroll offset that keeps the caret
//! inside the content box. It is threaded through the SAME x-sites the
//! single-line alignment offset already is (the paint origin, the caret x, the
//! selection, the hit-test, and the IME anchor) by FOLDING it into the paint-
//! stamped `align_offset` cell — so every consumer that already reads that one
//! value picks the scroll up for free and no x-site can drift.
//!
//! # The band-aid-immune observables
//!
//! Every arm drives a FOCUSED stand-alone `text_field(..)` paint into a
//! `MockPainter` (the same harness `behav_text_field_typography.rs`'s alignment
//! arms use) and reads what the painter actually recorded:
//!
//! * **the caret x** — the narrow (`CARET_WIDTH`) `FillRect` a focused field
//!   paints for the collapsed caret;
//! * **the ink origin** — the `DrawParagraph` origin x (where the glyphs start);
//! * **the resolved click byte** — the production hit-test (`place_at`) run
//!   against the SAME painted geometry.
//!
//! # AP#18 revert-replay
//!
//! Stub the scroll term to zero — restore `let offset = align_off;` (drop the
//! `- scroll` fold) in `TextField::paint`, or make `caret_scroll_offset` return
//! `0.0` — and:
//!
//! * `typing_past_right_edge_keeps_the_caret_in_view` flips RED (the end caret
//!   parks at `PADDING.left + ink` ≈ 400, far outside the 120px box);
//! * `navigating_to_start_brings_the_head_back` flips RED (frame-2 origin no
//!   longer moves right of frame-1's — both stay at `PADDING.left`);
//! * `hit_test_maps_a_left_edge_click_through_the_scroll` flips RED (a click at
//!   the left content edge of a right-scrolled field resolves to byte ~0 instead
//!   of a late byte).
//!
//! `short_text_is_not_scrolled` stays GREEN both before and after — its line
//! fits, so the scroll term is 0 and the alignment offset alone governs.
//!
//! # Arm 5 — the empty-state placeholder must reset the scroll
//!
//! `clearing_an_overflowing_field_resets_the_placeholder_scroll` drives the
//! very common search-box flow: type an overflowing value (which scrolls the
//! field right, building up the internal `scroll_offset`), then CLEAR the field
//! so the gray placeholder reappears. The placeholder — which itself overflows
//! the box — must paint from its HEAD at `PADDING.left`, not from the stale
//! content scroll. RED before the empty-branch reset: `caret_scroll_offset`
//! (called with `caret_glyph_x == None` in the empty state) RETAINS the
//! just-cleared content's scroll (clamped only to the placeholder's own
//! `max_scroll`), so the placeholder head paints far LEFT of `PADDING.left` —
//! showing only its tail. The one-line fix forces the scroll to 0 whenever the
//! field is empty, mirroring `RichTextField`'s empty branch.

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
use openapp_widgets::{text_field, TextField, TextFieldHandle};

use common::on_main;

/// `TextField::PADDING` mirrored for the content-rect math (6/6/4 L/R/T).
const PAD_L: f32 = 6.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;
const PAD_R: f32 = 6.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;
const PAD_TOP: f32 = 4.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;

/// A narrow field width so a modest ASCII string overflows it.
const WIDTH: f32 = 120.0;

/// Long ASCII line that overflows a 120px box many times over. ASCII ⇒
/// `CaretPos` (a USV count) equals the byte count, so `set_position` /
/// hit-test bytes line up 1:1.
const LONG: &str = "The quick brown fox jumps over the lazy dog many times over";

/// A short line that fits comfortably inside the content box.
const SHORT: &str = "Hi";

/// A placeholder that itself OVERFLOWS the 120px box, so its own `max_scroll`
/// is large. Arm 5 needs an overflowing placeholder: only then does the stale
/// content scroll survive the empty-branch clamp (`clamp(0, placeholder_max)`)
/// and the missing-reset defect become observable.
const LONG_PLACEHOLDER: &str = "Search all of the files in this project and more";

/// Build a FOCUSED single-line field over `text` with the production caret
/// installed, returning the owned field + the fixed paint arena/id/bounds so a
/// caller can drive multiple paint frames (the scroll offset PERSISTS on the
/// field across frames — the whole point of the incremental keep-caret-in-view
/// behavior).
fn focused_field(
    text: &str,
) -> (
    TextField<EditHistory<openapp_text::GapBuffer>>,
    impl std::ops::Deref<Target = WidgetArena>,
    WidgetId,
    Rect,
) {
    openapp_text::install_default_text_model_registry_factory();

    let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(text))).build();

    // Install the production caret via the same hook `insert_dyn` fires.
    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);

    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, WIDTH, 40.0);
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, openapp_widget::pseudo::FOCUS);
    (field, arena, widget_id, bounds)
}

/// Like [`focused_field`] but with a `placeholder` set + a live
/// [`TextFieldHandle`] (minted pre-`build()` so it shares the field's model
/// `Rc`) so the caller can `clear()` the model between frames. Arm 5 needs the
/// empty-state placeholder render path.
#[allow(clippy::type_complexity)]
fn focused_field_with_placeholder(
    text: &str,
    placeholder: &str,
) -> (
    TextField<EditHistory<openapp_text::GapBuffer>>,
    TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
    impl std::ops::Deref<Target = WidgetArena>,
    WidgetId,
    Rect,
) {
    openapp_text::install_default_text_model_registry_factory();

    let builder =
        text_field(EditHistory::new(openapp_text::GapBuffer::from(text))).placeholder(placeholder);
    // Mint the handle BEFORE `build()` consumes the builder — it clones the
    // model `Rc`, which `build()` then moves verbatim into the field, so the
    // handle stays wired to the built field's model.
    let handle = builder.handle();
    let field = builder.build();

    let mut registry = TextModelRegistryImpl::new();
    field.probe().register_model(&mut registry);

    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, WIDTH, 40.0);
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, openapp_widget::pseudo::FOCUS);
    (field, handle, arena, widget_id, bounds)
}

/// Run one genuine layout + paint frame of `field` and return the recorded
/// calls. Re-running is safe: the paragraph cache + scroll offset live on the
/// field and persist across frames; only the taffy tree is rebuilt per frame.
fn paint_frame(
    field: &mut TextField<EditHistory<openapp_text::GapBuffer>>,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    arena: &WidgetArena,
    widget_id: WidgetId,
    bounds: Rect,
) -> Vec<PaintCall> {
    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let style = style_fixture.computed_style().clone();

    // D9 — re-prepare the paint-owned geometry BEFORE every capture, mirroring
    // the mounted runtime. A bare `Caret::set_position` bumps the widget-
    // invalidation clock (the field's subscribed CaretView blink/position feeds
    // it), so `Runtime::prepare_geometry` re-walks and `prepare_text_geometry`
    // re-homes the scroll from the fresh caret each frame (verified by D6; see
    // docs/build/main-green/LEDGER.md R4 §1 "D6 HANDOFF TO D9"). Without this the
    // paint-owned fallback prepares ONCE (frame 1) and frame 2 reuses frame-1's
    // baked scroll — the detached-fixture geometry migration R4 round-1 deferred
    // for the text family. Prepared against this fixture's OWN focused arena so
    // the FOCUS-gated caret still paints (a fresh unfocused arena would suppress
    // it), completing the migration WITHOUT weakening any assertion.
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
/// The background is a `FillRrect` and a collapsed caret paints no selection, so
/// the only thin `FillRect` is the caret.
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
/// A long value with the caret at end overflows the 120px field. The end caret
/// must be parked at the right content edge (`WIDTH - PADDING.right`), inside
/// `[PADDING.left, WIDTH - PADDING.right]`. The paragraph origin must have
/// scrolled LEFT of `PADDING.left` (its head clipped off) so the tail — where
/// the caret is — is visible.
///
/// **RED before the fix:** with no scroll the end caret sits at
/// `PADDING.left + ink` ≈ 400 (far right of the 120px box) and the origin stays
/// pinned at `PADDING.left`.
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
                "[TF-hscroll] arm1: ink {ink} origin {origin} caret {cx} content_right {content_right}"
            );

            assert!(
                ink > WIDTH,
                "fixture sanity: the long line must overflow the field (ink {ink} > {WIDTH})"
            );
            // THE headline: the caret cannot leave the visible content box.
            assert!(
                cx <= content_right + 1.0 && cx >= PAD_L - 1.0,
                "the end-of-text caret must stay INSIDE the content box \
                 [{PAD_L}, {content_right}] as the line overflows; got caret x {cx}. \
                 A caret at ~{} means the field never scrolled to the caret (the \
                 overflow-clips-the-caret defect this card fixes).",
                PAD_L + ink
            );
            // And it is parked AT the right edge (the newest glyph is visible).
            assert!(
                cx >= content_right - 12.0,
                "the caret must sit AT the right content edge when the caret is at \
                 end-of-overflow (got {cx}, expected near {content_right})"
            );
            // The ink head scrolled off the left edge.
            assert!(
                origin < PAD_L - 1.0,
                "an overflowing line with the caret at end must scroll its head LEFT \
                 of PADDING.left ({PAD_L}); got origin {origin}. Origin == PADDING.left \
                 means no scroll was applied."
            );
        });
    });
}

/// **Arm 2 — navigating back to the start brings the head into view.**
///
/// Two frames on the SAME field (the scroll state persists): frame 1 with the
/// caret at end (scrolled right), frame 2 with the caret at the start. Moving to
/// the start must slide the ink origin RIGHT again (back to `PADDING.left`) so
/// the head of the value reappears, and the caret returns to the left edge.
///
/// **RED before the fix:** both frames pin the origin at `PADDING.left` (no
/// scroll ever), so frame-2's origin does not move right of frame-1's.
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

            // Frame 1: caret at end → scrolled right.
            caret.set_position(CaretPos(LONG.chars().count()));
            let f1 = paint_frame(&mut field, &mut field_geo, &arena, id, bounds);
            let origin1 = paragraph_origin_x(&f1);

            // Frame 2: caret at start → the head must come back.
            let caret = field.probe().caret().expect("caret installed");
            caret.set_position(CaretPos(0));
            let f2 = paint_frame(&mut field, &mut field_geo, &arena, id, bounds);
            let origin2 = paragraph_origin_x(&f2);
            let cx2 = caret_x(&f2);

            eprintln!("[TF-hscroll] arm2: origin1 {origin1} origin2 {origin2} caret2 {cx2}");

            assert!(
                origin2 > origin1 + 20.0,
                "navigating from end to start must slide the ink origin RIGHT (bring \
                 the head back into view); got origin1 {origin1} origin2 {origin2}. \
                 Equal means the field never scrolled — the caret at end stayed \
                 off-screen instead of pulling the view with it."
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

/// **Arm 3 — a line that FITS is never scrolled (regression guard).**
///
/// Short text under the default `Start` alignment left-pins at `PADDING.left`
/// with the caret tracking the ink's right edge. The scroll term must be 0 — the
/// alignment offset alone governs. GREEN before and after the fix; it guards
/// against a scroll that fires on fitting text (which would jitter every short
/// field and move the pixel goldens).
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

            eprintln!("[TF-hscroll] arm3: ink {ink} origin {origin} caret {cx}");

            assert!(
                ink < WIDTH - PAD_L - PAD_R,
                "fixture sanity: the short line must FIT the content box (ink {ink})"
            );
            assert!(
                (origin - PAD_L).abs() < 1.0,
                "a fitting line must NOT scroll — the ink origin stays at PADDING.left \
                 ({PAD_L}); got {origin}. A non-`PADDING.left` origin means the scroll \
                 fired on text that fits."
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
/// After the field scrolls to the end (head off-screen left), a click at the
/// LEFT content edge must resolve to a LATE byte (the glyph currently visible
/// there), not byte ~0. This independently pins that the click path (`place_at`
/// via `EditTarget.pad_left`) received the scroll offset — a hit-test that
/// missed it would resolve the same click to the start, landing the caret on a
/// different glyph than the user sees (the wrong-glyph defect the "missed site
/// drifts the caret" trap warns about).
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

            // Paint primes last_bounds + the scrolled align_offset the click reads.
            let _ = paint_frame(&mut field, &mut field_geo, &arena, id, bounds);

            // Click just inside the LEFT content edge.
            let clicked = field.place_caret_at_for_test(openapp_geo::space::Point::new(
                PAD_L + 2.0,
                PAD_TOP + 8.0,
            ));
            assert!(clicked, "the click must resolve to a byte");
            // Canonical synchronous read (not the settle-based `position()`
            // projection) — docs/selection-text-inventory.md, "Settlement and
            // command semantics".
            let byte = field.probe().caret().expect("caret").peek_position().0;

            eprintln!("[TF-hscroll] arm4: left-edge click byte {byte}");
            assert!(
                byte > 20,
                "a click at the LEFT content edge of a right-scrolled field must land \
                 on a LATE byte (the glyph visible there after the head scrolled off), \
                 not the start; got byte {byte}. A byte near 0 means the hit-test did \
                 not receive the scroll offset (the caret would land on the wrong \
                 glyph)."
            );
            assert!(
                byte < LONG.len(),
                "sanity: the left-edge click lands before the end ({}); got {byte}",
                LONG.len()
            );
        });
    });
}

/// **Arm 5 (empty-state placeholder) — clearing an overflowing field resets the
/// scroll.**
///
/// A search box shows a long (overflowing) placeholder. The user types an
/// overflowing value — which scrolls the field right, building up the internal
/// `scroll_offset` — then CLEARS the field. The gray placeholder must reappear
/// from its HEAD at `PADDING.left`, NOT painted from a large negative origin
/// (its head scrolled off the left edge, showing only its tail).
///
/// **RED before the fix:** the empty/placeholder paint path never resets
/// `scroll_offset`. `caret_scroll_offset(None, ..)` (the empty state passes
/// `caret_glyph_x == None`) RETAINS the just-cleared content's scroll — clamped
/// only to the OVERFLOWING placeholder's own (large) `max_scroll` — so the
/// caller stamps `align_off - stale_scroll` into `align_offset` and the
/// placeholder head paints far LEFT of `PADDING.left`.
#[test]
fn clearing_an_overflowing_field_resets_the_placeholder_scroll() {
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
            let (mut field, handle, arena, id, bounds) =
                focused_field_with_placeholder(LONG, LONG_PLACEHOLDER);
            let mut field_geo = openapp_widgets_testkit::FixtureGeometry::default();

            // Frame 1: caret at end of the overflowing value → scrolls right,
            // building up the field's internal `scroll_offset`.
            let caret = field.probe().caret().expect("caret installed");
            caret.set_position(CaretPos(LONG.chars().count()));
            let f1 = paint_frame(&mut field, &mut field_geo, &arena, id, bounds);
            let origin1 = paragraph_origin_x(&f1);
            assert!(
                origin1 < PAD_L - 1.0,
                "fixture sanity: frame 1 must scroll the overflowing content left of \
                 PADDING.left (origin {origin1} < {PAD_L}) so a stale scroll exists to \
                 leak into the placeholder frame"
            );

            // Clear the field — the gray placeholder now renders.
            handle.clear();
            assert!(
                field.display_string_for_test().is_empty(),
                "fixture sanity: the model must be empty after clear() so the empty-state \
                 placeholder path renders"
            );

            // Frame 2: the placeholder must paint from its HEAD at PADDING.left.
            let f2 = paint_frame(&mut field, &mut field_geo, &arena, id, bounds);
            let origin2 = paragraph_origin_x(&f2);
            let ink2 = ink_width(&f2);

            eprintln!("[TF-hscroll] arm5: origin1 {origin1} origin2 {origin2} ink2 {ink2}");

            assert!(
                ink2 > WIDTH,
                "fixture sanity: the placeholder must OVERFLOW the box so its own \
                 max_scroll is large (ink {ink2} > {WIDTH}); otherwise the empty-branch \
                 clamp would zero the stale scroll and hide the defect"
            );
            assert!(
                (origin2 - PAD_L).abs() < 1.0,
                "after clearing an overflowing field the placeholder must paint from its \
                 HEAD at PADDING.left ({PAD_L}); got origin {origin2}. A large negative \
                 origin means the empty-state paint RETAINED the just-cleared content's \
                 scroll (the placeholder head scrolled off the left edge, showing only \
                 its tail)."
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
