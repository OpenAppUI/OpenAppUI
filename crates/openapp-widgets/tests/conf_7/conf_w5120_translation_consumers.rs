//! w5-120 tail: the tracked translator owns locale subscriptions.
use std::{fs, path::Path};
use syn::{
    visit::{self, Visit},
    Expr, Pat, Stmt,
};
#[derive(Default)]
struct Reads {
    context: String,
    found: Vec<String>,
}
fn subscription_only(node: &syn::ExprIf) -> Option<String> {
    let Expr::Let(condition) = node.cond.as_ref() else {
        return None;
    };
    let Pat::TupleStruct(pattern) = condition.pat.as_ref() else {
        return None;
    };
    if pattern.path.segments.last()?.ident != "Some" {
        return None;
    }
    let Pat::Ident(binding) = pattern.elems.first()? else {
        return None;
    };
    let Expr::Call(call) = condition.expr.as_ref() else {
        return None;
    };
    let Expr::Path(path) = call.func.as_ref() else {
        return None;
    };
    let accessor = path.path.segments.last()?.ident.to_string();
    if !matches!(
        accessor.as_str(),
        "strings_locale_signal" | "format_locale_signal"
    ) {
        return None;
    }
    let [Stmt::Local(local)] = node.then_branch.stmts.as_slice() else {
        return None;
    };
    if !matches!(local.pat, Pat::Wild(_)) {
        return None;
    }
    let Expr::MethodCall(read) = local.init.as_ref()?.expr.as_ref() else {
        return None;
    };
    let Expr::Path(receiver) = read.receiver.as_ref() else {
        return None;
    };
    (read.method == "get" && read.args.is_empty() && receiver.path.is_ident(&binding.ident))
        .then_some(accessor)
}
impl<'ast> Visit<'ast> for Reads {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        if node.ident == "tests"
            || node.attrs.iter().any(|a| {
                a.path().is_ident("cfg")
                    && matches!(&a.meta, syn::Meta::List(l) if l.tokens.to_string() == "test")
            })
        {
            return;
        }
        visit::visit_item_mod(self, node);
    }
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        if node.attrs.iter().any(|a| a.path().is_ident("test")) {
            return;
        }
        let previous = std::mem::replace(&mut self.context, node.sig.ident.to_string());
        visit::visit_item_fn(self, node);
        self.context = previous;
    }
    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        let previous = std::mem::replace(&mut self.context, node.sig.ident.to_string());
        visit::visit_impl_item_fn(self, node);
        self.context = previous;
    }
    fn visit_local(&mut self, node: &'ast syn::Local) {
        let previous = self.context.clone();
        if let Pat::Ident(binding) = &node.pat {
            self.context = format!("{}::{}", self.context, binding.ident);
        }
        visit::visit_local(self, node);
        self.context = previous;
    }
    fn visit_expr_if(&mut self, node: &'ast syn::ExprIf) {
        if let Some(accessor) = subscription_only(node) {
            self.found
                .push(format!("{}: redundant {accessor}.get()", self.context));
        }
        visit::visit_expr_if(self, node);
    }
}
fn reads(source: &str) -> Vec<String> {
    let parsed = syn::parse_file(source).expect("valid source, not a fail-open scan");
    let mut visitor = Reads::default();
    visitor.visit_file(&parsed);
    visitor.found
}
fn walk(path: &Path, offenders: &mut Vec<String>) {
    for entry in fs::read_dir(path).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            walk(&path, offenders);
        } else if path.extension().is_some_and(|e| e == "rs") {
            for read in reads(&fs::read_to_string(&path).unwrap()) {
                offenders.push(format!("{}::{read}", path.display()));
            }
        }
    }
}
// SEAM-TEST-TAXONOMY: cell=D12 × L1; kind=structural; mechanism=translation consumers do not duplicate the locale dependency edge the tracked lookup owns
#[test]
fn consumers_do_not_subscribe_to_a_locale_only_to_translate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut offenders = Vec::new();
    for name in ["openapp-widget", "openapp-widgets", "openapp-devtools"] {
        walk(&root.join(name).join("src"), &mut offenders);
    }
    offenders.sort();
    assert!(
        offenders.is_empty(),
        "w5-120 duplicate translation subscriptions:\n{}",
        offenders.join("\n")
    );
}
// SEAM-TEST-TAXONOMY: cell=D12 × L1; kind=structural; mechanism=ignored locale reads are rejected but value consumers and prose are retained
#[test]
fn detector_distinguishes_subscriptions_from_locale_values_and_prose() {
    let bad = r#"fn label() { if let Some(locale) = openapp_i18n::strings_locale_signal() { let _ = locale.get(); } if let Some(format) = openapp_i18n::format_locale_signal() { let _ = format.get(); } }"#;
    assert_eq!(reads(bad).len(), 2);
    let good = r#"fn label() { if let Some(locale) = openapp_i18n::format_locale_signal() { format_number(locale.get()); } }
    // if let Some(locale) = openapp_i18n::strings_locale_signal() { let _ = locale.get(); }
    const PROSE: &str = "if let Some(locale) = strings_locale_signal() { let _ = locale.get(); }";"#;
    assert!(reads(good).is_empty());
}
