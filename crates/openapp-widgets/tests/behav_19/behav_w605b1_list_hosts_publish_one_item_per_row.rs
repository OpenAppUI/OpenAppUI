//! **w6-05b1 — every list host publishes ONE accessibility item per row, with
//! its place in the set.**
//!
//! Measured on sniff c591dad5cc: Dropdown, Combobox and VirtualList publish
//! synthetic `ListBoxOption` items (each built by hand); Menu publishes its
//! rows as ARENA nodes without `position_in_set` / `size_of_set`; the
//! CommandPalette publishes no row items at all (its `ListBox` carries only the
//! query). After this card every host's items come from the one door,
//! `openapp_widget::items::ax_item`: one node per row, parented under the
//! host's container node, raw AccessKit `position_in_set = k` (public ordinal
//! `k + 1`), `size_of_set = n`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_platform_services::MenuItem;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Sizable as _, Widget, WidgetApp};
use openapp_widgets::{
    column, command_palette, text, virtual_list, ComboboxBody, DropdownBody, Menu,
};

use crate::common::on_main;

const SURFACE: Size = Size {
    width: 360.0,
    height: 420.0,
};
const LABELS: [&str; 4] = ["Alpha", "Bravo", "Charlie", "Delta"];

/// One published row: its label, raw AccessKit `position_in_set`, `size_of_set`.
type Row = (Option<String>, Option<usize>, Option<usize>);

/// The `item` children of the (first) `container` node, in child order.
fn rows_under(
    update: &accesskit::TreeUpdate,
    container: accesskit::Role,
    item: accesskit::Role,
) -> Result<Vec<Row>, String> {
    let node = |id: &accesskit::NodeId| {
        update
            .nodes
            .iter()
            .find(|(nid, _)| nid == id)
            .map(|(_, n)| n)
    };
    let (_, parent) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == container)
        .ok_or_else(|| format!("no {container:?} container published"))?;
    let all = update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == item)
        .count();
    let rows: Vec<Row> = parent
        .children()
        .iter()
        .filter_map(node)
        .filter(|n| n.role() == item)
        // w6-05b2-ii (F7 / ruling 3): a mounted row's item carries no name of
        // its own — its content names it; the row's name is its own label,
        // else its labelled content (in tree order).
        .map(|n| {
            (
                n.label()
                    .map(str::to_string)
                    .or_else(|| content_name(update, n)),
                n.position_in_set(),
                n.size_of_set(),
            )
        })
        .collect();
    if rows.len() != all {
        return Err(format!(
            "{all} {item:?} nodes published, {} of them under the {container:?}",
            rows.len()
        ));
    }
    Ok(rows)
}

