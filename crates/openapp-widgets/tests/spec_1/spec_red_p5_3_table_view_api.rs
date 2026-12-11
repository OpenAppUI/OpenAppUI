//! Source-presence witness for the Phase 5.3 `TableView` widget API (p5-3-16).
//!
//! ## Why a source-presence witness
//!
//! The Phase-D widgets (`VirtualList`/`ListView`/`TableView`) have NO
//! pre-authored `spec_red_p5_3_*` SOURCE-PRESENCE file in the planning RED
//! registry — they are authored alongside their cards. So this card AUTHORS its
//! own source-presence guard, mirroring the established idiom
//! (`spec_red_p5_3_virtual_list_api.rs`, `spec_red_p5_3_list_view_api.rs`): read
//! the owning crate source via `std::fs::read_to_string`, strip comments, and
//! assert the FULL spec'd `TableView` public surface is present in live
//! (comment-stripped) code. This file references NO crate symbols (only
//! `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it COMPILES regardless and
//! asserts presence STRUCTURALLY — NOT a compile error, NOT a missing-file panic
//! dressed as the assertion.
//!
//! ## RED-for-the-right-reason → GREEN
//!
//! Before this card `crates/openapp-widgets/src/table_view.rs` is ABSENT
//! (`try_read_relative` returns `None` → the presence assertion fails cleanly,
//! NOT a missing-file panic). It greens on the SAME commit the `TableView`
//! surface lands. The load-bearing acceptance is the behavioral quintet
//! `behav_p5_3_table_view_*`.
//!
//! ## Band-aid immunity
//!
//! Comments (`//` line AND `/* */` block) are STRIPPED before matching, so a
//! doc-comment or commented-out stub cannot false-GREEN. The spec'd signature
//! fragments are pinned individually, not as a loose substring.
//!
//! ## AP#18 revert-replay
//!
//! Deleting `table_view.rs` (or removing the `pub struct TableView`, the
//! `pub fn table_view` constructor, the `cell_template` signature, the
//! `selection(..)`/`selection_signal()` pair, OR the
//! umbrella `pub use table_view::{...}` re-export) must re-RED this witness.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO
//! NOT weaken/invert its assertions.
//!
//! ## Registry
//! docs/build/phase5.3-ReactiveSubtree/INDEX.md (behavioral row B18, p5-3-16
//! slice — SOURCE-PRESENCE registry entry authored at execution).

fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the `TableView` public surface lands in
//           crates/openapp-widgets/src/table_view.rs.
// ─────────────────────────────────────────────────────────────────────────
/// Inspect executable production syntax, excluding only exact cfg(test)
/// modules. Unit-test TableModel adapters implement their required listener
/// trait; that does not install a listener in the production TableView.
fn production_subscription_adapters(src: &str) -> Vec<String> {
    use syn::visit::Visit;
    #[derive(Default)]
    struct Audit(Vec<String>);
    impl<'ast> Visit<'ast> for Audit {
        fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
            let test_only = item.attrs.iter().any(|attribute| {
                attribute.path().is_ident("cfg")
                    && attribute
                        .parse_args::<syn::Path>()
                        .is_ok_and(|path| path.is_ident("test"))
            });
            if !test_only {
                syn::visit::visit_item_mod(self, item);
            }
        }
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            if call.method == "subscribe" || call.method == "mark_pending_paint" {
                self.0.push(format!("production .{}(...)", call.method));
            }
            syn::visit::visit_expr_method_call(self, call);
        }
        fn visit_macro(&mut self, mac: &'ast syn::Macro) {
            fn tokens(stream: proc_macro2::TokenStream, found: &mut Vec<String>) {
                for token in stream {
                    match token {
                        proc_macro2::TokenTree::Group(group) => tokens(group.stream(), found),
                        proc_macro2::TokenTree::Ident(ident)
                            if ident == "subscribe" || ident == "mark_pending_paint" =>
                        {
                            found.push(format!("production macro token {ident}"))
                        }
                        _ => {}
                    }
                }
            }
            tokens(mac.tokens.clone(), &mut self.0);
            syn::visit::visit_macro(self, mac);
        }
        fn visit_path(&mut self, path: &'ast syn::Path) {
            for segment in &path.segments {
                if segment.ident == "mark_pending_paint" || segment.ident == "subscribe" {
                    self.0.push(format!("production path {}", segment.ident));
                }
            }
            syn::visit::visit_path(self, path);
        }
    }
    let syntax = syn::parse_file(src).expect("TableView source must parse");
    let mut audit = Audit::default();
    audit.visit_file(&syntax);
    audit.0
}

