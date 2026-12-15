//! A detached-build result never enters a live fixture tree.
use std::collections::BTreeSet;
use syn::visit::Visit;
/// The words the live funnel's refusal uses for a throwaway build: a catch or
/// `should_panic` that checks for them is a verified refusal, not a live fixture.
const REFUSAL: &str = "throwaway build arena";
#[derive(Default)]
struct Flow {
    detached: BTreeSet<String>,
    tainted: BTreeSet<String>,
    findings: Vec<String>,
    refusal: usize,
    checked_catches: BTreeSet<(usize, usize)>,
}
type Location = (usize, usize);
fn variable(expr: &syn::Expr) -> Option<String> {
    if let syn::Expr::Path(path) = expr {
        path.path.get_ident().map(ToString::to_string)
    } else {
        None
    }
}
#[derive(Default)]
struct RefusalCaptures {
    catches: std::collections::BTreeMap<String, Location>,
    errors: std::collections::BTreeMap<String, Location>,
    messages: std::collections::BTreeMap<String, Location>,
    checked: BTreeSet<Location>,
}
struct ErrorMessage<'a> {
    errors: &'a std::collections::BTreeMap<String, Location>,
    found: BTreeSet<Location>,
}
impl<'ast> Visit<'ast> for ErrorMessage<'_> {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "downcast_ref" {
            if let Some(location) = variable(&call.receiver).and_then(|name| self.errors.get(&name))
            {
                self.found.insert(*location);
            }
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}
impl<'ast> Visit<'ast> for RefusalCaptures {
    fn visit_local(&mut self, local: &'ast syn::Local) {
        use syn::spanned::Spanned;
        if let (syn::Pat::Ident(binding), Some(init)) = (&local.pat, &local.init) {
            let name = binding.ident.to_string();
            self.catches.remove(&name);
            self.errors.remove(&name);
            self.messages.remove(&name);
            if let syn::Expr::Call(call) = &*init.expr {
                if matches!(&*call.func,syn::Expr::Path(path) if path.path.segments.last().is_some_and(|segment|segment.ident=="catch_unwind"))
                {
                    let at = call.span().start();
                    self.catches.insert(name.clone(), (at.line, at.column));
                }
            }
            if let syn::Expr::MethodCall(call) = &*init.expr {
                let caught = if call.method == "expect_err" || call.method == "unwrap_err" {
                    variable(&call.receiver)
                } else if call.method == "expect" || call.method == "unwrap" {
                    if let syn::Expr::MethodCall(err) = &*call.receiver {
                        if err.method == "err" {
                            variable(&err.receiver)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(location) = caught.and_then(|name| self.catches.get(&name).copied()) {
                    self.errors.insert(name.clone(), location);
                }
            }
            let mut message = ErrorMessage {
                errors: &self.errors,
                found: BTreeSet::new(),
            };
            message.visit_expr(&init.expr);
            if message.found.len() == 1 {
                self.messages.insert(name, *message.found.first().unwrap());
            }
        }
        syn::visit::visit_local(self, local);
    }
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        use syn::parse::Parser;
        if mac.path.is_ident("assert") {
            if let Ok(args) =
                syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
                    .parse2(mac.tokens.clone())
            {
                if let Some(syn::Expr::MethodCall(call)) = args.first() {
                    let literal=call.args.first().is_some_and(|argument|matches!(argument,syn::Expr::Lit(value) if matches!(&value.lit,syn::Lit::Str(text) if text.value()==REFUSAL)));
                    if call.method == "contains" && literal {
                        if let Some(location) =
                            variable(&call.receiver).and_then(|name| self.messages.get(&name))
                        {
                            self.checked.insert(*location);
                        }
                    }
                }
            }
        }
        syn::visit::visit_macro(self, mac);
    }
}
fn checked_refusal_catches(function: &syn::ItemFn) -> BTreeSet<Location> {
    let mut captures = RefusalCaptures::default();
    captures.visit_block(&function.block);
    captures.checked
}
struct Origin<'a> {
    flow: &'a Flow,
    found: bool,
}
impl<'ast> Visit<'ast> for Origin<'_> {
    fn visit_expr_call(&mut self, e: &'ast syn::ExprCall) {
        if matches!(&*e.func, syn::Expr::Path(p) if p.path.segments.last().is_some_and(|s| self.flow.detached.contains(&s.ident.to_string())))
        {
            self.found = true;
        }
        syn::visit::visit_expr_call(self, e);
    }
    fn visit_expr_path(&mut self, e: &'ast syn::ExprPath) {
        if e.path
            .get_ident()
            .is_some_and(|id| self.flow.tainted.contains(&id.to_string()))
        {
            self.found = true;
        }
        syn::visit::visit_expr_path(self, e);
    }
}
impl Flow {
    fn origin(&self, e: &syn::Expr) -> bool {
        let mut v = Origin {
            flow: self,
            found: false,
        };
        v.visit_expr(e);
        v.found
    }
}
struct Bindings(Vec<String>);
impl<'ast> Visit<'ast> for Bindings {
    fn visit_pat_ident(&mut self, p: &'ast syn::PatIdent) {
        self.0.push(p.ident.to_string());
        syn::visit::visit_pat_ident(self, p);
    }
}
impl<'ast> Visit<'ast> for Flow {
    fn visit_use_tree(&mut self, t: &'ast syn::UseTree) {
        if let syn::UseTree::Rename(n) = t {
            if n.ident == "detached_build" {
                self.detached.insert(n.rename.to_string());
            }
        }
        syn::visit::visit_use_tree(self, t);
    }
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        // A refusal witness deliberately supplies invalid input as its subject.
        // It must expect this diagnostic, not merely any panic.
        let refusal=f.attrs.iter().any(|a| a.path().is_ident("should_panic") &&
            a.parse_args::<syn::Meta>().is_ok_and(|m| matches!(m,syn::Meta::NameValue(n) if n.path.is_ident("expected") && matches!(&n.value,syn::Expr::Lit(l) if matches!(&l.lit,syn::Lit::Str(s) if s.value().contains(REFUSAL))))));
        let previous = std::mem::take(&mut self.tainted);
        let previous_catches =
            std::mem::replace(&mut self.checked_catches, checked_refusal_catches(f));
        if refusal {
            self.refusal += 1;
        }
        syn::visit::visit_item_fn(self, f);
        if refusal {
            self.refusal -= 1;
        }
        self.tainted = previous;
        self.checked_catches = previous_catches;
    }
    fn visit_local(&mut self, l: &'ast syn::Local) {
        if l.init.as_ref().is_some_and(|i| self.origin(&i.expr)) {
            let mut names = Bindings(Vec::new());
            names.visit_pat(&l.pat);
            self.tainted.extend(names.0);
        }
        syn::visit::visit_local(self, l);
    }
    fn visit_expr_call(&mut self, e: &'ast syn::ExprCall) {
        use syn::spanned::Spanned;
        let at = e.span().start();
        if self.checked_catches.contains(&(at.line, at.column)) {
            self.refusal += 1;
            syn::visit::visit_expr_call(self, e);
            self.refusal -= 1;
            return;
        }
        if self.refusal == 0
            && matches!(&*e.func,syn::Expr::Path(p) if p.path.segments.last().is_some_and(|s| s.ident=="mount"||s.ident=="root"))
            && e.args.iter().any(|a| self.origin(a))
        {
            use syn::spanned::Spanned;
            self.findings.push(format!(
                "line {}: detached result reaches a live mount/root",
                e.span().start().line
            ));
        }
        syn::visit::visit_expr_call(self, e);
    }
    fn visit_expr_method_call(&mut self, e: &'ast syn::ExprMethodCall) {
        if self.refusal == 0
            && (e.method == "set_root" || e.method == "insert_dyn_scoped")
            && e.args.iter().any(|a| self.origin(a))
        {
            use syn::spanned::Spanned;
            self.findings.push(format!(
                "line {}: detached result reaches {}",
                e.span().start().line,
                e.method
            ));
        }
        syn::visit::visit_expr_method_call(self, e);
    }
}
fn findings(source: &str) -> Vec<String> {
    let file = syn::parse_file(source).unwrap();
    let mut flow = Flow::default();
    flow.detached.insert("detached_build".into());
    flow.visit_file(&file);
    flow.findings
}
fn files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            out.extend(files(&p));
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
    out
}
#[test]
fn a_detached_build_result_never_reaches_a_live_fixture_tree() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut offenders = Vec::new();
    for file in files(&root.join("tests")) {
        for finding in findings(&std::fs::read_to_string(&file).unwrap()) {
            offenders.push(format!(
                "{}: {finding}",
                file.strip_prefix(&root).unwrap().display()
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "detached fixture ownership: {}",
        offenders.join("\n")
    );
}
#[test]
fn origin_controls_cover_local_transport_aliases_and_direct_sinks() {
    assert_eq!(
        findings("fn f(){let w=detached_build(|| make());mount(spec,||w);}").len(),
        1
    );
    assert_eq!(findings("use x::detached_build as standalone; fn f(){let id=standalone(||build());rt.set_root(id);}").len(),1);
    assert_eq!(
        findings("fn f(){WidgetApp::root(detached_build(|| make()));}").len(),
        1
    );
    assert_eq!(findings("fn f(){let value=rt.scope_run(||detached_build(||make()));rt.insert_dyn_scoped(Box::new(value));}").len(),1);
    assert!(findings(
        "fn f(){let value=rt.scope_run(||make());rt.insert_dyn_scoped(Box::new(value));}"
    )
    .is_empty());
    assert!(findings("fn f(){let w=paint_build(||make());mount(spec,||w);}").is_empty());
    assert!(findings("fn f(){let w=detached_build(||make());inspect(w);}").is_empty());
    assert!(findings(r#"#[test] #[should_panic(expected="throwaway build arena")] fn f(){mount(spec,||detached_build(||make()));}"#).is_empty());
    assert_eq!(
        findings(r#"#[test] #[should_panic] fn f(){mount(spec,||detached_build(||make()));}"#)
            .len(),
        1
    );
}

#[test]
fn diagnostic_catches_are_the_only_catch_exemption() {
    let prefix="fn f(){let value=detached_build(||make());let result=catch_unwind(||rt.insert_dyn_scoped(value));let error=result.err().expect(\"must refuse\");";
    let real=format!("{prefix}let message=error.downcast_ref::<String>().expect(\"text\");assert!(message.contains(\"throwaway build arena\"));}}");
    assert!(
        findings(&real).is_empty(),
        "a verified refusal is not a live fixture"
    );
    assert_eq!(
        findings(&format!("{prefix}}}")).len(),
        1,
        "catching without checking the diagnostic cannot exempt a sink"
    );
    assert_eq!(findings(&format!("{prefix}let message=\"throwaway build arena\";assert!(message.contains(\"throwaway build arena\"));}}")).len(),1,"fake diagnostic text cannot exempt a sink");
    assert_eq!(findings("fn f(){let value=detached_build(||make());let result=catch_unwind(||rt.insert_dyn_scoped(value));assert!(result.is_ok());}").len(),1,"a catch which expects success is a normal invalid mount");
    assert_eq!(
        findings(&real.replace(";}", ";rt.insert_dyn_scoped(value);}")).len(),
        1,
        "a diagnostic catch cannot exempt later live insertion"
    );
}
