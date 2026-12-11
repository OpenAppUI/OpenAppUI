//! **An app and its harness can stand for a window other than `MAIN`**
//! (card `w5-68`).
//!
//! `WidgetApp::new_as(window, …)` mounts the body into `window`'s runtime and
//! owns NO `MAIN` runtime; `HeadlessHarness::new(app, size)` reads that window
//! from the app (`App::primary_window`, the one identity door — card `w6-06a`
//! retired the harness's second door `with_window_id`) and addresses it in
//! every single-window call. Together they give a DevTools-window harness its
//! own identity beside an inspected `MAIN` (the du06 (e) shim, where both apps
//! claimed `MAIN` and the DevTools window published its own tree into the
//! inspected window's snapshot).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_widget::WidgetApp;
use openapp_widgets::{button, column, text};

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 300.0,
    height: 200.0,
};

fn window(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).expect("non-zero"))
}

#[test]
fn an_app_built_as_window_7_lives_ticks_paints_dispatches_and_publishes_there() {
    on_main(|| {
        let seven = window(7);
        let clicks = Rc::new(Cell::new(0));
        let c = clicks.clone();
        let app = WidgetApp::new_as(seven, move || {
            let c = c.clone();
            let press = button("Press");
            press.clicked().listen(move |_| c.set(c.get() + 1));
            WidgetApp::root(column().child(text("seven")).child(press))
        });
        assert!(
            app.runtime(seven).is_some(),
            "the primary runtime is window 7's"
        );
        assert!(
            app.runtime(WindowId::MAIN).is_none(),
            "an app built as window 7 owns NO MAIN runtime"
        );

        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            h.framebuffer_rgba()
                .chunks(4)
                .any(|px| px[..3] != [0, 0, 0] && px[..3] != [255, 255, 255]),
            "window 7 painted its body"
        );
        let hit = h
            .find(openapp_platform::query::Query::label("Press"))
            .unique_ax()
            .expect("window 7 publishes its accessibility tree");
        let bounds = hit.bounds.expect("the button has bounds");
        let centre = Point::new(
            bounds.origin.x + bounds.size.width * 0.5,
            bounds.origin.y + bounds.size.height * 0.5,
        );
        assert!(
            h.hit_chain(centre).iter().any(|e| e.type_name == "Button"),
            "the harness hit-tests window 7"
        );
        for event in [
            openapp_platform::input_recipe::MouseDown {
                pos: centre,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
            openapp_platform::input_recipe::MouseUp {
                pos: centre,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        ] {
            let _ = h.dispatch_event(&event);
        }
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            clicks.get(),
            1,
            "a click dispatched through the harness reaches window 7"
        );
        assert!(
            h.app().runtime(WindowId::MAIN).is_none(),
            "nothing the harness did created a MAIN runtime"
        );
    });
}
