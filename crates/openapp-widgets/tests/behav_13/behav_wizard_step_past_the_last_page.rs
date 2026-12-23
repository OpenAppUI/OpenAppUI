//! A [`wizard`] whose step signal is past its last page treats the page it
//! shows as the active one.
//!
//! The step is the app's own signal, so it can be past the end: a step saved by
//! an older version of the flow, for one. The wizard then shows its last page.
//! That page's validator still holds Finish back, and Back still goes to the
//! page before it.

#![forbid(unsafe_code)]

use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{input_recipe, Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{container, wizard, WizardPage};
use std::{cell::Cell, rc::Rc};

fn click(h: &mut HeadlessHarness<WidgetApp>, name: &str) {
    let hit = h
        .ax_walk()
        .into_iter()
        .find(|hit| hit.node.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no {name} button"));
    let r = hit.bounds.expect("bounds");
    let pos = Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    );
    h.dispatch_event(
        &input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    for _ in 0..3 {
        let _ = h.tick();
    }
}

fn mounted(
    step: &Signal<usize>,
    valid: &Signal<bool>,
) -> (HeadlessHarness<WidgetApp>, Rc<Cell<u32>>) {
    let finished = Rc::new(Cell::new(0));
    let app = WidgetApp::new_once({
        let (step, valid, finished) = (step.clone(), valid.clone(), finished.clone());
        move || {
            let flow = wizard(step)
                .page(WizardPage::new("Name", container()))
                .page(WizardPage::new("Payment", container()).valid(valid))
                .width(500.0)
                .height(300.0);
            flow.finished()
                .listen(move |_| finished.set(finished.get() + 1));
            WidgetApp::root(flow)
        }
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 600.0,
        height: 400.0,
    })
    .unpainted()
    .install(app);
    for _ in 0..3 {
        let _ = h.tick();
    }
    (h, finished)
}

#[test]
fn finish_waits_for_the_page_on_screen() {
    on_main(|| {
        let (step, valid) = (Signal::new(7usize), Signal::new(false));
        let (mut h, finished) = mounted(&step, &valid);
        click(&mut h, "Finish");
        assert_eq!(finished.get(), 0, "the page on screen is not valid yet");
        valid.set(true);
        for _ in 0..3 {
            let _ = h.tick();
        }
        click(&mut h, "Finish");
        assert_eq!(finished.get(), 1);
    });
}

#[test]
fn back_leaves_the_page_on_screen() {
    on_main(|| {
        let (step, valid) = (Signal::new(7usize), Signal::new(true));
        let (mut h, _finished) = mounted(&step, &valid);
        click(&mut h, "Back");
        assert_eq!(
            step.peek(),
            0,
            "one Back goes from the last page to the first"
        );
    });
}
