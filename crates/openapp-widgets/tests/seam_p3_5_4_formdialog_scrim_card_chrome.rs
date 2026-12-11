//! **P3.5.4 carrier — FormDialog + ModalDialog scrim + card chrome.**
//!
//! Maps 1-to-1 to
//! `docs/build/phase3.5/p3-5-4-formdialog-modaldialog-scrim-card-chrome.md`.
//! Cell sub-axis: **D5 × L5 — missing-paint-surface** + **D7 × L5 — cascade-paint-chrome**.
//!
//! # AP#15 BINDING — was RED on main `d7371b5`; now GREEN at carrier
//!
//! Pre-fix: `ModalDialog::paint` (`crates/openapp-widgets/src/dialog.rs:550-606`)
//! painted (a) a flat semi-transparent scrim across the full bounds,
//! (b) a flat opaque content-rect fill via
//! `theme_aware_dialog_content_bg(&ctx.theme.background)`. There was
//! NO drop shadow under the content rect, NO rounded corners on the
//! content rect, and the card surface read `theme.background`
//! instead of `theme.surface` (the macOS-HIG elevated-pane palette).
//!
//! Post-fix (this card P3.5.4): the 3-layer chrome stack (scrim +
//! drop shadow + rounded card surface reading `theme.surface`) paints
//! inside `ModalDialog::paint` AND `FormDialog::paint` via the shared
//! `paint_modal_chrome` helper in `crate::dialog`. The non-modal
//! `Dialog::paint` paints the 2-layer card chrome (drop shadow +
//! rounded card surface) via `paint_card_chrome_around` (no scrim —
//! non-modal dialogs do NOT dim the backdrop).
//!
//! # Test mechanism — direct widget paint, pixel sample
//!
//! Build a `ModalDialog` mounted via the production builder + signal
//! flip; paint into an offscreen Skia raster surface over a sentinel-
//! cleared backdrop; sample 4 pixels per spec Sub-deliverable D:
//!
//!   (a) Outside the content rect — assert SCRIM darkening (luminance
//!       < raw sentinel luminance) — the scrim overlay.
//!   (b) At the content-rect TOP-LEFT corner exactly — assert
//!       OUTSIDE the rounded card (pixel reads through to the scrim
//!       layer because the corner cut excludes the exact corner).
//!   (c) Just below the card's bottom edge (in the shadow band) —
//!       assert non-zero shadow alpha < raw card-fill alpha.
//!   (d) At the card center — assert `theme.surface` color (NOT
//!       `theme.background`).
//!
//! Pre-fix the body was the P3.5.0 `panic!` marker; post-fix the body
//! asserts the 4-point sampling pin — mechanism witness that the
//! 3-layer chrome paint actually fires.
//!
//! Closure-sharing: `crates/openapp-widgets/src/dialog.rs` (the
//! `paint_modal_chrome` / `paint_card_chrome_around` helpers +
//! `theme_aware_dialog_card_bg`) plus the matching `surface: Paint`
//! field addition to `ComputedStyle` co-land with this test in the
//! same atomic commit per AP#7 + protocol §5.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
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

/// Cleared-background color — a per-channel-distinct sentinel that
/// differs from every dialog-chrome color (scrim, shadow, theme.surface,
/// theme.background) so each composite can be verified channel-wise.
/// Matches the sentinel used by `seam_d3_l5_per_widget_per_theme_pixel_color.rs`
/// at `crates/openapp-widgets/tests/seam_d3_l5_per_widget_per_theme_pixel_color.rs:172`.
const SENTINEL_CLEAR: Color = Color::rgba(0x10, 0xFE, 0xDC, 0xFF);

/// Render `widget` into a fresh surface over the sentinel-clear
/// backdrop under the given theme. Returns the raw pixel byte buffer
/// (RGBA8888 premul) for caller-side multi-point sampling.
fn render_into_buffer<W: Renderable + ?Sized>(widget: &W, bounds: Rect, theme: &Theme) -> Vec<u8> {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);

    // Clear to sentinel.
    painter.fill_rect(FULL_BOUNDS, &Paint::Solid(SENTINEL_CLEAR));

    let computed = (theme).clone();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &computed,
            1.0,
            widget_id,
            &arena,
        );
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

