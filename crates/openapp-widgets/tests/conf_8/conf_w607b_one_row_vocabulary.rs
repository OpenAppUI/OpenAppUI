//! **One row vocabulary — the source arm** (card `w6-07b`).
//!
//! The four row collections (ListView, TableView, Tree, ColumnView) and
//! SheetView's cells must spell the same questions the same way. Each finding
//! names the file and what it says today:
//! - `row_enabled` takes ONE argument, the row: `&Item` on ListView, Tree and
//!   ColumnView, a borrowed `TableRow` on TableView (not `(&M, usize)`);
//!   SheetView has `cell_enabled(Fn(&CellRef) -> bool)`;
//! - selection mode belongs to the bound Selection; a binding never resets it;
//! - ONE click routine (`row_keys::click_row`) — no widget calls the
//!   `Selection` click verbs itself, and no pointer path calls `select_only`;
//! - `selection_signal()` returns `ReadSignal` (SheetView, InlineFilePicker);
//! - a collection that scrolls itself declares its viewport and returns
//!   `&ScrollController`; Tree has no controller API; ColumnView declares its
//!   horizontal viewport;
//! - the cells are given in the constructor (`tree(model, cell)`,
//!   `column_view(model, cell)`); no `cell_template` builder; `ToString` only on
//!   `TreeCell::display`;
//! - ColumnView implements the shared `Accessible` builder;
//! - the umbrella exports `tree`, not `tree_widget`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::path::Path;

fn src(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"))
}

fn umbrella() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../openapp/src/lib.rs");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"))
}

/// Production code only: `//` comments stripped, any `#[cfg(test)]` tail cut.
fn code(text: &str) -> String {
    // Only a trailing test module is a tail: cutting at any cfg(test) would
    // truncate a production impl after a test-only helper moved into it.
    let end = text
        .match_indices("#[cfg(test)]")
        .find(|(at, _)| {
            text[at + "#[cfg(test)]".len()..]
                .trim_start()
                .starts_with("mod ")
        })
        .map_or(text.len(), |(at, _)| at);
    // Heat 3 / U5-4: comments blanked by the one lexer (`xtask::walk`).
    xtask::walk::lex(&text[..end])
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

// Inspect the receiver expression: a bound-action constructor is not selection.
fn selection_click_calls(source: &str, verb: &str) -> usize {
    use syn::visit::Visit;
    fn action_table(expr: &syn::Expr) -> bool {
        match expr {
            syn::Expr::Call(call) => matches!(&*call.func, syn::Expr::Path(path)
                if path.path.segments.iter().any(|s| s.ident == "AxActionTable")
                && path.path.segments.last().is_some_and(|s| s.ident == "default")),
            syn::Expr::MethodCall(call) => action_table(&call.receiver),
            syn::Expr::Paren(paren) => action_table(&paren.expr),
            _ => false,
        }
    }
    struct Calls<'a> {
        verb: &'a str,
        count: usize,
    }
    impl<'a> Visit<'a> for Calls<'_> {
        fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
            if !f.attrs.iter().any(|a| {
                a.path().is_ident("cfg")
                    && a.parse_args::<syn::Path>()
                        .is_ok_and(|p| p.is_ident("test"))
            }) {
                syn::visit::visit_item_fn(self, f);
            }
        }
        fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
            if !f.attrs.iter().any(|a| {
                a.path().is_ident("cfg")
                    && a.parse_args::<syn::Path>()
                        .is_ok_and(|p| p.is_ident("test"))
            }) {
                syn::visit::visit_impl_item_fn(self, f);
            }
        }

        fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
            if call.method == self.verb && !action_table(&call.receiver) {
                self.count += 1;
            }
            syn::visit::visit_expr_method_call(self, call);
        }
    }
    let mut calls = Calls { verb, count: 0 };
    calls.visit_file(&syn::parse_file(source).expect("parse production selection source"));
    calls.count
}
#[test]
fn selection_click_detector_keeps_selection_controls_and_rejects_prose_exceptions() {
    for source in [
        "fn f() { selection.click(1); }",
        "fn f() { let _ = AxActionTable::default(); selection.click(1); }",
        "fn f() { selection.click(1); /* AxActionTable */ }",
    ] {
        assert_eq!(
            selection_click_calls(source, "click"),
            1,
            "selection control: {source}"
        );
    }
    assert_eq!(
        selection_click_calls(
            "fn f() { openapp_widget::AxActionTable::default().click(|_| {}); }",
            "click"
        ),
        0
    );
    assert_eq!(
        selection_click_calls("fn f() { selection.modifier_click(1); }", "modifier_click"),
        1
    );
    assert_eq!(
        selection_click_calls("fn f() { selection.shift_click(1); }", "shift_click"),
        1
    );
    let wrapped="impl X { #[cfg(test)] fn helper() { selection.click(0); } fn production() { selection.click(1); } }";
    assert_eq!(
        selection_click_calls(&code(wrapped), "click"),
        1,
        "a test helper cannot truncate or masquerade as production selection"
    );
}

