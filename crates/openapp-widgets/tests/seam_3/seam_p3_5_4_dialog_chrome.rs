//! **P3.5.4 follow-on tests — Dialog/ModalDialog/FormDialog chrome.**
//!
//! Maps 1-to-1 to
//! `docs/build/phase3.5/p3-5-4-formdialog-modaldialog-scrim-card-chrome.md`
//! Sub-deliverable E. Four `mechanism-witness` + `ship-gate` tests
//! that pin the 3-layer chrome paint stack:
//!
//! 1. `p3_5_4_scrim_pixel_pin` (mechanism-witness) — the scrim layer
//!    paints; pixel outside content rect is alpha-darkened.
//! 2. `p3_5_4_card_corner_radius_pin` (mechanism-witness) — pixels at
//!    the exact corners of the content rect are OUTSIDE the card
//!    (rounded); pixels well inside are ON the card.
//! 3. `p3_5_4_shadow_pixel_pin` (mechanism-witness) — pixels in the
//!    shadow band below the card have non-zero alpha contribution
//!    that differs from raw scrim + sentinel composite.
//! 4. `p3_5_4_cross_theme_cascade_pin` (ship-gate) — the 3-layer
//!    chrome stack paints correctly under both Light + Dark themes;
//!    card surface reads `theme.surface` (NOT `theme.background`).
//!
//! Per AP#17 BINDING every test is annotated with the canonical
//! 4-kind SEAM-TEST-TAXONOMY comment.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};
use openapp_widgets::{modal_dialog, ModalDialog};
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Empty leaf for content + action slots ──────────────────────────────

struct EmptyLeaf;

impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

// ─── Main-thread worker (P1.1 thread-affinity pattern) ──────────────────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(f))
}

// ─── Surface + render harness ─────────────────────────────────────────────

const SURFACE_W: i32 = 800;
const SURFACE_H: i32 = 600;
const FULL_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// Distinct sentinel — NOT equal to any palette color (light surface,
/// dark surface, scrim, etc.).
const SENTINEL_CLEAR: Color = Color::rgba(0x10, 0xFE, 0xDC, 0xFF);

fn render_into_buffer<W: Renderable + ?Sized>(widget: &W, bounds: Rect, theme: &Theme) -> Vec<u8> {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);
    painter.fill_rect(FULL_BOUNDS, &Paint::Solid(SENTINEL_CLEAR));

    let computed = ComputedStyle::from_theme(theme);
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            computed.clone(),
            1.0,
            widget_id,
            &arena,
        );
        // Phase 5.7 (Color Wiring, p57-07) — attach the resolved `Theme`
        // to the `PaintCtx`, mirroring how `Runtime::paint` sets
        // `ctx.app_theme = Some(&resolved)` in production. After p57-07,
        // the dialog card chrome (`paint_card_chrome_around`) sources the
        // card surface from the resolved `dialog` sub-theme via
        // `ctx.app_theme().dialog.base.background` (NO `ctx.app_theme().surface`
        // read), so the DARK card cell needs the dark `Theme` on
        // `app_theme` to paint `NEUTRAL_SURFACE_DARK`. This is a HARNESS
        // attach, NOT a golden/pixel re-bless — the asserted values
        // (`Theme::light()/dark().surface`) are byte-identical; only the
        // mechanism feeding the right palette to paint moved from the
        // cascade-root `ComputedStyle::surface` to the resolved-theme
        // read. `DialogTheme::light()/dark().base.background` equals
        // `Theme::light()/dark().surface` (both `NEUTRAL_SURFACE_*`), so
        // the card-center pixel is unchanged.
        ctx = ctx.with_app_theme(std::rc::Rc::new(theme.clone()));
        widget.paint(&mut ctx, bounds);
    }

    let mut painted_surface =
        drain_test_painter(painter).expect("test-mode painter must yield surface");
    let canonical = ImageInfo::new(
        (SURFACE_W, SURFACE_H),
        ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut bytes = vec![0u8; (SURFACE_W as usize) * (SURFACE_H as usize) * 4];
    let ok = painted_surface.read_pixels(&canonical, &mut bytes, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");
    bytes
}

fn sample(bytes: &[u8], x: i32, y: i32) -> (u8, u8, u8, u8) {
    let idx = ((y as usize) * (SURFACE_W as usize) + (x as usize)) * 4;
    (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
}

fn build_visible_modal() -> ModalDialog {
    openapp_widget::build_arena::paint_build(|| {
        let visible = Signal::new(true);
        modal_dialog(visible, EmptyLeaf)
    })
}

fn content_rect(bounds: Rect) -> Rect {
    // Mirrors `openapp_widgets::dialog::dialog_content_rect` (v0.1
    // fixed-shape positioning: 60% bounds centered).
    let w = bounds.size.width * 0.6;
    let h = bounds.size.height * 0.6;
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            bounds.origin.x + (bounds.size.width - w) * 0.5,
            bounds.origin.y + (bounds.size.height - h) * 0.5,
        ),
        size: Size {
            width: w,
            height: h,
        },
    }
}

