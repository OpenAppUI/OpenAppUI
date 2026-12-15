use crate::composed_editor_runtime as fixture;
use openapp_geo::{Size, WidgetId};
use openapp_model::{
    ColumnSpec, ColumnWidth, MapTreeModel, ModelPublisher, Selection, SelectionMode, TreeChange,
    TreeChildren, TreeModel, TreeNavigation,
};
use openapp_signals::{Signal, SignalRuntime, SignalScope};
#[cfg(feature = "skia")]
use openapp_widget::Widget;
use openapp_widgets::{text, tree_grid, TreeGrid};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
};
fn columns() -> Vec<ColumnSpec<u8>> {
    let mut name = ColumnSpec::new(0, "Name", ColumnWidth::Fixed(380.));
    name.resizable = true;
    name.sortable = true;
    vec![name, ColumnSpec::new(1, "Value", ColumnWidth::Fixed(300.))]
}
fn model() -> MapTreeModel<u64, String> {
    let mut m = MapTreeModel::new(1, "Root".into());
    for (p, id, s) in [(1, 2, "Branch"), (2, 3, "Grandchild"), (1, 4, "Sibling")] {
        m.insert_child(p, id, s.into()).unwrap();
    }
    m
}
fn grid(m: MapTreeModel<u64, String>) -> TreeGrid<MapTreeModel<u64, String>, u8> {
    tree_grid(m, columns(), 0, |id, col, item| {
        text(format!("{id}:{col} {}", item.cloned().unwrap_or_default()))
    })
    .unwrap()
}
fn tick(rt: &mut openapp_widget::Runtime) {
    let mut p = openapp_paint::test_support::MockPainter::default();
    for _ in 0..3 {
        rt.tick(
            &[],
            Size {
                width: 900.,
                height: 500.,
            },
            &mut p,
        );
    }
}
fn host(rt: &openapp_widget::Runtime) -> WidgetId {
    rt.bounds_snapshot_for_test()
        .into_iter()
        .find(|(id, _)| {
            rt.arena()
                .get(*id)
                .is_some_and(|w| w.type_name() == "TreeGrid")
        })
        .unwrap()
        .0
}
fn rows(rt: &openapp_widget::Runtime) -> Vec<(u64, usize, Option<bool>)> {
    let id = host(rt);
    rt.arena()
        .get(id)
        .unwrap()
        .accessibility_items()
        .unwrap()
        .items
        .into_iter()
        .filter(|i| i.node.role == openapp_widget::AxRole::Row)
        .map(|i| (i.key, i.node.state.level.unwrap(), i.node.state.expanded))
        .collect()
}
fn key(rt: &mut openapp_widget::Runtime, key: openapp_platform::Key) {
    rt.dispatch_event(&openapp_platform::input_recipe::KeyDown::new(key).build());
    tick(rt);
}
fn focus(rt: &mut openapp_widget::Runtime) {
    assert!(rt.ax_enqueue_action(
        openapp_platform::AxTarget::Widget(host(rt)),
        openapp_platform::AxGesture::Focus
    ));
    tick(rt);
}
#[test]
fn expansion_and_publication_share_tree_projection_with_stable_ids() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut m = model();
            let expanded = Signal::new(HashSet::from([1]));
            let mut rt = fixture::mounted(|| grid(m.clone()).expanded(expanded.clone()));
            tick(&mut rt);
            let before = rows(&rt);
            assert_eq!(before.len(), 3);
            assert_eq!(before[1], (openapp_widget::ax_key(&2u64), 2, Some(false)));
            expanded.update(|s| {
                s.insert(2);
            });
            tick(&mut rt);
            let after = rows(&rt);
            assert_eq!(after.len(), 4);
            assert_eq!(after[3].0, before[2].0);
            assert_eq!(after[2].1, 3);
            m.insert_child(1, 5, "New sibling".into()).unwrap();
            tick(&mut rt);
            assert_eq!(rows(&rt).len(), 5);
            m.remove_subtree(2).unwrap();
            tick(&mut rt);
            assert_eq!(rows(&rt).len(), 3);
            assert!(!rows(&rt)
                .iter()
                .any(|r| r.0 == openapp_widget::ax_key(&3u64)));
        });
    });
}
#[test]
fn keyboard_uses_tree_expansion_parent_child_and_existing_row_cursor() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let expanded = Signal::new(HashSet::from([1]));
            let selected = Signal::new(Selection::default());
            let mut rt = fixture::mounted(|| {
                grid(model())
                    .expanded(expanded.clone())
                    .node_selection(selected.clone())
            });
            tick(&mut rt);
            focus(&mut rt);
            key(&mut rt, openapp_platform::Key::Home);
            assert_eq!(selected.peek().first(), Some(&1));
            key(&mut rt, openapp_platform::Key::ArrowRight);
            assert_eq!(selected.peek().first(), Some(&2));
            key(&mut rt, openapp_platform::Key::ArrowRight);
            assert!(expanded.peek().contains(&2));
            key(&mut rt, openapp_platform::Key::ArrowRight);
            assert_eq!(selected.peek().first(), Some(&3));
            key(&mut rt, openapp_platform::Key::ArrowLeft);
            assert_eq!(selected.peek().first(), Some(&2));
            key(&mut rt, openapp_platform::Key::ArrowLeft);
            assert!(!expanded.peek().contains(&2));
            key(&mut rt, openapp_platform::Key::End);
            assert_eq!(selected.peek().first(), Some(&4));
        });
    });
}
#[cfg(feature = "skia")]
#[test]
fn mounted_ax_rows_expand_and_sort_headers_through_existing_actions() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let expanded = Signal::new(HashSet::from([1]));
            let mut sorting = None;
            let mut rt = fixture::mounted(|| {
                let g = grid(model()).expanded(expanded.clone());
                sorting = Some(g.sort_signal());
                g
            });
            tick(&mut rt);
            let owner = host(&rt);
            assert_eq!(
                rt.arena().get(owner).unwrap().accessibility().unwrap().role,
                openapp_widget::AxRole::TreeGrid
            );
            expansion(&mut rt, accesskit::Action::Expand);
            tick(&mut rt);
            assert!(expanded.peek().contains(&2));
            assert!(rt.ax_enqueue_action(
                openapp_platform::AxTarget::Item {
                    owner,
                    key: openapp_widget::ax_key(&("table-view-column-header", 0u8))
                },
                openapp_platform::AxGesture::Press
            ));
            tick(&mut rt);
            assert_eq!(*sorting.unwrap().peek().unwrap().column(), 0);
            expansion(&mut rt, accesskit::Action::Collapse);
            tick(&mut rt);
            assert!(!expanded.peek().contains(&2));
        });
    });
}
#[test]
fn root_only_lazy_projection_never_fetches_collapsed_children_or_adds_listeners() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            struct Lazy {
                publisher: openapp_model::TreeNotifier,
                queries: Rc<RefCell<Vec<u64>>>,
            }
            impl ModelPublisher for Lazy {
                type Change = TreeChange;
                fn notifier(&self) -> openapp_model::TreeNotifier {
                    self.publisher.clone()
                }
            }
            impl TreeNavigation for Lazy {
                type NodeId = u64;
                fn root_untracked(&self) -> u64 {
                    1
                }
                fn child_slots_untracked(&self, id: u64) -> TreeChildren<u64> {
                    self.queries.borrow_mut().push(id);
                    TreeChildren::dense(if id == 1 { vec![2, 3] } else { vec![4] })
                }
            }
            impl TreeModel for Lazy {
                type Item = String;
                fn parent_untracked(&self, id: u64) -> Option<u64> {
                    match id {
                        2 | 3 => Some(1),
                        4 => Some(2),
                        _ => None,
                    }
                }
                fn item_untracked(&self, id: u64) -> Option<String> {
                    (id != 2).then(|| id.to_string())
                }
                fn is_expandable_untracked(&self, id: u64) -> bool {
                    id == 1 || id == 2
                }
            }
            let publisher = openapp_model::TreeNotifier::new();
            let queries = Rc::new(RefCell::new(Vec::new()));
            let expanded = Signal::new(HashSet::new());
            let mut rt = fixture::mounted(|| {
                tree_grid(
                    Lazy {
                        publisher: publisher.clone(),
                        queries: queries.clone(),
                    },
                    columns(),
                    0,
                    |_, _, item| text(item.cloned().unwrap_or_else(|| "Pending".into())),
                )
                .unwrap()
                .expanded(expanded.clone())
            });
            tick(&mut rt);
            assert!(queries.borrow().is_empty());
            #[cfg(feature = "skia")]
            assert_eq!(publisher.listener_count(), 0);
            expanded.set(HashSet::from([1]));
            tick(&mut rt);
            assert_eq!(*queries.borrow(), vec![1]);
            assert_eq!(rows(&rt).len(), 3);
            expanded.set(HashSet::from([1, 2]));
            tick(&mut rt);
            assert_eq!(rows(&rt).len(), 4);
            assert!(!queries.borrow().contains(&3));
            #[cfg(feature = "skia")]
            assert_eq!(publisher.listener_count(), 0);
        });
    });
}
#[test]
fn large_model_mounts_only_table_band_and_keeps_stable_selection() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut m = MapTreeModel::new(1, "Root".into());
            for id in 2..5002 {
                m.insert_child(1, id, format!("Row {id}")).unwrap();
            }
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let mut selection = Selection::new(SelectionMode::Single);
            selection.select_only(4000);
            let selected = Signal::new(selection);
            let mut rt = fixture::mounted(|| {
                tree_grid(m, columns(), 0, move |_, _, item| {
                    count.set(count.get() + 1);
                    text(item.cloned().unwrap_or_default())
                })
                .unwrap()
                .expanded(Signal::new(HashSet::from([1])))
                .node_selection(selected.clone())
            });
            tick(&mut rt);
            assert!(
                calls.get() < 200,
                "native cells were eagerly built: {}",
                calls.get()
            );
            assert_eq!(selected.peek().first(), Some(&4000));
        });
    });
}
#[test]
fn no_op_expansion_and_invalid_ids_do_not_publish() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let g = grid(model());
            let expanded = g.expanded_signal();
            let writes = Rc::new(Cell::new(0));
            let sink = writes.clone();
            let _observe = openapp_signals::guarded_root_effect(move || {
                expanded.get();
                sink.set(sink.get() + 1);
            });
            SignalRuntime::flush();
            let before = writes.get();
            g.expand(999);
            g.collapse(1);
            SignalRuntime::flush();
            assert_eq!(writes.get(), before);
            g.expand(1);
            SignalRuntime::flush();
            assert_eq!(writes.get(), before + 1);
            g.expand(1);
            SignalRuntime::flush();
            assert_eq!(writes.get(), before + 1);
        });
    });
}

