//! Workspace-wide discovery of fixed values at presentation sinks.
//!
//! This is a candidate audit, not proof that each constant is debt. It scans
//! production Rust in the widget crates without a widget allowlist. Geometry
//! expressions are not classified as fixed; square/zero values are retained in
//! coverage but not reported. There is no source-comment exemption mechanism.
//! Local aliases and file constants are followed. Unresolved sink expressions
//! are counted, never certified. Macro expansions and interprocedural flow are
//! not inspected; this is not a complete Rust dataflow analysis.
use std::collections::BTreeMap;
use std::path::Path;
use syn::{spanned::Spanned, visit::Visit, Expr};

/// One fixed presentation input needing an ownership decision.
#[derive(Debug)]
pub struct Finding {
    /// Source-relative path.
    pub file: String,
    /// One-based sink line.
    pub line: usize,
    /// Nearest function or method.
    pub function: String,
    /// Presentation input being supplied.
    pub sink: String,
    /// Fixed value, including a fixed optional-property fallback.
    pub value: f64,
}

/// A source expression whose numeric ownership needs human review.
#[derive(Debug)]
pub struct UnresolvedInput {
    /// Source-relative path.
    pub file: String,
    /// One-based expression line.
    pub line: usize,
    /// Nearest function or method.
    pub function: String,
    /// Presentation sink.
    pub sink: String,
    /// Original source expression; no claim about its ownership.
    pub expression: String,
}

/// Discovery results; unclassified inputs are deliberately visible.
#[derive(Default, Debug)]
pub struct Audit {
    /// Exact unresolved sites, in source traversal order.
    pub unresolved_inputs: Vec<UnresolvedInput>,
    /// Number of successfully parsed production source files.
    pub files: usize,
    /// Presentation inputs inspected.
    pub inputs: usize,
    /// Inputs whose numeric ownership cannot be resolved by this scanner.
    pub unresolved: usize,
    /// Fixed nonzero inputs; candidates, not automatically defects.
    pub findings: Vec<Finding>,
}

