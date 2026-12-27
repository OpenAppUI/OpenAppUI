//! Heat 1 lane A — U5-2 a+b: the runtime hold lifecycle is the ONLY route to
//! `Widget::cancel_pointer_gesture`.
//!
//! - PointerCancelled retires the hold through `cancel_pointer_gesture` and is
//!   no longer dispatched to the captured widget's `handle` (the second,
//!   event-shaped cancel door the four pull editors armed).
//! - NEW arm: a widget focus-out of the hold owner retires the hold (it
//!   replaces the editors' C7 `FocusLost → stop_drag` copies).
//!
//! The probe takes its hold with the existing `hold_cursor_until_release`, so
//! this module compiles at base; the cursorless door is pinned in
//! `behav_h1_u5_2_cursorless_hold` (compile-gated until `hold_pointer_gesture`).

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{CursorIcon, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_test_worker::on_main;
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, Widget, WidgetApp};

#[derive(Default)]
struct Log {
    id: Cell<Option<WidgetId>>,
    cancellations: Cell<usize>,
    pointer_cancelled_deliveries: Cell<usize>,
    mouse_moves: Cell<usize>,
}

struct Probe(Rc<Log>);
impl Renderable for Probe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Probe {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn capture(
        &self,
        _: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(event, UiEvent::PointerCancelled) {
            self.0
                .pointer_cancelled_deliveries
                .set(self.0.pointer_cancelled_deliveries.get() + 1);
        }
        EventResult::Ignored
    }
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::MouseDown {
                button: MouseButton::Left,
                ..
            } => {
                self.0.id.set(ctx.widget_id());
                ctx.hold_cursor_until_release(CursorIcon::EwResize);
                EventResult::Handled
            }
            UiEvent::PointerCancelled => {
                self.0
                    .pointer_cancelled_deliveries
                    .set(self.0.pointer_cancelled_deliveries.get() + 1);
                EventResult::Handled
            }
            UiEvent::MouseMove { .. } => {
                self.0.mouse_moves.set(self.0.mouse_moves.get() + 1);
                EventResult::Handled
            }
            UiEvent::MouseUp { .. } => EventResult::Handled,
            _ => EventResult::Ignored,
        }
    }
    fn cancel_pointer_gesture(&self) {
        self.0.cancellations.set(self.0.cancellations.get() + 1);
    }
}

type Harness = openapp_platform::headless::HeadlessHarness<WidgetApp>;

fn pressed() -> (Harness, Rc<Log>) {
    let log = Rc::new(Log::default());
    let probe = Probe(log.clone());
    let mut h = openapp_widget::test_support::MountSpec::new(Size {
        width: 200.0,
        height: 100.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || WidgetApp::root(probe)));
    for _ in 0..3 {
        let _ = h.tick();
    }
    let at = openapp_geo::space::Point::new(20.0, 20.0);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: at,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: at,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = h.tick();
    assert!(log.id.get().is_some(), "premise: the probe took the press");
    (h, log)
}

#[test]
fn pointer_cancelled_reaches_the_hold_owner_only_through_cancel_pointer_gesture() {
    on_main(|| {
        let (mut h, log) = pressed();
        h.dispatch_event(&UiEvent::PointerCancelled);
        let _ = h.tick();
        assert_eq!(
            log.cancellations.get(),
            1,
            "the runtime hold retires the gesture exactly once"
        );
        assert_eq!(
            log.pointer_cancelled_deliveries.get(),
            0,
            "U5-2: PointerCancelled is retired by the runtime hold; dispatching it to the captured widget's \
             capture/handle is the second cancel door and is tombstoned"
        );
    });
}

#[test]
fn widget_focus_out_of_the_hold_owner_cancels_the_gesture() {
    on_main(|| {
        let (mut h, log) = pressed();
        let id = log.id.get().unwrap();
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("main runtime")
            .set_focus(Some(id));
        let _ = h.tick();
        assert_eq!(
            log.cancellations.get(),
            0,
            "focusing the hold owner itself does not cancel its gesture"
        );
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("main runtime")
            .blur();
        let _ = h.tick();
        assert_eq!(
            log.cancellations.get(),
            1,
            "U5-2 (new arm): a widget focus-out of the hold owner retires the hold through \
             cancel_pointer_gesture (replaces the editors' C7 FocusLost stop_drag copies)"
        );
    });
}

// Window focus loss can be followed by release in another application, so this
// window never receives the matching MouseUp. Its cancellation must retire the
// ordinary press capture and pseudo-state as well as the widget's explicit hold.
#[test]
fn window_focus_loss_releases_press_capture_before_pointer_returns() {
    on_main(|| {
        let (mut h, log) = pressed();
        let outside = openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(500.0, 500.0),
            modifiers: Modifiers::NONE,
        }
        .build();
        let before = log.mouse_moves.get();
        h.dispatch_event(&outside);
        assert_eq!(
            log.mouse_moves.get(),
            before + 1,
            "premise: the live press captures moves outside the 200x100 root"
        );

        h.dispatch_event(&UiEvent::FocusLost);
        assert_eq!(
            log.cancellations.get(),
            1,
            "window blur must retire the widget's explicit hold exactly once"
        );
        h.dispatch_event(&UiEvent::FocusGained);
        let before_return = log.mouse_moves.get();
        h.dispatch_event(&outside);
        assert_eq!(log.mouse_moves.get(), before_return,
            "after blur and release elsewhere, returning pointer motion must not reach the old press target");
    });
}

#[test]
fn window_focus_loss_clears_pointer_active_state_without_mouse_up() {
    on_main(|| {
        let (mut h, log) = pressed();
        let id = log.id.get().unwrap();
        let before = h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("main runtime")
            .arena()
            .pseudo_state_bits(id);
        assert_ne!(
            before & openapp_widget::pseudo::ACTIVE,
            0,
            "premise: the held press has active pseudo-state"
        );

        h.dispatch_event(&UiEvent::FocusLost);
        assert_eq!(
            log.cancellations.get(),
            1,
            "window blur must retire the widget's explicit hold exactly once"
        );
        let after = h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("main runtime")
            .arena()
            .pseudo_state_bits(id);
        assert_eq!(after & openapp_widget::pseudo::ACTIVE, 0,
            "window blur must clear active styling even when the release goes to another application");
    });
}
