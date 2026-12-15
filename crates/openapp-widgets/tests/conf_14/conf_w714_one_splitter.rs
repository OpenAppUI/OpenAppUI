//! W7-14: Splitter owns divider interaction; former divider copies are retired.
use std::path::Path;
use syn::visit::Visit;

#[derive(Default)]
struct PointerPatterns(usize);
impl<'ast> Visit<'ast> for PointerPatterns {
    fn visit_pat_struct(&mut self, pattern: &'ast syn::PatStruct) {
        if pattern.path.segments.last().is_some_and(|s| {
            matches!(
                s.ident.to_string().as_str(),
                "MouseDown" | "MouseMove" | "MouseUp"
            )
        }) {
            self.0 += 1;
        }
        syn::visit::visit_pat_struct(self, pattern);
    }
}
fn pointer_patterns(source: &str) -> usize {
    let tree = syn::parse_file(source).expect("actual divider source must parse");
    let mut visit = PointerPatterns::default();
    visit.visit_file(&tree);
    visit.0
}
// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=source-arm; mechanism=one Splitter pointer state machine replaces the separate SplitView and Sidebar divider copies
#[test]
fn one_splitter_owns_all_divider_pointer_interaction() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut copies = Vec::new();
    for name in ["split_view.rs", "sidebar.rs", "splitter.rs"] {
        let path = root.join(name);
        if !path.exists() {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        let count = pointer_patterns(&source);
        if count > 0 {
            copies.push((name, count));
        }
        if name == "split_view.rs" {
            let tree = syn::parse_file(&source).unwrap();
            assert!(!tree.items.iter().any(|item| matches!(item,syn::Item::Struct(s) if s.ident=="SplitView")),
                "SplitView remains a second public divider type; use Splitter and delete the retired type");
        }
    }
    assert_eq!(
        copies.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        vec!["splitter.rs"],
        "separate production divider pointer engines remain: {copies:?}"
    );
    assert_eq!(
        copies[0].1, 3,
        "the one pointer dispatcher owns exactly Down/Move/Up"
    );
}
// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=mechanism-witness; mechanism=the divider census reads syntax and rejects comment/raw-string copies
#[test]
fn pointer_census_ignores_prose_and_literal_examples() {
    assert_eq!(
        pointer_patterns("// UiEvent::MouseDown {}\nconst X:&str=r#\"UiEvent::MouseMove {}\"#;"),
        0
    );
    assert_eq!(pointer_patterns("fn handle(event:E){match event { E::MouseDown{..}=>(), E::MouseMove{..}=>(), E::MouseUp{..}=>()}}"),3);
}
