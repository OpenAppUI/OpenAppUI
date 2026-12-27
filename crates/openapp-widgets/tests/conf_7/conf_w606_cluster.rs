//! Seven-card preparation: no production fix, no ignored RED arms, no count exemptions.
use super::w606_source_census as census;

#[test]
fn w606b1_lower_worlds_drive_production_state_without_pokers() {
    census::no_findings(
        "w6-06b1",
        census::select(&["pseudo-call", "pseudo-macro-candidate"], |r| {
            !r.file.starts_with("crates/openapp-widgets/")
        }),
    );
}
#[test]
fn w606b1_production_drive_helpers_have_one_home() {
    census::require_definitions(
        "w6-06b1",
        "crates/openapp-widgets-testkit/src/drive.rs",
        &["hover", "hold", "focus", "disabled"],
    );
}
#[test]
fn w606b2_widget_witnesses_drive_production_state_without_pokers() {
    census::no_findings(
        "w6-06b2",
        census::select(&["pseudo-call", "pseudo-macro-candidate"], |r| {
            r.file.starts_with("crates/openapp-widgets/")
        }),
    );
}
#[test]
fn w606b2_the_completed_state_migration_retires_both_poker_doors() {
    census::no_findings(
        "w6-06b1 + b2 retirement boundary",
        census::select(&["pseudo-door"], |_| true),
    );
}
#[test]
fn census_controls_ignore_comments_strings_and_event_patterns() {
    let text = r#"
        // h.__test_set_pseudo_state_bit(id, bit, true);
        fn clean(e: UiEvent) { let note="UiEvent::MouseDown { pos, modifiers }";
            match e { UiEvent::MouseDown {pos,..} => {}, _=>{} }
            assert!(matches!(e, UiEvent::KeyDown {..})); }
    "#;
    assert!(census::inspect("crates/demo/tests/clean.rs", text).is_empty());
}
#[test]
fn census_controls_find_qualified_calls_nested_macros_and_actual_constructors() {
    let text = r#"
        fn renamed(h: &mut H) { wrapper!(h.__test_set_pseudo_state_bit(id,bit,true));
            wrapper!(openapp_platform::UiEvent::MouseDown {pos,modifiers});
            let event=openapp_platform::UiEvent::KeyDown {key,modifiers}; }
    "#;
    let rows = census::inspect("crates/demo/tests/cases.rs", text);
    assert_eq!(rows.iter().filter(|r| r.kind == "pseudo-call").count(), 1);
    assert_eq!(
        rows.iter()
            .filter(|r| r.kind == "event-construction")
            .count(),
        2
    );
    assert!(rows.iter().all(|r| r.line > 0 && r.owner == "renamed"));
}
#[test]
fn census_controls_separate_global_and_instance_reset_candidates() {
    let text = r#"pub fn reset_count_for_test() { COUNT.store(0,Relaxed); }
        impl P {pub fn reset_work_for_test(&self) {self.work.set(0);}}
        pub fn register_resets(r:&mut Registry) {r.register(reset_count_for_test);} "#;
    let rows = census::inspect("crates/demo/src/test_support.rs", text);
    assert_eq!(
        rows.iter()
            .filter(|r| r.kind == "global-reset-candidate")
            .count(),
        1
    );
    assert_eq!(
        rows.iter()
            .filter(|r| r.kind == "instance-reset-candidate")
            .count(),
        1
    );
    assert_eq!(
        rows.iter()
            .filter(|r| r.kind == "reset-registration")
            .count(),
        1
    );
}
#[test]
fn census_controls_are_world_agnostic_and_do_not_exempt_renamed_consumers() {
    for file in [
        "crates/openapp-devtools/tests/arbitrary.rs",
        "examples/demo/tests/arbitrary.rs",
        "tests/misc_1/arbitrary.rs",
    ] {
        let rows=census::inspect(file,"fn arbitrary(h: &mut H) { let e=UiEvent::MouseMove {pos,modifiers}; h.set_root_pseudo_bit(bit); }");
        assert_eq!(
            rows.iter()
                .filter(|r| r.kind == "event-construction")
                .count(),
            1
        );
        assert_eq!(rows.iter().filter(|r| r.kind == "pseudo-call").count(), 1);
        assert!(!census::allowed_input(file));
    }
}
#[test]
fn census_export_has_real_rows_and_writes_the_review_table() {
    let rows = census::census();
    // Pin discovery through all raw/canonical mounts; census() independently
    // requires >1000 indexed Rust files and never narrows the repository scope.
    let mounts = rows
        .iter()
        .filter(|row| {
            matches!(
                row.kind.as_str(),
                "raw-mount-candidate" | "canonical-mount-call"
            )
        })
        .count();
    assert!(
        mounts > 1000,
        "constructor discovery scope collapsed: {mounts}"
    );
    let dir = census::root().join("target/testkit-cluster-evidence");
    std::fs::create_dir_all(&dir).unwrap();
    let mut table = "kind\tfile\tline\towner\tdetail\n".to_string();
    for r in rows {
        table.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            r.kind, r.file, r.line, r.owner, r.detail
        ));
    }
    std::fs::write(dir.join("census.tsv"), table).unwrap();
    let exact:Vec<_>=rows.iter().map(|row|serde_json::json!({"kind":row.kind,"file":row.file,"line":row.line,"column":row.column,"end_line":row.end_line,"end_column":row.end_column,"source_test":row.source_test,"owner":row.owner,"detail":row.detail})).collect();
    std::fs::write(
        dir.join("census-spans.json"),
        serde_json::to_vec_pretty(&exact).unwrap(),
    )
    .unwrap();
}