#[cfg(feature = "skia")]
fn expansion(rt: &mut openapp_widget::Runtime, action: accesskit::Action) {
    let tree = rt.publish_full_ax_tree().into_accesskit();
    let target = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::Row && n.row_index() == Some(1))
        .unwrap()
        .0;
    openapp_widgets_testkit::queue_ax_request(
        rt,
        accesskit::ActionRequest {
            action,
            target_tree: accesskit::TreeId::ROOT,
            target_node: target,
            data: None,
        },
    );
}

#[cfg(feature = "skia")]
#[test]
fn native_cells_keep_focus_and_ime_when_another_branch_expands() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let expanded = Signal::new(HashSet::from([1]));
            let content = Signal::new("seed".to_owned());
            let handles = Rc::new(RefCell::new(Vec::new()));
            let capture = handles.clone();
            let mut rt = fixture::mounted(|| {
                tree_grid(
                    model(),
                    columns(),
                    0,
                    move |id, col, _| -> Box<dyn Widget> {
                        if id == 4 && col == 0 {
                            let field = openapp_widgets::text_field_bound(content.clone());
                            capture.borrow_mut().push(field.handle());
                            Box::new(field.build())
                        } else {
                            Box::new(text(format!("{id}:{col}")))
                        }
                    },
                )
                .unwrap()
                .expanded(expanded.clone())
            });
            tick(&mut rt);
            let field = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| {
                    rt.arena()
                        .get(*id)
                        .is_some_and(|w| w.type_name() == "TextField")
                })
                .unwrap()
                .0;
            assert!(rt.ax_enqueue_action(
                openapp_platform::AxTarget::Widget(field),
                openapp_platform::AxGesture::Focus
            ));
            tick(&mut rt);
            rt.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                preedit: "かな".into(),
                cursor: Some((6, 6)),
            });
            let edit = handles.borrow().last().unwrap().clone();
            let composition = edit.composition_range();
            assert!(composition.is_some());
            expanded.update(|s| {
                s.insert(2);
            });
            tick(&mut rt);
            assert_eq!(rt.focus().focused().unwrap().id(), field);
            assert_eq!(edit.composition_range(), composition);
            assert_eq!(handles.borrow().len(), 1, "an existing key was rebuilt");
            key(&mut rt, openapp_platform::Key::ArrowLeft);
            assert!(
                expanded.peek().contains(&2),
                "a native editing key changed the hierarchy"
            );
            rt.dispatch_event(&openapp_platform::UiEvent::ImeCommit {
                text: "かな".into(),
            });
            assert!(edit.composition_range().is_none());
            assert!(edit.text().with(|s| s.contains("かな")));
        });
    });
}

