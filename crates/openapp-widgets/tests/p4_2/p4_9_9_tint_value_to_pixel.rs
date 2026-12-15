//! **P4.9.9 T1 / T2 (tint-1) — tie tint helper resolved VALUES to painted
//! pixels.**
//!
//! # The gap (tint-1)
//!
//! `chrome_overlay` and `focus_ring_color` are unit-tested in isolation
//! (`pseudo_state_paint.rs` `#[cfg(test)]`), and the 13-widget p4_22 witness
//! asserts only "engaged differs from idle". NO test ties the helper's
//! RESOLVED VALUE to a painted-pixel **direction**: a maker could invert the
//! dark/light branch of either helper and every mechanism-witness stays green
//! (`focus_ring_differs_per_theme` asserts only `light != dark`;
//! `chrome_overlay_pressed_dominates_hover` asserts on the helper RETURN, not
//! on a painted pixel over a real background). These two witnesses pin the
//! value→pixel direction.
//!
//! # T1 — `chrome_overlay` hover/pressed DIRECTION per theme (raster pixel)
//!
//! Over a fixed mid-grey idle background, painting a p4_22 widget in HOVER
//! moves the sampled overlay pixel TOWARD BLACK under light (lower luminance
//! than idle) and TOWARD WHITE under dark (higher luminance). The PRESSED
//! delta exceeds the HOVER delta in the same direction
//! (`theme.wash.pressed` > `theme.wash.hover`). AP#18: inverting the
//! `chrome_overlay` direction branch re-REDs it.
//!
//! # T2 — `focus_ring_color` EXACT accent per theme (paint-primitive capture)
//!
//! A focused widget strokes its ring with the exact accent
//! `#0069DB` (light) / `#0070E8` (dark). T2 captures the stroke primitive's
//! resolved color through the MockPainter (the same real-paint-output
//! mechanism the `seam_p4_21_d9_2_badge` cascade witness uses for the pill
//! fill) — the exact value, free of AA/composite noise — and asserts the
//! accent per theme. A raster legibility sub-assert (D3, cite P4.9.8's
//! `region_contrast_ratio` application pattern) confirms the ring renders at
//! legible contrast against the idle backdrop in each theme. AP#18: swapping
//! the `focus_ring_color` branch re-REDs it (light samples the dark accent
//! and vice versa); `focus_ring_differs_per_theme` (only `light != dark`)
//! stays GREEN under the swap — T2 catches it.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{palette, Theme};
use openapp_widget::{pseudo, Widget};
use openapp_widgets::Breadcrumb;

const SURFACE_W: i32 = 200;
const SURFACE_H: i32 = 80;

/// Mid-grey idle backdrop — both the light-theme (toward-black) and dark-theme
/// (toward-white) overlays produce a witnessable signed luminance delta
/// against it.
const MID_GREY: Color = Color::rgba(0x80, 0x80, 0x80, 0xFF);

// Build a `ComputedStyle` whose background discriminates dark/light through
// the production `is_dark_cascade` path (same as the p4_22 witness
// `theme_for`).

/// A Breadcrumb is a p4_22 widget that paints `chrome_overlay` as a full-bounds
/// `fill_rrect` HOVER wash and `focus_ring_color` as a full-bounds stroke — an
/// ideal value→pixel surface for both helpers.
fn breadcrumb() -> Breadcrumb<&'static str> {
    let path: Signal<Vec<&'static str>> = Signal::new(vec!["Home", "Docs"]);
    Breadcrumb::new(path, |s: &&'static str| (*s).to_string())
}

/// Drive the actual chip state through mounted input over a mid-grey base and
/// return the full RGBA8 buffer.
fn paint_raster<W, F>(bit: openapp_widget::PseudoBits, app_theme: &Theme, build: F) -> Vec<u8>
where
    W: Widget + openapp_widget::Sizable + openapp_widget::Styled + 'static,
    F: FnOnce() -> W,
{
    let widget = openapp_widget::Styled::background(build(), MID_GREY);
    let mut probe = openapp_widgets_testkit::runtime_probe::RuntimeProbe::mount_placed(
        widget,
        openapp_geo::Rect::new(10.0, 10.0, 180.0, 60.0),
        Size {
            width: SURFACE_W as f32,
            height: SURFACE_H as f32,
        },
        app_theme.clone(),
    );
    probe.harness_mut().tick_until_idle();
    let pointer = openapp_geo::Point::new(16.0, 20.0);
    if bit & (pseudo::HOVER | pseudo::ACTIVE | pseudo::PRESSED) != 0 {
        probe.harness_mut().mouse_move(pointer);
    }
    if bit & (pseudo::ACTIVE | pseudo::PRESSED) != 0 {
        probe
            .harness_mut()
            .dispatch_event(&openapp_platform::input_recipe::MouseDown::new(pointer).build());
    }
    probe.harness_mut().tick_until_idle();
    probe.framebuffer_rgba()
}

