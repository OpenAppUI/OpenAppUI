//! D-06 — a click in a DevTools pane no longer flashes the whole pane blue.
//!
//! The owner's live run: clicking the Accessibility inspector's Focus /
//! Press / Set value… (or a tree row) turned the WHOLE pane blue for as long
//! as the button was held, while the chip itself showed nothing — so every
//! click read as "the pane flashed, nothing happened". The flash was the
//! shared pane card painting the pressed (`ACTIVE`) look: a pane is a
//! surface, not a control. A press now leaves the pane's card as it was, and
//! the control under the pointer (the action chip) shows the press.

use openapp_devtools::{AxInspectorPane, DirtyDiffPaneWidget, EventLogPane, HitTestPaneWidget};
use openapp_geo::{Point, Size};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, Modifiers, MouseButton, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_widget::{pseudo, Widget, WidgetApp};
use openapp_widgets::{button, column};

use super::ax_workspace_fixture::AxWorkspace;
use crate::common::on_main;

fn inspected() -> WidgetApp {
    let count: Signal<u32> = Signal::new(0);
    WidgetApp::new_once(move || {
        let increment = button("Increment");
        let count = count.clone();
        increment
            .clicked()
            .listen(move |_| count.update(|n| *n += 1));
        WidgetApp::root(column().child(increment))
    })
}

/// Pixels along a short horizontal run at `y` from `x0` to `x1`.
fn run(
    h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>,
    x0: f32,
    x1: f32,
    y: f32,
) -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    let mut x = x0;
    while x <= x1 {
        out.push(h.pixel_at_logical(x, y));
        x += 2.0;
    }
    out
}

#[test]
fn pressing_an_inspector_action_shows_on_the_chip_not_the_whole_pane() {
    on_main(|| {
        let mut ws = AxWorkspace::new(
            inspected(),
            Size {
                width: 1000.0,
                height: 650.0,
            },
        );
        ws.select("Increment");
        let chip = ws.chip(AxInspectorPane::press_chip_center_for_test);
        let pane = ws.inspector_bounds();
        // An empty stretch of the inspector's card, far below its content.
        let empty_y = pane.origin.y + pane.size.height - 24.0;
        let (empty_x0, empty_x1) = (pane.origin.x + 24.0, pane.origin.x + 120.0);
        // The chip's face left of its label.
        let (face_x0, face_x1) = (chip.x - 36.0, chip.x - 24.0);
        let _ = ws.hd.tick();
        let empty_before = run(&mut ws.hd, empty_x0, empty_x1, empty_y);
        let face_before = run(&mut ws.hd, face_x0, face_x1, chip.y);

        let _ = ws.hd.mouse_down(chip);
        let empty_held = run(&mut ws.hd, empty_x0, empty_x1, empty_y);
        let face_held = run(&mut ws.hd, face_x0, face_x1, chip.y);
        openapp_widgets_testkit::dump(&mut ws.hd, "devtools/d-06/press_chip_held").expect("dump");
        let _ = ws.hd.mouse_up(chip);

        assert_eq!(
            empty_before, empty_held,
            "D-06: holding the mouse on an action chip must not wash the \
             inspector's whole card (the blue flash the owner saw)"
        );
        assert_ne!(
            face_before, face_held,
            "D-06: the held action chip itself must show the press"
        );
    });
}

/// Mount `pane` alone in a window, hold the mouse at its centre, and return
/// the card pixels of an empty stretch near its bottom before and while held.
fn hold_on<W: Widget + 'static>(
    pane: W,
    name: &str,
) -> (Vec<[u8; 4]>, Vec<[u8; 4]>, openapp_widget::PseudoBits) {
    let _ = openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
    let _observer = openapp_trace::DevToolsScopeGuard::new();
    let mut app = openapp_devtools::in_instrument_palette(WidgetApp::new_once(move || {
        WidgetApp::root(openapp_widgets::stack().child(pane))
    }));
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default(),
        &empty_window_handle_for_test_support(WindowId::MAIN),
    );
    let pane_id = {
        let runtime = app.runtime(WindowId::MAIN).expect("runtime");
        let root = runtime.root().expect("root");
        let mut children = Vec::new();
        runtime
            .arena()
            .get(root)
            .expect("root node")
            .children(&mut children);
        children[0]
    };
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 600.0,
        height: 400.0,
    })
    .unpainted()
    .install(app);
    let _ = h.tick();
    let _ = h.tick();
    let b = h.widget_bounds(pane_id).expect("pane laid out");
    let y = b.origin.y + b.size.height - 14.0;
    let before = run(&mut h, b.origin.x + 14.0, b.origin.x + 60.0, y);
    let centre = Point::new(
        b.origin.x + b.size.width * 0.5,
        b.origin.y + b.size.height * 0.5,
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: centre,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = h.tick();
    let held = run(&mut h, b.origin.x + 14.0, b.origin.x + 60.0, y);
    let bits = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("runtime")
        .arena()
        .pseudo_state_bits(pane_id);
    openapp_widgets_testkit::dump(&mut h, &format!("devtools/d-06/{name}_held")).expect("dump");
    (before, held, bits)
}

#[test]
fn pressing_on_a_pane_leaves_its_card_as_it_was() {
    on_main(|| {
        let mut out = Vec::new();
        for (name, (before, held, bits)) in [
            (
                "dirty_diff",
                hold_on(DirtyDiffPaneWidget::new(), "dirty_diff"),
            ),
            ("hit_test", hold_on(HitTestPaneWidget::new(), "hit_test")),
            (
                "event_log",
                hold_on(
                    openapp_widget::build_arena::paint_build(|| {
                        let mut pane = EventLogPane::new();
                        for i in 0..4 {
                            pane.push_row(format!("event {i}"));
                        }
                        pane
                    }),
                    "event_log",
                ),
            ),
        ] {
            assert_ne!(
                bits & (pseudo::ACTIVE | pseudo::ACTIVE_WITHIN),
                0,
                "precondition: the press on the {name} pane is really held"
            );
            if before != held {
                out.push(name);
            }
        }
        assert!(
            out.is_empty(),
            "D-06: a held press must leave a pane's card as it was — a pane is \
             a surface, not a button; these panes washed their card: {out:?}"
        );
    });
}
