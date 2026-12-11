use super::*;

#[test]
fn actual_consumer_keeps_primary_and_zero_key_sources_as_distinct_editable_siblings() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, _) = mounted(1);
        let update = full(&h);
        let group = node(&update, "sources");
        let primary = node(&update, "primary");
        let header = node(&update, "header");
        let footer = node(&update, "footer");
        assert_eq!(
            update
                .nodes
                .iter()
                .find(|(id, _)| *id == group)
                .unwrap()
                .1
                .role(),
            Role::Group
        );
        assert_eq!(
            update
                .nodes
                .iter()
                .find(|(id, _)| *id == group)
                .unwrap()
                .1
                .children(),
            &[primary, header, footer]
        );
        assert!(update
            .nodes
            .iter()
            .find(|(id, _)| *id == group)
            .unwrap()
            .1
            .value()
            .is_none());
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let state = rt.ax_state_for_test();
        let owners: Vec<_> = runs(&update, header)
            .iter()
            .map(|run| state.ax_text_run_owner()[run].0)
            .collect();
        assert!(owners
            .iter()
            .all(|source| matches!(source, openapp_widget::AxTextOwner::Surface { key: 0, .. })));
        drop(state);
        assert_sources(update);
        openapp_widgets_testkit::dump(&mut h, "f1b-common-ax-siblings").unwrap();
    });
}
#[test]
fn runtime_routes_parent_and_run_targets_and_refuses_every_cross_source_endpoint() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, c) = mounted(1);
        let update = full(&h);
        let primary = node(&update, "primary");
        let header = node(&update, "header");
        let footer = node(&update, "footer");
        let group = node(&update, "sources");
        let p = runs(&update, primary)[0];
        let a = runs(&update, header)[0];
        let b = runs(&update, footer)[0];
        send(&mut h, wire(header, a, a, 1, 3));
        send(&mut h, wire(a, a, a, 2, 4));
        assert_eq!(
            c.deliveries
                .borrow()
                .iter()
                .map(|x| x.0)
                .collect::<Vec<_>>(),
            [AxActionTarget::TextSurface(0); 2]
        );
        let before = c.deliveries.borrow().len();
        for (target, anchor, focus) in [
            (header, p, a),
            (header, a, b),
            (primary, a, a),
            (group, p, p),
            (footer, a, a),
            (a, b, b),
        ] {
            send(&mut h, wire(target, anchor, focus, 0, 1));
        }
        assert_eq!(
            c.deliveries.borrow().len(),
            before,
            "target and both endpoints must name exactly the same source"
        );
        send(&mut h, wire(primary, p, p, 0, 3));
        assert_eq!(
            c.deliveries.borrow().last().unwrap().0,
            AxActionTarget::PrimaryText
        );
        send(&mut h, wire(header, a, a, 0, 999));
        assert_eq!(
            c.deliveries.borrow().len(),
            before + 1,
            "packed character endpoint must exist"
        );
    });
}
#[test]
fn legacy_to_compound_and_back_moves_original_primary_runs_without_changing_their_ids() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, c) = mounted(0);
        let first = full(&h);
        let primary = node(&first, "primary");
        let original = runs(&first, primary);
        let tree_id = first.tree_id;
        let mut tree = accesskit_consumer::Tree::new(first, true);
        c.mode.set(1);
        let update = incremental(&mut h);
        assert!(update.tree.is_none());
        tree.update_and_process_changes(update, &mut Changes);
        let compound = full(&h);
        assert_eq!(runs(&compound, node(&compound, "primary")), original);
        assert_eq!(
            tree.state()
                .node_by_tree_local_id(node(&compound, "primary"), tree_id)
                .unwrap()
                .document_range()
                .text(),
            "body"
        );
        let old_header = node(&compound, "header");
        let old_run = runs(&compound, old_header)[0];
        c.mode.set(0);
        tree.update_and_process_changes(incremental(&mut h), &mut Changes);
        assert_eq!(
            tree.state()
                .node_by_tree_local_id(primary, tree_id)
                .unwrap()
                .document_range()
                .text(),
            "body"
        );
        assert!(tree
            .state()
            .node_by_tree_local_id(old_header, tree_id)
            .is_none());
        send(&mut h, wire(old_header, old_run, old_run, 0, 1));
        assert!(c.deliveries.borrow().is_empty());
        let legacy = full(&h);
        assert_eq!(runs(&legacy, primary), original);
        send(&mut h, wire(primary, original[0], original[0], 1, 2));
        assert_eq!(
            c.deliveries.borrow().last().unwrap().0,
            AxActionTarget::Node
        );
    });
}
#[test]
fn every_malformed_descriptor_atomically_retires_additional_ranges_and_recovers_with_new_source_ids(
) {
    openapp_widgets_testkit::on_main(|| {
        for mode in [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 15] {
            let (mut h, c) = mounted(1);
            let first = full(&h);
            let primary_runs = runs(&first, node(&first, "primary"));
            let old = node(&first, "header");
            let old_run = runs(&first, old)[0];
            let owner = owner(&h);
            let tree_id = first.tree_id;
            let mut tree = accesskit_consumer::Tree::new(first, true);
            c.mode.set(mode);
            let rejected = incremental(&mut h);
            tree.update_and_process_changes(rejected, &mut Changes);
            let root = NodeId(owner.raw().get());
            assert_eq!(
                tree.state()
                    .node_by_tree_local_id(root, tree_id)
                    .unwrap()
                    .document_range()
                    .text(),
                "body"
            );
            assert!(
                tree.state().node_by_tree_local_id(old, tree_id).is_none(),
                "invalid descriptor class {mode}"
            );
            send(&mut h, wire(old, old_run, old_run, 0, 1));
            assert!(c.deliveries.borrow().is_empty());
            send(&mut h, wire(root, primary_runs[0], primary_runs[0], 0, 1));
            assert_eq!(
                c.deliveries.borrow().last().unwrap().0,
                AxActionTarget::PrimaryText,
                "honest explicit primary fallback"
            );
            c.mode.set(1);
            tree.update_and_process_changes(incremental(&mut h), &mut Changes);
            let recovered = full(&h);
            assert_ne!(node(&recovered, "header"), old);
            assert_eq!(runs(&recovered, node(&recovered, "primary")), primary_runs);
            assert_sources(recovered);
            c.mode.set(mode);
            let rejected_full = full(&h);
            let mut t = accesskit_consumer::Tree::new(rejected_full, true);
            c.mode.set(1);
            t.update_and_process_changes(incremental(&mut h), &mut Changes);
        }
    });
}
#[test]
fn no_geometry_keeps_source_identity_actions_and_focus_but_clears_all_native_character_geometry() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, c) = mounted(1);
        let id = owner(&h);
        openapp_widgets_testkit::drive::focus(&mut h, id);
        let first = full(&h);
        let header = node(&first, "header");
        let run = runs(&first, header)[0];
        let tree_id = first.tree_id;
        assert_eq!(first.focus, header);
        let mut tree = accesskit_consumer::Tree::new(first, true);
        let _ = incremental(&mut h);
        c.geometry.set(false);
        let update = incremental(&mut h);
        let run_update = &update
            .nodes
            .iter()
            .find(|(id, _)| *id == run)
            .expect("must reemit unchanged-version geometry loss")
            .1;
        assert!(run_update.bounds().is_none());
        assert!(run_update.character_positions().is_none());
        assert!(run_update.character_widths().is_none());
        assert_eq!(update.focus, header);
        tree.update_and_process_changes(update, &mut Changes);
        assert_eq!(
            tree.state()
                .node_by_tree_local_id(header, tree_id)
                .unwrap()
                .document_range()
                .text(),
            "region"
        );
        send(&mut h, wire(header, run, run, 1, 3));
        assert_eq!(
            c.deliveries.borrow().last().unwrap().0,
            AxActionTarget::TextSurface(0)
        );
        c.geometry.set(true);
        let recovered = incremental(&mut h);
        assert!(recovered
            .nodes
            .iter()
            .find(|(id, _)| *id == run)
            .expect("constant version recovery reemits")
            .1
            .bounds()
            .is_some());
        tree.update_and_process_changes(recovered, &mut Changes);
        assert_eq!(node(&full(&h), "header"), header);
        c.geometry.set(false);
        let absent_full = full(&h);
        assert!(absent_full
            .nodes
            .iter()
            .find(|(id, _)| *id == header)
            .unwrap()
            .1
            .bounds()
            .is_none());
    });
}
#[test]
fn source_focus_requires_owning_gui_focus_and_missing_source_or_malformed_focus_never_aliases() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, c) = mounted(1);
        assert_eq!(full(&h).focus, NodeId(0));
        let id = owner(&h);
        openapp_widgets_testkit::drive::focus(&mut h, id);
        let initial = full(&h);
        assert_eq!(initial.focus, node(&initial, "header"));
        c.focus.set(2);
        let update = incremental(&mut h);
        assert_eq!(update.focus, node(&full(&h), "footer"));
        c.focus.set(4);
        assert_eq!(incremental(&mut h).focus, NodeId(id.raw().get()));
        c.focus.set(1);
        c.mode.set(2);
        assert_eq!(incremental(&mut h).focus, NodeId(0));
        c.focus.set(0);
        assert_eq!(incremental(&mut h).focus, NodeId(id.raw().get()));
        c.focus.set(3);
        assert_eq!(full(&h).focus, NodeId(0));
    });
}
#[test]
fn original_widget_origin_and_fractional_dpi_anchor_source_and_run_geometry_once_to_actual_native_ink(
) {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, _) = mounted(1);
        h.env().set_scale_factor(1.25);
        let update = full(&h);
        let id = owner(&h);
        let bounds = h.widget_bounds(id).unwrap();
        assert!(
            bounds.origin.x > 0.0 && bounds.origin.y > 0.0,
            "fixture must have a real nonzero widget origin"
        );
        let header = node(&update, "header");
        let run = runs(&update, header)[0];
        let expected = accesskit::Rect {
            x0: (bounds.origin.x as f64 + 11.0) * 1.25,
            y0: (bounds.origin.y as f64 + 31.0) * 1.25,
            x1: (bounds.origin.x as f64 + 151.0) * 1.25,
            y1: (bounds.origin.y as f64 + 49.0) * 1.25,
        };
        assert_eq!(
            update
                .nodes
                .iter()
                .find(|(id, _)| *id == header)
                .unwrap()
                .1
                .bounds(),
            Some(expected)
        );
        assert_eq!(
            update
                .nodes
                .iter()
                .find(|(id, _)| *id == run)
                .unwrap()
                .1
                .bounds(),
            Some(expected)
        );
        let rgba = h.pixel_at(
            ((expected.x0 + expected.x1) / 2.0) as u32,
            ((expected.y0 + expected.y1) / 2.0) as u32,
        );
        assert!(rgba
            .into_iter()
            .zip([220, 30, 60, 255])
            .all(|(a, b)| a.abs_diff(b) <= 6));
        openapp_widgets_testkit::dump(&mut h, "f1b-common-ax-fractional-origin").unwrap();
    });
}
#[test]
fn finite_signed_origins_and_zero_area_are_valid_geometry_not_malformed_descriptors() {
    openapp_widgets_testkit::on_main(|| {
        let (h, _) = mounted(16);
        let update = full(&h);
        assert_eq!(
            update
                .nodes
                .iter()
                .find(|(id, _)| *id == node(&update, "sources"))
                .unwrap()
                .1
                .role(),
            Role::Group
        );
        assert_sources(update);
    });
}
#[test]
fn native_ime_settlement_preserves_requested_source_bytes_across_run_repacking() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, c) = mounted(1);
        let id = owner(&h);
        openapp_widgets_testkit::drive::focus(&mut h, id);
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "éx".into(),
            cursor: Some((3, 3)),
        });
        h.tick();
        assert!(
            matches!(
                h.app().runtime(WindowId::MAIN).unwrap().ime_state(),
                openapp_widget::ImeState::Composing { .. }
            ),
            "fixture must enter native composition before AT settlement"
        );
        assert_eq!(c.preedit.peek().as_deref(), Some("éx"));
        assert_eq!(c.committed.get(), 0);
        let update = full(&h);
        let header = node(&update, "header");
        let source_runs = runs(&update, header);
        assert_eq!(source_runs.len(), 2);
        let primary = runs(&update, node(&update, "primary"))[0];
        send(&mut h, wire(header, primary, source_runs[1], 0, 1));
        assert_eq!(
            c.committed.get(),
            0,
            "cross-owner request must not settle IME"
        );
        let current = full(&h);
        let tree_id = current.tree_id;
        let mut tree = accesskit_consumer::Tree::new(current, true);
        for update in send_recorded(&mut h, wire(header, source_runs[1], source_runs[1], 1, 2)) {
            assert!(update.tree.is_none());
            tree.update_and_process_changes(update, &mut Changes);
        }
        assert_eq!(tree.state().node_by_tree_local_id(header,tree_id).unwrap().document_range().text(),"regionéx","actual incremental consumer must retain the committed requested-source text after repacking");
        assert_eq!(c.source.peek(), "regionéx");
        assert_eq!(c.preedit.peek(), None);
        assert_eq!(c.committed.get(), 1);
        let delivered = c.deliveries.borrow();
        let (_, anchor, focus) = *delivered
            .last()
            .expect("exact original source after native settlement");
        assert_eq!(
            (anchor.run, anchor.character, focus.run, focus.character),
            (0, 7, 0, 8)
        );
        assert_eq!(
            full(&h)
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some("primary"))
                .unwrap()
                .1
                .value(),
            Some("body")
        );
    });
}
#[test]
fn native_ime_end_that_retires_source_or_disables_owner_refuses_stale_selection_delivery() {
    openapp_widgets_testkit::on_main(|| {
        for mode in [12, 13, 14] {
            let (mut h, c) = mounted(1);
            let id = owner(&h);
            openapp_widgets_testkit::drive::focus(&mut h, id);
            h.dispatch_event(&UiEvent::ImeComposition {
                preedit: "éx".into(),
                cursor: Some((3, 3)),
            });
            h.tick();
            assert!(
                matches!(
                    h.app().runtime(WindowId::MAIN).unwrap().ime_state(),
                    openapp_widget::ImeState::Composing { .. }
                ),
                "fixture must enter native composition before AT settlement"
            );
            let update = full(&h);
            let header = node(&update, "header");
            let run = runs(&update, header)[1];
            c.settle_mode.set(Some(mode));
            send(&mut h, wire(header, run, run, 1, 2));
            assert_eq!(c.committed.get(), 1);
            assert!(
                c.deliveries.borrow().is_empty(),
                "source removal/retirement/disabled after IME must refuse class {mode}"
            );
        }
    });
}

