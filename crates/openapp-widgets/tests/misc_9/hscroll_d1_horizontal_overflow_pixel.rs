//! **hscroll-D1 acceptance witness — HORIZONTAL-OVERFLOW PIXEL (the
//! headline).**
//!
//! RED-FIRST real-framebuffer witness for the reshaped-D1 §3.9 paint path.
//! A `ScrollArea` wraps content WIDER than the viewport; after a horizontal
//! scroll, the content's ink is displaced LEFT by `offset.x` and clipped at
//! the RIGHT viewport edge. Proves `offset.x` now has range AND the arena
//! paint path translates X (and clips to the viewport).
//!
//! # Fixture
//!
//! Content is `BandLeaf`: an intrinsically-wide leaf (natural width 900,
//! taller-than-tall is irrelevant — height == viewport height) that paints
//! three solid VERTICAL color bands at FIXED content x-coordinates:
//!   - LEFT  band  RED   at content x ∈ [0, 300)
//!   - MID   band  GREEN at content x ∈ [300, 600)
//!   - RIGHT band  BLUE  at content x ∈ [600, 900)
//! Viewport is 300×200. `paint` fills the leaf's whole bounds white first,
//! then stamps the three bands relative to `bounds.origin.x` (the content
//! origin the arena recursion hands it), so band positions are anchored to
//! the content's painted origin (which the X translate shifts).
//!
//! # The probes (generous thresholds, AA-proof)
//!
//! After `Runtime::layout` + a warmup paint (commits content_size so max_x >
//! 0), we `scroll_to(Point { x: 300, y: 0 })` and paint into a FRESH white
//! surface. The expected viewport content is then:
//!   - viewport x ∈ [0, 300) shows content x ∈ [300, 600) → GREEN (the MID
//!     band scrolled to the left edge).
//! Probes:
//!   - P_left  (viewport 40, 100) must be GREEN — the MID band moved left by
//!     offset.x = 300.
//!   - P_clip  (viewport 280, 100) must be GREEN too (still inside the MID
//!     band, since the band is 300 wide and now spans the whole 300px
//!     viewport) — and must NOT be RED (the LEFT/red band scrolled fully out
//!     the left) and NOT outside-viewport ink.
//! We also pin the clip: a probe at a pixel the content cannot reach after
//! the shift — there is none horizontally here since GREEN fills the
//! viewport — so the clip is pinned by the partner CLIP witness; THIS file's
//! clip leg is "no RED leaks into the viewport from the scrolled-out LEFT
//! band".
//!
//! # What this witness pins vs. the LAYOUT-RANGE witness
//!
//! This is a PAINT-PATH witness. To isolate the paint mechanism it uses a
//! leaf that reports a fixed wide natural extent (`BandLeaf` overflows the
//! viewport regardless of the cross-axis pin), so `offset.x` HAS range even
//! at HEAD and `scroll_to(x=300)` lands. The layout-level X-range unblock
//! (the cross-axis-pin retirement) is pinned separately + behaviorally by
//! `hscroll_d1_layout_range`. Here the only variable is whether the ARENA
//! paint path translates + clips the content.
//!
//! # Why RED at the pre-change HEAD (right reason)
//!
//! At HEAD the registered content child is painted by the runtime's
//! `paint_subtree` recursion (the ScrollArea's own paint body no-ops for a
//! registered child — brief ground truth #5), and that recursion applies NO
//! clip and NO `(−offset)` translate (the bare child loop, runtime.rs ~8519;
//! the content subtree is anchored offset-free at the viewport top-left,
//! shadow.rs ~2009-2024). So even with `offset.x == 300` the bands paint
//! UN-shifted: viewport x ∈ [0,300) shows content x ∈ [0,300) → RED. P_left
//! reads RED, not GREEN → RED witness. It GREENS only when `paint_subtree`
//! wraps the child recursion in `save → clip_rect(viewport) →
//! translate(−offset) → recurse → restore` (read via the new
//! `Widget::scroll_offset` reader).
//!
//! Run (single named target only):
//! ```text
//! CARGO_TARGET_DIR=/tmp/openapp-tgt-hscroll \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test hscroll_d1_horizontal_overflow_pixel
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VP_W: i32 = 300;
const VP_H: i32 = 200;
const VIEWPORT: Size = Size {
    width: VP_W as f32,
    height: VP_H as f32,
};
const CONTENT_W: f32 = 900.0;
const BAND: f32 = 300.0;

const RED: Color = Color::rgba(0xE0, 0x20, 0x20, 0xFF);
const GREEN: Color = Color::rgba(0x20, 0xE0, 0x20, 0xFF);
const BLUE: Color = Color::rgba(0x20, 0x20, 0xE0, 0xFF);
const WHITE: Color = Color::rgba(0xFF, 0xFF, 0xFF, 0xFF);

/// Wide content leaf: natural width 900 (3 × 300 bands), height = viewport
/// height. Paints, relative to its painted `bounds.origin`, three fixed
/// vertical color bands. The arena recursion hands `paint` the content's
/// origin; an X translate of `-offset.x` moves `bounds.origin.x` left, so
/// the bands shift with the scroll. `layout` reports the natural extent
/// verbatim (a MaxContent solve must surface the full 900px width).
struct BandLeaf;

impl Renderable for BandLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let x0 = bounds.origin.x;
        let y0 = bounds.origin.y;
        let h = bounds.size.height;
        // White backdrop across the full content width.
        ctx.painter.fill_rect(
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(x0, y0),
                size: Size {
                    width: CONTENT_W,
                    height: h,
                },
            },
            &Paint::Solid(WHITE),
        );
        for (i, color) in [RED, GREEN, BLUE].into_iter().enumerate() {
            ctx.painter.fill_rect(
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(x0 + (i as f32) * BAND, y0),
                    size: Size {
                        width: BAND,
                        height: h,
                    },
                },
                &Paint::Solid(color),
            );
        }
    }
}

