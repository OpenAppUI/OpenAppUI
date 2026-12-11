use openapp_geo::Size;
use openapp_model::{CellKind, CellValue};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::*;
fn mounted<W: Widget + 'static>(build: impl FnOnce() -> W) -> Runtime {
    openapp_text::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(WindowId::from_raw(std::num::NonZeroU64::new(71).unwrap()));
    let body = runtime.scope_run(build);
    let (root, _) =
        openapp_widget::build_arena::paint_build(|| runtime.insert_dyn_scoped(Box::new(body)));
    runtime.set_root(root);
    runtime.layout(Size {
        width: 700.,
        height: 900.,
    });
    runtime
}
#[test]
fn property_projection_cancel_conflict_reset_and_mixed() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new((12_i64, String::from("sibling")));
            let count = source.project(|s| s.0, |s, n| s.0 = n);
            let p = Property::bound("count", "Count", count);
            p.set_draft(25);
            assert_eq!(source.peek().0, 12);
            assert!(p.apply().unwrap());
            assert_eq!(source.peek(), (25, String::from("sibling")));
            assert!(!p.apply().unwrap());
            p.set_draft(50);
            source.update(|s| s.0 = 30);
            assert!(p.apply().is_err());
            assert_eq!(source.peek().0, 30);
            p.cancel();
            assert_eq!(p.draft_signal().peek(), 30);
            let targets = Signal::new(vec![1, 2]);
            let read = targets.clone();
            let write = targets.clone();
            let mixed = Property::new(
                "multi",
                "Multi",
                0,
                move || {
                    let t = read.get();
                    if t.iter().all(|v| *v == t[0]) {
                        PropertyValueState::Value(t[0])
                    } else {
                        PropertyValueState::Mixed
                    }
                },
                move |_, v| {
                    write.set(vec![v, v]);
                    Ok(())
                },
            );
            assert!(!mixed.apply().unwrap());
            assert_eq!(targets.peek(), vec![1, 2]);
            mixed.accept_value().unwrap();
            assert_eq!(targets.peek(), vec![0, 0]);
        });
    });
}
#[test]
fn filter_validation_semantics_and_atomic_moves() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fields = vec![FilterField::new("count", "Count", CellKind::Int)];
            let query = FilterGroup::new(FilterNodeId::new(1), FilterLogic::And).children(vec![
                FilterNode::Rule(FilterRule::new(
                    FilterNodeId::new(2),
                    "count",
                    FilterOperator::Between,
                    vec![CellValue::Int(10), CellValue::Int(20)],
                )),
            ]);
            validate_filter(&query, &fields).unwrap();
            assert!(matches_filter(&query, &|_| Some(CellValue::Int(10))));
            assert!(!matches_filter(&query, &|_| None));
            let applied = Signal::new(query.clone());
            let h = FilterBuilder::new(applied.clone(), fields.clone())
                .unwrap()
                .handle();
            let group = h.add_group(FilterNodeId::new(1)).unwrap();
            assert!(h.apply().is_err());
            assert_eq!(applied.peek(), query);
            h.move_node(FilterNodeId::new(2), group, 0).unwrap();
            h.apply().unwrap();
            assert_ne!(applied.peek(), query);
            let before = h.draft();
            assert!(h.move_node(group, group, 0).is_err());
            assert_eq!(h.draft(), before);
            assert!(h
                .move_node(FilterNodeId::new(2), FilterNodeId::new(999), 0)
                .is_err());
            assert_eq!(h.draft(), before);
            let nested = h.add_group(group).unwrap();
            assert!(h.move_node(group, nested, 0).is_err());
            h.cancel();
            assert_eq!(h.draft(), applied.peek());
            let mut duplicate = query.clone();
            duplicate.children.push(duplicate.children[0].clone());
            assert!(validate_filter(&duplicate, &fields).is_err());
            let mut inverted = query.clone();
            if let FilterNode::Rule(r) = &mut inverted.children[0] {
                r.operands.reverse();
            }
            assert!(validate_filter(&inverted, &fields).is_err());
        });
    });
}
#[test]
fn numeric_preparation_reads_pending_text_and_retains_rejection() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(12_i64);
            let field = number_field(value.clone());
            let prepare = field.preparation();
            let _runtime = mounted(|| field);
            // Drive the real editor's test door before its normal commit event.
            // A retained NumberField isn't available after adoption; repeat in a
            // construction session and prepare through its retained engine handle.
            let _rt = mounted(|| {
                let field = number_field(value.clone());
                let p = field.preparation();
                field.set_text_for_test("125".into());
                p.prepare().unwrap();
                assert_eq!(value.peek(), 125);
                field.set_text_for_test("bad".into());
                assert!(p.prepare().is_err());
                assert_eq!(value.peek(), 125);
                assert!(p.prepare().is_err());
                p.cancel();
                assert!(p.prepare().is_ok());
                field
            });
            assert!(prepare.prepare().is_ok());
        });
    });
}
#[test]
fn both_widgets_mount_with_real_named_controls() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = mounted(|| {
                let p =
                    Property::bound("title", "Object title", Signal::new(String::from("hello")));
                let inspector = PropertyInspector::new()
                    .property("title", "Title", move || p.text())
                    .unwrap()
                    .build();
                let filter = FilterBuilder::new(
                    Signal::new(
                        FilterGroup::new(FilterNodeId::new(1), FilterLogic::And).children(vec![
                            FilterNode::Rule(FilterRule::new(
                                FilterNodeId::new(2),
                                "count",
                                FilterOperator::Equals,
                                vec![CellValue::Int(3)],
                            )),
                        ]),
                    ),
                    vec![FilterField::new("count", "Count", CellKind::Int)],
                )
                .unwrap()
                .build();
                column().child(inspector).child(filter)
            });
            SignalRuntime::flush();
            runtime.layout(Size {
                width: 700.,
                height: 900.,
            });
            let arena = runtime.arena();
            assert!(arena.len() > 15);
        });
    });
}

