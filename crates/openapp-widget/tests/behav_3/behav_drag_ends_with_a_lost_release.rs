//! The left button can come up at a place the app is not told. A drag inside
//! the app ends there: it does not begin, or go on, with no button held.

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_geo::Size;
use openapp_platform::{input_recipe, App, Modifiers, MouseButton, UiEvent};
use openapp_test_worker::on_main;
use openapp_widget::{
    DragSourceDecl, EventCtx, EventResult, MountCtx, PaintCtx, Renderable, StyleProps,
    TaffyStyleContribution, Widget, WidgetApp,
};

struct Card {
    begun: Rc<Cell<usize>>,
    cancelled: Rc<Cell<usize>>,
}
impl Renderable for Card {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Card {
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn mount(&self, mount: &MountCtx<'_>) {
        let begun = self.begun.clone();
        mount.drag_source(DragSourceDecl::<u64>::new(move |_: Point<Local>| {
            begun.set(begun.get() + 1);
            7
        }));
    }
    fn handle(&self, _: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        if matches!(event, UiEvent::InternalDragCancelled) {
            self.cancelled.set(self.cancelled.get() + 1);
        }
        EventResult::Ignored
    }
}

struct Hand {
    app: openapp_platform::headless::HeadlessHarness<WidgetApp>,
    begun: Rc<Cell<usize>>,
    cancelled: Rc<Cell<usize>>,
}

impl Hand {
    /// A hand that has pressed the card.
    fn pressing() -> Self {
        let begun = Rc::new(Cell::new(0));
        let cancelled = Rc::new(Cell::new(0));
        let card = Card {
            begun: begun.clone(),
            cancelled: cancelled.clone(),
        };
        let mut app = openapp_widget::test_support::MountSpec::new(Size {
            width: 200.0,
            height: 100.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(card)));
        for _ in 0..3 {
            let _ = app.tick();
        }
        let mut hand = Self {
            app,
            begun,
            cancelled,
        };
        hand.point(20.0);
        hand.app.dispatch_event(
            &input_recipe::MouseDown {
                pos: Point::new(20.0, 20.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        hand
    }

    fn point(&mut self, x: f32) {
        self.app.dispatch_event(
            &input_recipe::MouseMove {
                pos: Point::new(x, 20.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = self.app.tick();
    }

    fn release_somewhere(&mut self, button: MouseButton) {
        let window = self.app.window_id();
        <WidgetApp as App>::pointer_released_without_position(
            self.app.app_mut(),
            window,
            button,
            Modifiers::NONE,
        );
        let _ = self.app.tick();
    }
}

#[test]
fn a_press_that_ended_somewhere_begins_no_drag() {
    on_main(|| {
        let mut hand = Hand::pressing();
        hand.release_somewhere(MouseButton::Left);
        hand.point(120.0);
        assert_eq!(hand.begun.get(), 0);
    });
}

#[test]
fn a_drag_that_ended_somewhere_is_cancelled() {
    on_main(|| {
        let mut hand = Hand::pressing();
        hand.point(120.0);
        assert_eq!(hand.begun.get(), 1);
        hand.release_somewhere(MouseButton::Right);
        assert_eq!(hand.cancelled.get(), 0, "the left button still holds it");
        hand.release_somewhere(MouseButton::Left);
        assert_eq!(hand.cancelled.get(), 1);
    });
}
