//! D-12 / D-07 — the Accessibility pane reads as the published TREE.
//!
//! The owner's live run (Ledger): the published nodes rendered as a flat list
//! (only a collection's items were indented), every row carried a disclosure
//! triangle (leaf buttons included), and nothing collapsed. The node
//! inspector read `state: collapsed` on `button Data`, which looked like the
//! tree row's expansion leaking into the AX state.
//!
//! OBSERVABLE (what the owner sees, driven through the DevTools window's own
//! input path):
//!
//!  (a) Each row sits at its depth in the published tree: a button inside a
//!      group box sits one level under the group, a group inside that group
//!      one more (the pane's row model is the SAME projection its paint draws).
//!  (b) A press on a parent's chevron hides its children (the rows are gone)
//!      and a second press shows them again.
//!  (c) Left on a selected expanded parent collapses it; Left again steps the
//!      selection to its parent; Right expands it again.
//!  (d) A leaf row paints no chevron (its chevron band is the row's own
//!      background); a parent row does (D-07).
//!  (e) The inspector's `state` is the node's PUBLISHED state: `—` for a
//!      plain button, `collapsed` for a menu button whose menu is closed (it
//!      publishes `expanded: false`), and collapsing tree rows changes neither
//!      (D-07 second half — verified, not a leak).

use openapp_devtools::{pane_kit, AxInspectorPane, AxTreePane};
use openapp_geo::{Point, Rect, Size};
use openapp_platform::{Key, Modifiers};
use openapp_widget::devtools_bridge;
use openapp_widget::WidgetApp;
use openapp_widgets::{button, column, group_box, menu_button};

use super::ax_workspace_fixture::{devtools_window, AxWorkspace};
use crate::common::on_main;

const WIDE: Size = Size {
    width: 1000.0,
    height: 650.0,
};

/// Top-level `Top` button, an `Outer` group holding an `Inner` button and a
/// `Deep` group holding a `Leaf` button, and a `Data` menu button.
fn inspected() -> WidgetApp {
    WidgetApp::new(|| {
        WidgetApp::root(
            column()
                .child(button("Top"))
                .child(
                    group_box("Outer").body(
                        column()
                            .child(button("Inner"))
                            .child(group_box("Deep").body(button("Leaf"))),
                    ),
                )
                .child(menu_button(openapp_platform_services::MenuDef::new(
                    "Data",
                    vec![openapp_platform_services::MenuItem::item(
                        "Import",
                        None,
                        "test.d07.import",
                        openapp_signals::Event::new(),
                    )],
                ))),
        )
    })
}

/// The visible rows' (label, level) pairs.
fn rows(ws: &AxWorkspace) -> Vec<(String, u16)> {
    ws.with_pane("AxTreePane", |t: &AxTreePane| {
        t.rows().into_iter().map(|r| (r.label, r.level)).collect()
    })
}

/// The visible row index of the FIRST row labelled `label` (a group's own
/// node precedes anything inside it).
fn row_of(ws: &AxWorkspace, label: &str) -> Option<usize> {
    rows(ws).iter().position(|(l, _)| l == label)
}

fn level_of(ws: &AxWorkspace, label: &str) -> u16 {
    let rows = rows(ws);
    rows.iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("the tree lists a `{label}` row; rows: {rows:?}"))
        .1
}

/// The tree pane's window rect.
fn tree_bounds(ws: &AxWorkspace) -> Rect {
    let runtime = ws
        .hd
        .app()
        .runtime(devtools_window())
        .expect("DevTools runtime");
    let id = *runtime
        .find(openapp_platform::query::Query::type_name("AxTreePane"))
        .first()
        .expect("AxTreePane");
    runtime.native_bounds_for_test(id).expect("tree laid out")
}

