//! **P3.7.10 — ScrollArea × Theme Matrix-1 closure (T5).**
//!
//! Audit Matrix-1 cell `ScrollArea × Theme` was `◐ 1 [55]` pre-Phase-3.7
//! (per audit footnote [55]: "Only the `_zero_pixels_under_both_themes`
//! sentinel in `seam_d3_l5_per_widget_per_theme_pixel_color.rs` — paint
//! is transparent in v0.1, no theme distinction"). The P3.7.10 closure
//! (per
//! `docs/build/phase3.7/p3-7-10-scrollarea-avatar-image-text-findbar-matrix1-closure.md`
//! §Cell sub-axis row 2) lifts it to `✓` via this offscreen-Skia
//! sample of the scrollbar thumb pixel under BOTH cascaded themes.
//!
//! The contract pinned: the scrollbar track + thumb paint route through
//! `defaults::scroll_track` / `defaults::scroll_thumb` (the app theme's
//! `on_background` role at fixed alphas — rule-stragglers; it was the black
//! `SCROLLBAR_INK`). The painted pixel is INDEPENDENT of the cascaded
//! `ctx.theme.background` — the scrollbar is overlay UI per ARCH §3.8.
//!
//! # AP#18 load-bearing analysis
//!
//! Make `scroll.rs::paint_scrollbar`'s thumb follow the cascaded
//! background (e.g., `if cascade_is_dark { white_ink } else { black_ink }`)
//! → the two samples diverge → this test flips RED. Per AP#18 the theme-stable
//! contract is now pinned for both track + thumb.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::drain_test_painter;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::scroll_area;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: i32 = 200;
const SURFACE_H: i32 = 100;

/// A large child so the scrollbar is visible (content > viewport).
struct LargeChild;

impl Renderable for LargeChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Paint child with a transparent fill so the scrollbar paint
        // (which renders ON TOP of the child) is the dominant contributor
        // at the sample point.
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

fn read_rgba(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({x},{y})");
    (buf[2], buf[1], buf[0], buf[3])
}

fn render_with_theme(theme: ComputedStyle, raw: u64) -> skia_safe::Surface {
    // hscroll-D1 (§3.9) arena-path migration: drive the REAL runtime layout
    // + paint with the cascaded theme set. The scrollbar overlay
    // (`paint_over_children`) reads `ctx.theme.color`, the contract under
    // test. A fresh `build()` arms the overlay visibility window.
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let area = runtime.scope_run(|| scroll_area(LargeChild));
    runtime.set_theme(theme);
    let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    runtime.set_root(scroll_id);
    runtime.layout(Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    });
    runtime.paint(&mut painter);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

fn dark_cascade_style() -> ComputedStyle {
    // `background` rides the cascade UNRESOLVED and is crate-private, so
    // the root is seeded through a `Style` overlay — the door an app uses.
    openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default().with_background(Theme::dark().background),
    )
}

fn channel_close(a: u8, b: u8, tol: i32) -> bool {
    (a as i32 - b as i32).abs() <= tol
}

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=ScrollArea paints role-derived (defaults::scroll_thumb) track+thumb pixels invariant across light+dark cascaded theme (overlay UI theme-neutral per ARCH §3.8)
#[test]
fn scroll_area_thumb_pixel_is_identical_across_light_and_dark_themes() {
    on_main(|| {
        // Two independent runtimes (each builds its own fresh ScrollArea so
        // the per-controller content_size / viewport_size writes do not race
        // across themes).
        let light = ComputedStyle::root_default();
        let dark = dark_cascade_style();

        let mut surface_light = render_with_theme(light, 0xD1_7E_01);
        let mut surface_dark = render_with_theme(dark, 0xD1_7E_02);

        // The scrollbar is at the right edge of the bounds:
        //   x_range = [SURFACE_W - SCROLLBAR_WIDTH, SURFACE_W] = [188, 200]
        // Sample the thumb at (193, 10) — well inside the thumb region
        // for content=1000, viewport=100, offset=0 (thumb at top).
        let sample_x = 193;
        let sample_y = 10;

        let (lr, lg, lb, la) = read_rgba(&mut surface_light, sample_x, sample_y);
        let (dr, dg, db, da) = read_rgba(&mut surface_dark, sample_x, sample_y);

        // Allow up to 2 LSB drift for premul-blend rounding.
        let tol = 2;
        assert!(
            channel_close(lr, dr, tol)
                && channel_close(lg, dg, tol)
                && channel_close(lb, db, tol)
                && channel_close(la, da, tol),
            "P3.7.10 — ScrollArea thumb pixel must paint identically \
             under light + dark cascaded backgrounds (the thumb reads the \
             app theme's role, per the ARCH §3.8 overlay UI contract). Got \
             light=({lr},{lg},{lb},{la}) dark=({dr},{dg},{db},{da}) at \
             sample ({sample_x},{sample_y})."
        );

        // The sampled thumb pixel must be DARKER than the white
        // canvas-fill background — otherwise the thumb did not paint.
        // The thumb (black at 0x78) over the track over white yields
        // ~(127, 127, 127).
        assert!(
            lr < 230,
            "P3.7.10 — light-theme thumb sample at ({sample_x},{sample_y}) \
             must be visibly darker than white (#FFFFFF). Got red={lr}. \
             The scrollbar may have failed to paint — adjust sample \
             coordinates if invariant broke."
        );
    });
}
