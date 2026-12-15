//! **One door from event space to widget-local space** (card `w5-68` (d)).
//!
//! Dispatch hands `handle` the pointer in the recipient's committed-bounds
//! space (G12); a widget's prepared interaction geometry is LOCAL. The one
//! conversion is `GeometryBounds::to_local` / `GeometryBounds::localize`.
//! "One door" is only true while it is the only door, so this arm forbids the
//! two spellings that are always a hand conversion:
//!
//! - a `fn window_to_local` anywhere in the widget crates (the private helpers
//!   are deleted; `DocViewTransform`'s frame-algebra leg is `window_to_view`);
//! - subtracting the ORIGIN of a rect read from a `GeometryBounds` field
//!   (`let b = self.layout_bounds.get()?; … pos.x - b.origin.x`, or the read
//!   inline), or of the ORIGIN point read off one
//!   (`let o = self.geometry_bounds.peek().map(|r| r.origin)…; pos.x - o.x`),
//!   outside the door itself.
//!
//! It does not judge region math — `pos.x - field.origin.x` against a
//! sub-rect (a colour field, a scroll track, a paged column) is not a
//! conversion and is not a `GeometryBounds` read. Whether a widget converts
//! RIGHT is the behavioural sweep's question
//! (`conf_w568_interaction_is_translation_invariant`); this arm keeps the
//! spelling honest.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use syn::visit::Visit;

/// The widget crates' sources the arm scans.
const ROOTS: [&str; 3] = [
    "crates/openapp-widgets/src",
    "crates/openapp-widget/src",
    "crates/openapp-devtools/src",
];

/// The door itself.
const DOOR: &str = "crates/openapp-widget/src/geometry.rs";

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("workspace root")
        .to_path_buf()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("readable source dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The names of the struct fields typed `GeometryBounds` (bare, qualified or
/// behind `Rc`) declared in `file`.
fn geometry_fields(file: &syn::File) -> HashSet<String> {
    struct Fields(HashSet<String>);
    impl<'a> Visit<'a> for Fields {
        fn visit_field(&mut self, f: &'a syn::Field) {
            fn names_bounds(ty: &syn::Type) -> bool {
                let syn::Type::Path(p) = ty else {
                    return false;
                };
                let Some(last) = p.path.segments.last() else {
                    return false;
                };
                if last.ident == "GeometryBounds" {
                    return true;
                }
                match &last.arguments {
                    syn::PathArguments::AngleBracketed(args) if last.ident == "Rc" => args
                        .args
                        .iter()
                        .any(|a| matches!(a, syn::GenericArgument::Type(t) if names_bounds(t))),
                    _ => false,
                }
            }
            if let (Some(name), true) = (&f.ident, names_bounds(&f.ty)) {
                self.0.insert(name.to_string());
            }
            syn::visit::visit_field(self, f);
        }
    }
    let mut v = Fields(HashSet::new());
    v.visit_file(file);
    v.0
}

/// `expr` with the value-preserving wrappers peeled: `?`, parentheses,
/// `.unwrap()`, `.unwrap_or_default()`, `.expect(..)`.
fn peel(mut expr: &syn::Expr) -> &syn::Expr {
    loop {
        expr = match expr {
            syn::Expr::Try(t) => &t.expr,
            syn::Expr::Paren(p) => &p.expr,
            syn::Expr::MethodCall(m)
                if ["unwrap", "unwrap_or_default", "expect"]
                    .contains(&m.method.to_string().as_str()) =>
            {
                &m.receiver
            }
            _ => return expr,
        };
    }
}

/// Whether `expr` reads a rect out of a `GeometryBounds` field:
/// `<…>.<field>.get() | .peek() | .require_prepared()`.
fn is_bounds_read(expr: &syn::Expr, fields: &HashSet<String>) -> bool {
    let syn::Expr::MethodCall(m) = peel(expr) else {
        return false;
    };
    if !["get", "peek", "require_prepared"].contains(&m.method.to_string().as_str()) {
        return false;
    }
    matches!(
        &*m.receiver,
        syn::Expr::Field(f) if matches!(&f.member, syn::Member::Named(n) if fields.contains(&n.to_string()))
    )
}

/// Whether `expr` reads a `GeometryBounds` field's ORIGIN point:
/// `<bounds read>.map(|r| r.origin)` (peeled of `unwrap_or_default` & co.).
fn is_origin_read(expr: &syn::Expr, fields: &HashSet<String>) -> bool {
    let syn::Expr::MethodCall(m) = peel(expr) else {
        return false;
    };
    if m.method != "map" || !is_bounds_read(&m.receiver, fields) {
        return false;
    }
    matches!(
        m.args.first(),
        Some(syn::Expr::Closure(c)) if matches!(
            &*c.body,
            syn::Expr::Field(f) if matches!(&f.member, syn::Member::Named(n) if n == "origin")
        )
    )
}

/// The identifier a `let` / `if let` pattern binds the whole value to
/// (`b`, `Some(b)`, `mut b`).
fn bound_ident(pat: &syn::Pat) -> Option<String> {
    match pat {
        syn::Pat::Ident(i) => Some(i.ident.to_string()),
        syn::Pat::Type(t) => bound_ident(&t.pat),
        syn::Pat::TupleStruct(ts) if ts.elems.len() == 1 => bound_ident(&ts.elems[0]),
        _ => None,
    }
}

struct Scan<'f> {
    fields: &'f HashSet<String>,
    file: String,
    func: String,
    bound: HashSet<String>,
    findings: Vec<String>,
}

