//! **w6-05b1 — a menu's rows are the menu's items, not arena widgets.**
//!
//! Source-shape arm (AP#15): on sniff c591dad5cc `Menu` mints one `MenuRow`
//! arena child per item (`register_children`), each a `Widget` that paints its
//! own highlight from the parent's shared cell and publishes its own AX node.
//! After this card the menu is the item host of its rows (`openapp_widget::
//! items`): one painter (`paint_item`), one AX door (`items::ax_item`), and a
//! row is a value the host paints — it implements no widget trait and the menu
//! registers no row children.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::path::PathBuf;

const MENU: &str = "crates/openapp-widgets/src/menu_widget.rs";

/// The widget traits a row value must not implement.
const WIDGET_TRAITS: [&str; 3] = ["Widget", "Renderable", "Sizable"];

/// What makes `src` a row-minting menu: a widget trait implemented for
/// `MenuRow`, and a Menu registration that inserts row/unknown widgets; structural PopupWhen hosts are not rows.
fn findings(src: &str) -> Vec<String> {
    let file = syn::parse_file(src).expect("parseable source");
    let mut out = Vec::new();
    for item in &file.items {
        let syn::Item::Impl(imp) = item else { continue };
        let syn::Type::Path(self_ty) = &*imp.self_ty else {
            continue;
        };
        let Some(owner) = self_ty.path.segments.last().map(|s| s.ident.to_string()) else {
            continue;
        };
        let Some(trait_name) = imp
            .trait_
            .as_ref()
            .and_then(|(_, p, _)| p.segments.last())
            .map(|s| s.ident.to_string())
        else {
            continue;
        };
        if owner == "MenuRow" && WIDGET_TRAITS.contains(&trait_name.as_str()) {
            out.push(format!("`impl {trait_name} for MenuRow` — a menu row is an item the menu paints, not a widget"));
        }
        if owner == "Menu" && trait_name == "Widget" {
            for f in &imp.items {
                if let syn::ImplItem::Fn(f) = f {
                    if f.sig.ident == "register_children" {
                        use syn::visit::Visit;
                        fn popup_factory(expr: &syn::Expr) -> bool {
                            let syn::Expr::Call(call) = expr else {
                                return false;
                            };
                            let syn::Expr::Path(path) = &*call.func else {
                                return false;
                            };
                            let names = path
                                .path
                                .segments
                                .iter()
                                .map(|s| s.ident.to_string())
                                .collect::<Vec<_>>();
                            names.len() >= 2
                                && names[names.len() - 2] == "PopupWhen"
                                && matches!(
                                    names.last().map(String::as_str),
                                    Some("new" | "from_popup")
                                )
                        }
                        struct Nodes {
                            hosts: std::collections::BTreeSet<String>,
                            unknown: bool,
                        }
                        impl<'ast> Visit<'ast> for Nodes {
                            fn visit_local(&mut self, local: &'ast syn::Local) {
                                if let (syn::Pat::Ident(name), Some(init)) =
                                    (&local.pat, &local.init)
                                {
                                    if popup_factory(&init.expr) {
                                        self.hosts.insert(name.ident.to_string());
                                    } else {
                                        self.hosts.remove(&name.ident.to_string());
                                    }
                                }
                                syn::visit::visit_local(self, local);
                            }
                            fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
                                if matches!(
                                    call.method.to_string().as_str(),
                                    "insert" | "insert_dyn" | "insert_dyn_scoped"
                                ) {
                                    let body=call.args.first().and_then(|arg|match arg {
                                        syn::Expr::Call(boxed) if matches!(&*boxed.func,syn::Expr::Path(p) if p.path.segments.len()>=2 && p.path.segments[p.path.segments.len()-2].ident=="Box" && p.path.segments.last().is_some_and(|s|s.ident=="new"))=>boxed.args.first(),
                                        _=>Some(arg),
                                    });
                                    let host=body.is_some_and(|body|popup_factory(body)||matches!(body,syn::Expr::Path(p) if p.path.get_ident().is_some_and(|id|self.hosts.contains(&id.to_string()))));
                                    self.unknown |= !host;
                                }
                                syn::visit::visit_expr_method_call(self, call);
                            }
                        }
                        let mut nodes = Nodes {
                            hosts: Default::default(),
                            unknown: false,
                        };
                        nodes.visit_block(&f.block);
                        if nodes.unknown {
                            out.push("`Menu::register_children` inserts a row or unknown widget instead of an ordinary PopupWhen host".into());
                        }
                    }
                }
            }
        }
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=detector-witness; mechanism=the row-widget detector on synthetic source: a widget trait implemented for MenuRow and row/unknown registration are each named; real PopupWhen hosts and empty registration are not rows; a plain MenuRow struct with inherent fns, a mention in a comment and another type's Widget impl are not
#[test]
fn the_menu_row_detector_names_each_row_widget_trait() {
    let cases: [(&str, &str, usize); 10] = [
        ("widget + renderable", "struct MenuRow; impl Widget for MenuRow {} impl openapp_widget::Renderable for MenuRow {}", 2),
        ("row registration", "struct Menu; impl Widget for Menu { fn register_children(&mut self, a: &mut A) {a.insert_dyn(Box::new(MenuRow::new()));} }", 1),
        ("unknown registration", "struct Menu; impl Widget for Menu { fn register_children(&mut self, a: &mut A) {a.insert_dyn(Box::new(other()));} }", 1),
        ("ordinary popup host", "struct Menu; impl Widget for Menu { fn register_children(&mut self, a: &mut A) {let mut host=PopupWhen::from_popup(open,build);host=host.within_read(parent);a.insert_dyn(Box::new(host));} }", 0),
        ("empty registration", "struct Menu; impl Widget for Menu { fn register_children(&mut self, a: &mut A) {} }", 0),
        ("shadowed host", "struct Menu; impl Widget for Menu { fn register_children(&mut self, a: &mut A) {let host=PopupWhen::from_popup(open,build);let host=other();a.insert_dyn(Box::new(host));} }", 1),
        ("unknown wrapping host", "struct Menu; impl Widget for Menu { fn register_children(&mut self, a: &mut A) {let host=PopupWhen::from_popup(open,build);a.insert_dyn(Other::new(host));} }", 1),
        ("plain value", "struct MenuRow; impl MenuRow { fn paint(&self) {} }", 0),
        ("a comment", "// impl Widget for MenuRow {}\nstruct MenuRow;", 0),
        ("another type", "struct Other; impl Widget for Other { fn register_children(&mut self, a: &mut A) {} }", 0),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(name, src, want)| {
            let got = findings(src);
            (got.len() != *want).then(|| format!("{name}: {got:?}, want {want} finding(s)"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "[w6-05b1] the menu-row detector:\n{}",
        wrong.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=source-shape-arm; mechanism=Menu's rows are its items: MenuRow implements no Widget / Renderable / Sizable (it paints no highlight of its own and mints no AX node) and Menu registers no row children
#[test]
fn menu_rows_are_the_menus_items_not_arena_widgets() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = std::fs::read_to_string(root.join(MENU)).expect("menu source");
    assert!(
        src.contains("struct Menu "),
        "precondition: {MENU} defines Menu"
    );
    let found = findings(&src);
    assert!(
        found.is_empty(),
        "[w6-05b1] {MENU} mints its rows as widgets:\n{}",
        found.join("\n")
    );
}

/// The names of the methods `src` defines in its inherent `impl Menu` blocks.
fn menu_methods(src: &str) -> Vec<String> {
    let file = syn::parse_file(src).expect("parseable source");
    let mut out = Vec::new();
    for item in &file.items {
        let syn::Item::Impl(imp) = item else { continue };
        if imp.trait_.is_some() {
            continue;
        }
        let syn::Type::Path(self_ty) = &*imp.self_ty else {
            continue;
        };
        if self_ty
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .as_deref()
            != Some("Menu")
        {
            continue;
        }
        for member in &imp.items {
            if let syn::ImplItem::Fn(f) = member {
                out.push(f.sig.ident.to_string());
            }
        }
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=source-presence-arm; mechanism=ruling F3 — the menu's one cursor is read as `Menu::cursor_signal` (the field is `cursor_row`); the old `highlighted_signal` name is gone
#[test]
fn the_menus_cursor_is_read_as_cursor_signal() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = std::fs::read_to_string(root.join(MENU)).expect("menu source");
    let methods = menu_methods(&src);
    assert!(
        methods.iter().any(|m| m == "items"),
        "precondition: the detector sees Menu's inherent methods, got {methods:?}"
    );
    assert!(
        methods.iter().any(|m| m == "cursor_signal"),
        "[w6-05b1 F3] Menu reads its cursor as `cursor_signal`; methods: {methods:?}"
    );
    assert!(
        !methods.iter().any(|m| m == "highlighted_signal"),
        "[w6-05b1 F3] Menu still defines `highlighted_signal` — one name per host for the cursor"
    );
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=source-presence-arm; mechanism=the coordinator's ruling (a) after finals — one public getter per host for the menu's one cursor cell: `selection_signal` (a second read-only view of `cursor_row`, documented as "the authoritative selection" while it tracks hover and arrows) is gone
#[test]
fn the_menu_has_one_getter_for_its_cursor() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = std::fs::read_to_string(root.join(MENU)).expect("menu source");
    let methods = menu_methods(&src);
    assert!(
        methods.iter().any(|m| m == "cursor_signal"),
        "precondition: Menu reads its cursor as `cursor_signal`; methods: {methods:?}"
    );
    assert!(
        !methods.iter().any(|m| m == "selection_signal"),
        "[w6-05b1] Menu still defines `selection_signal` — a second getter over `cursor_row`, named a selection while it follows hover and arrows"
    );
}
