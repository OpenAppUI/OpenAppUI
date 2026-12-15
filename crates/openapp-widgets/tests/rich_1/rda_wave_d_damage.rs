//! RDA-12: the native caret cache follows an affinity-only pointer placement.
use openapp_platform::WindowId;
use openapp_text::{RichDocModel, RichStyle, SharedRichDocModel};

#[test]
fn rda12_affinity_only_pointer_placement_refreshes_the_native_caret_before_a_frame() {
    crate::common::on_main(|| {
        let mut model = RichDocModel::new();
        model.push_paragraph(
            "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron",
            RichStyle::plain(),
        );
        let area = openapp_widgets::rich_doc_area_shared(SharedRichDocModel::new(model));
        let handle = area.handle();
        let mut harness = super::rda_wave_d_document_preedit::mounted(area);
        let first_row_characters = {
            let runtime = harness.app_mut().runtime_mut(WindowId::MAIN).unwrap();
            let root = runtime.root().unwrap();
            let content = runtime
                .arena()
                .get(root)
                .unwrap()
                .accessibility_text()
                .unwrap();
            assert!(
                content.runs.len() > 1,
                "precondition: the one paragraph has a real soft-wrap boundary"
            );
            let position = openapp_a11y::AxTextPosition::new(1, 0);
            crate::common::queue_ax_selection(runtime, root, position, position);
            content.runs[0].character_lengths.len()
        };
        for _ in 0..3 {
            let _ = harness.tick();
        }
        let before_byte = handle.caret();
        let before = harness
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .focused_caret_window_rect_for_test()
            .unwrap();
        assert!(
            before_byte.pos.0 > 0 && before.origin.y > before.size.height,
            "precondition: seeded downstream at the second row's start"
        );
        let point = openapp_geo::Point::new(400.0, before.origin.y - before.size.height * 0.5);
        let outcome =
            harness.dispatch_event(&openapp_platform::input_recipe::MouseDown::new(point).build());
        assert_eq!(
            outcome,
            openapp_widget::EventResult::Handled,
            "precondition: the real document handles the placement"
        );
        assert_eq!(
            handle.caret(),
            before_byte,
            "the real pointer hit changes only affinity at the same model byte"
        );
        let after = harness
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .focused_caret_window_rect_for_test()
            .unwrap();
        let focus = {
            let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            arena
                .get(runtime.root().unwrap())
                .unwrap()
                .accessibility_text()
                .unwrap()
                .selection
                .unwrap()
                .1
        };
        assert_eq!(
            (focus.run, focus.character),
            (0, first_row_characters),
            "precondition: the published placement really changed to the upstream row"
        );
        assert!(after.origin.y < before.origin.y - before.size.height * 0.5,
        "the dispatch finisher must refresh the native cache to the upstream row before completion: {before:?} -> {after:?}");
        let _ =
            harness.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
        let _ = harness.tick();
        super::rda_wave_d_document_preedit::dump_evidence(
            &mut harness,
            "12-affinity-only-upstream-caret",
        );
    });
}

#[derive(Default)]
struct FinisherCalls {
    common: usize,
    private_damage: usize,
}
impl<'ast> syn::visit::Visit<'ast> for FinisherCalls {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = call.func.as_ref() {
            let name = path
                .path
                .segments
                .iter()
                .map(|part| part.ident.to_string())
                .collect::<Vec<_>>()
                .join("::");
            self.common += usize::from(name == "crate::editor::caret::post_dispatch");
        }
        syn::visit::visit_expr_call(self, call);
    }
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.private_damage +=
            usize::from(call.method == "damage_caret" || call.method == "damage_selection");
        syn::visit::visit_expr_method_call(self, call);
    }
}