fn luminance(px: (u8, u8, u8, u8)) -> f32 {
    (px.0 as f32 + px.1 as f32 + px.2 as f32) / 3.0
}

// ═══════════════════════════════════════════════════════════════════════
// Follow-on #1 — scrim pixel pin (Layer 1 mechanism witness)
// ═══════════════════════════════════════════════════════════════════════

/// **P3.5.4 follow-on #1 — scrim pixel pin.**
///
/// Mechanism witness for Layer 1 (scrim). Sample pixels (a) in the
/// dead corner of the surface (50, 50) and (b) in the diagonally
/// opposite dead corner (750, 550) — both well outside the content
/// rect (which lives at 60% centered = (160,120,640,480)). The
/// expected composite is the source-over blend of
/// `DEFAULT_SCRIM_COLOR = 0x00000080` (50% black) over
/// `SENTINEL_CLEAR = #10FEDC`.
///
/// Witnesses:
///
/// - The sampled pixel is NOT the raw sentinel (the scrim painted).
/// - Both sampled corners are byte-identical (modulo ±2 tolerance) —
///   the scrim is uniform.
/// - The composite luminance is approximately half the sentinel
///   luminance (50% alpha black darkening).
// SEAM-TEST-TAXONOMY: cell=D5×L5+D7×L5; kind=mechanism-witness; mechanism=modaldialog-paints-scrim-layer-1-alpha-darkens-backdrop-uniform-across-full-bounds
#[test]
fn p3_5_4_scrim_pixel_pin() {
    let (corner_a, corner_b) = on_main(|| {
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
            let dialog = build_visible_modal();
            let theme = Theme::light();
            let bytes = render_into_buffer(&dialog, FULL_BOUNDS, &theme);
            (sample(&bytes, 50, 50), sample(&bytes, 750, 550))
        })
    });

    // Witness (a): NOT raw sentinel.
    let is_raw_sentinel = |px: (u8, u8, u8, u8)| -> bool {
        (px.0 as i32 - SENTINEL_CLEAR.r() as i32).abs() <= 2
            && (px.1 as i32 - SENTINEL_CLEAR.g() as i32).abs() <= 2
            && (px.2 as i32 - SENTINEL_CLEAR.b() as i32).abs() <= 2
    };
    assert!(
        !is_raw_sentinel(corner_a),
        "P3.5.4 scrim pin — pixel at dead-corner (50,50) {corner_a:?} reads raw \
         sentinel; the scrim is NOT painted across the full bounds. Check \
         `ModalDialog::paint` calls `paint_modal_chrome` (or equivalently \
         paints `DEFAULT_SCRIM_COLOR` over `bounds`) BEFORE the content rect.",
    );
    assert!(
        !is_raw_sentinel(corner_b),
        "P3.5.4 scrim pin — pixel at dead-corner (750,550) {corner_b:?} reads raw \
         sentinel; the scrim coverage is not uniform across the full bounds.",
    );

    // Witness (b): both corners are byte-identical (within tolerance).
    let dr = (corner_a.0 as i32 - corner_b.0 as i32).abs();
    let dg = (corner_a.1 as i32 - corner_b.1 as i32).abs();
    let db = (corner_a.2 as i32 - corner_b.2 as i32).abs();
    assert!(
        dr <= 2 && dg <= 2 && db <= 2,
        "P3.5.4 scrim pin — scrim is not uniform: corner (50,50) {corner_a:?} \
         differs from corner (750,550) {corner_b:?} beyond ±2 tolerance",
    );

    // Witness (c): luminance is roughly half the sentinel luminance
    // (50% alpha black scrim). Tolerance is generous because Skia's
    // premul roundtrip can shift channels by a few LSB.
    let sentinel_lum = luminance((
        SENTINEL_CLEAR.r(),
        SENTINEL_CLEAR.g(),
        SENTINEL_CLEAR.b(),
        SENTINEL_CLEAR.a(),
    ));
    let scrim_lum = luminance(corner_a);
    let ratio = scrim_lum / sentinel_lum;
    assert!(
        (0.35..=0.65).contains(&ratio),
        "P3.5.4 scrim pin — scrim luminance ratio {ratio} is OUTSIDE the \
         50% ± 15% band expected for a 50%-alpha black scrim over the \
         sentinel backdrop. Sampled scrim: {corner_a:?}; sentinel \
         luminance: {sentinel_lum}",
    );
}