#[test]
fn census_controls_do_not_mistake_test_names_for_input_helpers() {
    let rows = census::inspect(
        "crates/demo/tests/cases.rs",
        "#[test] fn clicking_a_button_changes_the_model() { assert_eq!(1,1); }",
    );
    assert!(
        rows.is_empty(),
        "a test is a witness, not a local input helper: {rows:?}"
    );
}
#[test]
fn census_controls_find_constructors_inside_strategy_macro_bodies() {
    let text="proptest! { #[test] fn arbitrary(x in 0..4u8) { let e=UiEvent::MouseDown {pos,modifiers}; } }";
    let rows = census::inspect("crates/demo/tests/cases.rs", text);
    assert_eq!(
        rows.iter()
            .filter(|r| r.kind == "event-construction")
            .count(),
        1
    );
    assert!(rows.iter().all(|r| r.kind != "event-macro-candidate"));
}

#[test]
fn census_controls_find_event_type_aliases_and_named_environment_keys() {
    let text = r#"use openapp_platform::UiEvent as E; const KEY:&str="UPDATE_GOLDENS";
        fn arbitrary(){let event=E::MouseMove {pos,modifiers};let x=std::env::var(KEY);}
        fn local(){let name="UPDATE_GOLDENS";let x=std::env::var_os(name);}"#;
    let rows = census::inspect("crates/demo/tests/cases.rs", text);
    assert_eq!(
        rows.iter()
            .filter(|r| r.kind == "event-construction")
            .count(),
        1
    );
    assert_eq!(
        rows.iter().filter(|r| r.kind == "golden-env-read").count(),
        2
    );
}
#[test]
fn census_controls_find_renamed_test_global_writers_without_counting_instance_state() {
    let text = r#"thread_local! {static STATE:Cell<u32>=Cell::new(0);}
        fn zero_for_test(){STATE.with(|c|c.set(0));}
        impl P {fn zero_instance_for_test(&self){self.work.set(0);}}
        fn merely_read_for_test(){STATE.with(|c|c.get());}"#;
    let rows = census::inspect("crates/demo/src/test_support.rs", text);
    let writes: Vec<_> = rows
        .iter()
        .filter(|r| r.kind == "test-global-write-candidate")
        .collect();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].owner, "zero_for_test");
    assert_eq!(writes[0].detail, "STATE");
}