/// Sample the (R, G, B, A) tuple at integer pixel coords from a
/// pre-rendered buffer.
fn sample(bytes: &[u8], x: i32, y: i32) -> (u8, u8, u8, u8) {
    let idx = ((y as usize) * (SURFACE_W as usize) + (x as usize)) * 4;
    (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
}

/// Build a `ModalDialog` with visibility=true, EmptyLeaf content +
/// empty actions vec. The content-rect math is shared with FormDialog
/// (`dialog_content_rect = 60% bounds, centered`), so the same paint
/// stack covers both surfaces.
fn build_visible_modal() -> ModalDialog {
    openapp_widget::build_arena::paint_build(|| {
        let visible = Signal::new(true);
        modal_dialog(visible, EmptyLeaf)
    })
}

/// Compute the same content rect the production code paints.
/// Mirrors `openapp_widgets::dialog::dialog_content_rect` — re-derived
/// here per the v0.1 fixed-shape positioning (60% bounds centered).
/// If the production helper ever changes shape, these tests must
/// update atomically (closure-sharing protocol §5).
fn content_rect(bounds: Rect) -> Rect {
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

/// Channel-wise luminance (R+G+B)/3 for a sampled pixel — used by the
/// scrim-darkening witness.
fn luminance(px: (u8, u8, u8, u8)) -> f32 {
    (px.0 as f32 + px.1 as f32 + px.2 as f32) / 3.0
}

// ═══════════════════════════════════════════════════════════════════════
// Carrier diagnostic
// ═══════════════════════════════════════════════════════════════════════

/// **P3.5.4 carrier — replaces P3.5.0's #[ignore]-gated `panic!` body.**
///
/// Mechanism witness: paint a `ModalDialog` into an 800×600 surface
/// over a sentinel-white backdrop; sample 4 pixels per spec Sub-
/// deliverable D AC1-AC4. The witnesses pin the 3-layer chrome:
///
///   AC1 — Pixel outside the content rect at `(50, 50)`: luminance
///         < sentinel luminance (the scrim darkens the backdrop).
///   AC2 — Pixel at the content-rect TOP-LEFT corner exactly: NOT
///         the raw card-surface color (the corner cut excludes the
///         exact corner because `fill_rrect` rounds it).
///   AC3 — Pixel in the shadow band below the card: alpha > 0 (the
///         shadow paints) AND the pixel differs from the raw
///         sentinel (the shadow blends with the scrim+sentinel
///         backdrop).
///   AC4 — Pixel at the card center: matches `theme.surface`
///         (`Theme::light().surface = #FFFFFF`) — not
///         `theme.background` (`#F5F5F7`).
///
/// If a future maker reverts the `paint_modal_chrome` /
/// `paint_card_chrome_around` calls in `dialog.rs::ModalDialog::paint`,
/// AC2-AC4 flip RED (square corners; no shadow; theme.background card
/// surface). AP#18 load-bearing-mechanism contract.
// SEAM-TEST-TAXONOMY: cell=D5×L5+D7×L5; kind=mechanism-witness; mechanism=modaldialog-paints-scrim-shadow-rounded-card-surface-theme-surface-cascade
#[test]
fn seam_p3_5_4_formdialog_paints_scrim_outside_content_rect() {
    let (outside, corner, shadow_band, center) = on_main(|| {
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
            // (a) Outside content rect — top-left corner of the
            //     surface, well away from the 60%-centered card.
            let outside_xy = (50, 50);
            // (b) At content-rect top-left corner exactly. The
            //     content rect is at x=160, y=120 for an 800×600
            //     surface (60% centered).
            let corner_xy = (cr.origin.x as i32, cr.origin.y as i32);
            // (c) Shadow band — 6px below the card's BOTTOM edge,
            //     laterally inside the card (so the sample lands in
            //     the shadow strip, not outside the shadow inset).
            let shadow_band_xy = (
                (cr.origin.x + cr.size.width * 0.5) as i32,
                (cr.origin.y + cr.size.height + 6.0) as i32,
            );
            // (d) Card center.
            let center_xy = (
                (cr.origin.x + cr.size.width * 0.5) as i32,
                (cr.origin.y + cr.size.height * 0.5) as i32,
            );
            let outside = sample(&bytes, outside_xy.0, outside_xy.1);
            let corner = sample(&bytes, corner_xy.0, corner_xy.1);
            let shadow_band = sample(&bytes, shadow_band_xy.0, shadow_band_xy.1);
            let center = sample(&bytes, center_xy.0, center_xy.1);
            (outside, corner, shadow_band, center)
        })
    });

    // ── AC1: Scrim darkens the backdrop outside the content rect.
    let sentinel_lum = luminance((
        SENTINEL_CLEAR.r(),
        SENTINEL_CLEAR.g(),
        SENTINEL_CLEAR.b(),
        SENTINEL_CLEAR.a(),
    ));
    let outside_lum = luminance(outside);
    assert!(
        outside_lum < sentinel_lum,
        "P3.5.4 AC1 — scrim darkening: pixel outside content rect \
         (luminance {outside_lum}) is NOT darker than sentinel \
         (luminance {sentinel_lum}). Either the scrim is not painted \
         or it has zero alpha. Sampled: {outside:?}"
    );

    // ── AC2: Corner pixel reads OUTSIDE the rounded card. The pixel
    //   at (origin.x, origin.y) is on the corner-cut region — Skia's
    //   `fill_rrect` excludes the exact corner pixel from the card
    //   fill, so the pixel reads through to the LAYERS BENEATH (which
    //   are: the scrim painted first, on top of the sentinel). The
    //   pixel must NOT match the raw `theme.surface` color (which
    //   would only appear if the corner were square).
    let theme_surface = Theme::light().surface;
    let is_raw_card = corner.0 == theme_surface.r()
        && corner.1 == theme_surface.g()
        && corner.2 == theme_surface.b();
    assert!(
        !is_raw_card,
        "P3.5.4 AC2 — rounded corner: pixel at content-rect corner \
         {corner:?} == raw card surface ({}, {}, {}). The card is \
         painted with SQUARE corners (no rounded `fill_rrect` cut). \
         Check that `paint_card_chrome_around` calls `fill_rrect` with \
         `CARD_CORNER_RADIUS` and not `fill_rect`.",
        theme_surface.r(),
        theme_surface.g(),
        theme_surface.b(),
    );

    // ── AC3: Shadow band has non-zero alpha AND differs from raw
    //   sentinel. The shadow is painted at 25% alpha black; over the
    //   scrim+sentinel backdrop the composite is non-trivially
    //   darker than the scrim alone (and definitely darker than the
    //   raw sentinel).
    let is_raw_sentinel = shadow_band.0 == SENTINEL_CLEAR.r()
        && shadow_band.1 == SENTINEL_CLEAR.g()
        && shadow_band.2 == SENTINEL_CLEAR.b();
    assert!(
        !is_raw_sentinel,
        "P3.5.4 AC3 — shadow paint: pixel in shadow band {shadow_band:?} \
         == raw sentinel ({}, {}, {}). No shadow was painted at +4 px \
         below the card. Check that `paint_card_chrome_around` paints \
         Layer A (drop shadow) BEFORE Layer B (card surface).",
        SENTINEL_CLEAR.r(),
        SENTINEL_CLEAR.g(),
        SENTINEL_CLEAR.b(),
    );
    // The shadow band is also darker than the SCRIM-only region (the
    // scrim is uniform — the shadow adds a second 25% alpha black
    // layer on top of the same scrim).
    let shadow_lum = luminance(shadow_band);
    assert!(
        shadow_lum < outside_lum,
        "P3.5.4 AC3 — shadow paint: shadow band luminance ({shadow_lum}) \
         is NOT darker than scrim-only region luminance ({outside_lum}). \
         Sampled shadow band: {shadow_band:?}; sampled scrim: {outside:?}. \
         Either the shadow paints with zero alpha or it paints AFTER \
         the card surface (covering the shadow with the opaque card)."
    );

    // ── AC4: Card center reads `theme.surface`, NOT `theme.background`.
    //   Theme::light().surface = #FFFFFF; Theme::light().background = #F5F5F7.
    //   The card surface paints with `theme.surface`; the runtime's
    //   cascaded background (which the pre-fix code read) would
    //   produce #F5F5F7 here. Pin against `theme.surface` directly.
    let theme_background = Theme::light().background;
    let bg_matches = (center.0 as i32 - theme_background.r() as i32).abs() <= 2
        && (center.1 as i32 - theme_background.g() as i32).abs() <= 2
        && (center.2 as i32 - theme_background.b() as i32).abs() <= 2;
    assert!(
        !bg_matches,
        "P3.5.4 AC4 — theme.surface cascade: card center pixel {center:?} \
         matches `theme.background` ({}, {}, {}) — NOT `theme.surface` \
         ({}, {}, {}). The card surface is still reading the wrong \
         cascade root. Check that `theme_aware_dialog_card_bg` reads \
         `ctx.app_theme().surface` and that `ComputedStyle::from_theme` \
         seeds `surface = Paint::Solid(theme.surface)`.",
        theme_background.r(),
        theme_background.g(),
        theme_background.b(),
        theme_surface.r(),
        theme_surface.g(),
        theme_surface.b(),
    );
    let surface_matches = (center.0 as i32 - theme_surface.r() as i32).abs() <= 2
        && (center.1 as i32 - theme_surface.g() as i32).abs() <= 2
        && (center.2 as i32 - theme_surface.b() as i32).abs() <= 2;
    assert!(
        surface_matches,
        "P3.5.4 AC4 — theme.surface cascade: card center pixel {center:?} \
         does NOT match `theme.surface` ({}, {}, {}). The card surface \
         is painting some other color entirely.",
        theme_surface.r(),
        theme_surface.g(),
        theme_surface.b(),
    );
}
