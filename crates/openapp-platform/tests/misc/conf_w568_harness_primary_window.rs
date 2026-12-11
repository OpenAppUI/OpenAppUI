//! **The headless harness addresses ITS window, not `MAIN`** (card `w5-68`).
//!
//! A `HeadlessHarness` stands for one window: the one its app declares
//! (`App::primary_window` — `MAIN` by default, another id for
//! `WidgetApp::new_as`; card `w6-06a` made it the ONE identity door and retired
//! `with_window_id`). Every single-window call — tick, draw, dispatch, the
//! probes — addresses the harness's primary window. A `WindowId::MAIN` written
//! anywhere in the harness quietly re-wires one call to `MAIN`: a
//! DevTools-window harness beside an inspected `MAIN` then publishes, probes or
//! draws the wrong window (the du06 (e) shim defect w5-68 retired). So
//! `WindowId::MAIN` appears NOWHERE in `src/headless.rs`'s non-test code (the
//! default lives in the `App` trait).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::Path;

use syn::visit::Visit;

/// Every `WindowId::MAIN` path in non-test code, by enclosing fn.
struct MainUses {
    func: String,
    found: Vec<String>,
}

impl<'a> Visit<'a> for MainUses {
    fn visit_item_mod(&mut self, m: &'a syn::ItemMod) {
        let is_test = m.attrs.iter().any(|a| {
            a.path().is_ident("cfg")
                && a.parse_args::<syn::Meta>()
                    .is_ok_and(|meta| meta.path().is_ident("test"))
        });
        if !is_test {
            syn::visit::visit_item_mod(self, m);
        }
    }

    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        let saved = std::mem::replace(&mut self.func, f.sig.ident.to_string());
        syn::visit::visit_impl_item_fn(self, f);
        self.func = saved;
    }

    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        let saved = std::mem::replace(&mut self.func, f.sig.ident.to_string());
        syn::visit::visit_item_fn(self, f);
        self.func = saved;
    }

    fn visit_path(&mut self, p: &'a syn::Path) {
        let segs: Vec<String> = p.segments.iter().map(|s| s.ident.to_string()).collect();
        if segs.len() >= 2 && segs[segs.len() - 2] == "WindowId" && segs[segs.len() - 1] == "MAIN" {
            self.found.push(self.func.clone());
        }
        syn::visit::visit_path(self, p);
    }
}

pub(crate) fn main_uses(source: &str) -> Vec<String> {
    let file = syn::parse_file(source).expect("headless.rs parses");
    let mut v = MainUses {
        func: String::new(),
        found: Vec::new(),
    };
    v.visit_file(&file);
    v.found
}

#[test]
fn window_main_appears_only_in_the_default_constructor() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/headless.rs");
    let source = std::fs::read_to_string(&path).expect("readable headless.rs");
    assert_eq!(
        main_uses(&source),
        Vec::<String>::new(),
        "`WindowId::MAIN` in the harness's non-test code re-wires a call to MAIN — address \
         the harness's primary window (`self.primary`, read from `App::primary_window`)"
    );
}

/// Non-vacuity: the scan sees a stray use, ignores tests and comments.
#[test]
fn the_arm_sees_a_stray_main_and_nothing_else() {
    let found = main_uses(
        r#"
        impl H {
            pub fn with_scale_factor() { construct(WindowId::MAIN) }
            // WindowId::MAIN in a comment is not a use
            pub fn tick(&self) { draw(openapp::WindowId::MAIN) }
        }
        #[cfg(test)]
        mod tests { fn t() { let _ = WindowId::MAIN; } }
        "#,
    );
    assert_eq!(found, vec!["with_scale_factor", "tick"]);
}