/// One item per row, in row order, each in its place of an `n`-row set.
/// The labels of `item`'s descendants, in tree order, joined by a space —
/// the name a mounted row's content gives its item (`None` if it has none).
fn content_name(update: &accesskit::TreeUpdate, item: &accesskit::Node) -> Option<String> {
    fn walk(update: &accesskit::TreeUpdate, node: &accesskit::Node, out: &mut Vec<String>) {
        for child in node.children() {
            if let Some((_, c)) = update.nodes.iter().find(|(id, _)| id == child) {
                if let Some(label) = c.label() {
                    out.push(label.to_string());
                }
                walk(update, c, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(update, item, &mut out);
    (!out.is_empty()).then(|| out.join(" "))
}

fn one_item_per_row(rows: &[Row], labels: &[&str]) -> Result<(), String> {
    let n = labels.len();
    let want: Vec<Row> = labels
        .iter()
        .enumerate()
        .map(|(k, l)| (Some(l.to_string()), Some(k), Some(n)))
        .collect();
    if rows == want.as_slice() {
        Ok(())
    } else {
        Err(format!("published {rows:?}, want {want:?}"))
    }
}

fn runtime_tree(win: u64, root: Box<dyn Widget>) -> accesskit::TreeUpdate {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(win).unwrap()));
    let (id, _h) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    let mut painter = MockPainter::new();
    rt.tick(&[], SURFACE, &mut painter as &mut dyn Painter);
    rt.tick(&[], SURFACE, &mut painter as &mut dyn Painter);
    rt.publish_full_ax_tree().into_accesskit()
}

fn app_tree(root: impl FnOnce() -> Box<dyn Widget> + 'static) -> accesskit::TreeUpdate {
    let root = std::cell::RefCell::new(Some(root));
    let app = WidgetApp::new(move || {
        WidgetApp::root(column().child((root.borrow_mut().take().expect("built once"))()))
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(SURFACE)
        .unpainted()
        .install(app);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit()
}

// SEAM-TEST-TAXONOMY: cell=A11Y-ITEMS × L8; kind=mechanism-witness; mechanism=each list host of w6-05b1 (Menu, Dropdown's open list, Combobox's open list, CommandPalette, VirtualList) publishes one accessibility item per row under its container, in row order, with raw AccessKit position_in_set = k (public ordinal k + 1) and size_of_set = n
#[test]
fn every_list_host_publishes_one_item_per_row_in_its_place() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut failures = Vec::new();
        let scope = SignalScope::new();
        scope.run(|| {
            let menu = runtime_tree(96_051, Box::new(Menu::new(LABELS.iter().map(|l| MenuItem::item(*l, None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_w605b1_list_hosts_publish_one_item_per_row.rs:115", openapp_signals::Event::new())).collect())));
            if let Err(e) = rows_under(&menu, accesskit::Role::Menu, accesskit::Role::MenuItem).and_then(|r| one_item_per_row(&r, &LABELS)) {
                failures.push(format!("Menu: {e}"));
            }

            let selected = Signal::new(0usize);
            let body = DropdownBody::new_for_test(LABELS.iter().enumerate().map(|(i, l)| (i, l.to_string())).collect(), selected);
            body.set_open_for_test(true);
            let dropdown = runtime_tree(96_052, Box::new(body));
            if let Err(e) = rows_under(&dropdown, accesskit::Role::ListBox, accesskit::Role::ListBoxOption).and_then(|r| one_item_per_row(&r, &LABELS)) {
                failures.push(format!("Dropdown list: {e}"));
            }

            let body = ComboboxBody::new_for_test(LABELS.iter().map(|l| l.to_string()).collect(), 10);
            body.set_open_for_test(true);
            let combobox = runtime_tree(96_053, Box::new(body));
            if let Err(e) = rows_under(&combobox, accesskit::Role::ListBox, accesskit::Role::ListBoxOption).and_then(|r| one_item_per_row(&r, &LABELS)) {
                failures.push(format!("Combobox list: {e}"));
            }
        });

        let palette = app_tree(|| {
            let items = Signal::new(
                LABELS
                    .iter()
                    .map(|l| l.to_string())
                    .collect::<Vec<String>>(),
            );
            Box::new(command_palette(Signal::new(true)).items(items))
        });
        if let Err(e) = rows_under(
            &palette,
            accesskit::Role::ListBox,
            accesskit::Role::ListBoxOption,
        )
        .and_then(|r| one_item_per_row(&r, &LABELS))
        {
            failures.push(format!("CommandPalette: {e}"));
        }

        let list = app_tree(|| {
            Box::new(
                virtual_list(
                    openapp_model::VecModel::from(
                        LABELS
                            .iter()
                            .map(|l| l.to_string())
                            .collect::<Vec<String>>(),
                    ),
                    |s: &String, _| text(s.clone()),
                )
                .row_height(24.0)
                .width(200.0)
                .height(200.0),
            )
        });
        if let Err(e) = rows_under(
            &list,
            accesskit::Role::ListBox,
            accesskit::Role::ListBoxOption,
        )
        .and_then(|r| one_item_per_row(&r, &LABELS))
        {
            failures.push(format!("VirtualList: {e}"));
        }

        assert!(
            failures.is_empty(),
            "[w6-05b1] one accessibility item per row, in its place:\n{}",
            failures.join("\n")
        );
    });
}
