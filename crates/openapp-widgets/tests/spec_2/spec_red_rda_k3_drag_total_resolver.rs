//! **Card K3 — AP#15 source-presence RED witness: the selection-drag arm must
//! route through a TOTAL resolver, never the silently-skipping `caret_at_point`.**
//!
//! The behavioral freeze this card fixes is currently UNREACHABLE through the
//! public model — `caret_at_point` is total for a painted widget (continuous
//! `block_at_y` clamps, paged `PagedGeometry::resolve` clamps, the ≥1-paragraph
//! model invariant + the ≥1-page pagination floor keep both non-empty). So the
//! defect is a LATENT FOOTGUN, not an observable divergence: the drag arm's
//! `if let Some(point) = caret_at_point(pos)` write-skip *would* freeze the
//! selection the moment that emergent, non-local totality ceased to hold (a new
//! presentation mode, an empty page list). A behavioral RED cannot be authored
//! for an unreachable branch, so — per the house AP#15 idiom — this pins the
//! ROOT-CAUSE structure via source presence: the drag arm routes through a
//! total `drag_placed_at`, backed by the bounds-clamp + document-edge fallback.
//!
//! FAILS on disk at HEAD (the resolver + routing are absent); GREENS when K3
//! lands. The companion behavioral file
//! `rda_k3_drag_clamp_never_freezes.rs` pins the user-visible clamp behavior on
//! the real production path (and exercises the fallback via a test seam).
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken it.

#![forbid(unsafe_code)]