// ═══════════════════════════════════════════════════════════════════════
// Follow-on #2 — card corner radius pin (Layer 3 mechanism witness)
// ═══════════════════════════════════════════════════════════════════════

/// **P3.5.4 follow-on #2 — card corner radius pin.**
///
/// Mechanism witness for Layer 3 (rounded card surface). The card
/// is painted via `fill_rrect(content_rect, CARD_CORNER_RADIUS=12, ...)`
/// — pixels at the EXACT corners of `content_rect` are EXCLUDED by
/// the corner cut and read through to the layer beneath (the
/// scrim+sentinel composite). Pixels WELL INSIDE the corner-cut
/// region (offset by `> CARD_CORNER_RADIUS` from each corner) ARE
/// on the card surface and read `theme.surface`.
///
/// If a future maker reverts `paint_card_chrome_around` to use
/// `fill_rect` (square corners) instead of `fill_rrect`, the corner
/// pixel reads the raw `theme.surface` and this test flips RED.
// SEAM-TEST-TAXONOMY: cell=D5×L5+D7×L5; kind=mechanism-witness; mechanism=modaldialog-card-paints-with-fill_rrect-CARD_CORNER_RADIUS-12-rounded-corners-not-fill_rect
#[test]
fn p3_5_4_card_corner_radius_pin() {
    let (corner_px, inset_px) = on_main(|| {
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
            let dialog = openapp_widget::build_arena::paint_build(build_visible_modal);
            let theme = Theme::light();
            let bytes = render_into_buffer(&dialog, FULL_BOUNDS, &theme);
            let cr = content_rect(FULL_BOUNDS);
            // Exact top-left corner.
            let corner = sample(&bytes, cr.origin.x as i32, cr.origin.y as i32);
            // Well inside the card — offset by 20px (> CARD_CORNER_RADIUS=12)
            // from the top-left corner, so we are inside the rounded-
            // corner cut region.
            let inset = sample(
                &bytes,
                (cr.origin.x + 20.0) as i32,
                (cr.origin.y + 20.0) as i32,
            );
            (corner, inset)
        })
    });

    let theme_surface = Theme::light().surface;
    let is_raw_card_surface = |px: (u8, u8, u8, u8)| -> bool {
        (px.0 as i32 - theme_surface.r() as i32).abs() <= 2
            && (px.1 as i32 - theme_surface.g() as i32).abs() <= 2
            && (px.2 as i32 - theme_surface.b() as i32).abs() <= 2
    };

    // Witness (a): EXACT corner pixel is NOT the raw card surface
    // — the rounded-corner cut excludes it.
    assert!(
        !is_raw_card_surface(corner_px),
        "P3.5.4 corner radius pin — pixel at content-rect corner {corner_px:?} \
         matches raw theme.surface ({}, {}, {}); the card paints with \
         SQUARE corners. Check that `paint_card_chrome_around` calls \
         `fill_rrect(rect, CARD_CORNER_RADIUS=12.0, paint)`.",
        theme_surface.r(),
        theme_surface.g(),
        theme_surface.b(),
    );

    // Witness (b): Pixel 20px inside the corner IS the raw card
    // surface — well past the 12px corner-cut region.
    assert!(
        is_raw_card_surface(inset_px),
        "P3.5.4 corner radius pin — pixel 20px inside content-rect \
         corner {inset_px:?} does NOT match raw theme.surface ({}, {}, {}). \
         The card surface either does not paint OR has alpha < 1.0.",
        theme_surface.r(),
        theme_surface.g(),
        theme_surface.b(),
    );

    // Witness (c): the corner and inset pixels DIFFER — distinguishes
    // a square-fill from a round-fill.
    let dr = (corner_px.0 as i32 - inset_px.0 as i32).abs();
    let dg = (corner_px.1 as i32 - inset_px.1 as i32).abs();
    let db = (corner_px.2 as i32 - inset_px.2 as i32).abs();
    assert!(
        dr > 2 || dg > 2 || db > 2,
        "P3.5.4 corner radius pin — corner pixel {corner_px:?} is \
         IDENTICAL to inset pixel {inset_px:?}; the rounded-corner cut \
         is not observable in the output. fill_rrect is degenerating to \
         fill_rect (radius=0?) or the surface is too small for the \
         CARD_CORNER_RADIUS=12 cut to surface a per-pixel difference.",
    );
}

