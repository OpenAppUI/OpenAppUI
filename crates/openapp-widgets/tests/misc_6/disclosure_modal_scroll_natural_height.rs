//! Regression: detached modal/scroll layout roots must publish disclosure extents.
use crate::common::on_main;
use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::{headless::HeadlessHarness, query::Query};
use openapp_signals::Signal;
use openapp_widget::{dynamic, Accessible, Sizable, Widget, WidgetApp};
use openapp_widgets::{
    button, checkbox, column, container, disclosure_group, modal_dialog, row, scroll_area, text,
    text_field_bound, Styled,
};

#[test]
fn disclosure_controls_mounted_after_modal_open_have_their_natural_height() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mode = Signal::new(false);
        let toggle = mode.clone();
        let expanded = Signal::new(false);
        let open = Signal::new(false);
        let launch = open.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(column().child({let b=button("Open probe dialog");b.clicked().listen(move|_|launch.set(true));b})
            .child(modal_dialog(open,column().width(880.).padding(8.).child(row().gap(24.)
                .child(column().width(268.)
                    .child({let b=button("Probe axes");b.clicked().listen(move|_|toggle.set(true));b})
                    .child(scroll_area(container().padding(6.).body(dynamic(mode, (),move|shown, _|->Box<dyn Widget>{
                        if !shown{return Box::new(column().width(250.).child(text("Other settings")));}
                        let controls=|name:&str|column().gap(4.).child(text(format!("{name} interval")).font_size(11.))
                            .child(text_field_bound(Signal::new("3".to_owned())).accessibility_label(format!("Modal probe {name} interval")).build())
                            .child(checkbox(format!("Show {name} grid"), Signal::new(true)))
                            .child(text("Linear units; clear for automatic ticks. Dense labels thin; every gridline remains.").font_size(11.).width(250.));
                        Box::new(column().width(250.).child(container().height(300.)).child(disclosure_group("Modal probe disclosure",expanded.clone()).body(column().width(250.).gap(12.).child(controls("X")).child(controls("Y")))))
                    }))).width(268.).height(360.).accessibility_label("Modal probe settings")))
                .child(container().width(572.).height(360.).body(text("Plot preview")))
            )).title("Probe chart dialog").width(940.).set_actions(vec![button("Probe save")]))
        )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 1120.,
            height: 760.,
        })
        .unpainted()
        .install(app);
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            (|| -> () {
                use openapp_platform::{
                    app::{App, NextWake},
                    headless::IDLE_FRAME_BUDGET,
                };
                let window = h.app().primary_window();
                let active = |h: &HeadlessHarness<WidgetApp>| {
                    h.app().runtime(window).unwrap().has_active_animations()
                };
                h.advance(std::time::Duration::from_millis(16));
                let mut animations = 0;
                loop {
                    if active(h) {
                        assert!(animations < 40, "finite modal transition did not settle");
                        h.advance(std::time::Duration::from_millis(16));
                        animations += 1;
                        continue;
                    }
                    for frame in 1..=IDLE_FRAME_BUDGET {
                        let wake = h.tick();
                        if active(h) {
                            break;
                        }
                        // A focused text field may keep a future caret timer. Require
                        // current work and finite animations to finish, not every timer.
                        if !matches!(wake, NextWake::Soon) && !h.app().window_needs_redraw(window) {
                            return;
                        }
                        assert!(
                            frame < IDLE_FRAME_BUDGET,
                            "modal still owes immediate layout/paint work"
                        );
                    }
                }
            })()
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "Open probe dialog";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let name: &str = __w606_input_1;

            let hit = h
                .find(Query::role(AxRole::Button, Some(name)))
                .unique_ax()
                .unwrap();
            h.click_hit(&hit);
            {
                let __w606_input_0 = &mut *(h);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                (|| -> () {
                    use openapp_platform::{
                        app::{App, NextWake},
                        headless::IDLE_FRAME_BUDGET,
                    };
                    let window = h.app().primary_window();
                    let active = |h: &HeadlessHarness<WidgetApp>| {
                        h.app().runtime(window).unwrap().has_active_animations()
                    };
                    h.advance(std::time::Duration::from_millis(16));
                    let mut animations = 0;
                    loop {
                        if active(h) {
                            assert!(animations < 40, "finite modal transition did not settle");
                            h.advance(std::time::Duration::from_millis(16));
                            animations += 1;
                            continue;
                        }
                        for frame in 1..=IDLE_FRAME_BUDGET {
                            let wake = h.tick();
                            if active(h) {
                                break;
                            }
                            // A focused text field may keep a future caret timer. Require
                            // current work and finite animations to finish, not every timer.
                            if !matches!(wake, NextWake::Soon)
                                && !h.app().window_needs_redraw(window)
                            {
                                return;
                            }
                            assert!(
                                frame < IDLE_FRAME_BUDGET,
                                "modal still owes immediate layout/paint work"
                            );
                        }
                    }
                })()
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "Probe axes";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let name: &str = __w606_input_1;

            let hit = h
                .find(Query::role(AxRole::Button, Some(name)))
                .unique_ax()
                .unwrap();
            h.click_hit(&hit);
            {
                let __w606_input_0 = &mut *(h);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                (|| -> () {
                    use openapp_platform::{
                        app::{App, NextWake},
                        headless::IDLE_FRAME_BUDGET,
                    };
                    let window = h.app().primary_window();
                    let active = |h: &HeadlessHarness<WidgetApp>| {
                        h.app().runtime(window).unwrap().has_active_animations()
                    };
                    h.advance(std::time::Duration::from_millis(16));
                    let mut animations = 0;
                    loop {
                        if active(h) {
                            assert!(animations < 40, "finite modal transition did not settle");
                            h.advance(std::time::Duration::from_millis(16));
                            animations += 1;
                            continue;
                        }
                        for frame in 1..=IDLE_FRAME_BUDGET {
                            let wake = h.tick();
                            if active(h) {
                                break;
                            }
                            // A focused text field may keep a future caret timer. Require
                            // current work and finite animations to finish, not every timer.
                            if !matches!(wake, NextWake::Soon)
                                && !h.app().window_needs_redraw(window)
                            {
                                return;
                            }
                            assert!(
                                frame < IDLE_FRAME_BUDGET,
                                "modal still owes immediate layout/paint work"
                            );
                        }
                    }
                })()
            };
        };
        let pane = h
            .find(Query::label("Modal probe settings"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        h.scroll_at(
            openapp_geo::Point::new(pane.origin.x + 134., pane.origin.y + 180.),
            0.,
            100.,
        );
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            (|| -> () {
                use openapp_platform::{
                    app::{App, NextWake},
                    headless::IDLE_FRAME_BUDGET,
                };
                let window = h.app().primary_window();
                let active = |h: &HeadlessHarness<WidgetApp>| {
                    h.app().runtime(window).unwrap().has_active_animations()
                };
                h.advance(std::time::Duration::from_millis(16));
                let mut animations = 0;
                loop {
                    if active(h) {
                        assert!(animations < 40, "finite modal transition did not settle");
                        h.advance(std::time::Duration::from_millis(16));
                        animations += 1;
                        continue;
                    }
                    for frame in 1..=IDLE_FRAME_BUDGET {
                        let wake = h.tick();
                        if active(h) {
                            break;
                        }
                        // A focused text field may keep a future caret timer. Require
                        // current work and finite animations to finish, not every timer.
                        if !matches!(wake, NextWake::Soon) && !h.app().window_needs_redraw(window) {
                            return;
                        }
                        assert!(
                            frame < IDLE_FRAME_BUDGET,
                            "modal still owes immediate layout/paint work"
                        );
                    }
                }
            })()
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "Modal probe disclosure";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let name: &str = __w606_input_1;

            let hit = h
                .find(Query::role(AxRole::Button, Some(name)))
                .unique_ax()
                .unwrap();
            h.click_hit(&hit);
            {
                let __w606_input_0 = &mut *(h);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                (|| -> () {
                    use openapp_platform::{
                        app::{App, NextWake},
                        headless::IDLE_FRAME_BUDGET,
                    };
                    let window = h.app().primary_window();
                    let active = |h: &HeadlessHarness<WidgetApp>| {
                        h.app().runtime(window).unwrap().has_active_animations()
                    };
                    h.advance(std::time::Duration::from_millis(16));
                    let mut animations = 0;
                    loop {
                        if active(h) {
                            assert!(animations < 40, "finite modal transition did not settle");
                            h.advance(std::time::Duration::from_millis(16));
                            animations += 1;
                            continue;
                        }
                        for frame in 1..=IDLE_FRAME_BUDGET {
                            let wake = h.tick();
                            if active(h) {
                                break;
                            }
                            // A focused text field may keep a future caret timer. Require
                            // current work and finite animations to finish, not every timer.
                            if !matches!(wake, NextWake::Soon)
                                && !h.app().window_needs_redraw(window)
                            {
                                return;
                            }
                            assert!(
                                frame < IDLE_FRAME_BUDGET,
                                "modal still owes immediate layout/paint work"
                            );
                        }
                    }
                })()
            };
        };
        let id = h
            .find(Query::role(AxRole::Button, Some("Modal probe disclosure")))
            .unique_ax()
            .unwrap()
            .widget_id()
            .unwrap();
        let natural = {
            let rt = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
            rt.arena().natural_body_height_signal(id).unwrap().peek()
        };
        eprintln!("modal dynamic disclosure natural={natural}");
        h.scroll_at(
            openapp_geo::Point::new(pane.origin.x + 134., pane.origin.y + 180.),
            0.,
            300.,
        );
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            (|| -> () {
                use openapp_platform::{
                    app::{App, NextWake},
                    headless::IDLE_FRAME_BUDGET,
                };
                let window = h.app().primary_window();
                let active = |h: &HeadlessHarness<WidgetApp>| {
                    h.app().runtime(window).unwrap().has_active_animations()
                };
                h.advance(std::time::Duration::from_millis(16));
                let mut animations = 0;
                loop {
                    if active(h) {
                        assert!(animations < 40, "finite modal transition did not settle");
                        h.advance(std::time::Duration::from_millis(16));
                        animations += 1;
                        continue;
                    }
                    for frame in 1..=IDLE_FRAME_BUDGET {
                        let wake = h.tick();
                        if active(h) {
                            break;
                        }
                        // A focused text field may keep a future caret timer. Require
                        // current work and finite animations to finish, not every timer.
                        if !matches!(wake, NextWake::Soon) && !h.app().window_needs_redraw(window) {
                            return;
                        }
                        assert!(
                            frame < IDLE_FRAME_BUDGET,
                            "modal still owes immediate layout/paint work"
                        );
                    }
                }
            })()
        };
        assert!(
            natural > 100.,
            "modal disclosure must retain its body intrinsic height"
        );
        assert!(h
            .find(Query::role(
                AxRole::TextField,
                Some("Modal probe X interval")
            ))
            .unique_ax()
            .is_some());
    });
}