#[test]
fn rtl_keyboard_mirrors_disclosure_without_changing_model_order() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let expanded = Signal::new(HashSet::from([1]));
            let selected = Signal::new(Selection::single(2));
            let mut rt = fixture::mounted(|| {
                grid(model())
                    .expanded(expanded.clone())
                    .node_selection(selected.clone())
            });
            rt.set_direction_for_test(openapp_geo::LayoutDirection::Rtl);
            tick(&mut rt);
            focus(&mut rt);
            key(&mut rt, openapp_platform::Key::ArrowLeft);
            assert!(expanded.peek().contains(&2));
            key(&mut rt, openapp_platform::Key::ArrowLeft);
            assert_eq!(selected.peek().first(), Some(&3));
            key(&mut rt, openapp_platform::Key::ArrowRight);
            assert_eq!(selected.peek().first(), Some(&2));
        });
    });
}

#[test]
fn general_table_selection_tracks_expansion_even_without_a_model_revision() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let expanded = Signal::new(HashSet::from([1]));
            let selected = Signal::new(Selection::single(4));
            let mut rt = fixture::mounted(|| {
                grid(model())
                    .expanded(expanded.clone())
                    .selection(selected.clone(), |r| r.cell(0).unwrap().node)
            });
            tick(&mut rt);
            assert_eq!(rows(&rt).len(), 3);
            expanded.set(HashSet::from([1, 2]));
            tick(&mut rt);
            assert_eq!(rows(&rt).len(), 4);
            assert_eq!(selected.peek().first(), Some(&4));
            let keys = rows(&rt).into_iter().map(|r| r.0).collect::<HashSet<_>>();
            assert!(keys.contains(&openapp_widget::ax_key(&3u64)));
        });
    });
}

