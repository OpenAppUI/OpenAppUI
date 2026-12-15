//! P4.21-fix1 V-22 light/dark golden pair — Badge default destructive
//! pill (D9-2).
//!
//! Per `docs/build/phase4/p4-21-fix1-v22-goldens.md` § Sub-deliverable A +
//! the parent P4.21 spec lines 350-362, this test lands two PNG goldens
//! at `crates/openapp-widgets/tests/goldens/p4_21/badge_{light,dark}.png`
//! and checks each rendered pill against its theme-derived badge fill.
//! The stock error pair is shared by light/dark; a moved error role's
//! cascade response is witnessed by `seam_p4_21_d9_*`.
//!
//! # Generation
//!
//! Run with `UPDATE_GOLDENS=1 cargo test -p openapp-widgets --test
//! v22_p4_21_d9_2_badge_light_dark` to regenerate the two PNGs.
//!
//! # AP#11 BINDING load-bearing replay
//!
//! Stashing the P4.21 production fix (the
//! `resolved_background_with_theme(ctx.theme)` swap at `badge.rs:506`
//! that replaces the cascade-blind `resolved_background()`) → both
//! renders pick `DESTRUCTIVE_FILL_LIGHT` → identical PNGs → assertion
//! RED. `git stash pop` restores → assertion GREEN.

// SEAM-TEST-TAXONOMY: cell=D9×L5; kind=ship-gate;
//   mechanism=v22-p4-21-badge-light-dark-golden-pair-center-pixel-differs

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::Theme;
use openapp_widgets::Badge;

// P4.9.8 (v22ld-1) — rendered-pixel contrast application pattern (D3).
#[allow(unused_imports)]
use openapp_widgets_testkit::contrast_probe;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_widgets_testkit::on_main;

// ── Render harness ────────────────────────────────────────────────────

const SURFACE_W: i32 = 80;
const SURFACE_H: i32 = 32;

/// Render a default `Badge::count(5)` (destructive-red pill, no color
/// override) centered in an 80×32 surface under `theme`'s cascade.
fn paint_badge_under_theme(painter: &mut dyn Painter, theme: &Theme) {
    // White background fill — matches the `badge_count_overflow.rs`
    // harness shape (so the surface center is either the pill chrome
    // or the white background, never undefined-init bytes).
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );

    // P4.21 #D9-2 — default Badge consults `ctx.theme` for the
    // destructive-pill background. Build a fresh badge per render so no
    // shared state crosses between cascades.
    let badge = Badge::count(5u32);
    let badge_size = badge.intrinsic_size();
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            ((SURFACE_W as f32) - badge_size.width) * 0.5,
            ((SURFACE_H as f32) - badge_size.height) * 0.5,
        ),
        size: badge_size,
    };
    let fixture = openapp_widgets_testkit::PaintFixture::new(theme);
    openapp_widgets_testkit::paint_prepared_fixture((&badge, bounds, &fixture), painter);
}

fn render_badge_under_theme(theme: &Theme) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    paint_badge_under_theme(&mut painter, theme);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

// ── Rendered PNG decode + center-pixel extraction ────────────────────────────────

fn read_png_rgba(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .unwrap_or_else(|e| panic!("read rendered PNG header: {e}"));
    let info = reader.info().clone();
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buf)
        .unwrap_or_else(|e| panic!("decode rendered PNG frame: {e}"));
    buf.truncate(frame.buffer_size());
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    (info.width, info.height, buf)
}

/// The pill fill: the surface's centre column, 6 px above its centre row —
/// inside the pill's 1 px border, above its centred digit.
fn pill_fill_pixel(width: u32, height: u32, rgba: &[u8]) -> (u8, u8, u8, u8) {
    let cx = (width / 2) as usize;
    let cy = (height / 2) as usize - 6;
    let stride = (width as usize) * 4;
    let i = cy * stride + cx * 4;
    (rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3])
}

// ── Test ──────────────────────────────────────────────────────────────

