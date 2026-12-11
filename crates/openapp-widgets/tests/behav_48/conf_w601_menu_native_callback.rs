#[test]
fn menu_factory_has_no_backend_paint_capability() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../openapp-widget/src/runtime/window_chrome.rs");
    let source = std::fs::read_to_string(path).unwrap();
    let ast = syn::parse_file(&source).unwrap();
    // RE-POINTED (api-frame-key-menu-closure): the factory was a bare `fn` pointer
    // alias; it is a closure handle now — `struct MenuBarFactory(Rc<dyn Fn(..)>)`
    // built by `MenuBarFactory::new(impl Fn(&MenuDef, WindowId) -> Box<dyn Widget>)`
    // — so the pinned signature is the `Fn` bound of `new`'s builder parameter.
    // RE-POINTED (api-deref-removal): the factory received `&WidgetArena`; it now
    // receives the installed model and the receiving window (owner ruling: a custom
    // bar renders the same `MenuDef` a native bar would). The contract this pins is
    // unchanged — the exact inputs, and never an active backend Painter or PaintCtx.
    assert!(
        ast.items
            .iter()
            .any(|item| matches!(item, syn::Item::Struct(s) if s.ident == "MenuBarFactory")),
        "the per-window factory is a real struct (a closure handle)"
    );
    let new = ast.items.iter().find_map(|item| match item {
        syn::Item::Impl(imp) if imp.trait_.is_none()
            && matches!(&*imp.self_ty, syn::Type::Path(p) if p.path.is_ident("MenuBarFactory")) =>
            imp.items.iter().find_map(|i| match i { syn::ImplItem::Fn(f) if f.sig.ident == "new" => Some(f), _ => None }),
        _ => None,
    }).expect("MenuBarFactory::new, the one constructor");
    let syn::FnArg::Typed(build) = new.sig.inputs.first().expect("new(build)") else {
        panic!("new takes the builder")
    };
    let syn::Type::ImplTrait(bounds) = &*build.ty else {
        panic!("the builder is an `impl Fn` bound")
    };
    let signature = bounds
        .bounds
        .iter()
        .find_map(|b| match b {
            syn::TypeParamBound::Trait(t) => match &t.path.segments.last().unwrap().arguments {
                syn::PathArguments::Parenthesized(args)
                    if t.path.segments.last().unwrap().ident == "Fn" =>
                {
                    Some(args)
                }
                _ => None,
            },
            _ => None,
        })
        .expect("an `Fn(..) -> ..` bound");
    let last = |ty: &syn::Type| match ty {
        syn::Type::Reference(reference) => match &*reference.elem {
            syn::Type::Path(path) => path
                .path
                .segments
                .last()
                .map(|part| format!("&{}", part.ident)),
            _ => None,
        },
        syn::Type::Path(path) => path.path.segments.last().map(|part| part.ident.to_string()),
        _ => None,
    };
    let inputs: Vec<_> = signature.inputs.iter().map(last).collect();
    assert_eq!(inputs, [Some("&MenuDef".to_owned()), Some("WindowId".to_owned())],
        "menu factories receive the installed model and the window, never an active backend Painter or PaintCtx");
    let syn::ReturnType::Type(_, result) = &signature.output else {
        panic!("factory must return the actual widget")
    };
    assert!(
        matches!(&**result, syn::Type::Path(path) if path.path.segments.last().is_some_and(|part| part.ident == "Box"))
    );
}

#[test]
#[cfg(feature = "__test-support")]
fn native_menu_strip_and_overlay_viewport_use_the_receiving_window_extent() {
    use openapp_geo::{Rect as WindowRect, Size};
    use openapp_paint::test_support::{MockPainter, PaintCall};
    use openapp_platform::WindowId;
    use openapp_platform_services::{MenuDef, MenuItem};
    use openapp_widget::{Runtime, Sizable};
    use std::{cell::RefCell, num::NonZeroU64};
    thread_local! { static SEEN: RefCell<Vec<(WindowId, WindowRect)>> = const { RefCell::new(Vec::new()) }; }
    fn see(ctx: &mut openapp_widget::NativeOverlayCtx<'_>) {
        SEEN.with(|seen| seen.borrow_mut().push((ctx.window_id(), ctx.viewport())));
    }
    crate::common::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let previous = openapp_widget::set_devtools_overlay_paint_callback(see);
        struct Restore(Option<for<'a> fn(&mut openapp_widget::NativeOverlayCtx<'a>)>);
        impl Drop for Restore {
            fn drop(&mut self) {
                if let Some(callback) = self.0 {
                    openapp_widget::set_devtools_overlay_paint_callback(callback);
                } else {
                    openapp_widget::clear_devtools_overlay_paint_callback();
                }
            }
        }
        let _restore = Restore(previous);
        SEEN.with(|seen| seen.borrow_mut().clear());
        for (id, size) in [
            (
                0x60140801,
                Size {
                    width: 280.0,
                    height: 190.0,
                },
            ),
            (
                0x60140802,
                Size {
                    width: 340.0,
                    height: 230.0,
                },
            ),
        ] {
            let window = WindowId::from_raw(NonZeroU64::new(id).unwrap());
            openapp_platform_services::menu::registry::register_menu_bar(window,
                MenuDef::new("File", vec![MenuItem::item("Open", None, "u48.fixture.crates.openapp-widgets.tests.behav_44.conf_w601_menu_native_callback.rs:42", openapp_signals::Event::new())]));
            struct MenuGuard(WindowId);
            impl Drop for MenuGuard {
                fn drop(&mut self) {
                    openapp_platform_services::menu::registry::clear_menu_bar(self.0);
                }
            }
            let _menu = MenuGuard(window);
            let mut runtime = Runtime::new(window);
            runtime.set_menu_bar_factory(openapp_widget::MenuBarFactory::new(|_, _| {
                Box::new(openapp_widgets::MenuBar::auto())
            }));
            let root = runtime.scope_run(|| openapp_widgets::container().width(80.0).height(50.0));
            let (root, _) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(root);
            let mut painter = MockPainter::new();
            runtime.tick(&[], size, &mut painter);
            // The strip is the band type × the density at the window root cascade.
            let strip_h = openapp_widget::menu_bar_strip_height(
                &openapp_style::ComputedStyle::root_default(),
            );
            let strips: Vec<_> = painter
                .calls
                .iter()
                .filter_map(|call| match call {
                    PaintCall::FillRect { rect, .. } if rect.size.height == strip_h => Some(*rect),
                    _ => None,
                })
                .collect();
            assert_eq!(
                strips.len(),
                1,
                "one actual registered menu strip must paint"
            );
            assert_eq!(
                (
                    strips[0].origin.x,
                    strips[0].origin.y,
                    strips[0].size.width,
                    strips[0].size.height
                ),
                (0.0, 0.0, size.width, strip_h),
                "native menu chrome must not inherit a narrow content root allocation"
            );
            assert_eq!(SEEN.with(|seen| *seen.borrow().last().unwrap()), (window, WindowRect::new(0.0,0.0,size.width,size.height)),
                "native overlay viewport includes the menu strip and keeps the actual receiving window");
        }
    });
}
