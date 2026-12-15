//! w5-207: source-presence guard over budget witnesses; comments cannot satisfy it.
use syn::visit::{self, Visit};

#[derive(Default)]
struct ClockReads {
    bad: Vec<String>,
}
impl<'a> Visit<'a> for ClockReads {
    fn visit_expr_call(&mut self, e: &'a syn::ExprCall) {
        if let syn::Expr::Path(p) = &*e.func {
            let parts: Vec<_> = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if parts
                .last()
                .is_some_and(|p| matches!(p.as_str(), "now" | "now_ns" | "wall_time_ns"))
            {
                self.bad.push(parts.join("::"));
            }
        }
        visit::visit_expr_call(self, e);
    }
    fn visit_expr_method_call(&mut self, e: &'a syn::ExprMethodCall) {
        if e.method == "tick" || e.method == "tick_with_injected_frame_duration" {
            self.bad.push(e.method.to_string());
        }
        visit::visit_expr_method_call(self, e);
    }
}
fn findings(source: &str) -> Vec<String> {
    let ast = syn::parse_file(source).unwrap();
    let mut out = Vec::new();
    for item in ast.items {
        if let syn::Item::Fn(f) = item {
            let name = f.sig.ident.to_string();
            if name.contains("budget") || name.contains("reference_line") {
                let mut v = ClockReads::default();
                v.visit_block(&f.block);
                out.extend(v.bad.into_iter().map(|b| format!("{name}: {b}")));
            }
        }
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D8×BudgetClock; kind=guard; mechanism=AST-derived budget/reference-line witnesses cannot read raw clocks or create unmeasured frames; offender and doc-decoy controls
#[test]
fn budget_witnesses_never_read_host_clocks_or_add_uncontrolled_frames() {
    assert!(!findings("fn under_budget() { let _ = std::time::Instant::now(); }").is_empty());
    assert!(!findings("fn under_budget() { h.tick(); }").is_empty());
    assert!(findings(
        "/// Instant::now() h.tick()\nfn under_budget() { h.tick_with_budget_duration(d); }"
    )
    .is_empty());
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut dirs = vec![root];
    let mut bad = Vec::new();
    let mut files = 0;
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let p = entry.unwrap().path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|e| e == "rs") {
                files += 1;
                bad.extend(
                    findings(&std::fs::read_to_string(&p).unwrap())
                        .into_iter()
                        .map(|b| format!("{}: {b}", p.display())),
                );
            }
        }
    }
    assert!(
        files > 100,
        "budget census must scan the whole DevTools test tree"
    );
    assert!(
        bad.is_empty(),
        "w5-207: raw host clock / uncontrolled budget frames:\n{}",
        bad.join("\n")
    );
}
