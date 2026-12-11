//! U4-10: two TabList hosts must expose one endpoint navigation contract.
#![forbid(unsafe_code)]
use openapp_geo::{LayoutDirection, Size};
use openapp_platform::Key;
use openapp_signals::Signal;
use openapp_widget::{Accessible as _, Sizable as _, Widget, WidgetApp};
use openapp_widgets::{column, container, segmented_control, tab_panel};
use openapp_widgets_testkit::{on_main, MountSpec};

fn endpoints(panel: bool, direction: LayoutDirection) -> Vec<usize> {
    let selected = Signal::new(0usize);
    let read = selected.clone();
    let app = WidgetApp::new_once(move || {
        let strip: Box<dyn Widget> = if panel {
            Box::new(
                tab_panel(selected)
                    .tab(0, "Zero", container())
                    .tab(1, "One", container())
                    .tab(2, "Two", container())
                    .accessibility_label("Strip")
                    .width(360.0)
                    .height(90.0),
            )
        } else {
            Box::new(
                segmented_control(selected)
                    .segment(0, "Zero")
                    .segment(1, "One")
                    .segment(2, "Two")
                    .accessibility_label("Strip")
                    .width(360.0)
                    .height(35.0),
            )
        };
        WidgetApp::root(column().child(strip))
    });
    let mut h = MountSpec::new(Size {
        width: 400.0,
        height: 120.0,
    })
    .unpainted()
    .install(app);
    let window = h.window_id();
    h.app_mut().set_layout_direction(window, direction);
    for _ in 0..3 {
        h.tick();
    }
    assert!(h.ax_focus("Strip"), "mounted strip accepts AX focus");
    let forward = if direction.is_rtl() {
        Key::ArrowLeft
    } else {
        Key::ArrowRight
    };
    let backward = if direction.is_rtl() {
        Key::ArrowRight
    } else {
        Key::ArrowLeft
    };
    let mut values = Vec::new();
    for key in [Key::End, forward, Key::Home, backward] {
        h.press_key(key);
        h.tick();
        values.push(read.peek());
    }
    values
}

// SEAM-TEST-TAXONOMY: cell=KEYBOARD × L6; kind=behavioural-matrix; mechanism=SegmentedControl and TabPanel publish the same TabList AX role and must agree on End/forward/Home/backward edge results in LTR and RTL, independently of the pending wrap-versus-clamp owner choice
#[test]
fn both_tablist_hosts_obey_the_same_endpoint_contract() {
    on_main(|| {
        let mut differences = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let segments = endpoints(false, direction);
            let tabs = endpoints(true, direction);
            if segments != tabs {
                differences.push(format!(
                    "{direction:?}: segments={segments:?}, tabs={tabs:?}"
                ));
            }
        }
        assert!(
            differences.is_empty(),
            "[U4-10] TabList role disagrees at endpoints: {}",
            differences.join("; ")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=KEYBOARD × L6; kind=behavioural-matrix; mechanism=declared-axis keys and shared Home/End apply to horizontal/vertical RadioGroups and TabPanels, radio edges wrap and TabList edges stop, with RTL mirrored once
#[test]
fn axis_and_endpoints_follow_the_approved_role_rule() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for (radio, vertical) in [(true, false), (true, true), (false, true)] {
                let selected = Signal::new(1usize);
                let read = selected.clone();
                let app = WidgetApp::new_once(move || {
                    let widget: Box<dyn Widget> = if radio {
                        Box::new(
                            openapp_widgets::radio_group(selected)
                                .option(0, "Zero")
                                .option(1, "One")
                                .option(2, "Two")
                                .orientation(if vertical {
                                    openapp_geo::Orientation::Vertical
                                } else {
                                    openapp_geo::Orientation::Horizontal
                                })
                                .accessibility_label("Strip")
                                .width(360.0)
                                .height(120.0),
                        )
                    } else {
                        Box::new(
                            tab_panel(selected)
                                .tab(0, "Zero", container())
                                .tab(1, "One", container())
                                .tab(2, "Two", container())
                                .position(openapp_widgets::TabPosition::Leading)
                                .accessibility_label("Strip")
                                .width(360.0)
                                .height(120.0),
                        )
                    };
                    WidgetApp::root(column().child(widget))
                });
                let mut h = MountSpec::new(Size {
                    width: 400.0,
                    height: 160.0,
                })
                .unpainted()
                .install(app);
                let window = h.window_id();
                h.app_mut().set_layout_direction(window, direction);
                for _ in 0..3 {
                    h.tick();
                }
                assert!(h.ax_focus("Strip"));
                for key in if vertical {
                    [Key::ArrowLeft, Key::ArrowRight]
                } else {
                    [Key::ArrowUp, Key::ArrowDown]
                } {
                    h.press_key(key);
                    assert_eq!(
                        read.peek(),
                        1,
                        "out-of-axis key changed {radio}/{vertical}/{direction:?}"
                    );
                }
                let forward = if vertical {
                    Key::ArrowDown
                } else if direction.is_rtl() {
                    Key::ArrowLeft
                } else {
                    Key::ArrowRight
                };
                let backward = if vertical {
                    Key::ArrowUp
                } else if direction.is_rtl() {
                    Key::ArrowRight
                } else {
                    Key::ArrowLeft
                };
                for (key, want) in [
                    (Key::End, 2),
                    (forward, if radio { 0 } else { 2 }),
                    (Key::Home, 0),
                    (backward, if radio { 2 } else { 0 }),
                ] {
                    h.press_key(key);
                    assert_eq!(read.peek(), want, "{radio}/{vertical}/{direction:?}");
                }
            }
        }
    });
}
