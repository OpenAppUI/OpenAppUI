//! P4.21 #D9-1 seam — Toast `paint` accepts a `PaintCtx` and selects
//! a theme-aware error background.
//!
//! # Defect (pre-fix)
//!
//! `crates/openapp-widgets/src/toast.rs:660`:
//! ```ignore
//! pub fn paint(&self, painter: &mut dyn Painter, viewport: Rect) {
//! ```
//! No `PaintCtx` parameter; the paint body has zero access to the
//! cascade. Colors come from `ToastLevel::background_color()` —
//! hardcoded `palette::*` constants. Toast's module rustdoc claims a
//! D9 BINDING (theme cascade consumption); the binding is empirically
//! falsified.
//!
//! # Mechanism witness
//!
//! Push a `Toast::error(...)` into a `ToastQueue`, drive it to its
//! resting slide-in position, and paint TWICE — once under
//! `ComputedStyle::from_theme(&Theme::light())` and once under
//! `ComputedStyle::from_theme(&Theme::dark())`. Sample the center
//! pixel of the resting toast rect from each surface and assert the
//! two RGBA samples differ. Pre-fix the signature lacks `PaintCtx`
//! and the body returned the SAME light red for both cascades →
//! identical samples → RED. Post-fix each pill is its theme's `error`
//! role (`Theme::light().error` / `Theme::dark().error`) → samples
//! differ → GREEN.

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_21_D9_1_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=mechanism-witness;
//   mechanism=Toast::paint signature accepts &PaintCtx and the Error
//   kind background is the painting theme's `error` role (light vs dark
//   stock values differ); pre-fix paint had no PaintCtx parameter at all.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_style::Theme;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widgets::{Toast, ToastQueue};
#[path = "../support/toast_fixture.rs"]
mod toast_fixture;
use toast_fixture::ToastFixture;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_widgets_testkit::on_main;

const SURFACE_W: i32 = 800;
const SURFACE_H: i32 = 600;
const VIEWPORT: Rect = Rect {
    origin: Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// Paint a `Toast::error("…")` at resting position under `theme`'s
/// cascade and return the center-pixel RGBA. Mirrors the v22 toast
/// test pattern — runtime + ToastQueue construction inside
/// `scope_run`, animation advance + paint outside the scope.
fn paint_error_toast_under_theme(theme: &Theme) -> (u8, u8, u8, u8) {
    set_reduce_motion_for_test(false);
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);

    let q = ToastQueue::new();
    q.set_viewport_size(VIEWPORT.size);
    q.push_at(Toast::error("Failed"), Instant::now());
    let mut mounted = ToastFixture::new(q, VIEWPORT, theme);
    mounted.advance_animation(Duration::from_millis(250));
    mounted.draw(&mut painter);

    let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");

    // Resting toast rect: bottom-right slot with 16px margin.
    let toast_w = ToastQueue::TOAST_WIDTH;
    let toast_h = ToastQueue::TOAST_HEIGHT;
    let margin = openapp_style::defaults::toast_margin(&openapp_style::SpacingScale::baseline());
    let cx = (VIEWPORT.size.width - toast_w - margin + toast_w / 2.0) as i32;
    let cy = (VIEWPORT.size.height - margin - toast_h + toast_h / 2.0) as i32;
    // Use the explicit RGBA8888 read-back shape per
    // `seam_d3_l5_per_widget_per_theme_pixel_color.rs:217-225` so the
    // byte order is platform-independent (n32 premul can be BGRA OR
    // RGBA depending on the host's endianness — empirically it's RGBA
    // on this build configuration, but the explicit RGBA8888 info is
    // the canonical pin used by the cross-theme pixel-pin test).
    let canonical = skia_safe::ImageInfo::new(
        (1, 1),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&canonical, &mut buf, 4, (cx, cy));
    assert!(ok, "Surface::read_pixels failed at ({cx},{cy})");
    (buf[0], buf[1], buf[2], buf[3])
}

