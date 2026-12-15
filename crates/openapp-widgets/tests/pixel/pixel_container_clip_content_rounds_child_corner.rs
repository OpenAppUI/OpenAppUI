//! `Container::clip_content` — the runtime-HONORS half of the opt-in overflow
//! clip, on REAL rendered pixels (the contribution half is the unit witness
//! `behav_container_clip_content_declares_rounded_clip.rs`).
//!
//! **The bug this pins.** A `Container` rounds its background fill / border /
//! shadow at `corner_radius`, but historically did NOT clip child content — so
//! a coloured child pressed into a rounded corner (padding smaller than the
//! radius, or a full-bleed child) painted a SQUARE corner OVER the rounded box,
//! visibly squaring it off. model-chat's `bubble_padding()` / code-block insets
//! documented this: "Container does not clip children to its corner_radius … a
//! coloured child pressed into a rounded corner would visibly square it off.
//! Padding is the guard." `.clip_content()` makes that guard purely aesthetic.
//!
//! **The witness (real Skia, through the runtime paint walk).** A 200×200
//! window, an outer Container at `corner_radius(24)` filling the window, its
//! child a full-bleed opaque blue box (zero padding, square). Sample the
//! top-left CORNER pixel `(3, 3)` — well OUTSIDE the 24px arc — and the CENTER
//! pixel `(100, 100)` — deep inside.
//!
//! - **`.clip_content()` (GREEN):** the corner is trimmed to the arc → `(3, 3)`
//!   is the window-clear background, NOT blue. The child still fills the middle
//!   (`(100, 100)` is blue).
//! - **No `.clip_content()` (control, and the pre-fix behaviour of the clipped
//!   arm too):** the blue child squares the corner → `(3, 3)` IS blue.
//!
//! The pivotal assertion is `corner_is_background_when_clipped`: before the fix
//! (Container declared no clip / the runtime had no rounded-clip branch) it was
//! blue → RED. Both arms dump a PNG for the framedump-and-LOOK step.

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::container;
use openapp_widgets::Styled;

/// Logical (== physical at scale 1.0) window size.
const WINDOW: Size = Size {
    width: 200.0,
    height: 200.0,
};

/// Light-theme window-clear (mirrors the platform default; same constant the
/// `disclosure_group_painted_frame` witness uses).
const WINDOW_CLEAR: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];

/// The child's opaque fill — a saturated blue, far from the window-clear.
const CHILD_BLUE: [u8; 4] = [0x2A, 0x6D, 0xF4, 0xFF];

/// Container corner radius under test.
const RADIUS: f32 = 24.0;

/// A top-left corner pixel well OUTSIDE the 24px arc: distance from the arc
/// centre `(24, 24)` is `sqrt(21² + 21²) ≈ 29.7 > 24`, so it is either fully
/// clipped (background) or fully painted (blue) — never on the AA seam.
const CORNER: (u32, u32) = (3, 3);
/// A pixel deep inside the box — blue in both arms (the child DOES paint).
const CENTER: (u32, u32) = (100, 100);

/// True if `a` and `b` match within `tol` on every channel.
fn close(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| x.abs_diff(*y) <= tol)
}

/// Build a `WidgetApp` whose root is a `corner_radius(24)` container filling the
/// window, wrapping a full-bleed opaque-blue child. `clip` toggles
/// `.clip_content()`.
fn build_app(clip: bool) -> WidgetApp {
    openapp_widget::build_arena::paint_build(|| {
        WidgetApp::new(move || {
            let child = container()
                .background(Paint::Solid(Color::rgba(0x2A, 0x6D, 0xF4, 0xFF)))
                .corner_radius(0.0)
                .width(WINDOW.width)
                .height(WINDOW.height);
            let mut outer = container()
                .corner_radius(RADIUS)
                .width(WINDOW.width)
                .height(WINDOW.height)
                .body(child);
            if clip {
                outer = outer.clip_content();
            }
            WidgetApp::root(outer)
        })
    })
}

/// Render a single arm to a settled frame.
fn render(clip: bool) -> HeadlessHarness<WidgetApp> {
    let app = build_app(clip);
    let mut harness = HeadlessHarness::new(app, WINDOW);
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    harness
}

/// **THE FIX.** With `.clip_content()`, the corner is trimmed to the arc → the
/// corner pixel is the window-clear background, not the child's blue. Pre-fix
/// this was blue (the child squared the corner) → RED.
#[test]
fn corner_is_background_when_clipped() {
    common::on_main(|| {
        let mut h = render(true);
        openapp_widgets_testkit::dump(
            &mut h,
            "pixel_container_clip_content_rounds_child_corner/clip_content_ON",
        )
        .expect("scenario dump");

        let corner = h.pixel_at(CORNER.0, CORNER.1);
        let center = h.pixel_at(CENTER.0, CENTER.1);

        assert!(
            !close(corner, CHILD_BLUE, 24),
            "[clipped] corner pixel {corner:?} must NOT be the child blue \
             {CHILD_BLUE:?} — the rounded clip should trim the child at the arc \
             (pre-fix the child squared the corner)"
        );
        assert!(
            close(corner, WINDOW_CLEAR, 12),
            "[clipped] corner pixel {corner:?} must be the window-clear \
             background {WINDOW_CLEAR:?} — the arc region is unpainted"
        );
        assert!(
            close(center, CHILD_BLUE, 24),
            "[clipped] center pixel {center:?} must still be the child blue \
             {CHILD_BLUE:?} — clipping trims only the corner, not the fill"
        );
    });
}

/// **The control.** Without `.clip_content()`, the blue child squares the
/// corner → the corner pixel IS blue. This arm stays GREEN across the fix (it
/// documents the pre-fix squaring the clipped arm suffered) and proves the
/// corner difference is caused by the opt-in, not by geometry.
#[test]
fn corner_is_child_color_without_clip() {
    common::on_main(|| {
        let mut h = render(false);
        openapp_widgets_testkit::dump(
            &mut h,
            "pixel_container_clip_content_rounds_child_corner/clip_content_OFF",
        )
        .expect("scenario dump");

        let corner = h.pixel_at(CORNER.0, CORNER.1);
        let center = h.pixel_at(CENTER.0, CENTER.1);

        assert!(
            close(corner, CHILD_BLUE, 24),
            "[unclipped] corner pixel {corner:?} must be the child blue \
             {CHILD_BLUE:?} — with no clip the square child overdraws the arc \
             (the squaring the padding-guard idiom exists to hide)"
        );
        assert!(
            close(center, CHILD_BLUE, 24),
            "[unclipped] center pixel {center:?} must be the child blue \
             {CHILD_BLUE:?}"
        );
    });
}
