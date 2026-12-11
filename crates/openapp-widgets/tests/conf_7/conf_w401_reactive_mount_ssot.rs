//! w4-01: the same child mint / node-owned trigger must not live in each
//! reactive container; the PopupWhen L3 fix must not have a second mount owner.
//! AST witnesses identify actual lifecycle operations, not proposed helper names.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};

fn last(path: &syn::Path) -> String {
    path.segments
        .last()
        .expect("nonempty Rust path")
        .ident
        .to_string()
}

fn container(name: &str) -> bool {
    matches!(name, "Dynamic" | "CrossFade" | "ForEach")
}

#[derive(Default)]
struct Operations {
    fresh_scope: bool,
    insert: bool,
    root_effect: bool,
    deferred_mount: bool,
    push_popup: bool,
    dismiss_popup: bool,
}

impl<'ast> Visit<'ast> for Operations {
    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = node.func.as_ref() {
            let parts: Vec<_> = path
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            self.fresh_scope |= parts.ends_with(&["SignalScope".to_string(), "new".to_string()]);
            self.root_effect |= matches!(
                last(&path.path).as_str(),
                "root_effect" | "guarded_root_effect"
            );
            self.deferred_mount |= last(&path.path) == "request_deferred_popup_mount";
        }
        visit::visit_expr_call(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        self.insert |= node.method == "insert_dyn";
        self.push_popup |= node.method == "push_popup";
        self.dismiss_popup |= node.method == "dismiss_popup";
        visit::visit_expr_method_call(self, node);
    }
}

// Pre-index map ownership before visiting methods, so declaration order is
// irrelevant. Only the HashMap KEY is inspected; a SignalId value is a decoy.
fn signal_id_key(ty: &syn::Type) -> bool {
    match ty {
        // `SignalBindingId` is the key since bound values became
        // `SignalBinding`s; it names the same signal identity.
        syn::Type::Path(path) => {
            matches!(last(&path.path).as_str(), "SignalId" | "SignalBindingId")
        }
        syn::Type::Paren(ty) => signal_id_key(&ty.elem),
        syn::Type::Group(ty) => signal_id_key(&ty.elem),
        _ => false,
    }
}
#[derive(Default)]
struct SignalMapField(bool);
impl<'ast> Visit<'ast> for SignalMapField {
    fn visit_type_path(&mut self, node: &'ast syn::TypePath) {
        if let Some(segment) = node.path.segments.last() {
            if segment.ident == "HashMap" {
                if let syn::PathArguments::AngleBracketed(args) = &segment.arguments {
                    if let Some(syn::GenericArgument::Type(key)) = args.args.first() {
                        self.0 |= signal_id_key(key);
                    }
                }
            }
        }
        visit::visit_type_path(self, node);
    }
}
fn type_key(path: &syn::Path, module: &[String]) -> String {
    let mut parts: Vec<_> = path.segments.iter().map(|s| s.ident.to_string()).collect();
    let mut base = if path.leading_colon.is_some() {
        Vec::new()
    } else {
        module.to_vec()
    };
    if parts.first().is_some_and(|p| p == "crate") {
        base.clear();
        parts.remove(0);
    } else if parts.first().is_some_and(|p| p == "self") {
        parts.remove(0);
    } else {
        while parts.first().is_some_and(|p| p == "super") {
            base.pop();
            parts.remove(0);
        }
    }
    base.extend(parts);
    base.join("::")
}
#[derive(Default)]
struct SignalMapOwners {
    module: Vec<String>,
    names: BTreeSet<String>,
}
impl<'ast> Visit<'ast> for SignalMapOwners {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        self.module.push(node.ident.to_string());
        visit::visit_item_mod(self, node);
        self.module.pop();
    }
    fn visit_item_struct(&mut self, node: &'ast syn::ItemStruct) {
        let mut field = SignalMapField::default();
        for member in node.fields.iter() {
            field.visit_type(&member.ty);
        }
        if field.0 {
            let mut key = self.module.clone();
            key.push(node.ident.to_string());
            self.names.insert(key.join("::"));
        }
        visit::visit_item_struct(self, node);
    }
}

#[derive(Default)]
struct Census {
    owner: String,
    owner_key: String,
    module: Vec<String>,
    signal_map_owners: BTreeSet<String>,
    containers: BTreeSet<String>,
    raw_mints: Vec<String>,
    raw_triggers: Vec<String>,
    popup_reconcilers: Vec<String>,
}