impl Widget for BandLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: CONTENT_W,
            height: VIEWPORT.height,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BandLeaf"
    }
}

/// Fresh WHITE-cleared raster painter (white so any stray content ink is
/// distinguishable; the band colors are all non-white).
fn fresh_white_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((VP_W, VP_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    openapp_paint::test_support::build_test_painter(surface)
}

fn snapshot(painter: openapp_paint::SkiaPainter<'static>) -> Vec<u8> {
    let mut surface =
        openapp_paint::test_support::drain_test_painter(painter).expect("drain painter");
    let row_bytes = (VP_W as usize) * 4;
    let mut rgba = vec![0u8; (VP_H as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (VP_W, VP_H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "read_pixels failed");
    rgba
}

fn px(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let o = (y as usize) * (VP_W as usize) * 4 + (x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}

/// Generous color match — each channel within 40 LSB (AA / premul-blend
/// proof; the band colors are 0xE0/0x20 apart on every channel, ≫ 40).
fn is_color(p: [u8; 4], c: Color) -> bool {
    p[0].abs_diff(c.r()) <= 40 && p[1].abs_diff(c.g()) <= 40 && p[2].abs_diff(c.b()) <= 40
}

#[test]
fn horizontal_scroll_displaces_content_ink_left_on_arena_paint_path() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();
            // scroll opt-in flip (§3.9): horizontal scroll is now opt-in, so
            // this D1 acceptance witness must request 2D explicitly.
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0xD1_00_03).unwrap()));
            let area = runtime.scope_run(|| {
                scroll_area(BandLeaf)
                    .with_controller(controller)
                    .horizontal(true)
            });

            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);

            // Warmup: layout + paint commit viewport_size + content_size so
            // max_x is live for the scroll_to below.
            {
                let mut warm = fresh_white_painter();
                runtime.layout(VIEWPORT);
                runtime.paint(&mut warm);
            }

            // Vacuity gate: the content overflows the viewport horizontally
            // (BandLeaf reports a fixed wide extent, so this holds at HEAD too
            // — the layout-level X-range unblock is pinned separately by
            // hscroll_d1_layout_range). Without overflow there would be no ink
            // to translate/clip and the pixel assertions would be vacuous.
            let content = observer.content_size_signal().get();
            assert!(
                content.width > VIEWPORT.width + 1.0,
                "fixture/vacuity: content.width ({}) must exceed the viewport \
                 width ({}) so there is horizontally-overflowing ink to \
                 translate/clip. Got content_size {:?}.",
                content.width,
                VIEWPORT.width,
                content,
            );

            // Scroll RIGHT by 300 — the MID (green) band should move to the
            // left edge of the viewport.
            observer.scroll_to(openapp_geo::space::Point::new(BAND, 0.0));
            let landed = observer.offset_signal().get();
            assert!(
                (landed.x - BAND).abs() < 1.0,
                "fixture: scroll_to(x=300) must land offset.x at 300 (max_x is \
                 600 here); got {:?}",
                landed
            );

            // Observed frame on the arena path.
            let mut painter = fresh_white_painter();
            runtime.layout(VIEWPORT);
            runtime.paint(&mut painter);
            let frame = snapshot(painter);

            // ── PROBE P_left — viewport (40, 100) must be GREEN. ──
            // After offset.x = 300, viewport x ∈ [0,300) maps to content x ∈
            // [300,600) = the GREEN band. At HEAD paint_subtree applies no X
            // translate (the offset-free content anchor + bare child loop), so
            // this pixel shows content x = 40 = the RED band → RED.
            let p_left = px(&frame, 40, 100);
            assert!(
                is_color(p_left, GREEN),
                "hscroll-D1 H-OVERFLOW (P_left): after scrolling right by \
                 offset.x=300, the viewport's left edge must show the MID \
                 (green) band (content x∈[300,600) displaced left). At HEAD the \
                 arena paint path applies no X translate (the content subtree \
                 anchors offset-free at the viewport top-left and the \
                 paint_subtree child loop neither clips nor translates), so this \
                 pixel shows the LEFT (red) band. Got RGBA {:?} at viewport \
                 (40,100); expected ~GREEN {:?}.",
                p_left,
                [GREEN.r(), GREEN.g(), GREEN.b(), GREEN.a()],
            );
            assert!(
                !is_color(p_left, RED),
                "hscroll-D1 H-OVERFLOW (P_left no-RED): the scrolled-out LEFT \
                 (red) band must NOT be visible at the viewport left edge after \
                 a +300 horizontal scroll. Got RGBA {:?} (reads RED — the \
                 content did not translate).",
                p_left,
            );

            // ── PROBE P_right — viewport (280, 100) must also be GREEN. ──
            // The MID band is 300 wide and now spans the whole 300px viewport
            // (content x∈[300,600) → viewport x∈[0,300)). The right edge is
            // still green, NOT blue — proving the BLUE band (content x∈
            // [600,900)) is correctly OFF-SCREEN to the right (clipped),
            // i.e. the shift is exactly 300, not over/under.
            let p_right = px(&frame, 280, 100);
            assert!(
                is_color(p_right, GREEN),
                "hscroll-D1 H-OVERFLOW (P_right): viewport x=280 must still be \
                 the MID (green) band after a +300 scroll (the 300px-wide green \
                 band fills the 300px viewport). Got RGBA {:?}; expected ~GREEN. \
                 (If this reads BLUE the shift overshot; if RED the content did \
                 not translate.)",
                p_right,
            );
        });
    });
}
