use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::LayoutDirection;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{EventCtx, GeometryBinding, Widget};
fn press(w: &dyn Widget, p: Point<Committed>) -> openapp_platform::EventResult {
    let scope = openapp_signals::SignalScope::new();
    let mut stack = openapp_widget::InterceptionStack::new();
    let mut effects = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut stack, &mut effects);
    w.handle(
        &mut ctx,
        &openapp_platform::input_recipe::MouseDown {
            pos: p,
            button: openapp_platform::MouseButton::Left,
            click_count: 1,
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
    )
}
#[test]
fn flame_chrome_uses_current_offset_owner_before_any_paint_and_after_resize() {
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let pane = openapp_devtools::FrameFlameGraphPane::new();
            let bounds = Signal::new(Some(Rect::new(80.0, 120.0, 800.0, 400.0)));
            let direction = Signal::new(LayoutDirection::Ltr);
            let _binding = pane.geometry().unwrap().bind(GeometryBinding::detached(
                bounds.read_only(),
                direction.read_only(),
            ));
            SignalRuntime::settle_derived();
            let chip = pane.mode_chip_rect(openapp_devtools::FlameMode::Timeline);
            assert_eq!(
                press(
                    &pane,
                    Point::new(
                        80.0 + chip.origin.x + chip.size.width * 0.5,
                        120.0 + chip.origin.y + chip.size.height * 0.5
                    )
                ),
                openapp_platform::EventResult::Handled
            );
            assert_eq!(pane.flame_mode(), openapp_devtools::FlameMode::Timeline);
            let fps = pane.fps_toggle_chip_rect();
            bounds.set(Some(Rect::new(200.0, 240.0, 1100.0, 500.0)));
            SignalRuntime::settle_derived();
            let moved = pane.fps_toggle_chip_rect();
            assert_eq!(moved.origin.x, fps.origin.x + 300.0);
            assert!(!openapp_devtools::fps_overlay_enabled());
            press(
                &pane,
                Point::new(
                    200.0 + moved.origin.x + moved.size.width * 0.5,
                    240.0 + moved.origin.y + moved.size.height * 0.5,
                ),
            );
            assert!(openapp_devtools::fps_overlay_enabled());
            for _ in 0..32 {
                assert_eq!(pane.fps_toggle_chip_rect(), moved);
            }
        })
    });
}
