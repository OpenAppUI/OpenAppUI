//! w4-05 RED: an open three-point polyline sent to stroke_path is a second
//! check/chevron renderer beside the shared OpenIcon glyph door.
//! Parse executable Rust (comments cannot satisfy or trip the witness).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};

fn stripped(expr: &syn::Expr) -> &syn::Expr {
    match expr {
        syn::Expr::Reference(e) => stripped(&e.expr),
        syn::Expr::Paren(e) => stripped(&e.expr),
        syn::Expr::Group(e) => stripped(&e.expr),
        _ => expr,
    }
}

fn open_three_point_path(expr: &syn::Expr) -> bool {
    let mut expr = stripped(expr);
    for name in ["build", "line_to", "line_to", "move_to"] {
        let syn::Expr::MethodCall(call) = expr else {
            return false;
        };
        if call.method != name {
            return false;
        }
        expr = stripped(&call.receiver);
    }
    let syn::Expr::Call(call) = expr else {
        return false;
    };
    let syn::Expr::Path(path) = &*call.func else {
        return false;
    };
    let mut segments = path.path.segments.iter().rev();
    segments.next().is_some_and(|s| s.ident == "new")
        && segments.next().is_some_and(|s| s.ident == "PathBuilder")
}

#[derive(Default)]
struct Shape(bool);
impl<'ast> Visit<'ast> for Shape {
    fn visit_expr(&mut self, expr: &'ast syn::Expr) {
        self.0 |= open_three_point_path(expr);
        visit::visit_expr(self, expr);
    }
}

#[derive(Default)]
struct Body {
    scopes: Vec<BTreeMap<String, bool>>,
    strokes: usize,
}
impl Body {
    fn bound_shape(&self, expr: &syn::Expr) -> bool {
        let expr = stripped(expr);
        if open_three_point_path(expr) {
            return true;
        }
        let name = match expr {
            syn::Expr::Path(p) => p.path.get_ident(),
            syn::Expr::Call(c) => match stripped(&c.func) {
                syn::Expr::Path(p) => p.path.get_ident(),
                _ => None,
            },
            _ => None,
        };
        name.and_then(|n| self.scopes.iter().rev().find_map(|s| s.get(&n.to_string())))
            .copied()
            .unwrap_or(false)
    }
}
impl<'ast> Visit<'ast> for Body {
    fn visit_block(&mut self, block: &'ast syn::Block) {
        self.scopes.push(BTreeMap::new());
        visit::visit_block(self, block);
        self.scopes.pop();
    }
    fn visit_local(&mut self, local: &'ast syn::Local) {
        if let syn::Pat::Ident(binding) = &local.pat {
            let mut shape = Shape::default();
            if let Some(init) = &local.init {
                shape.visit_expr(&init.expr);
            }
            if let Some(scope) = self.scopes.last_mut() {
                scope.insert(binding.ident.to_string(), shape.0);
            }
        }
        visit::visit_local(self, local);
    }
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "stroke_path"
            && call.args.first().is_some_and(|arg| self.bound_shape(arg))
        {
            self.strokes += 1;
        }
        visit::visit_expr_method_call(self, call);
    }
}

fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && attr
                .parse_args::<syn::Path>()
                .is_ok_and(|p| p.is_ident("test"))
    })
}

#[derive(Default)]
struct Functions {
    owner: String,
    findings: Vec<String>,
}
impl Functions {
    fn inspect(&mut self, name: &syn::Ident, body: &syn::Block) {
        let mut scan = Body::default();
        scan.visit_block(body);
        if scan.strokes > 0 {
            self.findings.push(format!(
                "{}{}: {} open three-point stroke_path call(s)",
                self.owner, name, scan.strokes
            ));
        }
    }
}
impl<'ast> Visit<'ast> for Functions {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !test_only(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if test_only(&item.attrs) {
            return;
        }
        let saved = self.owner.clone();
        if let syn::Type::Path(ty) = &*item.self_ty {
            self.owner = format!("{}::", ty.path.segments.last().unwrap().ident);
        }
        visit::visit_item_impl(self, item);
        self.owner = saved;
    }
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !test_only(&item.attrs) {
            self.inspect(&item.sig.ident, &item.block);
        }
    }
    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !test_only(&item.attrs) {
            self.inspect(&item.sig.ident, &item.block);
        }
    }
}

fn findings(source: &str) -> Vec<String> {
    let syntax = syn::parse_file(source).expect("valid Rust source");
    let mut scan = Functions::default();
    scan.visit_file(&syntax);
    scan.findings
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("source directory exists") {
        let path = entry.expect("read source entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_widget_paints_a_check_or_chevron_as_a_stroke_twin() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for package in [
        "openapp-widget",
        "openapp-widgets",
        "openapp-widgets-testkit",
        "openapp-devtools",
    ] {
        rust_files(&root.join("crates").join(package).join("src"), &mut files);
    }
    files.sort();
    assert!(
        files.len() > 100,
        "source census unexpectedly empty/truncated"
    );
    let mut offenders = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("read Rust source");
        for finding in findings(&source) {
            offenders.push(format!(
                "{}::{finding}",
                file.strip_prefix(&root).unwrap().display()
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "hand-stroked glyph twins must use the shared glyph renderer:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn detector_finds_bound_and_closure_polylines_without_names_or_comments() {
    let source = r#"
        fn unnamed(p: &mut Painter) {
            let a = PathBuilder::new().move_to(a()).line_to(b()).line_to(c()).build();
            p.stroke_path(&a, &ink, &stroke);
            let b = |rect| { paint::PathBuilder::new().move_to(a()).line_to(b()).line_to(c()).build() };
            p.stroke_path(&b(rect), &ink, &stroke);
            p.stroke_path(&b(other), &ink, &stroke);
        }
    "#;
    assert_eq!(
        findings(source),
        ["unnamed: 3 open three-point stroke_path call(s)"]
    );
}

#[test]
fn detector_rejects_comments_closed_shapes_single_lines_and_shadowed_bindings() {
    let source = r#"
        // PathBuilder::new().move_to(a()).line_to(b()).line_to(c()).build(); stroke_path
        fn clean(p: &mut Painter) {
            let a = PathBuilder::new().move_to(a()).line_to(b()).line_to(c()).close().build();
            p.stroke_path(&a, &ink, &stroke);
            let b = PathBuilder::new().move_to(a()).line_to(b()).build();
            p.stroke_path(&b, &ink, &stroke);
            let hidden = PathBuilder::new().move_to(a()).line_to(b()).line_to(c()).build();
            { let hidden = another_path(); p.stroke_path(&hidden, &ink, &stroke); }
            glyph_icon::draw_glyph_icon(p, scale, OpenIcon::Check, center, side, ink, false);
        }
        #[cfg(test)] mod tests {
            fn fixture(p: &mut Painter) {
                let a = PathBuilder::new().move_to(a()).line_to(b()).line_to(c()).build();
                p.stroke_path(&a, &ink, &stroke);
            }
        }
    "#;
    assert!(findings(source).is_empty());
}
