#[test]
fn radio_current_regions_are_one_derived_bundle() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/radio.rs"),
    )
    .unwrap();
    let ast = syn::parse_file(&source).unwrap();
    let group = ast
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Struct(s) if s.ident == "RadioGroup" => Some(s),
            _ => None,
        })
        .unwrap();
    for field in &group.fields {
        assert!(
            !field
                .ident
                .as_ref()
                .is_some_and(|id| id == "option_rects" || id == "prepared_line_height"),
            "radio current geometry must derive from its owner"
        );
    }
    assert!(source.contains("GeometryMount::derived("));
    assert!(
        source.contains("PreparedGeometry<Rc<RadioGeometry>>"),
        "pointer readers must share one immutable geometry bundle"
    );
}

#[test]
#[cfg(feature = "__test-support")]
fn radio_live_label_style_and_bounds_reflow_without_preparation() {
    use openapp_geo::space::{Committed, Point, Rect};
    use openapp_geo::{LayoutDirection, Size};
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_style::{ComputedStyle, Theme};
    use openapp_widget::{GeometryBinding, Widget};
    use std::rc::Rc;
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let label = Signal::new(String::from("A"));
            let radio = openapp_widgets::radio_group(Signal::new(0usize))
                .option(0, label.clone())
                .option(1, "B")
                .orientation(openapp_widgets::Orientation::Horizontal);
            let bounds = Signal::new(Some(Rect::<Committed>::new(100.0, 200.0, 500.0, 60.0)));
            let direction = Signal::new(LayoutDirection::Ltr);
            let theme = Signal::new_shared_payload(Some(Rc::new(Theme::light())));
            let style = Signal::new(Some(ComputedStyle::from_theme(&Theme::light())));
            let bits = Signal::new(0);
            let _binding = radio
                .geometry()
                .unwrap()
                .bind(GeometryBinding::detached_with_theme(
                    bounds.read_only(),
                    direction.read_only(),
                    style.read_only(),
                    theme.read_only(),
                    bits.read_only(),
                ));
            crate::common::refresh_widget_geometry(&radio, bounds.peek().unwrap());
            let before = radio.option_rects_for_test();
            assert_eq!(before.len(), 2);
            label.set(String::from("A substantially longer choice"));
            SignalRuntime::settle_derived();
            let longer = radio.option_rects_for_test();
            assert!(longer[0].size.width > before[0].size.width);
            assert!(longer[1].origin.x > before[1].origin.x);
            let mut changed = style.peek().unwrap();
            changed.font_size *= 1.5;
            style.set(Some(changed));
            SignalRuntime::settle_derived();
            let styled = radio.option_rects_for_test();
            assert!(styled[0].size.width > longer[0].size.width);
            bounds.set(Some(Rect {
                origin: Point::new(150.0, 240.0),
                size: Size {
                    width: 600.0,
                    height: 80.0,
                },
            }));
            SignalRuntime::settle_derived();
            let moved = radio.option_rects_for_test();
            assert_eq!(moved[0].origin.x - styled[0].origin.x, 50.0);
            assert_eq!(moved[0].size.height, 80.0);
            direction.set(LayoutDirection::Rtl);
            SignalRuntime::settle_derived();
            let mirrored = radio.option_rects_for_test();
            assert!(mirrored[0].origin.x > mirrored[1].origin.x);
            let cells = radio.accessibility_items().unwrap();
            assert_eq!(cells.items.len(), 2);
            assert!(
                cells.items[0].rect.unwrap()[0] > cells.items[1].rect.unwrap()[0],
                "AX follows the same live mirrored geometry"
            );
        })
    });
}
