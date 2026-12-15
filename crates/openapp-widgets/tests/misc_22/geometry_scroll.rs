//! Scroll viewport metrics and thumb interaction are ready without painting.
use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{FieldTag, SignalRuntime};
use openapp_widget::Runtime;
use openapp_widgets::{scroll_area, ScrollController};
use std::num::NonZeroU64;

#[test]
fn mounted_scrollbar_drag_uses_prepared_viewport_before_first_paint() {
    openapp_widgets_testkit::on_main(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x7340).unwrap()));
        let controller = runtime.scope_run(ScrollController::new);
        let area = runtime.scope_run(|| {
            scroll_area(openapp_widgets_testkit::test_box(100.0, 1000.0))
                .with_controller(controller.clone())
        });
        let (id, _) = runtime.insert_dyn_scoped(Box::new(area));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 100.0,
            height: 200.0,
        });
        assert_eq!(
            controller.viewport_size_signal().peek(),
            Size {
                width: 100.0,
                height: 200.0
            }
        );
        assert_eq!(controller.content_size_signal().peek().height, 1000.0);
        // 200px track, 40px thumb, 800px scroll range: 40px thumb motion
        // corresponds to 200px content motion, independently of production helpers.
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(94.0, 20.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(94.0, 60.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert!((controller.offset_signal().peek().y - 200.0).abs() < 0.01);
    });
}

#[test]
fn unchanged_scroll_preparation_does_not_emit_dependency_invalidations() {
    openapp_widgets_testkit::on_main(|| {
        let owner = 0x7341;
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(owner).unwrap()));
        let controller = runtime.scope_run(ScrollController::new);
        let area = runtime.scope_run(|| {
            scroll_area(openapp_widgets_testkit::test_box(100.0, 1000.0))
                .with_controller(controller.clone())
        });
        let (id, _) = runtime.insert_dyn_scoped(Box::new(area));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 100.0,
            height: 200.0,
        });
        {
            let _owner = SignalRuntime::push_subscription_owner(owner);
            SignalRuntime::subscribe_widget(
                id,
                controller.viewport_size_signal(),
                FieldTag::PaintOnly,
            );
            SignalRuntime::subscribe_widget(
                id,
                controller.content_size_signal(),
                FieldTag::PaintOnly,
            );
            SignalRuntime::subscribe_widget(id, controller.offset_signal(), FieldTag::PaintOnly);
        }
        runtime.prepare_geometry();
        let before = SignalRuntime::widget_invalidation_revision(Some(owner), id);
        runtime.prepare_geometry();
        runtime.prepare_geometry();
        assert_eq!(
            SignalRuntime::widget_invalidation_revision(Some(owner), id),
            before
        );
    });
}
