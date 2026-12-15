//! INTENTIONAL COVERAGE SEAM — phase7.2-glass gap **G6** (FindBar glass
//! adoption; the maker/verifier/council FRAME-DUMP-AND-LOOK gate,
//! operationalized on the headless raster seam).
//!
//! **This witness is GREEN today and MUST STAY GREEN after G6 lands.** It is
//! *coverage-shaped* (`is_red = false`) — it does NOT prove a missing behavior
//! and it does NOT try to prove blur QUALITY on the headless raster. A clean
//! behavioral RED for BLUR QUALITY before the full G1/G2/G4 overlay-split stack
//! lands is brittle (an opaque slab trivially reduces under-bar variance to
//! ~zero, so "variance reduced" is TRUE even for the round-7 opaque-gradient
//! fake, and the true glass backdrop-sample+blur only materializes once
//! G1/G2's overlay-phase split feeds a fresh composite to G4's `glass_rrect`).
//! So this gate is deliberately weak-but-mutation-resistant: it pins that the
//! **frame-dump-and-LOOK seam EXISTS and is exercisable end-to-end** —
//!
//!   1. the surfaced find bar renders over HIGH-FREQUENCY content through the
//!      `HeadlessHarness` raster seam (`WidgetApp` → `Runtime::paint` → Skia
//!      surface; `crates/openapp-platform/src/headless.rs` `framebuffer_rgba` /
//!      `pixel_at` readback; the headless mirror of the Metal `is_test_mode`
//!      raster at `crates/openapp-paint/src/skia/metal_painter.rs`),
//!   2. the framebuffer is dumped to the frame-dump PNG path
//!      (`HeadlessHarness::dump_png` @ `headless.rs:947`) — the artefact the
//!      MANDATED human LOOK (feedback_ui_verify_via_framedump) reads, both
//!      modes, plus the live-Mac ⌘F-over-scrolling-content smoke, and
//!   3. the **under-bar local pixel variance vs the same content OUTSIDE the
//!      bar is COMPUTABLE and reduced** — the numeric quantity the blur gate is
//!      built on. We assert the seam produces the number and that it is
//!      reduced-not-increased; we do NOT assert a blur-magnitude threshold
//!      (that is dump/live-gate territory per the G4/G7 witness notes).
//!
//! Band-aid resistance: this reads REAL pixels off the runtime-painted
//! framebuffer, never op-presence / a return value / a flag.
//!
//! # Production mechanism it greens on / stays green through
//!
//! The G1/G2 overlay-phase split feeds a fresh composite to G4's `glass_rrect`
//! blur, consumed by G6 (replacing the `vertical_glass` opaque backdrop fill at
//! `crates/openapp-widgets/src/find_bar.rs` ~:2006-2015 with
//! `ctx.painter.glass_rrect(bar_rect, CORNER_RADIUS, &GlassParams::BAR)`, the
//! hairline stroke + inset field/button/chevron chrome kept on top, the
//! frost/opaque fallback kept on the non-overlay-phase branch). The
//! variance-reduction quantity only becomes a *blur* observable once a real
//! backdrop sample+blur runs; until then it is satisfied by the current opaque
//! cover — which is exactly why this is a coverage seam, not a RED.
//!
//! # The mutation that flips this RED (AP#18 revert-replay — coverage seam)
//!
//! Remove the find bar's backdrop cover — i.e. make the surfaced bar paint NO
//! opaque/glass backdrop over its rect (delete the `vertical_glass` /
//! future `glass_rrect` backdrop fill at `find_bar.rs` ~:2006-2015, leaving
//! only the query text + button chrome floating directly on content). Then the
//! under-bar band is dominated by the SAME high-frequency stripes as outside,
//! so (a) `bar_band_differs_from_content` FAILS (the band no longer differs
//! from the raw content) AND (b) `under_bar_variance <= outside_variance` FAILS
//! (the under-bar variance no longer drops). Restoring the backdrop cover
//! re-GREENs it. This is band-aid-immune: it is computed from the real
//! runtime-painted framebuffer, not from the op stream.
//!
//! Equivalently, once G6 lands: reverting the `glass_rrect` backdrop back to a
//! no-op (no cover of any kind) re-REDs this via the same two assertions.
//!
//! DO-NOT delete this test. DO-NOT add `#[ignore]`. DO-NOT weaken/invert its
//! assertions. It is the executable form of the G6 frame-dump-and-LOOK gate on
//! the headless raster and MUST stay GREEN before AND after G6.
//!
//! Registry: docs/build/phase7.2-glass/INDEX.md (RED-test registry, gap G6).

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;
#[allow(unused_imports)]
use openapp_widgets_testkit::runtime_probe;

