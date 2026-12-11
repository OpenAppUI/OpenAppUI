//! W7-10: measure changes must follow every shaping input; font creation has one owner.
#![forbid(unsafe_code)]

use openapp_geo::LayoutDirection;
use openapp_geo::Size;
use openapp_paint::{Color, Paragraph};
use openapp_style::ComputedStyle;
use openapp_text::{TextLayoutEngine, TextStyle};
use syn::visit::Visit;

const CONTENT: &str = "iiii mmmm word word";
type StyleChange = (&'static str, fn(&mut TextStyle));

/// The size the widget's measure door answers at a 10 000 px width under a
/// cascade with these spacings — the closure the connected solve calls, on
/// the same per-widget memo. Heat 3 / U5-1 b2: was `Renderable::layout` on a
/// hand-built `LayoutCtx`.
fn measure(widget: &openapp_widgets::Text, letter: f32, word: f32) -> Size {
    let mut theme = ComputedStyle::root_default();
    theme.font_size = 14.0;
    theme.letter_spacing = letter;
    theme.word_spacing = word;
    let ctx = openapp_widget::MeasureCtx::new(&theme, openapp_geo::LayoutDirection::Ltr, 1.0);
    let measure = openapp_widget::Widget::measure_context(widget, &ctx)
        .expect("Text declares a measure door");
    measure(openapp_widget::MeasureInput::new(Some(10_000.0), None)).size
}

fn spacing_change(letter: f32, word: f32) {
    crate::common::on_main(move || {
        let widget = openapp_widgets::text(CONTENT);
        let before = measure(&widget, 0.0, 0.0);
        let before_misses = widget.measure_memo_misses_for_test();
        let mut style = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
        style.font_family = ComputedStyle::root_default().font_family;
        style.letter_spacing = letter;
        style.word_spacing = word;
        let oracle = TextLayoutEngine::new()
            .layout(CONTENT, &style, f32::INFINITY, LayoutDirection::Ltr)
            .intrinsic_size();
        assert!(
            oracle.width > before.width + 8.0,
            "positive control: spacing must move the oracle width"
        );
        let after = measure(&widget, letter, word);
        assert!((after.width - oracle.width).abs() <= 1.0,
            "w7-10: changed spacing served stale measurement: before={before:?}, after={after:?}, oracle={oracle:?}");
        assert!(
            widget.measure_memo_misses_for_test() > before_misses,
            "spacing must miss the memo"
        );
        let misses = widget.measure_memo_misses_for_test();
        let repeated = measure(&widget, letter, word);
        assert_eq!(after, repeated);
        assert_eq!(
            widget.measure_memo_misses_for_test(),
            misses,
            "unchanged spacing must cache"
        );
    });
}

#[test]
fn letter_spacing_changes_the_cached_measurement() {
    spacing_change(3.0, 0.0);
}

#[test]
fn word_spacing_changes_the_cached_measurement() {
    spacing_change(0.0, 12.0);
}

#[derive(Default)]
struct Constructors {
    collection: usize,
    manager: usize,
    collection_aliases: std::collections::HashSet<String>,
    manager_aliases: std::collections::HashSet<String>,
}

impl<'ast> Visit<'ast> for Constructors {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if item.ident != "tests" {
            syn::visit::visit_item_mod(self, item);
        }
    }
    fn visit_use_rename(&mut self, item: &'ast syn::UseRename) {
        let original = item.ident.to_string();
        if original == "FontCollection" || self.collection_aliases.contains(&original) {
            self.collection_aliases.insert(item.rename.to_string());
        }
        if original == "FontMgr" || self.manager_aliases.contains(&original) {
            self.manager_aliases.insert(item.rename.to_string());
        }
    }
    fn visit_macro(&mut self, item: &'ast syn::Macro) {
        if item
            .path
            .segments
            .last()
            .is_some_and(|p| p.ident == "thread_local")
        {
            let declarations = syn::parse2::<syn::File>(item.tokens.clone())
                .expect("thread_local declarations parse");
            self.visit_file(&declarations);
        }
    }
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = call.func.as_ref() {
            let names: Vec<_> = path
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if names.len() >= 2 && names.last().is_some_and(|n| n == "new") {
                let ty = &names[names.len() - 2];
                if ty == "FontCollection" || self.collection_aliases.contains(ty) {
                    self.collection += 1;
                }
                if ty == "FontMgr" || self.manager_aliases.contains(ty) {
                    self.manager += 1;
                }
            }
        }
        syn::visit::visit_expr_call(self, call);
    }
}

fn constructors(source: &str) -> Constructors {
    let parsed = syn::parse_file(source).expect("valid Rust source");
    let mut result = Constructors::default();
    result.visit_file(&parsed);
    result
}