#[test]
fn real_scrolling_reemits_constant_version_sources_at_the_same_mapped_native_ink() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, c) = mounted(1);
        h.env().set_scale_factor(1.25);
        let baseline = full(&h);
        let header = node(&baseline, "header");
        let run = runs(&baseline, header)[0];
        let old = baseline
            .nodes
            .iter()
            .find(|(id, _)| *id == run)
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let tree_id = baseline.tree_id;
        let mut tree = accesskit_consumer::Tree::new(baseline, true);
        tree.update_and_process_changes(incremental(&mut h), &mut Changes);
        let captured = capture(&mut h);
        c.scroll
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 20.0));
        h.tick();
        let offset = c.scroll.offset_signal().peek().y;
        assert!(offset > 10.0, "real viewport must scroll");
        let mut current = None;
        for update in captured.borrow_mut().drain(..) {
            assert!(
                update.tree.is_none(),
                "native scroll publication stays incremental"
            );
            if let Some((_, native)) = update.nodes.iter().find(|(key, _)| *key == run) {
                current = native.bounds();
            }
            tree.update_and_process_changes(update, &mut Changes);
        }
        let current =
            current.expect("actual scroll publication reemits the constant-version mapped run");
        assert!((old.y0 - current.y0 - offset as f64 * 1.25).abs() < 0.02);
        assert_eq!(old.x0, current.x0);
        assert_eq!(
            tree.state()
                .node_by_tree_local_id(header, tree_id)
                .unwrap()
                .document_range()
                .text(),
            "region"
        );
        let rgba = h.pixel_at(
            ((current.x0 + current.x1) / 2.0) as u32,
            ((current.y0 + current.y1) / 2.0) as u32,
        );
        assert!(rgba
            .into_iter()
            .zip([220, 30, 60, 255])
            .all(|(a, b)| a.abs_diff(b) <= 6));
        openapp_widgets_testkit::dump(&mut h, "f1b-common-ax-scroll-origin").unwrap();
    });
}
#[test]
fn retiring_one_source_keeps_its_sibling_and_rejects_stale_parent_and_run_actions() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, c) = mounted(1);
        let baseline = full(&h);
        let header = node(&baseline, "header");
        let run = runs(&baseline, header)[0];
        let footer = node(&baseline, "footer");
        let parent = node(&baseline, "published parent");
        let source = node(&baseline, "sources");
        {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let state = rt.ax_state_for_test();
            assert!(state.ax_parent_of().iter().any(|(child,parent_widget)|child.raw().get()==source.0&&parent_widget.raw().get()==parent.0),"full publication must retain the actual publishing parent through transparent wrappers");
        }
        let tree_id = baseline.tree_id;
        let mut tree = accesskit_consumer::Tree::new(baseline, true);
        c.mode.set(12);
        tree.update_and_process_changes(incremental(&mut h), &mut Changes);
        assert!(tree
            .state()
            .node_by_tree_local_id(header, tree_id)
            .is_none());
        assert_eq!(
            tree.state()
                .node_by_tree_local_id(footer, tree_id)
                .unwrap()
                .document_range()
                .text(),
            "footer"
        );
        send(&mut h, wire(header, run, run, 0, 1));
        send(&mut h, wire(run, run, run, 0, 1));
        assert!(c.deliveries.borrow().is_empty());
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        assert!(!rt
            .ax_state_for_test()
            .ax_text_run_owner()
            .contains_key(&run));
        c.mode.set(1);
        tree.update_and_process_changes(incremental(&mut h), &mut Changes);
        let recovered = full(&h);
        assert_ne!(node(&recovered, "header"), header);
        assert_eq!(node(&recovered, "footer"), footer);
        let recorded = capture(&mut h);
        c.mode.set(13);
        h.tick();
        let recorded = std::mem::take(&mut *recorded.borrow_mut());
        assert!(
            recorded.iter().all(|update| update.tree.is_none()),
            "real publishing parent retirement uses the actual incremental delivery"
        );
        assert!(
            recorded.iter().any(|update| update
                .nodes
                .iter()
                .any(|(id, node)| *id == parent && !node.children().contains(&source))),
            "actual parent update must sever the retired source"
        );
        for update in recorded {
            tree.update_and_process_changes(update, &mut Changes);
        }
        assert!(tree
            .state()
            .node_by_tree_local_id(footer, tree_id)
            .is_none());
        drop(h);
        // The same retirement must reach a real active consumer when the source
        // publishes directly below the virtual Window, which has no WidgetId.
        let (mut root, c) = mounted_with_parent(1, false);
        let baseline = full(&root);
        let tree_id = baseline.tree_id;
        let footer = node(&baseline, "footer");
        let mut tree = accesskit_consumer::Tree::new(baseline, true);
        let updates = capture(&mut root);
        c.mode.set(13);
        root.tick();
        let updates = std::mem::take(&mut *updates.borrow_mut());
        assert!(
            updates.iter().any(|update| update.tree.is_some()),
            "virtual-parent retirement requires a full reconciliation"
        );
        for update in updates {
            tree.update_and_process_changes(update, &mut Changes);
        }
        assert!(
            tree.state()
                .node_by_tree_local_id(footer, tree_id)
                .is_none(),
            "top-level source descendants must retire in the actual consumer"
        );
    });
}
#[test]
fn compound_group_never_advertises_or_delivers_text_selection_even_with_an_adversarial_node_binding(
) {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, c) = mounted(1);
        c.adversarial_node_binding.set(true);
        let baseline = full(&h);
        let group = node(&baseline, "sources");
        let primary = node(&baseline, "primary");
        let run = runs(&baseline, primary)[0];
        assert!(!baseline
            .nodes
            .iter()
            .find(|(id, _)| *id == group)
            .unwrap()
            .1
            .supports_action(accesskit::Action::SetTextSelection));
        assert!(baseline
            .nodes
            .iter()
            .find(|(id, _)| *id == primary)
            .unwrap()
            .1
            .supports_action(accesskit::Action::SetTextSelection));
        send(&mut h, wire(group, run, run, 0, 1));
        assert!(c.deliveries.borrow().is_empty());
        let id = owner(&h);
        let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        rt.ax_state_for_test().ax_dirty_set_mut().insert(id);
        let update = rt.publish_ax().into_accesskit();
        assert!(!update
            .nodes
            .iter()
            .find(|(id, _)| *id == group)
            .unwrap()
            .1
            .supports_action(accesskit::Action::SetTextSelection));
        send(&mut h, wire(primary, run, run, 0, 1));
        assert_eq!(
            c.deliveries.borrow().last().unwrap().0,
            AxActionTarget::PrimaryText
        );
    });
}
#[test]
fn compound_disabled_container_filters_primary_and_additional_bindings_and_rechecks_primary_after_native_ime(
) {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, c) = mounted(17);
        let disabled = full(&h);
        let primary = node(&disabled, "primary");
        let header = node(&disabled, "header");
        for id in [primary, header] {
            let node = &disabled.nodes.iter().find(|(key, _)| *key == id).unwrap().1;
            assert!(node.is_disabled());
            assert!(!node.supports_action(accesskit::Action::SetTextSelection));
        }
        let primary_run = runs(&disabled, primary)[0];
        send(&mut h, wire(primary, primary_run, primary_run, 0, 1));
        assert!(c.deliveries.borrow().is_empty());
        c.mode.set(1);
        let _ = incremental(&mut h);
        let id = owner(&h);
        openapp_widgets_testkit::drive::focus(&mut h, id);
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "éx".into(),
            cursor: Some((3, 3)),
        });
        h.tick();
        assert!(
            matches!(
                h.app().runtime(WindowId::MAIN).unwrap().ime_state(),
                openapp_widget::ImeState::Composing { .. }
            ),
            "fixture must enter native composition before AT settlement"
        );
        let update = full(&h);
        let primary = node(&update, "primary");
        let run = runs(&update, primary)[0];
        c.settle_mode.set(Some(17));
        send(&mut h, wire(primary, run, run, 1, 3));
        assert_eq!(c.committed.get(), 1);
        assert!(c.deliveries.borrow().is_empty(),"parent disabled during IME must refuse requested primary even though primary descriptor stayed enabled");
        let after = full(&h);
        assert!(after
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("primary"))
            .unwrap()
            .1
            .is_disabled());
    });
}

