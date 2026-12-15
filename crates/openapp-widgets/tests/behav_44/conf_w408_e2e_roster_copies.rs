//! w4-08 proposed shared-census route. Population must be returned by the
//! roster, observed by the runner, and consumed by an actual verdict test.
//! These source anchors are provisional until the coordinator rules topology.
#![forbid(unsafe_code)]

use proc_macro2::{TokenStream, TokenTree};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};
use syn::visit::{self, Visit};

fn literal_cases(tokens: TokenStream, out: &mut BTreeSet<String>) {
    let tokens: Vec<_> = tokens.into_iter().collect();
    for (i, token) in tokens.iter().enumerate() {
        if let TokenTree::Ident(id) = token {
            if id == "case"
                && matches!(tokens.get(i + 1), Some(TokenTree::Punct(p)) if p.as_char() == '!')
            {
                if let Some(TokenTree::Group(args)) = tokens.get(i + 2) {
                    if let Some(TokenTree::Literal(value)) = args.stream().into_iter().next() {
                        if let Ok(name) = syn::parse_str::<syn::LitStr>(&value.to_string()) {
                            out.insert(name.value());
                        }
                    }
                }
            }
            if id == "name"
                && matches!(tokens.get(i + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
            {
                if let Some(TokenTree::Literal(value)) = tokens.get(i + 2) {
                    if let Ok(name) = syn::parse_str::<syn::LitStr>(&value.to_string()) {
                        out.insert(name.value());
                    }
                }
            }
        }
        if let TokenTree::Group(group) = token {
            literal_cases(group.stream(), out);
        }
    }
}
fn cases(source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    literal_cases(source.parse().expect("valid Rust tokens"), &mut names);
    names
}
/// Only the population constructor and its reachable local helpers own the
/// suite roster. A sabotage Case inside an independent test is not a roster.
fn reachable_population_cases(file: &syn::File, entry: &str) -> BTreeSet<String> {
    struct Literals(BTreeSet<String>);
    impl<'ast> Visit<'ast> for Literals {
        fn visit_expr_struct(&mut self, node: &'ast syn::ExprStruct) {
            for field in &node.fields {
                if matches!(&field.member,syn::Member::Named(name) if name=="name") {
                    if let syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(value),
                        ..
                    }) = &field.expr
                    {
                        self.0.insert(value.value());
                    }
                }
            }
            visit::visit_expr_struct(self, node);
        }
        fn visit_macro(&mut self, node: &'ast syn::Macro) {
            if node
                .path
                .segments
                .last()
                .is_some_and(|segment| segment.ident == "case")
            {
                if let Some(TokenTree::Literal(value)) = node.tokens.clone().into_iter().next() {
                    if let Ok(value) = syn::parse_str::<syn::LitStr>(&value.to_string()) {
                        self.0.insert(value.value());
                    }
                }
            }
            literal_cases(node.tokens.clone(), &mut self.0);
        }
    }
    struct Calls(BTreeSet<String>);
    impl<'ast> Visit<'ast> for Calls {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let syn::Expr::Path(path) = call.func.as_ref() {
                let segments = path
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect::<Vec<_>>();
                if segments.len() == 1 || (segments.len() == 2 && segments[0] == "self") {
                    self.0.insert(segments.last().unwrap().clone());
                }
            }
            visit::visit_expr_call(self, call);
        }
    }
    let functions = file
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Fn(f) => Some((f.sig.ident.to_string(), f)),
            _ => None,
        })
        .collect::<BTreeMap<_, _>>();
    let mut pending = vec![entry.to_owned()];
    let mut seen = BTreeSet::new();
    let mut result = BTreeSet::new();
    while let Some(name) = pending.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        if let Some(function) = functions.get(&name) {
            let mut literals = Literals(BTreeSet::new());
            literals.visit_block(&function.block);
            result.extend(literals.0);
            let mut calls = Calls(BTreeSet::new());
            calls.visit_block(&function.block);
            pending.extend(calls.0);
        }
    }
    result
}
fn peel(expr: &syn::Expr) -> &syn::Expr {
    match expr {
        syn::Expr::Paren(inner) => peel(&inner.expr),
        syn::Expr::Group(inner) => peel(&inner.expr),
        syn::Expr::Reference(inner) => peel(&inner.expr),
        _ => expr,
    }
}
fn calls(expr: &syn::Expr, name: &str) -> bool {
    matches!(peel(expr), syn::Expr::Call(call)
        if matches!(call.func.as_ref(), syn::Expr::Path(path) if path.path.is_ident(name)))
}
fn shared_population(expr: &syn::Expr, bindings: &BTreeMap<String, bool>) -> bool {
    match peel(expr) {
        syn::Expr::Call(call) => {
            let syn::Expr::Path(path) = call.func.as_ref() else {
                return false;
            };
            let mut parts: Vec<_> = path
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if parts.first().is_some_and(|p| p == "crate") {
                parts.remove(0);
            }
            // Existing production census doors, not any call into style_support.
            parts == ["style_support", "roster", "roster"]
                || parts == ["styleable_roster", "roster"]
                || parts == ["style_support", "census", "geometry"]
                || parts == ["style_support", "census", "theme"]
                || parts == ["style_support", "census", "slots"]
        }
        syn::Expr::Path(path) if path.path.segments.len() == 1 => bindings
            .get(&path.path.segments[0].ident.to_string())
            .copied()
            .unwrap_or(false),
        syn::Expr::MethodCall(call) => {
            // These adapters preserve population. filter/take/skip/clear etc.
            // cannot silently narrow a suite claiming source completeness.
            matches!(
                call.method.to_string().as_str(),
                "iter" | "into_iter" | "map" | "collect" | "cloned" | "copied"
            ) && shared_population(&call.receiver, bindings)
        }
        _ => false,
    }
}
/// Additional validation may borrow the population; it may not consume,
/// mutate or replace it. This is structural, not a helper-name exception.
fn observes_without_consuming(expr: &syn::Expr, bindings: &BTreeMap<String, bool>) -> bool {
    fn mentions(expr: &syn::Expr, names: &BTreeMap<String, bool>) -> bool {
        let mut paths = Paths::default();
        paths.visit_expr(expr);
        paths.0.iter().any(|name| names.get(name) == Some(&true))
    }
    fn borrowed(expr: &syn::Expr, names: &BTreeMap<String, bool>) -> bool {
        if !mentions(expr, names) {
            return true;
        }
        match expr {
            syn::Expr::Reference(reference) if reference.mutability.is_none() => {
                match peel(&reference.expr) {
                    syn::Expr::Path(path) => path
                        .path
                        .get_ident()
                        .is_some_and(|name| names.get(&name.to_string()) == Some(&true)),
                    _ => false,
                }
            }
            syn::Expr::MethodCall(call) if call.method == "iter" && call.args.is_empty() => {
                matches!(peel(&call.receiver),syn::Expr::Path(path) if path.path.get_ident().is_some_and(|name|names.get(&name.to_string())==Some(&true)))
            }
            syn::Expr::MethodCall(call)
                if matches!(
                    call.method.to_string().as_str(),
                    "map" | "cloned" | "copied"
                ) =>
            {
                borrowed(&call.receiver, names) && call.args.iter().all(|arg| !mentions(arg, names))
            }
            _ => false,
        }
    }
    matches!(peel(expr),syn::Expr::Call(call) if call.args.iter().all(|arg|borrowed(arg,bindings)))
}
fn roster_returns_population(block: &syn::Block) -> bool {
    let mut bindings = BTreeMap::new();
    for (index, statement) in block.stmts.iter().enumerate() {
        match statement {
            syn::Stmt::Local(local) => {
                let syn::Pat::Ident(name) = &local.pat else {
                    return false;
                };
                let Some(init) = &local.init else {
                    return false;
                };
                if init.diverge.is_some() {
                    return false;
                }
                let shared = shared_population(&init.expr, &bindings);
                // Binding an unrelated result must not hide a side-effecting
                // drain/split/replace of the previously proven population.
                if !shared {
                    let mut paths = Paths::default();
                    paths.visit_expr(&init.expr);
                    if paths.0.iter().any(|name| bindings.get(name) == Some(&true)) {
                        return false;
                    }
                }
                bindings.insert(name.ident.to_string(), shared);
            }
            syn::Stmt::Expr(expr, _) if matches!(expr, syn::Expr::Return(_)) => {
                let syn::Expr::Return(ret) = expr else {
                    unreachable!()
                };
                return index + 1 == block.stmts.len()
                    && ret
                        .expr
                        .as_ref()
                        .is_some_and(|e| shared_population(e, &bindings));
            }
            syn::Stmt::Expr(expr, None) if index + 1 == block.stmts.len() => {
                return shared_population(expr, &bindings);
            }
            syn::Stmt::Expr(expr, Some(_)) if observes_without_consuming(expr, &bindings) => {}
            _ => return false, // mutation or an unsupported population effect is not a returned population
        }
    }
    false
}
fn tail(block: &syn::Block) -> Option<&syn::Expr> {
    match block.stmts.last()? {
        syn::Stmt::Expr(syn::Expr::Return(ret), _) => ret.expr.as_deref(),
        syn::Stmt::Expr(expr, None) => Some(expr),
        _ => None,
    }
}
fn local_population(expr: &syn::Expr) -> bool {
    if calls(expr, "roster") {
        return true;
    }
    match peel(expr) {
        syn::Expr::MethodCall(call) => {
            matches!(
                call.method.to_string().as_str(),
                "iter" | "into_iter" | "cloned" | "copied"
            ) && local_population(&call.receiver)
        }
        _ => false,
    }
}
struct ProbeCall<'a> {
    probe: &'a str,
    parameter: &'a str,
    found: bool,
}
impl<'ast> Visit<'ast> for ProbeCall<'_> {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if matches!(call.func.as_ref(), syn::Expr::Path(path) if path.path.is_ident(self.probe)) {
            self.found |= call.args.iter().any(|arg| {
                matches!(peel(arg), syn::Expr::Path(path) if path.path.is_ident(self.parameter))
            });
        }
        visit::visit_expr_call(self, call);
    }
}
fn returned_observations(expr: &syn::Expr, probe: &str) -> bool {
    match peel(expr) {
        syn::Expr::Block(block) => {
            tail(&block.block).is_some_and(|e| returned_observations(e, probe))
        }
        syn::Expr::Call(call)
            if matches!(call.func.as_ref(), syn::Expr::Path(path)
            if path.path.segments.last().is_some_and(|s| s.ident == "on_main")) =>
        {
            call.args.iter().any(
                |arg| matches!(arg, syn::Expr::Closure(c) if returned_observations(&c.body, probe)),
            )
        }
        syn::Expr::MethodCall(collect) if collect.method == "collect" => {
            let syn::Expr::MethodCall(map) = peel(&collect.receiver) else {
                return false;
            };
            if map.method != "map" || !local_population(&map.receiver) {
                return false;
            }
            let Some(syn::Expr::Closure(closure)) = map.args.first() else {
                return false;
            };
            let Some(syn::Pat::Ident(parameter)) = closure.inputs.first() else {
                return false;
            };
            let parameter = parameter.ident.to_string();
            let mut reader = ProbeCall {
                probe,
                parameter: &parameter,
                found: false,
            };
            reader.visit_expr(&closure.body);
            reader.found
        }
        _ => false,
    }
}
#[derive(Default)]
struct Paths(BTreeSet<String>);
impl<'ast> Visit<'ast> for Paths {
    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        if let Some(name) = path.path.get_ident() {
            self.0.insert(name.to_string());
        }
        visit::visit_expr_path(self, path);
    }
}
struct VerdictUse {
    bindings: BTreeSet<String>,
    found: bool,
}
impl<'ast> Visit<'ast> for VerdictUse {
    fn visit_expr_for_loop(&mut self, node: &'ast syn::ExprForLoop) {
        let mut names = Paths::default();
        names.visit_expr(&node.expr);
        self.found |= !names.0.is_disjoint(&self.bindings);
        visit::visit_expr_for_loop(self, node);
    }
}
fn verdict_consumes_runner(verdict: &syn::ItemFn, runner: &str) -> bool {
    if !verdict
        .attrs
        .iter()
        .any(|attr| attr.path().is_ident("test"))
    {
        return false;
    }
    let bindings = verdict
        .block
        .stmts
        .iter()
        .filter_map(|stmt| {
            let syn::Stmt::Local(local) = stmt else {
                return None;
            };
            let syn::Pat::Ident(name) = &local.pat else {
                return None;
            };
            let init = local.init.as_ref()?;
            calls(&init.expr, runner).then(|| name.ident.to_string())
        })
        .collect();
    let mut uses = VerdictUse {
        bindings,
        found: false,
    };
    uses.visit_block(&verdict.block);
    uses.found
}
fn function<'a>(file: &'a syn::File, name: &str) -> Result<&'a syn::ItemFn, String> {
    let found: Vec<_> = file
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Fn(f) if f.sig.ident == name => Some(f),
            _ => None,
        })
        .collect();
    if found.len() != 1 {
        return Err(format!(
            "expected exactly one {name} source anchor, found {}; re-point on a move",
            found.len()
        ));
    }
    Ok(found[0])
}
struct Route<'a> {
    runner: &'a str,
    probe: &'a str,
    verdict: &'a str,
}
fn problem(source: &str, route: Route<'_>) -> Option<String> {
    let parsed = syn::parse_file(source).expect("valid e2e Rust");
    let local = reachable_population_cases(&parsed, "roster");
    if !local.is_empty() {
        return Some(format!("maintains private widget literals: {local:?}"));
    }
    let roster = match function(&parsed, "roster") {
        Ok(f) => f,
        Err(e) => return Some(e),
    };
    if !roster_returns_population(&roster.block) {
        return Some("roster does not return the shared population (empty, discarded, unrelated or narrowed source)".into());
    }
    let runner = match function(&parsed, route.runner) {
        Ok(f) => f,
        Err(e) => return Some(e),
    };
    if !tail(&runner.block).is_some_and(|e| returned_observations(e, route.probe)) {
        return Some(format!(
            "{} does not return observations of roster cases through {}",
            route.runner, route.probe
        ));
    }
    let verdict = match function(&parsed, route.verdict) {
        Ok(f) => f,
        Err(e) => return Some(e),
    };
    if !verdict_consumes_runner(verdict, route.runner) {
        return Some(format!(
            "#[test] {} does not consume the {} findings",
            route.verdict, route.runner
        ));
    }
    None
}
#[test]
fn e2e_sweeps_do_not_maintain_private_widget_censuses() {
    let tests = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests");
    for (file, minimum) in [
        ("style_support/roster.rs", 50),
        ("style_support/styleable_fixtures.rs", 20),
    ] {
        let canonical = fs::read_to_string(tests.join(file)).expect("shared census");
        assert!(
            cases(&canonical).len() > minimum,
            "shared census {file} must be populated"
        );
    }
    let mut offenders = Vec::new();
    for (file, route) in [
        (
            "e2e_1/e2e_geometry_paint_coherence.rs",
            Route {
                runner: "probe_all",
                probe: "probe",
                verdict: "ink_bounds_and_hit_test_agree_before_and_after_resize",
            },
        ),
        (
            "e2e_2/e2e_theme_scope_reaches_paint.rs",
            Route {
                runner: "probe_all",
                probe: "probe",
                verdict: "scoped_brand_reaches_every_role_consuming_widget",
            },
        ),
        (
            "e2e_1/e2e_styleable_slots_reach_paint.rs",
            Route {
                runner: "drive_all",
                probe: "drive",
                verdict: "every_styleable_slot_reaches_the_pixels_under_real_input",
            },
        ),
    ] {
        let source = fs::read_to_string(tests.join(file)).expect("read live e2e suite");
        if let Some(why) = problem(&source, route) {
            offenders.push(format!("{file}: {why}"));
        }
    }
    assert!(
        offenders.is_empty(),
        "ungated independent e2e populations:\n{}",
        offenders.join("\n")
    );
}

