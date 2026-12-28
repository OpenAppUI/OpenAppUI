//! Preparation-only census. AST expressions, definitions and macro candidates are distinct.
//! All paths are discovered from the index; no historical site-count or finding allowlist.
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::OnceLock,
};
use syn::{
    parse::Parser,
    spanned::Spanned,
    visit::{self, Visit},
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Deserialize, serde::Serialize)]
pub struct Row {
    pub kind: String,
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
    pub source_test: bool,
    pub owner: String,
    pub detail: String,
}
impl Row {
    pub fn display(&self) -> String {
        format!(
            "{}:{} [{}] {} — {}",
            self.file, self.line, self.kind, self.owner, self.detail
        )
    }
}
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}
fn tail(path: &syn::Path) -> String {
    path.segments
        .last()
        .map(|s| s.ident.to_string())
        .unwrap_or_default()
}
/// U5-15 S1 — a call by this name writes a PNG file.
fn is_png_writer(name: &str) -> bool {
    matches!(
        name,
        "dump_png" | "dump_png_annotated" | "write_png" | "save_png" | "encode_png"
    )
}
/// U5-15 S1 — a path naming a PNG writer (`write_png(..)`, `png::Encoder`, a
/// skia `EncodedImageFormat::PNG` encode).
fn is_png_writer_path(path: &syn::Path) -> bool {
    let names: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
    is_png_writer(&tail(path))
        || names.windows(2).any(|w| {
            (w[0] == "png" && w[1] == "Encoder") || (w[0] == "EncodedImageFormat" && w[1] == "PNG")
        })
}
/// U5-15 S1 — whether a fn body itself calls a PNG writer.
fn writes_png_directly(block: &syn::Block) -> bool {
    struct Writes(bool);
    impl<'a> Visit<'a> for Writes {
        fn visit_item_fn(&mut self, _: &'a syn::ItemFn) {}
        fn visit_expr_method_call(&mut self, c: &'a syn::ExprMethodCall) {
            self.0 |= is_png_writer(&c.method.to_string());
            visit::visit_expr_method_call(self, c);
        }
        fn visit_expr_path(&mut self, p: &'a syn::ExprPath) {
            self.0 |= is_png_writer_path(&p.path);
            visit::visit_expr_path(self, p);
        }
    }
    let mut writes = Writes(false);
    writes.visit_block(block);
    writes.0
}
fn has(path: &syn::Path, name: &str) -> bool {
    path.segments.iter().any(|s| s.ident == name)
}
fn legacy_lookup(name: &str) -> bool {
    matches!(
        name,
        "find_widgets"
            | "find_by_type_name"
            | "find_shown_by_type_name"
            | "find_descendant"
            | "find_by_label"
            | "find_by_role"
    )
}
fn reset_name(name: &str) -> bool {
    ((name.starts_with("reset_")
        || name.starts_with("__reset_")
        || name.starts_with("clear_")
        || name.starts_with("take_")
        || name.starts_with("__take_"))
        && name.contains("for_test"))
        || name == "__test_support_reset"
        || name == "reset_geometry_memory"
        || name == "reset_mock_decode_calls"
}
fn relevant_literal(expr: &syn::Expr) -> Option<String> {
    if let syn::Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Str(s),
        ..
    }) = expr
    {
        Some(s.value())
    } else {
        None
    }
}
/// U5-15 S1 — the directory policy itself and the golden/reference homes.
const DUMP_POLICY_HOMES: &[&str] = &[
    "crates/openapp-env/",
    "crates/openapp-platform/src/",
    "crates/openapp-widgets-testkit/src/dump.rs",
    "crates/openapp-paint/src/test_support/golden.rs",
];
pub fn test_lane(file: &str) -> bool {
    file.starts_with("tests/")
        || file.contains("/tests/")
        || file.contains("test_support/")
        || file.contains("__test-support/")
        || file.starts_with("crates/openapp-widgets-testkit/src/")
}
/// Where the helpers every test shares are written: the testkit, and the input
/// door it re-exports.
fn shared_test_helpers(file: &str) -> bool {
    file.starts_with("crates/openapp-widgets-testkit/src/")
        || file == "crates/openapp-widget/src/test_support/runtime_input.rs"
}
fn home(file: &str, prefix: &str) -> bool {
    file.starts_with(prefix)
}
pub fn allowed_input(file: &str) -> bool {
    home(file, "crates/openapp-platform/src/")
        || file == "crates/openapp-widgets-testkit/src/events.rs"
        || home(file, "crates/openapp-widgets-testkit/src/events/")
}
pub fn allowed_mount(file: &str) -> bool {
    home(file, "crates/openapp-platform/")
        || file == "crates/openapp-widget/src/test_support/mount.rs"
        // The public UI-test facade is the app author's mount door.
        || file == "crates/openapp/src/testing.rs"
}

fn id_value(ty: &syn::Type) -> bool {
    let syn::Type::Path(path) = ty else {
        return false;
    };
    let Some(last) = path.path.segments.last() else {
        return false;
    };
    if last.ident == "WidgetId" {
        return true;
    }
    if last.ident != "Vec" && last.ident != "Option" {
        return false;
    }
    let syn::PathArguments::AngleBracketed(args) = &last.arguments else {
        return false;
    };
    args.args.len()==1 && args.args.first().is_some_and(|arg|
        matches!(arg,syn::GenericArgument::Type(syn::Type::Path(path)) if path.path.segments.last().is_some_and(|last|last.ident=="WidgetId")))
}
fn lookup_walk(sig: &syn::Signature, block: &syn::Block) -> bool {
    let ids=matches!(&sig.output,syn::ReturnType::Type(_,ty) if id_value(ty))
        || sig.inputs.iter().any(|arg|matches!(arg,syn::FnArg::Typed(arg) if matches!(&*arg.ty,syn::Type::Reference(reference) if reference.mutability.is_some() && id_value(&reference.elem))));
    if !ids {
        return false;
    }
    struct Facts {
        children: bool,
        selected_type: bool,
        walks: bool,
        owner: String,
    }
    impl<'a> Visit<'a> for Facts {
        fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
            self.walks |= call.method == "pop";
            self.children |= call.method == "children" || call.method == "structural_children";
            self.selected_type |=
                call.method == "type_name" || call.method == "downcast_ref" || call.method == "is";
            visit::visit_expr_method_call(self, call);
        }
        fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
            self.walks |=
                matches!(&*call.func,syn::Expr::Path(path) if tail(&path.path)==self.owner);
            visit::visit_expr_call(self, call);
        }
    }
    let mut facts = Facts {
        children: false,
        selected_type: false,
        walks: false,
        owner: sig.ident.to_string(),
    };
    facts.visit_block(block);
    facts.children && facts.selected_type && facts.walks
}

fn event_type(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Reference(reference) => event_type(&reference.elem),
        syn::Type::Path(path) => path
            .path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "UiEvent"),
        _ => false,
    }
}
fn copies_field(expr: &syn::Expr, field: &str) -> bool {
    match expr {
        syn::Expr::Path(path) => path.path.is_ident(field),
        syn::Expr::Unary(unary) => {
            matches!(unary.op, syn::UnOp::Deref(_)) && copies_field(&unary.expr, field)
        }
        syn::Expr::MethodCall(call) => {
            call.method == "clone" && call.args.is_empty() && copies_field(&call.receiver, field)
        }
        syn::Expr::Call(call) => {
            field == "pos"
                && call.args.len() == 1
                && call
                    .args
                    .first()
                    .is_some_and(|arg| copies_field(arg, field))
        }
        _ => false,
    }
}
fn cfg_test(attrs: &[syn::Attribute]) -> bool {
    fn tokens(stream: proc_macro2::TokenStream) -> bool {
        stream.into_iter().any(|token| match token {
            proc_macro2::TokenTree::Ident(name) => name == "test",
            proc_macro2::TokenTree::Group(group) => tokens(group.stream()),
            _ => false,
        })
    }
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && matches!(&attr.meta,syn::Meta::List(list) if tokens(list.tokens.clone()))
    })
}

