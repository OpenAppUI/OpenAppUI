//! RDA-0 structural witness: ordinary private modules own the actual impls.
#![forbid(unsafe_code)]
use std::{collections::BTreeMap, path::Path};
fn methods(source: &str) -> Vec<(String, String)> {
    syn::parse_file(source)
        .expect("valid Rust")
        .items
        .into_iter()
        .filter_map(|item| {
            let syn::Item::Impl(item) = item else {
                return None;
            };
            let syn::Type::Path(owner) = *item.self_ty else {
                return None;
            };
            let owner = owner.path.segments.last().unwrap().ident.to_string();
            Some(item.items.into_iter().filter_map(move |item| {
                let syn::ImplItem::Fn(item) = item else {
                    return None;
                };
                Some((owner.clone(), item.sig.ident.to_string()))
            }))
        })
        .flatten()
        .collect()
}
#[test]
fn method_detector_requires_real_impls_on_the_named_owner() {
    assert_eq!(
        methods(
            "// impl RichDocArea { fn type_into_cell() {} }\nimpl Other { fn type_into_cell() {} }"
        ),
        vec![("Other".into(), "type_into_cell".into())]
    );
    assert_eq!(
        methods("impl RichDocArea { pub(super) fn type_into_cell(&self) {} }"),
        vec![("RichDocArea".into(), "type_into_cell".into())]
    );
}
#[test]
fn implementation_regions_are_owned_by_private_modules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/rich_doc_area.rs");
    let source = std::fs::read_to_string(&root).unwrap();
    let parsed = syn::parse_file(&source).unwrap();
    let mut owners = BTreeMap::<(String, String), Vec<String>>::new();
    for item in parsed.items {
        if let syn::Item::Mod(module) = item {
            assert!(
                matches!(module.vis, syn::Visibility::Inherited),
                "implementation modules stay private"
            );
            if module.content.is_some() {
                continue;
            }
            let name = module.ident.to_string();
            let path = root.with_extension("").join(format!("{name}.rs"));
            for method in methods(&std::fs::read_to_string(path).unwrap()) {
                owners.entry(method).or_default().push(name.clone());
            }
        }
    }
    for (owner, method, module) in [
        ("DocQueryCore", "sync_layout", "query"),
        ("RichDocArea", "read_only", "builders"),
        ("RichDocAreaHandle", "commit_edit_at", "handle"),
        ("RichDocArea", "handle_cell_edit_left_press", "cell_editor"),
        ("RichDocAreaHandle", "toggle_format", "handle"),
        ("RichDocArea", "paint_document", "paint"),
        ("RichDocArea", "handle_inner", "events"),
        ("RichDocArea", "apply_ax_selection", "accessibility"),
        ("RichDocArea", "prepare_geometry", "widget"),
    ] {
        assert_eq!(
            owners
                .get(&(owner.into(), method.into()))
                .map(Vec::as_slice),
            Some([module.to_owned()].as_slice()),
            "{owner}::{method} has one implementation in {module}"
        );
    }
}

use crate::rda_source;
#[test]
fn source_resolver_visits_declared_modules_and_excludes_comment_claims_and_orphans() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("rich_doc_area.rs");
    std::fs::create_dir(root.with_extension("")).unwrap();
    std::fs::write(&root, "mod editing; // mod orphan;\nstruct RichDocArea;\n").unwrap();
    std::fs::write(
        root.with_extension("").join("editing.rs"),
        "//! docs\nimpl RichDocArea { fn private_copy(&self) {} }\n",
    )
    .unwrap();
    std::fs::write(
        root.with_extension("").join("orphan.rs"),
        "impl Other { fn forged(&self) {} }",
    )
    .unwrap();
    assert_eq!(
        methods(&rda_source::read_to_string(root).unwrap()),
        vec![("RichDocArea".into(), "private_copy".into())]
    );
}

use crate::style_support::source_census;
#[test]
fn canonical_identity_resolves_private_impl_imports_without_claiming_shadow_types() {
    for (imports, target, declared, expected) in [
        ("use super::*;", "Editor", "", true),
        ("use super::Editor as Imported;", "Imported", "", true),
        ("use super::*;", "Editor", "struct Editor;", false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib.rs");
        std::fs::write(&root, format!("pub mod document {{ pub struct Editor; mod view {{ {imports} {declared} impl Widget for {target} {{}} }} }} pub use document::Editor;")).unwrap();
        let graph = source_census::CrateGraph::read(&root);
        assert_eq!(
            graph
                .public_widget_identities()
                .contains("document::Editor"),
            expected,
            "{imports} {declared}"
        );
        assert!(graph.inventory.unresolved_producers.is_empty());
    }
}
