//! P4.27d Sub-E ship-gate — V-23 PNG goldens for `FpsOverlay::paint`.
//!
//! Mirrors the harness shape of the P4.27c-2 stateful-pane ship-gates
//! (see `v23_p4_27c_2_dirty_diff_pane_pseudo_states.rs`) — V-22/V-23
//! pattern with 4 PNG goldens per overlay (2 themes × 2 enabled
//! states):
//!
//! - `disabled_light.png` / `disabled_dark.png` — overlay toggle off,
//!   surface shows only the gray test backdrop (BC #4 zero-pixel-drift
//!   witness — the overlay paint pass short-circuits when both toggles
//!   are off; the surface stays identical to the no-DevTools baseline).
//! - `enabled_light.png` / `enabled_dark.png` — overlay toggle on
//!   with synthetic 60Hz frame data populated; the surface shows the
//!   FPS histogram in the top-right corner + the 16.6ms reference line
//!   + the "FPS NN" label.
//!
//! # D9 BINDING witness
//!
//! The `enabled_light.png` vs `enabled_dark.png` PNGs differ
//! structurally (bar fill color reads `ctx.theme.color` — light theme:
//! near-black; dark theme: near-white). The PNG hash divergence is the
//! D9 BINDING witness.
//!
//! # §15.7 BINDING witness
//!
//! The overlay paints into the inspected window's `NativeOverlayCtx` (passed
//! to `paint_devtools_overlays` by `Runtime::paint`). The PNG goldens
//! show the overlay bars rendered ATOP the test backdrop — the
//! backdrop is visible underneath, confirming the overlay paints last
//! (z-order) and into the inspected window's surface.

#![forbid(unsafe_code)]

use openapp_devtools::{install_devtools_with, DevToolsConfig};
use openapp_geo::space::{Point, Rect};
use openapp_geo::Size;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{PaintCtx, WidgetArena};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: u32 = 600;
const SURFACE_H: u32 = 360;

fn theme_for(is_dark: bool) -> ComputedStyle {
    let theme_obj = if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default()
            .with_background(theme_obj.background)
            .with_color(theme_obj.on_background),
    )
}

/// Stateless placeholder widget allocates a real arena identity for the
/// explicit native fixture's full-surface root record.
struct PlaceholderWidget;
impl openapp_widget::Renderable for PlaceholderWidget {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for PlaceholderWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _: &mut openapp_widget::EventCtx<'_>,
        _: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "PlaceholderWidget"
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        None
    }
}

/// Populate the global DevToolsSubscriber with synthetic 60Hz frame
/// spans so the overlay's `bars` query returns ≥60 durations. Each
/// span gets a fresh id from `__alloc_span_id` to avoid collisions
/// across test runs.
fn populate_synthetic_60hz_frames(count: u64) {
    // 16.666ms per frame.
    let dur_ns = 16_666_666_u64;
    for i in 0..count {
        let id = openapp_trace::__alloc_span_id();
        openapp_trace::__dispatch(openapp_trace::Trace::SpanEnter {
            id,
            parent: None,
            name: "frame",
            fields: &[],
            wall_time_ns: 1_000_000_000 + i * dur_ns,
        });
        openapp_trace::__dispatch(openapp_trace::Trace::SpanExit {
            id,
            duration_ns: dur_ns,
        });
    }
}