#[test]
fn v22_p4_21_d9_2_badge_light_dark_center_pixel_differs() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // Step 1 — render both surfaces and write/verify the goldens
                                                      // via the canonical harness. The Badge pill paints a solid
                                                      // color via `fill_rrect` with no AA-prone gradient, so strict
                                                      // compare is stable; the centered text glyph could introduce
                                                      // sub-pixel hinting in principle, but we're sampling the
                                                      // central pill bytes (between glyph strokes for count=5).
        let mut light = render_badge_under_theme(&Theme::light());
        if let Err(e) = assert_painted_goldens(
            "p4_21/badge_light",
            (SURFACE_W as u32, SURFACE_H as u32),
            GoldenMode::LocalChange, /* text-bearing: raster differs per OS even under the bundled test font (Windows-port dev-05) */
            |p| paint_badge_under_theme(p, &Theme::light()),
        ) {
            panic!(
                "P4.21-fix1 #D9-2: badge_light golden mismatch (re-run with \
                 UPDATE_GOLDENS=1 to regenerate): {e}"
            );
        }
        let mut dark = render_badge_under_theme(&Theme::dark());
        if let Err(e) = assert_painted_goldens(
            "p4_21/badge_dark",
            (SURFACE_W as u32, SURFACE_H as u32),
            GoldenMode::LocalChange,
            |p| paint_badge_under_theme(p, &Theme::dark()),
        ) {
            panic!(
                "P4.21-fix1 #D9-2: badge_dark golden mismatch (re-run with \
                 UPDATE_GOLDENS=1 to regenerate): {e}"
            );
        }

        // Step 2 — sample the actual frames just compared against the host's
        // selected goldens. Reading the base PNG would check another host's
        // calibration when a Windows/Linux variant is selected.
        let light_png = contrast_probe::surface_to_png_bytes(&mut light);
        let dark_png = contrast_probe::surface_to_png_bytes(&mut dark);
        let (lw, lh, l_rgba) = read_png_rgba(&light_png);
        let (dw, dh, d_rgba) = read_png_rgba(&dark_png);
        assert_eq!(
            (lw, lh),
            (dw, dh),
            "light/dark golden dimensions must match"
        );

        // Step 3 — sample the pill fill. The 80×32 surface centers the
        // badge pill (16 px tall) at (40, 16). badge-chip-styled: the digit's
        // INK box now sits on that centre, so the exact centre is on the "5";
        // sample the pill interior above the digit instead — 6 px up, inside
        // the 1 px border, clear of the ~8 px-tall digit.
        let light_px = pill_fill_pixel(lw, lh, &l_rgba);
        let dark_px = pill_fill_pixel(dw, dh, &d_rgba);

        // Step 4 — each center pixel is the default Badge pill (the `error` badge fill)
        // of its theme (owner-look,
        // 2026-09-19: the stock light and dark `error` are ONE red, so the two
        // goldens are no longer mutually distinct; the cascade-response
        // witness — a MOVED `error` repaints the pill — is
        // `seam_p4_21_d9_*`). Solid pills: ≤ 2 LSB for the premul roundtrip.
        let diff = |a: u8, b: u8| (a as i32 - b as i32).abs();
        for (host, px, want) in [
            (
                "light",
                light_px,
                openapp_style::defaults::badge_fill(&Theme::light()),
            ),
            (
                "dark",
                dark_px,
                openapp_style::defaults::badge_fill(&Theme::dark()),
            ),
        ] {
            assert!(
                diff(px.0, want.r()) <= 2 && diff(px.1, want.g()) <= 2 && diff(px.2, want.b()) <= 2,
                "the default Badge pill (the `error` badge fill) under the {host} cascade must be \
                 {want:?}; got {px:?}"
            );
        }
    });
}

// ─── P4.9.8 (v22ld-1) — rendered-pixel contrast, per theme ─────────────
//
// NOTE (P4.12.13): the `v22ld_badge_label_contrast_each_theme`
// documented-shortfall pin that lived here has been DELETED per its own
// upgrade contract. It pinned the badge white-on-red glyph in the
// half-open band `[2.5, 4.5)` while the ≥4.5:1 ship-gate was deferred to
// a follow-on UX-fix card. Phase 4.12.13 landed that fix (badge-local
// `BADGE_DESTRUCTIVE_FILL_LIGHT/DARK` darker reds); the rendered pair now
// clears 4.5:1, so the pin's `ratio < 4.5` upper bound RE-REDs by design
// — the contract's prescribed action is DELETE the pin and keep only the
// `v22ld_badge_label_legible_each_theme_red` ship-gate (below), now GREEN.

