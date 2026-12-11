//! **App code moves keyboard focus.**
//!
//! After a failed validation an app puts the cursor back into the offending
//! field. Only a widget's own handler could move focus (`EventCtx::
//! request_focus`), so app code needed a custom widget for it. The app-level
//! door is a [`FocusRequester`](openapp::FocusRequester), taken once in the
//! window's body (it is bound to that window, since widget ids are per
//! window) and used from anywhere on the main thread afterwards: a request
//! wakes the window and moves focus through the runtime's one focus door, so
//! the focus ring, caret and accessibility follow exactly as for any other
//! programmatic focus. A disabled or non-focusable target is refused.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Once;

use openapp::{
    column, focus_requester, text_field, EditHistory, FocusRequester, WidgetApp, WindowId,
};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{App, Point};
use openapp_test_worker::on_main;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(openapp::install_default_factories);
}

fn ticks(harness: &mut HeadlessHarness<WidgetApp>, n: usize) {
    for _ in 0..n {
        let _ = harness.tick();
    }
}

fn empty() -> EditHistory<openapp::GapBuffer> {
    EditHistory::new(openapp::GapBuffer::from(String::new()))
}

#[test]
fn a_focus_requester_moves_focus_from_app_code() {
    on_main(|| {
        install_defaults();
        let first = text_field(empty());
        let first_handle = first.handle();
        let second = text_field(empty());
        let second_handle = second.handle();
        let locked = text_field(empty()).disabled(true);
        let locked_handle = locked.handle();

        let requester: Rc<RefCell<Option<FocusRequester>>> = Rc::new(RefCell::new(None));
        let app = {
            let requester = Rc::clone(&requester);
            WidgetApp::new_once(move || {
                // Taken in the window's body: bound to this window.
                *requester.borrow_mut() = Some(focus_requester());
                WidgetApp::root(
                    column()
                        .child(first.build())
                        .child(second.build())
                        .child(locked.build()),
                )
            })
        };
        let mut harness = openapp_widgets_testkit::MountSpec::new(DEFAULT_SIZE)
            .unpainted()
            .install(app);
        ticks(&mut harness, 3);
        let focus = requester.borrow().expect("the body took a focus requester");
        let first_id = first_handle.widget_id().expect("first field mounted");
        let second_id = second_handle.widget_id().expect("second field mounted");
        let locked_id = locked_handle.widget_id().expect("disabled field mounted");

        // The user clicks into the first field.
        let rect = harness
            .app()
            .widget_bounds(WindowId::MAIN, first_id)
            .flatten()
            .expect("first field laid out");
        let _ = harness.click_at(Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        ));
        ticks(&mut harness, 2);
        assert_eq!(
            harness.app().focused_widget(WindowId::MAIN),
            Some(first_id),
            "fixture: the click focused the first field"
        );

        // App code (a validation step, say) sends the cursor to the second field.
        focus.request(second_id);
        assert!(
            harness.app().window_needs_redraw(WindowId::MAIN),
            "a focus request must wake its window, or a real event loop never applies it"
        );
        ticks(&mut harness, 1);
        assert_eq!(
            harness.app().focused_widget(WindowId::MAIN),
            Some(second_id),
            "FocusRequester::request must move keyboard focus to the requested widget"
        );
        assert!(
            second_handle.has_focus_signal().get(),
            "the field itself sees its focus (FocusGained delivered)"
        );
        assert!(
            !first_handle.has_focus_signal().get(),
            "the previous holder lost focus"
        );

        // A disabled widget cannot take focus, from the app either.
        focus.request(locked_id);
        ticks(&mut harness, 1);
        assert_eq!(
            harness.app().focused_widget(WindowId::MAIN),
            Some(second_id),
            "a request for a disabled widget is refused; focus stays where it was"
        );

        // Clearing releases keyboard focus.
        focus.clear();
        ticks(&mut harness, 1);
        assert_eq!(
            harness.app().focused_widget(WindowId::MAIN),
            None,
            "FocusRequester::clear releases keyboard focus"
        );
    });
}
