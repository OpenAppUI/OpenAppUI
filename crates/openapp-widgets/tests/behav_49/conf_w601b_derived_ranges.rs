//! Range controls consume current canonical geometry without a prepare stamp.
use syn::visit::{self, Visit};
fn copied_geometry(source: &str) -> Vec<String> {
    struct Scan(Vec<String>);
    impl<'ast> Visit<'ast> for Scan {
        fn visit_field(&mut self, field: &'ast syn::Field) {
            let syn::Type::Path(path) = &field.ty else {
                return;
            };
            if path.path.segments.last().is_none_or(|p| p.ident != "Cell") {
                return;
            }
            struct Shape(bool);
            impl<'ast> Visit<'ast> for Shape {
                fn visit_type_path(&mut self, path: &'ast syn::TypePath) {
                    self.0 |= path.path.segments.last().is_some_and(|p| {
                        p.ident == "LinearTrack"
                            || p.ident == "SliderGeometry"
                            || p.ident == "Point"
                    });
                    visit::visit_type_path(self, path);
                }
            }
            let mut shape = Shape(false);
            shape.visit_type(&field.ty);
            if shape.0 {
                self.0.push(field.ident.as_ref().unwrap().to_string());
            }
        }
    }
    let mut scan = Scan(Vec::new());
    scan.visit_file(&syn::parse_file(source).unwrap());
    scan.0
}
#[test]
fn slider_range_and_dial_do_not_store_track_or_center_copies() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut findings = Vec::new();
    for name in ["slider", "range_slider", "dial"] {
        let source = std::fs::read_to_string(root.join(format!("src/{name}.rs"))).unwrap();
        for field in copied_geometry(&source) {
            findings.push(format!("{name}::{field}"));
        }
    }
    assert!(
        findings.is_empty(),
        "derive range geometry from canonical inputs: {findings:?}"
    );
}
#[test]
fn range_copy_control_detects_renamed_track_and_center() {
    assert_eq!(
        copied_geometry("struct A { renamed: Cell<LinearTrack> }"),
        ["renamed"]
    );
    assert_eq!(
        copied_geometry("struct A { renamed: Cell<(Point, f32)> }"),
        ["renamed"]
    );
    assert!(copied_geometry(
        "struct A { output: Rc<PreparedGeometry<LinearTrack>>, dragging: Cell<bool> }"
    )
    .is_empty());
}

#[test]
#[cfg(feature = "__test-support")]
fn range_controls_resize_without_reprepare_changes_real_drag_and_indicator_geometry() {
    use openapp_geo::{
        space::{Point, Rect},
        LayoutDirection,
    };
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_style::{ComputedStyle, Theme};
    use openapp_widget::{GeometryBinding, Widget};
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let initial = Rect::new(40.0, 20.0, 100.0, 40.0);
            let bounds = Signal::new(Some(initial));
            let direction = Signal::new(LayoutDirection::Ltr);
            let theme = Signal::new_shared_payload(Some(std::rc::Rc::new(Theme::light())));
            let style = Signal::new(Some(ComputedStyle::from_theme(
                theme.peek().as_ref().unwrap(),
            )));
            let bits = Signal::new(0);
            let value = Signal::new(0.0_f32);
            let slider = openapp_widgets::slider(value.clone()).range(0.0, 1.0);
            let pair = Signal::new((0.0_f32, 1.0_f32));
            let range = openapp_widgets::range_slider(pair.clone()).range(0.0, 1.0);
            let dial = openapp_widgets::dial(Signal::new(0.5_f32)).range(0.0, 1.0);
            for widget in [&slider as &dyn Widget, &range, &dial] {
                let _ = widget
                    .geometry()
                    .unwrap()
                    .bind(GeometryBinding::detached_with_theme(
                        bounds.read_only(),
                        direction.read_only(),
                        style.read_only(),
                        theme.read_only(),
                        bits.read_only(),
                    ));
                crate::common::refresh_widget_geometry(widget, initial);
            }
            SignalRuntime::settle_derived();
            let point = Point::new(initial.origin.x + 50.0, initial.origin.y + 20.0);
            slider.drag_to_for_test(point);
            range.drag_thumb_to_for_test(
                true,
                Point::new(point.x - initial.origin.x, point.y - initial.origin.y),
            );
            let initial_slider = value.peek();
            let initial_range = pair.peek().0;
            let initial_indicator = dial.indicator_center_for_test(0.5);
            bounds.set(Some(Rect::new(40.0, 20.0, 220.0, 80.0)));
            SignalRuntime::settle_derived();
            // No prepare/layout/paint after publishing the changed bound.
            slider.drag_to_for_test(point);
            range.drag_thumb_to_for_test(
                true,
                Point::new(point.x - initial.origin.x, point.y - initial.origin.y),
            );
            assert!(
                value.peek() < initial_slider - 0.1,
                "slider drag must use wider current track"
            );
            assert!(
                pair.peek().0 < initial_range - 0.1,
                "range drag must use wider current track"
            );
            assert_ne!(
                dial.indicator_center_for_test(0.5),
                initial_indicator,
                "dial indicator uses current centered square"
            );
        })
    });
}