// ═══════════════════════════════════════════════════════════════════════
// Follow-on #3 — shadow pixel pin (Layer 2 mechanism witness)
// ═══════════════════════════════════════════════════════════════════════

/// **P3.5.4 follow-on #3 — shadow pixel pin.**
///
/// Mechanism witness for Layer 2 (drop shadow). The shadow paints as
/// a 25% alpha black `fill_rrect` at `+SHADOW_OFFSET_Y=4` below the
/// card's top edge and outset by `SHADOW_INSET=8` on each side and
/// the bottom. Pixels in the shadow BAND (a strip just below the
/// card's bottom edge but inside the shadow rect's x-range) MUST be:
///
/// 1. Non-zero alpha (the shadow paints — pixel != raw scrim).
/// 2. Darker than the scrim-only region (shadow ADDS to the scrim).
/// 3. Different from the card surface (the shadow is not the card).
///
/// If a future maker reverts the Layer 2 paint, all three witnesses
/// flip RED — the shadow band reverts to the scrim-only blend.
// SEAM-TEST-TAXONOMY: cell=D5×L5+D7×L5; kind=mechanism-witness; mechanism=modaldialog-paints-drop-shadow-layer-2-rounded-fill_rrect-25-alpha-below-card
#[test]
fn p3_5_4_shadow_pixel_pin() {
    let (scrim_only, shadow_band, card_center) = on_main(|| {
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
            let dialog = openapp_widget::build_arena::paint_build(build_visible_modal);
            let theme = Theme::light();
            let bytes = render_into_buffer(&dialog, FULL_BOUNDS, &theme);
            let cr = content_rect(FULL_BOUNDS);
            // Scrim-only region — well outside the shadow rect.
            // Shadow rect bottom = cr.origin.y + cr.size.height +
            // SHADOW_INSET=8 + SHADOW_OFFSET_Y=4. For 800×600 surface:
            // cr = (160,120,640,480); bottom = 120+480+12 = 612 (clipped to
            // 600 — the bottom edge of surface). Pick a sample point
            // FAR ABOVE the card AND outside the shadow rect's
            // x-bounds: (10, 60) — left of cr.origin.x - SHADOW_INSET=152.
            let scrim_only = sample(&bytes, 10, 60);
            // Shadow band — directly below the card's bottom edge,
            // inside the shadow x-range. The card bottom is at
            // cr.origin.y + cr.size.height = 600 (for the 600px
            // surface, this is the BOTTOM edge of the surface).
            // Wait — cr = (160,120,480x360); bottom = 480. Shadow
            // rect bottom = 480 + 4 + 8 = 492. Sample at y=484 — 4px
            // below card bottom, inside shadow rect.
            //
            // Recompute: for 800×600 surface, 60% centered is:
            //   w = 800 * 0.6 = 480; h = 600 * 0.6 = 360
            //   x = (800-480)/2 = 160; y = (600-360)/2 = 120
            //   cr bottom = 120 + 360 = 480
            //   shadow rect bottom = 480 + 4 (offset) + 8 (inset) = 492
            // Sample (400, 484) — inside shadow band.
            let shadow_band = sample(
                &bytes,
                (cr.origin.x + cr.size.width * 0.5) as i32,
                (cr.origin.y + cr.size.height + 4.0) as i32,
            );
            let card_center = sample(
                &bytes,
                (cr.origin.x + cr.size.width * 0.5) as i32,
                (cr.origin.y + cr.size.height * 0.5) as i32,
            );
            (scrim_only, shadow_band, card_center)
        })
    });

    // Witness (a): Shadow band is NOT byte-identical to scrim-only.
    let dr_sb_so = (shadow_band.0 as i32 - scrim_only.0 as i32).abs();
    let dg_sb_so = (shadow_band.1 as i32 - scrim_only.1 as i32).abs();
    let db_sb_so = (shadow_band.2 as i32 - scrim_only.2 as i32).abs();
    assert!(
        dr_sb_so > 2 || dg_sb_so > 2 || db_sb_so > 2,
        "P3.5.4 shadow pin — shadow band {shadow_band:?} is IDENTICAL \
         to scrim-only region {scrim_only:?}; Layer 2 (drop shadow) \
         is not painting. Check `paint_card_chrome_around` calls \
         `fill_rrect(shadow_rect, CARD_CORNER_RADIUS, &Paint::Solid(DEFAULT_SHADOW_COLOR))`.",
    );

    // Witness (b): Shadow band is DARKER than scrim-only (the shadow
    // ADDS to the scrim, multiplicatively darkening the result).
    let scrim_lum = luminance(scrim_only);
    let shadow_lum = luminance(shadow_band);
    assert!(
        shadow_lum < scrim_lum,
        "P3.5.4 shadow pin — shadow band luminance ({shadow_lum}) is \
         NOT darker than scrim-only luminance ({scrim_lum}). Either the \
         shadow paints AFTER the card surface (covering it) OR the \
         shadow color is lighter than expected (DEFAULT_SHADOW_COLOR \
         should be 25% alpha BLACK).",
    );

    // Witness (c): Shadow band is NOT the card surface — the shadow
    // is its own visual layer, distinct from the card.
    let theme_surface = Theme::light().surface;
    let is_card_surface = (shadow_band.0 as i32 - theme_surface.r() as i32).abs() <= 2
        && (shadow_band.1 as i32 - theme_surface.g() as i32).abs() <= 2
        && (shadow_band.2 as i32 - theme_surface.b() as i32).abs() <= 2;
    let _ = card_center; // sampled as a debugging anchor; not asserted directly here
    assert!(
        !is_card_surface,
        "P3.5.4 shadow pin — shadow band {shadow_band:?} matches raw \
         card surface ({}, {}, {}). The shadow paint is INSIDE the card, \
         not below it.",
        theme_surface.r(),
        theme_surface.g(),
        theme_surface.b(),
    );
}

