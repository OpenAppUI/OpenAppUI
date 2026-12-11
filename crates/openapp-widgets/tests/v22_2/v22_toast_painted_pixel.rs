//! P4.12 V-22 painted-pixel ship-gates — Toast widget.
//!
//! Per `docs/build/phase4/p4-12-toast-queue.md` § Sub-deliverable G +
//! Phase 4 INDEX § D8: three goldens at slide-in `t=0.0` (off-screen),
//! `t=0.5` (mid-slide), `t=1.0` (resting position).
//!
//! v0.1 ships painted-pixel assertions on the toast-region pixels —
//! the assertions are pixel-stable across runs because the
//! `Animated<f32>` slide-in is driven by a deterministic mock clock
//! (the runtime's `advance_animations(delta)`), the toast tint colors
//! are pure constants (per `ToastLevel::background_color`), and the
//! paint body has no transient state.
//!
//! AP#17 BINDING: every test carries the canonical
//! `// SEAM-TEST-TAXONOMY` annotation.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_style::Theme;
use openapp_widget::animation::set_reduce_motion_for_test;
#[path = "../support/toast_fixture.rs"]
mod toast_fixture;
use toast_fixture::ToastFixture;

use openapp_widgets::{Toast, ToastQueue};

// ---------------------------------------------------------------------------
// Single-threaded worker (mirrors the seam_animated_value_lifecycle pattern;
// this test crate cannot use `common::on_main` because it owns its own Skia
// surface handle that is `!Send` — a fresh per-test worker is the simplest
// route).
// ---------------------------------------------------------------------------

use openapp_widgets_testkit::on_main;

// ---------------------------------------------------------------------------
// V-22 painted-pixel harness
// ---------------------------------------------------------------------------

const SURFACE_W: i32 = 800;
const SURFACE_H: i32 = 600;
const VIEWPORT: Rect = Rect {
    origin: Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// Drive the runtime through `delta_ms` ms of animation tick, paint
/// the toast queue into the supplied Skia surface, and return the
/// surface.
fn paint_at_slide_in_progress(delta_ms: u64) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    let q = ToastQueue::new();
    q.set_viewport_size(VIEWPORT.size);
    q.push_at(Toast::success("Saved"), Instant::now());
    let mut mounted = ToastFixture::new(q, VIEWPORT, &Theme::light());
    if delta_ms > 0 {
        mounted.advance_animation(Duration::from_millis(delta_ms));
    }
    mounted.draw(&mut painter);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({},{})", x, y);
    // n32 premul: BGRA → return RGBA tuple.
    (buf[2], buf[1], buf[0], buf[3])
}

/// The expected resting toast rect — slot 0 at the bottom-right of
/// the viewport, sized 320×56 with 16px margin on the right and
/// bottom. Used to sample pixels at the toast's center in the
/// `t=1.0` (resting) golden.
fn resting_toast_rect() -> Rect {
    let toast_w = ToastQueue::TOAST_WIDTH;
    let toast_h = ToastQueue::TOAST_HEIGHT;
    let margin = openapp_style::defaults::toast_margin(&openapp_style::SpacingScale::baseline());
    Rect {
        origin: Point::new(
            VIEWPORT.size.width - toast_w - margin,
            VIEWPORT.size.height - margin - toast_h,
        ),
        size: Size {
            width: toast_w,
            height: toast_h,
        },
    }
}

/// Center pixel of the resting toast rect — sampled to verify the
/// toast painted its background at the expected position.
fn resting_center_pixel_coords() -> (i32, i32) {
    let r = resting_toast_rect();
    (
        (r.origin.x + r.size.width / 2.0) as i32,
        (r.origin.y + r.size.height / 2.0) as i32,
    )
}