/// Mean luminance over the widget chrome region (avoid the glyph text).
fn mean_chrome_luminance(buf: &[u8]) -> f32 {
    // Sample a band inside the chrome bounds (10,10)-(190,70), upper strip
    // clear of glyph baselines: y ∈ [14, 22], x ∈ [20, 170].
    let w = SURFACE_W as usize;
    let mut sum = 0.0f32;
    let mut n = 0usize;
    for y in 14..22usize {
        for x in 20..170usize {
            let o = (y * w + x) * 4;
            // RuntimeProbe publishes RGBA; this band avoids glyphs and compares
            // the same grey chrome pixels across actual pointer states.
            // by reading the canonical positions used elsewhere in this crate
            // (chunk[2]=R, [1]=G, [0]=B per v22 tests).
            let r = buf[o + 2];
            let g = buf[o + 1];
            let b = buf[o];
            sum += Color::rgb(r, g, b).luminance() as f32;
            n += 1;
        }
    }
    sum / n as f32
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; cell=tint-1 × D2 × L4; mechanism=chrome_overlay hover/pressed direction (white-in-dark / black-in-light) reaches a painted pixel; AP18=invert chrome_overlay direction branch (pseudo_state_paint.rs)
/// **T1 — `chrome_overlay` hover/pressed direction per theme (raster).**
#[test]
fn tint_chrome_overlay_direction_per_theme() {
    common::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for is_dark in [false, true] {
                let app_theme = if is_dark {
                    Theme::dark()
                } else {
                    Theme::light()
                };
                let idle = mean_chrome_luminance(&paint_raster(0, &app_theme, breadcrumb));
                let hover =
                    mean_chrome_luminance(&paint_raster(pseudo::HOVER, &app_theme, breadcrumb));
                let pressed =
                    mean_chrome_luminance(&paint_raster(pseudo::PRESSED, &app_theme, breadcrumb));

                if is_dark {
                    // Dark theme overlay is WHITE → hover/pressed LIFT luminance.
                    assert!(
                        hover > idle,
                        "[P4.9.9 T1 / tint-1] DARK theme: HOVER overlay MUST move the \
                         painted chrome pixel TOWARD WHITE (higher luminance than \
                         idle) — `chrome_overlay(_, is_dark=true)` = rgba(255,255,255,24). \
                         idle={idle:.4} hover={hover:.4}. AP#18: inverting the \
                         `chrome_overlay` direction branch (swap the white/black arms) \
                         makes dark wash toward black → hover < idle → RED."
                    );
                    assert!(
                        pressed > hover,
                        "[P4.9.9 T1 / tint-1] DARK theme: PRESSED delta MUST exceed \
                         HOVER delta in the same (toward-white) direction \
                         (theme.wash.pressed {} > theme.wash.hover {}). idle={idle:.4} \
                         hover={hover:.4} pressed={pressed:.4}.",
                        openapp_style::Theme::dark().wash.pressed,
                        openapp_style::Theme::dark().wash.hover,
                    );
                } else {
                    // Light theme overlay is BLACK → hover/pressed LOWER luminance.
                    assert!(
                        hover < idle,
                        "[P4.9.9 T1 / tint-1] LIGHT theme: HOVER overlay MUST move the \
                         painted chrome pixel TOWARD BLACK (lower luminance than idle) \
                         — `chrome_overlay(_, is_dark=false)` = rgba(0,0,0,24). \
                         idle={idle:.4} hover={hover:.4}. AP#18: inverting the \
                         `chrome_overlay` direction branch makes light wash toward \
                         white → hover > idle → RED."
                    );
                    assert!(
                        pressed < hover,
                        "[P4.9.9 T1 / tint-1] LIGHT theme: PRESSED delta MUST exceed \
                         HOVER delta in the same (toward-black) direction. idle={idle:.4} \
                         hover={hover:.4} pressed={pressed:.4}."
                    );
                }
            }
        });
    });
}

