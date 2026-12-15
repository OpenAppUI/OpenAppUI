//! w5-107: source-presence assertions cannot be satisfied by documentation.
use super::{source_declarations, source_documentation};
/// The one lexer's comment-blanked view (`xtask::walk`).
fn code_view(source: &str) -> String {
    xtask::walk::lex(source)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}
fn comment_only_needle(source: &str, needle: &str) -> bool {
    source.contains(needle) && !code_view(source).contains(needle)
}
use std::{collections::BTreeSet, fs, path::Path};
use syn::{
    visit::{self, Visit},
    Expr, Item,
};

#[derive(Default)]
struct Query {
    files: BTreeSet<String>,
    calls: BTreeSet<String>,
}
impl<'ast> Visit<'ast> for Query {
    fn visit_lit_str(&mut self, node: &'ast syn::LitStr) {
        let value = node.value();
        if value.ends_with(".rs") && !value.contains(['\n', ' ']) {
            self.files.insert(value);
        }
    }
    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let Expr::Path(p) = node.func.as_ref() {
            self.calls
                .insert(p.path.segments.last().unwrap().ident.to_string());
        }
        visit::visit_expr_call(self, node);
    }
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        use syn::parse::Parser;
        if let Ok(args) = syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated
            .parse2(node.tokens.clone())
        {
            for arg in &args {
                self.visit_expr(arg);
            }
        }
    }
}
#[derive(Clone, Default)]
struct Origin {
    files: BTreeSet<String>,
    filtered: bool,
}
struct Flow<'a> {
    helpers: &'a std::collections::BTreeMap<String, Query>,
    bindings: std::collections::BTreeMap<String, Origin>,
    queries: Vec<(Origin, String)>,
}
impl Flow<'_> {
    fn origin(&self, expr: &Expr) -> Origin {
        struct Origins<'a, 'b> {
            flow: &'a Flow<'b>,
            out: Origin,
            seen: BTreeSet<String>,
        }
        impl Origins<'_, '_> {
            fn helper(&mut self, name: &str) {
                if !self.seen.insert(name.to_owned()) {
                    return;
                }
                if matches!(
                    name,
                    "strip_comments"
                        | "strip_line_comments"
                        | "strip_comment_lines"
                        | "normalize_code"
                        | "code_only_ws"
                        | "code_only"
                        | "stripped_source"
                ) {
                    self.out.filtered = true;
                }
                if let Some(q) = self.flow.helpers.get(name) {
                    self.out.files.extend(q.files.iter().cloned());
                    for call in &q.calls {
                        self.helper(call);
                    }
                }
            }
        }
        impl<'ast> Visit<'ast> for Origins<'_, '_> {
            fn visit_expr_path(&mut self, node: &'ast syn::ExprPath) {
                if let Some(s) = node.path.segments.last() {
                    if let Some(o) = self.flow.bindings.get(&s.ident.to_string()) {
                        self.out.files.extend(o.files.iter().cloned());
                        self.out.filtered |= o.filtered;
                    }
                }
            }
            fn visit_lit_str(&mut self, node: &'ast syn::LitStr) {
                let s = node.value();
                if s.ends_with(".rs") && !s.contains(['\n', ' ']) {
                    self.out.files.insert(s);
                }
            }
            fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
                if let Expr::Path(p) = node.func.as_ref() {
                    self.helper(&p.path.segments.last().unwrap().ident.to_string());
                }
                visit::visit_expr_call(self, node);
            }
            fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
                // Heat 3 / U5-4: the one comment filter is the lexer's view (`xtask::walk`).
                if node.method == "without_comments" || node.method == "code" {
                    self.out.filtered = true;
                }
                visit::visit_expr_method_call(self, node);
            }
            fn visit_macro(&mut self, node: &'ast syn::Macro) {
                let mut q = Query::default();
                q.visit_macro(node);
                self.out.files.extend(q.files);
            }
        }
        let mut origins = Origins {
            flow: self,
            out: Origin::default(),
            seen: BTreeSet::new(),
        };
        origins.visit_expr(expr);
        origins.out
    }
}
impl<'ast> Visit<'ast> for Flow<'_> {
    fn visit_local(&mut self, node: &'ast syn::Local) {
        let pat = match &node.pat {
            syn::Pat::Type(p) => p.pat.as_ref(),
            p => p,
        };
        if let (syn::Pat::Ident(p), Some(init)) = (pat, &node.init) {
            let origin = self.origin(&init.expr);
            self.bindings.insert(p.ident.to_string(), origin);
        }
        visit::visit_local(self, node);
    }
    fn visit_expr_for_loop(&mut self, node: &'ast syn::ExprForLoop) {
        if let syn::Pat::Ident(p) = node.pat.as_ref() {
            self.bindings
                .insert(p.ident.to_string(), self.origin(&node.expr));
        }
        visit::visit_expr_for_loop(self, node);
    }
    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        if node.method == "contains" {
            if let Some(Expr::Lit(l)) = node.args.first() {
                if let syn::Lit::Str(needle) = &l.lit {
                    self.queries
                        .push((self.origin(&node.receiver), needle.value()));
                }
            }
        }
        visit::visit_expr_method_call(self, node);
    }
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        use syn::parse::Parser;
        if let Ok(args) = syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated
            .parse2(node.tokens.clone())
        {
            for arg in &args {
                self.visit_expr(arg);
            }
        }
    }
}
fn findings_with_count(file: &Path) -> (Vec<String>, usize) {
    let source = fs::read_to_string(file).unwrap();
    let parsed = syn::parse_file(&source).unwrap();
    let mut functions = std::collections::BTreeMap::new();
    for item in &parsed.items {
        if let Item::Fn(f) = item {
            let mut q = Query::default();
            q.visit_block(&f.block);
            functions.insert(f.sig.ident.to_string(), q);
        }
    }
    let crate_root = file
        .ancestors()
        .find(|p| p.join("Cargo.toml").is_file())
        .unwrap();
    let mut found = Vec::new();
    let mut checked = 0;
    for item in &parsed.items {
        let Item::Fn(f) = item else {
            continue;
        };
        let name = &f.sig.ident;
        let mut flow = Flow {
            helpers: &functions,
            bindings: Default::default(),
            queries: Vec::new(),
        };
        for item in &parsed.items {
            if let Item::Const(c) = item {
                flow.bindings
                    .insert(c.ident.to_string(), flow.origin(&c.expr));
            }
        }
        flow.visit_block(&f.block);
        for (origin, needle) in flow.queries {
            if origin.filtered {
                continue;
            }
            for path in origin.files {
                let candidates = [
                    crate_root.join(&path),
                    crate_root.join("src").join(&path),
                    file.parent().unwrap().join(&path),
                    crate_root.join(path.trim_start_matches('/')),
                ];
                let Some(path) = candidates.into_iter().find(|p| p.is_file()) else {
                    continue;
                };
                checked += 1;
                let actual = fs::read_to_string(&path).unwrap();
                if comment_only_needle(&actual, &needle) {
                    found.push(format!(
                        "{}::{name}: {} needle={needle:?}",
                        file.display(),
                        path.display()
                    ));
                }
            }
        }
    }
    (found, checked)
}
fn findings(file: &Path) -> Vec<String> {
    findings_with_count(file).0
}
fn sweep(dir: &Path, found: &mut Vec<String>, checked: &mut usize) {
    for entry in fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            sweep(&p, found, checked);
        } else if p
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("spec_red")
            && p.extension().is_some_and(|e| e == "rs")
        {
            let (rows, count) = findings_with_count(&p);
            found.extend(rows);
            *checked += count;
        }
    }
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=spec-red code needles that appear only in comments are surfaced by test and source path
#[test]
fn no_spec_red_code_needle_lives_only_in_comments() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut found = Vec::new();
    let mut checked = 0;
    for krate in fs::read_dir(crates).unwrap() {
        let tests = krate.unwrap().path().join("tests");
        if tests.is_dir() {
            sweep(&tests, &mut found, &mut checked);
        }
    }
    assert!(checked > 0, "empty source-query sweep");
    println!("checked {checked} literal-path source queries across spec_red families");
    found.sort();
    found.dedup();
    assert!(
        found.is_empty(),
        "comment-only source witnesses:\n{}",
        found.join("\n")
    );
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=synthetic line/doc/nested-block comments are flagged, while the same code and literal URL/raw-string contents remain real tokens
#[test]
fn detector_flags_documentation_and_keeps_code_and_literals() {
    for source in [
        "/// Signal<Option<TreeNodeId>>\nstruct Tree;",
        "//! Signal<Option<TreeNodeId>>\nstruct Tree;",
        "/* outer /* nested */ Signal<Option<TreeNodeId>> */ struct Tree;",
    ] {
        assert!(
            comment_only_needle(source, "Signal<Option<TreeNodeId>>"),
            "comment was treated as code: {source}"
        );
    }
    let code = "struct Tree { selected: Signal<Option<TreeNodeId>> }";
    assert!(!comment_only_needle(code, "Signal<Option<TreeNodeId>>"));
    let literals="const URL: &str = \"https://host/*literal*/\"; const RAW: &str = r##\"//raw /*literal*/\"##; let slash='/' ; // gone\n";
    let stripped = code_view(literals);
    assert!(stripped.contains("https://host/*literal*/") && stripped.contains("//raw /*literal*/"));
    assert!(!stripped.contains("gone"));
    assert_eq!(stripped.len(), literals.len());
    assert_eq!(stripped.lines().count(), literals.lines().count());
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=the source-query sweep reports the synthetic offending test/source by name and clears only when the needle is real code
#[test]
fn source_sweep_reports_the_offending_test_and_file() {
    let dir = std::env::temp_dir().join(format!("openapp-w5107-{}", std::process::id()));
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("Cargo.toml"), "").unwrap();
    let fixture = dir.join("spec_red_fixture.rs");
    fs::write(&fixture,r#"fn declaration_exists(){let src=read_crate_source("src/widget.rs");assert!(src.contains("Signal<Option<TreeNodeId>>"));}"#).unwrap();
    fs::write(
        dir.join("src/widget.rs"),
        "/// Signal<Option<TreeNodeId>>\nstruct Tree;",
    )
    .unwrap();
    let result = findings(&fixture);
    assert_eq!(
        result.len(),
        1,
        "comment-only query must be found: {result:?}"
    );
    assert!(result[0].contains("declaration_exists") && result[0].contains("src/widget.rs"));
    fs::write(
        dir.join("src/widget.rs"),
        "struct Tree{selected:Signal<Option<TreeNodeId>>}",
    )
    .unwrap();
    assert!(findings(&fixture).is_empty());
    fs::remove_dir_all(dir).unwrap();
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=documentation queries require comment bytes while declaration oracles reject a wrong field type or method signature despite matching prose
#[test]
fn typed_declaration_and_documentation_controls() {
    let tree = "struct Tree<N>{ selected_id: Signal<openapp_model::Selection<N::NodeId>> }";
    assert_eq!(
        source_declarations::field_type(tree, "Tree", "selected_id"),
        "Signal<openapp_model::Selection<N::NodeId>>"
    );
    let wrong="/// Signal<openapp_model::Selection<N::NodeId>>\nstruct Tree<N>{ selected_id: Signal<Option<N::NodeId>> }";
    assert_ne!(
        source_declarations::field_type(wrong, "Tree", "selected_id"),
        "Signal<openapp_model::Selection<N::NodeId>>"
    );
    let method = "impl Control{pub fn size(mut self,size:ControlSize)->Self{self}}";
    assert_eq!(
        source_declarations::method_signature(method, "Control", "size"),
        (
            true,
            vec![("size".into(), "ControlSize".into())],
            "Self".into()
        )
    );
    let wrong="/// pub fn size(mut self,size:ControlSize)->Self\nimpl Control{pub fn size(mut self,size:usize)->Self{self}}";
    assert_ne!(
        source_declarations::method_signature(wrong, "Control", "size").1[0].1,
        "ControlSize"
    );
    assert!(source_documentation::documentation_contains(
        "/// retain the old tombstone\nconst TEXT:&str=\"code\";",
        "old tombstone"
    ));
    assert!(!source_documentation::documentation_contains(
        "const TEXT:&str=\"old tombstone\";",
        "old tombstone"
    ));
    let escaped = r#"let backslash='\\'; // comment after an escaped backslash
let quote='\''; // comment after an escaped quote
let lifetime: &'a str="/*in string*/"; // after lifetime
"#;
    let code = code_view(escaped);
    assert!(!code.contains("comment after") && !code.contains("after lifetime"));
    assert!(code.contains("/*in string*/"));
}
