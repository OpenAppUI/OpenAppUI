//! Heat 1 lane A — U5-2 a: `EventCtx::hold_pointer_gesture()` is the one
//! gesture hold; the cursor is optional on it.
//!
//! COMPILE-GATED: registered in `main.rs` by the U5-2 implementation commit
//! (the door does not exist at base).
//!
//! - A cursorless hold is a real hold: PointerCancelled and a positionless
//!   release both reach `cancel_pointer_gesture`.
//! - Cursor resolution is gated on "held cursor present", not "any hold": a
//!   widget holding without a cursor keeps its hover cursor mid-drag (the
//!   probe hovers an I-beam), while `hold_cursor_until_release(icon)` = hold +
//!   cursor still pins its icon. Who uses which (re-pointed by the heat-3
//!   follow-up, owner 2026-10-21): sliders, dial, range slider and colour
//!   picker hold cursorless; every TEXT drag holds the I-beam
//!   (`behav_7::behav_h3_text_drag_holds_the_ibeam` in openapp-widgets).

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{App, CursorIcon, Modifiers, MouseButton, UiEvent};
use openapp_test_worker::on_main;
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, Widget, WidgetApp};

struct Probe {
    held_cursor: Option<CursorIcon>,
    cancellations: Rc<Cell<usize>>,
}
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
    fn cursor_icon(
        &self,
        _: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        Some(CursorIcon::IBeam)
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
                match self.held_cursor {
                    Some(icon) => ctx.hold_cursor_until_release(icon),
                    None => ctx.hold_pointer_gesture(),
                }
                EventResult::Handled
            }
            UiEvent::MouseMove { .. } | UiEvent::MouseUp { .. } => EventResult::Handled,
            _ => EventResult::Ignored,
        }
    }
    fn cancel_pointer_gesture(&self) {
        self.cancellations.set(self.cancellations.get() + 1);
    }
}

type Harness = openapp_platform::headless::HeadlessHarness<WidgetApp>;

fn pressed(held_cursor: Option<CursorIcon>) -> (Harness, Rc<Cell<usize>>) {
    let cancellations = Rc::new(Cell::new(0));
    let probe = Probe {
        held_cursor,
        cancellations: cancellations.clone(),
    };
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
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(60.0, 30.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    let _ = h.tick();
    (h, cancellations)
}

#[test]
fn a_cursorless_hold_keeps_the_hover_cursor_and_a_cursor_hold_pins_its_icon() {
    on_main(|| {
        let (h, _) = pressed(None);
        assert_eq!(
            h.last_resolved_cursor(),
            CursorIcon::IBeam,
            "U5-2: a hold without a cursor keeps the widget's hover cursor mid-drag"
        );
        let (h, _) = pressed(Some(CursorIcon::EwResize));
        assert_eq!(
            h.last_resolved_cursor(),
            CursorIcon::EwResize,
            "hold_cursor_until_release(icon) = hold + cursor"
        );
    });
}

#[test]
fn a_cursorless_hold_is_retired_by_cancel_and_by_a_positionless_release() {
    on_main(|| {
        let (mut h, cancellations) = pressed(None);
        h.dispatch_event(&UiEvent::PointerCancelled);
        let _ = h.tick();
        assert_eq!(
            cancellations.get(),
            1,
            "PointerCancelled retires a cursorless hold"
        );
        let (mut h, cancellations) = pressed(None);
        let window = h.window_id();
        <WidgetApp as App>::pointer_released_without_position(
            h.app_mut(),
            window,
            MouseButton::Left,
            Modifiers::NONE,
        );
        let _ = h.tick();
        assert_eq!(
            cancellations.get(),
            1,
            "a positionless release retires a cursorless hold"
        );
    });
}
