//! RDA-14 RED-first public query ownership. Register only at that stage.
#![forbid(unsafe_code)]
use super::rda_wave_b_7a_page_stack::{calls, source};
use std::collections::BTreeSet;
const DOORS: [&str; 7] = [
    "page_count",
    "page_rect",
    "block_rects",
    "current_page",
    "visible_page_range",
    "scroll_to_page",
    "with_page_layout",
];
fn public_doors(text: &str, owner: &str) -> BTreeSet<String> {
    syn::parse_file(text)
        .unwrap()
        .items
        .into_iter()
        .filter_map(|item| {
            let syn::Item::Impl(item) = item else {
                return None;
            };
            if item.trait_.is_some() {
                return None;
            }
            let syn::Type::Path(ty) = *item.self_ty else {
                return None;
            };
            if ty.path.segments.last()?.ident != owner {
                return None;
            }
            Some(
                item.items
                    .into_iter()
                    .filter_map(|item| {
                        let syn::ImplItem::Fn(item) = item else {
                            return None;
                        };
                        let name = item.sig.ident.to_string();
                        (matches!(item.vis, syn::Visibility::Public(_))
                            && DOORS.contains(&name.as_str()))
                        .then_some(name)
                    })
                    .collect::<BTreeSet<_>>(),
            )
        })
        .flatten()
        .collect()
}
#[test]
fn the_widget_has_no_second_public_paged_query_surface() {
    let mut actual = BTreeSet::new();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![root.join("src/rich_doc_area.rs")];
    let mut pending = vec![root.join("src/rich_doc_area")];
    while let Some(directory) = pending.pop() {
        for item in std::fs::read_dir(directory).unwrap() {
            let path = item.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    for file in files {
        actual.extend(public_doors(
            &std::fs::read_to_string(file).unwrap(),
            "RichDocArea",
        ));
    }
    assert!(
        actual.is_empty(),
        "retire actual public widget declarations; surviving duplicates: {actual:?}"
    );
}
// Current preedit queries admit one immutable publication before projecting
// the same DocQueryCore. Follow that lexical adapter and the actual closure's
// core receiver, rather than requiring query_core to appear in every door.
fn core_delegation(handle: &str, adapters: &str, method: &str) -> bool {
    use syn::visit::Visit;
    fn path_is(expression: &syn::Expr, name: &str) -> bool {
        matches!(expression, syn::Expr::Path(path) if path.path.is_ident(name))
    }
    fn result_calls_core(expression: &syn::Expr, core: &str, method: &str) -> bool {
        match expression {
            syn::Expr::MethodCall(call) => call.method == method && path_is(&call.receiver, core),
            syn::Expr::Call(call)
                if matches!(&*call.func,syn::Expr::Path(path)if path.path.is_ident("Some"))
                    && call.args.len() == 1 =>
            {
                result_calls_core(&call.args[0], core, method)
            }
            _ => false,
        }
    }
    struct Delegation<'a> {
        method: &'a str,
        helper: &'a str,
        found: bool,
    }
    impl<'ast> Visit<'ast> for Delegation<'_> {
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            if call.method == self.helper && path_is(&call.receiver, "self") && call.args.len() == 1
            {
                if let syn::Expr::Closure(closure) = &call.args[0] {
                    if closure.inputs.len() == 1 {
                        if let syn::Pat::Ident(core) = &closure.inputs[0] {
                            self.found |= result_calls_core(
                                &closure.body,
                                &core.ident.to_string(),
                                self.method,
                            );
                        }
                    }
                }
            }
            syn::visit::visit_expr_method_call(self, call);
        }
    }
    if method == "scroll_to_page" {
        let called = calls(handle, "RichDocAreaHandle", method);
        return called.contains("query_core") && called.contains(method);
    }
    let helper = if method == "block_rects" {
        "with_geometry_query"
    } else {
        "with_page_query"
    };
    let mut detector = Delegation {
        method,
        helper,
        found: false,
    };
    for item in syn::parse_file(handle).unwrap().items {
        let syn::Item::Impl(item) = item else {
            continue;
        };
        if item.trait_.is_some() {
            continue;
        }
        let syn::Type::Path(owner) = *item.self_ty else {
            continue;
        };
        if owner
            .path
            .segments
            .last()
            .is_none_or(|part| part.ident != "RichDocAreaHandle")
        {
            continue;
        }
        for item in item.items {
            if let syn::ImplItem::Fn(function) = item {
                if function.sig.ident == method {
                    detector.visit_block(&function.block);
                }
            }
        }
    }
    let geometry = calls(adapters, "RichDocAreaHandle", "with_geometry_query");
    let page = calls(adapters, "RichDocAreaHandle", "with_page_query");
    detector.found
        && geometry.contains("query_core")
        && geometry.contains("with_preedit_publication")
        && geometry.contains("view_tx_for_preedit")
        && (helper != "with_page_query"
            || (page.contains("query_core") && page.contains("with_geometry_query")))
}
#[test]
fn every_existing_handle_door_keeps_its_shared_core_delegation() {
    let handle = source("src/rich_doc_area/handle.rs");
    assert_eq!(
        public_doors(&handle, "RichDocAreaHandle"),
        DOORS.into_iter().map(str::to_owned).collect()
    );
    let adapters = source("src/rich_doc_area/preedit_resources.rs");
    for method in DOORS {
        assert!(core_delegation(&handle, &adapters, method),
            "{method} must invoke the same shared core through its actual current-publication adapter");
    }
}
#[test]
fn public_surface_detector_preserves_owner_visibility_and_lexical_controls() {
    let text = "// impl RichDocArea {pub fn page_count(){}}\nfn f(){let _=\"pub fn page_rect()\";} impl Other{pub fn page_count(){}} impl RichDocArea{fn page_count(){} pub(crate) fn page_rect(){} pub fn unrelated(){}}";
    assert!(public_doors(text, "RichDocArea").is_empty());
    assert_eq!(
        public_doors("impl RichDocArea{pub fn page_count(){}}", "RichDocArea"),
        ["page_count".into()].into()
    );
    assert_eq!(
        public_doors("impl Other{pub fn page_count(){}}", "Other"),
        ["page_count".into()].into()
    );
    assert!(public_doors("impl Other{pub fn page_count(){}}", "RichDocArea").is_empty());
}

