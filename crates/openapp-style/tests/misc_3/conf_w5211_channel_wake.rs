//! w5-211: derive channel owners from the runtime's drain calls, then check every production send.
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use syn::visit::{self, Visit};
fn files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let p = entry.unwrap().path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|e| e == "rs") {
                out.push(p);
            }
        }
    }
    out
}
fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a|matches!(&a.meta,syn::Meta::List(l) if l.path.is_ident("cfg") && l.tokens.to_string().contains("test")))
}
#[derive(Default)]
struct Drains(BTreeSet<(String, String)>);
impl<'a> Visit<'a> for Drains {
    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        if f.sig.ident == "about_to_wait" {
            visit::visit_block(self, &f.block);
        }
    }
    fn visit_expr_call(&mut self, e: &'a syn::ExprCall) {
        if let syn::Expr::Path(p) = &*e.func {
            if let (Some(first), Some(last)) = (p.path.segments.first(), p.path.segments.last()) {
                if first.ident.to_string().starts_with("openapp_")
                    && last.ident.to_string().ends_with("pending_reloads")
                {
                    self.0
                        .insert((first.ident.to_string(), last.ident.to_string()));
                }
            }
        }
        visit::visit_expr_call(self, e);
    }
}
#[derive(Default)]
struct Wake(bool);
impl<'a> Visit<'a> for Wake {
    fn visit_expr_call(&mut self, e: &'a syn::ExprCall) {
        if let syn::Expr::Path(p) = &*e.func {
            // `crate::` is the engine's own path to it inside openapp-async.
            self.0 |= p
                .path
                .segments
                .first()
                .is_some_and(|p| p.ident == "openapp_async" || p.ident == "crate")
                && p.path
                    .segments
                    .last()
                    .is_some_and(|p| p.ident == "try_wake_main_thread");
        }
        visit::visit_expr_call(self, e);
    }
}
fn is_send(e: &syn::Expr) -> bool {
    matches!(e,syn::Expr::MethodCall(m) if m.method=="send")
}
#[derive(Default)]
struct Sends {
    total: usize,
    guarded: usize,
}
impl<'a> Visit<'a> for Sends {
    fn visit_item_mod(&mut self, m: &'a syn::ItemMod) {
        if !test_only(&m.attrs) {
            visit::visit_item_mod(self, m);
        }
    }
    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        if !test_only(&f.attrs) {
            visit::visit_item_fn(self, f);
        }
    }
    fn visit_expr_method_call(&mut self, e: &'a syn::ExprMethodCall) {
        if e.method == "send" {
            self.total += 1;
        }
        visit::visit_expr_method_call(self, e);
    }
    fn visit_expr_if(&mut self, e: &'a syn::ExprIf) {
        if let syn::Expr::Let(l) = &*e.cond {
            if let syn::Pat::TupleStruct(p) = &*l.pat {
                if p.path.is_ident("Err") && is_send(&l.expr) {
                    if let Some((_, success)) = &e.else_branch {
                        let mut w = Wake::default();
                        w.visit_expr(success);
                        if w.0 {
                            self.guarded += 1;
                        }
                    }
                }
            }
        }
        visit::visit_expr_if(self, e);
    }
}
fn count(source: &str) -> Sends {
    let mut s = Sends::default();
    s.visit_file(&syn::parse_file(source).unwrap());
    s
}

// SEAM-TEST-TAXONOMY: cell=ASYNC×ReloadChannel; kind=guard; mechanism=derive module owners from actual about_to_wait drain registrations and require successful sends to wake; comment and error-only wake controls
#[test]
fn every_channel_producer_feeding_a_registered_drain_wakes_after_send() {
    assert_eq!(count("fn f(){ if let Err(e)=tx.send(x){log(e);}else{let _=openapp_async::try_wake_main_thread();} }").guarded,1);
    assert_eq!(
        count("fn f(){ if let Err(e)=tx.send(x){let _=openapp_async::try_wake_main_thread();} }")
            .guarded,
        0
    );
    assert_eq!(count("fn f(){ if let Err(e)=tx.send(x){log(e);}else{/*openapp_async::try_wake_main_thread()*/} }").guarded,0);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let crates = root.join("crates");
    let mut drains = Drains::default();
    for entry in std::fs::read_dir(&crates).unwrap() {
        let src = entry.unwrap().path().join("src");
        if !src.is_dir() {
            continue;
        }
        for p in files(&src) {
            let source = std::fs::read_to_string(p).unwrap();
            // Parsing every crate takes seconds, and only a file that spells a drain call has one.
            if source.contains("pending_reloads") {
                drains.visit_file(&syn::parse_file(&source).unwrap());
            }
        }
    }
    // One hot-reload engine: the runtime drains exactly one reload queue.
    assert_eq!(
        drains.0.iter().cloned().collect::<Vec<_>>(),
        [(
            "openapp_async".to_string(),
            "pump_pending_reloads".to_string()
        )],
        "precondition: the runtime drains the one engine's reload queue"
    );
    let mut bad = Vec::new();
    let mut sends = 0;
    for (owner, function) in drains.0 {
        let src = crates.join(owner.replace('_', "-")).join("src");
        let mut found = false;
        for p in files(&src) {
            let source = std::fs::read_to_string(&p).unwrap();
            let ast = syn::parse_file(&source).unwrap();
            if !ast.items.iter().any(|i|matches!(i,syn::Item::Fn(f) if f.sig.ident==function && matches!(f.vis,syn::Visibility::Public(_)))) {continue;}
            found = true;
            let n = count(&source);
            sends += n.total;
            if n.total != n.guarded {
                bad.push(format!(
                    "{}: {}/{} sends wake on successful delivery",
                    p.display(),
                    n.guarded,
                    n.total
                ));
            }
        }
        assert!(
            found,
            "registered drain {owner}::{function} must resolve to its source owner"
        );
    }
    assert!(
        sends >= 1,
        "precondition: derive the engine's producer send from its drain"
    );
    assert!(
        bad.is_empty(),
        "w5-211: quiet-loop producers lack an enqueue-before-wake path:\n{}",
        bad.join("\n")
    );
}
