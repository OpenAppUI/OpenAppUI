//! P4.21-fix1 V-22 light/dark golden pair — CommandPalette open
//! (REACT-1).
//!
//! Per `docs/build/phase4/p4-21-fix1-v22-goldens.md` § Sub-deliverable A
//! + the parent P4.21 spec lines 350-362, this test lands two PNG
//!   goldens at `crates/openapp-widgets/tests/goldens/p4_21/
//! command_palette_{light,dark}.png` and asserts the center pixel of
//!   each differs.
//!
//! The CommandPalette body fills its backdrop with `ctx.app_theme().surface`
//! at `command_palette.rs:521` — light cascade resolves
//! `NEUTRAL_SURFACE_WHITE` (#FFFFFF), dark resolves
//! `NEUTRAL_SURFACE_DARK` (#2C2C2E). The REACT-1 fix turned the
//! visibility / query / selection-index reads from `.peek()` →
//! `.get()` so the painting widget subscribes to those signals — the
//! cascade-aware paint surface (filling `ctx.app_theme().surface`) is the
//! v0.1 published behavior the goldens pin.
//!
//! # Generation
//!
//! Run with `UPDATE_GOLDENS=1 cargo test -p openapp-widgets --test
//! v22_p4_21_react_1_command_palette_light_dark` to regenerate the
//! two PNGs.
//!
//! # AP#11 BINDING load-bearing replay
//!
//! Stashing the P4.21 production fix collapses
//! `command_palette.rs:521` to a cascade-blind constant — the surface
//! fill stays the same hex regardless of theme → identical PNGs →
//! assertion RED. The fix exposes the cascade to the paint body,
//! producing the light/dark surface delta.

// SEAM-TEST-TAXONOMY: cell=D9×L5; kind=ship-gate;
//   mechanism=v22-p4-21-command-palette-light-dark-golden-pair-center-pixel-differs

#![forbid(unsafe_code)]

use std::path::PathBuf;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widgets::CommandPalette;

// P4.9.8 (v22ld-1) — rendered-pixel contrast application pattern (D3).
#[allow(unused_imports)]
use openapp_widgets_testkit::contrast_probe;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_widgets_testkit::on_main;

// ── Fixture command type ─────────────────────────────────────────────

#[derive(Clone)]
struct TestCmd {
    label: String,
}

impl std::fmt::Display for TestCmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

// ── Render harness ────────────────────────────────────────────────────

const SURFACE_W: i32 = 400;
const SURFACE_H: i32 = 300;
const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// Render an open `CommandPalette<TestCmd>` (visible=true, two items)
/// into a 400×300 surface under `theme`'s cascade.
fn paint_palette_under_theme(painter: &mut dyn Painter, theme: &Theme) {
    painter.fill_rect(BOUNDS, &Paint::Solid(Color::rgba(255, 255, 255, 255)));

    let scope = SignalScope::new();
    scope.run(|| {
        // CommandPalette body reads `visible`/`query`/`items`/
        // `selected_index` via `.get()` (P4.21 #REACT-1). Build the
        // palette inside the signal scope so the SignalCell slots
        // bind to this run's runtime.
        let items: Signal<Vec<TestCmd>> = Signal::new(vec![
            TestCmd {
                label: String::from("Add Todo"),
            },
            TestCmd {
                label: String::from("Clear Completed"),
            },
        ]);
        let visible: Signal<bool> = Signal::new(true);
        let palette = CommandPalette::new(visible).items(items);
        let body = palette.body();

        let fixture = openapp_widgets_testkit::PaintFixture::new(theme);
        openapp_widgets_testkit::paint_prepared_fixture((body, BOUNDS, &fixture), painter);
    });
}

fn render_palette_under_theme(theme: &Theme) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    paint_palette_under_theme(&mut painter, theme);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

// ── PNG load + center-pixel extraction ────────────────────────────────

fn golden_path(name: &str) -> PathBuf {
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR set by cargo");
    PathBuf::from(manifest)
        .join("tests")
        .join("goldens")
        .join("p4_21")
        .join(format!("{name}.png"))
}

fn read_png_rgba(path: &std::path::Path) -> (u32, u32, Vec<u8>) {
    let file =
        std::fs::File::open(path).unwrap_or_else(|e| panic!("open golden {}: {e}", path.display()));
    let buf_reader = std::io::BufReader::new(file);
    let decoder = png::Decoder::new(buf_reader);
    let mut reader = decoder
        .read_info()
        .unwrap_or_else(|e| panic!("read PNG header {}: {e}", path.display()));
    let info = reader.info().clone();
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buf)
        .unwrap_or_else(|e| panic!("decode PNG frame {}: {e}", path.display()));
    buf.truncate(frame.buffer_size());
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    (info.width, info.height, buf)
}

fn center_pixel(width: u32, height: u32, rgba: &[u8]) -> (u8, u8, u8, u8) {
    let cx = (width / 2) as usize;
    let cy = (height / 2) as usize;
    let stride = (width as usize) * 4;
    let i = cy * stride + cx * 4;
    (rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3])
}

// ── Test ──────────────────────────────────────────────────────────────

