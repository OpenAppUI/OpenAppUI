//! BEHAVIORAL WITNESS — DisclosureGroup body reaches its natural height when
//! expanded, asserted on the widget's INTERNAL animated height (NO pixel
//! readback), so it is immune to real-Skia GPU-readback timing.
//!
//! A `SolidBody` leaf of a KNOWN natural height (`BODY_H`) is expanded through
//! the PRODUCTION path (header MouseUp click, reduce-motion ON so the connected
//! expand animation snaps in bounded ticks). After settling, the live
//! arena-resident group is downcast back out and its `__current_height_for_test`
//! (the animation value driving the visible body band) must equal `BODY_H` — the
//! natural-body re-home landing on the real content height, not 0 (collapse) and
//! not the `__lay_out_children` cap. Companion to the pixel-level
//! `disclosure_natural_body_height_correctness.rs`; this one has no readback so
//! it is the deterministic, load-robust guard.
//!
//! macOS-gated because the harness paints into a real Skia surface (no readback).

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp, WidgetArena};
use openapp_widgets::{column, DisclosureGroup};

const WINDOW_SIZE: Size = Size {
    width: 320.0,
    height: 400.0,
};
const BODY_H: f32 = 120.0;
const BODY_COLOR: Color = Color::rgba(0xE0, 0x20, 0x20, 0xFF);

struct SolidBody;
impl Renderable for SolidBody {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(BODY_COLOR));
    }
}
impl Widget for SolidBody {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SolidBody"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: width.unwrap_or(WINDOW_SIZE.width),
                    height: BODY_H,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

fn build_app() -> (WidgetApp, Signal<bool>) {
    let expanded: Signal<bool> = Signal::new(false);
    let dg = openapp_widget::build_arena::paint_build(|| {
        DisclosureGroup::new("Section", expanded.clone()).body(SolidBody)
    });
    let root = move || WidgetApp::root(column().child(dg));
    (WidgetApp::new_once(root), expanded)
}

fn collect_id_to_type(arena: &WidgetArena, root: WidgetId) -> Vec<(WidgetId, &'static str)> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if let Some(w) = arena.get(id) {
            out.push((id, w.type_name()));
            let mut ch = Vec::new();
            w.children(&mut ch);
            stack.extend(ch);
        }
    }
    out
}

/// (current animated height, measured intrinsic, is_animating) of the live DG.
fn live_state(harness: &HeadlessHarness<WidgetApp>) -> (f32, f32, bool) {
    let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let root = runtime.root().unwrap();
    let dg_id = collect_id_to_type(&arena, root)
        .into_iter()
        .find(|(_, n)| *n == "DisclosureGroup")
        .map(|(id, _)| id)
        .expect("DisclosureGroup in arena");
    let dg = (arena.get(dg_id).unwrap() as &dyn std::any::Any)
        .downcast_ref::<DisclosureGroup>()
        .expect("downcast");
    (
        dg.__current_height_for_test(),
        dg.__measured_body_height_for_test(),
        dg.__is_animating_for_test(),
    )
}

#[test]
fn disclosure_body_animated_height_reaches_natural_no_pixels() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);

        let (app, expanded) = build_app();
        let mut harness = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;

            let pos = Point::new(40.0, 16.0);
            harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            harness.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 6;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(expanded.peek(), "header click expanded the group");

        // NO pixel readback — read the widget's real internal animated height.
        let (cur_h, meas_h, animating) = live_state(&harness);
        assert!(
            (cur_h - BODY_H).abs() <= 1.0,
            "animated height must reach natural BODY_H={} under reduce-motion snap; \
             got current_height={} (measured={}, animating={}). If current_height=0 \
             the WIDGET collapsed (real bug); if ~{} the widget is fine and the \
             pixel-test fragility is a GPU-readback race.",
            BODY_H,
            cur_h,
            meas_h,
            animating,
            BODY_H
        );
    });
}
