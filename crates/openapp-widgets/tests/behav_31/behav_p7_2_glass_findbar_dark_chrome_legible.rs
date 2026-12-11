//! **Phase 7.2 — gap G6 council-repair unit B (F-C): DARK-MODE CHROME
//! LEGIBILITY.** The find bar's disclosure / nav-prev / nav-next / close
//! glyphs MUST stay legible against the glass backdrop slab in DARK mode.
//!
//! # The defect this witness pins (RED at HEAD, GREEN after the F-C tint fix)
//!
//! Card 06 replaced the themed backdrop fill with
//! `ctx.painter.glass_rrect(bar_rect, CORNER_RADIUS, &GlassParams::BAR)`.
//! `GlassParams::BAR.tint` is a FIXED LIGHT neutral (`0xF2F2F2` @ `0xB0`), so
//! on the never-engaged softbuffer/headless raster the op degrades to an
//! OPAQUE FROST cover = `0xF2F2F2` — a LIGHT slab, **in dark mode too**. But
//! the glyphs are theme-fg-derived: in dark mode `ctx.theme.color =
//! NEUTRAL_SURFACE_WHITE` (`0xFFFFFF`), so `glyph_color =
//! dimmed_text_color(...) ≈ white @ 50% alpha`. Light glyphs on a light slab
//! → invisible (the council MEASURED ~1.05:1, ZERO pixels differing from the
//! `242,242,242` frost by > 40 luminance inside the nav cluster).
//!
//! Pre-glass the slab was theme-DERIVED (dark in dark mode) so the light
//! glyphs were legible. The fix (F-C, orchestrator ruling R3): derive the
//! glass tint from the resolved theme SURFACE color (dark → dark slab) —
//! **no** `is_dark` predicate (the `is_dark_cascade` class was ERADICATED in
//! Phase 5.7); derive from the actual theme surface color, the house idiom.
//!
//! # What this asserts (the council's exact measurement)
//!
//! In the DARK-theme dump world, surface the real find bar over
//! high-frequency striped content via the production Cmd+F path, read the
//! runtime-painted framebuffer back, and inside the NAV CLUSTER window
//! (physical `x ∈ [712, 782)`, `y ∈ [22, 38)` — the NavPrev/NavNext/Close
//! cells for the 800×600 @1.0 fixture, see the geometry note below) assert:
//!
//!   1. a STROKE population exists: ≥ `MIN_STROKE_PX` pixels differ from the
//!      slab's dominant background luminance by ≥ `LUMA_DELTA_FLOOR` (40) —
//!      the chevron/×/disclosure strokes are visible against the slab; AND
//!   2. the max stroke↔slab CONTRAST RATIO in the window is ≥ `MIN_RATIO`
//!      (3.0) — a WCAG-style legibility floor on BOTH the delta and the ratio
//!      the council named.
//!
//! Band-aid resistance: reads REAL pixels off the runtime-painted framebuffer
//! (the `HeadlessHarness` raster seam, the softbuffer never-engaged shape the
//! live find bar uses), never op-presence / a return value / a flag. A frost
//! band-aid that merely re-tinted the glyphs light-on-light could not satisfy
//! clause 1 (no ≥40Δ population) without ALSO darkening the slab or the
//! glyphs; the only in-character fix is the theme-derived dark slab.
//!
//! # Geometry (mirrors `find_bar.rs`, verified)
//!
//! For an 800×600 viewport @ scale 1.0: `bar_rect` origin `(800-400-12, 12) =
//! (388, 12)`, size `400×36`. The find-mode cluster (`compute_findmode_
//! cluster_rect`) is right-anchored: `cluster_right = 388+400-BAR_PAD(4) =
//! 784`, `cluster_width = FINDMODE_CLUSTER_COUNT(3) *
//! FINDMODE_CLUSTER_BTN_WIDTH(24) = 72`, `cluster_left = 712`. NavPrev
//! `[712,736)`, NavNext `[736,760)`, Close `[760,784)`; each cell y
//! `12 + (36-24)/2 = 18 .. 42`. The chevron/× glyph strokes are drawn centered
//! at `nav_cy = 12 + 36/2 = 30`. The council window `x [712,782) y [22,38)`
//! tightly brackets the three glyphs and stays inside the slab (clear of the
//! CORNER_RADIUS=10 rounded pill corners at the far right).
//!
//! # The mutation that flips this RED (AP#18 revert-replay)
//!
//! Revert the F-C tint derivation — make the themed backdrop use the FIXED
//! `&GlassParams::BAR` again (light `0xF2F2F2` frost) instead of the
//! theme-surface-derived tint. Then in dark mode the slab is light `0xF2F2F2`,
//! the theme-fg glyphs are near-white, no pixel differs by ≥40 luminance, and
//! clause 1 fires RED (the exact council measurement). Restoring the
//! theme-derived tint re-GREENs it.
//!
//! Registry: docs/build/phase7.2-glass/INDEX.md (gap G6, council-repair F-C).

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use std::sync::Once;

