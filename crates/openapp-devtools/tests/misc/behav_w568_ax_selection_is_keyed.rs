//! **The Accessibility workspace's selection is keyed by the AX node, not by
//! its row** (card `w5-68` (f), the class `w5-24` removed everywhere else).
//!
//! A row position names whatever node sits there now: a node inserted above
//! the selected one slides the selection onto its neighbour, and a removed
//! node leaves it pointing at the row that took its place. The selection
//! holds the node's `AxTarget` instead, so it follows the node through every
//! change of the inspected tree, and a node the snapshot no longer has drops
//! out — the inspector shows nothing selected, never a stand-in.
//!
//! Three legs, through the production pair (`accessibility_panes`) mounted
//! beside a keyed list of buttons in one window (the single-`MAIN` shim):
//! a node inserted above the selected one leaves the inspector on the SAME
//! node; removing the selected node empties it (no phantom); the pane source
//! holds no positional selection and no second "armed" target beside it.
//! A guard leg keeps the keyboard walk (ArrowDown selects the next node).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::devtools_bridge::{self, InspectRequest};
use openapp_widget::Sizable as _;
use openapp_widget::{for_each, Widget, WidgetApp};
use openapp_widgets::{button, column, Splitter};

use openapp_devtools::{
    accessibility_panes, install_devtools_with, AxInspectorPane, AxNodeView, AxTreePane,
    DevToolsConfig,
};

use crate::common::on_main;

const WIN: Size = Size {
    width: 900.0,
    height: 700.0,
};

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn mount(items: Signal<Vec<String>>) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    // The demand group is not under test: the pair is built OUT of the
    // Accessibility group and the snapshot demand is switched on directly.
    let panes = RefCell::new(Some(accessibility_panes(Signal::new(0), WindowId::MAIN)));
    let app = openapp_devtools::in_instrument_palette(WidgetApp::new(move || {
        let (tree, inspector) = panes.borrow_mut().take().expect("built once");
        let list = items.clone();
        WidgetApp::root(
            column()
                .child(for_each(
                    move || list.get(),
                    |name: &String| name.clone(),
                    |name: &String| button(name.clone()),
                ))
                // Heat 2 / U5-1 a3: the panes FILL the box their host assigns; the
                // split takes the column's remaining height.
                .child(
                    Splitter::new_boxed(vec![
                        (tree).into_boxed_widget(),
                        (inspector).into_boxed_widget(),
                    ])
                    .flex_grow(1.0),
                ),
        )
    }));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    devtools_bridge::request(InspectRequest::AxSnapshot {
        window: WindowId::MAIN,
        enabled: true,
    });
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn pane<P: 'static, R>(
    h: &HeadlessHarness<WidgetApp>,
    type_name: &str,
    f: impl FnOnce(&P) -> R,
) -> R {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let id = rt.find(openapp_platform::query::Query::type_name(type_name))[0];
    let arena = rt.arena();
    let w: &dyn Widget = arena.get(id).expect("pane in the arena");
    f((w as &dyn std::any::Any)
        .downcast_ref::<P>()
        .expect("pane downcasts"))
}

fn inspected(h: &HeadlessHarness<WidgetApp>) -> Option<AxNodeView> {
    pane(h, "AxInspectorPane", |i: &AxInspectorPane| {
        i.selected_view_for_test()
    })
}

fn name_of(view: &Option<AxNodeView>) -> Option<&str> {
    view.as_ref().map(|v| v.name.as_str())
}

#[test]
fn a_node_inserted_above_the_selection_leaves_it_on_the_same_node() {
    on_main(|| {
        let items = Signal::new(names(&["Alpha", "Bravo", "Charlie"]));
        let mut h = mount(items.clone());
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "Bravo";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let label: &str = __w606_input_1;

            let idx = devtools_bridge::ax_snapshot()
                .iter()
                .position(|hit| hit.announced_label.as_deref() == Some(label))
                .unwrap_or_else(|| panic!("the snapshot lists a `{label}` node"));
            let pos = pane(h, "AxTreePane", |t: &AxTreePane| t.row_center_for_test(idx))
                .unwrap_or_else(|| panic!("the tree lays out the `{label}` row"));
            let pos = pane_native_point(h, "AxTreePane", pos);
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let before = inspected(&h);
        assert_eq!(
            name_of(&before),
            Some("Bravo"),
            "precondition: the click selects Bravo"
        );
        items.set(names(&["Alpha", "Aleph", "Bravo", "Charlie"]));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = inspected(&h);
        assert_eq!(
            name_of(&after),
            Some("Bravo"),
            "a node inserted above the selected one must leave the selection on the SAME \
             node; the inspector now shows {:?}",
            name_of(&after)
        );
    });
}

