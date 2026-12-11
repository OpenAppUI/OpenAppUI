//! U4-17: paragraph direction belongs to the shared resolver.
#![forbid(unsafe_code)]
use crate::rda_source;
use syn::visit::Visit;
#[derive(Default)]
struct Detector(Vec<String>);
impl<'a> Visit<'a> for Detector {
    fn visit_ident(&mut self, id: &'a syn::Ident) {
        if id.to_string().starts_with("window_base") || id == "first_strong" {
            self.0.push(id.to_string());
        }
    }
    fn visit_expr_assign(&mut self, e: &'a syn::ExprAssign) {
        if let (syn::Expr::Field(left), syn::Expr::Path(right)) = (&*e.left, &*e.right) {
            if matches!(&left.member, syn::Member::Named(n) if n == "direction")
                && right.path.segments.last().is_some_and(|s| s.ident == "Rtl")
            {
                self.0.push("forced Rtl".into());
            }
        }
        syn::visit::visit_expr_assign(self, e);
    }
}
fn findings(source: &str) -> Vec<String> {
    let mut d = Detector::default();
    d.visit_file(&syn::parse_file(source).unwrap());
    d.0
}
#[test]
fn detector_distinguishes_resolver_and_explicit_direction_from_widget_force() {
    assert_eq!(findings("fn f() { style.direction = TextDirection::Rtl; let window_base = first_strong(text); }").len(), 3);
    assert!(findings("// first_strong window_base\nfn f() { let direction = TextDirection::Rtl; let rtl = resolve_direction(direction, text, window); }").is_empty());
}
// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-shape-arm; mechanism=the shared resolve_direction handles Auto fallback and widgets retain no extra first-strong/force/cache bit decision
#[test]
fn widgets_do_not_copy_the_shared_direction_resolver() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut all = Vec::new();
    for name in [
        "text.rs",
        "text_area.rs",
        "rich_text_area.rs",
        "typography.rs",
        "rich_doc_area.rs",
    ] {
        all.extend(
            findings(&rda_source::read_to_string(root.join(name)).unwrap())
                .into_iter()
                .map(|f| format!("{name}: {f}")),
        );
    }
    fn first_strong_census(path: &std::path::Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(path).unwrap() {
            let p = entry.unwrap().path();
            if p.is_dir() {
                first_strong_census(&p, out);
            } else if p.extension().is_some_and(|e| e == "rs")
                && p.file_name().unwrap() != "text_ax.rs"
            {
                out.extend(
                    findings(&rda_source::read_to_string(&p).unwrap())
                        .into_iter()
                        .filter(|f| f == "first_strong")
                        .map(|f| format!("{}: {f}", p.display())),
                );
            }
        }
    }
    first_strong_census(&root, &mut all);
    assert!(all.is_empty(), "U4-17 redundant direction readers: {all:?}");
    assert!(
        rda_source::read_to_string(root.join("text_ax.rs"))
            .unwrap()
            .contains("first_strong"),
        "documented prepaint fallback remains"
    );
}
