//! A find presenter is an actual owned Widget, not a raw drawing adapter.
use openapp_widget::WidgetInternals;
use syn::{GenericArgument, Item, PathArguments, ReturnType, TraitItem, Type, TypeParamBound};
/// w5-148: the find bar comes from the WINDOW (`with_find_bar` /
/// `set_find_bar`), whose door is `pub type FindBarFactory = fn(..) ->
/// Box<dyn Widget>`.
fn factory_returns_widget(source: &str) -> bool {
    let file = syn::parse_file(source).unwrap();
    let Some(factory) = file.items.iter().find_map(|item| match item {
        Item::Type(item) if item.ident == "FindBarFactory" => Some(item),
        _ => None,
    }) else {
        return false;
    };
    let Type::BareFn(function) = factory.ty.as_ref() else {
        return false;
    };
    let ReturnType::Type(_, ty) = &function.output else {
        return false;
    };
    let Type::Path(path) = ty.as_ref() else {
        return false;
    };
    let Some(segment) = path.path.segments.last() else {
        return false;
    };
    if segment.ident != "Box" {
        return false;
    }
    let PathArguments::AngleBracketed(args) = &segment.arguments else {
        return false;
    };
    args.args.iter().any(|arg|matches!(arg,GenericArgument::Type(Type::TraitObject(object)) if object.bounds.iter().any(|bound|matches!(bound,TypeParamBound::Trait(bound) if bound.path.segments.last().is_some_and(|part|part.ident=="Widget")))))
}
fn adapter_retired(source: &str) -> bool {
    let file = syn::parse_file(source).unwrap();
    let mut found = false;
    for item in &file.items {
        if matches!(item,Item::Struct(item) if item.ident=="FindBarBody") {
            return false;
        }
        if let Item::Trait(item) = item {
            if item.ident == "FindBarOverlay" {
                found = true;
                if item
                    .items
                    .iter()
                    .any(|item| matches!(item,TraitItem::Fn(item) if item.sig.ident=="paint"))
                {
                    return false;
                }
            }
        }
    }
    found
}
#[test]
fn find_bar_factory_returns_an_owned_widget_and_raw_paint_adapter_is_retired() {
    assert!(
        factory_returns_widget(include_str!(
            "../../../openapp-widget/src/find_bar_overlay.rs"
        )),
        "factory must return the actual owned Widget, not a raw paint adapter"
    );
    assert!(
        adapter_retired(include_str!("../../../openapp-widget/src/__private.rs")),
        "FindBarOverlay::paint and FindBarBody must retire; ordinary Widget paint owns the node"
    );
}
#[test]
fn find_bar_factory_and_adapter_controls_reject_old_or_missing_declarations() {
    let factory =
        "pub type FindBarFactory = fn(&WidgetArena, Option<WidgetId>) -> Box<dyn crate::Widget>;";
    assert!(factory_returns_widget(factory));
    for source in [
        factory.replace("crate::Widget", "FindBarOverlay"),
        factory.replace("Box<dyn crate::Widget>", "()"),
        format!("// {factory}\ntype Other = u8;"),
    ] {
        assert!(!factory_returns_widget(&source));
    }
    let controller = "trait FindBarOverlay { fn find_next(&mut self); }";
    assert!(adapter_retired(controller));
    assert!(!adapter_retired(
        "trait FindBarOverlay { fn paint(&self,ctx:&mut PaintCtx); }"
    ));
    assert!(!adapter_retired(&format!(
        "{controller} struct FindBarBody;"
    )));
    assert!(!adapter_retired(&format!("// {controller}")));
}