impl Scan<'_> {
    fn bind(&mut self, pat: &syn::Pat, init: &syn::Expr) {
        if let Some(name) = bound_ident(pat) {
            // `R:` a bound RECT, `O:` a bound ORIGIN point.
            self.bound.remove(&format!("R:{name}"));
            self.bound.remove(&format!("O:{name}"));
            if is_bounds_read(init, self.fields) {
                self.bound.insert(format!("R:{name}"));
            } else if is_origin_read(init, self.fields) {
                self.bound.insert(format!("O:{name}"));
            }
        }
    }

    fn enter_fn(&mut self, name: &syn::Ident) -> (String, HashSet<String>) {
        if name == "window_to_local" {
            self.findings.push(format!(
                "{}: a `fn window_to_local` (a private conversion helper — use \
                 `GeometryBounds::to_local`)",
                self.file
            ));
        }
        (
            std::mem::replace(&mut self.func, name.to_string()),
            std::mem::take(&mut self.bound),
        )
    }
}

impl<'a> Visit<'a> for Scan<'_> {
    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        let saved = self.enter_fn(&f.sig.ident);
        syn::visit::visit_item_fn(self, f);
        (self.func, self.bound) = saved;
    }

    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        let saved = self.enter_fn(&f.sig.ident);
        syn::visit::visit_impl_item_fn(self, f);
        (self.func, self.bound) = saved;
    }

    fn visit_local(&mut self, l: &'a syn::Local) {
        if let Some(init) = &l.init {
            self.visit_expr(&init.expr);
            self.bind(&l.pat, &init.expr);
            if let Some((_, diverge)) = &init.diverge {
                self.visit_expr(diverge);
            }
        }
    }

    fn visit_expr_let(&mut self, l: &'a syn::ExprLet) {
        self.visit_expr(&l.expr);
        self.bind(&l.pat, &l.expr);
    }

    fn visit_expr_binary(&mut self, b: &'a syn::ExprBinary) {
        if let syn::BinOp::Sub(_) | syn::BinOp::SubAssign(_) = b.op {
            // `… - X.origin.x` / `… - X.origin.y` / `… - X.origin`.
            let origin = match &*b.right {
                syn::Expr::Field(axis) => match &*axis.base {
                    syn::Expr::Field(inner) if matches!(&inner.member, syn::Member::Named(n) if n == "origin") => {
                        Some(inner)
                    }
                    _ if matches!(&axis.member, syn::Member::Named(n) if n == "origin") => {
                        Some(axis)
                    }
                    _ => None,
                },
                _ => None,
            };
            let bound = |e: &syn::Expr, kind: &str| match peel(e) {
                syn::Expr::Path(p) => p
                    .path
                    .get_ident()
                    .is_some_and(|i| self.bound.contains(&format!("{kind}:{i}"))),
                _ => false,
            };
            let rect_origin = origin.is_some_and(|origin| {
                bound(&origin.base, "R") || is_bounds_read(peel(&origin.base), self.fields)
            });
            // `… - o.x` / `… - o` for an origin point `o` read off the bounds.
            let origin_point = |e: &syn::Expr| bound(e, "O") || is_origin_read(e, self.fields);
            let point_origin = match &*b.right {
                syn::Expr::Field(axis) => {
                    matches!(&axis.member, syn::Member::Named(n) if n == "x" || n == "y")
                        && origin_point(&axis.base)
                }
                other => origin_point(other),
            };
            let from_bounds = rect_origin || point_origin;
            if from_bounds {
                self.findings.push(format!(
                    "{}: fn {}: subtracts a `GeometryBounds` rect's origin (a hand \
                     conversion — use `GeometryBounds::to_local`)",
                    self.file, self.func
                ));
            }
        }
        syn::visit::visit_expr_binary(self, b);
    }
}

