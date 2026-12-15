//! RDA-8: positions count the same <=255-byte characters as published runs.
use openapp_a11y::AxTextPosition;
use openapp_text::{BytePos, DocCaret, RichDocModel, RichStyle, SharedRichDocModel};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::rich_doc_area_shared;

fn oversized_cluster() -> String {
    format!("e{}", "\u{301}".repeat(140))
}

#[test]
fn rda8_outbound_position_counts_published_chunks_before_next_grapheme() {
    crate::common::on_main(|| {
        let cluster = oversized_cluster();
        let mut model = RichDocModel::new();
        model.push_paragraph(&format!("{cluster}Z"), RichStyle::plain());
        let area = rich_doc_area_shared(SharedRichDocModel::new(model));
        area.handle().set_caret(DocCaret {
            block: 0,
            pos: BytePos(cluster.len()),
        });
        let content = Widget::accessibility_text(&area).expect("body text");
        assert_eq!(content.runs.len(), 1);
        let run = &content.runs[0];
        assert_eq!(
            run.character_lengths,
            vec![255, 26, 1],
            "non-vacuity: AX splits the oversized grapheme"
        );
        assert_eq!(
            run.character_lengths
                .iter()
                .map(|&n| usize::from(n))
                .sum::<usize>(),
            run.text.len()
        );
        let (_, focus) = content.selection.expect("body selection");
        assert_eq!(
            (focus.run, focus.character),
            (0, 2),
            "RDA-8: outbound caret must count the actual packed AX characters"
        );
    });
}

