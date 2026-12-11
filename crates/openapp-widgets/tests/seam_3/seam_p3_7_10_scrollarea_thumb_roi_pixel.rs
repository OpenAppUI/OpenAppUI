//! **P3.7.10 — ScrollArea × Paint Matrix-1 closure (T4).**
//!
//! Audit Matrix-1 cell `ScrollArea × Paint` was `◐ 1 [52]` pre-Phase-3.7
//! (per audit footnote [52]: "Scroll thumb/track paints are
//! `SCROLLBAR_*_ALPHA` consts (`crates/openapp-widgets/src/scroll.rs
//! :493,498`) — no pixel-level test pins them in either theme"). The
//! P3.7.10 closure (per
//! `docs/build/phase3.7/p3-7-10-scrollarea-avatar-image-text-findbar-matrix1-closure.md`
//! §Cell sub-axis row 2 + Pitfall 2) lifts it to `✓` via this
//! consumer of the Wave-B1 ROI harness at `crates/openapp-paint/src/
//! test_support/region_diff.rs` (landed f2019cc).
//!
//! # ROI region declaration
//!
//! The runtime-generated `.regions.toml` (built inline below; mirrors
//! Wave B1 self-test fixture pattern at `region_diff.rs` mod tests)
//! pins the scrollbar thumb region to:
//!
//!   expected_mean ≈ (127, 127, 127, 255)  — the thumb ink
//!                                            (`defaults::scroll_thumb`:
//!                                            black at 0x78 under the
//!                                            stock light app theme) over
//!                                            the track (black at 0x0F)
//!                                            over opaque white
//!   mean_tolerance = 16.0                 — absorbs Skia premul-blend
//!                                            rounding
//!   std_tolerance  = 6.0                  — thumb is uniform-ish (low std)
//!
//! Math: `track = 255 * (1 - 15/255) = 240`, then
//! `thumb = 240 * (1 - 0x78/255) ≈ 127` (rule-stragglers; the retired
//! black-at-0.4 thumb measured ≈ 144 the same way).
//!
//! # AP#18 load-bearing analysis
//!
//! Point `defaults::scroll_thumb` at a different ink (e.g., bright red) or
//! change `SCROLL_THUMB_ALPHA` → mean shifts outside the band → harness
//! writes `.diff.png` + returns Err(Diff) → test flips RED.

#![forbid(unsafe_code)]

use std::fs;
use std::num::NonZeroU64;
use std::path::PathBuf;

use openapp_geo::Size;
use openapp_paint::test_support::drain_test_painter;
use openapp_paint::test_support::region_diff::assert_regions_match;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::scroll_area;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: i32 = 200;
const SURFACE_H: i32 = 100;

struct LargeChild;

impl Renderable for LargeChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(255, 255, 255, 255)));
    }
}

impl Widget for LargeChild {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: SURFACE_W as f32,
            height: 1000.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "LargeChild"
    }
}

/// Per-test temp directory mirroring the Wave-B1 self-test pattern
/// at `region_diff.rs::tests::test_dir`.
fn test_dir() -> PathBuf {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let dir = manifest_dir
        .join("target")
        .join("p3_7_10_scrollarea_thumb_roi");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn render_scroll_area_to_png(out_path: &std::path::Path) {
    // hscroll-D1 (§3.9) arena-path migration: drive the REAL runtime
    // layout + paint (the registered ScrollArea content is painted by the
    // arena recursion; the scrollbar overlay by the widget body). A freshly
    // built ScrollArea seeds `scrollbar_visible_until = now + 2s`, so the
    // overlay is visible without an explicit re-arm.
    let viewport = Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    };
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x00D1_7041).unwrap()));
    let area = runtime.scope_run(|| scroll_area(LargeChild));
    let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    runtime.set_root(scroll_id);
    runtime.layout(viewport);
    runtime.paint(&mut painter);
    let mut surface = drain_test_painter(painter).expect("test surface");
    // Snapshot to PNG.
    let snapshot = surface.image_snapshot();
    let data = snapshot
        .encode(None, skia_safe::EncodedImageFormat::PNG, 100)
        .expect("encode png");
    fs::write(out_path, data.as_bytes()).expect("write PNG");
}

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=ScrollArea thumb region declared in inline .regions.toml passes assert_regions_match against the painted frame — pins defaults::scroll_thumb (SCROLL_THUMB_ALPHA) via Wave-B1 ROI harness
#[test]
fn scroll_area_thumb_region_passes_roi_band_against_the_scroll_thumb_role() {
    on_main(|| {
        let dir = test_dir();
        let captured = dir.join("scroll_thumb_captured.png");
        let golden = dir.join("scroll_thumb_golden.png");
        let toml = dir.join("scroll_thumb.regions.toml");

        // Render twice — the captured frame and the golden frame are
        // identical (the ScrollArea's thumb paint is deterministic for
        // a fixed content+viewport configuration). The harness contract
        // is "captured matches golden DIMENSIONS + per-region TOML
        // tolerance bands"; the TOML values are the authoritative
        // design-intent. We render to both files to give the harness a
        // dimension-matched cross-check.
        render_scroll_area_to_png(&captured);
        render_scroll_area_to_png(&golden);

        // Declare the thumb region. With content=1000, viewport=100,
        // offset=0:
        //   - SCROLLBAR_WIDTH = 12 → x_range = [188, 200]
        //   - Thumb height ≈ (viewport^2 / content) = 10,
        //     clamped to SCROLLBAR_THUMB_MIN_HEIGHT = 24
        //   - Thumb top at y=0 (offset 0)
        //
        // Sample inside the thumb body (avoiding the 6px rounded ends):
        //   x ∈ [190, 198], y ∈ [4, 20] — 8×16 px region.
        //
        // Expected mean per channel (the thumb — black at 0x78 — over the
        // track — black at 0x0F — over white):
        //   r = g = b ≈ 255 * (1 - 15/255) * (1 - 0x78/255) ≈ 127
        let toml_text = r#"
version = 1

[[region]]
name = "scrollbar_thumb"
x = 190
y = 4
width = 8
height = 16
expected_r = 127
expected_g = 127
expected_b = 127
expected_a = 255
mean_tolerance = 16.0
std_tolerance = 6.0
"#;
        fs::write(&toml, toml_text).expect("write TOML");

        // Consume the Wave-B1 ROI harness — the load-bearing call.
        let result = assert_regions_match(&captured, &golden, &toml);
        result.expect(
            "P3.7.10 — ScrollArea thumb region must pass the ROI tolerance band \
             pinned against defaults::scroll_thumb (SCROLL_THUMB_ALPHA). \
             Change the thumb ink or SCROLL_THUMB_ALPHA \
             → this assertion flips RED (AP#18 load-bearing property).",
        );
    });
}
