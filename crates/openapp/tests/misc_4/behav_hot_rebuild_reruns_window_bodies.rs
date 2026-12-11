//! Tier 2 — rebuild the UI while the app keeps its state, with no opt-in: a
//! window body (`WidgetApp::new`'s closure) runs again on the turn after
//! `request_rebuild()`. A signal created OUTSIDE the body survives (the rebuilt
//! body sees its current value); a signal minted INSIDE is a fresh cell; an
//! effect the old body created is swept, not left running beside the new one.
//! Nothing rebuilds without a request. A rebuild owes the window a frame even
//! when nothing else is dirty (headless `tick` paints unconditionally, so the
//! wake decision itself is pinned).
#![cfg(feature = "hot-reload")]
use openapp::{effect, request_rebuild, App, NextWake, Signal, WidgetApp};
use openapp_geo::Size;
use openapp_widgets_testkit::on_main;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[test]
fn a_rebuild_reruns_the_window_body_and_keeps_outer_state() {
    on_main(|| {
        // App state: created outside the body.
        let outer = Signal::new(5);
        // What each build saw, the cell it minted inside, and how often the
        // effects the builds created ran.
        let seen = Rc::new(RefCell::new(Vec::new()));
        let inner: Rc<RefCell<Option<Signal<i32>>>> = Rc::new(RefCell::new(None));
        let effect_runs = Rc::new(Cell::new(0));

        let (body_outer, body_seen, body_inner, body_runs) = (
            outer.clone(),
            seen.clone(),
            inner.clone(),
            effect_runs.clone(),
        );
        let app = WidgetApp::new(move || {
            body_seen.borrow_mut().push(body_outer.peek());
            let local = Signal::new(0);
            *body_inner.borrow_mut() = Some(local.clone());
            let (outer, runs) = (body_outer.clone(), body_runs.clone());
            effect(move || {
                let _ = outer.get();
                runs.set(runs.get() + 1);
            });
            WidgetApp::root(openapp::text(format!(
                "outer {} inner {}",
                body_outer.peek(),
                local.peek()
            )))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 320.0,
            height: 120.0,
        })
        .install(app);
        h.tick_until_idle();
        assert_eq!(*seen.borrow(), [5], "fixture: one build at mount");

        outer.set(7);
        let first_inner = inner
            .borrow()
            .clone()
            .expect("the build minted its inner cell");
        first_inner.set(3);
        let _ = h.app_mut().about_to_wait();
        h.tick_until_idle();
        assert_eq!(*seen.borrow(), [5], "nothing rebuilds without a request");

        request_rebuild();
        let _ = h.app_mut().about_to_wait();
        h.tick_until_idle();
        assert_eq!(
            *seen.borrow(),
            [5, 7],
            "the rebuild reran the body and saw the outer state"
        );
        let second_inner = inner
            .borrow()
            .clone()
            .expect("the rebuild minted its inner cell");
        assert_ne!(
            second_inner.id(),
            first_inner.id(),
            "state minted inside is a fresh cell"
        );
        assert_eq!(second_inner.peek(), 0, "state minted inside resets");
        assert_eq!(outer.peek(), 7, "state outside survives");

        // Only the rebuilt body's effect follows `outer`: the old one was swept.
        let before = effect_runs.get();
        outer.set(8);
        h.tick_until_idle();
        assert_eq!(
            effect_runs.get() - before,
            1,
            "one effect per live body, not one per build"
        );
    });
}

#[test]
fn a_rebuild_wakes_a_settled_window_for_a_frame() {
    on_main(|| {
        // Nothing animates, no timer, no caret: once settled, the loop parks.
        let app = WidgetApp::new(|| WidgetApp::root(openapp::text("static body")));
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 320.0,
            height: 120.0,
        })
        .install(app);
        h.tick_until_idle();
        assert!(
            matches!(h.app_mut().about_to_wait(), NextWake::Idle),
            "fixture: a settled window asks for no frame"
        );

        request_rebuild();
        let wake = h.app_mut().about_to_wait();
        assert!(
            matches!(wake, NextWake::Soon),
            "the turn that rebuilds the body must ask for a frame, or the new tree never reaches the screen (got {})",
            wake.name()
        );
    });
}
