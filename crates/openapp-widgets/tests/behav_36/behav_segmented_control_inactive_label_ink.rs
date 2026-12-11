//! **SegmentedControl — per-selection label ink.**
//!
//! The word-processor-parity requirement: a white active pill wants a DARK
//! active label and MUTED inactive labels, which a single resolved
//! `computed.color` cannot express (every segment paints one uniform ink).
//!
//! styleable-adoption family 1 re-spelled this. It used to need a kind-typed
//! PART, `.inactive_label_style(..)`, whose own rustdoc had to warn that it is
//! NOT the negation of `.active_style(..)`. It is now the ordinary ladder: the
//! BASE slot's `color` is the resting (non-selected) ink and the `selected`
//! slot's `color` is the ink of the segment wearing the pill — so the two inks
//! are two rungs of the one ladder, not a widget-private sibling pair. What
//! this file pins is unchanged: two inks, picked per segment, following the
//! live selection.
//!
//! ## Oracle
//!
//! [`MockPainter::paragraph_records`] — the phase7.7 FT-10 text-identity
//! side-channel. `Paragraph::cache_key` fingerprints the exact
//! `(text, family, size, color, …)` shaping inputs, so a reference
//! [`LaidOutParagraph`] built from a known `(label, size, color)` triple
//! matches a recorded segment label if and ONLY if the widget painted that
//! label in that color. No pixel classification, no AA tolerance.
//!
//! The icon leg (`the_base_ink_tints_the_untinted_leading_glyph`) pixel-probes
//! through the real Skia painter instead, because glyph tinting has no
//! cache-key channel — mirroring `behav_p62_segmented_control_icon_leading`.
//!
//! ## AP#18
//!
//! Reverting the per-segment ink pick in `paint()` step 5 (paint every label
//! with the SELECTED ink again) drives `the_base_slot_inks_only_non_selected_labels`,
//! `the_selected_slot_ink_composes_with_the_base_ink` AND
//! `selection_change_moves_the_active_ink` RED. Collapsing the two resolves
//! back into one drives `default_paint_keeps_one_uniform_ink` RED.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, PaintCacheKey, Painter, Paragraph as _};
use openapp_signals::Signal;
use openapp_style::{ComputedStyle, Style, Styleable};
use openapp_text::LaidOutParagraph;
use openapp_widget::WidgetArena;
use openapp_widgets::{segmented_control, SegmentedControl};

use common::on_main;

const RED: Color = Color::rgb(0xFF, 0x00, 0x00);
const BLUE: Color = Color::rgb(0x00, 0x00, 0xFF);

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 320.0,
        height: 28.0,
    },
};

/// Paint `ctrl` through its production `paint()` into a fresh [`MockPainter`]
/// and return the recorded paragraph cache keys.
fn painted_label_keys(ctrl: SegmentedControl<u8>) -> Vec<Option<PaintCacheKey>> {
    let mut arena = WidgetArena::new();
    let (widget_id, _h) = arena.insert(Box::new(ctrl));
    // D6 — the mounted runtime prepares interaction geometry before it paints;
    // mirror that so `paint` reads a populated band cache instead of tripping
    // the loud unprepared-geometry guard (the R2 paint-time recompute fallback
    // was removed). See docs/geometry-implementation-report.md:66-68.
    let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
    let mut painter = MockPainter::new();
    {
        let theme = openapp_style::Theme::light();
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &theme,
            1.0,
            widget_id,
            &arena,
        );
        let widget = arena.get(widget_id).expect("widget present");
        paint_prepared_control(&mut geometry_owner, &mut ctx, widget, BOUNDS);
    }
    painter
        .paragraph_records()
        .iter()
        .map(|r| r.cache_key.clone())
        .collect()
}

/// Reference fingerprint: the cache key a segment label painted as
/// `(text, default-theme size, color)` must carry.
fn key_of(text: &str, color: Color) -> Option<PaintCacheKey> {
    let size = ComputedStyle::root_default().font_size;
    LaidOutParagraph::from_simple_string(text, size, color, openapp_geo::LayoutDirection::Ltr)
        .cache_key()
}

#[test]
fn the_base_slot_inks_only_non_selected_labels() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let theme_ink = ComputedStyle::root_default().ink(&openapp_style::Theme::light());
        let selected: Signal<u8> = Signal::new(0);
        let ctrl = segmented_control(selected)
            .segment(0u8, "Alpha")
            .segment(1u8, "Beta")
            .style(Style::default().with_color(BLUE));

        let keys = painted_label_keys(ctrl);
        assert!(
            keys.contains(&key_of("Alpha", theme_ink)),
            "the SELECTED segment keeps the PILL's own ink — the stock \
             `selected` slot's colour, which the base declaration does not reach"
        );
        assert!(
            keys.contains(&key_of("Beta", BLUE)),
            "the non-selected segment takes the BASE slot's colour"
        );
        assert!(
            !keys.contains(&key_of("Beta", theme_ink)),
            "the non-selected segment must NOT also paint in the active ink"
        );
    });
}

