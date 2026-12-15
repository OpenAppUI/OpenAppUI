//! w7-06: a mounted tool must receive its subject, never choose MAIN.
use std::collections::BTreeSet;
use syn::visit::{self, Visit};

fn requires_test(meta: &syn::Meta) -> bool {
    match meta {
        syn::Meta::Path(path) => path.is_ident("test"),
        syn::Meta::List(list) => {
            use syn::parse::Parser;
            let args = syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated
                .parse2(list.tokens.clone())
                .expect("cfg predicate must parse");
            if list.path.is_ident("all") {
                args.iter().any(requires_test)
            } else if list.path.is_ident("any") {
                !args.is_empty() && args.iter().all(requires_test)
            } else {
                false
            }
        }
        _ => false,
    }
}
fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a|a.path().is_ident("cfg") && matches!(&a.meta,syn::Meta::List(m) if syn::parse2::<syn::Meta>(m.tokens.clone()).is_ok_and(|meta|requires_test(&meta))))
}
struct MainReads {
    aliases: BTreeSet<String>,
    context: Vec<String>,
    hits: Vec<String>,
}
impl<'ast> Visit<'ast> for MainReads {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if test_only(&item.attrs) {
            return;
        }
        self.context.push(item.ident.to_string());
        visit::visit_item_mod(self, item);
        self.context.pop();
    }
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if test_only(&item.attrs) {
            return;
        }
        self.context.push(item.sig.ident.to_string());
        visit::visit_item_fn(self, item);
        self.context.pop();
    }
    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if test_only(&item.attrs) {
            return;
        }
        self.context.push(item.sig.ident.to_string());
        visit::visit_impl_item_fn(self, item);
        self.context.pop();
    }
    fn visit_expr_path(&mut self, expr: &'ast syn::ExprPath) {
        let names: Vec<_> = expr
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        if names.len() >= 2
            && names.last().unwrap() == "MAIN"
            && self.aliases.contains(&names[names.len() - 2])
        {
            self.hits
                .push(format!("{}: {}", self.context.join("::"), names.join("::")));
        }
        visit::visit_expr_path(self, expr);
    }
    fn visit_macro(&mut self, item: &'ast syn::Macro) {
        // Argument expressions, including nested closures, remain code. A
        // quoted diagnostic spelling is a literal, not a window selector.
        if let Ok(args) = syn::parse_str::<syn::ExprArray>(&format!("[{}]", item.tokens)) {
            self.visit_expr_array(&args);
        }
    }
}
fn reads(source: &str) -> Vec<String> {
    struct Aliases(BTreeSet<String>);
    impl<'ast> Visit<'ast> for Aliases {
        fn visit_use_rename(&mut self, item: &'ast syn::UseRename) {
            if item.ident == "WindowId" {
                self.0.insert(item.rename.to_string());
            }
        }
    }
    let tree = syn::parse_file(source).expect("real Rust source must parse");
    let mut aliases = Aliases(BTreeSet::from(["WindowId".to_string()]));
    aliases.visit_file(&tree);
    let mut visitor = MainReads {
        aliases: aliases.0,
        context: Vec::new(),
        hits: Vec::new(),
    };
    visitor.visit_file(&tree);
    visitor.hits
}

#[test]
fn production_shell_requests_and_panes_never_select_literal_main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut failures = Vec::new();
    for file in [
        "src/inner/window_widget.rs",
        "src/inner/overlays.rs",
        "src/inner/panes_widget/environment.rs",
        "src/inner/panes_widget/fault.rs",
        "src/inner/window.rs",
    ] {
        let source = std::fs::read_to_string(root.join(file)).expect("mounted source exists");
        failures.extend(
            reads(&source)
                .into_iter()
                .map(|hit| format!("{file}::{hit}")),
        );
    }
    assert!(
        failures.is_empty(),
        "w7-06: mounted consumers choose MAIN instead of receiving the inspected subject:\n{}",
        failures.join("\n")
    );
}
#[test]
fn source_arm_distinguishes_code_from_comments_strings_and_test_fixtures() {
    assert!(reads(
        r#"// WindowId::MAIN
fn clean(){let _="WindowId::MAIN";println!("WindowId::MAIN");}
#[cfg(test)] mod controls {fn fixture(){let _=WindowId::MAIN;}}
#[cfg(all(test,feature="body"))] mod unit {fn fixture(){let _=WindowId::MAIN;}}"#
    )
    .is_empty());
    for source in [
        "fn input(){let _=openapp_platform::WindowId::MAIN;}",
        "use openapp_platform::WindowId as Subject; fn input(){let _=Subject::MAIN;}",
        "fn input(){send!(WindowId::MAIN);}",
        "#[cfg(any(test,feature=\"__test-support\"))] fn input(){let _=WindowId::MAIN;}",
    ] {
        assert_eq!(
            reads(source).len(),
            1,
            "literal selector escaped the source arm: {source}"
        );
    }
}

fn workspace_source(file: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    std::fs::read_to_string(root.join(file)).expect("production source exists")
}
#[test]
fn w5135_mounted_signal_graph_reads_real_subject_owners_and_dependency_closure() {
    let graph = workspace_source("crates/openapp-devtools/src/inner/panes_widget/signal_graph.rs");
    let bridge = workspace_source("crates/openapp-widget/src/devtools_bridge.rs");
    assert!(
        graph.contains("window_signal_owners(self.inspected)")
            && bridge.contains("SignalRuntime::widget_edges_for(")
            && bridge.contains("SignalRuntime::signal_dependency_edges("),
        "w5-135: mounted graph has no actual owner-window publication/dependency closure"
    );
}
#[test]
fn w5136_signal_labels_read_actual_widget_identity_and_declared_name() {
    let graph = workspace_source("crates/openapp-devtools/src/inner/panes_widget/signal_graph.rs");
    let bridge = workspace_source("crates/openapp-widget/src/devtools_bridge.rs");
    assert!(bridge.contains("declared_ax_name(") && bridge.contains("type_name()")
        && graph.contains("owner_label("),
        "w5-136: node identity is still a file/line estimate rather than the actual owning widget and declared name");
}
#[test]
fn w5077_declared_owner_relation_is_consumed_on_creation_and_before_teardown() {
    let window = workspace_source("crates/openapp-platform/src/window.rs");
    let handler = workspace_source("crates/openapp-platform/src/app.rs");
    assert!(window.contains("pub fn owned_by(") && window.contains("MissingWindowOwner")
        && handler.contains("install_owner_relation(") && handler.contains("detach_owner_relations("),
        "w5-77: no declared relation, typed missing-owner refusal or native creation/teardown wiring");
}