/// Read a file under this crate's manifest dir.
use crate::rda_source;
fn read_crate_source(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    rda_source::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// Drop whole-line `//` comments (so a signature quoted in a doc-comment cannot
/// false-green the scan), then collapse all runs of whitespace to one space.
fn code_only_ws(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

const RDA: &str = "src/rich_doc_area.rs";

#[test]
fn drag_arm_routes_through_a_total_resolver() {
    let code = code_only_ws(&read_crate_source(RDA));

    // Precondition: the resolver `caret_at_point` this card wraps still exists.
    assert!(
        squash(&code).contains(&squash(
            "fn caret_at_point(&self, pos: Point<Committed>) -> Option<DocCaret>"
        )),
        "precondition: caret_at_point(&self, pos) -> Option<DocCaret> should exist"
    );

    // (1) The total drag resolver exists with the spec'd signature.
    assert!(
        squash(&code).contains(&squash(
            "fn drag_placed_at(&self, pos: Point<Committed>) -> Option<Placed<DocCaret>>"
        )),
        "K3: the total selection-drag resolver \
         `fn drag_placed_at(&self, pos: Point<Committed>) -> Option<Placed<DocCaret>>` must exist \
         (greens when K3 lands)"
    );

    // The enum-owned body gesture routes through the same shared extension.
    // Inspect real RichDocArea method bodies, not another owner or comments.
    assert!(total_drag_route(&read_crate_source(RDA)));
    // (2) The dragging MouseMove arm ROUTES through it — not the bare
    //     `caret_at_point(*pos)` write-skip that freezes on None.
    assert!(
        total_drag_route(&read_crate_source(RDA)),
        "K3: the selection-drag MouseMove arm must resolve via \
         `self.drag_placed_at(point)` (greens when K3 lands)"
    );

    // (3) The document-edge last-resort fallback exists (totality by
    //     construction even for an empty / degenerate layout).
    assert!(
        squash(&code).contains(&squash("fn doc_edge_caret_by_y(&self, pos: Point<Committed>, bounds: Rect<Committed>) -> DocCaret")),
        "K3: the document-edge fallback \
         `fn doc_edge_caret_by_y(&self, pos: Point<Committed>, bounds: Rect<Committed>) -> DocCaret` \
         must exist (greens when K3 lands)"
    );

    // (4) The bounds-clamp re-resolve step exists.
    assert!(
        squash(&code).contains(&squash("fn clamp_point_into_content(pos: Point<Committed>, bounds: Rect<Committed>) -> Point<Committed>")),
        "K3: the content-bounds clamp \
         `fn clamp_point_into_content(pos: Point<Committed>, bounds: Rect<Committed>) -> Point<Committed>` \
         must exist (greens when K3 lands)"
    );
}

#[test]
fn typed_drag_resolver_signatures_reject_wrong_space_removal_and_comment_only() {
    for signature in [
        "fn caret_at_point(&self, pos: Point<Committed>) -> Option<DocCaret>",
        "fn drag_placed_at(&self, pos: Point<Committed>) -> Option<Placed<DocCaret>>",
        "fn doc_edge_caret_by_y(&self, pos: Point<Committed>, bounds: Rect<Committed>) -> DocCaret",
        "fn clamp_point_into_content(pos: Point<Committed>, bounds: Rect<Committed>) -> Point<Committed>",
    ] {
        assert!(code_only_ws(signature).contains(signature));
        assert!(!code_only_ws(&signature.replace("Committed", "Window")).contains(signature));
        assert!(!code_only_ws(&signature.replace("Committed", "Local")).contains(signature));
        assert!(!code_only_ws(&format!("// {signature}")).contains(signature));
        assert!(!code_only_ws("").contains(signature));
    }
    let routed = "self.drag_placed_at(point)";
    assert!(!code_only_ws("self.caret_at_point(*pos)").contains(routed));
}

// The root source reader follows actual declared modules, including gestures.
fn method_body(source: &str, method: &str) -> Option<syn::Block> {
    syn::parse_file(source)
        .unwrap()
        .items
        .into_iter()
        .find_map(|item| {
            let syn::Item::Impl(item) = item else {
                return None;
            };
            let syn::Type::Path(owner) = item.self_ty.as_ref() else {
                return None;
            };
            if !owner.path.is_ident("RichDocArea") {
                return None;
            }
            item.items.into_iter().find_map(|item| {
                let syn::ImplItem::Fn(item) = item else {
                    return None;
                };
                (item.sig.ident == method).then_some(item.block)
            })
        })
}
#[derive(Default)]
struct SelfCalls(Vec<String>);
impl<'a> syn::visit::Visit<'a> for SelfCalls {
    fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
        if matches!(call.receiver.as_ref(),syn::Expr::Path(p) if p.path.is_ident("self")) {
            self.0.push(call.method.to_string());
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}
fn total_drag_route(source: &str) -> bool {
    use syn::visit::Visit;
    let Some(body) = method_body(source, "extend_pointer_selection") else {
        return false;
    };
    #[derive(Default)]
    struct Extension(bool);
    impl<'a> Visit<'a> for Extension {
        fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
            if call.method == "extend"
                && matches!(call.receiver.as_ref(),syn::Expr::Path(p) if p.path.is_ident("selection"))
            {
                if let Some(syn::Expr::Closure(hit)) = call.args.iter().nth(2) {
                    let mut calls = SelfCalls::default();
                    calls.visit_expr(&hit.body);
                    self.0 |= calls.0.iter().any(|name| name == "drag_placed_at")
                        && !calls.0.iter().any(|name| name == "caret_at_point");
                }
            }
            syn::visit::visit_expr_method_call(self, call);
        }
    }
    let mut extension = Extension::default();
    extension.visit_block(&body);
    let Some(body) = method_body(source, "pointer_gesture_event") else {
        return false;
    };
    let mut calls = SelfCalls::default();
    calls.visit_block(&body);
    extension.0
        && calls
            .0
            .iter()
            .any(|name| name == "extend_pointer_selection")
}
#[test]
fn total_drag_route_rejects_foreign_owners_comments_and_partial_hits() {
    let routed="impl RichDocArea {fn extend_pointer_selection(&self){selection.extend(point,current,||self.drag_placed_at(point));}fn pointer_gesture_event(&self){self.extend_pointer_selection(selection,pos);}}";
    assert!(total_drag_route(routed));
    assert!(!total_drag_route(&routed.replace("RichDocArea", "Other")));
    assert!(!total_drag_route(&format!("// {routed}")));
    assert!(!total_drag_route(&routed.replace(
        "||self.drag_placed_at(point)",
        "||self.caret_at_point(point)"
    )));
    assert!(!total_drag_route(&routed.replace(
        "self.extend_pointer_selection(selection,pos);",
        "/* self.extend_pointer_selection(selection,pos); */"
    )));
}

/// Whitespace-free, without a trailing comma before `)` / `}`: a needle reads
/// the same whatever rustfmt's layout.
fn squash(s: &str) -> String {
    s.split_whitespace()
        .collect::<String>()
        .replace(",)", ")")
        .replace(",}", "}")
}