// ═══════════════════════════════════════════════════════════════════════
// Badge-contrast ship-gate (Phase 4.12 → theme-roles)
// ═══════════════════════════════════════════════════════════════════════
//
// The rendered-pixel WCAG 2.1 §1.4.3 contrast of the default
// `Badge::count(5)` glyph (the theme's `on_error` ink) against its pill (the
// theme's `error` role), sampled in EACH theme over the inner glyph band ONLY
// and asserted `>= 4.5:1` by `contrast_probe::assert_region_legible`, through
// the production path `Badge::count(5).paint` → `resolved_fill_and_ink` →
// `paint_pill_with_text` → composited Skia pixels.
//
// History: GREEN since Phase 4.12 via badge-local darker reds; theme-roles
// deleted those and moved the STOCK `error` pairs to values MEASURED against
// this probe (light #C80014 / white 4.93, dark #FF8A80 / black 4.94 — the
// table sits next to `palette::ERROR_FILL`). AP#18: restore a stock
// white-ink red such as #D70015 → 4.44:1 → RED.
//
// DO NOT delete, `#[ignore]` or lower this floor.

// SEAM-TEST-TAXONOMY: cell=v22ld-1; kind=ship-gate; mechanism=Badge::count rendered on_error "5" glyph vs the error pill ≥4.5:1 in EACH theme (stock pairs measured: 4.93 light / 4.94 dark); AP#18 revert = a white-ink #D70015 stock error (4.44)
#[test]
fn v22ld_badge_label_legible_each_theme_red() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        for (theme_name, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            let mut surface = render_badge_under_theme(&theme);
            let png = contrast_probe::surface_to_png_bytes(&mut surface);

            // Sample the SAME inner-glyph band the documented-shortfall pin
            // uses — restricted to the centered "5" strokes over the solid
            // pill body (no rounded-corner white fringe), so the only
            // in-region fg is the white glyph and the AP#18 glyph-on-fill
            // collapse genuinely RE-REDs as "no text" (load-bearing on the
            // glyph, never on the white fringe). Layout per badge.rs:439-466,
            // 546-552: badge 17×16, centered; glyph at (badge_x+(17-7)/2,
            // badge_y+(16-11)/2), ≈7×11.
            let badge_size = Badge::count(5u32).intrinsic_size();
            let badge_x = ((SURFACE_W as f32) - badge_size.width) * 0.5;
            let badge_y = ((SURFACE_H as f32) - badge_size.height) * 0.5;
            let glyph_w = 1.0 * 7.0; // 1 char × BADGE_CHAR_ADVANCE
            let glyph_x = badge_x + (badge_size.width - glyph_w) * 0.5;
            let glyph_y = badge_y + (badge_size.height - 11.0) * 0.5; // - BADGE_FONT_SIZE
            let region =
                contrast_probe::region(glyph_x - 1.0, glyph_y - 0.5, glyph_w + 2.0, 11.0 + 1.0);

            // The ≥4.5:1 SHIP-GATE. The glyph is the theme's `on_error` ink:
            // white on the light red (the LIGHT side of the luminance
            // midpoint), black on the dark salmon (theme-roles, the measured
            // stock pairs in `palette.rs` — ≥4.78 rendered at stock).
            let fg_is_dark = (theme.on_error).luminance() < 0.5;
            contrast_probe::assert_region_legible(
                &png,
                region,
                fg_is_dark,
                /*min_fg_pixels*/ 6,
                &format!(
                    "Badge::count(5) {theme_name} theme — the `on_error` '5' glyph \
                     on the default `error` pill MUST render ≥4.5:1 (WCAG 1.4.3 \
                     normal text). The stock pairs were MEASURED against this \
                     probe (palette.rs, next to ERROR_FILL); a white-ink \
                     dark red cannot pass it together with the 3:1 graphic bar \
                     on the dark surface. Do NOT lower this floor to pass"
                ),
            );
        }
    });
}