fn input_effects(sig: &syn::Signature, block: &syn::Block) -> bool {
    fn harness_type(ty: &syn::Type) -> bool {
        match ty {
            syn::Type::Reference(reference) => harness_type(&reference.elem),
            syn::Type::Path(path) => path
                .path
                .segments
                .iter()
                .any(|segment| segment.ident == "HeadlessHarness"),
            _ => false,
        }
    }
    let harness = sig
        .inputs
        .iter()
        .any(|arg| matches!(arg,syn::FnArg::Typed(arg) if harness_type(&arg.ty)));
    struct Effects {
        input: bool,
        harness: bool,
    }
    impl<'a> Visit<'a> for Effects {
        fn visit_expr_struct(&mut self, expr: &'a syn::ExprStruct) {
            self.input |= expr
                .path
                .segments
                .iter()
                .any(|segment| segment.ident == "input_recipe" || segment.ident == "events")
                && matches!(
                    tail(&expr.path).as_str(),
                    "MouseDown" | "MouseUp" | "MouseMove" | "KeyDown" | "KeyUp" | "TextInput"
                );
            visit::visit_expr_struct(self, expr);
        }
        fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
            self.input |= matches!(&*call.func,syn::Expr::Path(path) if path.path.segments.iter().any(|segment|segment.ident=="input_recipe" || segment.ident=="events") && tail(&path.path)=="new");
            visit::visit_expr_call(self, call);
        }
        fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
            self.input |= matches!(
                call.method.to_string().as_str(),
                "double_click_at"
                    | "right_click_at"
                    | "dispatch_event"
                    | "dispatch_and_tick"
                    | "on_event"
                    | "mouse_down"
                    | "mouse_up"
                    | "mouse_move"
                    | "click_at"
                    | "click_hit"
                    | "click_label"
                    | "press_key"
                    | "chord"
                    | "type_str"
                    | "commit"
            ) || (self.harness && call.method == "click");
            visit::visit_expr_method_call(self, call);
        }
    }
    let mut facts = Effects {
        input: false,
        harness,
    };
    facts.visit_block(block);
    facts.input
}

// A direct injection wrapper remains a copy even after its author renames it.
// Scenario assertions, setup calls and event consumers are separate callable roles.
fn direct_input_wrapper(block: &syn::Block) -> bool {
    fn injected(expr: &syn::Expr) -> bool {
        match expr {
            syn::Expr::MethodCall(call) => {
                matches!(
                    call.method.to_string().as_str(),
                    "dispatch_event"
                        | "dispatch_and_tick"
                        | "click_at"
                        | "click_hit"
                        | "click_label"
                        | "press_key"
                        | "chord"
                        | "type_str"
                        | "mouse_down"
                        | "mouse_up"
                        | "mouse_move"
                ) || (call.method == "build"
                    && matches!(&*call.receiver,syn::Expr::Struct(value) if value.path.segments.iter().any(|segment|segment.ident=="input_recipe" || segment.ident=="events")))
            }
            _ => false,
        }
    }
    // w6-05b1 — a gesture is a wrapper too: injections (a move, a press, a
    // release) may end by returning one of their results. w5-198 — of ANY
    // length: every statement is inspected.
    let n = block.stmts.len();
    n>0 && block.stmts.iter().enumerate().all(|(i,stmt)|match stmt {
        syn::Stmt::Local(local)=>local.init.as_ref().is_some_and(|init|injected(&init.expr)),
        syn::Stmt::Expr(expr,_)=>injected(expr) || matches!(expr,syn::Expr::MethodCall(call) if call.method=="tick" || call.method=="tick_n")
            || (i+1==n && n>1 && matches!(expr,syn::Expr::Path(path) if path.path.segments.len()==1)),
        _=>false,
    }) && block.stmts.iter().any(|stmt|match stmt {
        syn::Stmt::Local(local)=>local.init.as_ref().is_some_and(|init|injected(&init.expr)),
        syn::Stmt::Expr(expr,_)=>injected(expr),_=>false,
    })
}