#[test]
fn production_subscription_audit_sees_adapters_around_test_modules() {
    let test_adapter = "#[cfg(test)] mod tests { fn fixture() { model.subscribe(listener); mark_pending_paint(); } }";
    assert!(production_subscription_adapters(test_adapter).is_empty());
    for production in [
        "fn mount() { model.subscribe(listener); }",
        "fn mount() { mark_pending_paint(); }",
        "fn mount() { model.mark_pending_paint(); }",
        "fn mount() { TableModel::subscribe(&model, listener); }",
        "fn mount() { adapter! { model.subscribe(listener); } }",
        "#[cfg(feature = \"__test-support\")] mod support { fn mount() { model.subscribe(listener); } }",
    ] {
        assert!(!production_subscription_adapters(&format!("{production} {test_adapter}")).is_empty());
        assert!(!production_subscription_adapters(&format!("{test_adapter} {production}")).is_empty());
    }
    assert!(production_subscription_adapters(
        "fn prose() { let _ = \".subscribe( mark_pending_paint\"; }"
    )
    .is_empty());
}

#[test]
fn table_view_public_api_present_with_full_signature() {
    let src = match try_read_relative("src/table_view.rs") {
        Some(s) => s,
        None => panic!(
            "RED (right reason): crates/openapp-widgets/src/table_view.rs is ABSENT — \
             the p5-3-16 TableView widget must add it. (INDEX \
             docs/build/phase5.3-ReactiveSubtree/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // The struct, generic over `M` (Path A — the Tree<N> monomorphization
    // choice). Allow either `pub struct TableView<M:TableModel>` (bound inline)
    // or `pub struct TableView<M>` (bound in a where-clause) by checking the
    // word-boundary-safe prefix.
    assert!(
        // Card `w5-24`: generic over its selection key `K` too (default
        // `usize`, the position-keyed selection of an unbound table).
        norm.contains("pub struct TableView<M: TableViewSource, K = usize>")
            && include_str!("../../src/table_source.rs")
                .contains("impl<M: TableModel> TableViewSource for M"),
        "p5-3-16: src/table_view.rs must declare `pub struct TableView<M>` (generic over the \
         model `M: TableModel` — the Path A monomorphization choice), but it is absent in live \
         (comment-stripped) code."
    );
    assert!(
        norm.contains("pub fn table_view<M: TableModel>("),
        "p5-3-16: src/table_view.rs must declare the free constructor \
         `pub fn table_view<M: TableModel>(` but it is absent in live code."
    );
    // The per-cell delegate — the documented (row, ColumnId, &Item) arity
    // (MODEL_VIEW.md §10 :402). Pin the full spec'd signature.
    assert!(
        norm.contains(
            "pub fn cell_template<W: Widget + 'static>( self, f: impl Fn(usize, M::ColumnId, &M::Item) -> W + 'static, ) -> Self"
        ) || norm.contains(
            "pub fn cell_template<W: Widget + 'static>( mut self, f: impl Fn(usize, M::ColumnId, &M::Item) -> W + 'static, ) -> Self"
        ),
        "p5-3-16: TableView's per-cell delegate must be \
         `pub fn cell_template<W: Widget + 'static>(self, f: impl Fn(usize, M::ColumnId, \
         &M::Item) -> W + 'static) -> Self` (the documented (row, ColumnId, &Item) arity, \
         MODEL_VIEW.md §10 :402), but it is absent in live code."
    );
    // The row-height builder.
    assert!(
        norm.contains("pub fn row_height("),
        "p5-3-16: TableView must expose the `pub fn row_height(` builder (per-body-row height \
         override), but it is absent in live code."
    );
    // The shared-selection binder + its accessor. A3-07 (commit eeb5943be)
    // renamed the p5-3-16 spelling `selected(..)`/`selected_signal()` to the
    // unified collection-family binder `selection(..)`/`selection_signal()`
    // with NO compat shim; WIDGETS.md §"TableView" documents the landed pair.
    // Pin the FULL landed signatures (not a loose `selection` substring) so a
    // differently-typed builder cannot false-GREEN this guard. The retired
    // spellings are pinned ABSENT by the roster gate
    // `conf::conf_z3_selection_visible_roster` — that gate, not this one, owns
    // the no-shim half of the contract.
    // Card `w5-24`: the selection is KEYED — the binder takes the signal AND
    // the key over each row (required with the binding), and the table is
    // generic over the key. Card `w6-07b`: the key reads the ONE row argument,
    // `&TableRow<'_, M>`.
    // The binder takes a `Signal` or any binding to one. The whole signature is
    // one contiguous pin, so a sibling builder cannot satisfy half of it.
    assert!(
        norm.contains(
            "pub fn selection<K2>( self, signal: impl Into<openapp_signals::SignalBinding<Selection<K2>>>, key: impl Fn(&TableRow<'_, M>) -> K2 + 'static, ) -> TableView<M, K2>"
        ),
        "p5-3-16 (A3-07, w5-24, w6-07b): TableView must expose the keyed `pub fn selection<K2>(self, \
         signal: impl Into<SignalBinding<Selection<K2>>>, key: impl Fn(&TableRow<'_, M>) -> K2 + 'static) -> \
         TableView<M, K2>` builder, but that signature is absent in live code."
    );
    assert!(
        norm.contains("pub fn selection_signal(&self) -> ReadSignal<Selection<K>>"),
        "p5-3-16 (A3-07, w5-24): TableView must expose the `pub fn selection_signal(&self) -> \
         ReadSignal<Selection<K>>` read accessor (a sibling detail pane subscribes to it), but \
         that signature is absent in live code."
    );
    // The shared-scroll builder.
    assert!(
        norm.contains("pub fn scroll("),
        "p5-3-16: TableView must expose the `pub fn scroll(` builder (inject a shared \
         ScrollController; the header is sticky, only the body scrolls), but it is absent in \
         live code."
    );
    // The model bound + the view-side consumer bound (DD-D).
    assert!(
        norm.contains("M: TableModel") || norm.contains("M: openapp_model::TableModel"),
        "p5-3-16: TableView must be bounded `M: TableModel`, but that bound is absent in live \
         code."
    );
    assert!(
        norm.contains("M::Item: Clone + 'static"),
        "p5-3-16: TableView must carry the view-side consumer bound `M::Item: Clone + 'static` \
         (DD-D), but that bound is absent in live code."
    );
    // The model DATA channel — RE-POINTED for model-owned publication
    // (docs/model-publication-plan.md, "Scope and removals" →
    // "VirtualList/ListView and TableView: remove model subscription/wakeup
    // adapters"). Before that wave TableView installed a `.subscribe(` +
    // `mark_pending_paint` mount hook (the D3 adapter). The plan DELIBERATELY
    // removed it: `TableModel` now owns reactive publication and TableView
    // tracks it through its ordinary getters — `row_count()` (geometry) and
    // `cell(..)` (content) at prepare/layout/paint. A model mutation publishes
    // those channels, marking TableView's subscribed widget paint-dirty through
    // the runtime's normal signal path (no per-widget subscription, no
    // window-attributed `mark_pending_paint`). Pin the tracked-read seam.
    assert!(
        norm.contains(".row_count(") && norm.contains(".cell("),
        "p5-3-16: table_view.rs must consume the model through its tracked getters \
         (`.row_count(` for cardinality/geometry and `.cell(` for content, the source's tracked reads), the model-owned \
         reactive publication channel (docs/model-publication-plan.md), but one is absent in \
         live code."
    );
    // The removed subscription/wakeup adapter must NOT be re-introduced.
    assert!(
        production_subscription_adapters(&src).is_empty(),
        "p5-3-16: table_view.rs must NOT install a `.subscribe(` model listener nor call \
         `mark_pending_paint` — docs/model-publication-plan.md removed that subscription/wakeup \
         adapter; model-owned publication (tracked reads) replaces it, so re-introducing either \
         resurrects the deleted D3 adapter. Found {:?}",
        production_subscription_adapters(&src)
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — `table_view` + `TableView` are re-exported from the
//           openapp-widgets umbrella (crates/openapp-widgets/src/lib.rs).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn table_view_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor this witness \
             if the crate moved. (INDEX docs/build/phase5.3-ReactiveSubtree/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    assert!(
        norm.contains("pub mod table_view"),
        "p5-3-16: crates/openapp-widgets/src/lib.rs must declare `pub mod table_view;`, but \
         it is absent in live code."
    );
    // Match `table_view` + `TableView` as whole items inside a
    // `pub use table_view::{ ... };` block (robust to rustfmt wrapping +
    // word-boundary safe so neither satisfies the other's check).
    let reexports = |item: &str| -> bool {
        norm.contains("pub use table_view::{")
            && norm.split("pub use table_view::{").skip(1).any(|seg| {
                let list = seg.split("};").next().unwrap_or(seg);
                list.split([',', ' ', '{', '}'])
                    .any(|tok| tok.trim() == item)
            })
    };
    assert!(
        reexports("table_view"),
        "p5-3-16: the openapp-widgets umbrella must re-export the `table_view` constructor \
         via `pub use table_view::{{ ... table_view ... }};`, but it is absent in live code. \
         (AP#18: deleting this re-export must re-RED this guard.)"
    );
    assert!(
        reexports("TableView"),
        "p5-3-16: the openapp-widgets umbrella must re-export the `TableView` type via \
         `pub use table_view::{{ ... TableView ... }};`, but it is absent in live code."
    );
}
