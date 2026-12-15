//! Wave 4 / w4-07 + w3-30: executable source witnesses, before implementation.
//! Parse Rust rather than matching documentation. These gates name the old
//! parallel protocol and per-frame allocations; behavioral proof of the new
//! lifecycle remains part of the implementation gate in w4-07-design.md.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("required source directory") {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

fn last(path: &syn::Path) -> String {
    path.segments
        .last()
        .expect("nonempty Rust path")
        .ident
        .to_string()
}

#[derive(Default)]
struct OverlayProtocol {
    declarations: Vec<String>,
    implementations: Vec<String>,
    dynamic_fields: Vec<String>,
}

struct DynamicOverlay(bool);
impl<'ast> Visit<'ast> for DynamicOverlay {
    fn visit_type_trait_object(&mut self, node: &'ast syn::TypeTraitObject) {
        self.0 |= node.bounds.iter().any(|bound| {
            matches!(bound, syn::TypeParamBound::Trait(bound) if last(&bound.path) == "Overlay")
        });
        visit::visit_type_trait_object(self, node);
    }
}

impl<'ast> Visit<'ast> for OverlayProtocol {
    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        if node.ident == "Overlay" {
            self.declarations.push(node.ident.to_string());
        }
        visit::visit_item_trait(self, node);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        if node
            .trait_
            .as_ref()
            .is_some_and(|(_, path, _)| last(path) == "Overlay")
        {
            let owner = match node.self_ty.as_ref() {
                syn::Type::Path(path) => last(&path.path),
                _ => "<non-path implementer>".to_string(),
            };
            self.implementations.push(owner);
        }
        visit::visit_item_impl(self, node);
    }

    fn visit_item_struct(&mut self, node: &'ast syn::ItemStruct) {
        for field in &node.fields {
            let mut uses = DynamicOverlay(false);
            uses.visit_type(&field.ty);
            if uses.0 {
                self.dynamic_fields.push(format!(
                    "{}::{}",
                    node.ident,
                    field
                        .ident
                        .as_ref()
                        .map_or_else(|| "<tuple field>".to_string(), ToString::to_string),
                ));
            }
        }
        visit::visit_item_struct(self, node);
    }
}

fn protocol(source: &str) -> OverlayProtocol {
    let file = syn::parse_file(source).expect("valid Rust source");
    let mut found = OverlayProtocol::default();
    found.visit_file(&file);
    found
}

#[derive(Default)]
struct AnchorAllocations {
    methods: usize,
    ephemeral: Vec<String>,
}

#[derive(Default)]
struct Constructors(Vec<String>);
impl<'ast> Visit<'ast> for Constructors {
    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = node.func.as_ref() {
            let parts: Vec<_> = path
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if parts.ends_with(&["ShadowTree".to_string(), "new".to_string()])
                || parts.ends_with(&["MeasureMemo".to_string(), "default".to_string()])
            {
                self.0.push(parts.join("::"));
            }
        }
        visit::visit_expr_call(self, node);
    }
}

impl<'ast> Visit<'ast> for AnchorAllocations {
    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        if node.sig.ident == "anchor_modal_overlays" {
            self.methods += 1;
            let mut constructors = Constructors::default();
            constructors.visit_block(&node.block);
            self.ephemeral.extend(constructors.0);
        }
        visit::visit_impl_item_fn(self, node);
    }
}

fn anchor_allocations(source: &str) -> AnchorAllocations {
    let file = syn::parse_file(source).expect("valid runtime Rust");
    let mut found = AnchorAllocations::default();
    found.visit_file(&file);
    found
}

