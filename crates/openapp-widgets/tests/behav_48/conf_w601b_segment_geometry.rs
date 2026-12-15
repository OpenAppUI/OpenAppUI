#[test]
fn segmented_current_bands_are_derived_and_animation_is_retained() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/segmented_control/mod.rs"),
    )
    .unwrap();
    let ast = syn::parse_file(&source).unwrap();
    let control = ast
        .items
        .iter()
        .find_map(|i| match i {
            syn::Item::Struct(s) if s.ident == "SegmentedControl" => Some(s),
            _ => None,
        })
        .unwrap();
    assert!(
        !control
            .fields
            .iter()
            .any(|f| f.ident.as_ref().is_some_and(|n| n == "segment_rects")),
        "no mutable current band snapshot"
    );
    assert!(source.contains("PreparedGeometry<Rc<Vec<Rect<Visual>>>>"));
    assert!(source.contains("GeometryMount::derived("));
    assert!(
        source.contains("Animated<Rect<Visual>>"),
        "indicator history must remain an animation resource"
    );
    assert!(
        source.contains("fn current_target("),
        "animation target reads live derived geometry"
    );
}

#[test]
#[cfg(feature = "__test-support")]
fn segmented_resize_direction_and_ax_follow_current_bands_without_prepare() {
    use openapp_geo::{
        space::{Committed, Rect},
        LayoutDirection,
    };
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_widget::{GeometryBinding, Widget};
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let ctrl = openapp_widgets::segmented_control(Signal::new(0usize))
                .segment(0, "A")
                .segment(1, "B")
                .segment(2, "C");
            let bounds = Signal::new(Some(Rect::<Committed>::new(100.0, 200.0, 300.0, 40.0)));
            let direction = Signal::new(LayoutDirection::Ltr);
            let _binding = ctrl.geometry().unwrap().bind(GeometryBinding::detached(
                bounds.read_only(),
                direction.read_only(),
            ));
            crate::common::refresh_widget_geometry(&ctrl, bounds.peek().unwrap());
            let original = ctrl.segment_rect_for_test(0).unwrap();
            assert_eq!(original.origin.x, 100.0);
            bounds.set(Some(Rect::new(150.0, 240.0, 600.0, 48.0)));
            direction.set(LayoutDirection::Rtl);
            SignalRuntime::settle_derived();
            let first = ctrl.segment_rect_for_test(0).unwrap();
            let last = ctrl.segment_rect_for_test(2).unwrap();
            assert_eq!(first.origin.x, 550.0);
            assert_eq!(first.size.width, 200.0);
            assert_eq!(last.origin.x, 150.0);
            let items = ctrl.accessibility_items().unwrap();
            assert_eq!(items.items.len(), 3);
            assert_eq!(items.items[0].rect.unwrap()[0], 400.0);
            assert_eq!(items.items[2].rect.unwrap()[0], 0.0);
        })
    });
}
