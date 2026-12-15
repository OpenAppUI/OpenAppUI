//! w601b scoped geometry: stored rectangles must become actual derivations.
use syn::visit::{self, Visit};

fn stored_rectangles(source: &str) -> usize {
    struct Rects {
        found: usize,
    }
    impl<'ast> Visit<'ast> for Rects {
        fn visit_field(&mut self, field: &'ast syn::Field) {
            let syn::Type::Path(path) = &field.ty else {
                return;
            };
            let Some(wrapper) = path.path.segments.last() else {
                return;
            };
            if wrapper.ident != "Cell" && wrapper.ident != "RefCell" {
                return;
            }
            struct HasRect(bool);
            impl<'ast> Visit<'ast> for HasRect {
                fn visit_type_path(&mut self, path: &'ast syn::TypePath) {
                    self.0 |= path.path.segments.last().is_some_and(|s| s.ident == "Rect");
                    visit::visit_type_path(self, path);
                }
            }
            let mut rect = HasRect(false);
            rect.visit_type(&field.ty);
            self.found += usize::from(rect.0);
        }
    }
    let mut scan = Rects { found: 0 };
    scan.visit_file(&syn::parse_file(source).unwrap());
    scan.found
}

#[test]
fn date_time_and_banner_do_not_store_prepared_rectangle_copies() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut findings = Vec::new();
    for name in ["date_time_picker", "notification_banner"] {
        let source = std::fs::read_to_string(root.join(format!("src/{name}.rs"))).unwrap();
        let count = stored_rectangles(&source);
        if count != 0 {
            findings.push(format!("{name}: {count} stored rectangle field(s)"));
        }
    }
    assert!(
        findings.is_empty(),
        "geometry must derive from canonical bounds and actual inputs: {findings:?}"
    );
}

#[test]
fn rectangle_copy_control_sees_renamed_tuple_and_allows_derived_output() {
    assert_eq!(
        stored_rectangles("struct Probe { renamed: Cell<(Rect, Rect)> }"),
        1
    );
    assert_eq!(
        stored_rectangles("struct Probe { renamed: std::cell::RefCell<Vec<Rect>> }"),
        1
    );
    assert_eq!(
        stored_rectangles(
            "struct Probe { geometry: Rc<PreparedGeometry<(Rect, Rect)>>, metric: Cell<f32> }"
        ),
        0
    );
}

#[test]
#[cfg(feature = "__test-support")]
fn date_time_halves_follow_bound_resize_without_repreparation() {
    use openapp_geo::{space::Rect, LayoutDirection};
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_style::{ComputedStyle, Theme};
    use openapp_widget::{GeometryBinding, Widget};
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let selected = Signal::new(openapp_widgets::DateTime::new(
                openapp_widgets::CalendarDate::from_ymd(2026, 1, 1),
                openapp_widgets::Time::from_hms(10, 30, 0),
            ));
            let picker = openapp_widgets::date_time_picker(selected);
            let initial = Rect::new(40.0, 20.0, 300.0, 40.0);
            let bounds = Signal::new(Some(initial));
            let direction = Signal::new(LayoutDirection::Ltr);
            let style = Signal::new(Some(ComputedStyle::from_theme(&Theme::light())));
            let _binding = picker
                .geometry()
                .unwrap()
                .bind(GeometryBinding::detached_with_style(
                    bounds.read_only(),
                    direction.read_only(),
                    style.read_only(),
                ));
            crate::common::refresh_widget_geometry(&picker, initial);
            SignalRuntime::settle_derived();
            let before = picker.time_half_rect_for_test();
            let changed = Rect::new(80.0, 60.0, 420.0, 40.0);
            bounds.set(Some(changed));
            SignalRuntime::settle_derived();
            let after = picker.time_half_rect_for_test();
            assert_ne!(
                after, before,
                "bound resize must update the real interaction rect without preparing again"
            );
            assert_eq!(after.origin.x + after.size.width, changed.size.width);
            assert_eq!(
                picker.date_half_rect_for_test().origin.x,
                0.0,
                "output remains local at a nonzero committed origin"
            );
        })
    });
}

