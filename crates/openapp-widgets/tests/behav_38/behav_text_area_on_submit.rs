//! TextArea submission: Enter edits, Shift+Enter submits independently of listeners.

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, text_area_bound, TextAreaHandle};

use openapp_text::EditHistory;

const WINDOW_SIZE: Size = Size {
    width: 640.0,
    height: 400.0,
};

/// Somewhere inside the editor well — enough to land a click-to-focus.
const INSIDE: Point = Point::new(40.0, 30.0);

type Handle = TextAreaHandle<EditHistory<openapp_text::GapBuffer>>;

/// Build a `WidgetApp` whose root is a bound `TextArea` in a definite well.
///
/// `on_submit` is `Option` so the no-handler case exercises the SAME tree.
fn build(
    value: Signal<String>,
    on_submit: Option<Rc<RefCell<Vec<String>>>>,
) -> (WidgetApp, Handle) {
    install_default_text_model_registry_factory();

    let mut builder = text_area_bound(value);
    if let Some(sink) = on_submit {
        builder = {
            let __w = builder;
            __w.submitted()
                .listen(move |text| sink.borrow_mut().push(text.to_string()));
            __w
        };
    }
    let handle = builder.handle();
    let area = builder.build();

    let well = openapp_widget::build_arena::paint_build(|| {
        container().width(400.0).height(120.0).body(area)
    });
    let root = || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

#[test]
fn shift_enter_fires_submit_and_inserts_no_newline() {
    common::on_main(|| {
        let value = Signal::new("draft".to_string());
        let fired: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));

        let (app, handle) = build(value, Some(Rc::clone(&fired)));
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Modifiers::SHIFT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Enter,
                        modifiers,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };

        assert_eq!(
            fired.borrow().len(),
            1,
            "Shift+Enter must fire the bound on_submit handler exactly once"
        );
        assert_eq!(
            fired.borrow()[0],
            "draft",
            "the handler must receive the CURRENT plaintext"
        );
        assert_eq!(
            handle.text().with(str::to_owned),
            "draft",
            "a submitted Enter must NOT also insert a newline — submitting AND \
             leaving a stray '\\n' in the model is exactly the bug this gate avoids"
        );
    });
}

#[test]
fn enter_inserts_newline_and_does_not_submit() {
    common::on_main(|| {
        let value = Signal::new("one".to_string());
        let fired: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));

        let (app, handle) = build(value, Some(Rc::clone(&fired)));
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Enter,
                        modifiers,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };

        assert!(
            fired.borrow().is_empty(),
            "Enter must NOT submit — a multi-line editor has to keep a way to \
             type a literal newline"
        );
        assert!(
            handle.text().with(str::to_owned).contains('\n'),
            "Enter must insert a newline, got {:?}",
            handle.text().with(str::to_owned)
        );
    });
}

#[test]
fn enter_without_handler_still_inserts_newline() {
    common::on_main(|| {
        let value = Signal::new("one".to_string());

        let (app, handle) = build(value, None); // no on_submit bound
        let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Enter,
                        modifiers,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
        };

        assert!(
            handle.text().with(str::to_owned).contains('\n'),
            "with no handler bound, Enter must still insert a newline, got {:?}",
            handle.text().with(str::to_owned)
        );
    });
}