const GOOD: &str = r#"
fn roster() -> Vec<Case> { crate::style_support::roster::roster() }
fn probe_all() -> Vec<Finding> { on_main(|| { install(); roster().iter().map(|c| probe(c)).collect() }) }
#[test] fn verdict() { let all = probe_all(); for finding in &all { assert!(finding.ok); } }
"#;
fn control_problem(source: &str) -> Option<String> {
    problem(
        source,
        Route {
            runner: "probe_all",
            probe: "probe",
            verdict: "verdict",
        },
    )
}
#[test]
fn census_detector_sees_both_case_shapes_and_ignores_comments() {
    let source =
        "fn roster() { vec![case!(\"Button\", build()), Case { name: \"Slider\", build: f }]; }
        // case!(\"Ghost\", g())\n";
    assert_eq!(
        cases(source),
        BTreeSet::from(["Button".into(), "Slider".into()])
    );
    assert!(control_problem(source).is_some());
    assert!(control_problem(GOOD).is_none());
}
#[test]
fn vacant_unrelated_discarded_and_narrowed_populations_are_rejected() {
    for replacement in [
        "Vec::new()",
        "crate::style_support::scan::production_lines(\"\")",
        "crate::style_support::roster::roster(); Vec::new()",
        "let cases = crate::style_support::roster::roster(); cases.clear(); cases",
        "crate::style_support::roster::roster().into_iter().take(0).collect()",
        "crate::style_support::roster::roster().into_iter().filter(|_| false).collect()",
    ] {
        let source = GOOD.replacen("crate::style_support::roster::roster()", replacement, 1);
        assert!(
            control_problem(&source).is_some(),
            "false green for {replacement}"
        );
    }
    let alias = GOOD.replacen(
        "crate::style_support::roster::roster()",
        "let cases = crate::style_support::roster::roster(); cases",
        1,
    );
    assert!(control_problem(&alias).is_none());
}
#[test]
fn dead_helpers_and_unconsumed_population_or_findings_are_rejected() {
    let empty = GOOD.replacen("crate::style_support::roster::roster()", "Vec::new()", 1);
    let dead = format!("{empty}\nfn unused() {{ crate::style_support::roster::roster(); }}");
    assert!(control_problem(&dead).is_some());
    assert!(control_problem(&GOOD.replace("map(|c| probe(c))", "map(|c| unrelated(c))")).is_some());
    assert!(
        control_problem(&GOOD.replace("roster().iter()", "Vec::<Case>::new().iter()")).is_some()
    );
    assert!(control_problem(&GOOD.replace(
        "let all = probe_all();",
        "probe_all(); let all = Vec::new();"
    ))
    .is_some());
    assert!(control_problem(&GOOD.replace("#[test]", "")).is_some());
    assert!(control_problem(&GOOD.replace("fn roster()", "fn abandoned_roster()")).is_some());
}