#[test]
fn census_controls_separate_widget_mounts_from_raw_platform_subjects() {
    let text="fn widget(){let app=WidgetApp::new(factory);let h=HeadlessHarness::new(app,size);}\nfn adapter(){let h=HeadlessHarness::new(RawApp,size);}";
    let rows = census::inspect("crates/demo/tests/cases.rs", text);
    assert_eq!(
        rows.iter()
            .filter(|r| r.kind == "raw-mount-candidate")
            .count(),
        2
    );
    assert_eq!(
        rows.iter().filter(|r| r.kind == "raw-widget-mount").count(),
        1
    );
    assert!(census::allowed_mount(
        "crates/openapp-widget/src/test_support/mount.rs"
    ));
    assert!(
        !census::allowed_mount("crates/demo/tests/arbitrary.rs"),
        "consumer mounts are never an allowed producer home"
    );
}

#[test]
fn w606b1_detached_state_is_a_fresh_read_only_input_not_a_live_arena_mutator() {
    census::require_definitions(
        "w6-06b1 detached input boundary",
        "crates/openapp-widget/src/arena.rs",
        &["for_detached_paint"],
    );
    struct Factory(Option<syn::Signature>);
    impl<'a> syn::visit::Visit<'a> for Factory {
        fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
            if f.sig.ident == "for_detached_paint" {
                self.0 = Some(f.sig.clone());
            }
            syn::visit::visit_impl_item_fn(self, f);
        }
    }
    let source =
        std::fs::read_to_string(census::root().join("crates/openapp-widget/src/arena.rs")).unwrap();
    let mut factory = Factory(None);
    syn::visit::Visit::visit_file(&mut factory, &syn::parse_file(&source).unwrap());
    let sig = factory.0.unwrap();
    assert!(
        sig.inputs.iter().all(|a| matches!(a, syn::FnArg::Typed(_))),
        "a detached input must not accept an existing arena receiver"
    );
    let syn::ReturnType::Type(_, ty) = sig.output else {
        panic!("fixture input must be an opaque immutable arena view")
    };
    let syn::Type::ImplTrait(ty) = *ty else {
        panic!(
            "returning an owned WidgetArena would permit moving fixture state into a live runtime"
        )
    };
    assert!(ty.bounds.iter().all(|b|matches!(b,syn::TypeParamBound::Trait(t) if t.path.segments.last().is_some_and(|s|s.ident=="Deref"))),"expose only immutable Deref, never mutable or owned arena access");
}

#[test]
fn w606b3_lookup_has_no_parallel_doors_or_local_helpers() {
    census::no_findings(
        "w6-06b3",
        census::select(&["old-lookup-door", "local-lookup-helper"], |_| true),
    );
}
#[test]
fn census_controls_detect_renamed_typed_structure_lookup_bodies() {
    let src = r#"fn potato(arena: &WidgetArena, root: WidgetId) -> Option<WidgetId> {
        let mut stack=vec![root];
        while let Some(id)=stack.pop() {
            let w=arena.get(id)?; if w.type_name()=="Text" { return Some(id); }
            let mut children=Vec::new(); w.children(&mut children); stack.extend(children);
        }
        None
    }
    fn registered_count(arena: &WidgetArena, root: WidgetId) -> usize {
        let mut children=Vec::new(); arena.structural_children(root,&mut children);
        children.iter().filter(|id| arena.get(**id).unwrap().type_name()=="Text").count()
    }
    fn actual_query(runtime: &Runtime) -> Vec<WidgetId> { runtime.find(Query::type_name("Text")) }
    fn direct_component_child(arena: &WidgetArena, root: WidgetId) -> Option<WidgetId> {
        let mut children=Vec::new(); arena.structural_children(root,&mut children);
        children.into_iter().find(|id| arena.get(*id).unwrap().type_name()=="Text")
    }"#;
    let rows = census::inspect("tests/renamed_query.rs", src);
    let helpers: Vec<_> = rows
        .iter()
        .filter(|r| r.kind == "local-lookup-helper")
        .map(|r| r.owner.as_str())
        .collect();
    assert_eq!(helpers,vec!["potato"],"typed lookup walks must be found by their body, while direct component structure, registration counts and delegation stay distinct facts");
}