// SEAM-TEST-TAXONOMY: cell=D8×L5; kind=ship-gate; mechanism=v22-toast-painted-pixel-slide-in-start
#[test]
fn v22_toast_slide_in_start_off_screen() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        // Slide-in `t=0.0` — toast paints at start_x = viewport.width
        // (fully off-screen-right). The pixel at the resting center
        // position must be WHITE (the test surface background), NOT
        // the toast's success-green color.
        let mut surface = paint_at_slide_in_progress(0);
        let (cx, cy) = resting_center_pixel_coords();
        let center = read_pixel(&mut surface, cx, cy);
        let is_white_background = center.0 > 250 && center.1 > 250 && center.2 > 250;
        assert!(
            is_white_background,
            "at slide-in t=0.0 the toast is off-screen-right; the \
             pixel at the resting position must be the white test \
             surface background; got {:?}",
            center
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L5; kind=ship-gate; mechanism=v22-toast-painted-pixel-slide-in-mid
#[test]
fn v22_toast_slide_in_mid_offscreen_progress() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        // Slide-in midpoint — advance 125ms of the ~250ms slide-in
        // (WIDGETS.md §36; was 100ms of 200ms pre-conformance).
        // Under `EaseOut` at `t=0.5` the eased fraction is 0.75 (the
        // value lerp is at 75% of distance from start to target).
        //
        // The toast's left edge is at:
        //   start_x + 0.75 * (target_x - start_x)
        //   = 800 + 0.75 * (-336)  (target_x = 800 - 320 - 16 = 464; delta = -336)
        //   = 800 - 252 = 548
        //
        // So at mid-slide the toast occupies x ∈ [548, 868]. The
        // resting position is x ∈ [464, 784]. The toast HAS started
        // painting into the viewport at this point. We sample the
        // far-left edge of the eventual resting rect — at x=464,
        // that pixel must still be WHITE at mid-slide (toast hasn't
        // arrived there yet).
        let mut surface = paint_at_slide_in_progress(125);
        let left_edge_x = resting_toast_rect().origin.x as i32;
        let y = resting_center_pixel_coords().1;
        let pixel = read_pixel(&mut surface, left_edge_x + 2, y);
        let is_white = pixel.0 > 250 && pixel.1 > 250 && pixel.2 > 250;
        assert!(
            is_white,
            "at slide-in t=0.5 the toast has NOT yet reached its \
             resting position; the left-edge pixel of the resting \
             rect must still be white; got {:?}",
            pixel
        );
        // ALSO assert: somewhere right of the resting position,
        // toast pixels ARE painted (the toast is in-flight in the
        // right half of the viewport).
        let in_flight_x = 600;
        let in_flight_pixel = read_pixel(&mut surface, in_flight_x, y);
        let is_painted =
            !(in_flight_pixel.0 > 250 && in_flight_pixel.1 > 250 && in_flight_pixel.2 > 250);
        assert!(
            is_painted,
            "at slide-in t=0.5 the toast is mid-flight; some non-white \
             pixels MUST appear in the right half of the viewport; \
             got {:?} at x={}",
            in_flight_pixel, in_flight_x
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L5; kind=ship-gate; mechanism=v22-toast-painted-pixel-slide-in-end
#[test]
fn v22_toast_slide_in_end_resting_position_painted() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        // Slide-in end — advance 250ms (the full WIDGETS.md §36
        // duration). The toast sits at its resting position. The center pixel must NOT be
        // white (the success-green tint should be visible).
        let mut surface = paint_at_slide_in_progress(250);
        let (cx, cy) = resting_center_pixel_coords();
        let center = read_pixel(&mut surface, cx, cy);
        let is_white = center.0 > 250 && center.1 > 250 && center.2 > 250;
        assert!(
            !is_white,
            "at slide-in t=1.0 the toast sits at the resting position; \
             the center pixel MUST show the success-green tint, NOT \
             the white background; got {:?}",
            center
        );
        // Success-green is RGB (0x34, 0xC7, 0x59) per
        // ToastLevel::background_color. The green channel must be the
        // dominant channel.
        assert!(
            center.1 > center.0 && center.1 > center.2,
            "success toast tint must be green-dominant; got {:?}",
            center
        );
        assert!(
            center.1 > 150,
            "success toast tint green channel must be saturated (>150); \
             got {:?}",
            center
        );
    });
}