#[test]
fn core_delegation_requires_the_actual_owner_receiver_method_and_admission_chain() {
    let adapters = "impl RichDocAreaHandle { fn with_page_query(&self) { self.query_core(); self.with_geometry_query(); } fn with_geometry_query(&self) { self.query_core(); self.with_preedit_publication(); self.view_tx_for_preedit(); } }";
    let handle = "impl RichDocAreaHandle { pub fn page_count(&self) { self.with_page_query(|core|core.page_count()); } }";
    assert!(core_delegation(handle, adapters, "page_count"));
    for invalid in [
        handle.replace("impl RichDocAreaHandle", "impl Other"),
        handle.replace("core.page_count()", "other.page_count()"),
        handle.replace("core.page_count()", "core.page_rect()"),
        handle.replace("self.with_page_query", "other.with_page_query"),
        handle.replace("self.with_page_query", "self.with_geometry_query"),
    ] {
        assert!(!core_delegation(&invalid, adapters, "page_count"));
    }
    for missing in [
        "query_core",
        "with_preedit_publication",
        "view_tx_for_preedit",
        "with_geometry_query",
    ] {
        assert!(!core_delegation(
            handle,
            &adapters.replace(missing, "unrelated"),
            "page_count"
        ));
    }
    let blocks = "impl RichDocAreaHandle { pub fn block_rects(&self) { self.with_geometry_query(|current|Some(current.block_rects(block))).unwrap_or_default(); } }";
    assert!(core_delegation(blocks, adapters, "block_rects"));
}