#[test]
fn w606b4_events_are_constructed_only_in_the_producer_and_shared_builders() {
    census::no_findings(
        "w6-06b4",
        census::select(&["event-construction", "event-macro-candidate"], |r| {
            !census::allowed_input(&r.file)
        }),
    );
}
#[test]
fn w606b4_input_has_no_consumer_local_helpers() {
    census::no_findings("w6-06b4", census::select(&["local-input-helper"], |_| true));
}
// SEAM-TEST-TAXONOMY: cell=TEST-DOORS × L2; kind=guard; mechanism=w6-05b1 — the w6-06b4 input-helper detector sees a GESTURE wrapper (move, down, up, returning a result) and a helper that only DELEGATES to one (`press_row` → `press`), under names outside its name list; precondition: a plain assertion fn beside them is not flagged
#[test]
fn w606b4_detector_sees_gesture_and_delegating_input_helpers() {
    let source = r#"impl Fixture {
        fn press(&mut self,pos:Point)->EventResult{
            let _=self.rt.dispatch_event(&input_recipe::MouseMove{pos,modifiers:Modifiers::NONE}.build());
            let r=self.rt.dispatch_event(&input_recipe::MouseDown{pos,button:MouseButton::Left,modifiers:Modifiers::NONE,click_count:1}.build());
            let _=self.rt.dispatch_event(&input_recipe::MouseUp{pos,button:MouseButton::Left,modifiers:Modifiers::NONE}.build());
            r
        }
        fn press_row(&mut self,row:usize)->EventResult{let pos=self.row_center(row);self.press(pos)}
        fn bounds(&self)->Rect{self.rt.bounds()}
    }"#;
    let rows = census::inspect("crates/sample/tests/fixture.rs", source);
    let flagged = |name: &str| {
        rows.iter()
            .any(|row| row.kind == "local-input-helper" && row.owner == name)
    };
    assert!(
        flagged("press"),
        "a move/down/up gesture body is an input helper: {rows:?}"
    );
    assert!(
        flagged("press_row"),
        "a helper that delegates to one is an input helper: {rows:?}"
    );
    assert!(
        !flagged("bounds"),
        "precondition: a non-input helper is not flagged: {rows:?}"
    );
}
#[test]
fn census_controls_do_not_hide_defaulted_metadata_in_a_private_crossing() {
    let source = r#"fn crossing<S,T>(event:&UiEvent<S>,convert:impl FnMut(Point<S>)->Point<T>)->UiEvent<T>{
        match event {UiEvent::MouseDown{pos,button,modifiers,click_count}=>UiEvent::MouseDown{pos:convert(*pos),button:*button,modifiers:*modifiers,click_count:*click_count}}
    }
    fn wrong<S>(event:&UiEvent<S>)->UiEvent<S>{
        match event {UiEvent::KeyDown{key,modifiers,repeat}=>UiEvent::KeyDown{key:key.clone(),modifiers:*modifiers,repeat:!repeat}}
    }"#;
    let rows = census::inspect("crates/sample/src/private_crossing.rs", source);
    assert!(rows
        .iter()
        .any(|row| row.kind == "production-event-reconstruction" && row.owner == "crossing"));
    assert!(
        rows.iter()
            .any(|row| row.kind == "event-construction" && row.owner == "wrong"),
        "changing a matched metadata bit must never get a reconstruction exemption"
    );
}

#[test]
fn census_controls_distinguish_input_injection_from_same_named_domain_helpers() {
    let source = r#"fn click(model:&mut SelectionOracle,index:usize){model.select(index);}
    fn type_text(ty:&syn::Type)->String{ty.name().to_string()}
    fn clicks(counter:&Counter)->usize{counter.get()}
    fn click_real(h:&mut HeadlessHarness<WidgetApp>,id:WidgetId){h.click(id);}
    fn mouse_move(runtime:&mut Runtime,pos:Point){runtime.dispatch_event(&events::MouseMove{pos,modifiers}.build());}"#;
    let rows = census::inspect("crates/demo/tests/effects.rs", source);
    let helpers: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "local-input-helper")
        .map(|row| row.owner.as_str())
        .collect();
    assert_eq!(helpers,vec!["click_real","mouse_move"],"selection model actions, type formatting and counter reads are different facts from GUI input injection");
}