#[cfg(feature = "skia")]
#[test]
fn header_resize_uses_the_same_width_owner_as_pointer_geometry() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt =
                fixture::mounted(|| grid(model()).expanded(Signal::new(HashSet::from([1]))));
            tick(&mut rt);
            let owner = host(&rt);
            let key = openapp_widget::ax_key(&("table-view-column-header", 0u8));
            assert!(rt.ax_enqueue_action(
                openapp_platform::AxTarget::Item { owner, key },
                openapp_platform::AxGesture::SetValue(440.)
            ));
            tick(&mut rt);
            let items = rt
                .arena()
                .get(owner)
                .unwrap()
                .accessibility_items()
                .unwrap();
            let header = items.items.iter().find(|i| i.key == key).unwrap();
            assert_eq!(header.rect.unwrap()[2], 440.);
            assert_eq!(
                header.node.state.numeric.as_ref().unwrap().value,
                Some(440.)
            );
            let tree = rt.publish_full_ax_tree().into_accesskit();
            let h = tree
                .nodes
                .iter()
                .find(|(_, n)| {
                    n.role() == accesskit::Role::ColumnHeader && n.label() == Some("Name")
                })
                .unwrap();
            assert_eq!(
                h.1.size_of_set(),
                Some(2),
                "a header's set is the columns, never the rows"
            );
        });
    });
}

