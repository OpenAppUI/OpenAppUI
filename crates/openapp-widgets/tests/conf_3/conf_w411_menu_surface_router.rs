//! w4-11 RED: menu-panel chrome must route through the existing surface door,
//! and shadow/fill/border composition must have one executable implementation.

use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};

fn tail(expr: &syn::Expr) -> Option<String> {
    match expr {
        syn::Expr::Path(path) => path.path.segments.last().map(|s| s.ident.to_string()),
        _ => None,
    }
}

#[derive(Default)]
struct Calls(Vec<String>);
impl<'ast> Visit<'ast> for Calls {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.0.push(call.method.to_string());
        visit::visit_expr_method_call(self, call);
    }
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Some(name) = tail(&call.func) {
            self.0.push(name);
        }
        visit::visit_expr_call(self, call);
    }
}
fn has_sequence(calls: &[String]) -> bool {
    let mut wanted = ["draw_shadow", "fill_rrect", "paint_box_border"].into_iter();
    let mut next = wanted.next();
    for call in calls {
        if next == Some(call.as_str()) {
            next = wanted.next();
        }
    }
    next.is_none()
}
fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && a.parse_args::<syn::Path>()
                .is_ok_and(|p| p.is_ident("test"))
    })
}

#[derive(Default)]
struct Functions {
    owner: String,
    bodies: Vec<(String, Vec<String>)>,
}
impl Functions {
    fn inspect(&mut self, name: &syn::Ident, block: &syn::Block) {
        let mut calls = Calls::default();
        calls.visit_block(block);
        self.bodies
            .push((format!("{}{}", self.owner, name), calls.0));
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
fn functions(source: &str) -> Vec<(String, Vec<String>)> {
    let mut scan = Functions::default();
    scan.visit_file(&syn::parse_file(source).expect("valid Rust source"));
    scan.bodies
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
fn source_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn shadow_fill_border_has_one_surface_sequence() {
    let root = source_root();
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
    let mut implementations = Vec::new();
    for file in files {
        for (name, calls) in functions(&std::fs::read_to_string(&file).expect("read source")) {
            if has_sequence(&calls) {
                implementations.push(format!(
                    "{}::{name}",
                    file.strip_prefix(&root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/")
                ));
            }
        }
    }
    assert_eq!(implementations, ["crates/openapp-widget/src/parts.rs::paint_box_sequence"],
        "shadow/fill/border is implemented more than once (or the shared implementation disappeared)");
}

#[test]
fn menu_panel_paint_delegates_to_the_existing_resolved_surface_door() {
    let file = source_root().join("crates/openapp-widgets/src/menu_chrome.rs");
    let all = functions(&std::fs::read_to_string(file).expect("menu chrome exists"));
    let bodies: Vec<_> = all
        .iter()
        .filter(|(name, _)| name == "MenuPanelStyle::paint")
        .collect();
    assert_eq!(
        bodies.len(),
        1,
        "menu panel paint must remain present and unambiguous"
    );
    let calls = &bodies[0].1;
    let routes = calls
        .iter()
        .filter(|c| *c == "paint_resolved_surface")
        .count();
    let primitives: Vec<_> = calls
        .iter()
        .filter(|c| {
            matches!(
                c.as_str(),
                "draw_shadow" | "fill_rrect" | "fill_rect" | "paint_box_border"
            )
        })
        .collect();
    assert!(routes == 1 && primitives.is_empty(),
        "MenuPanelStyle::paint: {routes} shared-surface calls, direct primitives {primitives:?}; route the existing panel through paint_resolved_surface");
}

#[test]
fn sequence_detector_sees_calls_not_comments_and_keeps_the_door_nonvacuous() {
    let duplicate = functions(
        r#"
        fn renamed(ctx: &mut Context) {
            if enabled { ctx.painter.draw_shadow(&path, &shadow); }
            ctx.painter.fill_rrect(rect, radius, &fill);
            if border { paint::paint_box_border(ctx.painter, rect, radius, &paint, &stroke); }
        }
    "#,
    );
    assert_eq!(duplicate.len(), 1);
    assert!(has_sequence(&duplicate[0].1));
    let routed = functions(
        r#"
        fn routed(ctx: &mut Context) {
            // draw_shadow(); fill_rrect(); paint_box_border();
            paint_resolved_surface(ctx, bounds, radius, &surface);
        }
        fn only_an_outline(ctx: &mut Context) {
            paint_box_border(ctx.painter, bounds, radius, &ink, &stroke);
        }
        #[cfg(test)] mod tests {
            fn duplicate(ctx: &mut Context) {
                ctx.painter.draw_shadow(&path, &shadow);
                ctx.painter.fill_rrect(rect, radius, &fill);
                paint_box_border(ctx.painter, rect, radius, &paint, &stroke);
            }
        }
    "#,
    );
    assert_eq!(routed.len(), 2);
    assert!(routed.iter().all(|(_, calls)| !has_sequence(calls)));
    assert!(!has_sequence(&[]));
}

#[test]
fn panel_surface_call_remains_explicitly_rostered() {
    use crate::style_support::surface_primitives::{line_paints_a_surface, SURFACE_ROUTERS};
    assert!(
        SURFACE_ROUTERS.contains(&"panel_chrome.paint("),
        "the panel helper must be named explicitly"
    );
    assert!(
        !SURFACE_ROUTERS.contains(&"paint("),
        "a bare paint method would classify unrelated calls"
    );
    let source =
        std::fs::read_to_string(source_root().join("crates/openapp-widgets/src/menu_widget.rs"))
            .expect("live menu source");
    let calls: Vec<_> = source
        .lines()
        .filter(|line| line.trim_start().starts_with("panel_chrome.paint("))
        .collect();
    assert_eq!(
        calls.len(),
        1,
        "the real menu panel call must remain present"
    );
    assert!(line_paints_a_surface(calls[0]));
    assert!(!line_paints_a_surface("widget.paint(ctx, bounds);"));
}