/// Every hand conversion in `source` (named `file` in the findings).
fn scan(file: &str, source: &str) -> Vec<String> {
    let parsed = syn::parse_file(source).unwrap_or_else(|e| panic!("{file} parses: {e}"));
    let fields = geometry_fields(&parsed);
    let mut scan = Scan {
        fields: &fields,
        file: file.to_string(),
        func: String::new(),
        bound: HashSet::new(),
        findings: Vec::new(),
    };
    scan.visit_file(&parsed);
    scan.findings
}

#[test]
fn no_widget_converts_event_space_by_hand() {
    let root = workspace_root();
    let mut files = Vec::new();
    for dir in ROOTS {
        rust_files(&root.join(dir), &mut files);
    }
    files.sort();
    assert!(
        files.len() > 100,
        "the scan sees the widget crates ({} files)",
        files.len()
    );
    let mut findings = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(&root)
            .expect("under the workspace")
            .to_string_lossy()
            .replace('\\', "/");
        if rel == DOOR {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("readable source");
        findings.extend(scan(&rel, &source));
    }
    findings.dedup();
    assert!(
        findings.is_empty(),
        "event space reaches widget-local space through `GeometryBounds::to_local` / \
         `localize` only:\n  {}",
        findings.join("\n  ")
    );
}

/// Non-vacuity: the arm flags both retired spellings, and passes the region
/// math and the door it must not judge.
#[test]
fn the_arm_flags_the_hand_conversions_and_only_them() {
    let flagged = scan(
        "fixture.rs",
        r#"
        struct W { geometry_bounds: GeometryBounds, layout_bounds: Rc<openapp_widget::GeometryBounds> }
        impl W {
            fn window_to_local(&self, p: Point) -> Point { p }
            fn bound(&self, pos: Point) -> Point {
                let Some(b) = self.layout_bounds.get() else { return pos };
                Point { x: pos.x - b.origin.x, y: pos.y }
            }
            fn inline(&self, pos: Point) -> f32 {
                pos.y - self.geometry_bounds.require_prepared().origin.y
            }
            fn if_let(&self, pos: Point) -> f32 {
                if let Some(c) = self.geometry_bounds.peek() { pos.x - c.origin.x } else { 0.0 }
            }
            fn origin_map(&self, pos: Point) -> Point {
                let origin = self.geometry_bounds.peek().map(|r| r.origin).unwrap_or_default();
                Point { x: pos.x - origin.x, y: pos.y - origin.y }
            }
            fn whole_point(&self, mut pos: Point) -> Point {
                let b = self.geometry_bounds.peek().unwrap_or_default();
                pos -= b.origin;
                pos
            }
        }
        "#,
    );
    assert_eq!(
        flagged.len(),
        7,
        "the helper, the bound read, the inline read, the `if let` read, the \
         whole-point subtraction and the two origin-point subtractions:\n{flagged:#?}"
    );
    let clean = scan(
        "fixture.rs",
        r#"
        struct W { geometry_bounds: GeometryBounds, field: Cell<Rect> }
        impl W {
            fn region(&self, pos: Point, track: Rect) -> f32 {
                let f = self.field.get();
                (pos.x - f.origin.x) / f.size.width + (pos.y - track.origin.y)
            }
            fn shadowed(&self, pos: Point, r: Rect) -> f32 {
                let b = self.geometry_bounds.peek();
                let b = r;
                pos.x - b.origin.x
            }
            fn door(&self, pos: Point) -> Point { self.geometry_bounds.to_local(pos) }
            fn window_to_view(&self, p: Point) -> Point { p }
        }
        "#,
    );
    assert!(
        clean.is_empty(),
        "region math is not a conversion:\n{clean:#?}"
    );
}