#[test]
#[cfg(feature = "__test-support")]
fn derived_leaf_geometry_tracks_style_and_font_inputs_with_bounded_work() {
    use openapp_geo::{space::Rect, LayoutDirection};
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_style::{ComputedStyle, Theme};
    use openapp_widget::{GeometryBinding, Widget};
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let picker =
                openapp_widgets::date_time_picker(Signal::new(openapp_widgets::DateTime::new(
                    openapp_widgets::CalendarDate::from_ymd(2026, 1, 1),
                    openapp_widgets::Time::from_hms(10, 30, 0),
                )));
            let bounds = Signal::new(Some(Rect::new(40.0, 20.0, 420.0, 48.0)));
            let direction = Signal::new(LayoutDirection::Ltr);
            let style = Signal::new(Some(ComputedStyle::from_theme(&Theme::light())));
            let _picker_binding =
                picker
                    .geometry()
                    .unwrap()
                    .bind(GeometryBinding::detached_with_style(
                        bounds.read_only(),
                        direction.read_only(),
                        style.read_only(),
                    ));
            SignalRuntime::settle_derived();
            let before = picker.date_half_rect_for_test();
            let evaluations = picker.geometry_evaluations_for_test();
            for _ in 0..32 {
                let _ = picker.date_half_rect_for_test();
                let _ = picker.time_half_rect_for_test();
            }
            assert_eq!(
                picker.geometry_evaluations_for_test(),
                evaluations,
                "idle/pointer geometry reads do zero recomputation"
            );
            direction.set(LayoutDirection::Rtl);
            SignalRuntime::settle_derived();
            assert_ne!(picker.date_half_rect_for_test(), before);
            assert_eq!(picker.geometry_evaluations_for_test(), evaluations + 1);
            let mut scoped = style.peek().unwrap();
            scoped.spacing.sm *= 1.5;
            scoped.spacing.md *= 1.5;
            scoped.spacing.lg *= 1.5;
            let before_gap = picker.time_half_rect_for_test();
            let evaluations = picker.geometry_evaluations_for_test();
            style.set(Some(scoped));
            SignalRuntime::settle_derived();
            assert_ne!(
                picker.time_half_rect_for_test(),
                before_gap,
                "scoped spacing changes geometry without prepare"
            );
            assert_eq!(picker.geometry_evaluations_for_test(), evaluations + 1);

            let font = Signal::new(12.0_f32);
            let banner = openapp_widgets::notification_banner("Message").action("Continue").action_style(openapp_widget::InkFillStyle::new().font_size(font.clone())) /* Was: .action_font_size(font.clone()) (w3-21) */.dismissible(true);
            let banner_bounds = Signal::new(Some(Rect::new(70.0, 35.0, 500.0, 80.0)));
            let _banner_binding =
                banner
                    .geometry()
                    .unwrap()
                    .bind(GeometryBinding::detached_with_style(
                        banner_bounds.read_only(),
                        direction.read_only(),
                        style.read_only(),
                    ));
            SignalRuntime::settle_derived();
            let action = banner.action_rect_for_test();
            let evaluations = banner.geometry_evaluations_for_test();
            for _ in 0..32 {
                assert_eq!(banner.action_rect_for_test(), action);
            }
            assert_eq!(banner.geometry_evaluations_for_test(), evaluations);
            font.set(24.0);
            SignalRuntime::settle_derived();
            assert!(
                banner.action_rect_for_test().size.width > action.size.width,
                "live action font is an actual derivation input"
            );
            assert_eq!(banner.geometry_evaluations_for_test(), evaluations + 1);
            let evaluations = banner.geometry_evaluations_for_test();
            let moved = banner.action_rect_for_test();
            banner_bounds.set(Some(Rect::new(130.0, 90.0, 620.0, 80.0)));
            SignalRuntime::settle_derived();
            assert_eq!(
                banner.action_rect_for_test().origin.x,
                moved.origin.x + 120.0
            );
            assert_eq!(banner.geometry_evaluations_for_test(), evaluations + 1);
            let before = banner.geometry_evaluations_for_test();
            style.set_if_changed(style.peek());
            SignalRuntime::settle_derived();
            assert_eq!(
                banner.geometry_evaluations_for_test(),
                before,
                "equal publication produces zero work"
            );
        })
    });
}