#[test]
fn rda8_inbound_at_selection_after_oversized_cluster_selects_exact_model_text() {
    crate::common::on_main(|| {
        let cluster = oversized_cluster();
        let mut model = RichDocModel::new();
        model.push_paragraph(&format!("{cluster}Z"), RichStyle::plain());
        let area = rich_doc_area_shared(SharedRichDocModel::new(model));
        let handle = area.handle();
        let mut harness = crate::common::MountSpec::new(openapp_geo::Size {
            width: 420.0,
            height: 200.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            let _ = harness.tick();
        }
        {
            let runtime = harness
                .app_mut()
                .runtime_mut(openapp_platform::WindowId::MAIN)
                .unwrap();
            runtime.set_focus(runtime.root());
        }
        let _ = harness.tick();
        let before = harness.framebuffer_rgba();
        {
            let runtime = harness
                .app_mut()
                .runtime_mut(openapp_platform::WindowId::MAIN)
                .unwrap();
            let root = runtime.root().unwrap();
            crate::common::queue_ax_selection(
                runtime,
                root,
                AxTextPosition::new(0, 2),
                AxTextPosition::new(0, 3),
            );
        }
        for _ in 0..2 {
            let _ = harness.tick();
        }
        assert_eq!(handle.selected_text().map(|t| t.to_string()).as_deref(), Some("Z"), "RDA-8: inbound AT positions must invert the published chunks, not count whole graphemes");
        assert_eq!(handle.caret().pos, BytePos(cluster.len() + 1));
        let content = {
            let runtime = harness
                .app()
                .runtime(openapp_platform::WindowId::MAIN)
                .unwrap();
            runtime
                .arena()
                .get(runtime.root().unwrap())
                .unwrap()
                .accessibility_text()
                .expect("body text")
        };
        let (anchor, focus) = content.selection.expect("selection");
        assert_eq!(
            (anchor.character, focus.character),
            (2, 3),
            "packed positions round-trip through the real AT funnel"
        );
        assert_ne!(
            before,
            harness.framebuffer_rgba(),
            "the actual selected Z must repaint"
        );
        if let Some(directory) = std::env::var_os("OPENAPP_RDA_D_EVIDENCE_DIR") {
            let directory = std::path::PathBuf::from(directory);
            std::fs::create_dir_all(&directory).expect("evidence directory");
            let path = openapp_widgets_testkit::dump::dump_with_traces(
                &mut harness,
                &directory.join("rda8-selected-after-oversized-cluster"),
                None,
            )
            .expect("evidence dump")
            .directory
            .join("frame.png");
            assert!(
                std::fs::read(path)
                    .expect("actual AX selection frame")
                    .len()
                    > 100
            );
        }
    });
}

#[derive(Default)]
struct MappingCalls {
    shared: std::collections::BTreeSet<String>,
    owned: std::collections::BTreeSet<String>,
    private_boundaries: usize,
}
impl<'ast> syn::visit::Visit<'ast> for MappingCalls {
    fn visit_expr_call(&mut self, expression: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = expression.func.as_ref() {
            self.shared.insert(
                path.path
                    .segments
                    .iter()
                    .map(|segment| segment.ident.to_string())
                    .collect::<Vec<_>>()
                    .join("::"),
            );
        }
        syn::visit::visit_expr_call(self, expression);
    }
    fn visit_expr_method_call(&mut self, expression: &'ast syn::ExprMethodCall) {
        self.private_boundaries += usize::from(expression.method == "next_boundary");
        if matches!(expression.receiver.as_ref(),syn::Expr::Path(p) if p.qself.is_none() && p.path.is_ident("self"))
        {
            self.owned.insert(expression.method.to_string());
        }
        syn::visit::visit_expr_method_call(self, expression);
    }
}

fn owning_method_calls(source: &str, method: &str) -> Option<MappingCalls> {
    let parsed = syn::parse_file(source).expect("source parses");
    let methods: Vec<_> = parsed.items.iter().filter_map(|item| match item {
        syn::Item::Impl(item) => Some(item), _ => None,
    }).filter(|item| matches!(item.self_ty.as_ref(), syn::Type::Path(path)
        if path.qself.is_none() && path.path.segments.len() == 1 && path.path.segments[0].ident == "RichDocArea"))
        .flat_map(|item| item.items.iter()).filter_map(|item| match item {
            syn::ImplItem::Fn(item) if item.sig.ident == method => Some(item), _ => None,
        }).collect();
    if methods.len() != 1 {
        return None;
    }
    let mut calls = MappingCalls::default();
    syn::visit::Visit::visit_block(&mut calls, &methods[0].block);
    Some(calls)
}

#[test]
fn rda8_actual_document_mapping_owners_consume_shared_packers_without_boundary_walks() {
    for (source, method, required) in [
        (
            include_str!("../../src/rich_doc_area/body_ax_committed.rs"),
            "body_ax_text_committed",
            vec!["crate::text_ax::ax_caret_position"],
        ),
        (
            include_str!("../../src/rich_doc_area/current_body_ax.rs"),
            "current_body_ax_text",
            vec!["crate::text_ax::ax_caret_position"],
        ),
        (
            include_str!("../../src/rich_doc_area/accessibility.rs"),
            "apply_ax_selection",
            vec![
                "crate::text_ax::byte_of_position_in",
                "crate::text_ax::ax_position_affinity",
            ],
        ),
    ] {
        let calls =
            owning_method_calls(source, method).expect("one actual RichDocArea method owner");
        assert_eq!(
            calls.private_boundaries, 0,
            "{method}: private counting walk must be retired"
        );
        for path in required {
            assert!(
                calls.shared.contains(path),
                "{method}: actual body must call {path}"
            );
        }
    }
    for (source, method, required) in [
        (
            include_str!("../../src/rich_doc_area/widget.rs"),
            "accessibility_text",
            vec!["read_accessibility_snapshot"],
        ),
        (
            include_str!("../../src/rich_doc_area/ax_publication.rs"),
            "read_accessibility_snapshot",
            vec!["body_ax_text_committed", "current_body_ax_text"],
        ),
    ] {
        let calls =
            owning_method_calls(source, method).expect("one actual RichDocArea publication owner");
        assert_eq!(
            calls.private_boundaries, 0,
            "{method}: publication must not grow its own character counter"
        );
        for required in required {
            assert!(
                calls.owned.contains(required),
                "{method}: actual self owner must call {required}"
            );
        }
    }
    let wrong_receiver =
        r#"impl RichDocArea {fn accessibility_text(&self){other.read_accessibility_snapshot();}}"#;
    assert!(
        owning_method_calls(wrong_receiver, "accessibility_text")
            .unwrap()
            .owned
            .is_empty(),
        "a different receiver cannot satisfy the publication chain"
    );
    let decoy =
        r#"impl Other { fn accessibility_text(&self) { crate::text_ax::ax_caret_position(); } }"#;
    assert!(
        owning_method_calls(decoy, "accessibility_text").is_none(),
        "another type cannot satisfy ownership"
    );
    let inert = r#"impl RichDocArea { fn accessibility_text(&self) {
        // crate::text_ax::ax_caret_position();
        let _ = "crate::text_ax::ax_caret_position()";
    } }"#;
    assert!(
        owning_method_calls(inert, "accessibility_text")
            .unwrap()
            .shared
            .is_empty(),
        "comments and fixture strings cannot satisfy a call"
    );
    let live = r#"impl RichDocArea { fn accessibility_text(&self) { text.next_boundary(at); } }"#;
    assert_eq!(
        owning_method_calls(live, "accessibility_text")
            .unwrap()
            .private_boundaries,
        1,
        "live private producers are detected"
    );
}