#[cfg(feature = "skia")]
#[test]
fn source_publications_refresh_depth_disclosure_and_bound_values() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            use openapp_model::MovableTreeModel;
            let mut m = model();
            let content = Signal::new("sibling".to_owned());
            let captured = Rc::new(RefCell::new(None));
            let capture = captured.clone();
            let mut rt = fixture::mounted(|| {
                tree_grid(
                    m.clone(),
                    columns(),
                    0,
                    move |id, col, _| -> Box<dyn Widget> {
                        if id == 4 && col == 0 {
                            let field = openapp_widgets::text_field_bound(content.clone());
                            *capture.borrow_mut() = Some(field.handle());
                            Box::new(field.build())
                        } else {
                            Box::new(text(id.to_string()))
                        }
                    },
                )
                .unwrap()
                .expanded(Signal::new(HashSet::from([1, 2])))
            });
            tick(&mut rt);
            let field = captured.borrow().as_ref().unwrap().widget_id().unwrap();
            let initial = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| *id == field)
                .unwrap()
                .1;
            let buttons = |rt: &openapp_widget::Runtime| {
                rt.bounds_snapshot_for_test()
                    .into_iter()
                    .filter(|(id, _)| {
                        rt.arena()
                            .get(*id)
                            .is_some_and(|w| w.type_name() == "Button")
                    })
                    .count()
            };
            let count = buttons(&rt);
            m.insert_child(4, 5, "new child".into()).unwrap();
            tick(&mut rt);
            assert_eq!(
                buttons(&rt),
                count + 1,
                "a former leaf must gain disclosure through the table content refresh"
            );
            // The existing table content revision refreshes the visible cells;
            // edits remain with the application-owned source, not the row mount.
            assert_eq!(
                captured
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .text()
                    .with(|s| s.to_owned()),
                "sibling"
            );
            m.move_node(4, 2, 1).unwrap();
            tick(&mut rt);
            let current = captured.borrow().as_ref().unwrap().widget_id().unwrap();
            let moved = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| *id == current)
                .unwrap()
                .1;
            assert!(
                (moved.origin.x - initial.origin.x - 20.).abs() < 0.1,
                "retained row depth did not update: {initial:?} -> {moved:?}"
            );
        });
    });
}

/// The depth indent and the disclosure sit at the tree column's inline START:
/// a deeper row's toggle moves 20 px toward the inline end — rightward in a
/// left-to-right window, leftward in a right-to-left one. (The RTL keyboard
/// arm above covers keys; this one covers geometry.)
#[test]
fn rtl_mirrors_the_depth_indent_and_disclosure_geometry() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let toggles = |direction| {
                let mut rt =
                    fixture::mounted(|| grid(model()).expanded(Signal::new(HashSet::from([1, 2]))));
                rt.set_direction_for_test(direction);
                tick(&mut rt);
                let mut rects: Vec<_> = rt
                    .bounds_snapshot_for_test()
                    .into_iter()
                    .filter(|(id, _)| {
                        rt.arena()
                            .get(*id)
                            .is_some_and(|w| w.type_name() == "Button")
                    })
                    .map(|(_, r)| r)
                    .collect();
                rects.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
                let table = rt
                    .bounds_snapshot_for_test()
                    .into_iter()
                    .find(|(id, _)| *id == host(&rt))
                    .unwrap()
                    .1;
                (rects, table)
            };
            // Root (depth 0) and Branch (depth 1) are the expandable rows.
            let (ltr, ltr_table) = toggles(openapp_geo::LayoutDirection::Ltr);
            assert_eq!(ltr.len(), 2, "two expandable rows: {ltr:?}");
            let step = ltr[1].origin.x - ltr[0].origin.x;
            assert!((step - 20.).abs() < 0.5, "LTR indent moves right: {ltr:?}");
            let (rtl, rtl_table) = toggles(openapp_geo::LayoutDirection::Rtl);
            assert_eq!(rtl.len(), 2, "two expandable rows: {rtl:?}");
            let step = rtl[0].origin.x - rtl[1].origin.x;
            assert!(
                (step - 20.).abs() < 0.5,
                "RTL indent must move the deeper toggle LEFT by one level: {rtl:?}"
            );
            // Mirrored about the table: the root toggle's distance from the
            // table's right edge in RTL equals its distance from the left in LTR.
            let ltr_start = ltr[0].origin.x - ltr_table.origin.x;
            let rtl_start =
                rtl_table.origin.x + rtl_table.size.width - (rtl[0].origin.x + rtl[0].size.width);
            assert!(
                (ltr_start - rtl_start).abs() < 1.,
                "the root toggle sits at the inline start: LTR {ltr_start}, RTL {rtl_start}"
            );
        });
    });
}