#[test]
fn removing_the_selected_node_empties_the_selection() {
    on_main(|| {
        let items = Signal::new(names(&["Alpha", "Bravo", "Charlie"]));
        let mut h = mount(items.clone());
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "Bravo";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let label: &str = __w606_input_1;

            let idx = devtools_bridge::ax_snapshot()
                .iter()
                .position(|hit| hit.announced_label.as_deref() == Some(label))
                .unwrap_or_else(|| panic!("the snapshot lists a `{label}` node"));
            let pos = pane(h, "AxTreePane", |t: &AxTreePane| t.row_center_for_test(idx))
                .unwrap_or_else(|| panic!("the tree lays out the `{label}` row"));
            let pos = pane_native_point(h, "AxTreePane", pos);
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            name_of(&inspected(&h)),
            Some("Bravo"),
            "precondition: Bravo selected"
        );
        items.set(names(&["Alpha", "Charlie"]));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = inspected(&h);
        assert!(
            after.is_none(),
            "the selected node is gone: nothing is selected, no stand-in; the inspector \
             shows {:?}",
            name_of(&after)
        );
    });
}

#[test]
fn arrow_down_selects_the_next_node() {
    on_main(|| {
        let items = Signal::new(names(&["Alpha", "Bravo", "Charlie"]));
        let mut h = mount(items);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "Bravo";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let label: &str = __w606_input_1;

            let idx = devtools_bridge::ax_snapshot()
                .iter()
                .position(|hit| hit.announced_label.as_deref() == Some(label))
                .unwrap_or_else(|| panic!("the snapshot lists a `{label}` node"));
            let pos = pane(h, "AxTreePane", |t: &AxTreePane| t.row_center_for_test(idx))
                .unwrap_or_else(|| panic!("the tree lays out the `{label}` row"));
            let pos = pane_native_point(h, "AxTreePane", pos);
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let tree = {
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            rt.find(openapp_platform::query::Query::type_name("AxTreePane"))[0]
        };
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .set_focus(Some(tree));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.press_key(Key::ArrowDown);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            name_of(&inspected(&h)),
            Some("Charlie"),
            "ArrowDown walks the selection to the next node in the tree"
        );
    });
}

/// The pane holds ONE selection, keyed by the node: no positional
/// `Option<usize>` selection, and no second "armed" target resolved beside it
/// (the key IS the target the inspector's actions fire at).
#[test]
fn the_pane_holds_no_positional_selection_and_no_armed_twin() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/inner/panes_widget/accessibility.rs"
    );
    let src = std::fs::read_to_string(path).expect("read accessibility.rs");
    let mut out = Vec::new();
    if src.contains("Signal<Option<usize>>") {
        out.push("a positional `Signal<Option<usize>>` selection");
    }
    if src
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|word| word == "armed")
    {
        out.push("an `armed` target beside the selection");
    }
    assert!(
        out.is_empty(),
        "accessibility.rs still holds: {}",
        out.join("; ")
    );
}

fn pane_native_point(
    h: &HeadlessHarness<WidgetApp>,
    kind: &str,
    point: openapp_geo::space::Point<openapp_geo::space::Local>,
) -> Point {
    let runtime = h.app().runtime(WindowId::MAIN).expect("mounted runtime");
    let ids = runtime.find(openapp_platform::query::Query::type_name(kind));
    assert_eq!(ids.len(), 1, "fixture requires one owning pane: {kind}");
    let arena = runtime.arena();
    let widget = arena.get(ids[0]).unwrap();
    runtime
        .with_geometry_frame_for_test(ids[0], |frame| {
            let any = widget as &dyn std::any::Any;
            if let Some(pane) = any.downcast_ref::<openapp_devtools::AxTreePane>() {
                pane.native_point_for_test(frame, point)
            } else {
                any.downcast_ref::<openapp_devtools::AxInspectorPane>()
                    .expect("AX pane")
                    .native_point_for_test(frame, point)
            }
        })
        .flatten()
        .expect("live invertible pane owner")
}