#[test]
fn seam_p4_21_d9_1_toast_error_responds_to_theme_cascade() {
    // AP#15 BINDING revert env-marker.
    if std::env::var("OPENAPP_P4_21_D9_1_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_21_D9_1_REVERT=1 — diagnostic revert active");
    }

    on_main(|| {
        // The Animated<f32> slide-in is mock-clock driven via the
        // Runtime; reduce-motion stays off so the slide-in completes
        // via `advance_animations` rather than instant-snap.
        set_reduce_motion_for_test(false);

        let light_pixel = paint_error_toast_under_theme(&Theme::light());
        // owner-look: the stock light and dark `error` are ONE red, so the
        // "the pill reads its painting theme" probe paints under a dark
        // theme whose `error` is moved off the stock red.
        let dark_theme = {
            let mut t = Theme::dark();
            t.error = openapp_paint::Color::rgb(0x12, 0x80, 0xC0);
            t
        };
        let dark_pixel = paint_error_toast_under_theme(&dark_theme);

        // Load-bearing assertion #1 — the toast pill paints
        // differently under light vs dark cascade. Pre-fix
        // `ToastLevel::Error` returned one light red for both cascades;
        // the samples were byte-identical → RED. Post-fix each pill is
        // its theme's `error` role → samples differ → GREEN.
        //
        // Tolerance: an exact compare would be perfect for solid
        // fills, but Skia's premul roundtrip introduces ±1 LSB
        // rounding. Per `seam_d3_l5_per_widget_per_theme_pixel_color`,
        // a ≥2 LSB delta on at least one channel is the
        // "meaningfully different" pin.
        let diff = |a: u8, b: u8| (a as i32 - b as i32).abs();
        let max_channel_diff = diff(light_pixel.0, dark_pixel.0)
            .max(diff(light_pixel.1, dark_pixel.1))
            .max(diff(light_pixel.2, dark_pixel.2));
        assert!(
            max_channel_diff >= 2,
            "P4.21 #D9-1: Toast::error pill must paint a different \
             color under Theme::light() vs Theme::dark() cascade. Got \
             light={light_pixel:?} dark={dark_pixel:?} \
             max_channel_diff={max_channel_diff}. Pre-fix the paint \
             signature has NO PaintCtx parameter (toast.rs:660) so \
             the body cannot consult the cascade; ToastLevel::Error \
             returns the same const for both cascades. AP#15 BINDING \
             — this test RED-fails on c800a25 pre-card and turns \
             GREEN after toast.rs:660 gains `&PaintCtx<'_>` and the \
             Error-kind branch consults `is_dark_cascade(ctx.theme)`."
        );

        // Load-bearing assertion #2 — the light path samples the
        // light `error` role (owner-look: #EB0014).
        let (lr, lg, lb, _la) = light_pixel;
        let le = Theme::light().error;
        let light_target = (le.r(), le.g(), le.b());
        let l_ok = diff(lr, light_target.0) <= 2
            && diff(lg, light_target.1) <= 2
            && diff(lb, light_target.2) <= 2;
        assert!(
            l_ok,
            "P4.21 #D9-1: under Theme::light() the toast Error pill \
             must paint approximately the light `error` role {le:?}. \
             Got light={light_pixel:?}."
        );

        // Load-bearing assertion #3 — the dark path samples the dark
        // theme's `error` role (the moved one).
        let (dr, dg, db, _da) = dark_pixel;
        let de = dark_theme.error;
        let dark_target = (de.r(), de.g(), de.b());
        let d_ok = diff(dr, dark_target.0) <= 2
            && diff(dg, dark_target.1) <= 2
            && diff(db, dark_target.2) <= 2;
        assert!(
            d_ok,
            "P4.21 #D9-1: under Theme::dark() the toast Error pill \
             must paint approximately the dark `error` role {de:?}. \
             Got dark={dark_pixel:?}."
        );
    });
}