#[test]
fn default_find_bar_real_owner_keeps_structural_measure_and_single_query_ax_producer() {
    crate::common::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let app = openapp_widget::WidgetApp::new(|| {
            openapp_widget::WidgetApp::root(openapp_widgets::container())
        })
        .with_find_bar(openapp_widgets::find_bar_surface);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = openapp_geo::Size {
                width: 800.0,
                height: 400.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let window = harness.app().primary_window();
        openapp_platform::window::empty_window_handle_for_test_support(window)
            .find_bar()
            .show();
        let _ = harness.dispatch_event(&openapp_platform::UiEvent::FocusGained);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        harness
            .app_mut()
            .runtime_mut(window)
            .unwrap()
            .find_bar_view()
            .expect("real presenter")
            .set_search_query("single-query-owner");
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let (owner, search) = {
            let runtime = harness.app().runtime(window).unwrap();
            let arena = runtime.arena();
            let ids = runtime.mounted_popup_ids();
            let owners = ids
                .into_iter()
                .filter(|id| {
                    arena
                        .get(*id)
                        .is_some_and(|widget| widget.as_find_bar_overlay().is_some())
                })
                .collect::<Vec<_>>();
            assert_eq!(owners.len(), 1, "one actual presenter owner");
            let id = owners[0];
            let widget = arena.get(id).unwrap();
            assert!(
                widget.type_name().ends_with("FindBar"),
                "actual stock widget: {}",
                widget.type_name()
            );
            assert_eq!(
                widget.layout_style(),
                openapp_widget::LayoutStyle::default(),
                "former wrapper's empty declaration stays authoritative"
            );
            let theme = openapp_style::Theme::light();
            let cascade = openapp_style::ComputedStyle::from_theme(&theme);
            // The measured-root contract feeds one clamped chrome measure through the
            // runtime's private proxy, while real children stay structural.
            assert!(
                matches!(
                    widget.taffy_style_contribution(),
                    Some(
                        openapp_widget::TaffyStyleContribution::StructuralContainer {
                            own_size: openapp_widget::OwnSize::Measured,
                            ..
                        }
                    )
                ),
                "the real owner retains its measured structural root"
            );
            assert!(
                widget
                    .intrinsic_size(&openapp_widget::MeasureCtx::new(
                        &cascade,
                        openapp_geo::LayoutDirection::Ltr,
                        1.0
                    ))
                    .map(|i| i.size())
                    .is_none(),
                "only the width-dependent measure hook owns preferred chrome size"
            );
            let measure = widget
                .measure_context(&openapp_widget::MeasureCtx::new(
                    &cascade,
                    openapp_geo::LayoutDirection::Ltr,
                    1.0,
                ))
                .expect("structural chrome has an explicit measure");
            assert_eq!(
                measure(openapp_widget::MeasureInput::new(None, None)).size,
                openapp_geo::Size {
                    width: 400.0,
                    height: 36.0
                }
            );
            assert_eq!(
                measure(openapp_widget::MeasureInput::new(Some(240.0), None)).size,
                openapp_geo::Size {
                    width: 240.0,
                    height: 36.0
                },
                "preferred chrome must accept its actual constrained width"
            );
            assert_eq!(
                measure(openapp_widget::MeasureInput::new(Some(800.0), None)).size,
                openapp_geo::Size {
                    width: 400.0,
                    height: 36.0
                },
                "wide allocations do not add the child width to the chrome band"
            );
            assert!(
                widget.accessibility().is_none(),
                "stock default presenter must not add a second query AX producer"
            );
            let search = openapp_widget::__private::find_bar_overlay_ref_inner(
                widget.as_find_bar_overlay().unwrap(),
            )
            .overlay_search_field_id()
            .expect("actual registered field");
            assert_eq!(
                arena
                    .get(search)
                    .unwrap()
                    .accessibility()
                    .unwrap()
                    .value
                    .as_deref(),
                Some("single-query-owner")
            );
            (id, search)
        };
        let ax = harness.ax_hits();
        assert!(
            !ax.iter().any(|hit| hit.widget_id() == Some(owner)),
            "default chrome is not a second AX text field"
        );
        let query = ax
            .iter()
            .filter(|hit| hit.node.value.as_deref() == Some("single-query-owner"))
            .collect::<Vec<_>>();
        assert_eq!(
            query.len(),
            1,
            "exactly one published current query, on the actual search field"
        );
        assert_eq!(query[0].widget_id(), Some(search));
    });
}
