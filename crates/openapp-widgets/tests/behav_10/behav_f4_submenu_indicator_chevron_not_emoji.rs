//! F4 — a submenu indicator is template artwork, never a font/emoji glyph.
//! w4-05 replaces the handwritten chevron with canonical ChevronRight. Historical
//! test names remain; exact nonempty raster/ink/count/placement checks preserve
//! the old no-emoji contract. The real-pixel single-hue thresholds are unchanged.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};

use crate::glyph_capture::GlyphCapture;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_widget::WidgetArena;
use openapp_widgets::Menu;

#[allow(unused_imports)]
use crate::common;
use common::focus_ring::{read_rgba, Frame};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

fn prime_prefs() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
    let _ = openapp_style::AccessibilityPreferences::signal();
}

// ─── Menu / bounds fixtures ────────────────────────────────────────────

const MENU_W: f32 = 200.0;
const MENU_H: f32 = 30.0;
const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: MENU_W,
        height: MENU_H,
    },
};

/// A one-row menu whose sole row is a `Submenu` trigger — index 0 is the
/// cascade indicator under test. A detached `Menu` (never inserted into an
/// arena) paints through the inline `paint_item` loop, which is the exact
/// code the live registered `MenuRow` also calls.
fn one_submenu_menu() -> Menu {
    let sub = MenuDef::new("More", vec![MenuItem::item("Deep", None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_f4_submenu_indicator_chevron_not_emoji.rs:51", openapp_signals::Event::new())]);
    Menu::new(vec![MenuItem::submenu(sub)])
}

/// A theme whose foreground is `fg` and whose surface is an opaque known
/// backdrop, so pixel sampling is deterministic.
fn theme_with_fg(fg: Color) -> openapp_widgets_testkit::PaintFixture {
    openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light()).inherited(|style| {
        *style = openapp_style::cascade_inherited(
            style,
            &openapp_style::Style::default().with_color(fg),
        );
    })
}

fn seeded_arena() -> (impl std::ops::Deref<Target = WidgetArena>, WidgetId) {
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, 0); // seed sidecar entry
    (arena, widget_id)
}

// ════════════════════════════════════════════════════════════════════════
// (1) + (2) op-shape recording painter
// ════════════════════════════════════════════════════════════════════════

fn assert_chevron(rec: &GlyphCapture, ink: Color) {
    assert_eq!(
        rec.paragraph_calls().count(),
        1,
        "submenu paints only its label as text"
    );
    assert_eq!(
        rec.images.len(),
        1,
        "submenu paints exactly one canonical chevron image"
    );
    assert!(
        !rec.calls
            .iter()
            .any(|op| matches!(op, common::PaintCall::StrokePath { .. })),
        "the old handwritten chevron must not accompany the canonical image"
    );
    let theme = openapp_style::Theme::light();
    let side = theme.type_scale.small * 1.25;
    rec.images[0].assert_canonical(openapp_icons::OpenIcon::ChevronRight, side, 1.0, ink);
    rec.images[0].assert_centered(
        openapp_geo::space::Point::new(
            MENU_W - openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH - 12.0 - 3.0,
            4.0 + openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH + 24.0 * 0.5,
        ),
        side,
        1.0,
    );
}

/// Paint the one-row submenu menu with `fg` and return the recorded ops.
fn record_ops(fg: Color) -> GlyphCapture {
    let mut painter = GlyphCapture::new();
    let theme = theme_with_fg(fg);
    let (arena, widget_id) = seeded_arena();
    {
        let mut ctx = theme
            .clone()
            .scale_factor(1.0)
            .context(&mut painter, widget_id, &arena);
        openapp_widgets_testkit::paint_node(&mut ctx, &one_submenu_menu(), BOUNDS);
    }
    painter
}

// SEAM-TEST-TAXONOMY: cell=F4×Menu; kind=ship-gate; mechanism=one canonical ChevronRight raster in the row ink and trailing center plus one label; text, missing, duplicate or wrong artwork fails.
#[test]
fn submenu_indicator_paints_as_stroked_path_not_text_run() {
    on_main(|| {
        prime_prefs();
        SignalScope::new().run(|| {
            let ink = Color::rgb(0, 0, 0);
            assert_chevron(&record_ops(ink), ink);
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=F4×Menu; kind=ship-gate; mechanism=the canonical chevron raster tracks two distinct resolved row foregrounds; fixed ink or emoji artwork fails.
#[test]
fn submenu_chevron_ink_tracks_the_row_foreground() {
    on_main(|| {
        prime_prefs();
        SignalScope::new().run(|| {
            for ink in [Color::rgb(0, 0, 0), Color::rgb(0x1E, 0x64, 0xC8)] {
                assert_chevron(&record_ops(ink), ink);
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// (3) pixel witness — mirrors the consumer's channel-spread evidence
// ════════════════════════════════════════════════════════════════════════

/// Render the one-row submenu menu to a real Skia raster with foreground
/// `fg` over a white surface.
fn render_pixels(fg: Color) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((MENU_W as i32, MENU_H as i32), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);
    painter.fill_rect(BOUNDS, &Paint::Solid(Color::rgb(0xFF, 0xFF, 0xFF)));
    let theme = theme_with_fg(fg);
    let (arena, widget_id) = seeded_arena();
    {
        let mut ctx = theme
            .clone()
            .scale_factor(1.0)
            .context(&mut painter, widget_id, &arena);
        openapp_widgets_testkit::paint_node(&mut ctx, &one_submenu_menu(), BOUNDS);
    }
    drain_test_painter(painter).expect("test-mode painter must yield surface")
}

fn px(frame: &Frame, x: i32, y: i32) -> (u8, u8, u8) {
    let i = ((y * frame.width + x) * 4) as usize;
    (frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2])
}

/// The trailing indicator region: the right-hand column of the row, where
/// the cascade chevron paints (the label sits far to the left at
/// `MENU_LABEL_INSET_X`, so this column contains ONLY the indicator ink).
const IND_X0: i32 = MENU_W as i32 - 26;
const IND_X1: i32 = MENU_W as i32 - 6;

/// A "core ink" pixel: strongly non-white (the chevron stroke / triangle
/// fill), excluding the anti-aliased fringe whose partial coverage would
/// otherwise inflate the measured hue spread.
fn is_core_ink(r: u8, g: u8, b: u8) -> bool {
    let d = (255 - r as i32) + (255 - g as i32) + (255 - b as i32);
    d > 200
}

/// Per-pixel chroma: the gap between the max and min of a pixel's three
/// channels. Zero for a grey/achromatic pixel; large for a saturated hue.
/// This is the "glossy blue" signal — a flat achromatic stroke has a wide
/// LUMINANCE ramp under anti-aliasing (black→white) but stays near-zero
/// chroma at every pixel, whereas the emoji triangle carries real color at
/// every bright pixel (blue ≫ red). Chroma, not luminance range, is what
/// discriminates a single-hue stroke from a multi-hue emoji.
fn chroma(r: u8, g: u8, b: u8) -> i32 {
    let (r, g, b) = (r as i32, g as i32, b as i32);
    r.max(g).max(b) - r.min(g).min(b)
}

// SEAM-TEST-TAXONOMY: cell=F4×Menu; kind=ship-gate; mechanism=the trailing indicator ink on a real Skia raster is near-single-hue — every core pixel's channel spread (chroma) is small and the mean ink reads as the achromatic fg — a flat stroked chevron, not the multi-hue glossy Apple-Color-Emoji triangle. AP#18: restore the "▶" text draw → CoreText shapes the color emoji → chromatic ink → RED (macOS).
#[test]
fn submenu_chevron_ink_is_near_single_hue() {
    on_main(|| {
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            let fg = Color::rgb(0x00, 0x00, 0x00);
            let mut surface = render_pixels(fg);
            let f = read_rgba(&mut surface);

            let mut max_chroma = 0i32;
            let (mut rsum, mut gsum, mut bsum) = (0i64, 0i64, 0i64);
            let mut ink = 0i64;

            for y in 0..f.height {
                for x in IND_X0.max(0)..IND_X1.min(f.width) {
                    let (r, g, b) = px(&f, x, y);
                    if !is_core_ink(r, g, b) {
                        continue;
                    }
                    ink += 1;
                    max_chroma = max_chroma.max(chroma(r, g, b));
                    rsum += r as i64;
                    gsum += g as i64;
                    bsum += b as i64;
                }
            }

            assert!(
                ink >= 10,
                "F4 (submenu indicator pixels): only {ink} core-ink pixels in \
                 the trailing indicator region — no visible indicator rendered, \
                 so the hue witness cannot run."
            );

            // Every core-ink pixel must be near-achromatic. A flat fg stroke
            // keeps chroma ~0 at every pixel; the glossy 3-D Apple-Color-Emoji
            // triangle carries a saturated blue at its bright faces (the
            // consumer measured a 74-level cross-channel offset). 30 sits well
            // below the emoji's per-pixel chroma and above a grayscale-AA
            // stroke's sub-pixel jitter.
            assert!(
                max_chroma <= 30,
                "F4 (submenu indicator pixels): a core-ink pixel carries a \
                 {max_chroma}-level chroma (per-pixel channel span; ceiling 30). \
                 That is a SATURATED hue — the glossy 3-D Apple-Color-Emoji \
                 triangle U+25B6 shapes to, which discards fg_color. A flat \
                 stroked chevron in the achromatic fg stays near-zero chroma at \
                 every pixel.",
            );

            // ...and the MEAN ink reads as the achromatic foreground the row
            // asked for (near-grey), not a blue emoji whose mean blue ≫ mean
            // red.
            let (rm, gm, bm) = (
                (rsum / ink) as i32,
                (gsum / ink) as i32,
                (bsum / ink) as i32,
            );
            let mean_chroma = rm.max(gm).max(bm) - rm.min(gm).min(bm);
            assert!(
                mean_chroma <= 20,
                "F4 (submenu indicator pixels): the mean indicator ink \
                 ({rm},{gm},{bm}) is CHROMATIC (channel span {mean_chroma} > 20) \
                 — a colored emoji triangle, not the achromatic fg. The stroked \
                 chevron must paint in fg_color."
            );
        });
    });
}