#[test]
fn source_selection_uses_last_published_bytes_when_live_noncomposing_runs_repack() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, c) = mounted(18);
        let update = full(&h);
        let header = node(&update, "header");
        let old = runs(&update, header);
        assert_eq!(old.len(), 2);
        c.mode.set(1);
        send(&mut h, wire(header, old[1], old[1], 1, 2));
        let deliveries = c.deliveries.borrow();
        let (_, anchor, focus) = *deliveries
            .last()
            .expect("original published source request survives a pure run repack");
        assert_eq!(
            (anchor.run, anchor.character, focus.run, focus.character),
            (0, 4, 0, 5)
        );
        assert_eq!(c.committed.get(), 0);
        assert_eq!(c.source.peek(), "region");
    });
}
#[test]
fn unchanged_source_packing_keeps_binding_owned_oversized_character_indices() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, c) = mounted(0);
        let update = full(&h);
        let primary = node(&update, "primary");
        let run = runs(&update, primary)[0];
        send(&mut h, wire(primary, run, run, usize::MAX, usize::MAX));
        let deliveries = c.deliveries.borrow();
        let (target, anchor, focus) = *deliveries.last().unwrap();
        assert_eq!(
            target,
            AxActionTarget::Node,
            "positive control exercises actual legacy Node ownership"
        );
        assert_eq!(
            (anchor.character, focus.character),
            (usize::MAX, usize::MAX),
            "existing live binding owns unchanged-packing clamping"
        );
    });
}
#[test]
fn unpublished_displayed_source_change_refuses_old_selection_instead_of_rebinding_bytes() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, c) = mounted(1);
        let update = full(&h);
        let header = node(&update, "header");
        let run = runs(&update, header)[0];
        c.source.set("different source bytes".into());
        send(&mut h, wire(header, run, run, 1, 3));
        assert!(c.deliveries.borrow().is_empty());
        assert_eq!(c.committed.get(), 0);
        assert_eq!(c.source.peek(), "different source bytes");
    });
}

