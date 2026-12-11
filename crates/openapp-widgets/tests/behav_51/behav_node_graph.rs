use crate::composed_editor_runtime as fixture;
use openapp_geo::space::{Point, Window};
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::*;
fn sample() -> GraphDocument {
    GraphDocument::new(
        vec![
            GraphNode::new(GraphNodeId::new(1), "Source", 30., 40.),
            GraphNode::new(GraphNodeId::new(2), "Result", 360., 100.),
        ],
        vec![
            GraphPort::new(
                GraphPortId::new(11),
                GraphNodeId::new(1),
                "Out",
                "number",
                PortDirection::Output,
            ),
            GraphPort::new(
                GraphPortId::new(12),
                GraphNodeId::new(1),
                "Feedback",
                "number",
                PortDirection::Input,
            )
            .capacity(Some(1)),
            GraphPort::new(
                GraphPortId::new(21),
                GraphNodeId::new(2),
                "In",
                "number",
                PortDirection::Input,
            )
            .capacity(Some(1)),
            GraphPort::new(
                GraphPortId::new(22),
                GraphNodeId::new(2),
                "Out",
                "number",
                PortDirection::Output,
            ),
        ],
        vec![],
    )
    .revision(1)
}
fn edge(id: u64, from: u64, to: u64) -> GraphEdge {
    GraphEdge::new(
        GraphEdgeId::new(id),
        GraphPortId::new(from),
        GraphPortId::new(to),
    )
}
#[test]
fn connection_validation_covers_direction_type_capacity_duplicates_and_cycles() {
    let base = sample();
    assert!(validate_graph(&base).is_ok());
    for e in [edge(30, 12, 21), edge(30, 11, 999)] {
        let mut d = base.clone();
        d.edges.push(e);
        assert!(validate_graph(&d).is_err());
    }
    let mut d = base.clone();
    d.ports[2].type_key = "text".into();
    d.edges.push(edge(30, 11, 21));
    assert!(validate_graph(&d).is_err());
    d = base.clone();
    d.edges.push(edge(30, 11, 21));
    assert!(validate_graph(&d).is_ok());
    d.edges.push(edge(31, 11, 21));
    assert!(validate_graph(&d).is_err());
    d.edges.pop();
    d.edges.push(edge(31, 22, 21));
    assert!(validate_graph(&d).is_err());
    d.edges.pop();
    d.edges.push(edge(31, 22, 12));
    assert!(validate_graph(&d).is_err());
    d.rules.allow_cycles = true;
    assert!(validate_graph(&d).is_ok());
    d.nodes[0].x = f32::NAN;
    assert!(validate_graph(&d).is_err());
    d.nodes[0].x = 0.;
    d.ports[0].id = GraphPortId::new(1);
    assert!(validate_graph(&d).is_err());
}
#[test]
fn removal_is_atomic_and_refuses_locked_incident_nodes() {
    let mut d = sample();
    d.edges.push(edge(30, 11, 21));
    let mut next = d.clone();
    GraphEdit::RemoveNode(GraphNodeId::new(1))
        .apply(&mut next)
        .unwrap();
    assert_eq!(next.nodes.len(), 1);
    assert_eq!(next.ports.len(), 2);
    assert!(next.edges.is_empty());
    let mut next = d.clone();
    GraphEdit::RemovePort(GraphPortId::new(11))
        .apply(&mut next)
        .unwrap();
    assert_eq!(next.nodes.len(), 2);
    assert_eq!(next.ports.len(), 3);
    assert!(next.edges.is_empty());
    d.nodes[1].locked = true;
    assert!(GraphEdit::RemoveNode(GraphNodeId::new(1))
        .apply(&mut d)
        .is_err());
    assert_eq!(d.nodes.len(), 2);
    assert_eq!(d.edges.len(), 1);
}
#[test]
fn clipboard_remaps_every_identity_and_reference_and_rejects_untrusted_shapes() {
    let mut d = sample();
    d.edges.push(edge(30, 11, 21));
    let f = GraphFragment::from_nodes(&d, &[GraphNodeId::new(1), GraphNodeId::new(2)]).unwrap();
    let json = f.to_json().unwrap();
    assert_eq!(GraphFragment::from_json(&json).unwrap(), f);
    GraphEdit::Paste {
        fragment: f,
        dx: 24.,
        dy: 12.,
    }
    .apply(&mut d)
    .unwrap();
    assert_eq!((d.nodes.len(), d.ports.len(), d.edges.len()), (4, 8, 2));
    assert_eq!(d.nodes[2].x, 54.);
    assert!(d.nodes[2].id.get() > 30);
    assert!(d.edges[1].from.get() > 30 && d.edges[1].to.get() > 30);
    validate_graph(&d).unwrap();
    for invalid in [
        "{}".to_string(),
        json.replace("\"version\":1", "\"version\":2"),
        json.replace("\"version\":1", "\"version\":1,\"unexpected\":true"),
        "x".repeat(1_048_577),
    ] {
        assert!(GraphFragment::from_json(&invalid).is_err());
    }
    assert!(GraphFragment::from_nodes(&sample(), &[GraphNodeId::new(404)]).is_err());
    let mut max = sample();
    max.nodes[0].id = GraphNodeId::new(u64::MAX);
    max.ports[0].node = GraphNodeId::new(u64::MAX);
    max.ports[1].node = GraphNodeId::new(u64::MAX);
    let f = GraphFragment::from_nodes(&sample(), &[GraphNodeId::new(1)]).unwrap();
    assert!(GraphEdit::Paste {
        fragment: f,
        dx: 0.,
        dy: 0.
    }
    .apply(&mut max)
    .is_err());
}
#[test]
fn move_previews_publish_once_cancel_and_conflict_restore_authoritative_source() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut h = None;
            let mut rt = fixture::mounted(|| {
                let v = NodeGraph::new(source.clone()).unwrap();
                h = Some(v.handle());
                v
            });
            let h = h.unwrap();
            let count = std::rc::Rc::new(std::cell::Cell::new(0));
            let c = count.clone();
            let _sub = h.applied().subscribe(move |_| c.set(c.get() + 1));
            h.begin_node_move(GraphNodeId::new(1)).unwrap();
            for n in 0..20 {
                h.preview_node_position(30. + n as f32, 80.).unwrap();
            }
            assert_eq!(source.peek(), sample());
            assert!(h.commit().unwrap());
            rt.flush_signals();
            assert_eq!(count.get(), 1);
            assert_eq!(source.peek().revision, 2);
            h.begin_node_move(GraphNodeId::new(1)).unwrap();
            h.preview_node_position(99., 99.).unwrap();
            h.cancel();
            assert_eq!(source.peek().nodes[0].x, 49.);
            assert_eq!(count.get(), 1);
            h.begin_node_move(GraphNodeId::new(1)).unwrap();
            h.preview_node_position(200., 200.).unwrap();
            source.update(|d| {
                d.revision += 1;
                d.nodes[0].label = "External".into();
            });
            rt.flush_signals();
            assert!(!h.commit().unwrap());
            assert!(h
                .error_signal()
                .peek()
                .unwrap()
                .to_string()
                .contains("changed"));
            assert_eq!(h.document().unwrap().nodes[0].label, "External");
        });
    });
}
#[test]
fn pointer_drag_connects_using_scene_hit_testing_and_escape_cancels_node_move() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut h = None;
            let mut rt = fixture::mounted(|| {
                let v = NodeGraph::new(source.clone()).unwrap();
                h = Some(v.handle());
                v
            });
            let h = h.unwrap();
            let b = fixture::canvas_bounds(&rt, "Node graph");
            let down = |x, y| {
                openapp_platform::input_recipe::MouseDown {
                    pos: Point::<Window>::new(b.origin.x + x, b.origin.y + y),
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            };
            let mv = |x, y| {
                openapp_platform::input_recipe::MouseMove {
                    pos: Point::<Window>::new(b.origin.x + x, b.origin.y + y),
                    modifiers: openapp_platform::Modifiers::NONE,
                }
                .build()
            };
            let up = |x, y| {
                openapp_platform::input_recipe::MouseUp {
                    pos: Point::<Window>::new(b.origin.x + x, b.origin.y + y),
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::NONE,
                }
                .build()
            };
            rt.dispatch_event(&down(220., 89.));
            rt.dispatch_event(&mv(360., 149.));
            rt.dispatch_event(&up(360., 149.));
            assert_eq!(source.peek().edges.len(), 1);
            assert_eq!(source.peek().edges[0].from, GraphPortId::new(11));
            assert_eq!(source.peek().revision, 2);
            rt.dispatch_event(&down(60., 55.));
            rt.dispatch_event(&mv(100., 65.));
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::Escape)
                    .build(),
            );
            assert_eq!(source.peek().nodes[0].x, 30.);
            assert!(h.select(GraphObject::Node(GraphNodeId::new(1))));
        });
    });
}
#[test]
fn accessible_port_actions_connect_without_drag_and_selection_survives_host_undo() {
    use openapp_platform::{AxGesture, AxTarget};
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut h = None;
            let mut rt = fixture::mounted(|| {
                let v = NodeGraph::new(source.clone()).unwrap();
                h = Some(v.handle());
                v
            });
            let h = h.unwrap();
            let mut painter = openapp_paint::test_support::MockPainter::default();
            let size = openapp_geo::Size {
                width: 900.,
                height: 500.,
            };
            rt.tick(&[], size, &mut painter);
            let owner = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| {
                    rt.arena().get(*id).is_some_and(|w| {
                        w.accessibility()
                            .is_some_and(|a| a.name.as_deref() == Some("Node graph"))
                    })
                })
                .unwrap()
                .0;
            let tree = rt.publish_full_ax_tree().into_accesskit();
            // Native text geometry keeps the label nodes in the published tree.
            // The portable compile-parity shaper intentionally returns zero-size labels.
            #[cfg(feature = "skia")]
            {
                let boxes: Vec<_> = tree
                    .nodes
                    .iter()
                    .filter(|(_, n)| n.role() == accesskit::Role::ComboBox)
                    .collect();
                assert_eq!(boxes.len(), 2);
                for (_, node) in boxes {
                    assert!(
                        !node.labelled_by().is_empty(),
                        "keyed connection controls need real label relationships"
                    );
                }
            }

            assert!(tree
                .nodes
                .iter()
                .any(|(_, n)| n.label().is_some_and(|s| s.contains("Out; Output; number"))));
            assert!(rt.ax_enqueue_action(AxTarget::Item { owner, key: 11 }, AxGesture::Press));
            rt.tick(&[], size, &mut painter);
            assert!(rt.ax_enqueue_action(AxTarget::Item { owner, key: 21 }, AxGesture::Press));
            rt.tick(&[], size, &mut painter);
            assert_eq!(source.peek().edges.len(), 1);
            h.select(GraphObject::Node(GraphNodeId::new(1)));
            let before = source.peek();
            h.edit(GraphEdit::MoveNode {
                id: GraphNodeId::new(1),
                x: 90.,
                y: 70.,
            })
            .unwrap();
            let mut next = before;
            next.revision = source.peek().revision + 1;
            source.set(next);
            rt.flush_signals();
            assert_eq!(
                h.selection_signal().peek(),
                Some(GraphObject::Node(GraphNodeId::new(1)))
            );
            assert_eq!(h.document().unwrap().nodes[0].x, 30.);
        });
    });
}
#[test]
fn read_only_host_rejection_and_stale_connections_cannot_publish() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut h = None;
            let _rt = fixture::mounted(|| {
                let v = NodeGraph::from_property(
                    Property::bound("doc", "Graph", source.clone()).read_only(true),
                )
                .unwrap();
                h = Some(v.handle());
                v
            });
            let h = h.unwrap();
            assert!(h
                .edit(GraphEdit::MoveNode {
                    id: GraphNodeId::new(1),
                    x: 2.,
                    y: 3.
                })
                .is_err());
            assert!(h.start_connection(GraphPortId::new(11)).is_err());
            assert_eq!(source.peek(), sample());
            let source = Signal::new(sample());
            let read = source.clone();
            let mut h = None;
            let mut rt = fixture::mounted(|| {
                let v = NodeGraph::from_property(Property::new(
                    "doc",
                    "Graph",
                    sample(),
                    move || PropertyValueState::Value(read.get()),
                    |_, _| {
                        Err(PropertyError::new(
                            PropertyErrorKind::Rejected,
                            "Host rejected",
                        ))
                    },
                ))
                .unwrap();
                h = Some(v.handle());
                v
            });
            let h = h.unwrap();
            h.begin_node_move(GraphNodeId::new(1)).unwrap();
            h.preview_node_position(100., 100.).unwrap();
            assert!(h.commit().is_err());
            assert_eq!(h.document().unwrap(), sample());
            assert_eq!(h.error_signal().peek().unwrap().message(), "Host rejected");
            h.start_connection(GraphPortId::new(11)).unwrap();
            source.update(|d| d.revision += 1);
            rt.flush_signals();
            assert!(h.finish_connection(GraphPortId::new(21)).is_err());
            assert!(h.document().unwrap().edges.is_empty());
        });
    });
}
#[cfg(feature = "skia")]
#[test]
fn native_graph_renders_connections_and_precise_node_inspector() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut d = sample();
            d.edges.push(edge(30, 11, 21));
            let mut h = None;
            let mut rt = fixture::mounted(|| {
                let v = NodeGraph::new(Signal::new(d)).unwrap();
                h = Some(v.handle());
                v
            });
            let h = h.unwrap();
            h.select(GraphObject::Node(GraphNodeId::new(1)));
            rt.flush_signals();
            let a = fixture::capture(&mut rt, "graph-node");
            let b = fixture::canvas_bounds(&rt, "Node graph");
            let at = |x: usize, y: usize| &a[(y * 900 + x) * 4..(y * 900 + x) * 4 + 4];
            let x = (b.origin.x + 45.) as usize;
            let y = (b.origin.y + 51.) as usize;
            let bg = at(x, y + 20);
            let ink = (y..y + 14)
                .flat_map(|row| (x..x + 70).map(move |col| (col, row)))
                .filter(|&(col, row)| at(col, row) != bg)
                .count();
            assert!(ink > 30);
            h.select(GraphObject::Edge(GraphEdgeId::new(30)));
            rt.flush_signals();
            let c = fixture::capture(&mut rt, "graph-edge");
            assert_ne!(a, c);
        });
    });
}
#[test]
fn transformed_pointer_release_uses_final_position_and_invalid_preview_rolls_back() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut h = None;
            let mut rt = fixture::mounted(|| {
                let v = NodeGraph::new(source.clone()).unwrap();
                h = Some(v.handle());
                v
            });
            let h = h.unwrap();
            h.view_handle().zoom_at(Point::new(0., 0.), 1.2);
            h.view_handle().pan_by(7., 9.);
            let b = fixture::canvas_bounds(&rt, "Node graph");
            let map = |x, y| {
                let p = h
                    .view_handle()
                    .viewport_signal()
                    .peek()
                    .to_affine()
                    .transform_point(Point::<openapp_geo::space::Local>::new(x, y));
                Point::<Window>::new(b.origin.x + p.x, b.origin.y + p.y)
            };
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: map(60., 55.),
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: map(90., 75.),
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::NONE,
                }
                .build(),
            );
            let n = source.peek().nodes[0].clone();
            assert!((n.x - 60.).abs() < 0.001);
            assert!((n.y - 60.).abs() < 0.001);
            h.begin_node_move(GraphNodeId::new(1)).unwrap();
            h.preview_node_position(100., 100.).unwrap();
            assert!(h.preview_node_position(f32::NAN, 3.).is_err());
            assert!(h.commit().is_err());
            assert_eq!(source.peek().nodes[0], n);
        });
    });
}
#[cfg(feature = "skia")]
#[test]
fn native_large_text_dark_rtl_expands_nodes_and_keeps_model_positions() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut rt = fixture::mounted(|| NodeGraph::new(source.clone()).unwrap());
            let before = fixture::object_rect(&rt, "Node graph", 1);
            let _reset = fixture::PreferencesReset::large_text();
            rt.subscribe_theme(Signal::new(openapp_style::Theme::dark()));
            rt.set_direction_for_test(openapp_geo::LayoutDirection::Rtl);
            fixture::capture(&mut rt, "graph-large-dark-rtl");
            let after = fixture::object_rect(&rt, "Node graph", 1);
            assert!(after[2] - after[0] > before[2] - before[0]);
            assert_eq!(source.peek(), sample());
        });
    });
}
#[test]
fn generated_ids_do_not_reuse_deleted_objects_or_clipboard_source_ids() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(sample());
            let mut h = None;
            let _rt = fixture::mounted(|| {
                let v = NodeGraph::new(source.clone()).unwrap();
                h = Some(v.handle());
                v
            });
            let h = h.unwrap();
            h.start_connection(GraphPortId::new(11)).unwrap();
            h.finish_connection(GraphPortId::new(21)).unwrap();
            let first = source.peek().edges[0].id;
            h.edit(GraphEdit::Disconnect(first)).unwrap();
            h.start_connection(GraphPortId::new(11)).unwrap();
            h.finish_connection(GraphPortId::new(21)).unwrap();
            assert!(source.peek().edges[0].id > first);
            let fragment = GraphFragment::from_nodes(&sample(), &[GraphNodeId::new(1)]).unwrap();
            let source_ids = fragment
                .nodes
                .iter()
                .map(|n| n.id.get())
                .chain(fragment.ports.iter().map(|p| p.id.get()))
                .collect::<std::collections::HashSet<_>>();
            let mut empty = GraphDocument::default();
            GraphEdit::Paste {
                fragment,
                dx: 0.,
                dy: 0.,
            }
            .apply(&mut empty)
            .unwrap();
            assert!(empty
                .nodes
                .iter()
                .all(|n| !source_ids.contains(&n.id.get())));
            assert!(empty
                .ports
                .iter()
                .all(|p| !source_ids.contains(&p.id.get())));
        });
    });
}