#[test]
fn the_selected_slot_ink_composes_with_the_base_ink() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let selected: Signal<u8> = Signal::new(0);
        let ctrl = segmented_control(selected)
            .segment(0u8, "Alpha")
            .segment(1u8, "Beta")
            .selected_style(Style::default().with_color(RED))
            .style(Style::default().with_color(BLUE));

        let keys = painted_label_keys(ctrl);
        assert!(
            keys.contains(&key_of("Alpha", RED)),
            "the SELECTED segment takes the `selected` slot's ink"
        );
        assert!(
            keys.contains(&key_of("Beta", BLUE)),
            "the non-selected segment takes the BASE ink, which the `selected` \
             rung overlays only on the selected one"
        );
        assert!(
            !keys.contains(&key_of("Beta", RED)),
            "the non-selected segment must not paint in the selected ink"
        );
    });
}

/// Default-path byte-identity pin: with NO declaration, the stock pack's base
/// ink and its `selected` ink coincide in the stock themes, so every segment
/// paints the ONE resolved ink exactly as it always did.
#[test]
fn default_paint_keeps_one_uniform_ink() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let theme_ink = ComputedStyle::root_default().ink(&openapp_style::Theme::light());
        let selected: Signal<u8> = Signal::new(0);
        let ctrl = segmented_control(selected)
            .segment(0u8, "Alpha")
            .segment(1u8, "Beta");

        let keys = painted_label_keys(ctrl);
        assert!(
            keys.contains(&key_of("Alpha", theme_ink)) && keys.contains(&key_of("Beta", theme_ink)),
            "without the slot BOTH segments paint the single theme ink \
             (byte-identical default path)"
        );
    });
}

/// The ink FOLLOWS the selection: after writing `selected`, the previously
/// active segment drops to the inactive ink and the newly selected one takes
/// the active ink. This is the AP#18 anchor for the per-segment pick — a
/// hardcoded "segment 0 is active" band-aid keeps the first arm green but
/// goes RED here.
#[test]
fn selection_change_moves_the_active_ink() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let theme_ink = ComputedStyle::root_default().ink(&openapp_style::Theme::light());
        let selected: Signal<u8> = Signal::new(0);
        let ctrl = segmented_control(selected.clone())
            .segment(0u8, "Alpha")
            .segment(1u8, "Beta")
            .style(Style::default().with_color(BLUE));

        let mut arena = WidgetArena::new();
        let (widget_id, _h) = arena.insert(Box::new(ctrl));
        // D6 — prepare the band cache before painting (mounted-runtime ordering;
        // the R2 paint-time recompute fallback was removed).
        let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
        let theme = openapp_style::Theme::light();

        // First paint: segment 0 active.
        let mut painter = MockPainter::new();
        {
            let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut painter as &mut dyn Painter,
                &theme,
                1.0,
                widget_id,
                &arena,
            );
            paint_prepared_control(
                &mut geometry_owner,
                &mut ctx,
                arena.get(widget_id).expect("widget present"),
                BOUNDS,
            );
        }

        // Select segment 1 through the bound signal (the production write
        // path the pointer/keyboard arms funnel into), then repaint.
        selected.set(1u8);
        let mut painter2 = MockPainter::new();
        {
            let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut painter2 as &mut dyn Painter,
                &theme,
                1.0,
                widget_id,
                &arena,
            );
            paint_prepared_control(
                &mut geometry_owner,
                &mut ctx,
                arena.get(widget_id).expect("widget present"),
                BOUNDS,
            );
        }

        let keys: Vec<_> = painter2
            .paragraph_records()
            .iter()
            .map(|r| r.cache_key.clone())
            .collect();
        assert!(
            keys.contains(&key_of("Beta", theme_ink)),
            "after selecting segment 1, ITS label takes the active ink"
        );
        assert!(
            keys.contains(&key_of("Alpha", BLUE)),
            "after selecting segment 1, segment 0 drops to the inactive ink"
        );
    });
}