use std::sync::Once;

use openapp_geo::{Rect, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, Key, Modifiers, WindowConfig, WindowId};
use openapp_style::platform_bridge::{force_system_theme_for_test, ForceSystemThemeGuard};
use openapp_style::Theme;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Fixture geometry (mirrors `find_bar.rs::compute_bar_rect`) ──────────────
//
// BAR_WIDTH=400, MARGIN=12, BAR_HEIGHT=36 (find_bar.rs:834/1002/839). For an
// 800×600 viewport the anchored bar rect is origin (800-400-12, 12) = (388, 12),
// size 400×36. `scale_factor = 1.0` so physical == logical pixels.
const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};
const BAR_WIDTH: f32 = 400.0;
const BAR_HEIGHT: f32 = 36.0;
const MARGIN: f32 = 12.0;

fn bar_rect() -> Rect {
    openapp_geo::space::Rect::new(
        VIEWPORT.width - BAR_WIDTH - MARGIN,
        MARGIN,
        BAR_WIDTH,
        BAR_HEIGHT,
    )
}

// ── High-frequency content leaf ─────────────────────────────────────────────
//
// A full-viewport leaf that paints many 2px-tall alternating black/white
// horizontal stripes across the ENTIRE window. This guarantees a high LOCAL
// pixel variance everywhere the content shows through — including the top-right
// band the find bar anchors over — so "the bar's backdrop cover reduces the
// under-bar local variance vs the same content sampled outside the bar" is a
// real, computable observable. (A single TextField would leave most of the bar
// band as flat background, giving a degenerate near-zero content variance that
// no cover could measurably reduce.)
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
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: VIEWPORT.width,
            height: VIEWPORT.height,
        }))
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