impl<'ast> Visit<'ast> for Census {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        self.module.push(node.ident.to_string());
        visit::visit_item_mod(self, node);
        self.module.pop();
    }

    fn visit_item_struct(&mut self, node: &'ast syn::ItemStruct) {
        if container(&node.ident.to_string()) {
            self.containers.insert(node.ident.to_string());
        }
        visit::visit_item_struct(self, node);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let name = match node.self_ty.as_ref() {
            syn::Type::Path(path) => last(&path.path),
            _ => "<non-path owner>".to_string(),
        };
        let key = match node.self_ty.as_ref() {
            syn::Type::Path(path) => type_key(&path.path, &self.module),
            _ => "<non-path owner>".to_owned(),
        };
        let previous_key = std::mem::replace(&mut self.owner_key, key);
        let previous = std::mem::replace(&mut self.owner, name);
        visit::visit_item_impl(self, node);
        self.owner = previous;
        self.owner_key = previous_key;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        let mut ops = Operations::default();
        ops.visit_block(&node.block);
        let name = format!("{}::{}", self.owner, node.sig.ident);
        if container(&self.owner) {
            if ops.fresh_scope && ops.insert {
                self.raw_mints.push(name.clone());
            }
            if ops.root_effect {
                self.raw_triggers.push(name.clone());
            }
        }
        let legacy_owner = ops.deferred_mount && ops.push_popup && ops.dismiss_popup;
        let typed_map_owner =
            self.signal_map_owners.contains(&self.owner_key) && ops.push_popup && ops.dismiss_popup;
        if legacy_owner || typed_map_owner {
            self.popup_reconcilers.push(name);
        }
        visit::visit_impl_item_fn(self, node);
    }
}

fn census(source: &str) -> Census {
    census_in_module(source, Vec::new())
}
fn census_in_module(source: &str, module: Vec<String>) -> Census {
    let file = syn::parse_file(source).expect("valid source Rust");
    let mut owners = SignalMapOwners {
        module: module.clone(),
        ..Default::default()
    };
    owners.visit_file(&file);
    let mut found = Census {
        module,
        signal_map_owners: owners.names,
        ..Default::default()
    };
    found.visit_file(&file);
    found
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

fn source_census() -> Census {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut all = Census::default();
    for krate in [
        "openapp-widget",
        "openapp-widgets",
        "openapp-widgets-testkit",
        "openapp-devtools",
    ] {
        let mut paths = Vec::new();
        rust_files(&root.join("crates").join(krate).join("src"), &mut paths);
        assert!(!paths.is_empty(), "missing source coverage for {krate}");
        paths.sort();
        for path in paths {
            let local = path
                .strip_prefix(root.join("crates").join(krate).join("src"))
                .expect("crate source path")
                .with_extension("");
            let mut module: Vec<_> = local
                .components()
                .map(|part| {
                    part.as_os_str()
                        .to_str()
                        .expect("UTF-8 module path")
                        .to_owned()
                })
                .collect();
            if module
                .last()
                .is_some_and(|name| matches!(name.as_str(), "lib" | "main" | "mod"))
            {
                module.pop();
            }
            let found = census_in_module(
                &fs::read_to_string(&path).expect("read Rust source"),
                module,
            );
            let prefix = path
                .strip_prefix(&root)
                .expect("workspace source")
                .display()
                .to_string();
            all.containers.extend(found.containers);
            all.raw_mints.extend(
                found
                    .raw_mints
                    .into_iter()
                    .map(|s| format!("{prefix}: {s}")),
            );
            all.raw_triggers.extend(
                found
                    .raw_triggers
                    .into_iter()
                    .map(|s| format!("{prefix}: {s}")),
            );
            all.popup_reconcilers.extend(
                found
                    .popup_reconcilers
                    .into_iter()
                    .map(|s| format!("{prefix}: {s}")),
            );
        }
    }
    assert_eq!(
        all.containers,
        BTreeSet::from([
            "Dynamic".to_string(),
            "CrossFade".to_string(),
            "ForEach".to_string(),
        ]),
        "the public reactive container roster disappeared; re-point the witness if it moves"
    );
    all
}

#[test]
fn reactive_containers_delegate_the_scope_and_arena_mint_mechanism() {
    let found = source_census();
    assert!(
        found.raw_mints.is_empty(),
        "reactive containers still own copied fresh-scope + arena-insert mechanisms:\n  {}",
        found.raw_mints.join("\n  ")
    );
}

#[test]
fn reactive_containers_delegate_node_lifetime_trigger_installation() {
    let found = source_census();
    assert!(
        found.raw_triggers.is_empty(),
        "reactive containers still install their own root_effect trigger copies:\n  {}",
        found.raw_triggers.join("\n  ")
    );
}

#[test]
fn signal_bound_popups_have_one_reconcile_owner_for_the_remint_fix() {
    let found = source_census();
    assert_eq!(found.popup_reconcilers.len(), 1,
        "the signal-bound mount/dismiss state machine must have one owner, preserving PopupWhen's L3 \
         identity rule; found {}:\n  {}",
        found.popup_reconcilers.len(), found.popup_reconcilers.join("\n  "));
}

#[test]
fn parser_sees_operations_inside_closures_and_feature_gated_impls() {
    let found = census(
        r#"
        #[cfg(feature = "devtools")] mod nested {
            struct Dynamic<K>(K);
            impl<K> Dynamic<K> {
                fn build_child(&self) {
                    let scope = openapp_signals::SignalScope::new();
                    scope.run(|| arena.borrow_mut().insert_dyn(build()));
                }
                fn finalize(&self) { openapp_signals::root_effect(move || queue.push(id)); }
            }
        }
        impl PopupWhen {
            fn reconcile(&self) {
                request_deferred_popup_mount(move |rt| { rt.push_popup(p); rt.dismiss_popup(id); });
            }
        }
    "#,
    );
    assert_eq!(found.raw_mints, ["Dynamic::build_child"]);
    assert_eq!(found.raw_triggers, ["Dynamic::finalize"]);
    assert_eq!(found.popup_reconcilers, ["PopupWhen::reconcile"]);
}