fn owner_finishers(source: &str, owner: &str) -> Vec<FinisherCalls> {
    let parsed = syn::parse_file(source).expect("actual owner source parses");
    let mut found = Vec::new();
    for item in parsed.items {
        let syn::Item::Impl(item) = item else {
            continue;
        };
        if !matches!(item.self_ty.as_ref(), syn::Type::Path(path)
            if path.qself.is_none() && path.path.segments.len() == 1 && path.path.segments[0].ident == owner)
        {
            continue;
        }
        for method in item.items {
            let syn::ImplItem::Fn(method) = method else {
                continue;
            };
            if method.sig.ident != "post_dispatch_damage" {
                continue;
            }
            let mut calls = FinisherCalls::default();
            syn::visit::Visit::visit_block(&mut calls, &method.block);
            found.push(calls);
        }
    }
    found
}

#[test]
fn rda12_actual_counter_and_finisher_owners_use_the_shared_channels() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let rich = std::fs::read_to_string(root.join("rich_doc_area.rs")).unwrap();
    let code = std::fs::read_to_string(root.join("code_area.rs")).unwrap();
    let mut findings = Vec::new();
    for (source, owners) in [
        (&rich, ["RichDocArea", "RichDocAreaHandle"]),
        (&code, ["CodeArea", "CodeAreaHandle"]),
    ] {
        let parsed = syn::parse_file(source).unwrap();
        for owner in owners {
            let structs = parsed
                .items
                .iter()
                .filter_map(|item| match item {
                    syn::Item::Struct(item) if item.ident == owner => Some(item),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(structs.len(), 1, "exactly one real {owner} declaration");
            if structs[0].fields.iter().any(|field| {
                field
                    .ident
                    .as_ref()
                    .is_some_and(|name| name == "full_damage")
            }) {
                findings.push(format!(
                    "{owner}: private full_damage notification counter survives"
                ));
            }
        }
    }
    // Read the actual split owners, including newly introduced modules.
    let mut modules = std::fs::read_dir(root.join("rich_doc_area"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .collect::<Vec<_>>();
    modules.sort();
    let mut rich_finishers = owner_finishers(&rich, "RichDocArea");
    for module in modules {
        rich_finishers.extend(owner_finishers(
            &std::fs::read_to_string(module).unwrap(),
            "RichDocArea",
        ));
    }
    for (owner, calls) in [
        ("RichDocArea", rich_finishers),
        ("CodeArea", owner_finishers(&code, "CodeArea")),
    ] {
        assert_eq!(calls.len(), 1, "one actual {owner} post-dispatch adapter");
        if calls[0].common != 1 || calls[0].private_damage != 0 {
            findings.push(format!("{owner}: expected one common finisher and no private damage tail; common={}, private={}", calls[0].common, calls[0].private_damage));
        }
    }
    assert!(
        findings.is_empty(),
        "RDA-12 retirement findings:\n{}",
        findings.join("\n")
    );
}

#[test]
fn rda12_finisher_owner_reader_rejects_other_types_and_inert_call_spellings() {
    let other = r#"impl Other { fn post_dispatch_damage(&self) { crate::editor::caret::post_dispatch(); } }"#;
    assert!(owner_finishers(other, "RichDocArea").is_empty());
    let inert = r#"impl RichDocArea { fn post_dispatch_damage(&self) {
        // crate::editor::caret::post_dispatch();
        let _ = "crate::editor::caret::post_dispatch()";
    } }"#;
    let calls = owner_finishers(inert, "RichDocArea");
    assert_eq!(calls.len(), 1);
    assert_eq!((calls[0].common, calls[0].private_damage), (0, 0));
    let live = r#"impl RichDocArea { fn post_dispatch_damage(&self) { ctx.damage_caret(); ctx.damage_selection(); } }"#;
    assert_eq!(owner_finishers(live, "RichDocArea")[0].private_damage, 2);
}

fn selection_interior_damage(widget: impl openapp_widget::Widget + 'static, label: &str) {
    let mut harness = super::rda_wave_d_document_preedit::mounted(widget);
    let original = {
        let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        arena
            .get(runtime.root().unwrap())
            .unwrap()
            .accessibility_text()
            .unwrap()
    };
    let [x, y, width, height] = original.runs[0]
        .bounds
        .expect("real first text row geometry");
    assert!(
        width > 100.0 && height > 5.0,
        "precondition: a wide painted row"
    );
    harness.click_at(openapp_geo::Point::new(x + 0.1, y + height * 0.5));
    for _ in 0..3 {
        let _ = harness.tick();
    }
    assert_eq!(
        harness.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::F1,
                modifiers: openapp_platform::Modifiers::default(),
                repeat: false,
            }
            .build()
        ),
        openapp_widget::EventResult::Ignored,
        "neutral setup changes only keyboard acquisition"
    );
    for _ in 0..3 {
        let _ = harness.tick();
    }
    let (sample_x, sample_y) = (
        (x + width * 0.4).round() as u32,
        (y + height * 0.5).round() as u32,
    );
    let before = harness.pixel_at(sample_x, sample_y);
    let before_text = {
        let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        let content = arena
            .get(runtime.root().unwrap())
            .unwrap()
            .accessibility_text()
            .unwrap();
        let (a, f) = content.selection.unwrap();
        assert_eq!(
            (a.run, a.character, f.run, f.character),
            (0, 0, 0, 0),
            "precondition: the real first-row click placed a collapsed start caret"
        );
        content
            .runs
            .into_iter()
            .map(|run| run.text)
            .collect::<String>()
    };
    assert_eq!(
        harness.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::End,
                modifiers: openapp_platform::Modifiers::NONE.with_shift(true),
                repeat: false,
            }
            .build()
        ),
        openapp_widget::EventResult::Handled
    );
    let _ = harness.tick();
    let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
    let damage = runtime.last_damage_rects_for_test();
    let content = {
        let arena = runtime.arena();
        arena
            .get(runtime.root().unwrap())
            .unwrap()
            .accessibility_text()
            .unwrap()
    };
    let (a, f) = content.selection.unwrap();
    assert_eq!((a.run, a.character, f.run), (0, 0, 0));
    assert!(f.character > 20, "precondition: a real long selection places its moving caret far beyond the sampled interior");
    assert_eq!(
        content
            .runs
            .into_iter()
            .map(|run| run.text)
            .collect::<String>(),
        before_text,
        "selection does not edit text"
    );
    assert!(
        damage.iter().any(|rect| rect.origin.x <= sample_x as f32
            && rect.origin.y <= sample_y as f32
            && rect.origin.x + rect.size.width > sample_x as f32
            && rect.origin.y + rect.size.height > sample_y as f32),
        "selection damage must cover its interior, far from both endpoint slivers: {damage:?}"
    );
    assert!(
        damage.iter().all(|rect| rect.size.height < 100.0),
        "a one-row selection stays narrow: {damage:?}"
    );
    assert_ne!(
        harness.pixel_at(sample_x, sample_y),
        before,
        "the actual selection interior must repaint in this frame"
    );
    super::rda_wave_d_document_preedit::dump_evidence(&mut harness, label);
}