// Evaluate only the known `test = false` fact. Other cfg predicates stay
// unknown, so feature-dependent production code is never silently excluded.
fn production_cfg(meta: &syn::Meta) -> Option<bool> {
    match meta {
        syn::Meta::Path(p) if p.is_ident("test") => Some(false),
        syn::Meta::List(list) => {
            let args = list
                .parse_args_with(
                    syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
                )
                .ok()?;
            let values: Vec<_> = args.iter().map(production_cfg).collect();
            if list.path.is_ident("not") && values.len() == 1 {
                return values[0].map(|v| !v);
            }
            if list.path.is_ident("all") {
                if values.contains(&Some(false)) {
                    Some(false)
                } else if values.iter().all(|v| *v == Some(true)) {
                    Some(true)
                } else {
                    None
                }
            } else if list.path.is_ident("any") {
                if values.contains(&Some(true)) {
                    Some(true)
                } else if values.iter().all(|v| *v == Some(false)) {
                    Some(false)
                } else {
                    None
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && a.parse_args::<syn::Meta>()
                .is_ok_and(|m| production_cfg(&m) == Some(false))
    })
}

fn fixed(e: &Expr, bindings: &BTreeMap<String, Expr>, depth: usize) -> Option<f64> {
    if depth > 16 {
        return None;
    }
    let next = |e| fixed(e, bindings, depth + 1);
    match e {
        Expr::Lit(l) => match &l.lit {
            syn::Lit::Float(v) => v.base10_parse().ok(),
            syn::Lit::Int(v) => v.base10_parse().ok(),
            _ => None,
        },
        Expr::Path(p) if p.path.segments.len() == 1 => bindings
            .get(&p.path.segments[0].ident.to_string())
            .and_then(next),
        Expr::Paren(p) => next(&p.expr),
        Expr::Group(p) => next(&p.expr),
        Expr::Cast(p) => next(&p.expr),
        Expr::Unary(u) if matches!(u.op, syn::UnOp::Neg(_)) => next(&u.expr).map(|v| -v),
        Expr::Binary(b) => {
            let (a, bvalue) = (next(&b.left)?, next(&b.right)?);
            match b.op {
                syn::BinOp::Add(_) => Some(a + bvalue),
                syn::BinOp::Sub(_) => Some(a - bvalue),
                syn::BinOp::Mul(_) => Some(a * bvalue),
                syn::BinOp::Div(_) => Some(a / bvalue),
                _ => None,
            }
        }
        Expr::Call(c) if matches!(&*c.func, Expr::Path(p) if p.path.is_ident("Some")) => {
            c.args.first().and_then(next)
        }
        // An explicit property with a fixed fallback still bypasses theme defaults.
        Expr::MethodCall(c) if c.method == "unwrap_or" => c.args.first().and_then(next),
        _ => None,
    }
}

struct Scanner<'a> {
    file: &'a str,
    function: String,
    bindings: BTreeMap<String, Expr>,
    audit: &'a mut Audit,
}
impl Scanner<'_> {
    fn input(&mut self, sink: &str, e: &Expr) {
        self.audit.inputs += 1;
        match fixed(e, &self.bindings, 0) {
            Some(value) if value.is_finite() && value != 0.0 => self.audit.findings.push(Finding {
                file: self.file.into(),
                line: e.span().start().line,
                function: self.function.clone(),
                sink: sink.into(),
                value,
            }),
            Some(_) => {}
            None => {
                self.audit.unresolved += 1;
                self.audit.unresolved_inputs.push(UnresolvedInput {
                    file: self.file.into(),
                    line: e.span().start().line,
                    function: self.function.clone(),
                    sink: sink.into(),
                    expression: e
                        .span()
                        .source_text()
                        .unwrap_or_else(|| "<source unavailable>".into()),
                });
            }
        }
    }
}
impl<'ast> Visit<'ast> for Scanner<'_> {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !test_only(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if test_only(&item.attrs) || item.attrs.iter().any(|a| a.path().is_ident("test")) {
            return;
        }
        let saved = self.bindings.clone();
        let old = std::mem::replace(&mut self.function, item.sig.ident.to_string());
        syn::visit::visit_item_fn(self, item);
        self.function = old;
        self.bindings = saved;
    }
    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if test_only(&item.attrs) {
            return;
        }
        let saved = self.bindings.clone();
        let old = std::mem::replace(&mut self.function, item.sig.ident.to_string());
        syn::visit::visit_impl_item_fn(self, item);
        self.function = old;
        self.bindings = saved;
    }
    fn visit_block(&mut self, block: &'ast syn::Block) {
        let saved = self.bindings.clone();
        syn::visit::visit_block(self, block);
        self.bindings = saved;
    }
    fn visit_pat_ident(&mut self, pat: &'ast syn::PatIdent) {
        self.bindings.remove(&pat.ident.to_string());
        syn::visit::visit_pat_ident(self, pat);
    }
    fn visit_local(&mut self, local: &'ast syn::Local) {
        // Evaluate before visiting the new binding: `let r = r` reads the outer r.
        let value = local
            .init
            .as_ref()
            .and_then(|i| fixed(&i.expr, &self.bindings, 0));
        syn::visit::visit_local(self, local);
        if let syn::Pat::Ident(p) = &local.pat {
            // Resolve now so later shadowing cannot change the initializer's meaning.
            // Mutable locals can change through writes or borrows. This lexical
            // scanner deliberately makes no constant claim for them.
            let value = value.filter(|_| p.mutability.is_none() && p.by_ref.is_none());
            self.bindings.remove(&p.ident.to_string());
            if let Some(value) = value.filter(|v| v.is_finite()) {
                let expr: Expr = syn::parse_str(&value.to_string()).unwrap();
                self.bindings.insert(p.ident.to_string(), expr);
            }
        }
    }
    fn visit_expr_assign(&mut self, assignment: &'ast syn::ExprAssign) {
        syn::visit::visit_expr_assign(self, assignment);
        if let Expr::Path(path) = &*assignment.left {
            if path.path.segments.len() == 1 {
                // Mutable aliases are no longer proven fixed after a write.
                self.bindings
                    .remove(&path.path.segments[0].ident.to_string());
            }
        }
    }
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let name = call.method.to_string();
        let index = match name.as_str() {
            "fill_rrect" | "stroke_rrect" | "clip_rrect" | "glass_rrect" => Some(1),
            "corner_radius" | "font_size" | "gap" | "padding" => Some(0),
            _ => None,
        };
        if let Some(e) = index.and_then(|i| call.args.iter().nth(i)) {
            self.input(&name, e);
        }
        syn::visit::visit_expr_method_call(self, call);
    }
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Expr::Path(p) = &*call.func {
            if let Some(last) = p.path.segments.last() {
                let name = last.ident.to_string();
                if matches!(name.as_str(), "rounded_rect" | "from_simple_string") {
                    // The POSITION is load-bearing: argument 2 is the font size
                    // (`from_simple_string(text, font_size, color, fallback)`);
                    // a parameter added to these calls goes after it (w5-105c
                    // appended `fallback`).
                    if let Some(e) = call.args.iter().nth(1) {
                        self.input(&name, e);
                    }
                }
            }
        }
        syn::visit::visit_expr_call(self, call);
    }
    fn visit_field_value(&mut self, field: &'ast syn::FieldValue) {
        if let syn::Member::Named(name) = &field.member {
            if matches!(name.to_string().as_str(), "corner_radius" | "font_size") {
                self.input(&name.to_string(), &field.expr);
            }
        }
        syn::visit::visit_field_value(self, field);
    }
}

