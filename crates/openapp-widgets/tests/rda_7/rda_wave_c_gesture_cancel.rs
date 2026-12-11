//! RDA6 RED-first: native pointer cancellation must disarm every live gesture.
#![forbid(unsafe_code)]
use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_text::{DocCaret, RichDocModel, SharedRichDocModel};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, ChromeZ, DocChromeLayer, DocDragRequest};
use std::{cell::RefCell, rc::Rc};
type LocalRect = openapp_geo::space::Rect<openapp_geo::space::Local>;
type LocalPoint = openapp_geo::space::Point<openapp_geo::space::Local>;
#[derive(Default)]
struct Relay {
    steps: RefCell<Vec<LocalPoint>>,
    finishes: RefCell<Vec<LocalPoint>>,
}
struct Claim(Rc<Relay>);
impl DocChromeLayer for Claim {
    fn z(&self) -> ChromeZ {
        ChromeZ::Overlay
    }
    fn rect(&self, ctx: &openapp_widgets::ChromeAnchor) -> Option<LocalRect> {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return None;
        };
        Some(ctx.rect)
    }
    fn paint(
        &self,
        _: &mut openapp_paint::LocalPaintScope<'_>,
        _anchor: &openapp_widgets::ChromeAnchor,
        _: LocalRect,
    ) {
        let openapp_widgets::ChromeAnchor::Fragment(_anchor) = _anchor else {
            return;
        };
    }
    fn begin(
        &self,
        _: &DocDragRequest,
        _anchor: &openapp_widgets::ChromeAnchor,
        _: LocalRect,
    ) -> bool {
        let openapp_widgets::ChromeAnchor::Fragment(_anchor) = _anchor else {
            return false;
        };
        true
    }
    fn step(&self, p: LocalPoint) {
        self.0.steps.borrow_mut().push(p);
    }
    fn finish(&self, p: LocalPoint) {
        self.0.finishes.borrow_mut().push(p);
    }
}
fn model() -> SharedRichDocModel {
    let mut model = RichDocModel::new();
    model.insert_text(
        DocCaret::start(),
        "alpha bravo charlie delta echo foxtrot golf hotel",
    );
    SharedRichDocModel::new(model)
}

#[test]
fn cancelled_selection_cannot_resume_on_buttonless_move_or_release() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let area = rich_doc_area_shared(model()).font_size(16.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 300.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let press = Point::new(20.0, 18.0);
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: press,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(130.0, 18.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick_until_idle();
        assert!(
            handle.selection().is_some(),
            "precondition: actual text drag selected bytes"
        );
        openapp_widgets_testkit::dump(&mut h, "rda-wave-c-selection-drag")
            .expect("captured selection frame");
        h.dispatch_event(&UiEvent::PointerCancelled);
        let before = (handle.caret(), handle.selection());
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(290.0, 18.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            (handle.caret(), handle.selection()),
            before,
            "cancelled text gesture resumed on a buttonless move"
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(360.0, 18.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            (handle.caret(), handle.selection()),
            before,
            "cancelled text gesture committed a later release"
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: press,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: press,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert!(
            handle.selection().is_none(),
            "fresh click still collapses selection"
        );
    });
}
#[test]
fn cancelled_chrome_cannot_relay_a_later_move_or_synthetic_finish() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let relay = Rc::new(Relay::default());
        let policy = Claim(relay.clone());
        let area = rich_doc_area_shared(model())
            .font_size(16.0)
            .chrome_layer(policy);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 300.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let press = Point::new(20.0, 18.0);
        let selection = (handle.caret(), handle.selection());
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: press,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(130.0, 18.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            relay.steps.borrow().len(),
            1,
            "precondition: actual chrome claim relayed one move"
        );
        h.dispatch_event(&UiEvent::PointerCancelled);
        assert!(
            relay.finishes.borrow().is_empty(),
            "cancel is not a successful release"
        );
        let before = relay.steps.borrow().clone();
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(290.0, 18.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            *relay.steps.borrow(),
            before,
            "cancelled chrome gesture resumed on a buttonless move"
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(360.0, 18.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert!(
            relay.finishes.borrow().is_empty(),
            "cancelled chrome relayed a later release"
        );
        assert_eq!(
            (handle.caret(), handle.selection()),
            selection,
            "chrome does not move the document caret"
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: press,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: press,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            relay.finishes.borrow().len(),
            1,
            "fresh chrome press/release still works"
        );
    });
}

#[test]
fn keyboard_undo_disarms_a_live_selection_drag_before_later_movement() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = model();
        let original = model.borrow_untracked().full_text();
        let area = rich_doc_area_shared(model.clone()).font_size(16.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 300.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let press = Point::new(20.0, 18.0);
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: press,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: press,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "Q".into() }.build());
        assert_ne!(
            model.borrow_untracked().full_text(),
            original,
            "precondition: an actual history edit"
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: press,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(130.0, 18.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert!(
            handle.selection().is_some(),
            "precondition: live selection drag before Undo"
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Character("z".into()),
                modifiers: Modifiers::ACCELERATOR
                    | Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
                repeat: false,
            }
            .build(),
        );
        assert_eq!(
            model.borrow_untracked().full_text(),
            original,
            "real keyboard Undo restored the prior text"
        );
        let before = (handle.caret(), handle.selection());
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(290.0, 18.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(360.0, 18.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            (handle.caret(), handle.selection()),
            before,
            "Undo must disarm the old selection gesture"
        );
    });
}