/// Mount the striped-content root through the production `WidgetApp` →
/// `HeadlessHarness` raster seam under `theme`. Holds the forced-theme guard
/// for the returned harness's lifetime (returned in the tuple so the caller
/// keeps it alive). Mirrors `runtime_probe::RuntimeProbe::mount` but keeps a
/// bespoke harness so the caller can dispatch Cmd+F + call `dump_png`.
fn mount_striped(theme: Theme) -> (HeadlessHarness<WidgetApp>, ForceSystemThemeGuard) {
    install_defaults();
    let theme_guard = force_system_theme_for_test(theme);

    let mut app = WidgetApp::new(|| WidgetApp::root(StripedContent))
        .with_find_bar(openapp_widgets::find_bar_surface);
    let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
    let cfg = WindowConfig::default().title("p7-2-glass-findbar-pixel-dump-gate");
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

/// Sample the mean per-pixel luminance-ish value (R+G+B average) over a
/// physical rect from a row-major RGBA8 framebuffer.
fn region_mean(rgba: &[u8], (w, _h): (u32, u32), rect: (u32, u32, u32, u32)) -> f64 {
    let (x0, y0, x1, y1) = rect;
    let row = (w as usize) * 4;
    let mut sum = 0.0_f64;
    let mut n = 0.0_f64;
    for y in y0..y1 {
        for x in x0..x1 {
            let o = (y as usize) * row + (x as usize) * 4;
            let v = (rgba[o] as f64 + rgba[o + 1] as f64 + rgba[o + 2] as f64) / 3.0;
            sum += v;
            n += 1.0;
        }
    }
    if n == 0.0 {
        0.0
    } else {
        sum / n
    }
}

/// Population variance of the per-pixel (R+G+B)/3 value over a physical rect.
/// This is the LOCAL pixel variance the blur gate is built on: raw stripes
/// swing between ~0 and ~255 (high variance); a solid/glass backdrop cover
/// (and, once G4 lands, a real blur of the backdrop) flattens the band toward
/// a uniform tint (low variance).
fn region_variance(rgba: &[u8], size: (u32, u32), rect: (u32, u32, u32, u32)) -> f64 {
    let mean = region_mean(rgba, size, rect);
    let (w, _h) = size;
    let (x0, y0, x1, y1) = rect;
    let row = (w as usize) * 4;
    let mut sum_sq = 0.0_f64;
    let mut n = 0.0_f64;
    for y in y0..y1 {
        for x in x0..x1 {
            let o = (y as usize) * row + (x as usize) * 4;
            let v = (rgba[o] as f64 + rgba[o + 1] as f64 + rgba[o + 2] as f64) / 3.0;
            let d = v - mean;
            sum_sq += d * d;
            n += 1.0;
        }
    }
    if n == 0.0 {
        0.0
    } else {
        sum_sq / n
    }
}

/// The physical rect INSIDE the anchored bar, inset by a few px so the sample
/// avoids the pill's anti-aliased edge stroke.
fn under_bar_probe_rect() -> (u32, u32, u32, u32) {
    let b = bar_rect();
    let inset = 6.0_f32;
    (
        (b.origin.x + inset) as u32,
        (b.origin.y + inset) as u32,
        (b.origin.x + b.size.width - inset) as u32,
        (b.origin.y + b.size.height - inset) as u32,
    )
}

/// A reference rect of the SAME striped content OUTSIDE the bar: the SAME
/// y-band as the bar, on the LEFT half of the window (x well left of the bar's
/// left edge at 388), where the bar never reaches. Same height as the under-bar
/// probe so the two variances are directly comparable.
fn outside_content_probe_rect() -> (u32, u32, u32, u32) {
    let b = bar_rect();
    let inset = 6.0_f32;
    let width = b.size.width - 2.0 * inset;
    let x0 = 20.0_f32;
    (
        x0 as u32,
        (b.origin.y + inset) as u32,
        (x0 + width) as u32,
        (b.origin.y + b.size.height - inset) as u32,
    )
}

/// Drive the G6 frame-dump-and-LOOK seam for a single theme: mount striped
/// content, surface the bar via the real Cmd+F path, paint through the raster
/// seam, dump the PNG to the frame-dump path, and assert the seam produces a
/// non-empty bar band + a computable, reduced under-bar variance.
fn run_gate(theme: Theme, dump_name: &str) {
    let (mut harness, _guard) = mount_striped(theme);

    // ── Baseline frame: content ONLY (bar not yet surfaced). This captures the
    //    raw high-frequency content variance in the region the bar will cover,
    //    so the reduction is measured against the genuine content — not merely
    //    against the left-region reference.
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    let size = harness.physical_size();
    let content_fb = harness.framebuffer_rgba();
    let content_variance = region_variance(&content_fb, size, under_bar_probe_rect());
    assert!(
        content_variance > 100.0,
        "[G6 gate] PRECONDITION: the raw striped content under the bar region \
         must have HIGH local pixel variance (alternating black/white stripes) \
         so a backdrop cover measurably reduces it. Got content_variance=\
         {content_variance:.1} (need > 100). If low, the StripedContent leaf \
         did not paint through the raster seam."
    );

    // ── Surface the find bar via the canonical Cmd+F production path, then
    //    paint the overlay frame.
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
        "[G6 gate] PRECONDITION: Cmd+F must surface the find bar (production \
         surface path) so the frame-dump gate exercises the real overlay. If \
         false, the findable registry factory was not installed or the Cmd+F \
         route did not reach the runtime."
    );
    // Two ticks: settle the surface-frame side effects, then paint the bar.
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    // ── Dump the framebuffer to the frame-dump path — the artefact the MANDATED
    //    human LOOK reads (both modes + the live-Mac scroll-under-glass smoke).
    let dump_path = openapp_platform::headless::dump_dir("p7_2_glass_findbar").join(dump_name);
    openapp_widgets_testkit::dump(
        &mut harness,
        &format!("p7_2_glass_findbar/{}", dump_name.trim_end_matches(".png")),
    )
    .expect("scenario dump");

    // ── Read the overlay framebuffer back.
    let overlay_fb = harness.framebuffer_rgba();
    let overlay_size = harness.physical_size();

    // (a) The bar band is NON-EMPTY (the bar actually painted a backdrop cover):
    //     the under-bar band must DIFFER from the raw striped content it
    //     replaced. Compared by mean value — a cover of any kind (opaque today,
    //     glass tomorrow) shifts the band's mean away from the ~127 gray of the
    //     50/50 stripes toward the cover tint.
    let content_mean = region_mean(&content_fb, size, under_bar_probe_rect());
    let overlay_mean = region_mean(&overlay_fb, overlay_size, under_bar_probe_rect());
    let bar_band_differs_from_content = (overlay_mean - content_mean).abs() > 4.0;
    assert!(
        bar_band_differs_from_content,
        "[G6 gate] (a) the surfaced bar's under-bar band must DIFFER from the \
         raw striped content it covers — the bar painted a backdrop cover. \
         content_mean={content_mean:.1} overlay_mean={overlay_mean:.1} \
         (need |Δ| > 4). AP#18 mutation: remove the find bar's backdrop fill \
         (find_bar.rs ~:2006-2015 vertical_glass / future glass_rrect) → the \
         band shows the raw stripes → this fires RED. Frame dump: {}",
        dump_path.display()
    );

    // (b) The under-bar local variance is COMPUTABLE and REDUCED vs the same
    //     content sampled OUTSIDE the bar (left region, same y-band). This is
    //     the numeric quantity the blur gate is built on. We assert reduction,
    //     NOT a blur-magnitude threshold (blur QUALITY is dump/live-gate
    //     territory per G4/G7).
    let under_bar_variance = region_variance(&overlay_fb, overlay_size, under_bar_probe_rect());
    let outside_variance = region_variance(&overlay_fb, overlay_size, outside_content_probe_rect());
    // The outside region must still be raw high-frequency content (the bar does
    // not reach it) — a sanity anchor that keeps the comparison meaningful.
    assert!(
        outside_variance > 100.0,
        "[G6 gate] the OUTSIDE reference region must still be raw high-frequency \
         content (the bar does not reach the left region) — outside_variance=\
         {outside_variance:.1} (need > 100). If low, the outside probe rect \
         drifted onto covered pixels. Frame dump: {}",
        dump_path.display()
    );
    assert!(
        under_bar_variance <= outside_variance,
        "[G6 gate] (b) the under-bar local pixel variance must be REDUCED vs the \
         same content OUTSIDE the bar (the backdrop cover / glass blur flattens \
         the band) — under_bar_variance={under_bar_variance:.1} \
         outside_variance={outside_variance:.1} (need under_bar <= outside). \
         This is the COMPUTABLE variance-reduction the blur gate is built on; \
         the mandated human LOOK judges blur QUALITY on the dump. AP#18 \
         mutation: remove the backdrop cover → the under-bar band is the raw \
         stripes → under_bar_variance ≈ outside_variance (no reduction) → this \
         fires RED. Frame dump: {}",
        dump_path.display()
    );
}

// ── The gate (both modes — VISUAL-FIRST acceptance is dual-mode). ────────────

// SEAM-TEST-TAXONOMY: cell=G6 × L5; kind=coverage-seam; mechanism=FindBar frame-dump-and-LOOK gate on the headless raster seam (light mode) — bar band non-empty + computable under-bar variance reduction; SEAM-WITNESS-REVERT=remove-find_bar-backdrop-cover
#[test]
fn g6_findbar_glass_frame_dump_gate_light() {
    common::on_main(|| {
        run_gate(
            Theme::light(),
            "p7_2_glass_findbar_pixel_dump_gate_light.png",
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=G6 × L5; kind=coverage-seam; mechanism=FindBar frame-dump-and-LOOK gate on the headless raster seam (dark mode) — bar band non-empty + computable under-bar variance reduction; SEAM-WITNESS-REVERT=remove-find_bar-backdrop-cover
#[test]
fn g6_findbar_glass_frame_dump_gate_dark() {
    common::on_main(|| {
        run_gate(Theme::dark(), "p7_2_glass_findbar_pixel_dump_gate_dark.png");
    });
}