/// The window-space centre of visible row `i`.
fn row_center(ws: &AxWorkspace, i: usize) -> Point {
    let local = ws
        .with_pane("AxTreePane", |t: &AxTreePane| t.row_center_for_test(i))
        .expect("row laid out");
    ws.window_point("AxTreePane", local)
}

/// The window-space x span of a row's chevron band at `level`: from the row's
/// leading inset to where the label starts (pane_kit's tree-row geometry:
/// the chevron's apex at inset + level·indent, the label 14px after it).
fn chevron_band(ws: &AxWorkspace, level: u16) -> (f32, f32) {
    let x0 = tree_bounds(ws).origin.x + pane_kit::INSET + f32::from(level) * pane_kit::TREE_INDENT;
    (x0 - 2.0, x0 + 10.0)
}

/// The window-space centre of visible row `i`'s chevron — the pane's own
/// click zone, single-sourced with its paint.
fn chevron_center(ws: &AxWorkspace, i: usize) -> Point {
    let local = ws
        .with_pane("AxTreePane", |t: &AxTreePane| {
            t.disclosure_center_for_test(i)
        })
        .unwrap_or_else(|| panic!("row {i} has children, so it has a chevron"));
    let pos = ws.window_point("AxTreePane", local);
    let (x0, x1) = chevron_band(ws, rows(ws)[i].1);
    assert!(
        pos.x >= x0 - 4.0 && pos.x <= x1 + 4.0,
        "the chevron's click zone sits on the chevron the row paints ({x0}..{x1}); got {}",
        pos.x
    );
    pos
}

fn key(ws: &mut AxWorkspace, key: Key) {
    let _ = ws.hd.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    let _ = ws.hd.tick();
}

fn focus_tree(ws: &mut AxWorkspace) {
    let runtime = ws
        .hd
        .app()
        .runtime(devtools_window())
        .expect("DevTools runtime");
    let id = *runtime
        .find(openapp_platform::query::Query::type_name("AxTreePane"))
        .first()
        .expect("AxTreePane");
    ws.hd
        .app_mut()
        .runtime_mut(devtools_window())
        .expect("runtime")
        .set_focus(Some(id));
    let _ = ws.hd.tick();
}

#[test]
fn d12_rows_nest_by_the_published_parent() {
    on_main(|| {
        let mut ws = AxWorkspace::new(inspected(), WIDE);
        let _ = ws.hd.tick();
        assert_eq!(
            level_of(&ws, "Top"),
            0,
            "D-12 (a): a top-level button sits at level 0"
        );
        assert_eq!(
            level_of(&ws, "Outer"),
            0,
            "D-12 (a): a top-level group sits at level 0"
        );
        assert_eq!(
            level_of(&ws, "Inner"),
            level_of(&ws, "Outer") + 1,
            "D-12 (a): a button inside the `Outer` group sits one level under it (the flat list \
             the owner saw put every widget at level 0); rows: {:?}",
            rows(&ws)
        );
        assert_eq!(
            level_of(&ws, "Deep"),
            level_of(&ws, "Outer") + 1,
            "D-12 (a): a group inside `Outer` sits one level under it"
        );
        assert_eq!(
            level_of(&ws, "Leaf"),
            level_of(&ws, "Deep") + 1,
            "D-12 (a): the button inside `Deep` sits one level under `Deep`"
        );
        openapp_widgets_testkit::dump(&mut ws.hd, "devtools/d-12/tree_expanded").expect("dump");
    });
}