#[derive(Default)]
struct Symbols {
    png_writers: BTreeSet<String>,
    drop_types: BTreeSet<String>,
    service_accessors: BTreeSet<String>,
    write_once: BTreeSet<String>,
    slot_arrays: std::collections::BTreeMap<String, Vec<String>>,
    functions: std::collections::BTreeMap<String, (BTreeSet<String>, BTreeSet<String>, bool)>,
    globals: BTreeSet<String>,
    events: BTreeSet<String>,
    env_keys: std::collections::BTreeMap<String, String>,
}
impl<'ast> Visit<'ast> for Symbols {
    // U5-15 S1 — the file's own PNG-writing helpers: a call to one is a write.
    fn visit_item_fn(&mut self, n: &'ast syn::ItemFn) {
        if writes_png_directly(&n.block) {
            self.png_writers.insert(n.sig.ident.to_string());
        }
        visit::visit_item_fn(self, n);
    }
    fn visit_impl_item_fn(&mut self, n: &'ast syn::ImplItemFn) {
        if writes_png_directly(&n.block) {
            self.png_writers.insert(n.sig.ident.to_string());
        }
        visit::visit_impl_item_fn(self, n);
    }
    fn visit_item_static(&mut self, n: &'ast syn::ItemStatic) {
        self.globals.insert(n.ident.to_string());
        struct TypeNames(bool);
        impl<'a> Visit<'a> for TypeNames {
            fn visit_type_path(&mut self, n: &'a syn::TypePath) {
                self.0 |= has(&n.path, "OnceLock");
                visit::visit_type_path(self, n);
            }
        }
        let mut ty = TypeNames(false);
        ty.visit_type(&n.ty);
        if ty.0 {
            self.write_once.insert(n.ident.to_string());
        }
        visit::visit_item_static(self, n);
    }
    fn visit_item_const(&mut self, n: &'ast syn::ItemConst) {
        if let Some(v) = relevant_literal(&n.expr) {
            self.env_keys.insert(n.ident.to_string(), v);
        }
        visit::visit_item_const(self, n);
    }
    fn visit_item_type(&mut self, n: &'ast syn::ItemType) {
        if matches!(&*n.ty,syn::Type::Path(p) if has(&p.path,"UiEvent")) {
            self.events.insert(n.ident.to_string());
        }
        visit::visit_item_type(self, n);
    }
    fn visit_use_rename(&mut self, n: &'ast syn::UseRename) {
        if n.ident == "UiEvent" {
            self.events.insert(n.rename.to_string());
        }
        visit::visit_use_rename(self, n);
    }
    fn visit_macro(&mut self, n: &'ast syn::Macro) {
        if tail(&n.path) == "thread_local" {
            if let Ok(f) = syn::parse2::<syn::File>(n.tokens.clone()) {
                self.visit_file(&f);
            }
        }
    }
}
struct Effects<'a> {
    globals: &'a BTreeSet<String>,
    references: BTreeSet<String>,
    calls: BTreeSet<String>,
    mutates: bool,
}
impl<'ast> Visit<'ast> for Effects<'_> {
    fn visit_expr_call(&mut self, n: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = &*n.func {
            // Unknown associated calls require type resolution: never match
            // Self::new against every unrelated `new` in the same source file.
            let first = path.path.segments.first().unwrap().ident.to_string();
            if first.chars().next().is_some_and(|c| c.is_lowercase())
                && path
                    .path
                    .segments
                    .iter()
                    .take(path.path.segments.len().saturating_sub(1))
                    .all(|segment| {
                        segment
                            .ident
                            .to_string()
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_lowercase())
                    })
            {
                self.calls.insert(tail(&path.path));
            }
        }
        visit::visit_expr_call(self, n);
    }
    fn visit_macro(&mut self, n: &'ast syn::Macro) {
        if let Ok(expressions) =
            syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
                .parse2(n.tokens.clone())
        {
            for expression in expressions {
                self.visit_expr(&expression);
            }
        }
    }
    fn visit_expr_path(&mut self, n: &'ast syn::ExprPath) {
        let name = tail(&n.path);
        if self.globals.contains(&name) {
            self.references.insert(name);
        }
        visit::visit_expr_path(self, n);
    }
    fn visit_expr_method_call(&mut self, n: &'ast syn::ExprMethodCall) {
        self.mutates |= matches!(
            n.method.to_string().as_str(),
            "set"
                | "replace"
                | "store"
                | "swap"
                | "clear"
                | "take"
                | "push"
                | "pop"
                | "insert"
                | "remove"
                | "fetch_add"
                | "fetch_sub"
        );
        visit::visit_expr_method_call(self, n);
    }
}
fn widget_app_expr(expr: &syn::Expr) -> bool {
    struct App(bool);
    impl<'a> Visit<'a> for App {
        fn visit_expr_path(&mut self, n: &'a syn::ExprPath) {
            self.0 |= has(&n.path, "WidgetApp");
            visit::visit_expr_path(self, n);
        }
    }
    let mut app = App(false);
    app.visit_expr(expr);
    app.0
}
fn widget_app_argument(expr: &syn::Expr, known: &BTreeSet<String>) -> bool {
    widget_app_expr(expr)
        || match expr {
            syn::Expr::Path(path) => known.contains(&tail(&path.path)),
            syn::Expr::MethodCall(call) => widget_app_argument(&call.receiver, known),
            syn::Expr::Paren(value) => widget_app_argument(&value.expr, known),
            syn::Expr::Reference(value) => widget_app_argument(&value.expr, known),
            _ => false,
        }
}
struct LocalKeys(std::collections::BTreeMap<String, String>, BTreeSet<String>);
fn slot_literals(expr: &syn::Expr) -> Vec<String> {
    match expr {
        syn::Expr::Reference(reference) => slot_literals(&reference.expr),
        syn::Expr::Index(index) => slot_literals(&index.expr),
        syn::Expr::Array(array) => array.elems.iter().filter_map(relevant_literal).collect(),
        _ => Vec::new(),
    }
}
impl<'ast> Visit<'ast> for LocalKeys {
    fn visit_local(&mut self, n: &'ast syn::Local) {
        if let (syn::Pat::Ident(name), Some(init)) = (&n.pat, &n.init) {
            if let Some(value) = relevant_literal(&init.expr) {
                self.0.insert(name.ident.to_string(), value);
            }
            if widget_app_argument(&init.expr, &self.1) {
                self.1.insert(name.ident.to_string());
            }
        }
        visit::visit_local(self, n);
    }
}
struct Scan<'a> {
    file: &'a str,
    owner: String,
    in_test: bool,
    body: bool,
    instance: bool,
    crossing: bool,
    native_roles: bool,
    rows: Vec<Row>,
    symbols: Symbols,
    local_keys: std::collections::BTreeMap<String, String>,
    widget_apps: BTreeSet<String>,
}
impl Scan<'_> {
    fn row(&mut self, kind: &str, span: proc_macro2::Span, detail: impl Into<String>) {
        self.rows.push(Row {
            kind: kind.into(),
            file: self.file.into(),
            line: span.start().line,
            column: span.start().column,
            end_line: span.end().line,
            end_column: span.end().column,
            source_test: self.in_test || test_lane(self.file),
            owner: self.owner.clone(),
            detail: detail.into(),
        });
    }
    fn fn_begin(
        &mut self,
        sig: &syn::Signature,
        attrs: &[syn::Attribute],
        public: bool,
        block: &syn::Block,
    ) {
        self.owner = sig.ident.to_string();
        self.body = true;
        self.in_test |= cfg_test(attrs) || attrs.iter().any(|a| a.path().is_ident("test"));
        self.crossing = !public
            && !self.in_test
            && sig
                .inputs
                .iter()
                .any(|arg| matches!(arg,syn::FnArg::Typed(arg) if event_type(&arg.ty)))
            && matches!(&sig.output,syn::ReturnType::Type(_,ty) if event_type(ty));
        self.native_roles = false;
        self.instance = sig
            .inputs
            .iter()
            .any(|a| matches!(a, syn::FnArg::Receiver(_)));
        let n = sig.ident.to_string();
        if self.file == "crates/openapp-platform/src/headless.rs"
            && matches!(
                n.as_str(),
                "tick_n" | "dispatch_and_tick" | "run_until" | "advance_until"
            )
        {
            self.row("retired-frame-door", sig.ident.span(), n.clone());
        }
        if (self.in_test || test_lane(self.file))
            && !attrs.iter().any(|a| a.path().is_ident("test"))
        {
            struct Frames {
                frames: bool,
                convergence: bool,
                observes: bool,
                loop_depth: usize,
            }
            impl<'a> Visit<'a> for Frames {
                fn visit_expr_for_loop(&mut self, c: &'a syn::ExprForLoop) {
                    self.loop_depth += 1;
                    visit::visit_expr_for_loop(self, c);
                    self.loop_depth -= 1;
                }
                fn visit_expr_while(&mut self, c: &'a syn::ExprWhile) {
                    self.loop_depth += 1;
                    visit::visit_expr_while(self, c);
                    self.loop_depth -= 1;
                }
                fn visit_expr_loop(&mut self, c: &'a syn::ExprLoop) {
                    self.loop_depth += 1;
                    visit::visit_expr_loop(self, c);
                    self.loop_depth -= 1;
                }
                fn visit_expr_closure(&mut self, _: &'a syn::ExprClosure) {} // callback ownership is inspected at its own call sites
                fn visit_item_fn(&mut self, _: &'a syn::ItemFn) {} // nested definitions have their own census rows
                fn visit_expr_method_call(&mut self, c: &'a syn::ExprMethodCall) {
                    self.frames |= matches!(
                        c.method.to_string().as_str(),
                        "tick"
                            | "tick_n"
                            | "advance"
                            | "advance_live"
                            | "tick_until_idle"
                            | "settle"
                            | "draw"
                            | "layout"
                    );
                    visit::visit_expr_method_call(self, c);
                }
                fn visit_expr_if(&mut self, c: &'a syn::ExprIf) {
                    struct Condition(bool);
                    impl<'a> Visit<'a> for Condition {
                        fn visit_expr_path(&mut self, p: &'a syn::ExprPath) {
                            self.0 |= has(&p.path, "NextWake");
                            visit::visit_expr_path(self, p);
                        }
                        fn visit_expr_field(&mut self, p: &'a syn::ExprField) {
                            self.0 |= matches!(&p.member,syn::Member::Named(name) if name=="painted" || name=="wake");
                            visit::visit_expr_field(self, p);
                        }
                        fn visit_expr_method_call(&mut self, p: &'a syn::ExprMethodCall) {
                            self.0 |= p.method.to_string().contains("animating");
                            visit::visit_expr_method_call(self, p);
                        }
                        fn visit_macro(&mut self, p: &'a syn::Macro) {
                            self.0 |= p.tokens.to_string().contains("NextWake");
                        }
                    }
                    struct Stops(bool);
                    impl<'a> Visit<'a> for Stops {
                        fn visit_expr_break(&mut self, _: &'a syn::ExprBreak) {
                            self.0 = true;
                        }
                        fn visit_expr_return(&mut self, _: &'a syn::ExprReturn) {
                            self.0 = true;
                        }
                    }
                    let mut condition = Condition(false);
                    condition.visit_expr(&c.cond);
                    let mut stops = Stops(false);
                    stops.visit_block(&c.then_branch);
                    self.convergence |= self.loop_depth > 0 && condition.0 && stops.0;
                    visit::visit_expr_if(self, c);
                }
                fn visit_macro(&mut self, c: &'a syn::Macro) {
                    if matches!(tail(&c.path).as_str(), "assert" | "assert_eq" | "assert_ne") {
                        if let Ok(args)=syn::punctuated::Punctuated::<syn::Expr,syn::Token![,]>::parse_terminated.parse2(c.tokens.clone()) {
                            struct Reads(bool);impl<'a> Visit<'a> for Reads {fn visit_expr_method_call(&mut self,c:&'a syn::ExprMethodCall){self.0 |= !matches!(c.method.to_string().as_str(),"tick"|"advance"|"settle");visit::visit_expr_method_call(self,c);}}
                            let mut reads=Reads(false);for arg in args.iter().take(2){reads.visit_expr(arg);}self.observes |= reads.0;
                        }
                    }
                }
            }
            let mut frames = Frames {
                frames: false,
                convergence: false,
                observes: false,
                loop_depth: 0,
            };
            frames.visit_block(block);
            let named = n.contains("settle")
                || n.starts_with("drain")
                || n.starts_with("idle")
                || n.contains("tick_until");
            let mutable_driver=sig.inputs.iter().any(|arg|matches!(arg,syn::FnArg::Typed(arg) if matches!(&*arg.ty,syn::Type::Reference(reference) if reference.mutability.is_some() && matches!(&*reference.elem,syn::Type::Path(path) if matches!(tail(&path.path).as_str(),"HeadlessHarness"|"Runtime"|"WidgetApp"|"H")))));
            let result = !matches!(sig.output, syn::ReturnType::Default)
                && !matches!(&sig.output,syn::ReturnType::Type(_,ty) if matches!(&**ty,syn::Type::Tuple(tuple) if tuple.elems.is_empty()));
            if frames.frames && (named || (mutable_driver && frames.convergence)) {
                // A fixture that returns measured frames/geometry or proves an
                // observable is not a convergence driver; keep both in the census,
                // only drivers are copies.
                let observer = !frames.convergence && (result || frames.observes);
                self.row(
                    if observer {
                        "frame-observation-helper"
                    } else {
                        "local-settle-helper"
                    },
                    sig.ident.span(),
                    n.clone(),
                );
            }
        }
        if legacy_lookup(&n) {
            self.row("old-lookup-door", sig.ident.span(), n.clone());
        }
        if n == "__test_set_pseudo_state_bit" || n == "set_root_pseudo_bit" {
            self.row("pseudo-door", sig.ident.span(), n.clone());
        }
        if reset_name(&n)
            && self.file.contains("/src/")
            && !attrs.iter().any(|a| a.path().is_ident("test"))
        {
            fn actual_value(expr: &syn::Expr) -> bool {
                match expr {
                    syn::Expr::Lit(_) => false,
                    syn::Expr::Return(value) => {
                        value.expr.as_ref().is_some_and(|expr| actual_value(expr))
                    }
                    syn::Expr::Block(block) => block.block.stmts.last().is_some_and(
                        |stmt| matches!(stmt,syn::Stmt::Expr(expr,None) if actual_value(expr)),
                    ),
                    _ => true,
                }
            }
            let returned_value = block
                .stmts
                .last()
                .is_some_and(|stmt| matches!(stmt,syn::Stmt::Expr(expr,_) if actual_value(expr)));
            let observation = returned_value
                && !self.instance
                && !matches!(sig.output, syn::ReturnType::Default)
                && !matches!(&sig.output,syn::ReturnType::Type(_,ty) if matches!(&**ty,syn::Type::Tuple(tuple) if tuple.elems.is_empty()));
            if observation {
                self.row("global-reset-observation", sig.ident.span(), n.clone());
            } else {
                self.row(
                    if self.instance {
                        "instance-reset-candidate"
                    } else {
                        "global-reset-candidate"
                    },
                    sig.ident.span(),
                    n.clone(),
                );
                if public {
                    self.row("public-reset-door", sig.ident.span(), n.clone());
                }
            }
        }
        if !attrs.iter().any(|a| a.path().is_ident("test"))
            && test_lane(self.file)
            && !shared_test_helpers(self.file)
            && !self.file.starts_with("crates/openapp-platform/src/")
        {
            let kind = if matches!(
                n.as_str(),
                "find_by_type" | "find_widget" | "find_first" | "widget_by"
            ) {
                Some("local-lookup-helper")
            } else if n.starts_with("click")
                || n.starts_with("mouse_")
                || matches!(
                    n.as_str(),
                    "double_click"
                        | "triple_click"
                        | "press_at"
                        | "pointer_move"
                        | "hover_at"
                        | "type_str"
                        | "type_text"
                )
            {
                Some("local-input-helper")
            } else if matches!(
                n.as_str(),
                "assert_golden" | "golden" | "check_golden" | "compare_png"
            ) {
                Some("local-golden-helper")
            } else if matches!(
                n.as_str(),
                "dump_png" | "dump_frame" | "save_png" | "write_png"
            ) {
                Some("local-dump-helper")
            } else if matches!(
                n.as_str(),
                "compare_images" | "compare_sheet" | "make_sheet" | "render_sheet" | "dump_grid"
            ) {
                Some("local-sheet-helper")
            } else {
                None
            };
            if let Some(kind) = kind {
                self.row(kind, sig.ident.span(), n.clone());
            }
        }
    }
    fn body_facts(
        &mut self,
        sig: &syn::Signature,
        block: &syn::Block,
        witness: bool,
        test_support: bool,
    ) {
        self.dump_dir_bypass(sig, block);
        if !input_effects(sig, block) {
            let at = sig.ident.span().start();
            self.rows.retain(|row| {
                !(row.kind == "local-input-helper"
                    && row.line == at.line
                    && row.column == at.column)
            });
        }
        if test_lane(self.file)
            && !self.in_test
            && !self.file.starts_with("crates/openapp-platform/src/")
            && !shared_test_helpers(self.file)
            && lookup_walk(sig, block)
        {
            self.row(
                "local-lookup-helper",
                sig.ident.span(),
                format!("{}: typed structural lookup body", sig.ident),
            );
        }
        if test_lane(self.file)
            && !self.in_test
            && !self.file.starts_with("crates/openapp-platform/src/")
            && !shared_test_helpers(self.file)
            && direct_input_wrapper(block)
        {
            let at = sig.ident.span().start();
            if !self.rows.iter().any(|row| {
                row.kind == "local-input-helper" && row.line == at.line && row.column == at.column
            }) {
                self.row(
                    "local-input-helper",
                    sig.ident.span(),
                    format!("{}: direct input wrapper body", sig.ident),
                );
            }
        }
        // Native menu commands are production reification, not test recipes.
        // Pin the actual queue and NextWake capability, not a file/function name.
        struct MenuQueue(bool);
        impl<'a> Visit<'a> for MenuQueue {
            fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
                self.0 |= matches!(&*call.func,syn::Expr::Path(path) if tail(&path.path)=="take_pending_menu_roles");
                visit::visit_expr_call(self, call);
            }
        }
        let mut queue = MenuQueue(false);
        queue.visit_block(block);
        self.native_roles = !self.in_test
            && queue.0
            && matches!(&sig.output,syn::ReturnType::Type(_,ty) if matches!(&**ty,syn::Type::Path(path) if tail(&path.path)=="NextWake"));
        let mut parameters = BTreeSet::new();
        for input in &sig.inputs {
            if let syn::FnArg::Typed(input) = input {
                if matches!(&*input.ty,syn::Type::Path(path) if has(&path.path,"WidgetApp")) {
                    if let syn::Pat::Ident(name) = &*input.pat {
                        parameters.insert(name.ident.to_string());
                    }
                }
            }
        }
        let mut keys = LocalKeys(std::collections::BTreeMap::new(), parameters);
        keys.visit_block(block);
        self.local_keys = keys.0;
        self.widget_apps = keys.1;
        if !witness
            && (test_support
                || sig.ident.to_string().contains("for_test")
                || sig.ident.to_string().starts_with("__test_support"))
        {
            let mut effects = Effects {
                globals: &self.symbols.globals,
                references: BTreeSet::new(),
                calls: BTreeSet::new(),
                mutates: false,
            };
            effects.visit_block(block);
            // Resolve private forwarding functions to a fixed point. A renamed
            // setter or a wrapper around a getter of a local static still counts.
            let mut visited = BTreeSet::new();
            let mut pending = effects.calls.clone();
            while let Some(name) = pending.pop_first() {
                if visited.insert(name.clone()) {
                    if let Some((references, calls, mutates)) = self.symbols.functions.get(&name) {
                        effects.references.extend(references.iter().cloned());
                        pending.extend(calls.iter().cloned());
                        effects.mutates |= *mutates;
                    }
                }
            }
            if effects.mutates && !effects.references.is_empty() && !self.instance {
                let mut drop_references = BTreeSet::new();
                let mut seen = BTreeSet::new();
                let mut calls = BTreeSet::from(["drop".to_owned()]);
                while let Some(name) = calls.pop_first() {
                    if seen.insert(name.clone()) {
                        if let Some((refs, next, _)) = self.symbols.functions.get(&name) {
                            drop_references.extend(refs.iter().cloned());
                            calls.extend(next.iter().cloned());
                        }
                    }
                }
                struct ReturnOwner<'a> {
                    drops: &'a BTreeSet<String>,
                    owned: bool,
                }
                impl<'a> Visit<'a> for ReturnOwner<'_> {
                    fn visit_type_path(&mut self, n: &'a syn::TypePath) {
                        self.owned |= self.drops.contains(&tail(&n.path));
                        visit::visit_type_path(self, n);
                    }
                }
                let mut returned = ReturnOwner {
                    drops: &self.symbols.drop_types,
                    owned: false,
                };
                returned.visit_return_type(&sig.output);
                let guard = returned.owned && !drop_references.is_disjoint(&effects.references);
                let borrowed_service = effects
                    .calls
                    .iter()
                    .chain(visited.iter())
                    .any(|call| self.symbols.service_accessors.contains(call));
                struct InputKinds {
                    receiver: bool,
                    signal: bool,
                }
                impl<'a> Visit<'a> for InputKinds {
                    fn visit_type_path(&mut self, n: &'a syn::TypePath) {
                        self.receiver |= has(&n.path, "Receiver");
                        self.signal |= has(&n.path, "Signal");
                        visit::visit_type_path(self, n);
                    }
                }
                let mut inputs = InputKinds {
                    receiver: false,
                    signal: false,
                };
                for input in &sig.inputs {
                    inputs.visit_fn_arg(input);
                }
                let retained_registration = inputs.receiver && inputs.signal;
                struct Exchange(bool);
                impl<'a> Visit<'a> for Exchange {
                    fn visit_expr_method_call(&mut self, n: &'a syn::ExprMethodCall) {
                        self.0 |= n.method == "replace";
                        visit::visit_expr_method_call(self, n);
                    }
                }
                let mut exchange = Exchange(false);
                exchange.visit_block(block);
                let old_value_exchange = !sig.inputs.is_empty()
                    && !matches!(sig.output, syn::ReturnType::Default)
                    && exchange.0;
                // Classify each slot, including a forwarded body that mixes a
                // retained OnceLock with resettable state. Requiring the lock
                // to be reset would violate its process-lifetime contract;
                // treating the whole mixed function as retained hides writers.
                let retained: BTreeSet<_> = effects
                    .references
                    .intersection(&self.symbols.write_once)
                    .cloned()
                    .collect();
                let resettable: BTreeSet<_> =
                    effects.references.difference(&retained).cloned().collect();
                if !retained.is_empty() {
                    self.row(
                        "retained-write-once-service",
                        sig.ident.span(),
                        retained.into_iter().collect::<Vec<_>>().join(","),
                    );
                }
                if !resettable.is_empty() {
                    self.row(
                        if old_value_exchange {
                            "owned-exchange-effects"
                        } else if guard {
                            "owned-override-effects"
                        } else if borrowed_service {
                            "borrowed-service-effects"
                        } else if retained_registration {
                            "retained-service-registration"
                        } else {
                            "test-global-write-candidate"
                        },
                        sig.ident.span(),
                        resettable.into_iter().collect::<Vec<_>>().join(","),
                    );
                }
            }
        }
    }
    /// U5-15 S1 — a test-lane fn that writes a PNG takes its directory from
    /// `openapp_env::dump_dir` (or `testkit::dump`). A fn writes a PNG when it
    /// calls a PNG writer (`dump_png`, `dump_png_annotated`, `write_png`,
    /// `save_png`, `encode_png`, `png::Encoder`, a skia `EncodedImageFormat::PNG`
    /// encode) or one of the file's own helpers that does, or when it returns a
    /// path it builds from a `.png` literal (a dump-path helper). A hard-coded
    /// `target/` / `/tmp` path, `temp_dir()` or `CARGO_TARGET_TMPDIR` in such a
    /// fn bypasses the policy (OPENAPP_DUMP_DIR no longer redirects it). Not
    /// sources: the root of a fixture directory (`tempdir_in(..)` / `new_in(..)`
    /// arguments) — a fixture, not a dump destination. A `.png` path handed to a
    /// non-writer (a tray icon, a dialog answer) is data, not a dump. A
    /// reference/capture flow (a `*CAPTURE*` / `*REFERENCE*` directory
    /// variable) is a different door and is not judged here.
    fn dump_dir_bypass(&mut self, sig: &syn::Signature, block: &syn::Block) {
        if !test_lane(self.file)
            || DUMP_POLICY_HOMES
                .iter()
                .any(|home| self.file.starts_with(home))
        {
            return;
        }
        struct Facts<'w> {
            writers: &'w BTreeSet<String>,
            writes_png: bool,
            png_literal: bool,
            capture: bool,
            sources: Vec<(proc_macro2::Span, String)>,
        }
        impl Facts<'_> {
            fn literal(&mut self, span: proc_macro2::Span, value: &str) {
                if value.contains(".png") {
                    self.png_literal = true;
                }
                if value.starts_with("target/")
                    || value.starts_with("/tmp")
                    || value.starts_with("/private/tmp")
                {
                    self.sources.push((span, format!("hard-coded \"{value}\"")));
                }
                if value == "CARGO_TARGET_TMPDIR" {
                    self.sources.push((span, "CARGO_TARGET_TMPDIR".into()));
                }
                if value.contains("CAPTURE") || value.contains("REFERENCE") {
                    self.capture = true;
                }
            }
            fn tokens(&mut self, tokens: proc_macro2::TokenStream) {
                let tokens: Vec<_> = tokens.into_iter().collect();
                for (i, t) in tokens.iter().enumerate() {
                    match t {
                        proc_macro2::TokenTree::Group(g) => self.tokens(g.stream()),
                        proc_macro2::TokenTree::Literal(l) => {
                            let text = l.to_string();
                            if let Ok(syn::Lit::Str(s)) = syn::parse_str::<syn::Lit>(&text) {
                                self.literal(l.span(), &s.value());
                            }
                        }
                        proc_macro2::TokenTree::Ident(i) if i == "temp_dir" => {
                            self.sources.push((i.span(), "temp_dir()".into()))
                        }
                        proc_macro2::TokenTree::Ident(id) if matches!(tokens.get(i+1),Some(proc_macro2::TokenTree::Group(g)) if g.delimiter()==proc_macro2::Delimiter::Parenthesis) =>
                        {
                            let name = id.to_string();
                            self.writes_png |= is_png_writer(&name) || self.writers.contains(&name);
                        }
                        _ => {}
                    }
                }
            }
        }
        impl<'a> Visit<'a> for Facts<'_> {
            fn visit_item_fn(&mut self, _: &'a syn::ItemFn) {} // nested fns have their own facts
            fn visit_expr_method_call(&mut self, c: &'a syn::ExprMethodCall) {
                let name = c.method.to_string();
                self.writes_png |= is_png_writer(&name) || self.writers.contains(&name);
                if matches!(name.as_str(), "tempdir_in" | "new_in") {
                    self.visit_expr(&c.receiver);
                    return;
                } // a fixture root
                visit::visit_expr_method_call(self, c);
            }
            fn visit_expr_call(&mut self, c: &'a syn::ExprCall) {
                if let syn::Expr::Path(p) = &*c.func {
                    let name = tail(&p.path);
                    self.writes_png |= self.writers.contains(&name);
                    if matches!(name.as_str(), "tempdir_in" | "new_in") {
                        self.visit_expr(&c.func);
                        return;
                    } // a fixture root
                }
                visit::visit_expr_call(self, c);
            }
            fn visit_expr_path(&mut self, p: &'a syn::ExprPath) {
                if is_png_writer_path(&p.path) {
                    self.writes_png = true;
                }
                if tail(&p.path) == "temp_dir" {
                    self.sources.push((
                        p.path.segments.last().unwrap().ident.span(),
                        "temp_dir()".into(),
                    ));
                }
                visit::visit_expr_path(self, p);
            }
            fn visit_lit_str(&mut self, l: &'a syn::LitStr) {
                self.literal(l.span(), &l.value());
            }
            fn visit_macro(&mut self, m: &'a syn::Macro) {
                self.tokens(m.tokens.clone());
            }
        }
        let mut facts = Facts {
            writers: &self.symbols.png_writers,
            writes_png: false,
            png_literal: false,
            capture: false,
            sources: Vec::new(),
        };
        facts.visit_block(block);
        let returns_path = matches!(&sig.output,syn::ReturnType::Type(_,ty) if matches!(&**ty,syn::Type::Path(p) if matches!(tail(&p.path).as_str(),"PathBuf"|"Path")));
        if (facts.writes_png || (returns_path && facts.png_literal)) && !facts.capture {
            let sources = std::mem::take(&mut facts.sources);
            for (span, detail) in sources {
                self.row("dump-dir-bypass", span, detail);
            }
        }
    }
    fn event_path(&self, path: &syn::Path) -> bool {
        has(path, "UiEvent")
            || path
                .segments
                .iter()
                .any(|s| self.symbols.events.contains(&s.ident.to_string()))
    }
    fn env_value(&self, expr: &syn::Expr) -> Option<String> {
        relevant_literal(expr).or_else(|| {
            if let syn::Expr::Path(p) = expr {
                self.local_keys
                    .get(&tail(&p.path))
                    .or_else(|| self.symbols.env_keys.get(&tail(&p.path)))
                    .cloned()
            } else {
                None
            }
        })
    }
    fn call(
        &mut self,
        path: &syn::Path,
        args: &syn::punctuated::Punctuated<syn::Expr, syn::Token![,]>,
    ) {
        let n = tail(path);
        let span = path.segments.last().unwrap().ident.span();
        if self.body
            && (test_lane(self.file) || self.in_test)
            && matches!(
                n.as_str(),
                "__test_set_pseudo_state_bit" | "set_root_pseudo_bit"
            )
        {
            self.row("pseudo-call", span, n.clone());
        }
        if legacy_lookup(&n) {
            self.row("lookup-call", span, n.clone());
        }
        if self.event_path(path)
            && matches!(
                n.as_str(),
                "TextInput" | "MouseDown" | "MouseMove" | "KeyDown"
            )
        {
            self.row("event-construction", span, n.clone());
        }
        if has(path, "HeadlessHarness") && matches!(n.as_str(), "new" | "with_scale_factor") {
            self.row("raw-mount-candidate", span, n.clone());
            if args
                .first()
                .is_some_and(|a| widget_app_argument(a, &self.widget_apps))
            {
                self.row("raw-widget-mount", span, n.clone());
            }
        }
        if matches!(n.as_str(), "var" | "var_os" | "env_flag") {
            if let Some(value) = args.first().and_then(|e| self.env_value(e)) {
                if value == "UPDATE_GOLDENS" {
                    self.row("golden-env-read", span, value);
                } else if value.starts_with("OPENAPP_DUMP") {
                    self.row("dump-env-read", span, value);
                }
                // U5-15 S1 — a private dump directory by its name's shape (`*_OUT`,
                // `*DUMP_DIR*`); `openapp_env::dump_dir` (OPENAPP_DUMP_DIR) is the one policy.
                else if value.ends_with("_OUT") || value.contains("DUMP_DIR") {
                    self.row("private-dump-env", span, value);
                }
            }
        }
    }
    fn macro_fallback(&mut self, tokens: proc_macro2::TokenStream) {
        let ts: Vec<_> = tokens.into_iter().collect();
        for (i, t) in ts.iter().enumerate() {
            if let proc_macro2::TokenTree::Ident(id) = t {
                if matches!(
                    id.to_string().as_str(),
                    "tick_n" | "dispatch_and_tick" | "advance_until"
                ) && matches!(i.checked_sub(1).and_then(|p|ts.get(p)),Some(proc_macro2::TokenTree::Punct(p)) if p.as_char()=='.')
                    && matches!(ts.get(i+1),Some(proc_macro2::TokenTree::Group(g)) if g.delimiter()==proc_macro2::Delimiter::Parenthesis)
                {
                    self.row("retired-frame-macro-candidate", id.span(), id.to_string());
                }
                if matches!(
                    id.to_string().as_str(),
                    "__test_set_pseudo_state_bit" | "set_root_pseudo_bit"
                ) && matches!(ts.get(i+1),Some(proc_macro2::TokenTree::Group(g)) if g.delimiter()==proc_macro2::Delimiter::Parenthesis)
                {
                    self.row("pseudo-macro-candidate", id.span(), id.to_string());
                }
                if id == "UiEvent"
                    && matches!(ts.get(i+3),Some(proc_macro2::TokenTree::Ident(v)) if matches!(v.to_string().as_str(),"MouseDown" | "MouseUp" | "MouseMove" | "KeyDown" | "KeyUp" | "TextInput"))
                {
                    self.row(
                        "event-macro-candidate",
                        id.span(),
                        "unparsed macro: classify construction versus pattern",
                    );
                }
            }
            if let proc_macro2::TokenTree::Group(g) = t {
                if g.delimiter() == proc_macro2::Delimiter::Brace {
                    if let Ok(block) =
                        syn::parse2::<syn::Block>(proc_macro2::TokenStream::from(t.clone()))
                    {
                        self.visit_block(&block);
                        continue;
                    }
                }
                self.macro_fallback(g.stream());
            }
        }
    }
}
impl<'ast> Visit<'ast> for Scan<'_> {
    fn visit_item_mod(&mut self, n: &'ast syn::ItemMod) {
        let saved = self.in_test;
        self.in_test |= n.ident == "tests" || cfg_test(&n.attrs);
        visit::visit_item_mod(self, n);
        self.in_test = saved;
    }
    fn visit_item_fn(&mut self, n: &'ast syn::ItemFn) {
        let saved = (
            self.owner.clone(),
            self.in_test,
            self.body,
            self.instance,
            self.crossing,
            self.native_roles,
            self.local_keys.clone(),
            self.widget_apps.clone(),
        );
        self.fn_begin(
            &n.sig,
            &n.attrs,
            matches!(n.vis, syn::Visibility::Public(_)),
            &n.block,
        );
        self.body_facts(&n.sig,&n.block,n.attrs.iter().any(|a|a.path().is_ident("test")),n.attrs.iter().any(|a|matches!(&a.meta,syn::Meta::List(list) if list.tokens.to_string().contains("__test-support"))));
        visit::visit_item_fn(self, n);
        (
            self.owner,
            self.in_test,
            self.body,
            self.instance,
            self.crossing,
            self.native_roles,
            self.local_keys,
            self.widget_apps,
        ) = saved;
    }
    fn visit_impl_item_fn(&mut self, n: &'ast syn::ImplItemFn) {
        let saved = (
            self.owner.clone(),
            self.in_test,
            self.body,
            self.instance,
            self.crossing,
            self.native_roles,
            self.local_keys.clone(),
            self.widget_apps.clone(),
        );
        self.fn_begin(
            &n.sig,
            &n.attrs,
            matches!(n.vis, syn::Visibility::Public(_)),
            &n.block,
        );
        self.body_facts(&n.sig,&n.block,n.attrs.iter().any(|a|a.path().is_ident("test")),n.attrs.iter().any(|a|matches!(&a.meta,syn::Meta::List(list) if list.tokens.to_string().contains("__test-support"))));
        visit::visit_impl_item_fn(self, n);
        (
            self.owner,
            self.in_test,
            self.body,
            self.instance,
            self.crossing,
            self.native_roles,
            self.local_keys,
            self.widget_apps,
        ) = saved;
    }
    fn visit_expr_method_call(&mut self, n: &'ast syn::ExprMethodCall) {
        let name = n.method.to_string();
        if matches!(
            name.as_str(),
            "tick_n" | "dispatch_and_tick" | "advance_until"
        ) {
            self.row("retired-frame-call", n.span(), name.clone());
        }
        if name == "install" {
            struct Canonical(bool);
            impl<'a> Visit<'a> for Canonical {
                fn visit_expr_path(&mut self, path: &'a syn::ExprPath) {
                    self.0 |= has(&path.path, "MountSpec");
                    visit::visit_expr_path(self, path);
                }
            }
            let mut canonical = Canonical(false);
            canonical.visit_expr(&n.receiver);
            if canonical.0 {
                self.row(
                    "canonical-mount-call",
                    n.method.span(),
                    "MountSpec::install",
                );
            }
        }
        if (test_lane(self.file) || self.in_test)
            && matches!(
                name.as_str(),
                "__test_set_pseudo_state_bit" | "set_root_pseudo_bit"
            )
        {
            self.row("pseudo-call", n.method.span(), name.clone());
        }
        if legacy_lookup(&name) {
            self.row("lookup-call", n.method.span(), name);
        }
        visit::visit_expr_method_call(self, n);
    }
    fn visit_expr_call(&mut self, n: &'ast syn::ExprCall) {
        if self.owner == "register_resets"
            && matches!(&*n.func,syn::Expr::Path(path) if has(&path.path,"Reset") && tail(&path.path)=="new")
        {
            if let Some(syn::Expr::Path(path)) = n.args.iter().nth(2) {
                let slots = self
                    .symbols
                    .slot_arrays
                    .get(&tail(&path.path))
                    .cloned()
                    .unwrap_or_default();
                for slot in slots {
                    self.row("reset-slot-registration", n.span(), slot);
                }
            }
            if let Some(syn::Expr::Reference(reference)) = n.args.iter().nth(2) {
                if let syn::Expr::Array(array) = &*reference.expr {
                    for slot in &array.elems {
                        if let Some(slot) = relevant_literal(slot) {
                            self.row("reset-slot-registration", n.span(), slot);
                        }
                    }
                }
            }
        }
        if let syn::Expr::Path(p) = &*n.func {
            self.call(&p.path, &n.args);
        }
        visit::visit_expr_call(self, n);
    }
    fn visit_expr_struct(&mut self, n: &'ast syn::ExprStruct) {
        let name = tail(&n.path);
        if self.event_path(&n.path)
            && matches!(
                name.as_str(),
                "MouseDown" | "MouseUp" | "MouseMove" | "KeyDown" | "KeyUp" | "TextInput"
            )
        {
            let copied=self.crossing && n.fields.iter().all(|field|matches!(&field.member,syn::Member::Named(member) if copies_field(&field.expr,&member.to_string())));
            let native=self.native_roles && name=="KeyDown" && n.fields.iter().any(|field|matches!(&field.member,syn::Member::Named(member) if member=="key") && matches!(&field.expr,syn::Expr::MethodCall(call) if call.method=="clone" && matches!(&*call.receiver,syn::Expr::Field(field) if matches!(&field.member,syn::Member::Named(member) if member=="key"))));
            self.row(
                if copied {
                    "production-event-reconstruction"
                } else if native {
                    "production-menu-reification"
                } else {
                    "event-construction"
                },
                n.span(),
                name,
            );
        }
        visit::visit_expr_struct(self, n);
    }
    fn visit_expr_path(&mut self, n: &'ast syn::ExprPath) {
        if self.owner == "register_resets" && reset_name(&tail(&n.path)) {
            self.row(
                "reset-registration",
                n.path.segments.last().unwrap().ident.span(),
                tail(&n.path),
            );
        }
        visit::visit_expr_path(self, n);
    }
    fn visit_macro(&mut self, n: &'ast syn::Macro) {
        // Do not turn pattern-only matches!/assert_matches! into constructors.
        if matches!(tail(&n.path).as_str(), "matches" | "assert_matches") {
            let parser = |input: syn::parse::ParseStream<'_>| -> syn::Result<syn::Expr> {
                let expr = input.parse()?;
                input.parse::<syn::Token![,]>()?;
                let _ = input.parse::<proc_macro2::TokenStream>()?;
                Ok(expr)
            };
            if let Ok(e) = parser.parse2(n.tokens.clone()) {
                self.visit_expr(&e);
                return;
            }
        }
        if let Ok(exprs) =
            syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
                .parse2(n.tokens.clone())
        {
            for e in &exprs {
                self.visit_expr(e);
            }
            return;
        }
        if let Ok(file) = syn::parse2::<syn::File>(n.tokens.clone()) {
            self.visit_file(&file);
            return;
        }
        let group = proc_macro2::Group::new(proc_macro2::Delimiter::Brace, n.tokens.clone());
        if let Ok(block) = syn::parse2::<syn::Block>(proc_macro2::TokenStream::from(
            proc_macro2::TokenTree::Group(group),
        )) {
            self.visit_block(&block);
            return;
        }
        self.macro_fallback(n.tokens.clone());
    }
}
pub fn inspect(file: &str, text: &str) -> Vec<Row> {
    let parsed =
        syn::parse_file(text).unwrap_or_else(|e| panic!("{file}: source census cannot parse: {e}"));
    let mut symbols = Symbols::default();
    symbols.visit_file(&parsed);
    struct Functions<'a> {
        drop_types: BTreeSet<String>,
        service_accessors: BTreeSet<String>,
        globals: &'a BTreeSet<String>,
        items: std::collections::BTreeMap<String, (BTreeSet<String>, BTreeSet<String>, bool)>,
    }
    impl<'a> Functions<'a> {
        fn record(&mut self, sig: &syn::Signature, block: &syn::Block) {
            struct Types {
                static_reference: bool,
                mutex: bool,
            }
            impl<'a> Visit<'a> for Types {
                fn visit_type_reference(&mut self, n: &'a syn::TypeReference) {
                    self.static_reference |=
                        n.lifetime.as_ref().is_some_and(|l| l.ident == "static");
                    visit::visit_type_reference(self, n);
                }
                fn visit_type_path(&mut self, n: &'a syn::TypePath) {
                    self.mutex |= has(&n.path, "Mutex");
                    visit::visit_type_path(self, n);
                }
            }
            let mut types = Types {
                static_reference: false,
                mutex: false,
            };
            types.visit_return_type(&sig.output);
            if types.static_reference && types.mutex {
                self.service_accessors.insert(sig.ident.to_string());
            }
            let mut effects = Effects {
                globals: self.globals,
                references: BTreeSet::new(),
                calls: BTreeSet::new(),
                mutates: false,
            };
            effects.visit_block(block);
            let item = self.items.entry(sig.ident.to_string()).or_default();
            item.0.extend(effects.references);
            item.1.extend(effects.calls);
            item.2 |= effects.mutates;
        }
    }
    impl<'ast> Visit<'ast> for Functions<'_> {
        fn visit_item_impl(&mut self, n: &'ast syn::ItemImpl) {
            if n.trait_
                .as_ref()
                .is_some_and(|(_, path, _)| tail(path) == "Drop")
            {
                if let syn::Type::Path(path) = &*n.self_ty {
                    self.drop_types.insert(tail(&path.path));
                }
            }
            visit::visit_item_impl(self, n);
        }
        fn visit_item_fn(&mut self, n: &'ast syn::ItemFn) {
            if !n.attrs.iter().any(|a| a.path().is_ident("test")) {
                self.record(&n.sig, &n.block);
            }
            visit::visit_item_fn(self, n);
        }
        fn visit_impl_item_fn(&mut self, n: &'ast syn::ImplItemFn) {
            self.record(&n.sig, &n.block);
            visit::visit_impl_item_fn(self, n);
        }
    }
    struct SlotArrays(std::collections::BTreeMap<String, Vec<String>>);
    impl<'a> Visit<'a> for SlotArrays {
        fn visit_local(&mut self, n: &'a syn::Local) {
            if let (syn::Pat::Ident(name), Some(init)) = (&n.pat, &n.init) {
                self.0
                    .entry(name.ident.to_string())
                    .or_default()
                    .extend(slot_literals(&init.expr));
            }
            visit::visit_local(self, n);
        }
    }
    let mut arrays = SlotArrays(std::collections::BTreeMap::new());
    arrays.visit_file(&parsed);
    symbols.slot_arrays = arrays.0;
    let mut functions = Functions {
        drop_types: BTreeSet::new(),
        service_accessors: BTreeSet::new(),
        globals: &symbols.globals,
        items: std::collections::BTreeMap::new(),
    };
    functions.visit_file(&parsed);
    symbols.drop_types = functions.drop_types;
    symbols.functions = functions.items;
    symbols.service_accessors = functions.service_accessors;
    let mut scan = Scan {
        symbols,
        local_keys: std::collections::BTreeMap::new(),
        widget_apps: BTreeSet::new(),
        file,
        owner: "<module>".into(),
        in_test: false,
        body: false,
        instance: false,
        crossing: false,
        native_roles: false,
        rows: Vec::new(),
    };
    scan.visit_file(&parsed);
    delegating_input_helpers(file, &parsed, &mut scan.rows);
    scan.rows
}