#[test]
#[cfg(feature = "__test-support")]
fn range_derived_work_is_zero_for_reads_and_one_per_changed_input() {
    use openapp_geo::{
        space::{Point, Rect},
        LayoutDirection,
    };
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_style::{ComputedStyle, Style, Styleable, Theme};
    use openapp_widget::{GeometryBinding, Widget};
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let bounds = Signal::new(Some(Rect::new(30.0, 20.0, 300.0, 80.0)));
            let direction = Signal::new(LayoutDirection::Ltr);
            let theme = Signal::new_shared_payload(Some(std::rc::Rc::new(Theme::light())));
            let style = Signal::new(Some(ComputedStyle::from_theme(
                theme.peek().as_ref().unwrap(),
            )));
            let bits = Signal::new(0);
            let value = Signal::new(0.5_f32);
            let slider = openapp_widgets::slider(value.clone())
                .show_value(true)
                .hover_style(Style::default().with_font_size(32.0));
            let range = openapp_widgets::range_slider(Signal::new((0.2_f32, 0.8_f32)));
            let dial = openapp_widgets::dial(Signal::new(0.5_f32));
            for widget in [&slider as &dyn Widget, &range, &dial] {
                let _ = widget
                    .geometry()
                    .unwrap()
                    .bind(GeometryBinding::detached_with_theme(
                        bounds.read_only(),
                        direction.read_only(),
                        style.read_only(),
                        theme.read_only(),
                        bits.read_only(),
                    ));
            }
            SignalRuntime::settle_derived();
            let work = || {
                (
                    slider.geometry_evaluations_for_test(),
                    range.geometry_evaluations_for_test(),
                    dial.geometry_evaluations_for_test(),
                )
            };
            let before = work();
            for _ in 0..32 {
                slider.drag_to_for_test(Point::new(80.0, 50.0));
                let _ = dial.indicator_center_for_test(0.5);
            }
            SignalRuntime::settle_derived();
            assert_eq!(
                work(),
                before,
                "value/geometry reads do not recompute bounds-derived outputs"
            );
            let rest = value.peek();
            bits.set(openapp_widget::pseudo::HOVER);
            SignalRuntime::settle_derived();
            assert_eq!(
                work(),
                (before.0 + 1, before.1, before.2),
                "only Slider readout depends on pseudo style"
            );
            slider.drag_to_for_test(Point::new(80.0, 50.0));
            assert_ne!(
                value.peek(),
                rest,
                "hover font declaration changes the actual reserved readout geometry"
            );
            let before = work();
            bounds.set(Some(Rect::new(30.0, 20.0, 400.0, 100.0)));
            SignalRuntime::settle_derived();
            assert_eq!(work(), (before.0 + 1, before.1 + 1, before.2 + 1));
            let before = work();
            bounds.set_if_changed(bounds.peek());
            style.set_if_changed(style.peek());
            SignalRuntime::settle_derived();
            assert_eq!(
                work(),
                before,
                "equal input publication performs zero geometry work"
            );
        })
    });
}