#[test]
fn census_geometry_and_theme_adapters_return_the_entire_canonical_population() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source = fs::read_to_string(root.join("tests/style_support/census.rs"))
        .expect("shared census adapters");
    let file = syn::parse_file(&source).expect("parse shared adapters");
    for name in ["geometry", "theme"] {
        let function = file
            .items
            .iter()
            .find_map(|item| match item {
                syn::Item::Fn(f) if f.sig.ident == name => Some(f),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing typed adapter {name}"));
        // Resolve the module-relative canonical door for the same bounded
        // returned-population check used by the consumer witness.
        let normalized = source.replace(
            "super::roster::roster()",
            "crate::style_support::roster::roster()",
        );
        let normalized = syn::parse_file(&normalized).unwrap();
        let normalized_function = normalized
            .items
            .iter()
            .find_map(|item| match item {
                syn::Item::Fn(f) if f.sig.ident == function.sig.ident => Some(f),
                _ => None,
            })
            .unwrap();
        assert!(
            roster_returns_population(&normalized_function.block),
            "{name} discarded or narrowed canonical cases"
        );
    }
}

#[test]
fn population_literals_follow_reachable_helpers_not_independent_sabotage_tests() {
    let controls=format!("{GOOD}\n#[test] fn negative() {{ let case=Case {{ name: \"independent-control\", build: f }}; }}");
    assert!(control_problem(&controls).is_none());
    let hidden = GOOD.replacen("crate::style_support::roster::roster()", "helper()", 1)
        + "\nfn helper()->Vec<Case>{vec![Case{name:\"hidden-private-population\",build:f}]}";
    let parsed = syn::parse_file(&hidden).unwrap();
    assert_eq!(
        reachable_population_cases(&parsed, "roster"),
        BTreeSet::from(["hidden-private-population".into()])
    );
    assert!(control_problem(&hidden).is_some());
}
#[test]
fn bound_population_allows_read_only_checks_but_rejects_moves_mutation_and_macro_escape() {
    let borrowing=GOOD.replacen("crate::style_support::roster::roster()","let cases=crate::style_support::roster::roster(); observe(cases.iter().map(|case|case.name)); cases",1);
    assert!(control_problem(&borrowing).is_none());
    for call in [
        "mutate(&mut cases)",
        "consume(cases)",
        "cases.clear()",
        "mutate!(cases)",
    ] {
        let source = GOOD.replacen(
            "crate::style_support::roster::roster()",
            &format!("let mut cases=crate::style_support::roster::roster(); {call}; cases"),
            1,
        );
        assert!(
            control_problem(&source).is_some(),
            "population escape accepted: {call}"
        );
    }
}

#[test]
fn side_effecting_population_initializers_do_not_hide_behind_an_unused_binding() {
    for mutation in [
        "let drained=cases.drain(..); drop(drained);",
        "let tail=cases.split_off(1);",
        "let other=replace(&mut cases,Vec::new());",
    ] {
        let source = GOOD.replacen(
            "crate::style_support::roster::roster()",
            &format!("let mut cases=crate::style_support::roster::roster(); {mutation} cases"),
            1,
        );
        assert!(
            control_problem(&source).is_some(),
            "mutating initializer accepted: {mutation}"
        );
    }
}
