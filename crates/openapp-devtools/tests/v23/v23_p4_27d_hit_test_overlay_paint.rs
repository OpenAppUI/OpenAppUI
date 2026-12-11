//! P4.27d Sub-E ship-gate — V-23 PNG goldens for `HitTestOverlay::paint`.
//!
//! Mirror of `v23_p4_27d_fps_overlay_paint.rs` for the HitTest
//! overlay. 4 PNG goldens per overlay (2 themes × 2 enabled states):
//!
//! - `disabled_light.png` / `disabled_dark.png` — overlay toggle off,
//!   surface shows only the gray test backdrop (BC #4 zero-pixel-drift
//!   witness).
//! - `enabled_light.png` / `enabled_dark.png` — overlay toggle on
//!   with synthetic pointer dispatch + widget::handle spans populated;
//!   the surface shows colored rectangles atop the inspected widget's
//!   bounds + the "HitTest: kind=..." label in the top-left corner.
//!
//! # D9 BINDING witness
//!
//! The `enabled_light.png` vs `enabled_dark.png` PNGs differ because
//! the label text color reads `ctx.theme.color` (light theme:
//! near-black; dark theme: near-white). The per-depth rectangle
//! palette is theme-independent (saturated HIG colors picked for
//! cross-theme contrast — per-maker decision documented in
//! `crate::inner::overlays`); the label divergence is the D9 BINDING
//! witness.
//!
//! # §15.7 BINDING witness
//!
//! Same shape as the FPS overlay ship-gate: overlay paints into the
//! inspected window's NativeOverlayCtx, with the test backdrop visible
//! underneath in the rendered PNG.

#![forbid(unsafe_code)]

use openapp_devtools::{install_devtools_with, DevToolsConfig};
use openapp_geo::space::{Point, Rect};
use openapp_geo::Size;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::{ComputedStyle, Theme};
use openapp_trace::{Field, FieldValue};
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

