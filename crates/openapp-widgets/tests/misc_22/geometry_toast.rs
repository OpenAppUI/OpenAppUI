//! Ordinary detached presenters participate in the same prepare-before-input boundary.
use openapp_geo::{Point, Size};
use openapp_platform::{CursorIcon, Modifiers, MouseButton, WindowId};
use openapp_widget::{Styled, WidgetApp};
use openapp_widgets::{Toast, ToastQueue};
use std::{cell::Cell, rc::Rc, time::Duration};

#[test]
fn toast_action_is_hittable_before_any_paint_and_dismissal_removes_it() {
    openapp_widgets_testkit::on_main(|| {
        let queue = ToastQueue::new();
        let presenter = queue.clone();
        let mut app = {
            let detached_app = WidgetApp::new(|| {
                WidgetApp::root(openapp_widgets::container().cursor(CursorIcon::IBeam))
            });
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(
                receiving_window,
                openapp_widget::OverlayOrigin::Window,
                move || presenter,
            )
        };
        let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        let actions = Rc::new(Cell::new(0));
        let called = actions.clone();
        let _action_subscription = runtime.scope_run(|| {
            let toast = Toast::message("Saved").action("Undo");
            let subscription = toast
                .action_activated()
                .subscribe(move |_| called.set(called.get() + 1));
            queue.push(toast);
            subscription
        });
        // Reconcile the queued row under its mount scope before advancing its
        // animation. This is geometry-only; no painter has been constructed.
        runtime.drive_reactive_rebuilds_for_test_support();
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        runtime.advance_animations(Duration::from_millis(300));
        // Resting bottom-trailing pill is [464,784) × [528,584), with
        // its action in the final80px. No painter has been constructed.
        for (pos, expected) in [
            (Point::new(100.0, 100.0), CursorIcon::IBeam),
            (Point::new(500.0, 556.0), CursorIcon::Default),
            (Point::new(750.0, 556.0), CursorIcon::Pointer),
        ] {
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(runtime.last_resolved_cursor(), expected);
        }
        let press = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(750.0, 556.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        runtime.dispatch_event(&press);
        openapp_signals::SignalRuntime::flush(); // Event delivery; no painting.
        assert_eq!(actions.get(), 1);
        assert_eq!(queue.visible_count(), 0);
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(750.0, 556.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            runtime.last_resolved_cursor(),
            CursorIcon::IBeam,
            "dismissed overlay stops contributing a cursor"
        );
        runtime.dispatch_event(&press);
        openapp_signals::SignalRuntime::flush(); // Event delivery; no painting.
        assert_eq!(
            actions.get(),
            1,
            "dismissed geometry cannot retain the action target"
        );
    });
}