use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, Key, Modifiers, WindowConfig, WindowId};
use openapp_style::platform_bridge::{force_system_theme_for_test, ForceSystemThemeGuard};
use openapp_style::Theme;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Fixture geometry (mirrors `find_bar.rs::compute_bar_rect`, verified) ─────
const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

// The NAV CLUSTER window — the council's exact measurement rect. NavPrev
// [712,736) NavNext [736,760) Close [760,784); glyphs centered at y=30. We
// bracket x [712,782) (a hair short of 784 to stay clear of the pill's rounded
// right edge / close-cell AA) and y [22,38).
const CLUSTER_X0: u32 = 712;
const CLUSTER_X1: u32 = 782;
const CLUSTER_Y0: u32 = 22;
const CLUSTER_Y1: u32 = 38;

// Legibility floors (the council's named thresholds).
const LUMA_DELTA_FLOOR: f64 = 40.0;
const MIN_RATIO: f64 = 3.0;
// The three glyphs (disclosure lives left of the cluster; here NavPrev ⌃ /
// NavNext ⌄ / Close ×) each contribute several stroke pixels. A legible cluster
// shows dozens; a single AA speck must NOT green it. Floor well above noise.
const MIN_STROKE_PX: usize = 20;

// ── High-frequency content leaf (mirror of the pixel-dump gate) ──────────────
struct StripedContent;

impl Renderable for StripedContent {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let black = Paint::Solid(Color::rgba(0x00, 0x00, 0x00, 0xFF));
        let white = Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF));
        let stripe_h = 2.0_f32;
        let mut y = bounds.origin.y;
        let mut idx = 0u32;
        while y < bounds.origin.y + bounds.size.height {
            let h = stripe_h.min(bounds.origin.y + bounds.size.height - y);
            let paint = if idx % 2 == 0 { &black } else { &white };
            ctx.painter.fill_rect(
                openapp_geo::space::Rect::new(bounds.origin.x, y, bounds.size.width, h),
                paint,
            );
            y += stripe_h;
            idx += 1;
        }
    }
}

impl Widget for StripedContent {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(VIEWPORT))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "StripedContent"
    }
}

// ── Fixture wiring ──────────────────────────────────────────────────────────

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn mount_striped(theme: Theme) -> (HeadlessHarness<WidgetApp>, ForceSystemThemeGuard) {
    install_defaults();
    let theme_guard = force_system_theme_for_test(theme);

    let mut app = WidgetApp::new(|| WidgetApp::root(StripedContent))
        .with_find_bar(openapp_widgets::find_bar_surface);
    let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
    let cfg = WindowConfig::default().title("p7-2-glass-findbar-dark-chrome-legible");
    app.window_created(WindowId::MAIN, &cfg, &main_handle);

    let harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEWPORT;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    (harness, theme_guard)
}

/// The simple 0..255 average the council quoted ("luminance delta"): (R+G+B)/3.
fn avg_luma(r: u8, g: u8, b: u8) -> f64 {
    (f64::from(r) + f64::from(g) + f64::from(b)) / 3.0
}