/// The signature of `pub fn <name>` up to its body's `{`, whitespace collapsed.
fn signature(code: &str, name: &str) -> Option<String> {
    let start = code.find(&format!("pub fn {name}"))?;
    let rest = &code[start..];
    let end = rest.find('{').unwrap_or(rest.len());
    Some(rest[..end].split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The actual MouseDown branch and its reachable methods/free functions,
/// two levels deep. U4-9 moved the writer to a generic shared free function;
/// AX branches and unreachable helpers cannot satisfy the pointer contract.
fn pointer_path(code: &str) -> Option<String> {
    use syn::visit::Visit;
    #[derive(Default)]
    struct Bodies {
        functions: std::collections::HashMap<String, Vec<syn::Block>>,
        pointer: Vec<syn::Block>,
    }
    fn mouse_down(pattern: &syn::Pat) -> bool {
        match pattern {
            syn::Pat::Struct(p) => p
                .path
                .segments
                .last()
                .is_some_and(|s| s.ident == "MouseDown"),
            syn::Pat::Or(p) => p.cases.iter().any(mouse_down),
            _ => false,
        }
    }
    impl<'a> Visit<'a> for Bodies {
        fn visit_item_fn(&mut self, function: &'a syn::ItemFn) {
            self.functions
                .entry(function.sig.ident.to_string())
                .or_default()
                .push((*function.block).clone());
            syn::visit::visit_item_fn(self, function);
        }
        fn visit_impl_item_fn(&mut self, function: &'a syn::ImplItemFn) {
            self.functions
                .entry(function.sig.ident.to_string())
                .or_default()
                .push(function.block.clone());
            syn::visit::visit_impl_item_fn(self, function);
        }
        fn visit_expr_match(&mut self, expr: &'a syn::ExprMatch) {
            for arm in &expr.arms {
                if mouse_down(&arm.pat) {
                    if let syn::Expr::Block(block) = &*arm.body {
                        self.pointer.push(block.block.clone());
                    }
                }
            }
            syn::visit::visit_expr_match(self, expr);
        }
        fn visit_expr_if(&mut self, expr: &'a syn::ExprIf) {
            if matches!(&*expr.cond, syn::Expr::Let(condition) if mouse_down(&condition.pat)) {
                self.pointer.push(expr.then_branch.clone());
            }
            syn::visit::visit_expr_if(self, expr);
        }
    }
    #[derive(Default)]
    struct Calls {
        names: Vec<String>,
        click: bool,
        direct_selection: bool,
    }
    impl<'a> Visit<'a> for Calls {
        fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
            if let syn::Expr::Path(path) = &*call.func {
                let names: Vec<_> = path
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                self.click |=
                    names.len() >= 2 && names[names.len() - 2..] == ["row_keys", "click_row"];
                if let Some(name) = names.last() {
                    self.names.push(name.clone());
                }
            }
            syn::visit::visit_expr_call(self, call);
        }
        fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
            self.direct_selection |= call.method == "select_only";
            self.names.push(call.method.to_string());
            syn::visit::visit_expr_method_call(self, call);
        }
    }
    let mut bodies = Bodies::default();
    bodies.visit_file(&syn::parse_file(code).expect("parse pointer source"));
    if bodies.pointer.is_empty() {
        return None;
    }
    let mut frontier = bodies.pointer;
    let mut result = String::new();
    let mut visited = std::collections::HashSet::new();
    for _ in 0..=2 {
        let mut next = Vec::new();
        for block in frontier {
            let mut calls = Calls::default();
            calls.visit_block(&block);
            if calls.click {
                result.push_str("row_keys::click_row(\n");
            }
            if calls.direct_selection {
                result.push_str(".select_only(\n");
            }
            for name in calls.names {
                if visited.insert(name.clone()) {
                    if let Some(functions) = bodies.functions.get(&name) {
                        next.extend(functions.iter().cloned());
                    }
                }
            }
        }
        frontier = next;
    }
    Some(result)
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=detector-witness; mechanism=the pointer call-graph follows methods and generic free functions; a dead helper or an AX-only click cannot satisfy it, and a reachable select_only remains forbidden
#[test]
fn pointer_call_graph_follows_only_reachable_writers() {
    let method = "impl W { fn handle(&self,e:UiEvent) { match e { UiEvent::MouseDown { .. } => { self.pick(); }, _ => {} } } fn pick(&self) { row_keys::click_row(s,k,m,o); } }";
    let free = "impl W { fn handle(&self,e:UiEvent) { if let UiEvent::MouseDown { .. } = e { pick::<u32>(); } } } fn pick<K>() { row_keys::click_row(s,k,m,o); }";
    for source in [method, free] {
        let path = pointer_path(source).expect("pointer branch");
        assert!(
            path.contains("click_row("),
            "the reachable shared writer is found"
        );
        assert!(!path.contains(".select_only("));
    }
    let dead = "impl W { fn handle(&self,e:UiEvent) { if let UiEvent::MouseDown { .. } = e {} } fn accessibility_actions(&self) { pick(); } } fn pick<K>() { row_keys::click_row(s,k,m,o); }";
    assert!(
        !pointer_path(dead).unwrap().contains("click_row("),
        "an AX-only/dead helper is not pointer selection"
    );
    let direct = "impl W { fn handle(&self,e:UiEvent) { if let UiEvent::MouseDown { .. } = e { pick::<u32>(); } } } fn pick<K>() { selection.select_only(k); }";
    assert!(
        pointer_path(direct).unwrap().contains(".select_only("),
        "a direct selection writer stays forbidden"
    );
}

const COLLECTIONS: [(&str, &str); 4] = [
    ("ListView", "list_view.rs"),
    ("TableView", "table_view.rs"),
    ("Tree", "tree/widget.rs"),
    ("ColumnView", "column_view.rs"),
];

fn vocabulary_findings() -> Vec<String> {
    let mut findings = Vec::new();

    // One row argument.
    for (widget, file, want) in [
        ("ListView", "list_view.rs", "Fn(&M::Item)"),
        ("TableView", "table_view.rs", "Fn(&TableRow"),
        ("Tree", "tree/widget.rs", "Fn(&N::Item)"),
        ("ColumnView", "column_view.rs", "Fn(&M::Item)"),
    ] {
        match signature(&code(&src(file)), "row_enabled") {
            Some(sig) if sig.contains(want) => {}
            Some(sig) => findings.push(format!(
                "{widget} ({file}): `{sig}` — row_enabled takes the row, `{want}…`"
            )),
            None => findings.push(format!("{widget} ({file}): no `pub fn row_enabled`")),
        }
    }
    let sheet = code(&src("sheet_view.rs"));
    match signature(&sheet, "cell_enabled") {
        Some(sig) if sig.contains("Fn(&CellRef") => {}
        Some(sig) => findings.push(format!("SheetView: `{sig}` — cell_enabled takes a `&CellRef`, as row_enabled takes a `&TableRow`")),
        None => findings.push("SheetView (sheet_view.rs): no `pub fn cell_enabled(Fn(&CellRef) -> bool)`".into()),
    }

    // The row collections bind a selection that carries its own mode; the
    // grid (SheetView) takes `selection_mode`.
    for (widget, file) in COLLECTIONS
        .iter()
        .copied()
        .chain([("SheetView", "sheet_view.rs")])
    {
        let source = code(&src(file));
        if widget == "ColumnView" {
            if signature(&source, "selection").is_none()
                || !source.contains("selection_cursor(&signal)")
            {
                findings.push(format!(
                    "{widget} ({file}): binding must retain the canonical selection and its mode"
                ));
            }
            if source.contains("set_mode(") || signature(&source, "selection_mode").is_some() {
                findings.push(format!("{widget} ({file}): binding must not overwrite the application's selection mode"));
            }
        } else if matches!(widget, "ListView" | "TableView" | "Tree") {
            if signature(&source, "selection").is_none()
                || !source.contains("selection_signal")
                || !source.contains("selection_cursor(&signal)")
            {
                findings.push(format!(
                    "{widget} ({file}): binding must retain the canonical selection and its mode"
                ));
            }
            if source.contains("set_mode(") {
                findings.push(format!("{widget} ({file}): binding must not overwrite the application's selection mode"));
            }
        } else if signature(&source, "selection_mode").is_none() {
            findings.push(format!("{widget} ({file}): no `pub fn selection_mode`"));
        }
    }

    // ONE click routine: the Selection click verbs appear nowhere in the four
    // widgets, and the pointer path (the MouseDown arm and what it calls, two
    // levels deep) reaches `click_row` and never `select_only`.
    for (widget, file) in COLLECTIONS {
        let c = code(&src(file));
        for verb in [".shift_click(", ".modifier_click(", ".click("] {
            let n = selection_click_calls(&c, verb.trim_start_matches('.').trim_end_matches('('));
            if n > 0 {
                findings.push(format!(
                    "{widget} ({file}): {n}× `{verb}` — the Selection click verbs belong to `row_keys::click_row` alone"
                ));
            }
        }
        match pointer_path(&c) {
            None => findings.push(format!(
                "{widget} ({file}): no `UiEvent::MouseDown` arm found"
            )),
            Some(path) => {
                if !path.contains("click_row(") {
                    findings.push(format!(
                        "{widget} ({file}): the pointer path never reaches `row_keys::click_row`"
                    ));
                }
                if path.contains(".select_only(") {
                    findings.push(format!(
                        "{widget} ({file}): `select_only` in the pointer path — a press goes through `click_row`"
                    ));
                }
            }
        }
    }

    for (widget, file) in [
        ("SheetView", "sheet_view.rs"),
        ("InlineFilePicker", "inline_file_picker.rs"),
    ] {
        match signature(&code(&src(file)), "selection_signal") {
            Some(sig) if sig.contains("-> ReadSignal") => {}
            Some(sig) => findings.push(format!(
                "{widget} ({file}): `{sig}` — selection_signal returns `ReadSignal`"
            )),
            None => findings.push(format!("{widget} ({file}): no `pub fn selection_signal`")),
        }
    }

    // Controllers: Tree has none; ColumnView declares its viewport.
    let tree = code(&src("tree/widget.rs"));
    for api in ["scroll", "controller"] {
        if let Some(sig) = signature(&tree, &format!("{api}(")) {
            findings.push(format!("Tree (tree/widget.rs): `{sig}` — a Tree scrolls in the viewport around it; no controller API"));
        }
    }
    let columns = code(&src("column_view.rs"));
    match signature(&columns, "controller(") {
        Some(sig) if sig.contains("-> &") && sig.contains("ScrollController") => {}
        Some(sig) => findings.push(format!(
            "ColumnView: `{sig}` — controller() returns `&ScrollController`"
        )),
        None => findings.push(
            "ColumnView (column_view.rs): no `pub fn controller(&self) -> &ScrollController`"
                .into(),
        ),
    }
    if !columns.contains(".scroll_viewport(") {
        findings.push("ColumnView (column_view.rs): never declares its horizontal scroll viewport (`mount.scroll_viewport`)".into());
    }
    if columns.contains("scroll_x: Signal<f32>") {
        findings.push("ColumnView (column_view.rs): the private `scroll_x: Signal<f32>` is still the horizontal offset".into());
    }

    // Cells in the constructor; ToString only on TreeCell::display.
    for (widget, file, ctor) in [
        ("Tree", "tree/widget.rs", "tree<"),
        ("ColumnView", "column_view.rs", "column_view<"),
    ] {
        let c = code(&src(file));
        if signature(&c, "cell_template").is_some() {
            findings.push(format!("{widget} ({file}): the `cell_template` builder — the cells are the constructor's argument"));
        }
        match signature(&c, ctor) {
            Some(sig) if sig.contains("TreeCell") => {}
            Some(sig) => findings.push(format!(
                "{widget} ({file}): `{sig}` — the constructor takes the cell fn"
            )),
            None => findings.push(format!("{widget} ({file}): no `pub fn {ctor}…>`")),
        }
        let bounds = c.matches("ToString").count();
        let on_display = if file == "tree/widget.rs" {
            c.matches("pub fn display<T: std::fmt::Display").count()
        } else {
            0
        };
        if bounds > 0 {
            findings.push(format!(
                "{widget} ({file}): {bounds}× `ToString` — the Display bound belongs to `TreeCell::display` only{}",
                if on_display > 0 { "" } else { " (which does not exist yet)" }
            ));
        }
    }
    if !tree.contains("pub fn display<") {
        findings.push(
            "TreeCell (tree/widget.rs): no `pub fn display<T: Display>(item: &T) -> TreeCell`"
                .into(),
        );
    }

    // ColumnView implements Accessible.
    if !columns.contains("Accessible for ColumnView") {
        findings.push("ColumnView (column_view.rs): no `impl Accessible for ColumnView` (the shared ax_decl builder)".into());
    }

    // The umbrella exports `tree`.
    let lib = code(&src("lib.rs"));
    if lib.contains("tree as tree_widget") {
        findings.push(
            "openapp-widgets (lib.rs): `tree as tree_widget` — the constructor is `tree`".into(),
        );
    }
    if code(&umbrella()).contains("tree_widget") {
        findings.push(
            "openapp (lib.rs): re-exports `tree_widget` — the umbrella exports `tree`".into(),
        );
    }
    findings
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=source-arm; mechanism=one row vocabulary — one row argument, selection_mode everywhere, one click routine, &Signal, the controller rule, cells in the constructor, Accessible, the umbrella name
#[test]
fn the_row_collections_speak_one_vocabulary() {
    let findings = vocabulary_findings();
    assert!(
        findings.is_empty(),
        "[w6-07b] {} findings:\n{}",
        findings.len(),
        findings.join("\n")
    );
}