#[test]
fn census_controls_detect_renamed_direct_input_wrappers() {
    let source = r#"fn potato(h:&mut HeadlessHarness<WidgetApp>,pos:Point){
        h.dispatch_event(&events::MouseMove{pos,modifiers:Modifiers::NONE}.build());h.tick_n(2);
    }
    fn observation(h:&HeadlessHarness<WidgetApp>)->usize{h.frame_count()}
    fn scenario(h:&mut HeadlessHarness<WidgetApp>,pos:Point){h.click_at(pos);assert_eq!(h.value(),2);}"#;
    let rows = census::inspect("crates/demo/tests/renamed_input.rs", source);
    let helpers: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "local-input-helper")
        .map(|row| row.owner.as_str())
        .collect();
    assert_eq!(helpers,vec!["potato"],"renaming a direct injection copy must not evade the input census; observations and assertion-bearing scenarios keep their distinct roles");
}

#[test]
fn w606b7_process_resets_have_a_leaf_registry() {
    census::require_definitions(
        "w6-06b7",
        "crates/openapp-test-worker/src/reset_registry.rs",
        &["reset_process_state"],
    );
    // The reviewed module admits exactly these value and dispatch surfaces.
    let path = census::root().join("crates/openapp-test-worker/src/reset_registry.rs");
    let parsed = syn::parse_file(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut actual = std::collections::BTreeSet::new();
    for item in parsed.items {
        match item {
            syn::Item::Struct(value) if matches!(value.vis, syn::Visibility::Public(_)) => {
                assert!(
                    value
                        .fields
                        .iter()
                        .all(|field| matches!(field.vis, syn::Visibility::Inherited)),
                    "{} exposes a reset field/callback",
                    value.ident
                );
                actual.insert(format!("struct {}", value.ident));
            }
            syn::Item::Enum(value) if matches!(value.vis, syn::Visibility::Public(_)) => {
                actual.insert(format!("enum {}", value.ident));
            }
            syn::Item::Fn(value) if matches!(value.vis, syn::Visibility::Public(_)) => {
                actual.insert(format!("fn {}", value.sig.ident));
            }
            syn::Item::Impl(value) => {
                if let syn::Type::Path(owner) = &*value.self_ty {
                    for entry in value.items {
                        match entry {
                            syn::ImplItem::Fn(method)
                                if matches!(method.vis, syn::Visibility::Public(_)) =>
                            {
                                actual.insert(format!(
                                    "method {}::{}",
                                    owner.path.segments.last().unwrap().ident,
                                    method.sig.ident
                                ));
                            }
                            syn::ImplItem::Const(value)
                                if matches!(value.vis, syn::Visibility::Public(_)) =>
                            {
                                panic!("unreviewed public reset constant {}", value.ident);
                            }
                            syn::ImplItem::Type(value)
                                if matches!(value.vis, syn::Visibility::Public(_)) =>
                            {
                                panic!("unreviewed public reset alias {}", value.ident);
                            }
                            _ => {}
                        }
                    }
                }
            }
            syn::Item::Use(value) if matches!(value.vis, syn::Visibility::Public(_)) => {
                panic!("unreviewed reset re-export");
            }
            syn::Item::Mod(value) if matches!(value.vis, syn::Visibility::Public(_)) => {
                panic!("unreviewed reset module {}", value.ident);
            }
            syn::Item::Type(value) if matches!(value.vis, syn::Visibility::Public(_)) => {
                panic!("unreviewed reset alias {}", value.ident);
            }
            syn::Item::Trait(value) if matches!(value.vis, syn::Visibility::Public(_)) => {
                panic!("unreviewed reset trait {}", value.ident);
            }
            syn::Item::Union(value) if matches!(value.vis, syn::Visibility::Public(_)) => {
                panic!("unreviewed reset union {}", value.ident);
            }
            syn::Item::Const(value) if matches!(value.vis, syn::Visibility::Public(_)) => {
                panic!("unreviewed reset constant {}", value.ident);
            }
            syn::Item::Static(value) if matches!(value.vis, syn::Visibility::Public(_)) => {
                panic!("unreviewed reset static {}", value.ident);
            }
            syn::Item::Macro(_) | syn::Item::ForeignMod(_) | syn::Item::Verbatim(_) => {
                panic!("unexpanded reset export form requires review");
            }
            _ => {}
        }
    }
    let expected = std::collections::BTreeSet::from(
        [
            "struct Lifetime",
            "struct Reset",
            "struct Registry",
            "enum Affinity",
            "enum Refused",
            "fn reset_process_state",
            "fn declare",
            "method Lifetime::enter",
            "method Reset::new",
            "method Reset::id",
            "method Reset::slots",
            "method Reset::affinity",
            "method Registry::new",
            "method Registry::register",
            "method Registry::guard",
            "method Registry::declarations",
            "method Registry::reset_selected",
        ]
        .map(str::to_owned),
    );
    assert_eq!(
        actual, expected,
        "the std-only registry's reviewed API changed"
    );
}

#[test]
fn w606b7_global_reset_candidates_are_registered_and_private() {
    let rows = census::census();
    let registered: std::collections::BTreeSet<_> = rows
        .iter()
        .filter(|r| r.kind == "reset-registration")
        .map(|r| (r.file.clone(), r.detail.clone()))
        .collect();
    let gaps = rows
        .iter()
        .filter(|r| {
            r.kind == "global-reset-candidate"
                && !registered.contains(&(r.file.clone(), r.detail.clone()))
        })
        .map(census::Row::display)
        .collect();
    // This RED census is intentionally a candidate set; the design classifies
    // process/thread/instance and destructive take versus reset before migration.
    census::no_findings("w6-06b7 registration classification required", gaps);
}

#[test]
fn w606b7_global_reset_implementations_are_not_independent_public_doors() {
    let rows = census::census();
    let globals: std::collections::BTreeSet<_> = rows
        .iter()
        .filter(|r| r.kind == "global-reset-candidate")
        .map(|r| (r.file.clone(), r.detail.clone()))
        .collect();
    census::no_findings(
        "w6-06b7 public reset retirement",
        rows.iter()
            .filter(|r| {
                r.kind == "public-reset-door"
                    && globals.contains(&(r.file.clone(), r.detail.clone()))
            })
            .map(census::Row::display)
            .collect(),
    );
}

#[test]
fn w606b7_widget_mount_implementation_has_one_home() {
    census::require_definitions(
        "w6-06b7",
        "crates/openapp-widget/src/test_support/mount.rs",
        &["install", "install_root"],
    );
}

#[test]
fn w606b7_test_global_writers_have_explicit_reset_coverage() {
    let rows = census::census();
    // Slot coverage compares actual effects with declared restored state,
    // including forwards.
    let slots: std::collections::BTreeSet<_> = rows
        .iter()
        .filter(|r| r.kind == "reset-slot-registration")
        .map(|r| r.detail.rsplit("::").next().unwrap().to_owned())
        .collect();
    let gaps = rows
        .iter()
        .filter(|r| {
            r.kind == "test-global-write-candidate"
                && r.detail.split(',').any(|slot| !slots.contains(slot))
        })
        .map(census::Row::display)
        .collect();
    census::no_findings("w6-06b7 actual slot coverage", gaps);
    census::require_definitions(
        "w6-06b7",
        "crates/openapp-test-worker/src/reset_registry.rs",
        &["reset_process_state"],
    );
}

#[test]
fn w606b7_widget_trees_use_the_shared_mount_instead_of_raw_harness_construction() {
    census::no_findings(
        "w6-06b7 positively identified widget-app mounts",
        census::select(&["raw-widget-mount"], |r| !census::allowed_mount(&r.file)),
    );
}

#[test]
fn census_controls_restore_widget_app_aliases_after_nested_functions() {
    let source = r#"fn fixture(){
        let app=WidgetApp::new(||WidgetApp::root(button("tree")));
        fn observation(value:usize)->usize{value}
        let h=HeadlessHarness::new(app,Size{width:80.0,height:40.0});
    }"#;
    let rows = census::inspect("crates/demo/tests/nested_scope.rs", source);
    assert_eq!(rows.iter().filter(|row|row.kind=="raw-widget-mount").count(),1,"a nested helper's local symbols must not replace the enclosing fixture's WidgetApp binding");
}