#[test]
fn contextual_run_description_updates_native_consumer_without_changing_text_packing_or_owner() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, c) = mounted(1);
        c.described.set(true);
        c.source.set("?".into());
        c.reason.set(Some("Reference has no physical page".into()));
        h.tick();
        let baseline = full(&h);
        let parent = node(&baseline, "header");
        let run = runs(&baseline, parent)[0];
        let tree_id = baseline.tree_id;
        let mut tree = accesskit_consumer::Tree::new(baseline, true);
        let check = |tree: &accesskit_consumer::Tree, text: &str, reason: Option<&str>| {
            let n = tree
                .state()
                .node_by_tree_local_id(run, tree_id)
                .expect("same original selectable TextRun");
            assert_eq!(n.value().as_deref(), Some(text));
            assert_eq!(n.data().character_lengths(), &[1]);
            assert_eq!(n.description().as_deref(), reason);
            assert_eq!(
                tree.state()
                    .node_by_tree_local_id(parent, tree_id)
                    .unwrap()
                    .document_range()
                    .text(),
                text
            );
        };
        check(&tree, "?", Some("Reference has no physical page"));
        c.reason.set(Some("Page context unavailable".into()));
        let update = incremental(&mut h);
        assert!(update.tree.is_none());
        assert!(
            update
                .nodes
                .iter()
                .any(|(id, n)| *id == run && n.description() == Some("Page context unavailable")),
            "metadata-only change must reach the actual existing native publisher"
        );
        tree.update_and_process_changes(update, &mut Changes);
        check(&tree, "?", Some("Page context unavailable"));
        c.reason.set(None);
        c.source.set("1".into());
        tree.update_and_process_changes(incremental(&mut h), &mut Changes);
        check(&tree, "1", None);
        let resolved = full(&h);
        assert_eq!(runs(&resolved, parent), vec![run]);
        assert!(resolved
            .nodes
            .iter()
            .find(|(id, _)| *id == run)
            .unwrap()
            .1
            .description()
            .is_none());
        send(&mut h, wire(parent, run, run, 0, 1));
        assert_eq!(
            c.deliveries.borrow().last(),
            Some(&(
                AxActionTarget::TextSurface(0),
                AxTextPosition::new(0, 0),
                AxTextPosition::new(0, 1)
            )),
            "the same published run retains native reverse selection mapping"
        );
    });
}
