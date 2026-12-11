//! P4.22-fix1 — V-22 PNG goldens for Badge pseudo-states.
//!
//! Per §3.15: Badge is non-interactive — all 4 states are AP#11
//! (regression-pin only; 6 of 8 cells paint-equivalent per spec).

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::SignalScope;
use openapp_style::Theme;
use openapp_widget::{pseudo, Widget};

#[allow(unused_imports)]
use crate::common;
use common::{b1_content_bounds, on_main, paint_into_mock, painted_own_content};

const SURFACE_W: u32 = 240;
const SURFACE_H: u32 = 120;

/// Paint `widget` in pseudo-state `bit` over a mid-grey backdrop.
fn paint_into<W>(
    painter: &mut dyn Painter,
    widget: &W,
    bit: openapp_widget::PseudoBits,
    app_theme: &Theme,
) where
    W: Widget + 'static,
{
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
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 10.0),
        size: Size {
            width: 200.0,
            height: 80.0,
        },
    };
    let fixture = openapp_widgets_testkit::PaintFixture::new(app_theme).pseudo_state(bit);
    openapp_widgets_testkit::paint_prepared_fixture((widget, bounds, &fixture), painter);
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=golden-pixel; mechanism=arena.pseudo_state_bits(id); SEAM-WITNESS-REVERT-ENV=mutate-pseudo-bit-to-zero
#[test]
fn p4_22_v22_badge_pseudo_states_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                // P5.7 p57-10: the resolved `Theme` for the HARNESS ATTACH
                // (feeds the converted Badge default-fill mode read).
                let app_theme = if theme_dark {
                    Theme::dark()
                } else {
                    Theme::light()
                };

                let build = || openapp_widgets::Badge::count(5u32);

                // P4.9.1 pg-1 (A1) — ENFORCE the verdict:
                // a committed-PNG drift / paint regression now panics.
                // AP#18 revert-replay: channel-shift the committed PNG → RED.
                let name = format!("p4_22/badge/idle_{tname}");
                assert_painted_goldens(
                    &name,
                    (SURFACE_W, SURFACE_H),
                    GoldenMode::LocalChange,
                    |p| paint_into(p, &build(), 0, &app_theme),
                )
                .unwrap_or_else(|e| panic!("{name}: {e}"));

                // All AP#11 per §3.2: regression-pin only.
                for (bit, state) in [
                    (pseudo::HOVER, "hover"),
                    (pseudo::PRESSED, "pressed"),
                    (pseudo::FOCUS, "focus"),
                    (pseudo::DISABLED, "disabled"),
                ] {
                    // P4.9.1 pg-1 (A1) — ENFORCE the verdict.
                    let name = format!("p4_22/badge/{state}_{tname}");
                    assert_painted_goldens(
                        &name,
                        (SURFACE_W, SURFACE_H),
                        GoldenMode::LocalChange,
                        |p| paint_into(p, &build(), bit, &app_theme),
                    )
                    .unwrap_or_else(|e| panic!("{name}: {e}"));
                }
            }
        });
    });
}

// P4.9.1 pg-2 (B1) — real paint-content witness for the bare `badge` cell.
// SEAM-TEST-TAXONOMY: mechanism-witness
//
// The badge suite carries ZERO behavioral assertion beyond the (now
// enforced) golden. B1 pins that Badge::paint emitted its OWN content — the
// red pill rrect + the count glyph — through MockPainter vector capture.
//
// AP#18 revert-replay: revert `Badge::paint` to a no-op (early `return`) →
// `mock.calls` empty → `painted_own_content` false → RED.
#[test]
fn widget_paints_own_content_badge() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            // Paint the badge at its intrinsic size anchored well inside the
            // bounds so its pill + glyph land strictly inside (the badge is a
            // compact pill, not a full-bounds widget).
            let bounds = b1_content_bounds();
            let badge = openapp_widgets::Badge::count(5u32);
            let mock = paint_into_mock(&badge, bounds);
            assert!(
                painted_own_content(&mock, bounds),
                "P4.9.1 B1 — Badge::paint must emit its own content (the count \
                 pill rrect + the `5` glyph), captured via MockPainter. \
                 Recorded {} call(s). If empty, the paint body was reverted to \
                 a no-op (AP#18).",
                mock.calls.len()
            );
        });
    });
}
