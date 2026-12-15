//! The release surface names no foreign 0.x crate: no public AccessKit
//! re-export at all. Internal imports do not create an app-facing door.

fn foreign_exports(tree: &syn::UseTree, foreign: bool, out: &mut Vec<String>) {
    match tree {
        syn::UseTree::Path(path) => foreign_exports(
            &path.tree,
            foreign || path.ident.to_string().starts_with("accesskit"),
            out,
        ),
        syn::UseTree::Group(group) => {
            for item in &group.items {
                foreign_exports(item, foreign, out);
            }
        }
        syn::UseTree::Name(name) if foreign => out.push(name.ident.to_string()),
        syn::UseTree::Rename(name) if foreign => out.push(name.rename.to_string()),
        syn::UseTree::Glob(_) if foreign => out.push("*".into()),
        _ => {}
    }
}
fn sources(dir: &std::path::Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).expect("read src") {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(std::fs::read_to_string(path).expect("read source"));
        }
    }
}
fn public_foreign_exports(sources: &[String]) -> Vec<String> {
    let mut exports = Vec::new();
    for source in sources {
        let file = syn::parse_file(source).expect("parse production source");
        for item in &file.items {
            if let syn::Item::Use(item) = item {
                if matches!(item.vis, syn::Visibility::Public(_)) {
                    foreign_exports(&item.tree, false, &mut exports);
                }
            }
        }
    }
    exports
}
#[test]
fn accesskit_re_export_count_is_zero() {
    // Every public accesskit export is a finding, whatever uses it;
    // `AxTreeUpdate` / `AxActionRequest` / `AxAction` are the openapp-owned
    // wire types.
    let mut files = Vec::new();
    sources(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(
        files.len() > 50,
        "source census must cover the widget crate"
    );
    assert_eq!(
        public_foreign_exports(&files),
        Vec::<String>::new(),
        "public accesskit re-exports in openapp-widget/src"
    );
}
#[test]
fn a_public_accesskit_export_is_a_finding_even_when_a_signature_uses_it() {
    for source in [
        "pub use accesskit::Action;",
        "pub use accesskit::*;",
        "pub use accesskit::Action; pub fn offered() -> Action { todo!() }",
        "pub use accesskit::TreeUpdate; pub trait Backend { fn update(&self, update: accesskit::TreeUpdate); }",
    ] {
        assert!(!public_foreign_exports(&[source.into()]).is_empty(), "control must reject {source}");
    }
    // Discriminator: a private import and an openapp-owned export are not findings.
    for source in [
        "use accesskit::Action; fn hidden(_: Action) {}",
        "pub use crate::ax_wire::AxTreeUpdate;",
    ] {
        assert!(
            public_foreign_exports(&[source.into()]).is_empty(),
            "not a public foreign export: {source}"
        );
    }
}