#[test]
fn v22_p4_21_react_1_command_palette_light_dark_center_pixel_differs() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        if let Err(e) = assert_painted_goldens(
            "p4_21/command_palette_light",
            (SURFACE_W as u32, SURFACE_H as u32),
            GoldenMode::LocalChange, /* text-bearing: raster differs per OS even under the bundled test font (Windows-port dev-05) */
            |p| paint_palette_under_theme(p, &Theme::light()),
        ) {
            panic!(
                "P4.21-fix1 #REACT-1: command_palette_light golden mismatch \
                 (re-run with UPDATE_GOLDENS=1 to regenerate): {e}"
            );
        }
        if let Err(e) = assert_painted_goldens(
            "p4_21/command_palette_dark",
            (SURFACE_W as u32, SURFACE_H as u32),
            GoldenMode::LocalChange,
            |p| paint_palette_under_theme(p, &Theme::dark()),
        ) {
            panic!(
                "P4.21-fix1 #REACT-1: command_palette_dark golden mismatch \
                 (re-run with UPDATE_GOLDENS=1 to regenerate): {e}"
            );
        }

        let light_path = golden_path("command_palette_light");
        let dark_path = golden_path("command_palette_dark");
        let (lw, lh, l_rgba) = read_png_rgba(&light_path);
        let (dw, dh, d_rgba) = read_png_rgba(&dark_path);
        assert_eq!(
            (lw, lh),
            (dw, dh),
            "light/dark golden dimensions must match"
        );

        // Sample center pixel. With a 600×400 PaletteBody clipped into
        // the 400×300 surface, (200, 150) sits inside the palette
        // background fill region (between the search row at top and
        // any result row glyph) — solid `ctx.app_theme().surface` either
        // way.
        let light_px = center_pixel(lw, lh, &l_rgba);
        let dark_px = center_pixel(dw, dh, &d_rgba);

        // light cascade surface = NEUTRAL_SURFACE_WHITE (#FFFFFF)
        // dark  cascade surface = NEUTRAL_SURFACE_DARK  (#2C2C2E)
        // Δ on every channel ≈ 211 — orders of magnitude above the
        // 2-LSB AA-noise tolerance.
        let diff = |a: u8, b: u8| (a as i32 - b as i32).abs();
        let max_channel_diff = diff(light_px.0, dark_px.0)
            .max(diff(light_px.1, dark_px.1))
            .max(diff(light_px.2, dark_px.2));
        assert!(
            max_channel_diff >= 2,
            "P4.21-fix1 #REACT-1: command_palette_light and \
             command_palette_dark center pixels must differ \
             (cascade-response witness via `ctx.app_theme().surface` fill). \
             Got light={light_px:?} dark={dark_px:?} \
             max_channel_diff={max_channel_diff}. Stashing the P4.21 \
             palette-paint cascade fix turns this RED."
        );
    });
}

// ─── P4.9.8 (v22ld-1) — rendered-pixel contrast, per theme ─────────────
//
// The existing `*_center_pixel_differs` arm above stays (D6). The arm
// below is ADDITIVE: it pins the selected-row label's rendered fg/bg
// legibility against the highlighted row.
//
// **What the open palette ACTUALLY paints (`command_palette.rs:503-637`).**
// `fill_rect(bounds, &ctx.app_theme().surface)` for the backdrop; the
// selected row (index 0 by default) gets a low-alpha theme-accent
// highlight (`theme.color @ alpha 32`); each row label is drawn at
// `fg = ctx.theme.color` (`command_palette.rs:528`). So the
// selected-row label is `theme.color` text over (`theme.surface` +
// faint accent wash) — black-on-white (#000 on #FFFFFF) in light,
// white-on-dark-surface (#FFF on #2C2C2E) in dark.
//
// Measured: ~7.3:1 (light) / ~9.6:1 (dark) — clears 4.5:1 in EACH theme.
// This is a GREEN ship-gate (the row text IS legible, unlike the
// destructive-red badge/toast family).
//
// AP#18 / load-bearing: revert the row-label color read
// (`command_palette.rs:528` `let fg = ctx.theme.color;`) to a hardcoded
// literal equal to the surface (e.g. `NEUTRAL_SURFACE_WHITE` — matching
// the light surface, so dark-mode text turns white-on-near-white-surface)
// → the dark-theme arm collapses below 4.5:1 / to a single cluster and
// fires RED. The `center_pixel_differs` SHA arm stays GREEN under that
// revert (the surfaces still differ light-vs-dark) — exactly the
// false-green this replaces.

// SEAM-TEST-TAXONOMY: cell=v22ld-1; kind=ship-gate; mechanism=CommandPalette open selected-row label rendered at ctx.theme.color over the themed surface meets WCAG AA (≥4.5:1) in EACH theme — rendered-pixel legibility, not a "pixels differ" proxy
#[test]
fn v22ld_command_palette_row_text_contrast_each_theme() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // Card `w3-03`: the selected row is the selection pair — white
                                                      // `on_selection` ink on the `selection` fill in both stock themes.
        for (theme_name, theme, fg_is_dark) in [
            ("light", Theme::light(), false),
            ("dark", Theme::dark(), false),
        ] {
            let mut surface = render_palette_under_theme(&theme);
            let png = contrast_probe::surface_to_png_bytes(&mut surface);

            // First result row (selected by default). Layout per
            // `command_palette.rs:461-588`:
            //   y0 = PALETTE_VERT_PAD(8) + SEARCH_ROW_HEIGHT(36)
            //        + SEARCH_RESULTS_GAP(4) = 48; row height 28.
            // Inset x to PALETTE_HORIZ_PAD(12) and sample the label band.
            let region = contrast_probe::region(12.0, 48.0, 200.0, 28.0);

            contrast_probe::assert_region_legible(
                &png,
                region,
                /*expected_fg_is_dark*/ fg_is_dark,
                /*min_fg_pixels*/ 20,
                &format!(
                    "CommandPalette {theme_name} theme — selected-row label \
                     (`on_selection`) over the `selection` fill"
                ),
            );
        }
    });
}