#[test]
fn d12_a_parents_chevron_collapses_and_expands_it() {
    on_main(|| {
        let mut ws = AxWorkspace::new(inspected(), WIDE);
        let _ = ws.hd.tick();
        let outer = row_of(&ws, "Outer").expect("an `Outer` row");
        let chevron = chevron_center(&ws, outer);

        let _ = ws.hd.click_at(chevron);
        let collapsed = rows(&ws);
        assert!(
            row_of(&ws, "Inner").is_none() && row_of(&ws, "Leaf").is_none() && row_of(&ws, "Deep").is_none(),
            "D-12 (b): a press on `Outer`'s chevron hides everything inside it; rows: {collapsed:?}"
        );
        assert!(
            row_of(&ws, "Top").is_some() && row_of(&ws, "Outer").is_some(),
            "D-12 (b): the rest stays"
        );
        openapp_widgets_testkit::dump(&mut ws.hd, "devtools/d-12/outer_collapsed").expect("dump");

        let _ = ws.hd.click_at(chevron);
        assert!(
            row_of(&ws, "Inner").is_some() && row_of(&ws, "Leaf").is_some(),
            "D-12 (b): a second press shows `Outer`'s children again; rows: {:?}",
            rows(&ws)
        );
    });
}

#[test]
fn d12_left_and_right_collapse_expand_and_step_to_the_parent() {
    on_main(|| {
        let mut ws = AxWorkspace::new(inspected(), WIDE);
        let _ = ws.hd.tick();
        ws.select("Deep");
        focus_tree(&mut ws);
        let selected_label = |ws: &AxWorkspace| {
            ws.with_pane("AxTreePane", |t: &AxTreePane| {
                let sel = t.selection()?;
                devtools_bridge::ax_snapshot()
                    .into_iter()
                    .find(|h| h.target == sel)?
                    .announced_label
            })
        };
        assert_eq!(
            selected_label(&ws).as_deref(),
            Some("Deep"),
            "precondition: `Deep` selected"
        );

        key(&mut ws, Key::ArrowLeft);
        assert!(
            row_of(&ws, "Leaf").is_none(),
            "D-12 (c): Left on the expanded `Deep` collapses it; rows: {:?}",
            rows(&ws)
        );
        assert_eq!(
            selected_label(&ws).as_deref(),
            Some("Deep"),
            "D-12 (c): the selection stays on `Deep`"
        );

        key(&mut ws, Key::ArrowLeft);
        assert_eq!(
            selected_label(&ws).as_deref(),
            Some("Outer"),
            "D-12 (c): Left on a collapsed node steps to its parent"
        );

        key(&mut ws, Key::ArrowDown);
        key(&mut ws, Key::ArrowDown);
        assert_eq!(
            selected_label(&ws).as_deref(),
            Some("Deep"),
            "precondition: back on `Deep`"
        );
        key(&mut ws, Key::ArrowRight);
        assert!(
            row_of(&ws, "Leaf").is_some(),
            "D-12 (c): Right expands `Deep` again"
        );
    });
}

#[test]
fn d07_only_a_parent_row_paints_a_chevron() {
    on_main(|| {
        let mut ws = AxWorkspace::new(inspected(), WIDE);
        let _ = ws.hd.tick();
        let bounds = tree_bounds(&ws);
        // The chevron band of `label`'s row: every pixel the same as the row's
        // own background on the same line (mid-row, between the short label
        // and the bounds column), or not.
        let band_is_bare = |ws: &mut AxWorkspace, label: &str| -> bool {
            let i = row_of(ws, label).unwrap_or_else(|| panic!("a `{label}` row"));
            let level = rows(ws)[i].1;
            let cy = row_center(ws, i).y;
            let (x0, x1) = chevron_band(ws, level);
            let mid = bounds.origin.x + bounds.size.width * 0.5;
            let mut bare = true;
            let mut y = cy - 4.0;
            while y <= cy + 4.0 {
                let background = ws.hd.pixel_at_logical(mid, y);
                let mut x = x0;
                while x <= x1 {
                    bare &= ws.hd.pixel_at_logical(x, y) == background;
                    x += 1.0;
                }
                y += 1.0;
            }
            bare
        };
        assert!(
            !band_is_bare(&mut ws, "Outer"),
            "D-07 (d) control: the `Outer` group has children, so its row paints a chevron"
        );
        for leaf in ["Top", "Inner", "Leaf"] {
            assert!(
                band_is_bare(&mut ws, leaf),
                "D-07 (d): the leaf button `{leaf}` has no children, so its row paints no \
                 disclosure chevron (every row carried one in the owner's run)"
            );
        }
        openapp_widgets_testkit::dump(&mut ws.hd, "devtools/d-07/leaf_rows").expect("dump");
    });
}

