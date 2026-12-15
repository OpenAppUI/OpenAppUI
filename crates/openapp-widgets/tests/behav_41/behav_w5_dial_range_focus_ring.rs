//! **CARD W5 / A3-04 — Dial and RangeSlider paint a keyboard-focus ring.**
//!
//! `Dial` and `RangeSlider` are `is_focusable()` + keyboard-adjustable, yet
//! before this fix neither read the FOCUS pseudo-bit in `paint`: a Tab-focused
//! dial / range slider gave ZERO visible focus indication (WCAG 2.4.7 Focus
//! Visible), while the sibling `Slider`/`Checkbox`/`Switch`/`Radio` all stroke a
//! `focus_ring_color(is_dark)` ring. This closes A3-04 by the SAME idiom.
//!
//! # Band-aid-immune observable — the boundary-stroke pixel witness
//!
//! Reuses the P4.9.6 focus-ring boundary helper (`common::focus_ring`, the
//! ship-gate the form controls already pass): paint the widget into a real Skia
//! surface with the FOCUS pseudo-bit set vs. unset, then assert the FOCUS-MINTED
//! system-blue pixels (accent-blue in the focused frame where the idle frame is
//! not) form a HOLLOW boundary ring (a center sample sees nothing). A filled
//! wash, an always-on ring, or NO ring all fail.
//!
//!   * **FOCUS (keyboard)** → a minted hollow ring (pre-fix: zero minted → RED).
//!   * **FOCUS | FOCUS_POINTER (pointer)** → NO minted ring (the native
//!     focus-visible discipline: a clicked control shows no ring).
//!
//! AP#18 revert-replay: delete the `if focus_ring { ctx.painter.stroke_rrect(..) }`
//! branch in `Dial::paint` / `RangeSlider::paint` → the FOCUS arm's minted-pixel
//! count collapses to ~0 and the boundary assert REDs.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{pseudo, Widget, WidgetArena};
use openapp_widgets::{dial, range_slider};

use common::focus_ring::{assert_focus_ring_boundary, is_focus_accent, read_rgba, Frame};
use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 120;

fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Paint `widget` into the standard surface with `bits` set on its arena id;
/// returns the surface. Mirrors the `seam_p4_9_6_form_controls_focus_ring`
/// harness (a `bits` mask so FOCUS / FOCUS|FOCUS_POINTER can be set).
fn paint_to_surface<W>(
    widget: W,
    bits: &[openapp_widget::PseudoBits],
    app_theme: &Theme,
) -> skia_safe::Surface
where
    W: Widget + 'static,
{
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    // Mid-gray backdrop so the composited system-blue ring reads blue-dominant.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
    );
    let (arena, widget_id) = WidgetArena::for_detached_widget_paint(
        Box::new(widget),
        bits.iter().copied().fold(0, |all, bit| all | bit),
    );
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(20.0, 30.0),
        size: Size {
            width: 200.0,
            height: 60.0,
        },
    };
    {
        let mut ctx = openapp_widgets_testkit::PaintFixture::new(app_theme)
            .clone()
            .scale_factor(1.0)
            .context(&mut painter as &mut dyn Painter, widget_id, &arena);
        let w = arena.get(widget_id).expect("widget");
        let mut owner = openapp_widgets_testkit::FixtureGeometry::default();
        owner.publish_with_theme(
            w,
            bounds,
            ctx.theme.clone(),
            ctx.app_theme_handle(),
            ctx.direction,
            ctx.arena.pseudo_state_bits(ctx.widget_id()),
        );
        openapp_signals::SignalRuntime::settle_derived();
        openapp_widget::GeometryCtx::new_detached(
            &ctx.theme,
            ctx.app_theme(),
            &arena,
            widget_id,
            openapp_geo::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32),
            1.0,
            ctx.direction,
        )
        .prepare_detached(w, bounds);
        owner.paint_body(&mut ctx, w);
    }
    drain_test_painter(painter).expect("surface")
}