// ─── Icon leg — the inactive ink reaches the UNTINTED leading glyph ─────
//
// The consumer case is icon-only segments: the glyph follows the label ink
// through `Icon::rasterized_image_or_tinted(.., IconInk::inherited(ink))` (an untinted
// icon renders in the fallback; an explicit `.tint(..)` always wins). Pixel
// probe through the real Skia painter, mirroring
// `behav_p62_segmented_control_icon_leading`.

/// A solid near-full-bleed white rect; UNTINTED, so the widget's per-segment
/// ink drives its rendered color.
const SOLID_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#FFFFFF"/>
</svg>"##;

const SURFACE_W: i32 = 320;
const SURFACE_H: i32 = 28;

/// BLUE-dominant opaque pixel = the inactive-ink glyph.
fn is_blue(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && b > 150 && r < 90 && g < 90
}

/// RED-dominant opaque pixel = the active-ink glyph.
fn is_red(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r > 150 && g < 90 && b < 90
}

/// Any `pred` pixel inside `x0..x1`?
fn any_pixel_in(buf: &[u8], x0: i32, x1: i32, pred: impl Fn(u8, u8, u8, u8) -> bool) -> bool {
    let row_bytes = (SURFACE_W as usize) * 4;
    for y in 0..SURFACE_H {
        for x in x0..x1 {
            let i = (y as usize) * row_bytes + (x as usize) * 4;
            if pred(buf[i], buf[i + 1], buf[i + 2], buf[i + 3]) {
                return true;
            }
        }
    }
    false
}

#[test]
fn the_base_ink_tints_the_untinted_leading_glyph() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let untinted_icon =
            || openapp_paint::Icon::template(SOLID_RECT_SVG).expect("parse solid-rect SVG");
        let selected: Signal<u8> = Signal::new(0);
        let ctrl = segmented_control(selected)
            .segment_icon_only(0u8, untinted_icon(), "First")
            .segment_icon_only(1u8, untinted_icon(), "Second")
            .selected_style(Style::default().with_color(RED))
            .style(Style::default().with_color(BLUE));

        // Paint through the real Skia painter (glyph tinting has no
        // cache-key channel).
        let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        let mut arena = WidgetArena::new();
        let (widget_id, _h) = arena.insert(Box::new(ctrl));
        // D6 — prepare the band cache before painting (mounted-runtime ordering;
        // the R2 paint-time recompute fallback was removed).
        let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
        {
            let theme = openapp_style::Theme::light();
            let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut painter as &mut dyn Painter,
                &theme,
                1.0,
                widget_id,
                &arena,
            );
            paint_prepared_control(
                &mut geometry_owner,
                &mut ctx,
                arena.get(widget_id).expect("widget present"),
                BOUNDS,
            );
        }
        let mut surf =
            openapp_paint::test_support::drain_test_painter(painter).expect("yield surface");
        let row_bytes = (SURFACE_W as usize) * 4;
        let rgba_info = skia_safe::ImageInfo::new(
            (SURFACE_W, SURFACE_H),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Unpremul,
            None,
        );
        let mut buf = vec![0u8; (SURFACE_H as usize) * row_bytes];
        assert!(
            surf.read_pixels(&rgba_info, &mut buf, row_bytes, (0, 0)),
            "whole-surface read_pixels failed"
        );

        let mid = SURFACE_W / 2;
        assert!(
            any_pixel_in(&buf, 0, mid, is_red),
            "segment 0 (selected): its untinted glyph renders in the ACTIVE ink (red)"
        );
        assert!(
            any_pixel_in(&buf, mid, SURFACE_W, is_blue),
            "segment 1 (inactive): its untinted glyph renders in the INACTIVE ink (blue)"
        );
        assert!(
            !any_pixel_in(&buf, mid, SURFACE_W, is_red),
            "segment 1 must carry NO active-ink pixels"
        );
    });
}

fn paint_prepared_control(
    owner: &mut openapp_widgets_testkit::FixtureGeometry,
    ctx: &mut openapp_widget::PaintCtx<'_>,
    widget: &dyn openapp_widget::Widget,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    owner.publish_with_theme(
        widget,
        bounds,
        ctx.theme.clone(),
        ctx.app_theme_handle(),
        ctx.direction,
        ctx.arena.pseudo_state_bits(ctx.widget_id()),
    );
    openapp_signals::SignalRuntime::settle_derived();
    let geometry = openapp_widget::GeometryCtx::new_detached(
        &ctx.theme,
        ctx.app_theme(),
        ctx.arena,
        ctx.widget_id(),
        openapp_geo::Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height),
        ctx.scale_factor,
        ctx.direction,
    );
    geometry.prepare_detached(widget, bounds);
    openapp_signals::SignalRuntime::settle_derived();
    owner.paint_body(ctx, widget);
}
