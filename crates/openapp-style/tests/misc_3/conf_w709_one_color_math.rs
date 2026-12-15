//! w7-09: production color arithmetic has one home and chooses readable poles.
use std::{collections::BTreeSet, fs, path::Path};
use syn::{
    visit::{self, Visit},
    FnArg, Item, ReturnType, Type,
};
#[derive(Default)]
struct Arithmetic {
    channels: usize,
    binary: bool,
    legacy_policy: bool,
}
impl<'a> Visit<'a> for Arithmetic {
    fn visit_lit_float(&mut self, n: &'a syn::LitFloat) {
        self.legacy_policy |=
            matches!(n.base10_parse::<f64>(), Ok(v) if v == 0.03928 || v == 0.04045 || v == 0.2126);
        visit::visit_lit_float(self, n);
    }
    fn visit_expr_method_call(&mut self, n: &'a syn::ExprMethodCall) {
        if matches!(n.method.to_string().as_str(), "r" | "g" | "b") {
            self.channels += 1;
        }
        visit::visit_expr_method_call(self, n);
    }
    fn visit_expr_binary(&mut self, n: &'a syn::ExprBinary) {
        self.binary = true;
        let old_split = |a: &syn::Expr, b: &syn::Expr| {
            matches!(a, syn::Expr::MethodCall(m) if m.method == "luminance")
                && matches!(b, syn::Expr::Lit(l) if matches!(&l.lit, syn::Lit::Float(f) if matches!(f.base10_parse::<f64>(),Ok(v) if v == 0.5)))
        };
        self.legacy_policy |= old_split(&n.left, &n.right) || old_split(&n.right, &n.left);
        visit::visit_expr_binary(self, n);
    }
}
fn color(t: &Type) -> bool {
    match t {
        Type::Path(p) => p.path.segments.last().is_some_and(|s| s.ident == "Color"),
        Type::Reference(r) => color(&r.elem),
        _ => false,
    }
}
fn is_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("test")
            || (a.path().is_ident("cfg")
                && matches!(&a.meta, syn::Meta::List(l) if l.tokens.to_string() == "test"))
    })
}
fn inspect(items: &[Item], site: &str, missing: &mut Vec<String>) {
    for item in items {
        match item {
            Item::Fn(f) if !is_test(&f.attrs) => {
                let inputs = f
                    .sig
                    .inputs
                    .iter()
                    .filter(|a| matches!(a, FnArg::Typed(t) if color(&t.ty)))
                    .count();
                let name = f.sig.ident.to_string();
                let primitive_name = name.starts_with("mix")
                    || name.starts_with("blend")
                    || name.starts_with("composite")
                    || name.contains("luminance")
                    || name.contains("contrast_ratio")
                    || name.ends_with("pole")
                    || name == "over";
                let mut math = Arithmetic::default();
                math.visit_block(&f.block);
                let returns_color = matches!(&f.sig.output, ReturnType::Type(_, t) if color(t));
                if math.legacy_policy
                    || (inputs > 0 && primitive_name)
                    || ((inputs >= 2 || returns_color) && math.channels >= 2 && math.binary)
                {
                    missing.push(format!("{site}::{name}"));
                }
            }
            Item::Impl(i) if !is_test(&i.attrs) => {
                for item in &i.items {
                    if let syn::ImplItem::Fn(f) = item {
                        if !is_test(&f.attrs) {
                            let inputs = f
                                .sig
                                .inputs
                                .iter()
                                .filter(|a| matches!(a, FnArg::Typed(t) if color(&t.ty)))
                                .count();
                            let mut math = Arithmetic::default();
                            math.visit_block(&f.block);
                            let color_owner = matches!(&*i.self_ty, Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Color"));
                            if math.legacy_policy
                                || ((inputs >= 2 || color_owner)
                                    && math.channels >= 2
                                    && math.binary)
                            {
                                missing.push(format!("{site}::{}", f.sig.ident));
                            }
                        }
                    }
                }
            }
            Item::Mod(m) if !is_test(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    inspect(inner, site, missing);
                }
            }
            _ => {}
        }
    }
}
fn sweep(dir: &Path, missing: &mut Vec<String>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            sweep(&p, missing);
        } else if p.extension().is_some_and(|e| e == "rs") {
            let parsed = syn::parse_file(&fs::read_to_string(&p).unwrap())
                .expect("color sources must parse");
            inspect(&parsed.items, &p.display().to_string(), missing);
        }
    }
}
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=structural; mechanism=the required color primitives are Color methods and no production widget/style/DevTools color arithmetic is duplicated outside paint
#[test]
fn color_primitives_have_one_home() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let color_file =
        syn::parse_file(&fs::read_to_string(root.join("openapp-paint/src/color.rs")).unwrap())
            .unwrap();
    let mut methods = BTreeSet::new();
    for item in color_file.items {
        if let Item::Impl(i) = item {
            if matches!(&*i.self_ty, Type::Path(p) if p.path.is_ident("Color")) {
                for item in i.items {
                    if let syn::ImplItem::Fn(f) = item {
                        methods.insert(f.sig.ident.to_string());
                    }
                }
            }
        }
    }
    let required = ["mix", "over", "luminance", "contrast_against", "pole"];
    let absent: Vec<_> = required
        .into_iter()
        .filter(|n| !methods.contains(*n))
        .collect();
    let mut duplicates = Vec::new();
    for name in [
        "openapp-widget",
        "openapp-widgets",
        "openapp-style",
        "openapp-devtools",
        "openapp-widgets-testkit",
    ] {
        sweep(&root.join(name).join("src"), &mut duplicates);
    }
    assert!(
        absent.is_empty() && duplicates.is_empty(),
        "missing Color primitives: {absent:?}; duplicate arithmetic:\n{}",
        duplicates.join("\n")
    );
}
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=behavioural; mechanism=the actual public glyph pole chooses the higher measured WCAG contrast in the threshold band, with black/white controls
#[test]
fn glyph_pole_chooses_the_higher_contrast_reference_pair() {
    use openapp_paint::Color;

    let black = Color::rgb(0, 0, 0);
    let white = Color::rgb(255, 255, 255);
    assert!(((black).contrast_against(white) - 21.0).abs() < 1e-12);
    for (c, expected) in [
        (black, white),
        (white, black),
        (Color::rgb(0x77, 0x77, 0x77), black),
        (Color::rgb(0x80, 0x80, 0x80), black),
    ] {
        let actual = (c).pole();
        let other = if actual == black { white } else { black };
        assert_eq!(
            actual,
            expected,
            "pole for {c:?}: chosen {}, alternative {}",
            (actual).contrast_against(c),
            (other).contrast_against(c)
        );
    }
}
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=structural; mechanism=the inventory sees direct color mixing and derived closures, ignores prose/test fixtures and unrelated scalar arithmetic
#[test]
fn color_detector_discriminates_arithmetic_from_other_domains() {
    let source = "fn mix_color(a: Color,b: Color,t:f32)->Color {Color::rgba(a.r()+b.r(),a.g(),0,255)} fn raised(theme: &Theme)->Color {Color::rgb(theme.surface.r()+theme.ink.r(),0,0)} fn opaque(c:Color)->Color {if c.a()>0 && c.a()<255 {c.with_alpha(255)} else {c}} fn unrelated(a:u8,b:u8)->u8 {a+b} #[test] fn fixture(){ } // fn composite(a: Color,b: Color)";
    let mut found = Vec::new();
    inspect(
        &syn::parse_file(source).unwrap().items,
        "fixture",
        &mut found,
    );
    assert_eq!(found, ["fixture::mix_color", "fixture::raised"]);
}

// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=structural; mechanism=all three soft-capacity storage bodies use one exact-key generic cache rather than independent maps and stretched hash digests
#[test]
fn soft_capacity_caches_share_exact_key_storage() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("openapp-paint/src");
    let mut old = Vec::new();
    let mut stores = 0;
    for file in ["shadow_cache.rs", "gradient_cache.rs", "effect_cache.rs"] {
        let parsed = syn::parse_file(&fs::read_to_string(root.join(file)).unwrap()).unwrap();
        for item in parsed.items {
            if let Item::Struct(s) = item {
                let name = s.ident.to_string();
                if name.ends_with("Cache") {
                    for field in &s.fields {
                        if let Type::Path(p) = &field.ty {
                            let ident = p.path.segments.last().unwrap().ident.to_string();
                            if ident == "SoftCache" {
                                stores += 1;
                            }
                            if ident == "HashMap" {
                                old.push(format!("{file}::{name} still has independent storage"));
                            }
                        }
                    }
                }
                if name.ends_with("Key")
                    && s.fields.len() == 1
                    && matches!(s.fields.iter().next().map(|f| &f.ty), Some(Type::Array(_)))
                {
                    old.push(format!("{file}::{name} compares only a digest, rather than its exact quantized/source input"));
                }
            }
        }
    }
    assert!(
        old.is_empty() && stores >= 3,
        "one cache storage expected, found {stores}: {}",
        old.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=behavioural; mechanism=the actual surface-theme builder seeds the higher-contrast ink and meets AA for the middle greys previously classified dark, with white/black controls
#[test]
fn a_surface_theme_seeds_the_higher_contrast_ink_in_the_middle_band() {
    use openapp_paint::Color;
    for (ground, expected) in [
        (Color::rgb(119, 119, 119), Color::rgb(0, 0, 0)),
        (Color::rgb(128, 128, 128), Color::rgb(0, 0, 0)),
        (Color::rgb(255, 255, 255), Color::rgb(0, 0, 0)),
        (Color::rgb(0, 0, 0), Color::rgb(255, 255, 255)),
    ] {
        let theme = openapp_style::ThemeSpec::for_surface(ground).resolve();
        assert_eq!(theme.background, ground);
        assert_eq!(theme.surface, ground);
        assert_eq!(
            theme.on_background, expected,
            "surface {ground:?} seeded the weaker ink"
        );
        assert!(theme.on_background.contrast_against(ground) >= Color::AA_TEXT_CONTRAST);
    }
}