#[test]
fn rda12_rich_doc_shared_finisher_repaints_the_selection_interior() {
    crate::common::on_main(|| {
        let mut model = RichDocModel::new();
        model.push_paragraph("0123456789abcdefghijklmnopqrstuv", RichStyle::plain());
        for _ in 0..4 {
            model.push_paragraph("untouched row", RichStyle::plain());
        }
        selection_interior_damage(
            openapp_widgets::rich_doc_area_shared(SharedRichDocModel::new(model)),
            "12-rich-doc-narrow-selection",
        );
    });
}

#[test]
fn rda12_code_area_shared_finisher_repaints_the_selection_interior() {
    crate::common::on_main(|| {
        selection_interior_damage(openapp_widgets::code_area(openapp_text::GapBuffer::from(
        "0123456789abcdefghijklmnopqrstuv\nuntouched row\nuntouched row\nuntouched row\nuntouched row")), "12-code-area-narrow-selection");
    });
}

#[test]
fn rda12_live_cell_drag_selection_damages_its_band_and_matches_a_fresh_full_frame() {
    crate::common::on_main(|| {
        let (mut harness, model) = super::rda_wave_d_cell_ax::mounted_bidi_cell();
        let (root, point) = {
            let runtime = harness.app_mut().runtime_mut(WindowId::MAIN).unwrap();
            let root = runtime.root().unwrap();
            let content = runtime
                .arena()
                .get(root)
                .unwrap()
                .accessibility_text()
                .unwrap();
            let [x, y, _, height] = content.runs[0]
                .bounds
                .expect("actual live cell text geometry");
            let at = openapp_a11y::AxTextPosition::new(1, 0);
            crate::common::queue_ax_selection(runtime, root, at, at);
            (root, openapp_geo::Point::new(x + 0.1, y + height * 0.5))
        };
        for _ in 0..3 {
            let _ = harness.tick();
        }
        let press_point = {
            let rect = harness
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .focused_caret_window_rect_for_test()
                .expect("the actual downstream cell caret");
            openapp_geo::Point::new(
                rect.origin.x + rect.size.width * 0.5,
                rect.origin.y + rect.size.height * 0.5,
            )
        };
        // Runtime T1 also paints a newly hovered target. Settle that real move
        // before acquiring ACTIVE so neither transition contaminates the drag.
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: press_point,
                modifiers: Default::default(),
            }
            .build(),
        );
        let _ = harness.tick();
        let mut press = openapp_platform::input_recipe::MouseDown::new(press_point);
        press.modifiers.shift = true;
        assert_eq!(
            harness.dispatch_event(&press.build()),
            openapp_widget::EventResult::Handled
        );
        let _ = harness.tick();
        // Runtime T2 deliberately paints a changed ACTIVE target as a whole box.
        // Settle that real acquisition before measuring the following drag move.
        let (pseudo, modality) = {
            let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
            let content = runtime
                .arena()
                .get(root)
                .unwrap()
                .accessibility_text()
                .unwrap();
            let (a, f) = content.selection.unwrap();
            assert_eq!(
                (a.run, a.character, f.run, f.character),
                (1, 0, 1, 0),
                "warm acquisition leaves the actual cell caret collapsed at byte five"
            );
            let bits = runtime.arena().pseudo_state_bits(root);
            assert_ne!(
                bits & openapp_widget::pseudo::ACTIVE,
                0,
                "the real press target is already active"
            );
            assert_ne!(
                bits & openapp_widget::pseudo::HOVER,
                0,
                "the real move target is already hovered"
            );
            (bits, runtime.focus().pointer_modality_for_test_support())
        };
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "Save حفظ"
        );
        let before = harness.framebuffer_rgba();
        assert_eq!(
            harness.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: point,
                    modifiers: openapp_platform::Modifiers::SHIFT,
                }
                .build()
            ),
            openapp_widget::EventResult::Handled
        );
        let _ = harness.tick();
        let damage = {
            let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
            assert_eq!(
                runtime.arena().pseudo_state_bits(root),
                pseudo,
                "the measured drag has no ACTIVE/hover/focus paint transition"
            );
            assert_eq!(
                runtime.focus().pointer_modality_for_test_support(),
                modality,
                "the measured drag has no acquisition-mode transition"
            );
            let content = runtime
                .arena()
                .get(root)
                .unwrap()
                .accessibility_text()
                .unwrap();
            let (a, f) = content.selection.unwrap();
            assert_eq!((a.run, a.character, f.run, f.character), (1, 0, 0, 0),
            "precondition: the real cell drag retained the downstream fixed endpoint and reversed the addressed selection");
            runtime.last_damage_rects_for_test()
        };
        assert!(
            !damage.is_empty(),
            "the shared selection channel must damage this live cell"
        );
        assert!(damage.iter().all(|rect| rect.size.height < 100.0),
        "cell selection must use its existing cell band, without a whole-widget notification: {damage:?}");
        let partial = harness.framebuffer_rgba();
        assert_ne!(
            partial, before,
            "the actual cell selection frame must change"
        );
        harness
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .mark_window_paint_dirty_for_test();
        let _ = harness.tick();
        assert_eq!(
            partial,
            harness.framebuffer_rgba(),
            "the targeted cell selection must equal the same state's fresh full frame"
        );
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "Save حفظ"
        );
        let _ =
            harness.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
        super::rda_wave_d_document_preedit::dump_evidence(
            &mut harness,
            "12-live-cell-targeted-selection",
        );
    });
}