/// Parse and inspect one file. Invalid Rust is an error, not an empty result.
pub fn scan_source(file: &str, source: &str) -> Result<Audit, syn::Error> {
    let ast = syn::parse_file(source)?;
    let bindings = ast
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Const(c) if !test_only(&c.attrs) => {
                Some((c.ident.to_string(), (*c.expr).clone()))
            }
            _ => None,
        })
        .collect();
    let mut audit = Audit {
        files: 1,
        ..Audit::default()
    };
    Scanner {
        file,
        function: "<module>".into(),
        bindings,
        audit: &mut audit,
    }
    .visit_file(&ast);
    Ok(audit)
}

/// Scan every Rust source file in both widget layers, including new widgets/helpers.
pub fn scan_workspace(root: &Path) -> Result<Audit, Box<dyn std::error::Error>> {
    let roster = crate::roster::load(root)?;
    let paths = roster.member_sources(|member| {
        matches!(member.name.as_str(), "openapp-widget" | "openapp-widgets")
    })?;
    let mut all = Audit::default();
    for path in paths {
        let source = std::fs::read_to_string(&path)?;
        let file = path.strip_prefix(&roster.root)?.to_string_lossy();
        let result = scan_source(&file, &source).map_err(|e| format!("{file}: {e}"))?;
        all.files += result.files;
        all.inputs += result.inputs;
        all.unresolved += result.unresolved;
        all.findings.extend(result.findings);
        all.unresolved_inputs.extend(result.unresolved_inputs);
    }
    Ok(all)
}

/// Run the candidate inventory. Exit 1 means candidates, 2 means tool failure.
pub fn run() -> i32 {
    run_with_args(&[])
}

/// Find the invoking checkout, even when the executable came from a shared target.
pub fn workspace_root(start: &Path) -> Option<std::path::PathBuf> {
    Some(crate::walk::workspace_root(start).expect("presentation audit workspace"))
}

/// Run with optional `--unresolved` and `--root PATH` arguments.
pub fn run_with_args(args: &[String]) -> i32 {
    let mut unresolved = false;
    let mut root = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--unresolved" => unresolved = true,
            "--root" => match args.next() {
                Some(path) => root = Some(std::path::PathBuf::from(path)),
                None => {
                    eprintln!("--root requires a path");
                    return 2;
                }
            },
            _ => {
                eprintln!("unknown presentation audit argument: {arg}");
                return 2;
            }
        }
    }
    let root = root.or_else(|| {
        std::env::current_dir()
            .ok()
            .and_then(|cwd| workspace_root(&cwd))
    });
    let Some(root) = root else {
        eprintln!("cannot locate widget workspace; pass --root PATH");
        return 2;
    };
    match scan_workspace(&root) {
        Ok(a) => {
            for f in &a.findings {
                println!(
                    "{}:{} {}: {} = {} [review ownership]",
                    f.file, f.line, f.function, f.sink, f.value
                );
            }
            if unresolved {
                for u in &a.unresolved_inputs {
                    println!(
                        "{}:{} {}: {} = {} [unresolved]",
                        u.file,
                        u.line,
                        u.function,
                        u.sink,
                        u.expression
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                    );
                }
            }
            println!("{} files; {} presentation inputs; {} fixed nonzero candidates; {} unresolved inputs (not certified)", a.files, a.inputs, a.findings.len(), a.unresolved);
            i32::from(!a.findings.is_empty())
        }
        Err(e) => {
            eprintln!("presentation audit error: {e}");
            2
        }
    }
}