#[test]
fn constructor_audit_ignores_comments_strings_and_test_modules() {
    let control = constructors(
        r#"
        // FontMgr::new(); FontCollection::new();
        fn production() { let _ = "FontMgr::new()"; let _ = FontCollection::new(); }
        #[cfg(test)] mod tests { fn probe() { FontMgr::new(); } }
    "#,
    );
    assert_eq!(control.collection, 1);
    assert_eq!(control.manager, 0);
    let positive = constructors("fn production() { skia_safe::FontMgr::new(); }");
    assert_eq!(positive.manager, 1);
    let macro_control = constructors("use skia_safe::textlayout::FontCollection as Alias; thread_local! { static FC: Alias = Alias::new(); static M: FontMgr = FontMgr::new(); }");
    assert_eq!(macro_control.collection, 1);
    assert_eq!(macro_control.manager, 1);
}

#[test]
fn text_entry_points_do_not_construct_their_own_default_fonts() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../openapp-text/src");
    let mut findings = Vec::new();
    for file in ["paragraph.rs", "layout.rs"] {
        let source = std::fs::read_to_string(root.join(file)).unwrap();
        let observed = constructors(&source);
        if observed.collection != 0 || observed.manager != 0 {
            findings.push(format!(
                "{file}: {} collection / {} manager constructors",
                observed.collection, observed.manager
            ));
        }
    }
    assert!(
        findings.is_empty(),
        "w7-10: text entry points must consume one default-font owner:\n{}",
        findings.join("\n")
    );
}

#[test]
fn changing_content_cannot_retain_an_unbounded_measure_history() {
    crate::common::on_main(|| {
        let content = openapp_signals::Signal::new(CONTENT.to_string());
        let widget = openapp_widgets::text(content.clone());
        let first = measure(&widget, 0.0, 0.0);
        for n in 0..300 {
            content.set(format!("distinct content {n}"));
            measure(&widget, 0.0, 0.0);
        }
        let misses = widget.measure_memo_misses_for_test();
        content.set(CONTENT.to_string());
        assert_eq!(measure(&widget, 0.0, 0.0), first);
        assert!(
            widget.measure_memo_misses_for_test() > misses,
            "w7-10: the oldest value survived a 300-value soak; measurement history is unbounded"
        );
    });
}

#[test]
fn one_key_distinguishes_each_style_option_and_fallback_input() {
    use openapp_geo::LayoutDirection;
    use openapp_text::{ParagraphOptions, ShapingKey};
    let style = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
    let options = ParagraphOptions::default();
    let key = ShapingKey::new(&style, &options, LayoutDirection::Ltr);
    let changes: &[StyleChange] = &[
        ("size", |s| s.font_size = 14.001),
        ("ink", |s| s.color = Color::rgb(1, 0, 0)),
        ("family", |s| s.font_family = "different family".into()),
        ("weight", |s| s.weight = openapp_text::FontWeight::Bold),
        ("style", |s| s.style = openapp_text::FontStyle::Italic),
        ("align", |s| s.align = openapp_text::TextAlign::End),
        ("direction", |s| s.direction = LayoutDirection::Rtl),
        ("decoration", |s| {
            s.decoration = openapp_text::TextDecoration::Underline
        }),
        ("letter spacing", |s| s.letter_spacing = 0.001),
        ("word spacing", |s| s.word_spacing = 0.001),
        ("content scale", |s| s.content_scale = 1.001),
    ];
    for (name, change) in changes {
        let mut changed = style.clone();
        change(&mut changed);
        assert_ne!(
            key,
            ShapingKey::new(&changed, &options, LayoutDirection::Ltr),
            "missing {name}"
        );
    }
    for (name, changed) in [
        ("cap", options.with_max_lines(Some(1))),
        ("ellipsis", options.with_ellipsis(true)),
        ("line height", options.with_line_height(Some(2.0))),
        ("tab stops", options.with_tab_width(Some(24.0))),
    ] {
        assert_ne!(
            key,
            ShapingKey::new(&style, &changed, LayoutDirection::Ltr),
            "missing {name}"
        );
    }
    assert_ne!(key, ShapingKey::new(&style, &options, LayoutDirection::Rtl));
    assert_eq!(key, ShapingKey::new(&style, &options, LayoutDirection::Ltr));
}

// The rule: one byte decoder plus infallible registration of a validated Font.
fn font_registration_findings(source: &str) -> Vec<String> {
    #[derive(Default)]
    struct Signature {
        retired: bool,
        registration: bool,
    }
    impl<'a> Visit<'a> for Signature {
        fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
            if item.ident != "tests" {
                syn::visit::visit_item_mod(self, item);
            }
        }
        fn visit_impl_item_fn(&mut self, item: &'a syn::ImplItemFn) {
            if item.sig.ident == "register_ttf" {
                self.retired = true;
            }
            if item.sig.ident == "register_font" {
                let validated = item.sig.inputs.iter().nth(1).is_some_and(|arg|
                    matches!(arg, syn::FnArg::Typed(arg) if matches!(arg.ty.as_ref(), syn::Type::Reference(reference)
                        if reference.mutability.is_none() && matches!(reference.elem.as_ref(), syn::Type::Path(path)
                            if path.path.segments.last().is_some_and(|segment| segment.ident == "Font")))));
                self.registration =
                    validated && matches!(item.sig.output, syn::ReturnType::Default);
            }
        }
    }
    let mut signature = Signature::default();
    signature.visit_file(&syn::parse_file(source).expect("valid Rust source"));
    let mut findings = Vec::new();
    if signature.retired {
        findings.push("retired byte-input register_ttf remains".into());
    }
    if !signature.registration {
        findings.push("register_font must take &Font and return unit".into());
    }
    findings
}