// ═══════════════════════════════════════════════════════════════════════
// Follow-on #4 — cross-theme cascade pin (ship-gate)
// ═══════════════════════════════════════════════════════════════════════

/// **P3.5.4 follow-on #4 — cross-theme cascade pin.**
///
/// Ship-gate: the 3-layer chrome stack paints correctly under BOTH
/// `Theme::light()` and `Theme::dark()`. The card surface color
/// CHANGES across themes (the cascade root flips); the scrim color
/// stays IDENTICAL (theme-blind per `DEFAULT_SCRIM_COLOR` retention).
///
/// Witnesses:
///
/// 1. **Card surface differs across themes.** Sample card center
///    under light + dark; assert the two pixels are DISTINCT (and
///    each matches its theme's surface palette: `#FFFFFF` light /
///    `#2C2C2E` dark).
/// 2. **Scrim is theme-blind.** Sample the scrim-only region under
///    light + dark; assert the two pixels are byte-identical
///    (modulo ±2 tolerance) — the scrim color is hardcoded
///    `DEFAULT_SCRIM_COLOR = 0x00000080`, NOT theme-derived.
// SEAM-TEST-TAXONOMY: cell=D5×L5+D7×L5; kind=ship-gate; mechanism=modaldialog-chrome-card-surface-flips-by-theme-cascade-while-scrim-stays-theme-blind
#[test]
fn p3_5_4_cross_theme_cascade_pin() {
    let (light_center, dark_center, light_scrim, dark_scrim) = on_main(|| {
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
            let cr = content_rect(FULL_BOUNDS);
            let center_x = (cr.origin.x + cr.size.width * 0.5) as i32;
            let center_y = (cr.origin.y + cr.size.height * 0.5) as i32;

            // Sample card center under light theme.
            let dialog_l = openapp_widget::build_arena::paint_build(build_visible_modal);
            let bytes_l = render_into_buffer(&dialog_l, FULL_BOUNDS, &Theme::light());
            let lc = sample(&bytes_l, center_x, center_y);
            let ls = sample(&bytes_l, 10, 10);

            // Re-mint the dialog under the dark theme (the dialog
            // holds no theme-dependent caches, but signal state may
            // leak across rebuilds without a scope reset).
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
            let dialog_d = build_visible_modal();
            let bytes_d = render_into_buffer(&dialog_d, FULL_BOUNDS, &Theme::dark());
            let dc = sample(&bytes_d, center_x, center_y);
            let ds = sample(&bytes_d, 10, 10);

            (lc, dc, ls, ds)
        })
    });

    // Witness (a): card center differs across themes.
    let theme_light_surface = Theme::light().surface;
    let theme_dark_surface = Theme::dark().surface;
    let l_matches = (light_center.0 as i32 - theme_light_surface.r() as i32).abs() <= 2
        && (light_center.1 as i32 - theme_light_surface.g() as i32).abs() <= 2
        && (light_center.2 as i32 - theme_light_surface.b() as i32).abs() <= 2;
    let d_matches = (dark_center.0 as i32 - theme_dark_surface.r() as i32).abs() <= 2
        && (dark_center.1 as i32 - theme_dark_surface.g() as i32).abs() <= 2
        && (dark_center.2 as i32 - theme_dark_surface.b() as i32).abs() <= 2;
    assert!(
        l_matches,
        "P3.5.4 cross-theme pin — light-theme card center {light_center:?} \
         does NOT match Theme::light().surface ({}, {}, {})",
        theme_light_surface.r(),
        theme_light_surface.g(),
        theme_light_surface.b(),
    );
    assert!(
        d_matches,
        "P3.5.4 cross-theme pin — dark-theme card center {dark_center:?} \
         does NOT match Theme::dark().surface ({}, {}, {})",
        theme_dark_surface.r(),
        theme_dark_surface.g(),
        theme_dark_surface.b(),
    );
    // The two card centers MUST differ (the cascade is reactive to
    // the theme flip).
    let dr_c = (light_center.0 as i32 - dark_center.0 as i32).abs();
    let dg_c = (light_center.1 as i32 - dark_center.1 as i32).abs();
    let db_c = (light_center.2 as i32 - dark_center.2 as i32).abs();
    assert!(
        dr_c > 2 || dg_c > 2 || db_c > 2,
        "P3.5.4 cross-theme pin — card center is IDENTICAL across light \
         {light_center:?} and dark {dark_center:?} themes; the cascade \
         is not reactive (either `ComputedStyle::from_theme` does not \
         seed `surface` differently OR the paint reads a hardcoded value).",
    );

    // Witness (b): scrim is theme-blind.
    let dr_s = (light_scrim.0 as i32 - dark_scrim.0 as i32).abs();
    let dg_s = (light_scrim.1 as i32 - dark_scrim.1 as i32).abs();
    let db_s = (light_scrim.2 as i32 - dark_scrim.2 as i32).abs();
    assert!(
        dr_s <= 2 && dg_s <= 2 && db_s <= 2,
        "P3.5.4 cross-theme pin — scrim pixel DIFFERS across themes: \
         light {light_scrim:?}, dark {dark_scrim:?}. The scrim should \
         be theme-blind (hardcoded DEFAULT_SCRIM_COLOR per P3.3.7d \
         retention decision).",
    );
}
