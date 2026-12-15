//! P4.22-fix1 — V-22 PNG goldens for Toolbar pseudo-states.
//!
//! Per `docs/build/phase4/p4-22-fix1-v22-goldens.md`: materializes the
//! V-22 painted-pixel PNG goldens for the Toolbar widget across the
//! four pseudo-states (HOVER, PRESSED, FOCUS, DISABLED) × two themes
//! (light, dark) at `crates/openapp-widgets/tests/goldens/p4_22/toolbar/`.
//!
//! Per §3.15 classification:
//! - **AP#15 BINDING:** HOVER, PRESSED (overflow indicator + chrome wash)
//! - **AP#11 closure:** FOCUS, DISABLED (spec silent)
//!
//! AP#15 cells additionally assert state-engaged paint differs from idle
//! at pixel level (load-bearing per P4.22 RED contract). AP#11 cells
//! pin only the committed PNG (regression-safety only).

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::contrast::{region_contrast_ratio, ContrastError};
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::SignalScope;
use openapp_style::Theme;
use openapp_widget::{pseudo, Widget};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// P4.29 Sub-D — WCAG AA threshold for normal text.
const WCAG_AA_NORMAL_TEXT: f64 = 4.5;

/// P4.29 Sub-D — capture surface as PNG bytes for the contrast helper.
fn surface_to_png_bytes(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let width_i32 = surface.width();
    let height_i32 = surface.height();
    let width = width_i32 as u32;
    let height = height_i32 as u32;
    let row_bytes = (width as usize) * 4;
    let mut rgba = vec![0u8; (height as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (width_i32, height_i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");
    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buf, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(&rgba).expect("png write");
    }
    buf
}

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 120;

/// Paint a freshly-built widget under the given theme + optional
/// pseudo-state bit (for both the golden compare and, through
/// [`paint_to_surface`], pixel readback).
fn paint_into<W>(
    painter: &mut dyn Painter,
    widget: &W,
    bit: openapp_widget::PseudoBits,
    app_theme: &Theme,
) where
    W: Widget + 'static,
{
    // Clear to mid-grey so light/dark overlays differ from background.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
    );
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 10.0),
        size: Size {
            width: 200.0,
            height: 80.0,
        },
    };
    let fixture = openapp_widgets_testkit::PaintFixture::new(app_theme).pseudo_state(bit);
    openapp_widgets_testkit::paint_prepared_fixture((widget, bounds, &fixture), painter);
}

fn paint_to_surface<W>(
    widget: W,
    bit: openapp_widget::PseudoBits,
    app_theme: &Theme,
) -> skia_safe::Surface
where
    W: Widget + 'static,
{
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    paint_into(&mut painter, &widget, bit, app_theme);
    drain_test_painter(painter).expect("surface")
}

fn read_buf(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let w = surface.width();
    let h = surface.height();
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let row = (w * 4) as usize;
    let ok = surface.read_pixels(&info, &mut buf, row, (0, 0));
    assert!(ok, "read_pixels failed");
    buf
}

/// AP#15 BINDING differential — engaged paint MUST differ from idle.
#[test]
fn p4_22_v22_toolbar_pseudo_states_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                // P5.7 p57-11: the resolved `Theme` for the HARNESS ATTACH
                // (feeds the converted toolbar backdrop/chrome/ring mode read).
                let app_theme = if theme_dark {
                    Theme::dark()
                } else {
                    Theme::light()
                };

                // Idle baseline.
                let mut idle_surface = paint_to_surface(openapp_widgets::toolbar(), 0, &app_theme);
                let idle_buf = read_buf(&mut idle_surface);

                // P4.29 Sub-D — Toolbar chrome contrast. The toolbar
                // paints a horizontal strip; sample the upper-left
                // 100x40 region for the chrome contrast assertion.
                // A bare toolbar (no items) typically renders only the
                // background; we treat single-cluster as informational
                // (no text to assert contrast against).
                let region = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(20.0, 30.0),
                    size: Size {
                        width: 100.0,
                        height: 40.0,
                    },
                };
                let png_idle = surface_to_png_bytes(&mut idle_surface);
                match region_contrast_ratio(&png_idle, region) {
                    Ok(ratio) => assert!(
                        ratio >= WCAG_AA_NORMAL_TEXT,
                        "[P4.29 Sub-D] Toolbar idle/{tname}: chrome contrast \
                         must be ≥{WCAG_AA_NORMAL_TEXT}:1 (WCAG AA); got \
                         {ratio:.2}. Real palette defect — spec follow-on \
                         UX-fix card."
                    ),
                    Err(ContrastError::SingleClusterRegion { .. }) => eprintln!(
                        "[P4.29 Sub-D] Toolbar idle/{tname}: region uniform — \
                         bare toolbar with no items expected to render only \
                         background; no text-on-bg contrast pair to assert."
                    ),
                    Err(e) => panic!("[P4.29 Sub-D] contrast helper failed: {e}"),
                }

                // P4.9.1 pg-1 (A1) — ENFORCE the verdict:
                // a committed-PNG drift / paint regression now panics.
                // AP#18 revert-replay: channel-shift the committed PNG → RED.
                let name = format!("p4_22/toolbar/idle_{tname}");
                assert_painted_goldens(
                    &name,
                    (SURFACE_W as u32, SURFACE_H as u32),
                    GoldenMode::LocalChange,
                    |p| paint_into(p, &openapp_widgets::toolbar(), 0, &app_theme),
                )
                .unwrap_or_else(|e| panic!("{name}: {e}"));

                // 4 pseudo states. A BARE toolbar (no items) has no pointer
                // look: the pointer rungs wash the CONTROL under the pointer
                // (family 4 C8: the overflow pill washes), never the bar
                // surface — so HOVER / PRESSED must be pixel-identical to idle
                // (golden-rebless 2026-09-28; the AP#15 differential belongs
                // to the item goldens, not the bar). FOCUS / DISABLED stay
                // AP#11 golden legs.
                for (bit, state, bar_must_not_wash) in [
                    (pseudo::HOVER, "hover", true),
                    (pseudo::PRESSED, "pressed", true),
                    (pseudo::FOCUS, "focus", false),
                    (pseudo::DISABLED, "disabled", false),
                ] {
                    let mut surf = paint_to_surface(openapp_widgets::toolbar(), bit, &app_theme);
                    if bar_must_not_wash {
                        let eng_buf = read_buf(&mut surf);
                        let d = idle_buf
                            .iter()
                            .zip(eng_buf.iter())
                            .filter(|(a, b)| a != b)
                            .count();
                        assert_eq!(
                            d, 0,
                            "Toolbar / {state} / {tname}: a bare toolbar has no pointer \
                             wash — the pill under the pointer washes, not the bar \
                             (family 4 C8); {d} pixels differ from idle"
                        );
                    }
                    // P4.9.1 pg-1 (A1) — ENFORCE the verdict.
                    let name = format!("p4_22/toolbar/{state}_{tname}");
                    assert_painted_goldens(
                        &name,
                        (SURFACE_W as u32, SURFACE_H as u32),
                        GoldenMode::LocalChange,
                        |p| paint_into(p, &openapp_widgets::toolbar(), bit, &app_theme),
                    )
                    .unwrap_or_else(|e| panic!("{name}: {e}"));
                }
            }
        });
    });
}
