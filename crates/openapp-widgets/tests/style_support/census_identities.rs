//! Shared source-derived identities; suite fixture data cannot select a subset.
#[path = "source_census.rs"]
pub(crate) mod source_census;
use std::collections::BTreeSet;
use std::sync::OnceLock;

fn graph() -> &'static source_census::CrateGraph {
    static GRAPH: OnceLock<source_census::CrateGraph> = OnceLock::new();
    GRAPH.get_or_init(|| {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs");
        let graph = source_census::CrateGraph::read(&root);
        assert!(
            graph.inventory.unresolved_producers.is_empty(),
            "unresolved census producers: {:?}",
            graph.inventory.unresolved_producers
        );
        graph
    })
}

pub(crate) fn styleable() -> BTreeSet<String> {
    graph().inventory.styleable.clone()
}

pub(crate) fn public_widgets() -> BTreeSet<String> {
    graph().public_widget_identities()
}

pub(crate) fn constructors() -> BTreeSet<String> {
    graph()
        .exports
        .iter()
        .filter(|name| {
            !name.contains("::")
                && name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        })
        .cloned()
        .collect()
}

pub(crate) fn reconcile_widgets(represented: impl IntoIterator<Item = &'static str>) {
    let represented = represented
        .into_iter()
        .map(|name| {
            match name {
                "ToastProbe" => "ToastQueue",
                other => other,
            }
            .to_owned()
        })
        .collect();
    let findings = source_census::reconcile_widget_identities(&public_widgets(), &represented);
    assert!(
        findings.is_empty(),
        "canonical widget fixture census: {findings:?}"
    );
}

/// Reject stale keyed metadata as well as source identities missing a factory.
pub(crate) fn reconcile_factory_match(source: &str, function: &str, expected: &BTreeSet<String>) {
    let file = syn::parse_file(source).expect("parse census fixture owner");
    let item = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Fn(f) if f.sig.ident == function => Some(f),
            _ => None,
        })
        .expect("keyed fixture factory");
    let Some(syn::Stmt::Expr(syn::Expr::Match(cases), None)) = item.block.stmts.last() else {
        panic!("{function}: expected exhaustive keyed metadata match");
    };
    let keys: BTreeSet<_> = cases
        .arms
        .iter()
        .filter_map(|arm| match &arm.pat {
            syn::Pat::Lit(expr) => match &expr.lit {
                syn::Lit::Str(s) => Some(s.value()),
                _ => panic!("non-string fixture identity"),
            },
            syn::Pat::Wild(_) => None,
            _ => panic!("{function}: unsupported keyed metadata pattern"),
        })
        .collect();
    let findings = source_census::reconcile(expected, &keys);
    assert!(findings.is_empty(), "{function}: {findings:?}");
}

/// Partial suite-specific overrides may omit canonical variants, but may not
/// name removed variants or repeat an identity. No stale fallback is silent.
pub(crate) fn fixture_override_findings(
    source: &str,
    function: &str,
    live: &BTreeSet<String>,
) -> Vec<String> {
    let file = syn::parse_file(source).expect("parse suite overrides");
    let function = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Fn(f) if f.sig.ident == function => Some(f),
            _ => None,
        })
        .expect("actual keyed override factory");
    let Some(syn::Stmt::Expr(syn::Expr::Match(cases), None)) = function.block.stmts.last() else {
        panic!("override factory must end in its keyed match");
    };
    let mut keys = BTreeSet::new();
    let mut errors = Vec::new();
    for arm in &cases.arms {
        let key = match &arm.pat {
            syn::Pat::Lit(literal) => match &literal.lit {
                syn::Lit::Str(name) => name.value(),
                _ => panic!("non-string override key"),
            },
            syn::Pat::Wild(_) => continue,
            _ => panic!("unsupported override key pattern"),
        };
        if !keys.insert(key.clone()) {
            errors.push(format!("duplicate override key: {key}"));
        }
        if !live.contains(&key) {
            errors.push(format!("stale override key: {key}"));
        }
    }
    if live.is_empty() {
        errors.push("canonical variant population is empty".into());
    }
    errors
}
pub(crate) fn assert_live_fixture_overrides(
    source: &str,
    function: &str,
    live: impl IntoIterator<Item = &'static str>,
) {
    let live = live.into_iter().map(str::to_owned).collect();
    let errors = fixture_override_findings(source, function, &live);
    assert!(errors.is_empty(), "{function}: {errors:?}");
}