fn run_dark_chrome_legibility_gate() {
    let (mut harness, _guard) = mount_striped(Theme::dark());

    // Surface the find bar via the canonical Cmd+F production path.
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    let _ = harness.dispatch_event(&{
        openapp_platform::input_recipe::KeyDown {
            key: Key::Character("f".to_string()),
            modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
            repeat: false,
        }
        .build()
    });
    let surfaced = harness
        .app()
        .runtime(WindowId::MAIN)
        .and_then(|rt| rt.find_bar_content_bounds_for_test())
        .is_some();
    assert!(
        surfaced,
        "[F-C] PRECONDITION: Cmd+F must surface the find bar so the dark-chrome \
         legibility gate exercises the real overlay."
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    // Dump for the mandated human LOOK, then read the framebuffer back.
    let dump_path = openapp_platform::headless::dump_dir("p7_2_glass_findbar")
        .join("p7_2_glass_findbar_dark_chrome_legible.png");
    openapp_widgets_testkit::dump(
        &mut harness,
        "p7_2_glass_findbar/p7_2_glass_findbar_dark_chrome_legible",
    )
    .expect("scenario dump");

    let (w, h) = harness.physical_size();
    let fb = harness.framebuffer_rgba();
    assert!(
        CLUSTER_X1 <= w && CLUSTER_Y1 <= h,
        "[F-C] fixture geometry drifted: cluster window ({CLUSTER_X0}..{CLUSTER_X1}, \
         {CLUSTER_Y0}..{CLUSTER_Y1}) must fit inside the {w}×{h} framebuffer."
    );

    let row = (w as usize) * 4;
    let px = |x: u32, y: u32| -> (u8, u8, u8) {
        let o = (y as usize) * row + (x as usize) * 4;
        (fb[o], fb[o + 1], fb[o + 2])
    };

    // Slab background luminance = the DOMINANT (most-common) avg-luma bucket in
    // the window — the frost/slab fills the vast majority of the cluster area;
    // the thin glyph strokes are the minority. Bucket to the nearest 8 so AA
    // gradients around the modal fill still count toward the mode.
    let mut hist = std::collections::HashMap::<i64, usize>::new();
    for y in CLUSTER_Y0..CLUSTER_Y1 {
        for x in CLUSTER_X0..CLUSTER_X1 {
            let (r, g, b) = px(x, y);
            let bucket = (avg_luma(r, g, b) / 8.0).round() as i64;
            *hist.entry(bucket).or_insert(0) += 1;
        }
    }
    let slab_bucket = *hist
        .iter()
        .max_by_key(|(_, n)| **n)
        .map(|(b, _)| b)
        .expect("cluster window is non-empty");
    let slab_luma = (slab_bucket as f64) * 8.0;
    let (sx, sy) = {
        // A representative slab pixel (first pixel whose bucket == the mode) for
        // the relative-luminance contrast computation.
        let mut found = None;
        'outer: for y in CLUSTER_Y0..CLUSTER_Y1 {
            for x in CLUSTER_X0..CLUSTER_X1 {
                let (r, g, b) = px(x, y);
                if ((avg_luma(r, g, b) / 8.0).round() as i64) == slab_bucket {
                    found = Some((x, y));
                    break 'outer;
                }
            }
        }
        found.expect("modal slab pixel must exist")
    };
    let (slr, slg, slb) = px(sx, sy);
    let slab = Color::rgb(slr, slg, slb);

    // Count stroke pixels (avg-luma ≥ 40 away from the slab) + track the max
    // WCAG contrast ratio any stroke pixel achieves against the slab.
    let mut stroke_px = 0usize;
    let mut max_ratio = 1.0_f64;
    for y in CLUSTER_Y0..CLUSTER_Y1 {
        for x in CLUSTER_X0..CLUSTER_X1 {
            let (r, g, b) = px(x, y);
            let delta = (avg_luma(r, g, b) - slab_luma).abs();
            if delta >= LUMA_DELTA_FLOOR {
                stroke_px += 1;
                let ratio = Color::rgb(r, g, b).contrast_against(slab);
                if ratio > max_ratio {
                    max_ratio = ratio;
                }
            }
        }
    }

    // Clause 1 — a stroke population exists (the council's ≥40Δ measurement).
    assert!(
        stroke_px >= MIN_STROKE_PX,
        "[F-C] DARK-MODE CHROME ILLEGIBLE: only {stroke_px} pixels in the nav \
         cluster window (x {CLUSTER_X0}..{CLUSTER_X1}, y {CLUSTER_Y0}..{CLUSTER_Y1}) \
         differ from the slab luma {slab_luma:.0} by ≥{LUMA_DELTA_FLOOR:.0} — \
         need ≥{MIN_STROKE_PX}. The disclosure/nav/close glyphs are invisible \
         against the FIXED-light glass frost slab. AP#18: the tint must be \
         theme-SURFACE-derived (dark slab in dark mode), not fixed \
         GlassParams::BAR. Frame dump: {}",
        dump_path.display()
    );

    // Clause 2 — WCAG legibility ratio floor.
    assert!(
        max_ratio >= MIN_RATIO,
        "[F-C] DARK-MODE CHROME below the {MIN_RATIO:.1}:1 legibility floor: the \
         strongest stroke↔slab contrast in the nav cluster is only \
         {max_ratio:.2}:1 (slab luma {slab_luma:.0}). The glyphs are not \
         legible against the slab. AP#18: theme-surface-derived tint. \
         Frame dump: {}",
        dump_path.display()
    );
}

// SEAM-TEST-TAXONOMY: cell=G6 × L5; kind=behavioral-red (council-repair F-C); mechanism=dark-mode find-bar nav-cluster chrome legibility on the headless raster seam — ≥40 luma-delta stroke population + ≥3:1 WCAG ratio inside the nav cluster window; SEAM-WITNESS-REVERT=revert-F-C-theme-derived-tint-to-fixed-GlassParams-BAR
#[test]
fn f_c_findbar_dark_chrome_is_legible() {
    common::on_main(run_dark_chrome_legibility_gate);
}