#[test]
fn detached_widgets_replace_the_parallel_overlay_protocol_everywhere() {
    let root = workspace();
    let mut offenders = Vec::new();
    // Test-only implementations inside these source directories are included:
    // they also need migrating when the public protocol is removed.
    for krate in [
        "openapp-widget",
        "openapp-widgets",
        "openapp-widgets-testkit",
        "openapp-devtools",
    ] {
        let mut files = Vec::new();
        rust_files(&root.join("crates").join(krate).join("src"), &mut files);
        assert!(!files.is_empty(), "source coverage vanished for {krate}");
        files.sort();
        for path in files {
            let found = protocol(&fs::read_to_string(&path).expect("read Rust source"));
            let rel = path
                .strip_prefix(&root)
                .expect("workspace source")
                .display();
            offenders.extend(
                found
                    .declarations
                    .iter()
                    .map(|name| format!("{rel}: trait {name}")),
            );
            offenders.extend(
                found
                    .implementations
                    .iter()
                    .map(|name| format!("{rel}: impl Overlay for {name}")),
            );
            offenders.extend(
                found
                    .dynamic_fields
                    .iter()
                    .map(|name| format!("{rel}: {name} stores dyn Overlay")),
            );
        }
    }
    assert!(offenders.is_empty(),
        "the second overlay protocol still exists; migrate its lifecycle to detached arena widgets:\n  {}",
        offenders.join("\n  "));
}

#[test]
fn modal_anchor_reuses_its_tree_and_measure_memo_between_solving_frames() {
    let path = workspace().join("crates/openapp-widget/src/runtime.rs");
    let found = anchor_allocations(&fs::read_to_string(path).expect("runtime source"));
    assert_eq!(found.methods, 1,
        "anchor entry point moved: re-point this allocation witness; do not silently stop scanning it");
    assert!(found.ephemeral.is_empty(),
        "Runtime::anchor_modal_overlays still allocates a fresh per-modal solve on every solving frame: {}. \
         Own persistent state at mount, retire at unmount, and pass each frame's restamp set/memo generation.",
        found.ephemeral.join(", "));
}

#[test]
fn protocol_parser_ignores_comments_strings_and_different_overlay_traits() {
    let found = protocol(
        r#"
        // pub trait Overlay {} impl Overlay for Fake {}
        const NOTE: &str = "struct Runtime { overlays: Vec<Box<dyn Overlay>> }";
        pub trait FindBarOverlay {}
        impl FindBarOverlay for FindBar {}
        struct Other { origin: OverlayOrigin }
    "#,
    );
    assert!(found.declarations.is_empty());
    assert!(found.implementations.is_empty());
    assert!(found.dynamic_fields.is_empty());
}

#[test]
fn protocol_parser_sees_qualified_and_feature_gated_offenders() {
    let found = protocol(
        r#"
        #[cfg(feature = "devtools")] mod feature_world {
            pub trait Overlay {}
            impl openapp_widget::Overlay for TooltipOverlay {}
            struct Runtime { layers: Vec<std::rc::Rc<std::cell::RefCell<dyn crate::Overlay>>> }
        }
    "#,
    );
    assert_eq!(found.declarations, ["Overlay"]);
    assert_eq!(found.implementations, ["TooltipOverlay"]);
    assert_eq!(found.dynamic_fields, ["Runtime::layers"]);
}

#[test]
fn modal_allocation_parser_rejects_real_constructors_but_not_documentation() {
    let bad = anchor_allocations(
        r#"
        impl Runtime {
            fn anchor_modal_overlays(&mut self) {
                for id in ids {
                    let tree = crate::shadow::ShadowTree::new();
                    let memo = Rc::new(RefCell::new(MeasureMemo::default()));
                }
            }
        }
    "#,
    );
    assert_eq!(bad.methods, 1);
    assert_eq!(
        bad.ephemeral,
        ["crate::shadow::ShadowTree::new", "MeasureMemo::default"]
    );
    let good = anchor_allocations(
        r#"
        impl Runtime {
            fn anchor_modal_overlays(&mut self) {
                // ShadowTree::new(); MeasureMemo::default();
                let note = "ShadowTree::new()";
                self.modal_layouts.get_mut(&id).unwrap().solve();
            }
        }
    "#,
    );
    assert_eq!(good.methods, 1);
    assert!(good.ephemeral.is_empty());
}
