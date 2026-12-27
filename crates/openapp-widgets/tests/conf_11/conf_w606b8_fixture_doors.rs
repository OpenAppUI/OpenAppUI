//! w6-06b8: syntax arms for real mount scopes, one property door and test-only carriers.
use std::path::{Path, PathBuf};
use syn::visit::Visit;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !dir.exists() {
        return out;
    }
    for entry in std::fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            out.extend(files(&p));
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
    out.sort();
    out
}
#[derive(Default)]
struct Doors {
    raw_insert: usize,
    edits: Vec<(usize, usize, usize, usize)>,
    refusal_depth: usize,
    runners: usize,
    runner_names: std::collections::BTreeSet<String>,
}
impl<'ast> Visit<'ast> for Doors {
    fn visit_use_tree(&mut self, tree: &'ast syn::UseTree) {
        match tree {
            syn::UseTree::Rename(n) if n.ident == "TestRunner" => {
                self.runner_names.insert(n.rename.to_string());
            }
            syn::UseTree::Name(n) if n.ident == "TestRunner" => {
                self.runner_names.insert(n.ident.to_string());
            }
            _ => {}
        }
        syn::visit::visit_use_tree(self, tree);
    }
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "insert_dyn" {
            if let syn::Expr::MethodCall(receiver) = &*call.receiver {
                if receiver.method == "arena_mut" && self.refusal_depth == 0 {
                    use syn::spanned::Spanned;
                    self.raw_insert += 1;
                    let start = receiver.receiver.span().end();
                    let end = call.method.span().end();
                    self.edits
                        .push((start.line, start.column, end.line, end.column));
                }
            }
        }
        syn::visit::visit_expr_method_call(self, call);
    }
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(p) = &*call.func {
            let segments: Vec<_> = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if segments.len() >= 2
                && self.runner_names.contains(&segments[segments.len() - 2])
                && ["new", "new_with_rng", "default", "deterministic"]
                    .contains(&segments.last().unwrap().as_str())
            {
                self.runners += 1;
            }
        }
        // A catch_unwind control deliberately invokes a refused operation as
        // its subject; it is not a mounted fixture. No fixture-name exemptions.
        let refusal = matches!(&*call.func, syn::Expr::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "catch_unwind"));
        if refusal {
            self.refusal_depth += 1;
        }
        syn::visit::visit_expr_call(self, call);
        if refusal {
            self.refusal_depth -= 1;
        }
    }
}
fn doors(source: &str) -> Doors {
    let tree = syn::parse_file(source).unwrap();
    let mut d = Doors::default();
    d.runner_names.insert("TestRunner".into());
    d.visit_file(&tree);
    d
}
#[test]
fn fixture_runtime_insertions_install_the_mount_scope() {
    let r = root();
    let mut offenders = Vec::new();
    let mut plan = Vec::new();
    for p in files(&r.join("crates/openapp-widgets/tests")) {
        let d = doors(&std::fs::read_to_string(&p).unwrap());
        for (sl, sc, el, ec) in &d.edits {
            plan.push(serde_json::json!({"file": p.strip_prefix(&r).unwrap().to_str().unwrap(), "start_line":sl,"start_column":sc,"end_line":el,"end_column":ec}));
        }
        if d.raw_insert != 0 {
            offenders.push(format!(
                "{}: {} unscoped runtime insertions",
                p.strip_prefix(&r).unwrap().display(),
                d.raw_insert
            ));
        }
    }
    if let Ok(path) = std::env::var("CODEX_B8_SCOPED_PLAN") {
        std::fs::write(path, serde_json::to_vec_pretty(&plan).unwrap()).unwrap();
    }
    assert!(
        offenders.is_empty(),
        "mount fixtures: {}",
        offenders.join("\n")
    );
}
#[test]
fn property_tests_construct_runners_only_through_the_shared_door() {
    let r = root();
    let mut offenders = Vec::new();
    for crate_dir in std::fs::read_dir(r.join("crates")).unwrap() {
        for p in files(&crate_dir.unwrap().path().join("tests")) {
            let d = doors(&std::fs::read_to_string(&p).unwrap());
            if d.runners != 0 {
                offenders.push(format!(
                    "{}: {} private runners",
                    p.strip_prefix(&r).unwrap().display(),
                    d.runners
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "property door: {}",
        offenders.join("\n")
    );
}
// U4-11: syntax, inherited cfg and real production references, not a filename allowlist.
fn test_gated(attrs: &[syn::Attribute]) -> bool {
    fn possible(meta: &syn::Meta, positive: bool) -> bool {
        use syn::parse::Parser;
        match meta {
            syn::Meta::Path(p) if p.is_ident("test") => !positive,
            syn::Meta::NameValue(n)
                if n.path.is_ident("feature")
                    && matches!(&n.value,
                syn::Expr::Lit(l) if matches!(&l.lit,syn::Lit::Str(s) if s.value()=="__test-support")) =>
            {
                !positive
            }
            syn::Meta::List(l) => {
                let parts =
                    syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated
                        .parse2(l.tokens.clone())
                        .expect("cfg metadata");
                if l.path.is_ident("not") {
                    return parts.first().is_none_or(|m| possible(m, !positive));
                }
                let all = l.path.is_ident("all");
                let any = l.path.is_ident("any");
                if !(all || any) {
                    return true;
                }
                if all == positive {
                    parts.iter().all(|m| possible(m, positive))
                } else {
                    parts.iter().any(|m| possible(m, positive))
                }
            }
            _ => true, // An unrelated platform/feature can be true in production.
        }
    }
    attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && a.parse_args::<syn::Meta>()
                .is_ok_and(|m| !possible(&m, true))
    })
}
fn doc_text(attrs: &[syn::Attribute]) -> String {
    attrs
        .iter()
        .filter_map(|a| {
            if !a.path().is_ident("doc") {
                return None;
            }
            match &a.meta {
                syn::Meta::NameValue(n) => match &n.value {
                    syn::Expr::Lit(l) => match &l.lit {
                        syn::Lit::Str(s) => Some(s.value()),
                        _ => None,
                    },
                    _ => None,
                },
                _ => None,
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn hidden(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("doc")
            && a.parse_args::<syn::Meta>()
                .is_ok_and(|m| matches!(m,syn::Meta::Path(p) if p.is_ident("hidden")))
    })
}
fn test_carrier(
    name: &str,
    attrs: &[syn::Attribute],
    references: &std::collections::BTreeSet<String>,
) -> bool {
    let docs = doc_text(attrs).to_lowercase();
    name.contains("for_test")
        || name.contains("test_support")
        || name.starts_with("debug_")
        || (docs.contains("ap#11-deferred:") && docs.contains("test"))
        || (hidden(attrs) && docs.contains("test") && !references.contains(name))
}
#[derive(Default)]
struct CarrierScan<'a> {
    gated: bool,
    references: Option<&'a std::collections::BTreeSet<String>>,
    calls: std::collections::BTreeSet<String>,
    aliases: std::collections::BTreeMap<String, String>,
    deferred: std::collections::BTreeSet<usize>,
    offenders: Vec<String>,
}
impl<'ast> Visit<'ast> for CarrierScan<'_> {
    fn visit_use_tree(&mut self, u: &'ast syn::UseTree) {
        if !self.gated {
            if let syn::UseTree::Rename(r) = u {
                self.aliases
                    .insert(r.rename.to_string(), r.ident.to_string());
            }
        }
        syn::visit::visit_use_tree(self, u);
    }
    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        fn calls(tokens: proc_macro2::TokenStream, out: &mut std::collections::BTreeSet<String>) {
            let tokens = tokens.into_iter().collect::<Vec<_>>();
            for (i, token) in tokens.iter().enumerate() {
                if let proc_macro2::TokenTree::Ident(name) = token {
                    if matches!(tokens.get(i+1),Some(proc_macro2::TokenTree::Group(g)) if g.delimiter()==proc_macro2::Delimiter::Parenthesis)
                    {
                        out.insert(name.to_string());
                    }
                }
                if let proc_macro2::TokenTree::Group(g) = token {
                    calls(g.stream(), out);
                }
            }
        }
        if !self.gated {
            calls(m.tokens.clone(), &mut self.calls);
        }
    }

    fn visit_file(&mut self, f: &'ast syn::File) {
        let prior = self.gated;
        self.gated |= test_gated(&f.attrs);
        syn::visit::visit_file(self, f);
        self.gated = prior;
    }
    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        let prior = self.gated;
        self.gated |= test_gated(&m.attrs);
        syn::visit::visit_item_mod(self, m);
        self.gated = prior;
    }
    fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
        let prior = self.gated;
        self.gated |= test_gated(&i.attrs);
        // The impl's self type is its declaration, not a production consumer.
        for item in &i.items {
            self.visit_impl_item(item);
        }
        self.gated = prior;
    }
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        let prior = self.gated;
        self.gated |= test_gated(&f.attrs);
        self.check_fn(
            f.sig.ident.span().start().line,
            &f.sig.ident.to_string(),
            &f.vis,
            &f.attrs,
        );
        if !self.gated {
            syn::visit::visit_item_fn(self, f);
        }
        self.gated = prior;
    }
    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        let prior = self.gated;
        self.gated |= test_gated(&f.attrs);
        self.check_fn(
            f.sig.ident.span().start().line,
            &f.sig.ident.to_string(),
            &f.vis,
            &f.attrs,
        );
        if !self.gated {
            syn::visit::visit_impl_item_fn(self, f);
        }
        self.gated = prior;
    }
    fn visit_item_struct(&mut self, s: &'ast syn::ItemStruct) {
        let prior = self.gated;
        self.gated |= test_gated(&s.attrs);
        self.check(&s.ident.to_string(), &s.vis, &s.attrs);
        if !self.gated {
            syn::visit::visit_item_struct(self, s);
        }
        self.gated = prior;
    }
    fn visit_item_enum(&mut self, s: &'ast syn::ItemEnum) {
        let prior = self.gated;
        self.gated |= test_gated(&s.attrs);
        self.check(&s.ident.to_string(), &s.vis, &s.attrs);
        if !self.gated {
            syn::visit::visit_item_enum(self, s);
        }
        self.gated = prior;
    }
    fn visit_expr_path(&mut self, p: &'ast syn::ExprPath) {
        if !self.gated {
            if let Some(s) = p.path.segments.last() {
                self.calls.insert(s.ident.to_string());
            }
        }
        syn::visit::visit_expr_path(self, p);
    }
    fn visit_expr_method_call(&mut self, c: &'ast syn::ExprMethodCall) {
        if !self.gated {
            self.calls.insert(c.method.to_string());
        }
        syn::visit::visit_expr_method_call(self, c);
    }
    fn visit_type_path(&mut self, p: &'ast syn::TypePath) {
        if !self.gated {
            if let Some(s) = p.path.segments.last() {
                self.calls.insert(s.ident.to_string());
            }
        }
        syn::visit::visit_type_path(self, p);
    }
}
impl CarrierScan<'_> {
    fn check_fn(
        &mut self,
        line: usize,
        name: &str,
        visibility: &syn::Visibility,
        attrs: &[syn::Attribute],
    ) {
        let prior = self.offenders.len();
        self.check(name, visibility, attrs);
        if self.offenders.len() == prior
            && !self.gated
            && matches!(visibility, syn::Visibility::Public(_))
            && self.references.is_some()
            && self.deferred.contains(&line)
        {
            self.offenders.push(name.to_owned());
        }
    }

    fn check(&mut self, name: &str, visibility: &syn::Visibility, attrs: &[syn::Attribute]) {
        if !self.gated && matches!(visibility, syn::Visibility::Public(_)) {
            if let Some(refs) = self.references {
                if test_carrier(name, attrs, refs) {
                    self.offenders.push(name.to_owned());
                }
            }
        }
    }
}
fn carriers(source: &str) -> Vec<String> {
    let tree = syn::parse_file(source).unwrap();
    let refs = std::collections::BTreeSet::new();
    let mut scan = CarrierScan {
        references: Some(&refs),
        ..Default::default()
    };
    scan.visit_file(&tree);
    scan.offenders
}
// Resolve physical external modules so a cfg on `mod foo;` also covers foo.rs.
fn module_gates(file: &Path, inherited: bool, out: &mut std::collections::BTreeMap<PathBuf, bool>) {
    let file = file.canonicalize().unwrap();
    let tree = syn::parse_file(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let gated = inherited || test_gated(&tree.attrs);
    if let Some(old) = out.get(&file) {
        if !*old || gated {
            return;
        }
    }
    out.insert(file.clone(), gated);
    fn children(
        items: &[syn::Item],
        dir: &Path,
        gated: bool,
        out: &mut std::collections::BTreeMap<PathBuf, bool>,
    ) {
        for item in items {
            if let syn::Item::Mod(m) = item {
                let gated = gated || test_gated(&m.attrs);
                let name = m.ident.to_string();
                if let Some((_, items)) = &m.content {
                    children(items, &dir.join(name), gated, out);
                    continue;
                }
                let explicit = m.attrs.iter().find_map(|a| {
                    if a.path().is_ident("path") {
                        match &a.meta {
                            syn::Meta::NameValue(n) => match &n.value {
                                syn::Expr::Lit(l) => match &l.lit {
                                    syn::Lit::Str(s) => Some(dir.join(s.value())),
                                    _ => None,
                                },
                                _ => None,
                            },
                            _ => None,
                        }
                    } else {
                        None
                    }
                });
                let path = explicit.unwrap_or_else(|| {
                    let flat = dir.join(format!("{name}.rs"));
                    if flat.is_file() {
                        flat
                    } else {
                        dir.join(name).join("mod.rs")
                    }
                });
                if path.is_file() {
                    module_gates(&path, gated, out);
                }
            }
        }
    }
    let dir = if file
        .file_name()
        .is_some_and(|n| n == "lib.rs" || n == "main.rs" || n == "mod.rs")
    {
        file.parent().unwrap().to_path_buf()
    } else {
        file.parent().unwrap().join(file.file_stem().unwrap())
    };
    children(&tree.items, &dir, gated, out);
}
fn deferred_lines(source: &str) -> std::collections::BTreeSet<usize> {
    // The one lexer (`xtask::walk`): the marker is an actual `//` comment on a
    // line of its own, and the walk to its `pub fn` passes the blank (comment)
    // and attribute lines of the comment-blanked view.
    let lexed = xtask::walk::lex(source).expect("source-presence input must lex");
    let lines = lexed.without_comments().lines().collect::<Vec<_>>();
    let mut out = std::collections::BTreeSet::new();
    for comment in lexed.comments() {
        let own_line = comment.kind == xtask::walk::CommentKind::Plain
            && !comment.block
            && lines[comment.line - 1].trim().is_empty();
        if own_line
            && comment
                .text
                .trim_start()
                .to_lowercase()
                .strip_prefix("ap#11-deferred:")
                .is_some_and(|reason| reason.trim_start().starts_with("test"))
        {
            for (j, next) in lines.iter().enumerate().skip(comment.line) {
                let text = next.trim_start();
                if text.starts_with("pub fn ") || text.starts_with("pub async fn ") {
                    out.insert(j + 1);
                    break;
                }
                if text.is_empty() || text.starts_with("#[") {
                    continue;
                }
                break;
            }
        }
    }
    out
}
#[test]
fn public_test_carriers_are_absent_from_production() {
    let r = root();
    let mut gates = std::collections::BTreeMap::new();
    let mut sources = Vec::new();
    for entry in std::fs::read_dir(r.join("crates")).unwrap() {
        let src = entry.unwrap().path().join("src");
        for name in ["lib.rs", "main.rs"] {
            let p = src.join(name);
            if p.is_file() {
                module_gates(&p, false, &mut gates);
            }
        }
        sources.extend(files(&src));
    }
    let mut refs = std::collections::BTreeSet::new();
    let mut aliases = std::collections::BTreeMap::new();
    for path in &sources {
        let tree = syn::parse_file(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut scan = CarrierScan {
            gated: *gates.get(&path.canonicalize().unwrap()).unwrap_or(&false),
            ..Default::default()
        };
        scan.visit_file(&tree);
        refs.extend(scan.calls);
        aliases.extend(scan.aliases);
    }
    loop {
        let before = refs.len();
        for (alias, name) in &aliases {
            if refs.contains(alias) {
                refs.insert(name.clone());
            }
        }
        if refs.len() == before {
            break;
        }
    }
    let mut offenders = Vec::new();
    for path in &sources {
        let source = std::fs::read_to_string(path).unwrap();
        // Parsing is slow, and a carrier is known by one of these texts
        // (`test_carrier`, `deferred_lines`).
        if !["for_test", "test_support", "debug_", "hidden"]
            .iter()
            .any(|text| source.contains(text))
            && !source.to_lowercase().contains("ap#11-deferred:")
        {
            continue;
        }
        let tree = syn::parse_file(&source).unwrap();
        let mut scan = CarrierScan {
            gated: *gates.get(&path.canonicalize().unwrap()).unwrap_or(&false),
            references: Some(&refs),
            deferred: deferred_lines(&source),
            ..Default::default()
        };
        scan.visit_file(&tree);
        for name in scan.offenders {
            offenders.push(format!(
                "{}::{name}",
                path.strip_prefix(&r).unwrap().display()
            ));
        }
    }
    assert!(sources.len() > 100, "the arm scans every crate's source");
    assert!(
        offenders.is_empty(),
        "public test carriers: {}",
        offenders.join("\n")
    );
}
#[test]
fn carrier_census_honors_all_cfg_levels_and_real_callers() {
    assert_eq!(carriers("pub fn count_for_test() {}"), ["count_for_test"]);
    let tree = syn::parse_file("use m::pop as alias; macro_rules! m {()=>{alias(1);};}").unwrap();
    let mut refs = CarrierScan::default();
    refs.visit_file(&tree);
    assert!(refs.calls.contains("alias"));
    assert_eq!(refs.aliases.get("alias").map(String::as_str), Some("pop"));
    assert!(!refs.calls.contains("ghost"));
    assert_eq!(
        deferred_lines(
            "// AP#11-DEFERRED: test-support reader\n#[doc(hidden)]\npub fn snapshot() {}"
        ),
        [3].into_iter().collect()
    );
    assert_eq!(
        carriers("impl N { pub fn debug_lines(&self) {} }"),
        ["debug_lines"]
    );
    for source in [
        r#"#[cfg(any(test,feature="__test-support"))] pub fn count_for_test() {}"#,
        r#"#[cfg(test)] impl N { pub fn count_for_test(&self) {} }"#,
        r#"#[cfg(feature="__test-support")] mod m { pub fn count_for_test() {} }"#,
        r#"#![cfg(any(test,feature="__test-support"))] pub fn count_for_test() {}"#,
        r#"#[cfg(all(unix,any(test,feature="__test-support")))] pub fn count_for_test() {}"#,
    ] {
        assert!(carriers(source).is_empty(), "inherited gate: {source}");
    }
    assert_eq!(
        carriers(r#"#[cfg(any(unix,test))] pub fn count_for_test() {}"#),
        ["count_for_test"]
    );
    assert_eq!(
        carriers(r#"#[cfg_attr(test,allow(dead_code))] pub fn count_for_test() {}"#),
        ["count_for_test"]
    );
    assert!(
        carriers("fn f(){let _=\"pub fn count_for_test() {}\";} // pub fn debug_ghost() {}\n")
            .is_empty()
    );
    let source="#[doc(hidden)]\n/// Test-only fixture reader.\npub fn snapshot() {}\nfn live(){snapshot();}";
    let tree = syn::parse_file(source).unwrap();
    let mut refs = CarrierScan::default();
    refs.visit_file(&tree);
    let mut scan = CarrierScan {
        references: Some(&refs.calls),
        ..Default::default()
    };
    scan.visit_file(&tree);
    assert!(
        scan.offenders.is_empty(),
        "a measured production seam stays visible"
    );
    let empty = std::collections::BTreeSet::new();
    let mut scan = CarrierScan {
        references: Some(&empty),
        ..Default::default()
    };
    let tree =
        syn::parse_file("#[doc(hidden)]\n/// Test-only fixture reader.\npub fn snapshot() {}")
            .unwrap();
    scan.visit_file(&tree);
    assert_eq!(scan.offenders, ["snapshot"]);
    // The old four-carrier arm's writer is still recognized by its declaration,
    // now independent of the spelling and source filename.
    assert_eq!(
        carriers(
            "impl N { #[doc(hidden)]\n/// Test-only writer.\npub fn apply_step_up(&self) {} }"
        ),
        ["apply_step_up"]
    );
}

#[test]
fn syntax_controls_reject_aliases_and_ignore_comments_and_strings() {
    let d = doors(
        r#"use proptest::test_runner::TestRunner as Runner; fn f() { let r = Runner::new(c); rt.arena_mut().insert_dyn(w); }"#,
    );
    assert_eq!((d.runners, d.raw_insert), (1, 1));
    let d = doors(
        r#"fn f() { rt.insert_dyn_scoped(w); let _ = "TestRunner::new(c); rt.arena_mut().insert_dyn(w)"; } // TestRunner::new(c)"#,
    );
    assert_eq!((d.runners, d.raw_insert), (0, 0));
    assert_eq!(
        doors("fn control() { catch_unwind(|| rt.arena_mut().insert_dyn(w)); }").raw_insert,
        0
    );
    assert_eq!(
        carriers(
            "impl N { #[doc(hidden)]\n/// Test-only writer.\npub fn apply_step_up(&self) {} }"
        ),
        ["apply_step_up"]
    );
    assert!(carriers(
        r#"impl N { #[cfg(any(test, feature = "__test-support"))] pub fn apply_step_up(&self) {} }"#
    )
    .is_empty());
    assert_eq!(
        carriers(
            r#"impl N { #[cfg_attr(test, allow(dead_code))] #[doc(hidden)] #[doc = "Test-only writer."] pub fn apply_step_up(&self) {} }"#
        ),
        ["apply_step_up"]
    );
}
