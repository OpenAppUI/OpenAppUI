#[test]
fn time_segments_and_clip_are_current_owner_geometry() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/time_picker.rs"),
    )
    .unwrap();
    let ast = syn::parse_file(&source).unwrap();
    let picker = ast
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Struct(s) if s.ident == "TimePicker" => Some(s),
            _ => None,
        })
        .unwrap();
    assert!(
        !picker.fields.iter().any(|f| f
            .ident
            .as_ref()
            .is_some_and(|n| n == "segment_rects" || n == "length_context")),
        "current geometry cannot be a preparation/paint snapshot"
    );
    assert!(source.contains("PreparedGeometry<Rc<TimeGeometry>>"));
    assert!(source.contains("GeometryMount::derived("));
    assert!(
        source.contains("fn owner_clip("),
        "committed clip is materialized at the actual current owner"
    );
}

#[test]
#[cfg(feature = "__test-support")]
fn time_resize_and_translation_retarget_real_segment_and_clip_without_prepare() {
    use openapp_geo::{
        space::{Committed, Point, Rect},
        LayoutDirection,
    };
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_widget::{GeometryBinding, Widget};
    use std::rc::Rc;
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            for seconds in [false, true] {
                let value = Signal::new(openapp_widgets::Time::from_hms(10, 30, 20));
                let picker = openapp_widgets::time_picker(value.clone()).seconds(seconds);
                let bounds = Signal::new(Some(Rect::<Committed>::new(100.0, 200.0, 120.0, 36.0)));
                let direction = Signal::new(LayoutDirection::Ltr);
                let theme =
                    Signal::new_shared_payload(Some(Rc::new(openapp_style::Theme::light())));
                let style = Signal::new(Some(openapp_style::ComputedStyle::from_theme(
                    &openapp_style::Theme::light(),
                )));
                let bits = Signal::new(0);
                let _binding =
                    picker
                        .geometry()
                        .unwrap()
                        .bind(GeometryBinding::detached_with_theme(
                            bounds.read_only(),
                            direction.read_only(),
                            style.read_only(),
                            theme.read_only(),
                            bits.read_only(),
                        ));
                crate::common::refresh_widget_geometry(&picker, bounds.peek().unwrap());
                let old = picker.hour_segment_rect_for_test();
                bounds.set(Some(Rect::new(300.0, 400.0, 240.0, 48.0)));
                SignalRuntime::settle_derived();
                let hour = picker.hour_segment_rect_for_test();
                assert!(hour.size.width > old.size.width);
                assert_eq!(
                    picker.second_segment_rect_for_test().size.width > 0.0,
                    seconds
                );
                let scope = openapp_signals::SignalScope::new();
                let mut stack = openapp_widget::InterceptionStack::new();
                let mut effects = openapp_widget::DispatchEffects::default();
                let mut ctx = openapp_widget::EventCtx::new(&scope, &mut stack, &mut effects);
                let result = picker.handle(
                    &mut ctx,
                    &openapp_platform::UiEvent::Scroll {
                        phase: openapp_platform::ScrollPhase::Moved,
                        pos: Point::new(
                            300.0 + hour.origin.x + hour.size.width * 0.5,
                            400.0 + hour.origin.y + hour.size.height * 0.5,
                        ),
                        delta_x: 0.0,
                        delta_y: 1.0,
                        modifiers: openapp_platform::Modifiers::NONE,
                    },
                );
                assert_eq!(
                    result,
                    openapp_platform::EventResult::Handled,
                    "current owner clip accepts relocated actual hour"
                );
                assert_eq!(value.peek(), openapp_widgets::Time::from_hms(11, 30, 20));
            }
        })
    });
}
