//! w7-17: advancing/flush-depth state belongs to an unwind-safe owner.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use syn::{
    visit::{self, Visit},
    Expr, Item,
};
#[derive(Default)]
struct Writes {
    arms: BTreeSet<String>,
    resets: BTreeSet<String>,
    cell: Option<String>,
}
fn gate_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Field(f) => {
            if let syn::Member::Named(n) = &f.member {
                matches!(
                    n.to_string().as_str(),
                    "advancing" | "flushing" | "draining"
                )
                .then(|| n.to_string())
            } else {
                None
            }
        }
        Expr::Unary(u) => gate_name(&u.expr),
        Expr::MethodCall(m)
            if matches!(
                m.method.to_string().as_str(),
                "advancing_mut" | "flushing_mut" | "draining_mut"
            ) =>
        {
            Some(m.method.to_string())
        }
        _ => None,
    }
}
impl Writes {
    fn write(&mut self, name: String, value: &Expr) {
        if let Expr::Lit(l) = value {
            if let syn::Lit::Bool(b) = &l.lit {
                if b.value {
                    self.arms.insert(name);
                } else {
                    self.resets.insert(name);
                }
                return;
            }
        }
        if name == "FLUSH_DEPTH" {
            if matches!(value, Expr::MethodCall(m) if m.method == "saturating_sub" && matches!(m.args.first(), Some(Expr::Lit(l)) if matches!(&l.lit, syn::Lit::Int(n) if n.base10_parse::<u64>().ok() == Some(1))))
            {
                self.resets.insert(name);
            } else {
                self.arms.insert(name);
            }
        }
    }
}
impl<'a> Visit<'a> for Writes {
    fn visit_expr_assign(&mut self, e: &'a syn::ExprAssign) {
        if let Some(name) = gate_name(&e.left) {
            self.write(name, &e.right);
        }
        visit::visit_expr_assign(self, e);
    }
    fn visit_expr_method_call(&mut self, e: &'a syn::ExprMethodCall) {
        let old = self.cell.clone();
        if e.method == "with"
            && matches!(&*e.receiver, Expr::Path(p) if p.path.is_ident("FLUSH_DEPTH"))
        {
            self.cell = Some("FLUSH_DEPTH".into());
        }
        if matches!(e.method.to_string().as_str(), "set" | "replace") {
            if let (Some(name), Some(value)) =
                (gate_name(&e.receiver).or(self.cell.clone()), e.args.first())
            {
                self.write(name, value);
            }
        }
        visit::visit_expr_method_call(self, e);
        self.cell = old;
    }
}
fn inspect(
    items: &[Item],
    arms: &mut BTreeMap<String, BTreeSet<String>>,
    drops: &mut BTreeMap<String, BTreeSet<String>>,
) {
    for item in items {
        match item {
            Item::Impl(i) => {
                // A `dyn Trait` owner (the sealed `WidgetInternals` seam) is named by its trait.
                let owner = match &*i.self_ty {
                    syn::Type::Path(ty) => ty.path.segments.last().unwrap().ident.to_string(),
                    syn::Type::TraitObject(t) => match t.bounds.first() {
                        Some(syn::TypeParamBound::Trait(b)) => format!("dyn {}", b.path.segments.last().unwrap().ident),
                        _ => panic!("unnamed guard owner"),
                    },
                    _ => panic!("unnamed guard owner"),
                };
                let mut writes = Writes::default(); writes.visit_item_impl(i);
                if i.trait_.as_ref().is_some_and(|(_, p, _)| p.segments.last().unwrap().ident == "Drop") {
                    drops.entry(owner).or_default().extend(writes.resets);
                } else { arms.entry(owner).or_default().extend(writes.arms); }
            }
            Item::Fn(f) if !f.attrs.iter().any(|a| a.path().is_ident("test")) => {
                let mut writes = Writes::default(); writes.visit_item_fn(f);
                arms.entry(format!("free fn {}", f.sig.ident)).or_default().extend(writes.arms);
            }
            Item::Mod(m) if !m.attrs.iter().any(|a| a.path().is_ident("cfg") && matches!(&a.meta, syn::Meta::List(l) if l.tokens.to_string().contains("test"))) => {
                if let Some((_, children)) = &m.content { inspect(children, arms, drops); }
            }
            _ => {}
        }
    }
}
fn scan(source: &str) -> (Vec<String>, usize) {
    let parsed = syn::parse_file(source).expect("source arm must parse, never skip");
    let mut arms = BTreeMap::new();
    let mut drops = BTreeMap::new();
    inspect(&parsed.items, &mut arms, &mut drops);
    let count = arms.values().map(BTreeSet::len).sum();
    let missing = arms
        .into_iter()
        .flat_map(|(owner, gates)| {
            let resets = drops.get(&owner).cloned().unwrap_or_default();
            gates
                .into_iter()
                .filter(move |gate| !resets.contains(gate))
                .map(move |gate| format!("{owner}: {gate}"))
        })
        .collect();
    (missing, count)
}
fn sweep(dir: &Path, missing: &mut Vec<String>, count: &mut usize) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sweep(&path, missing, count);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let source = fs::read_to_string(&path).unwrap();
            // The names `gate_name` and `Writes` look for.
            if ![
                "advancing",
                "advancing_mut",
                "flushing",
                "flushing_mut",
                "draining",
                "draining_mut",
                "FLUSH_DEPTH",
            ]
            .iter()
            .any(|word| xtask::walk::has_word(&source, word))
            {
                continue;
            }
            let (offenders, n) = scan(&source);
            *count += n;
            missing.extend(
                offenders
                    .into_iter()
                    .map(|o| format!("{}: {o}", path.display())),
            );
        }
    }
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=arming registry gates and reactive flush depth requires restoring the same state in the owner's Drop
#[test]
fn advancing_and_flush_depth_owners_restore_on_drop() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut missing = Vec::new();
    let mut count = 0;
    for name in ["openapp-signals", "openapp-widget", "openapp-async"] {
        sweep(&crates.join(name).join("src"), &mut missing, &mut count);
    }
    assert!(
        count >= 2,
        "registry/depth census must not be empty: {count}"
    );
    assert!(
        missing.is_empty(),
        "state armed without Drop restoration: {}",
        missing.join("\n")
    );
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=no-op Drop, post-loop reset, comments and another owner's reset cannot satisfy a registry guard
#[test]
fn restoration_detector_rejects_missing_wrong_and_post_loop_drop_guards() {
    for bad in [
        "fn tick(registry: &mut G) { registry.advancing = true; registry.advancing = false; }",
        "struct G; impl G { fn enter(&mut self) { self.advancing = true; self.advancing = false; } }",
        "struct G; impl G { fn enter(&mut self) { self.advancing = true; } } impl Drop for G { fn drop(&mut self) {} }",
        "struct G; impl G { fn enter(&mut self) { self.advancing = true; } } impl Drop for Other { fn drop(&mut self) { self.advancing = false; } }",
        "struct G; impl G { fn enter() { FLUSH_DEPTH.with(|d| d.set(d.get()+1)); } } impl Drop for G { fn drop(&mut self) { FLUSH_DEPTH.with(|d| d.set(d.get().saturating_sub(0))); } }",
    ] { assert_eq!(scan(bad).0.len(), 1, "{bad}"); }
    let good = "struct G; impl G { fn enter(&mut self) { *self.advancing_mut() = true; } } impl Drop for G { fn drop(&mut self) { *self.advancing_mut() = false; } }";
    assert!(scan(good).0.is_empty());
    assert_eq!(scan(good).1, 1);
    assert_eq!(scan("// self.advancing = true;\nstruct Innocent;").1, 0);
}