/// Populate the global DevToolsSubscriber with a synthetic pointer
/// dispatch + 3 `widget::handle` SpanEnter records the dispatch's
/// propagation_path will resolve to. Each handle span's `widget`
/// field maps to one of the test's pre-populated bounds entries.
///
/// P4.4.5 / F9: the synthesized `widget::handle` SpanEnter carries the
/// §15.3:5920 contract key `widget` (reconciled from `widget_id`),
/// matching the production emitter (dispatch.rs `invoke_handle`) AND the
/// overlay reader (`resolve_span_to_widget_id`, overlays.rs) which moved
/// in lockstep. `target_widget_ids` is a PARAMETER name, not a field key.
fn populate_synthetic_pointer_dispatch(target_widget_ids: &[u64]) {
    // Emit a `widget::handle` SpanEnter for each target widget. The
    // dispatch's propagation_path will reference these by SpanId.
    let mut span_ids = Vec::new();
    for (i, wid) in target_widget_ids.iter().enumerate() {
        let id = openapp_trace::__alloc_span_id();
        let fields: [Field<'_>; 1] = [("widget", FieldValue::U64(*wid))];
        openapp_trace::__dispatch(openapp_trace::Trace::SpanEnter {
            id,
            parent: span_ids.last().copied(),
            name: "widget::handle",
            fields: &fields,
            wall_time_ns: 1_000_000_000 + i as u64 * 1_000,
        });
        // No SpanExit — we want the SpanEnter to be discoverable in
        // the ring.
        span_ids.push(id);
    }
    // Emit an event::dispatch event with the deepest widget::handle
    // as its parent — the HitTestPane query walks the parent chain
    // back outward to build the propagation_path.
    let parent_span = span_ids.last().copied();
    let fields: [Field<'_>; 1] = [("kind", FieldValue::Str("mouse_down"))];
    openapp_trace::__dispatch(openapp_trace::Trace::Event {
        name: "event::dispatch",
        parent: parent_span,
        fields: &fields,
        wall_time_ns: 1_000_010_000,
    });
}

fn paint_into(painter: &mut dyn Painter, ht_enabled: bool, theme_dark: bool) {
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
    let (root_widget_id, _h) = arena.insert(Box::new(PlaceholderWidget));
    let (child1_id, _h) = arena.insert(Box::new(PlaceholderWidget));
    let (child2_id, _h) = arena.insert(Box::new(PlaceholderWidget));

    // Pre-populate WidgetBounds with three target rects (the HitTest
    // overlay will paint outline strokes at each).
    // These literal rectangles declare this detached fixture's native frame.
    let bounds: Vec<(openapp_geo::WidgetId, Rect<openapp_geo::space::Window>)> = vec![
        (
            root_widget_id,
            Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W as f32,
                    height: SURFACE_H as f32,
                },
            },
        ),
        (
            child1_id,
            Rect {
                origin: Point::new(60.0, 60.0),
                size: Size {
                    width: 400.0,
                    height: 200.0,
                },
            },
        ),
        (
            child2_id,
            Rect {
                origin: Point::new(140.0, 100.0),
                size: Size {
                    width: 240.0,
                    height: 120.0,
                },
            },
        ),
    ];

    if ht_enabled {
        // Emit synthetic dispatch + widget::handle spans so the
        // HitTestPane query finds a propagation path with three
        // entries.
        populate_synthetic_pointer_dispatch(&[
            child2_id.raw().get(),
            child1_id.raw().get(),
            root_widget_id.raw().get(),
        ]);
    }

    openapp_devtools::set_fps_overlay_enabled(false);
    openapp_devtools::set_hit_test_overlay_enabled(ht_enabled);

    {
        // Explicit native identity fixture; the app-theme seed matches old PaintCtx::new.
        let fixture = openapp_widget::NativeOverlayFixture::new(
            openapp_platform::WindowId::MAIN,
            bounds
                .iter()
                .find(|(id, _)| *id == root_widget_id)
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

    openapp_devtools::set_hit_test_overlay_enabled(false);
}

// SEAM-WITNESS-REVERT-ENV: UPDATE_GOLDENS=1
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=paint-pixel-witness; mechanism=HitTestOverlay::paint renders per-depth colored rectangles at each widget::handle ancestor's bounds + a kind-summary label in the inspected viewport's top-left corner when enabled; renders nothing when disabled (BC #4 zero-pixel-drift); D9 BINDING witnessed by light vs dark golden divergence (theme.color drives label fill); §15.7 BINDING witnessed by overlay paint landing on inspected viewport's PaintCtx; ap19_promoted_in=P4.27d; ap19_owner=staff; ship_audit_section=docs/build/phase4/SHIP_AUDIT.md#devtools-d9-binding
#[test]
#[rustfmt::skip]
fn p4_27d_v23_hit_test_overlay_paint_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let _ = install_devtools_with(DevToolsConfig::default());

        for theme_dark in [false, true] {
            let tname = if theme_dark { "dark" } else { "light" };

            let result = assert_painted_goldens(
                &format!("p4_27d/hit_test_overlay/disabled_{tname}"),
                (SURFACE_W, SURFACE_H),
                GoldenMode::LocalChange,
                |p| paint_into(p, false, theme_dark),
            );
            if let Err(e) = result {
                panic!(
                    "HitTestOverlay disabled_{tname} PNG golden mismatch — regenerate with \
                     `UPDATE_GOLDENS=1 cargo test -p openapp-devtools --features devtools,widget-body \
                     --test v23_p4_27d_hit_test_overlay_paint`. Error: {e}"
                );
            }

            let result = assert_painted_goldens(
                &format!("p4_27d/hit_test_overlay/enabled_{tname}"),
                (SURFACE_W, SURFACE_H),
                // P4.27d fix1: tightened from 0.10 → 0.05 to match sibling-pane
                // precedent (P4.27b + P4.27c-1 + P4.27c-2 all use 0.05). Load-
                // bearing functional witness remains the P4.26m
                // `p4_26m_red_overlays_render::hit_test_overlay_when_enabled_renders_widget_bounds`
                // mechanism-witness test.
                GoldenMode::LocalChange,
                |p| paint_into(p, true, theme_dark),
            );
            if let Err(e) = result {
                panic!(
                    "HitTestOverlay enabled_{tname} PNG golden mismatch — regenerate with \
                     `UPDATE_GOLDENS=1 cargo test -p openapp-devtools --features devtools,widget-body \
                     --test v23_p4_27d_hit_test_overlay_paint`. Error: {e}"
                );
            }
        }
    });
}