#[test]
fn w606b6_golden_update_policy_has_no_consumer_env_reads() {
    census::no_findings(
        "w6-06b6",
        census::select(&["golden-env-read"], |r| {
            r.file != "crates/openapp-paint/src/test_support/golden.rs"
        }),
    );
}

#[test]
fn w606b6_golden_and_dump_helpers_have_no_consumer_implementations() {
    census::no_findings(
        "w6-06b6",
        census::select(&["local-golden-helper", "local-dump-helper"], |r| {
            r.file != "crates/openapp-paint/src/test_support/golden.rs"
        }),
    );
}

#[test]
fn w606b6_complete_dump_has_one_testkit_home() {
    census::require_definitions(
        "w6-06b6",
        "crates/openapp-widgets-testkit/src/dump.rs",
        &["dump"],
    );
}

#[test]
fn w606b6_painter_dump_environment_has_one_directory_policy_reader() {
    // The cycle-free policy lives in openapp-env; test observations are not
    // policy.
    census::no_findings(
        "w6-06b6 shared dump policy",
        census::select(&["dump-env-read"], |r| {
            r.file != "crates/openapp-env/src/lib.rs" && !r.source_test
        }),
    );
}

#[test]
fn w606c_shared_sheets_provide_comparison_and_three_reference_evidence() {
    // Keep the card's repository-wide consumer census live after retirement.
    census::no_findings("w6-06c", census::select(&["local-sheet-helper"], |_| true));
    for name in [
        "compare_images",
        "compare_sheet",
        "make_sheet",
        "render_sheet",
        "dump_grid",
    ] {
        let source = format!("#[cfg(feature=\"devtools\")] fn {name}() {{}} ");
        assert!(
            census::inspect("crates/demo/tests/renamed.rs", &source)
                .iter()
                .any(|row| row.kind == "local-sheet-helper" && row.owner == name),
            "sheet census lost {name}"
        );
    }
    census::require_definitions(
        "w6-06c",
        "crates/openapp-widgets-testkit/src/sheet.rs",
        &["compare", "three_reference"],
    );
}