#[test]
fn font_door_audit_checks_live_signatures_and_ignores_doc_claims() {
    let valid = r#"
        // register_ttf(bytes, family) -> Result<(), PaintError>
        impl Collection { pub fn register_font(&mut self, font: &paint::Font, family: &str) {} }
    "#;
    assert!(font_registration_findings(valid).is_empty());
    for invalid in [
        "impl Collection { pub fn register_ttf(&mut self, bytes: &[u8], family: &str) {} }",
        "impl Collection { pub fn register_font(&mut self, bytes: &[u8], family: &str) {} }",
        "impl Collection { pub fn register_font(&mut self, font: &Font, family: &str) -> Result<(), E> {} }",
    ] { assert!(!font_registration_findings(invalid).is_empty(), "detector must reject wrong door: {invalid}"); }
}

#[test]
fn font_registration_takes_validated_fonts_in_both_backends() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../openapp-text/src");
    let mut findings = Vec::new();
    for file in ["font_collection.rs", "font_collection_stub.rs"] {
        let source = std::fs::read_to_string(root.join(file)).unwrap();
        findings.extend(
            font_registration_findings(&source)
                .into_iter()
                .map(|finding| format!("{file}: {finding}")),
        );
    }
    assert!(
        findings.is_empty(),
        "w7-10: owner-approved validated-font door is missing:\n{}",
        findings.join("\n")
    );
}

#[test]
fn distinct_shaping_advances_do_not_collide_in_the_painter_cache() {
    crate::common::on_main(|| {
        let engine = TextLayoutEngine::new();
        let content = "i".repeat(2000);
        let mut a = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
        a.letter_spacing = 0.001;
        let mut b = a.clone();
        b.letter_spacing = 0.002;
        let first = engine.layout(&content, &a, f32::INFINITY, LayoutDirection::Ltr);
        let second = engine.layout(&content, &b, f32::INFINITY, LayoutDirection::Ltr);
        assert!(
            (first.intrinsic_size().width - second.intrinsic_size().width).abs() > 1.0,
            "positive control: the two styles must actually produce different advances"
        );
        assert_ne!(
            first.cache_key(),
            second.cache_key(),
            "w7-10: the painter cache merges distinct advances after centi-pixel projection"
        );
    });
}

#[test]
fn exact_painter_inputs_compare_values_even_when_hashes_collide() {
    use std::hash::{Hash, Hasher};
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Collision(u32);
    impl Hash for Collision {
        fn hash<H: Hasher>(&self, state: &mut H) {
            0_u32.hash(state);
        }
    }
    let base = || {
        openapp_paint::PaintCacheKey::new("same text".into(), "".into(), 14.0, 255, f32::INFINITY)
    };
    let a = base().with_shaping_inputs(Collision(1));
    let b = base().with_shaping_inputs(Collision(2));
    let hash = |key: &openapp_paint::PaintCacheKey| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        key.hash(&mut hasher);
        hasher.finish()
    };
    assert_eq!(hash(&a), hash(&b), "positive control: deliberately collide");
    assert_ne!(
        a, b,
        "hash equality must never substitute for typed value equality"
    );
    assert_eq!(a, base().with_shaping_inputs(Collision(1)));
    assert_ne!(
        base().with_shaping_inputs(1_u32),
        base().with_shaping_inputs(1_u64)
    );
}

#[test]
fn the_editor_paragraph_cache_embeds_the_canonical_key() {
    struct CacheFields(bool);
    impl<'a> Visit<'a> for CacheFields {
        fn visit_item_struct(&mut self, item: &'a syn::ItemStruct) {
            if item.ident == "TypographyKey" {
                self.0 = item.fields.iter().any(|field| matches!(&field.ty, syn::Type::Path(path)
                    if path.path.segments.last().is_some_and(|segment| segment.ident == "ShapingKey")));
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = std::fs::read_to_string(root.join("src/field_paragraph_cache.rs")).unwrap();
    let mut fields = CacheFields(false);
    fields.visit_file(&syn::parse_file(&source).unwrap());
    assert!(
        fields.0,
        "w7-10: editor TypographyKey still copies shaping fields instead of owning ShapingKey"
    );
}
