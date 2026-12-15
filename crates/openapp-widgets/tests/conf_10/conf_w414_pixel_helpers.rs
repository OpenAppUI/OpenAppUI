//! w4-14: typed pixel operations are shared; RGBA bytes and softbuffer words differ.
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};
fn tail(ty: &syn::Type, name: &str) -> bool {
    match ty {
        syn::Type::Reference(r) => tail(&r.elem, name),
        syn::Type::Path(p) => p.path.segments.last().is_some_and(|s| s.ident == name),
        _ => false,
    }
}
fn slice(ty: &syn::Type, name: &str) -> bool {
    matches!(ty, syn::Type::Reference(r) if matches!(&*r.elem, syn::Type::Slice(s) if tail(&s.elem, name)))
}
fn tokens_call(tokens: proc_macro2::TokenStream, name: &str) -> bool {
    let tokens: Vec<_> = tokens.into_iter().collect();
    tokens.iter().enumerate().any(|(i, token)| match token {
        proc_macro2::TokenTree::Group(g) => tokens_call(g.stream(), name),
        proc_macro2::TokenTree::Ident(id) if id == name => matches!(tokens.get(i+1), Some(proc_macro2::TokenTree::Group(g)) if g.delimiter() == proc_macro2::Delimiter::Parenthesis),
        _ => false,
    })
}
#[derive(Default)]
struct Body {
    read: bool,
    indices: usize,
    filter: bool,
    count: bool,
}
impl<'ast> Visit<'ast> for Body {
    fn visit_expr_index(&mut self, e: &'ast syn::ExprIndex) {
        self.indices += 1;
        visit::visit_expr_index(self, e);
    }
    fn visit_expr_method_call(&mut self, e: &'ast syn::ExprMethodCall) {
        self.read |= e.method == "read_pixels";
        self.filter |= e.method == "filter";
        self.count |= e.method == "count";
        visit::visit_expr_method_call(self, e);
    }
    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        self.read |= tokens_call(m.tokens.clone(), "read_pixels");
    }
}
fn mechanism(f: &syn::ItemFn) -> Option<&'static str> {
    let inputs: Vec<_> = f
        .sig
        .inputs
        .iter()
        .filter_map(|a| match a {
            syn::FnArg::Typed(a) => Some(&*a.ty),
            _ => None,
        })
        .collect();
    let mut body = Body::default();
    body.visit_block(&f.block);
    let result = match &f.sig.output {
        syn::ReturnType::Type(_, t) => Some(&**t),
        _ => None,
    };
    let predicate = inputs.iter().any(|t| matches!(t, syn::Type::ImplTrait(t) if t.bounds.iter().any(|b| matches!(b, syn::TypeParamBound::Trait(t) if t.path.segments.last().is_some_and(|s| s.ident == "Fn" || s.ident == "FnMut")))));
    if inputs.iter().any(|t| tail(t, "Surface")) && predicate && body.read {
        return Some("surface RGBA predicate counter");
    }
    if inputs.iter().any(|t| slice(t, "u8"))
        && inputs.len() == 4
        && body.indices >= 3
        && matches!(result, Some(syn::Type::Tuple(t)) if t.elems.len() == 3 && t.elems.iter().all(|t| tail(t,"u8")))
    {
        return Some("RGBA byte RGB accessor");
    }
    if inputs.len() == 1
        && slice(inputs[0], "u32")
        && body.filter
        && body.count
        && result.is_some_and(|t| tail(t, "usize"))
    {
        return Some("softbuffer word predicate counter");
    }
    None
}
fn findings(source: &str) -> Vec<String> {
    #[derive(Default)]
    struct Functions(Vec<String>);
    impl<'ast> Visit<'ast> for Functions {
        fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
            if let Some(kind) = mechanism(f) {
                self.0.push(format!("{}: {kind}", f.sig.ident));
            }
            visit::visit_item_fn(self, f);
        }
    }
    let mut scan = Functions::default();
    scan.visit_file(&syn::parse_file(source).unwrap());
    scan.0
}
fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() && p.file_name().unwrap() != "target" {
            files(&p, out);
        } else if p.extension().is_some_and(|s| s == "rs") {
            out.push(p);
        }
    }
}
#[test]
fn pixel_helper_clusters_have_no_consumer_side_implementations() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut paths = Vec::new();
    for name in [
        "openapp-widget",
        "openapp-widgets",
        "openapp-widgets-testkit",
        "openapp-devtools",
        "openapp-paint",
    ] {
        files(&root.join("crates").join(name), &mut paths);
    }
    assert!(paths.len() > 100);
    paths.sort();
    let mut found = Vec::new();
    for p in paths {
        let rel = p.strip_prefix(&root).unwrap();
        if rel.starts_with("crates/openapp-widgets-testkit/src")
            || rel.starts_with("crates/openapp-paint/src/test_support")
        {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap();
        if !text.contains("read_pixels") && !text.contains("[u8]") && !text.contains("[u32]") {
            continue;
        }
        for finding in findings(&text) {
            found.push(format!("{}: {finding}", rel.display()));
        }
    }
    assert!(
        found.is_empty(),
        "w4-14 typed pixel helpers still implemented in consumers:\n{}",
        found.join("\n")
    );
}
#[test]
fn typed_detector_finds_renamed_helpers_without_conflating_representations() {
    let bad = r#"
        fn a(s: &mut skia_safe::Surface, p: impl Fn(u8,u8,u8,u8)->bool) -> u32 { assert!(s.read_pixels(info, bytes)); 0 }
        fn b(px: &[u8], w: usize, x: usize, y: usize) -> (u8,u8,u8) { let i=(y*w+x)*4; (px[i],px[i+1],px[i+2]) }
        fn c(px: &[u32]) -> usize { px.iter().filter(|p| **p==BLACK).count() }
    "#;
    assert_eq!(findings(bad).len(), 3);
    let good = r#"
        // fn count_black(px: &[u32]) -> usize { px.iter().filter(|p| **p==0).count() }
        fn bytes(px: &[u8], w: usize, x: usize, y: usize) -> (u8,u8,u8) { pixels::rgb_at(px,w,x,y) }
        fn words(px: &[u32]) -> usize { pixels::count_words_matching(px, |p| p==0) }
        fn rgba_object(&mut self, x: usize, y: usize) -> [u8;4] { [0;4] }
    "#;
    assert!(findings(good).is_empty());
}