#[test]
fn w606c_structural_fixtures_have_named_measured_constructors() {
    census::require_definitions(
        "w6-06c",
        "crates/openapp-widgets-testkit/src/fixtures.rs",
        &[
            "hugging_column",
            "filled_row",
            "nested_split",
            "modal_dialog",
            "disabled_subtree",
            "hidden_tab_bodies",
            "nested_tab_chain",
        ],
    );
}

#[test]
fn census_controls_reset_roles_and_forwarded_slot_coverage() {
    let source = r#"thread_local!{static COUNT:Cell<u32>=Cell::new(0);}
        fn hidden(){COUNT.with(|c|c.set(0));}
        pub(crate) fn reset_count_for_test(){hidden();}
        pub fn take_count_for_test()->u32{COUNT.with(|c|c.replace(0))}
        fn renamed_setter_for_test(x:u32){COUNT.with(|c|c.set(x));}
        #[test] fn reset_count_for_test_is_a_witness(){reset_count_for_test();}
        fn register_resets(r:&mut Registry){r.register(Reset::new("owner",Affinity::OwnerThread,&["demo::COUNT"],reset_count_for_test));}
    "#;
    let rows = census::inspect("crates/demo/src/renamed.rs", source);
    let resets: Vec<_> = rows
        .iter()
        .filter(|r| r.kind == "global-reset-candidate")
        .map(|r| r.owner.as_str())
        .collect();
    assert_eq!(resets, ["reset_count_for_test"]);
    assert!(rows
        .iter()
        .any(|r| r.kind == "global-reset-observation" && r.owner == "take_count_for_test"));
    assert!(rows.iter().any(|r| r.kind == "test-global-write-candidate"
        && r.owner == "reset_count_for_test"
        && r.detail == "COUNT"));
    assert!(rows
        .iter()
        .any(|r| r.kind == "reset-slot-registration" && r.detail == "demo::COUNT"));
    let omitted = source.replace(
        r#"Reset::new("owner",Affinity::OwnerThread,&["demo::COUNT"],reset_count_for_test)"#,
        "unrelated()",
    );
    assert!(!census::inspect("crates/demo/src/renamed.rs", &omitted)
        .iter()
        .any(|r| r.kind == "reset-slot-registration"));
}