/// Count FOCUS-MINTED accent pixels (accent-blue in `focused` where `idle` is
/// not) across the whole frame — the "is there a ring at all" measure.
fn minted_accent(idle: &Frame, focused: &Frame) -> usize {
    let mut n = 0usize;
    for y in 0..focused.height {
        for x in 0..focused.width {
            let i = ((y * focused.width + x) * 4) as usize;
            let (fr, fg, fb) = (focused.rgba[i], focused.rgba[i + 1], focused.rgba[i + 2]);
            let (ir, ig, ib) = (idle.rgba[i], idle.rgba[i + 1], idle.rgba[i + 2]);
            if is_focus_accent(fr, fg, fb) && !is_focus_accent(ir, ig, ib) {
                n += 1;
            }
        }
    }
    n
}

// ════════════════════════════════════════════════════════════════════════
// DIAL — FOCUS paints a hollow ring; pointer focus does not.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn dial_keyboard_focus_paints_hollow_ring_boundary() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                for dark in [false, true] {
                    let tname = if dark { "dark" } else { "light" };

                    let app_theme = if dark { Theme::dark() } else { Theme::light() };
                    let ctx = format!("dial/{tname}");

                    let value = Signal::new(0.5_f32);
                    let mut idle =
                        paint_to_surface(dial(value.clone()).range(0.0, 1.0), &[], &app_theme);
                    let mut focused = paint_to_surface(
                        dial(value.clone()).range(0.0, 1.0),
                        &[pseudo::FOCUS],
                        &app_theme,
                    );
                    let idle_f = read_rgba(&mut idle);
                    let focused_f = read_rgba(&mut focused);
                    // A ~60px dial ring traces well over 40 accent px.
                    let _bbox = assert_focus_ring_boundary(&idle_f, &focused_f, 40, &ctx);
                }
            });
        });
    });
}

#[test]
fn dial_pointer_focus_paints_no_ring() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let app_theme = Theme::light();
                let value = Signal::new(0.5_f32);
                let mut idle =
                    paint_to_surface(dial(value.clone()).range(0.0, 1.0), &[], &app_theme);
                let mut pointer = paint_to_surface(
                    dial(value.clone()).range(0.0, 1.0),
                    &[pseudo::FOCUS, pseudo::FOCUS_POINTER],
                    &app_theme,
                );
                let idle_f = read_rgba(&mut idle);
                let pointer_f = read_rgba(&mut pointer);
                let minted = minted_accent(&idle_f, &pointer_f);
                assert!(
                    minted < 10,
                    "A3-04 focus-visible discipline: a POINTER-focused Dial \
                     (FOCUS|FOCUS_POINTER) must paint NO focus ring — got {minted} \
                     minted accent px (a keyboard-focus ring would mint hundreds)."
                );
            });
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// RANGE SLIDER — FOCUS paints a hollow ring around the focused thumb.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn range_slider_keyboard_focus_paints_hollow_ring_boundary() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                for dark in [false, true] {
                    let tname = if dark { "dark" } else { "light" };

                    let app_theme = if dark { Theme::dark() } else { Theme::light() };
                    let ctx = format!("range_slider/{tname}");

                    let value = Signal::new((20.0_f32, 80.0_f32));
                    let mut idle = paint_to_surface(
                        range_slider(value.clone()).range(0.0, 100.0),
                        &[],
                        &app_theme,
                    );
                    let mut focused = paint_to_surface(
                        range_slider(value.clone()).range(0.0, 100.0),
                        &[pseudo::FOCUS],
                        &app_theme,
                    );
                    let idle_f = read_rgba(&mut idle);
                    let focused_f = read_rgba(&mut focused);
                    // A 16px thumb ring traces > 40 accent px (perimeter × AA).
                    let _bbox = assert_focus_ring_boundary(&idle_f, &focused_f, 40, &ctx);
                }
            });
        });
    });
}
