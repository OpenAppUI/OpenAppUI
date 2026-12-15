//! P4.22-fix1 — V-22 PNG goldens for DisclosureGroup pseudo-states.
//!
//! Per §3.15: HOVER = AP#15 BINDING (header hover defect);
//! PRESSED, FOCUS, DISABLED = AP#11.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{pseudo, Widget};
use openapp_widgets::DisclosureGroup;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 120;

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

fn paint_to_surface<W>(
    widget: W,
    bit: openapp_widget::PseudoBits,
    app_theme: &Theme,
) -> skia_safe::Surface
where
    W: Widget + 'static,
{
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    paint_into(&mut painter, &widget, bit, app_theme);
    drain_test_painter(painter).expect("surface")
}

fn read_buf(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let w = surface.width();
    let h = surface.height();
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let row = (w * 4) as usize;
    let ok = surface.read_pixels(&info, &mut buf, row, (0, 0));
    assert!(ok, "read_pixels failed");
    buf
}

const AP15_DELTA_FLOOR: usize = 500;

fn assert_ap15_differential(widget: &str, state: &str, theme: &str, idle: &[u8], engaged: &[u8]) {
    let d = idle
        .iter()
        .zip(engaged.iter())
        .filter(|(a, b)| a != b)
        .count();
    // P4.9.1 pg-2 (B2) — BOUNDED differential (replaces the weak `d > 0`).
    // The engaged-vs-idle differing-pixel count must clear a per-state floor
    // so a single-pixel anti-alias jitter no longer satisfies the witness.
    // Measured real per-state deltas are >=3276 px (focus-ring band) up to
    // >47k (whole-widget overlay); AP15_DELTA_FLOOR=500 sits ~6x above the
    // smallest real delta and ~50x above AA noise. AP#18: shrink the engaged
    // delta to ~1 px (near-identical engaged surface) -> RED where `d>0` was
    // GREEN.
    assert!(
        d >= AP15_DELTA_FLOOR,
        "{widget} / {state} / {theme}: AP#15 BINDING (P4.9.1 B2 bounded) — paint \
         body did NOT differentiate the engaged pseudo-state from idle by \
         the per-state floor: differing_pixels={d} < \
         AP15_DELTA_FLOOR={floor}. A `d>0`-passing one-pixel jitter is NOT \
         a witness that the pseudo-state reached the visual. Per P4.22 §3.15.",
        floor = AP15_DELTA_FLOOR,
    );
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=golden-pixel; mechanism=arena.pseudo_state_bits(id); SEAM-WITNESS-REVERT-ENV=mutate-pseudo-bit-to-zero
#[test]
fn p4_22_v22_disclosure_group_pseudo_states_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                // P5.7 p57-11: the resolved `Theme` for the HARNESS ATTACH
                // (feeds the converted chrome/ring mode read).
                let app_theme = if theme_dark {
                    Theme::dark()
                } else {
                    Theme::light()
                };

                let expanded: Signal<bool> = Signal::new(false);
                let build = || DisclosureGroup::new("Section", expanded.clone());

                let mut idle_surface = paint_to_surface(build(), 0, &app_theme);
                let idle_buf = read_buf(&mut idle_surface);
                // P4.9.1 pg-1 (A1) — ENFORCE the verdict:
                // a committed-PNG drift / paint regression now panics.
                // AP#18 revert-replay: channel-shift the committed PNG → RED.
                let name = format!("p4_22/disclosure_group/idle_{tname}");
                assert_painted_goldens(
                    &name,
                    (SURFACE_W as u32, SURFACE_H as u32),
                    GoldenMode::LocalChange,
                    |p| paint_into(p, &build(), 0, &app_theme),
                )
                .unwrap_or_else(|e| panic!("{name}: {e}"));

                for (bit, state, is_ap15) in [
                    (pseudo::HOVER, "hover", true),
                    (pseudo::PRESSED, "pressed", false),
                    (pseudo::FOCUS, "focus", false),
                    (pseudo::DISABLED, "disabled", false),
                ] {
                    let mut surf = paint_to_surface(build(), bit, &app_theme);
                    if is_ap15 {
                        let eng_buf = read_buf(&mut surf);
                        assert_ap15_differential(
                            "DisclosureGroup",
                            state,
                            tname,
                            &idle_buf,
                            &eng_buf,
                        );
                    }
                    // P4.9.1 pg-1 (A1) — ENFORCE the verdict.
                    let name = format!("p4_22/disclosure_group/{state}_{tname}");
                    assert_painted_goldens(
                        &name,
                        (SURFACE_W as u32, SURFACE_H as u32),
                        GoldenMode::LocalChange,
                        |p| paint_into(p, &build(), bit, &app_theme),
                    )
                    .unwrap_or_else(|e| panic!("{name}: {e}"));
                }
            }
        });
    });
}