#[test]
fn census_controls_mixed_retained_and_resettable_slots_stay_separate() {
    let source = r#"static WAKER:OnceLock<Proxy>=OnceLock::new();
        static MODE:AtomicBool=AtomicBool::new(false);
        fn retained(){let _=WAKER.set(proxy());}
        fn read_mode(){let _=MODE.load(Relaxed);}
        fn write_mode(){MODE.store(true,Relaxed);}
        #[cfg(feature="__test-support")] fn mixed_read(){retained();read_mode();}
        #[cfg(feature="__test-support")] fn mixed_write(){retained();write_mode();}
        #[cfg(feature="__test-support")] fn forwarded(){mixed_write();}
        #[cfg(feature="__test-support")] fn only_read(){let _=WAKER.get();read_mode();}
    "#;
    let rows = census::inspect("crates/demo/src/renamed.rs", source);
    for owner in ["mixed_read", "mixed_write", "forwarded"] {
        let reset: Vec<_> = rows
            .iter()
            .filter(|row| row.owner == owner && row.kind == "test-global-write-candidate")
            .map(|row| row.detail.as_str())
            .collect();
        assert_eq!(
            reset,
            ["MODE"],
            "mixed effects must still require the mutable slot's reset: {owner}"
        );
        let retained: Vec<_> = rows
            .iter()
            .filter(|row| row.owner == owner && row.kind == "retained-write-once-service")
            .map(|row| row.detail.as_str())
            .collect();
        assert_eq!(
            retained,
            ["WAKER"],
            "process-lifetime OnceLock remains separately classified: {owner}"
        );
    }
    assert!(
        !rows
            .iter()
            .any(|row| row.owner == "only_read" && row.kind == "test-global-write-candidate"),
        "a body with no mutation remains an observation"
    );
    let mutant = source.replace(
        "static WAKER:OnceLock<Proxy>=OnceLock::new();",
        "static WAKER:Mutex<Proxy>=Mutex::new(proxy());",
    );
    let mutant_rows = census::inspect("crates/demo/src/renamed.rs", &mutant);
    assert!(
        mutant_rows.iter().any(|row| row.owner == "mixed_write"
            && row.kind == "test-global-write-candidate"
            && row.detail == "MODE,WAKER"),
        "a mutable static must not inherit a same-named OnceLock's lifetime exemption"
    );
}
#[test]
fn census_controls_a_constant_return_does_not_disguise_a_public_reset() {
    let source = r#"static COUNT:AtomicU32=AtomicU32::new(0);
        pub fn reset_count_for_test()->u32{COUNT.store(0,Relaxed);0}"#;
    let rows = census::inspect("crates/demo/src/renamed.rs", source);
    assert!(
        rows.iter().any(|r| r.kind == "public-reset-door"),
        "a meaningless return value must not disguise a reset as an owned observation"
    );
}
#[test]
fn census_controls_a_feature_gated_renamed_writer_is_still_discovered() {
    let source = r#"static COUNT:AtomicU32=AtomicU32::new(0);
        #[cfg(feature="__test-support")] fn potato(){COUNT.store(9,Relaxed);}"#;
    let rows = census::inspect("crates/demo/src/renamed.rs", source);
    assert!(
        rows.iter()
            .any(|r| r.kind == "test-global-write-candidate" && r.owner == "potato"),
        "feature-gated private writers cannot disappear by renaming"
    );
}

#[test]
fn census_controls_typed_widget_app_parameters_are_mount_subjects() {
    for source in [
        "fn renamed(app:WidgetApp){let h=HeadlessHarness::new(app,size);}",
        "fn renamed(app:openapp::WidgetApp){let h=HeadlessHarness::new(app.theme(theme),size);}",
    ] {
        assert!(
            census::inspect("crates/demo/tests/renamed.rs", source)
                .iter()
                .any(|row| row.kind == "raw-widget-mount"),
            "a typed widget-app parameter must not evade mount discovery: {source}"
        );
    }
    assert!(!census::inspect(
        "crates/demo/tests/renamed.rs",
        "fn subject(app:RawPlatformAdapter){let h=HeadlessHarness::new(app,size);}"
    )
    .iter()
    .any(|row| row.kind == "raw-widget-mount"));
}
