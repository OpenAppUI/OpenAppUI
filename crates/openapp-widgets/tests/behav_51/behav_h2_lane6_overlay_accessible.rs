//! The overlay and composite widgets take the shared accessibility builders.
//!
//! `Splitter`, `MenuBar`, `Popover`, `Alert`, `Confirm` and `ToastQueue`
//! implement `Accessible`: `.accessibility_label("X")` names the node each one
//! publishes (the divider, the bar, the popover's panel, the alert dialog,
//! the toast region) and `.accessibility_hidden()` removes it. Observed on the
//! actual published AccessKit tree of a mounted window.

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Accessible, Widget, WidgetApp};
use openapp_widgets::{
    alert, button, column, confirm, popover, splitter, text, MenuBar, ToastQueue,
};

use crate::common::on_main;

/// Every published `(role, label)` of a mounted window.
fn published(app: WidgetApp) -> Vec<(accesskit::Role, Option<String>)> {
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 800.0,
        height: 600.0,
    })
    .unpainted()
    .install(app);
    for _ in 0..4 {
        let _ = h.tick();
    }
    let rt = h.app().runtime(h.window_id()).unwrap();
    rt.publish_full_ax_tree()
        .into_accesskit()
        .nodes
        .into_iter()
        .map(|(_, n)| (n.role(), n.label().map(str::to_owned)))
        .collect()
}

fn rooted<W: Widget + 'static>(build: impl Fn() -> W + 'static) -> WidgetApp {
    WidgetApp::new_once(move || WidgetApp::root(column().child(build())))
}

struct Case {
    name: &'static str,
    role: accesskit::Role,
    labelled: fn() -> WidgetApp,
    hidden: fn() -> WidgetApp,
}

fn menu_def() -> openapp_platform_services::MenuDef {
    openapp_platform_services::MenuDef::new(
        "Application",
        vec![openapp_platform_services::MenuItem::submenu(
            openapp_platform_services::MenuDef::new("File", vec![]),
        )],
    )
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "Splitter",
            role: accesskit::Role::Splitter,
            labelled: || rooted(|| splitter(vec![text("L"), text("R")]).accessibility_label("X")),
            hidden: || rooted(|| splitter(vec![text("L"), text("R")]).accessibility_hidden()),
        },
        Case {
            name: "MenuBar",
            role: accesskit::Role::Menu,
            labelled: || rooted(|| MenuBar::new(menu_def()).accessibility_label("X")),
            hidden: || rooted(|| MenuBar::new(menu_def()).accessibility_hidden()),
        },
        Case {
            name: "Popover",
            role: accesskit::Role::Group,
            labelled: || {
                rooted(|| {
                    popover(Signal::new(true), || text("body"))
                        .trigger(button("More"))
                        .accessibility_label("X")
                })
            },
            hidden: || {
                rooted(|| {
                    popover(Signal::new(true), || text("body"))
                        .trigger(button("More"))
                        .accessibility_hidden()
                })
            },
        },
        Case {
            name: "Alert",
            role: accesskit::Role::AlertDialog,
            labelled: || rooted(|| alert(Signal::new(true), "Saved").accessibility_label("X")),
            hidden: || rooted(|| alert(Signal::new(true), "Saved").accessibility_hidden()),
        },
        Case {
            name: "Confirm",
            role: accesskit::Role::AlertDialog,
            labelled: || rooted(|| confirm(Signal::new(true), "Delete?").accessibility_label("X")),
            hidden: || rooted(|| confirm(Signal::new(true), "Delete?").accessibility_hidden()),
        },
        Case {
            name: "ToastQueue",
            role: accesskit::Role::Group,
            labelled: || {
                WidgetApp::new_once(|| WidgetApp::root(text("page"))).with_detached(
                    WindowId::MAIN,
                    openapp_widget::OverlayOrigin::Window,
                    || ToastQueue::new().accessibility_label("X"),
                )
            },
            hidden: || {
                WidgetApp::new_once(|| WidgetApp::root(text("page"))).with_detached(
                    WindowId::MAIN,
                    openapp_widget::OverlayOrigin::Window,
                    || ToastQueue::new().accessibility_hidden(),
                )
            },
        },
    ]
}

#[test]
fn a_declared_name_names_the_published_node() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut failures = Vec::new();
            for case in cases() {
                let nodes = published((case.labelled)());
                if !nodes
                    .iter()
                    .any(|(role, label)| *role == case.role && label.as_deref() == Some("X"))
                {
                    failures.push(format!(
                        "{}: no {:?} node named \"X\" in {nodes:?}",
                        case.name, case.role
                    ));
                }
            }
            assert!(failures.is_empty(), "{}", failures.join("\n"));
        });
    });
}

#[test]
fn a_hidden_overlay_publishes_no_node() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut failures = Vec::new();
            for case in cases() {
                let shown = published((case.labelled)());
                assert!(
                    shown.iter().any(|(role, _)| *role == case.role),
                    "{}: control — the labelled twin publishes a {:?} node",
                    case.name,
                    case.role
                );
                let nodes = published((case.hidden)());
                let role_nodes: Vec<_> = nodes.iter().filter(|(r, _)| *r == case.role).collect();
                // The toast region and the popover panel publish a Group;
                // another Group (none in these fixtures) would be a false hit.
                if !role_nodes.is_empty() {
                    failures.push(format!(
                        "{}: hidden, yet published {role_nodes:?}",
                        case.name
                    ));
                }
            }
            assert!(failures.is_empty(), "{}", failures.join("\n"));
        });
    });
}