/// w6-05b1 — a function that only computes a target and hands it to a local
/// input helper of the same file (`press_row` → `press`) is that helper again.
/// Found to a fixpoint over the file's `local-input-helper` rows.
fn delegating_input_helpers(file: &str, parsed: &syn::File, rows: &mut Vec<Row>) {
    if !test_lane(file)
        || file.starts_with("crates/openapp-platform/src/")
        || shared_test_helpers(file)
    {
        return;
    }
    struct Fns(Vec<(syn::Ident, syn::Block, bool)>);
    impl<'a> Visit<'a> for Fns {
        fn visit_item_fn(&mut self, n: &'a syn::ItemFn) {
            self.0.push((
                n.sig.ident.clone(),
                (*n.block).clone(),
                cfg_test(&n.attrs) || n.attrs.iter().any(|a| a.path().is_ident("test")),
            ));
            visit::visit_item_fn(self, n);
        }
        fn visit_impl_item_fn(&mut self, n: &'a syn::ImplItemFn) {
            self.0.push((
                n.sig.ident.clone(),
                n.block.clone(),
                n.attrs.iter().any(|a| a.path().is_ident("test")),
            ));
            visit::visit_impl_item_fn(self, n);
        }
    }
    let mut fns = Fns(Vec::new());
    fns.visit_file(parsed);
    let delegate = |expr: &syn::Expr| -> Option<String> {
        match expr {
            syn::Expr::MethodCall(call) if matches!(&*call.receiver,syn::Expr::Path(path) if path.path.is_ident("self")) => {
                Some(call.method.to_string())
            }
            syn::Expr::Call(call) => match &*call.func {
                syn::Expr::Path(path) if path.path.segments.len() == 1 => Some(tail(&path.path)),
                _ => None,
            },
            _ => None,
        }
    };
    loop {
        let helpers: BTreeSet<String> = rows
            .iter()
            .filter(|row| row.kind == "local-input-helper" && row.file == file)
            .map(|row| row.owner.clone())
            .collect();
        let mut added = false;
        for (ident, block, test) in &fns.0 {
            let name = ident.to_string();
            // w5-198: no statement cap: any run of bindings
            // that ends by delegating is the helper again.
            if *test || helpers.contains(&name) || block.stmts.is_empty() {
                continue;
            }
            let (last, rest) = block.stmts.split_last().unwrap();
            let target = match last {
                syn::Stmt::Expr(expr, _) => delegate(expr),
                _ => None,
            };
            let Some(target) = target.filter(|t| helpers.contains(t)) else {
                continue;
            };
            if !rest.iter().all(|stmt| matches!(stmt, syn::Stmt::Local(_))) {
                continue;
            }
            let at = ident.span();
            rows.push(Row {
                kind: "local-input-helper".into(),
                file: file.into(),
                line: at.start().line,
                column: at.start().column,
                end_line: at.end().line,
                end_column: at.end().column,
                source_test: true,
                owner: name.clone(),
                detail: format!("{name}: delegates to the local input helper `{target}`"),
            });
            added = true;
        }
        if !added {
            break;
        }
    }
}
pub fn census() -> &'static [Row] {
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let root = root();
        let output = std::process::Command::new("git")
            .args([
                "ls-files", "-z", "--", "crates", "examples", "tests", "xtask",
            ])
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(output.status.success(), "git ls-files failed");
        let mut files = Vec::new();
        for path in output.stdout.split(|b| *b == 0).filter(|b| !b.is_empty()) {
            let path = std::str::from_utf8(path).unwrap();
            if !path.ends_with(".rs") {
                continue;
            }
            let text = std::fs::read_to_string(root.join(path)).unwrap();
            files.push((path.to_owned(), text));
        }
        assert!(
            files.len() > 1000,
            "census lost its repository scope: {}",
            files.len()
        );
        // Every test is its own process: they share one scan of the repository.
        let found = xtask::scan_store::scan_files(
            &Path::new(env!("CARGO_TARGET_TMPDIR")).join("w606-source-census.json"),
            &[
                include_str!("w606_source_census.rs"),
                &std::fs::read_to_string(root.join("Cargo.lock")).unwrap(),
            ],
            &files,
            |path, text| serde_json::to_value(inspect(path, text)).unwrap(),
        )
        .unwrap();
        let mut rows: Vec<Row> = found
            .into_iter()
            .flat_map(|rows| serde_json::from_value::<Vec<Row>>(rows).unwrap())
            .collect();
        rows.sort();
        rows
    })
}
pub fn select(kinds: &[&str], predicate: impl Fn(&Row) -> bool) -> Vec<String> {
    census()
        .iter()
        .filter(|r| kinds.contains(&r.kind.as_str()) && predicate(r))
        .map(Row::display)
        .collect()
}
pub fn no_findings(card: &str, rows: Vec<String>) {
    assert!(
        rows.is_empty(),
        "{card}: {} current findings; no baseline exemptions:\n{}",
        rows.len(),
        rows.join("\n")
    );
}
pub fn definitions(path: &str) -> BTreeSet<String> {
    struct Names(BTreeSet<String>);
    impl<'a> Visit<'a> for Names {
        fn visit_item_fn(&mut self, n: &'a syn::ItemFn) {
            self.0.insert(n.sig.ident.to_string());
            visit::visit_item_fn(self, n);
        }
        fn visit_impl_item_fn(&mut self, n: &'a syn::ImplItemFn) {
            self.0.insert(n.sig.ident.to_string());
            visit::visit_impl_item_fn(self, n);
        }
    }
    let p = root().join(path);
    if !p.exists() {
        return BTreeSet::new();
    }
    let mut names = Names(BTreeSet::new());
    names.visit_file(&syn::parse_file(&std::fs::read_to_string(p).unwrap()).unwrap());
    names.0
}
pub fn require_definitions(card: &str, path: &str, names: &[&str]) {
    let defs = definitions(path);
    let absent: Vec<_> = names
        .iter()
        .filter(|n| !defs.contains(**n))
        .copied()
        .collect();
    assert!(
        absent.is_empty(),
        "{card}: {path} missing shared definitions {absent:?}"
    );
}