#[path = "../../../../third_party/accesskit_macos/src/field_description.rs"]
mod field_description;
fn descendants(runtime: &Runtime) -> Vec<openapp_geo::WidgetId> {
    fn walk(
        arena: &openapp_widget::WidgetArena,
        id: openapp_geo::WidgetId,
        out: &mut Vec<openapp_geo::WidgetId>,
    ) {
        out.push(id);
        let mut children = Vec::new();
        arena.structural_children(id, &mut children);
        for child in children {
            walk(arena, child, out)
        }
    }
    let mut result = Vec::new();
    walk(&runtime.arena(), runtime.root().unwrap(), &mut result);
    result
}
#[test]
fn keyed_rows_keep_editor_identity_across_insertion_and_reorder() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let keys = Signal::new(vec![1_u64, 2]);
            let source = keys.clone();
            let mut rt = mounted(|| {
                keyed_form(
                    move || source.get(),
                    Clone::clone,
                    |id| text_field_bound(Signal::new(format!("row {id}"))).build(),
                )
            });
            let before: Vec<_> = descendants(&rt)
                .into_iter()
                .filter(|id| rt.arena().get(*id).unwrap().type_name() == "TextField")
                .collect();
            assert_eq!(before.len(), 2);
            keys.set(vec![2, 3, 1]);
            rt.drive_reactive_rebuilds_for_test_support();
            rt.layout(Size {
                width: 700.,
                height: 900.,
            });
            let after: Vec<_> = descendants(&rt)
                .into_iter()
                .filter(|id| rt.arena().get(*id).unwrap().type_name() == "TextField")
                .collect();
            assert_eq!(after.len(), 3);
            assert_eq!(after[0], before[1]);
            assert_eq!(after[2], before[0]);
        });
    });
}
#[test]
fn shared_field_relations_reach_composite_focus_target() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let rt = mounted(|| {
                form_field(
                    "Quantity",
                    Some("Whole units".into()),
                    Signal::new(String::from("Invalid")).read_only(),
                    number_field(Signal::new(3_i64)),
                )
            });
            let arena = rt.arena();
            let controls: Vec<_> = descendants(&rt)
                .into_iter()
                .filter(|id| {
                    arena.get(*id).unwrap().type_name() == "NumberField"
                        || arena.get(*id).unwrap().type_name() == "TextField"
                })
                .collect();
            assert!(controls.len() >= 2);
            for id in controls {
                assert!(arena.accessibility_error_message_of(id).is_some());
            }
        });
    });
}
#[test]
fn outer_filter_apply_prepares_real_numeric_editor_before_validation() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(||{
        let applied=Signal::new(FilterGroup::new(FilterNodeId::new(1), FilterLogic::And).children(vec![FilterNode::Rule(FilterRule::new(FilterNodeId::new(2), "count", FilterOperator::Equals, vec![CellValue::Int(3)]))]));
        let builder=FilterBuilder::new(applied.clone(),vec![FilterField::new("count","Count",CellKind::Int)]).unwrap();let handle=builder.handle();let rt=mounted(||builder.build());
        let id=descendants(&rt).into_iter().find(|id|rt.arena().get(*id).unwrap().type_name()=="NumberField").unwrap();
        {let arena=rt.arena();let any=arena.get(id).unwrap() as &dyn std::any::Any;any.downcast_ref::<NumberField<i64>>().unwrap().set_text_for_test("42".into());}
        assert!(handle.apply().unwrap());assert!(matches!(&applied.peek().children[0],FilterNode::Rule(r) if r.operands==vec![CellValue::Int(42)]));
        {let arena=rt.arena();let any=arena.get(id).unwrap() as &dyn std::any::Any;any.downcast_ref::<NumberField<i64>>().unwrap().set_text_for_test("bad".into());}
        assert!(handle.apply().is_err());assert!(matches!(&applied.peek().children[0],FilterNode::Rule(r) if r.operands==vec![CellValue::Int(42)]));handle.cancel();assert!(!handle.apply().unwrap());
    });
    });
}
#[test]
fn version_and_read_only_guard_even_equal_values() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let value = Signal::new(1_i64);
            let version = Signal::new(1_u64);
            let read = version.clone();
            let p = Property::bound("value", "Value", value.clone()).versioned(move || read.get());
            p.set_draft(2);
            version.set(3);
            assert!(p.apply().is_err());
            assert_eq!(value.peek(), 1);
            p.cancel();
            p.set_draft(3);
            assert!(p.apply().unwrap());
            let locked = p.read_only(true);
            locked.set_draft(4);
            assert!(locked.accept_value().is_err());
            assert!(locked.apply().is_err());
            assert_eq!(value.peek(), 3);
        });
    });
}
#[test]
fn invalid_filter_imports_cannot_recurse_or_mutate_draft() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let root = FilterGroup::new(FilterNodeId::new(1), FilterLogic::And);
            let h = FilterBuilder::new(Signal::new(root.clone()), vec![])
                .unwrap()
                .handle();
            let mut deep = FilterGroup::new(FilterNodeId::new(100), FilterLogic::And);
            for id in 2..15 {
                deep = FilterGroup::new(FilterNodeId::new(id), FilterLogic::And)
                    .children(vec![FilterNode::Group(deep)]);
            }
            let mut bad = root.clone();
            bad.children.push(FilterNode::Group(deep));
            assert!(h.set_draft(bad).is_err());
            assert_eq!(h.draft(), root);
            let mut duplicates = root.clone();
            duplicates.children.push(FilterNode::Group(root.clone()));
            assert!(h.set_draft(duplicates).is_err());
            assert_eq!(h.draft(), root);
            let maximum = FilterGroup::new(FilterNodeId::new(u64::MAX), FilterLogic::And);
            h.set_draft(maximum.clone()).unwrap();
            assert!(h.add_group(FilterNodeId::new(u64::MAX)).is_err());
            assert_eq!(h.draft(), maximum);
        });
    });
}
#[test]
fn removed_filter_rows_release_owned_effects_and_editor_handles() {
    openapp_test_worker::on_main(|| {
        // This process-lifetime singleton can initialize on the first native
        // editor mount. Exclude its cold start from view-owned teardown counts.
        let _preferences = openapp_style::AccessibilityPreferences::signal();
        SignalRuntime::flush();
        let before = SignalRuntime::signal_count();
        {
            let scope = SignalScope::new();
            scope.run(|| {
                let builder = FilterBuilder::new(
                    Signal::new(
                        FilterGroup::new(FilterNodeId::new(1), FilterLogic::And).children(vec![
                            FilterNode::Rule(FilterRule::new(
                                FilterNodeId::new(2),
                                "count",
                                FilterOperator::Equals,
                                vec![CellValue::Int(3)],
                            )),
                        ]),
                    ),
                    vec![FilterField::new("count", "Count", CellKind::Int)],
                )
                .unwrap();
                let h = builder.handle();
                let mut runtime = mounted(|| builder.build());
                h.remove(FilterNodeId::new(2)).unwrap();
                runtime.drive_reactive_rebuilds_for_test_support();
                runtime.layout(Size {
                    width: 700.,
                    height: 900.,
                });
                drop(runtime);
                drop(h);
            });
        }
        SignalRuntime::flush();
        assert_eq!(SignalRuntime::signal_count(), before);
    });
}
#[derive(Clone)]
struct NumericForm {
    value: Signal<f64>,
}
impl FormFields for NumericForm {
    type Values = f64;
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Value",
            FormFieldKind::number(self.value.clone()),
            true,
        )]
    }
    fn values(&self) -> f64 {
        self.value.peek()
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}
#[test]
fn existing_form_dialog_uses_preparation_and_blocks_invalid_apply() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::new(true);
            let value = Signal::new(3_f64);
            let rt = mounted(|| {
                form_dialog(
                    visible.clone(),
                    NumericForm {
                        value: value.clone(),
                    },
                )
            });
            let ids = descendants(&rt);
            let number = ids
                .iter()
                .copied()
                .find(|id| rt.arena().get(*id).unwrap().type_name() == "NumberField")
                .unwrap();
            let dialog = ids
                .iter()
                .copied()
                .find(|id| rt.arena().get(*id).unwrap().type_name() == "FormDialog")
                .unwrap();
            {
                let arena = rt.arena();
                let field = (arena.get(number).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<NumberField<f64>>()
                    .unwrap();
                field.set_text_for_test("bad".into());
                let form = (arena.get(dialog).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<FormDialog<NumericForm>>()
                    .unwrap();
                form.try_apply();
                assert!(form.last_error_signal().peek().is_some());
                assert!(visible.peek());
                form.trigger_cancel();
                assert!(!visible.peek());
                field.set_text_for_test("42".into());
                visible.set(true);
                form.try_apply();
                assert!(!visible.peek());
                assert_eq!(value.peek(), 42.);
            }
        });
    });
}