/// Capture the focus-ring stroke primitive's resolved color from a focused
/// Chip's paint body via the MockPainter — the exact accent value, free of AA
/// noise (the `seam_p4_21_d9_2_badge` cascade-witness mechanism applied to the
/// ring stroke). Chip strokes its focus ring via `stroke_rrect`, which the
/// MockPainter records WITH its color (`stroke_rect` is recorded as
/// `PaintCall::Other` and drops the color — so the ring widget must use the
/// rrect stroke).
fn captured_focus_ring_color(is_dark: bool) -> Color {
    // The resolved `Theme` whose AUTHORITATIVE mode drives the converted
    // controls' `ctx.app_theme().is_dark()` discriminator (P5.7 p57-10). The
    // `ComputedStyle` below mirrors it for the cascade-style paint state.
    let app_theme = if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    };

    let mut painter = MockPainter::new();
    let chip = openapp_widgets::chip(String::from("Tag"));
    let bounds = openapp_geo::space::Rect::new(10.0, 10.0, 120.0, 32.0);
    let fixture =
        openapp_widgets_testkit::PaintFixture::new(&app_theme).pseudo_state(pseudo::FOCUS);
    openapp_widgets_testkit::paint_prepared_fixture((&chip, bounds, &fixture), &mut painter);
    // The focus ring is the OPAQUE blue-dominant StrokeRrect (focus-outline:
    // `defaults::focus_outline`). The default Chip strokes no other border,
    // so the accent is unambiguous.
    let want_alpha = 0xFF;
    for call in &painter.calls {
        if let PaintCall::StrokeRrect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            if c.a() == want_alpha && c.b() > c.r() && c.b() > c.g() {
                return *c;
            }
        }
    }
    panic!(
        "[P4.9.9 T2] focus-ring accent stroke (StrokeRrect, opaque alpha \
         {want_alpha}, blue-dominant) NOT found among the focused chip's paint \
         primitives: {:?}",
        painter.calls
    );
}

// SEAM-TEST-TAXONOMY: kind=ship-gate; cell=tint-1 × D3 × L4; mechanism=defaults::focus_outline exact ring color reaches the painted ring stroke; AP18=swap the theme the ring reads (pseudo_state_paint::default_focus_ring)
/// **T2 — the `defaults::focus_outline` ring color, exact per theme.**
#[test]
fn tint_focus_ring_exact_accent_per_theme() {
    common::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let light = captured_focus_ring_color(false);
            let dark = captured_focus_ring_color(true);

            // Exact ring per theme — pins the painted VALUE to the ONE derivation
            // (`defaults::focus_outline`), not just `light != dark`.
            let want_light = openapp_style::defaults::focus_outline(&Theme::light())
                .resolve(&Theme::light())
                .color;
            let want_dark = openapp_style::defaults::focus_outline(&Theme::dark())
                .resolve(&Theme::dark())
                .color;
            assert_ne!(want_light, want_dark, "setup: the two stock rings differ");
            assert_eq!(
                (light.r(), light.g(), light.b()),
                (want_light.r(), want_light.g(), want_light.b()),
                "[P4.9.9 T2 / tint-1] LIGHT theme focus ring MUST paint the light \
                 `defaults::focus_outline` color. Got #{:02X}{:02X}{:02X}. AP#18: a \
                 mode swap makes the light ring sample the DARK ring → RED.",
                light.r(),
                light.g(),
                light.b()
            );
            assert_eq!(
                (dark.r(), dark.g(), dark.b()),
                (want_dark.r(), want_dark.g(), want_dark.b()),
                "[P4.9.9 T2 / tint-1] DARK theme focus ring MUST paint the dark \
                 `defaults::focus_outline` color. Got #{:02X}{:02X}{:02X}. AP#18: a \
                 mode swap makes the dark ring sample the LIGHT ring → RED.",
                dark.r(),
                dark.g(),
                dark.b()
            );

            // Accent legibility sub-assert (D3, cite P4.9.8 pattern): the ring
            // accent renders at legible contrast against the THEME backdrop it
            // actually paints over in each theme (light ring over the light
            // backdrop #F5F5F7; dark ring over the dark backdrop #1E1E1E).
            // P4.9.8 owns `region_contrast_ratio`; we apply its
            // luminance-contrast shape directly on the exact accent vs the
            // resolved theme background. The 3:1 floor is the WCAG 2.1
            // non-text / UI-component contrast minimum (SC 1.4.11) — the right
            // floor for a focus indicator, distinct from P4.9.8's 4.5:1
            // normal-text floor.
            const UI_COMPONENT_CONTRAST_FLOOR: f64 = 3.0;
            for (name, ring, backdrop) in [
                ("light", light, palette::NEUTRAL_BACKDROP_LIGHT),
                ("dark", dark, palette::NEUTRAL_BACKDROP_DARK),
            ] {
                let ratio = ring.contrast_against(backdrop);
                assert!(
                    ratio >= UI_COMPONENT_CONTRAST_FLOOR,
                    "[P4.9.9 T2 / tint-1 / D3 accent-legibility] the {name} focus-ring \
                     accent (#{:02X}{:02X}{:02X}) MUST render at legible contrast \
                     against the {name} theme backdrop (#{:02X}{:02X}{:02X}) — got \
                     {ratio:.2}:1, need >= {UI_COMPONENT_CONTRAST_FLOOR}:1 (WCAG 2.1 \
                     SC 1.4.11 UI-component floor). Cites P4.9.8's \
                     `region_contrast_ratio` application pattern.",
                    ring.r(),
                    ring.g(),
                    ring.b(),
                    backdrop.r(),
                    backdrop.g(),
                    backdrop.b(),
                );
            }
        });
    });
}