#[test]
fn d07_the_inspector_state_is_the_published_state() {
    on_main(|| {
        let mut ws = AxWorkspace::new(inspected(), WIDE);
        let _ = ws.hd.tick();
        let state = |ws: &AxWorkspace| {
            ws.with_pane("AxInspectorPane", |p: &AxInspectorPane| {
                p.selected_view_for_test()
            })
            .expect("a node selected")
            .state
        };
        ws.select("Top");
        assert_eq!(
            state(&ws),
            "—",
            "D-07 (e): a plain button publishes no state flag"
        );

        ws.select("Data");
        let published = devtools_bridge::ax_snapshot()
            .into_iter()
            .find(|h| h.announced_label.as_deref() == Some("Data"))
            .expect("the `Data` menu button is published")
            .node
            .state
            .expanded;
        assert_eq!(
            published,
            Some(false),
            "precondition: a closed menu button publishes expanded = false"
        );
        assert_eq!(
            state(&ws),
            "collapsed",
            "D-07 (e): `collapsed` on `button Data` is the menu button's own published state (its \
             menu is closed), not the tree row's"
        );

        // Collapsing and expanding a tree row leaves every node's state alone.
        ws.select("Top");
        let outer = row_of(&ws, "Outer").expect("an `Outer` row");
        let chevron = chevron_center(&ws, outer);
        let _ = ws.hd.click_at(chevron);
        assert_eq!(
            state(&ws),
            "—",
            "D-07 (e): a collapsed tree row does not reach the AX state column"
        );
        let _ = ws.hd.click_at(chevron);
        assert_eq!(state(&ws), "—", "D-07 (e): nor does an expanded one");
    });
}

/// Verifier V2: the wide and narrow Accessibility workspaces were separate
/// pane pairs, so a live resize across the breakpoint (the D-02 scenario)
/// lost the selected node and the collapsed nodes. Both survive the flip,
/// both ways.
#[test]
fn d12_selection_and_collapse_survive_a_resize_across_the_breakpoint() {
    on_main(|| {
        let mut ws = AxWorkspace::new(inspected(), WIDE);
        let _ = ws.hd.tick();
        let outer = row_of(&ws, "Outer").expect("an `Outer` row");
        let _ = ws.hd.click_at(chevron_center(&ws, outer));
        ws.select("Top");
        let selected = |ws: &AxWorkspace| {
            ws.with_pane(
                "AxInspectorPane",
                |p: &openapp_devtools::AxInspectorPane| p.selected_view_for_test().map(|v| v.name),
            )
        };
        assert_eq!(
            selected(&ws).as_deref(),
            Some("Top"),
            "precondition: `Top` selected"
        );
        assert!(
            row_of(&ws, "Inner").is_none(),
            "precondition: `Outer` collapsed"
        );

        for (size, tag) in [
            (
                Size {
                    width: 600.0,
                    height: 400.0,
                },
                "narrow",
            ),
            (WIDE, "wide again"),
        ] {
            ws.hd.resize(size);
            for _ in 0..3 {
                let _ = ws.hd.tick();
            }
            assert_eq!(
                selected(&ws).as_deref(),
                Some("Top"),
                "D-12 ({tag}): the selected node survives the resize; rows: {:?}",
                rows(&ws)
            );
            assert!(
                row_of(&ws, "Outer").is_some() && row_of(&ws, "Inner").is_none(),
                "D-12 ({tag}): `Outer` stays collapsed across the resize; rows: {:?}",
                rows(&ws)
            );
        }
    });
}
