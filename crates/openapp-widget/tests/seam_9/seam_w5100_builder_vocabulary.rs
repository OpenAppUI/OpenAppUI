//! w5-100: consuming builders name a value fact once; popup anchors share one input.
use std::{collections::BTreeSet, fs, path::Path};
use syn::{Expr, FnArg, Item, ReturnType, Type, Visibility};
fn path_shape(p: &syn::Path) -> String {
    let part = p.segments.last().expect("named input type");
    let mut name = part.ident.to_string();
    if let syn::PathArguments::AngleBracketed(args) = &part.arguments {
        let args: Vec<_> = args
            .args
            .iter()
            .map(|arg| match arg {
                syn::GenericArgument::Type(t) => type_shape(t),
                _ => panic!("unsupported builder type argument"),
            })
            .collect();
        name.push('<');
        name.push_str(&args.join(","));
        name.push('>');
    }
    name
}
fn type_shape(t: &Type) -> String {
    match t {
        Type::Path(p) => path_shape(&p.path),
        Type::ImplTrait(t) => t
            .bounds
            .iter()
            .map(|b| match b {
                syn::TypeParamBound::Trait(t) => path_shape(&t.path),
                _ => panic!("unexpected builder lifetime"),
            })
            .collect::<Vec<_>>()
            .join("+"),
        Type::Reference(r) => format!(
            "&{}{}",
            if r.mutability.is_some() { "mut " } else { "" },
            type_shape(&r.elem)
        ),
        _ => panic!("unsupported anchor input shape"),
    }
}
fn builders(
    items: &[Item],
    file: &Path,
    failures: &mut Vec<String>,
    anchors: &mut Vec<(String, String)>,
    count: &mut usize,
) {
    for item in items {
        match item {
            Item::Impl(i) if i.trait_.is_none() => {
                let Type::Path(owner) = &*i.self_ty else {
                    continue;
                };
                let owner = owner.path.segments.last().unwrap().ident.to_string();
                let methods: Vec<_> = i.items.iter().filter_map(|item| {
                    let syn::ImplItem::Fn(f) = item else { return None; };
                    if !matches!(f.vis, Visibility::Public(_)) || f.sig.receiver().is_none() { return None; }
                    if !matches!(&f.sig.output, ReturnType::Type(_, t) if matches!(&**t, Type::Path(p) if p.path.is_ident("Self"))) { return None; }
                    let args: Vec<_> = f.sig.inputs.iter().filter_map(|arg| if let FnArg::Typed(t) = arg { Some(&*t.ty) } else { None }).collect();
                    (args.len() == 1).then(|| (f, args[0]))
                }).collect();
                for (method, arg) in &methods {
                    let name = method.sig.ident.to_string();
                    if matches!(arg, Type::Path(p) if p.path.segments.last().unwrap().ident == "ButtonVariant")
                    {
                        *count += 1;
                        if name != "variant" {
                            failures.push(format!(
                                "{}::{owner}::{name}: ButtonVariant fact is named variant",
                                file.display()
                            ));
                        }
                    }
                    // Infer a value alias from a one-expression forwarding body,
                    // whenever the SAME type declares the canonical value builder.
                    if methods.iter().any(|(m, _)| m.sig.ident == "value")
                        && name != "value"
                        && method.block.stmts.len() == 1
                    {
                        if let syn::Stmt::Expr(Expr::MethodCall(call), None) =
                            &method.block.stmts[0]
                        {
                            if call.method == "value"
                                && matches!(&*call.receiver, Expr::Path(p) if p.path.is_ident("self"))
                            {
                                *count += 1;
                                failures.push(format!(
                                    "{}::{owner}::{name}: forwards the same fact to value",
                                    file.display()
                                ));
                            }
                        }
                    }
                    if name == "anchor_target" && matches!(owner.as_str(), "Popup" | "PopupWhen") {
                        *count += 1;
                        anchors.push((format!("{}::{owner}", file.display()), type_shape(arg)));
                    }
                }
            }
            Item::Mod(m) => {
                if let Some((_, children)) = &m.content {
                    builders(children, file, failures, anchors, count);
                }
            }
            _ => {}
        }
    }
}
fn inspect(source: &str) -> (Vec<String>, Vec<(String, String)>, usize) {
    let parsed = syn::parse_file(source).expect("valid builder source");
    let mut bad = Vec::new();
    let mut anchors = Vec::new();
    let mut count = 0;
    builders(
        &parsed.items,
        Path::new("fixture.rs"),
        &mut bad,
        &mut anchors,
        &mut count,
    );
    (bad, anchors, count)
}
fn sweep(
    dir: &Path,
    failures: &mut Vec<String>,
    anchors: &mut Vec<(String, String)>,
    count: &mut usize,
) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sweep(&path, failures, anchors, count);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let source = fs::read_to_string(&path).unwrap();
            // Every rule below is about a method or a type with one of these names.
            if !["ButtonVariant", "PressVariant", "value", "anchor_target"]
                .iter()
                .any(|word| xtask::walk::has_word(&source, word))
            {
                continue;
            }
            let parsed = syn::parse_file(&source).expect("all builder sources must parse");
            builders(&parsed.items, &path, failures, anchors, count);
        }
    }
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=variant facts and inferred value forwarding aliases share canonical builder names, while both popup builders accept the ruled reactive target type
#[test]
fn value_facts_have_one_spelling_and_popup_targets_have_one_input() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut bad = Vec::new();
    let mut anchors = Vec::new();
    let mut count = 0;
    for name in ["openapp-widget", "openapp-widgets", "openapp-devtools"] {
        sweep(
            &root.join(name).join("src"),
            &mut bad,
            &mut anchors,
            &mut count,
        );
    }
    assert!(count >= 4, "empty builder census");
    assert_eq!(
        anchors.len(),
        2,
        "both public popup builders must be covered: {anchors:?}"
    );
    let canonical = "Into<MaybeSignal<Option<WidgetId>>>";
    for (site, shape) in &anchors {
        if shape != canonical {
            bad.push(format!(
                "{site}::anchor_target: {shape}, expected {canonical}"
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "builder vocabulary drift: {}",
        bad.join("\n")
    );
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=synthetic aliases and incompatible anchor types are found without classifying unrelated variant enums or prose as the same fact
#[test]
fn vocabulary_detector_distinguishes_value_aliases_and_domain_types() {
    let old = "struct A; impl A {pub fn with_variant(self, v: ButtonVariant)->Self {self} pub fn value(self,v:bool)->Self {self} pub fn selection(self,v:bool)->Self {self.value(v)} } struct Popup; impl Popup {pub fn anchor_target(self,v:WidgetId)->Self{self}}";
    let (bad, anchors, n) = inspect(old);
    assert_eq!(bad.len(), 2);
    assert_eq!(anchors[0].1, "WidgetId");
    assert_eq!(n, 3);
    let good = "struct A; impl A {pub fn variant(self,v:ButtonVariant)->Self {self} pub fn with_variant(self,v:OtherVariant)->Self {self} } struct PopupWhen; impl PopupWhen {pub fn anchor_target(self,v:impl Into<MaybeSignal<Option<WidgetId>>>)->Self{self}} // selection(value)";
    let (bad, anchors, n) = inspect(good);
    assert!(bad.is_empty());
    assert_eq!(n, 2);
    assert_eq!(
        anchors
            .iter()
            .map(|(_, s)| s.as_str())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["Into<MaybeSignal<Option<WidgetId>>>"])
    );
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=a deferred target is stored without executing user code and the actual Runtime popup mount resolves the latest source value
#[test]
fn direct_popup_defers_target_resolution_until_open() {
    openapp_test_worker::on_main(|| {
        use openapp_geo::Size;
        use openapp_widget::{PaintCtx, Renderable, Widget};
        struct Body;
        impl Renderable for Body {
            fn paint(
                &self,
                _: &mut PaintCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
            }
        }
        impl Widget for Body {
            fn intrinsic_size(
                &self,
                _: &openapp_widget::MeasureCtx<'_>,
            ) -> Option<openapp_widget::IntrinsicSize> {
                Some(openapp_widget::IntrinsicSize::new(Size {
                    width: 30.0,
                    height: 20.0,
                }))
            }
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
        }
        let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::from_raw(
            std::num::NonZeroU64::new(5100).unwrap(),
        ));
        let root = runtime.insert_dyn_scoped(Box::new(Body)).0;
        runtime.set_root(root);
        let target = openapp_signals::Signal::new(None::<openapp_geo::WidgetId>);
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        let popup = openapp_widget::Popup::new(Body).anchor_target(
            openapp_signals::MaybeSignal::computed({
                let target = target.clone();
                let reads = reads.clone();
                move || {
                    reads.set(reads.get() + 1);
                    target.get()
                }
            }),
        );
        assert_eq!(
            reads.get(),
            0,
            "the builder must not evaluate a deferred target"
        );
        target.set(Some(root));
        let mounted = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        assert!(reads.get() > 0, "the actual open consumes the source");
        let popup = runtime
            .widget::<openapp_widget::Popup>(mounted.widget_id())
            .unwrap();
        assert_eq!(
            popup.anchor_target_id(),
            Some(root),
            "mount's public target agrees with the current source"
        );
        assert_eq!(
            openapp_widget::WidgetInternals::popup_anchor_target_for_overlay_paint(&*popup),
            Some(root)
        );
    });
}