#[test]
fn parser_does_not_combine_different_methods_or_count_comments_and_strings() {
    let found = census(
        r#"
        // impl Dynamic { fn old() { SignalScope::new(); arena.insert_dyn(child); } }
        impl CrossFade {
            fn a(&self) { let scope = SignalScope::new(); }
            fn b(&self) { arena.insert_dyn(child); }
            fn finalize(&self) { let note = "root_effect(move || todo!())"; install_trigger(); }
        }
        impl PopupWhen {
            fn first(&self) { request_deferred_popup_mount(|rt| rt.push_popup(p)); }
            fn second(&self) { rt.dismiss_popup(id); }
        }
    "#,
    );
    assert!(found.raw_mints.is_empty());
    assert!(found.raw_triggers.is_empty());
    assert!(found.popup_reconcilers.is_empty());
}

#[test]
fn parser_accepts_delegation_without_accepting_a_hidden_inline_copy() {
    let good = census(
        r#"
        impl ForEach {
            fn insert_row(&self) { mount::mint_child_in_ambient_arena(build); }
            fn finalize(&self) { mount::install_trigger(trigger, changed, id, queue); }
        }
    "#,
    );
    assert!(good.raw_mints.is_empty());
    assert!(good.raw_triggers.is_empty());
    let bad = census(
        r#"
        impl ForEach {
            fn renamed_helper(&self) {
                let scope = SignalScope::new();
                let child = scope.run(build);
                arena.insert_dyn(child);
            }
        }
    "#,
    );
    assert_eq!(bad.raw_mints, ["ForEach::renamed_helper"]);
}

#[test]
fn parser_recognizes_wrapped_qualified_signal_key_owner_before_its_declaration() {
    let found = census(
        r#"
        impl crate::nested::Controller {
            fn transition(&self) { rt.push_popup(p); rt.dismiss_popup(id); }
            fn submit(&self) { request_deferred_popup_mount(|rt| {}); }
        }
        #[cfg(feature = "devtools")] mod nested {
            struct Controller {
                slots: std::rc::Rc<std::cell::RefCell<std::collections::HashMap<
                    openapp_signals::SignalId, std::rc::Rc<Slot>>>>,
            }
        }
    "#,
    );
    assert_eq!(found.popup_reconcilers, ["Controller::transition"]);
}

#[test]
fn parser_counts_two_typed_owners_and_keeps_the_two_legacy_owners_red() {
    let typed = census(
        r#"
        struct A { slots: HashMap<SignalId, Slot> }
        struct B { slots: RefCell<HashMap<SignalId, Rc<Slot>>> }
        impl A { fn transition(&self) { rt.push_popup(p); rt.dismiss_popup(id); } }
        impl B { fn transition(&self) {
            request_deferred_popup_mount(|rt| { rt.push_popup(p); rt.dismiss_popup(id); });
        } }
    "#,
    );
    // B matches both arms, but contributes one real owner, not two hits.
    assert_eq!(typed.popup_reconcilers, ["A::transition", "B::transition"]);
    let legacy = census(
        r#"
        impl PopupWhen { fn reconcile(&self) {
            request_deferred_popup_mount(|rt| { rt.push_popup(p); rt.dismiss_popup(id); });
        } }
        impl CommandPalette { fn reconcile_mount(&self) {
            request_deferred_popup_mount(|rt| { rt.push_popup(p); rt.dismiss_popup(id); });
        } }
    "#,
    );
    assert_eq!(
        legacy.popup_reconcilers,
        ["PopupWhen::reconcile", "CommandPalette::reconcile_mount"]
    );
}

#[test]
fn parser_rejects_split_transitions_value_maps_and_same_name_comment_decoys() {
    let found = census(
        r#"
        struct Split { slots: RefCell<HashMap<SignalId, Rc<Slot>>> }
        impl Split {
            fn open(&self) { rt.push_popup(p); }
            fn close(&self) { rt.dismiss_popup(id); }
        }
        struct ValueOnly { values: HashMap<String, SignalId> }
        impl ValueOnly { fn both(&self) { rt.push_popup(p); rt.dismiss_popup(id); } }
        // struct TextOnly { slots: HashMap<SignalId, Slot> }
        struct TextOnly { text: String }
        impl TextOnly { fn both(&self) {
            let note = "HashMap<SignalId, Slot>"; rt.push_popup(p); rt.dismiss_popup(id);
        } }
        mod with_map { struct SameName { slots: HashMap<SignalId, Slot> } }
        mod without_map {
            struct SameName { values: HashMap<String, SignalId> }
            impl self::SameName { fn both(&self) { rt.push_popup(p); rt.dismiss_popup(id); } }
        }
    "#,
    );
    assert!(found.popup_reconcilers.is_empty());
}