/// A dirty row stays visible while search filters it out; the moment Apply
/// makes it clean again — with a draft value that did not change — the row
/// must leave. The visibility reads the seed, so the seed must be reactive.
#[test]
fn applied_row_leaves_a_search_that_does_not_match_it() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(String::from("hello"));
            let p = Property::bound("title", "Title", source.clone());
            let draft = p.clone();
            let applier = p.clone();
            let search = Signal::new(String::from("no such property"));
            let mut runtime = mounted(|| {
                PropertyInspector::new()
                    .search(search.clone())
                    .property_session(p, |p| p.text())
                    .unwrap()
                    .build()
            });
            let settle = |runtime: &mut Runtime| {
                let mut painter = openapp_paint::test_support::MockPainter::default();
                for _ in 0..3 {
                    runtime.tick(
                        &[],
                        Size {
                            width: 700.,
                            height: 900.,
                        },
                        &mut painter,
                    );
                }
                descendants(runtime).len()
            };
            let clean = settle(&mut runtime);
            draft.set_draft(String::from("edited"));
            let dirty = settle(&mut runtime);
            assert!(dirty > clean, "a dirty row stays visible during search");
            assert!(applier.apply().unwrap());
            assert_eq!(source.peek(), "edited");
            assert!(!applier.is_dirty());
            assert_eq!(
                settle(&mut runtime),
                clean,
                "the applied (clean) row must leave the filtered inspector"
            );
        });
    });
}

#[test]
fn duplicate_property_ids_are_refused_not_panicked() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Property::bound("x", "X", Signal::new(1_i64));
            let b = Property::bound("x", "X again", Signal::new(2_i64));
            let inspector = PropertyInspector::new()
                .property_session(a, |p| p.number())
                .unwrap();
            assert!(inspector.property_session(b, |p| p.number()).is_err());
            let rows = PropertyInspector::new().property("y", "Y", column).unwrap();
            assert!(rows.group("y", "Group", column).is_err());
        });
    });
}

#[test]
fn an_invalid_applied_filter_is_refused_not_panicked() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let duplicate =
                FilterGroup::new(FilterNodeId::new(1), FilterLogic::And).children(vec![
                    FilterNode::Rule(FilterRule::new(
                        FilterNodeId::new(1),
                        "count",
                        FilterOperator::Equals,
                        vec![CellValue::Int(3)],
                    )),
                ]);
            let refused = FilterBuilder::new(
                Signal::new(duplicate),
                vec![FilterField::new("count", "Count", CellKind::Int)],
            );
            assert_eq!(refused.err().map(|e| e.node), Some(FilterNodeId::new(1)));
        });
    });
}
