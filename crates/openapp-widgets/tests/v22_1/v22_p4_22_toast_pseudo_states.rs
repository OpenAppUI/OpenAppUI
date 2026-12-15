//! P4.22-fix1 — V-22 PNG goldens for Toast (via ToastQueue) pseudo-states.
//!
//! Per §3.15: Toast — all 4 states AP#11 (non-interactive; queue-based
//! paint, paints from overlay pass with the host's PaintCtx). The
//! pseudo-state bit is set on the host id (mirroring the mechanism-
//! witness pattern in `seam_p4_22_pseudo_state_mechanism_witness.rs`).

#![forbid(unsafe_code)]

use crate::toast_fixture::ToastFixture;
use openapp_geo::Size;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::SignalScope;
use openapp_style::Theme;
use openapp_widget::pseudo;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: u32 = 240;
const SURFACE_H: u32 = 120;

fn paint_toast_into(painter: &mut dyn Painter, bit: openapp_widget::PseudoBits, app_theme: &Theme) {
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
    let queue = openapp_widgets::ToastQueue::new();
    queue.push(openapp_widgets::Toast::info("Hello"));

    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32);
    // Preserve the fixture's pinned slide sample; no animation clock advances here.
    queue.set_viewport_size(bounds.size);
    queue.pin_slide_coordinate_for_test(0, 0.0);
    let mut mounted = ToastFixture::with_host_states(queue, bounds, app_theme, bit);
    mounted.draw(painter);
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=golden-pixel; mechanism=arena.pseudo_state_bits(id); SEAM-WITNESS-REVERT-ENV=mutate-pseudo-bit-to-zero
#[test]
fn p4_22_v22_toast_pseudo_states_goldens() {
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

                // P4.9.1 pg-1 (A1) — ENFORCE the verdict:
                // a committed-PNG drift / paint regression now panics.
                // AP#18 revert-replay: channel-shift the committed PNG → RED.
                let name = format!("p4_22/toast/idle_{tname}");
                assert_painted_goldens(
                    &name,
                    (SURFACE_W, SURFACE_H),
                    GoldenMode::LocalChange,
                    |p| paint_toast_into(p, 0, &app_theme),
                )
                .unwrap_or_else(|e| panic!("{name}: {e}"));

                // All AP#11 per §3.12.
                for (bit, state) in [
                    (pseudo::HOVER, "hover"),
                    (pseudo::PRESSED, "pressed"),
                    (pseudo::FOCUS, "focus"),
                    (pseudo::DISABLED, "disabled"),
                ] {
                    // P4.9.1 pg-1 (A1) — ENFORCE the verdict.
                    let name = format!("p4_22/toast/{state}_{tname}");
                    assert_painted_goldens(
                        &name,
                        (SURFACE_W, SURFACE_H),
                        GoldenMode::LocalChange,
                        |p| paint_toast_into(p, bit, &app_theme),
                    )
                    .unwrap_or_else(|e| panic!("{name}: {e}"));
                }
            }
        });
    });
}

#[test]
fn mounted_toast_pill_uses_clamped_row_content_width_before_first_paint() {
    on_main(|| {
        for (width, expected_width) in [(240.0, 208.0), (500.0, 320.0)] {
            let queue = openapp_widgets::ToastQueue::new();
            queue.push(openapp_widgets::Toast::info("Hello"));
            let viewport = openapp_geo::Rect::new(0.0, 0.0, width, 120.0);
            queue.set_viewport_size(viewport.size);
            queue.pin_slide_coordinate_for_test(0, 0.0);
            let fixture = ToastFixture::new(queue, viewport, &Theme::light());
            let pills = fixture.pill_ids();
            assert_eq!(pills.len(), 1, "the real queue must mount exactly one pill");
            let actual = fixture
                .runtime()
                .native_allocation_for_test(pills[0])
                .expect("published pill allocation");
            assert_eq!(
                actual,
                openapp_geo::Rect::new(0.0, 48.0, expected_width, 56.0),
                "first-layout allocation must retain the clamped width and pinned coordinate"
            );
            assert_eq!(
                fixture.slide_in_value(0),
                Some(0.0),
                "layout must not advance the pinned slide"
            );
        }
    });
}