fn paint_into(painter: &mut dyn Painter, fps_enabled: bool, theme_dark: bool) {
    // Gray test backdrop matches the sibling pane goldens harness.
    painter.fill_rect(
        Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
    );

    let theme = theme_for(theme_dark);
    let mut arena = WidgetArena::new();
    let (widget_id, _h) = arena.insert(Box::new(PlaceholderWidget));

    // Declare the full native surface viewport explicitly.
    // These literal rectangles declare this detached fixture's native frame.
    let bounds: Vec<(openapp_geo::WidgetId, Rect<openapp_geo::space::Window>)> = vec![(
        widget_id,
        Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
    )];

    // For the enabled-state goldens, populate the global subscriber
    // with synthetic frame data so `FpsOverlay::bars` returns ≥60
    // durations. The disabled-state goldens skip this (no frame data
    // needed; the overlay short-circuits before reading anyway).
    if fps_enabled {
        populate_synthetic_60hz_frames(60);
    }

    openapp_devtools::set_fps_overlay_enabled(fps_enabled);
    openapp_devtools::set_hit_test_overlay_enabled(false);

    {
        // Explicit native identity fixture; the app-theme seed matches old PaintCtx::new.
        let fixture = openapp_widget::NativeOverlayFixture::new(
            openapp_platform::WindowId::MAIN,
            bounds
                .iter()
                .find(|(id, _)| *id == widget_id)
                .expect("native fixture root")
                .1,
        )
        .widget_bounds(bounds.iter().map(|(id, rect)| (*id, *rect)).collect())
        .damage_rect(None);
        fixture.paint(
            painter,
            &theme,
            &openapp_style::Theme::light(),
            openapp_devtools::overlays::paint_devtools_overlays,
        );
    }

    // Sandbox cleanup so sibling tests start with the toggle off.
    openapp_devtools::set_fps_overlay_enabled(false);
}

// SEAM-WITNESS-REVERT-ENV: UPDATE_GOLDENS=1
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=paint-pixel-witness; mechanism=FpsOverlay::paint renders frame-time histogram bars + 16.6ms reference line + FPS label in the inspected viewport's top-right corner when enabled; renders nothing when disabled (BC #4 zero-pixel-drift); D9 BINDING witnessed by light vs dark golden divergence (theme.color drives bar fill); §15.7 BINDING witnessed by overlay paint landing on inspected viewport's PaintCtx; ap19_promoted_in=P4.27d; ap19_owner=staff; ship_audit_section=docs/build/phase4/SHIP_AUDIT.md#devtools-d9-binding
#[test]
#[rustfmt::skip]
fn p4_27d_v23_fps_overlay_paint_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        // install_devtools wires the shared subscriber + the overlay-
        // paint fn-pointer. Idempotent across sibling tests.
        let _ = install_devtools_with(DevToolsConfig::default());

        for theme_dark in [false, true] {
            let tname = if theme_dark { "dark" } else { "light" };

            // Disabled state — BC #4 zero-pixel-drift witness.
            let result = assert_painted_goldens(
                &format!("p4_27d/fps_overlay/disabled_{tname}"),
                (SURFACE_W, SURFACE_H),
                GoldenMode::LocalChange,
                |p| paint_into(p, false, theme_dark),
            );
            if let Err(e) = result {
                panic!(
                    "FpsOverlay disabled_{tname} PNG golden mismatch — regenerate with \
                     `UPDATE_GOLDENS=1 cargo test -p openapp-devtools --features devtools,widget-body \
                     --test v23_p4_27d_fps_overlay_paint`. Error: {e}"
                );
            }

            // Enabled state — D9 BINDING witness via theme color.
            let result = assert_painted_goldens(
                &format!("p4_27d/fps_overlay/enabled_{tname}"),
                (SURFACE_W, SURFACE_H),
                // P4.27d fix1: tightened from 0.10 → 0.05 to match sibling-pane
                // precedent (P4.27b + P4.27c-1 + P4.27c-2 all use 0.05). The
                // 0.10 threshold was too loose; cold verifier
                // a813f181c7dbf4962 demonstrated `fill_rect` reverts on the
                // FPS bars still passed at 0.10. Note: the load-bearing
                // functional witness remains the P4.26m
                // `p4_26m_red_overlays_render::fps_overlay_when_enabled_paints_bars_in_inspected_window`
                // mechanism-witness test (counts widget_kind="FpsOverlay"
                // SpanEnter records); this V-23 PNG is the smoke-test
                // complement.
                GoldenMode::LocalChange,
                |p| paint_into(p, true, theme_dark),
            );
            if let Err(e) = result {
                panic!(
                    "FpsOverlay enabled_{tname} PNG golden mismatch — regenerate with \
                     `UPDATE_GOLDENS=1 cargo test -p openapp-devtools --features devtools,widget-body \
                     --test v23_p4_27d_fps_overlay_paint`. Error: {e}"
                );
            }
        }
    });
}