#[test]
fn rda12_live_cell_collapsing_selection_at_the_left_edge_repaints_without_a_caret_move() {
    crate::common::on_main(|| {
        let (mut harness, model) = super::rda_wave_d_cell_ax::mounted_bidi_cell();
        let root = {
            let runtime = harness.app_mut().runtime_mut(WindowId::MAIN).unwrap();
            let root = runtime.root().unwrap();
            crate::common::queue_ax_selection(
                runtime,
                root,
                openapp_a11y::AxTextPosition::new(0, 5),
                openapp_a11y::AxTextPosition::new(0, 0),
            );
            root
        };
        for _ in 0..3 {
            let _ = harness.tick();
        }
        assert_eq!(harness.dispatch_event(&openapp_platform::input_recipe::KeyDown {
        key: openapp_platform::Key::F1, modifiers: Default::default(), repeat: false,
    }.build()), openapp_widget::EventResult::Handled, "the cell containment whitelist handles a nonediting key; the exact selection below must remain unchanged");
        for _ in 0..3 {
            let _ = harness.tick();
        }
        {
            let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
            let content = runtime
                .arena()
                .get(root)
                .unwrap()
                .accessibility_text()
                .unwrap();
            let (a, f) = content.selection.unwrap();
            assert_eq!((a.run, a.character, f.run, f.character), (0, 5, 0, 0));
            assert!(
                runtime.focused_caret_window_rect_for_test().is_none(),
                "precondition: the real cell selection hides its caret"
            );
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(1)
                    .as_table()
                    .unwrap()
                    .cell_or_default(0, 0)
                    .flat_text(),
                "Save حفظ",
                "neutral keyboard setup leaves the actual cell text unchanged"
            );
        }
        let before = harness.framebuffer_rgba();
        assert_eq!(
            harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: openapp_platform::Key::ArrowLeft,
                    modifiers: Default::default(),
                    repeat: false,
                }
                .build()
            ),
            openapp_widget::EventResult::Handled
        );
        let _ = harness.tick();
        let damage = {
            let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
            let content = runtime
                .arena()
                .get(root)
                .unwrap()
                .accessibility_text()
                .unwrap();
            let (a, f) = content.selection.unwrap();
            assert_eq!(
                (a.run, a.character, f.run, f.character),
                (0, 0, 0, 0),
                "the caret stayed at byte zero while the actual anchor cleared"
            );
            runtime.last_damage_rects_for_test()
        };
        assert!(!damage.is_empty(), "clearing the actual cell selection must damage its old band even when the caret byte cannot move");
        assert!(
            damage.iter().all(|rect| rect.size.height < 100.0),
            "selection collapse stays in the cell band: {damage:?}"
        );
        let partial = harness.framebuffer_rgba();
        assert_ne!(
            partial, before,
            "selection ink must clear in the measured frame"
        );
        harness
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .mark_window_paint_dirty_for_test();
        let _ = harness.tick();
        assert_eq!(
            partial,
            harness.framebuffer_rgba(),
            "the targeted collapse must leave the same pixels as a fresh full frame"
        );
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "Save حفظ"
        );
        super::rda_wave_d_document_preedit::dump_evidence(
            &mut harness,
            "12-live-cell-selection-collapse-at-edge",
        );
    });
}
