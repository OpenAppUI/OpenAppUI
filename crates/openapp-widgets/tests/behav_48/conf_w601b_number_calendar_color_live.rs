use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::LayoutDirection;
use openapp_paint::Color;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{GeometryBinding, Widget};
fn release(widget: &dyn Widget, pos: Point<Committed>) {
    let scope = openapp_signals::SignalScope::new();
    let mut stack = openapp_widget::InterceptionStack::new();
    let mut effects = openapp_widget::DispatchEffects::default();
    let mut ctx = openapp_widget::EventCtx::new(&scope, &mut stack, &mut effects);
    widget.handle(
        &mut ctx,
        &openapp_platform::input_recipe::MouseUp {
            pos,
            button: openapp_platform::MouseButton::Left,
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
    );
}
#[test]
#[cfg(feature = "__test-support")]
fn current_regions_follow_bounds_style_direction_and_month_without_any_prepare() {
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let bounds = Signal::new(Some(Rect::new(100.0, 200.0, 280.0, 280.0)));
            let direction = Signal::new(LayoutDirection::Ltr);
            let style = Signal::new(Some(ComputedStyle::from_theme(&Theme::light())));
            let value = Signal::new(Some(0_i32));
            let number = openapp_widgets::number_field(value.clone())
                .show_steppers(true)
                .stepper_style(
                    openapp_widget::SurfaceStyle::new().padding(openapp_style::SpacingStep::Sm),
                );
            let selected = Signal::new(openapp_widgets::CalendarDate::from_ymd(2026, 9, 1));
            let calendar = openapp_widgets::calendar_view(selected.clone()).panel_style(
                openapp_widget::SurfaceStyle::new().padding(openapp_style::SpacingStep::Sm),
            );
            let color = Signal::new(Color::from_hsv(120.0, 0.5, 0.5, 1.0));
            let picker = openapp_widgets::color_picker(color.clone()).alpha(true);
            let _bindings: Vec<_> = [&number as &dyn Widget, &calendar, &picker]
                .into_iter()
                .map(|w| {
                    w.geometry()
                        .unwrap()
                        .bind(GeometryBinding::detached_with_style(
                            bounds.read_only(),
                            direction.read_only(),
                            style.read_only(),
                        ))
                })
                .collect();
            SignalRuntime::settle_derived();
            let before = number.stepper_rects_for_test();
            let hue = picker.hue_rect_for_test();
            let day = calendar.day_cell_rect_for_test(selected.peek()).unwrap();
            let work = || {
                (
                    number.geometry_evaluations_for_test(),
                    calendar.geometry_evaluations_for_test(),
                    picker.geometry_evaluations_for_test(),
                )
            };
            let baseline = work();
            for _ in 0..32 {
                assert_eq!(number.stepper_rects_for_test(), before);
                assert_eq!(picker.hue_rect_for_test(), hue);
                assert_eq!(
                    calendar.day_cell_rect_for_test(selected.peek()).unwrap(),
                    day
                );
            }
            SignalRuntime::settle_derived();
            assert_eq!(work(), baseline, "clean reads do no derivation work");
            bounds.set(Some(Rect::new(100.0, 200.0, 420.0, 336.0)));
            SignalRuntime::settle_derived();
            let now = number.stepper_rects_for_test();
            assert!(now.0.origin.x > before.0.origin.x);
            assert!(picker.hue_rect_for_test().size.width > hue.size.width);
            assert!(
                calendar
                    .day_cell_rect_for_test(selected.peek())
                    .unwrap()
                    .size
                    .width
                    > day.size.width
            );
            assert_eq!(work(), (baseline.0 + 1, baseline.1 + 1, baseline.2 + 1));
            release(
                &number,
                Point::new(
                    100.0 + (before.1.origin.x + before.1.size.width * 0.5),
                    200.0 + (before.1.origin.y + before.1.size.height * 0.5),
                ),
            );
            assert_eq!(
                value.peek().unwrap(),
                0,
                "old stepper location is no longer active"
            );
            release(
                &number,
                Point::new(
                    100.0 + (now.1.origin.x + now.1.size.width * 0.5),
                    200.0 + (now.1.origin.y + now.1.size.height * 0.5),
                ),
            );
            assert_eq!(value.peek().unwrap(), 1);
            let nav = calendar.nav_rects_for_test();
            direction.set(LayoutDirection::Rtl);
            SignalRuntime::settle_derived();
            assert!(number.stepper_rects_for_test().0.origin.x < now.0.origin.x);
            assert_eq!(calendar.nav_rects_for_test().0, nav.1);
            let hue = picker.hue_rect_for_test();
            picker.drag_hue_to_for_test(hue.origin);
            assert!(
                color.peek().hue() > 350.0,
                "RTL hue start follows live direction"
            );
            let previous = calendar.day_cell_rect_for_test(selected.peek()).unwrap();
            calendar.next_month_for_test();
            SignalRuntime::settle_derived();
            assert!(calendar.day_cell_rect_for_test(selected.peek()).is_none());
            let october = openapp_widgets::CalendarDate::from_ymd(2026, 10, 1);
            let october_rect = calendar.day_cell_rect_for_test(october).unwrap();
            assert_ne!(october_rect, previous);
            let items = calendar.accessibility_items().unwrap();
            assert_eq!(
                items.items.len(),
                31,
                "AX reads the current month without preparation"
            );
            release(
                &calendar,
                Point::new(
                    100.0 + (october_rect.origin.x + october_rect.size.width * 0.5),
                    200.0 + (october_rect.origin.y + october_rect.size.height * 0.5),
                ),
            );
            assert_eq!(selected.peek(), october);
            let step = number.stepper_rects_for_test();
            let nav = calendar.nav_rects_for_test();
            let hue = picker.hue_rect_for_test();
            let mut changed = style.peek().unwrap();
            changed.spacing.sm *= 2.0;
            changed.spacing.md *= 2.0;
            changed.spacing.lg *= 2.0;
            style.set(Some(changed));
            SignalRuntime::settle_derived();
            assert_ne!(number.stepper_rects_for_test().1, step.1);
            assert_ne!(calendar.nav_rects_for_test(), nav);
            assert_ne!(
                picker.hue_rect_for_test(),
                hue,
                "spacing-only publication moves the actual strips"
            );
            let stopped = work();
            bounds.set(None);
            SignalRuntime::settle_derived();
            assert!(calendar.day_cell_rect_for_test(october).is_none());
            assert!(calendar.accessibility_items().unwrap().items.iter().all(|item| item.rect.is_none()),"withdrawn bounds leave no stale geometry: the days publish frameless (heat 1 / U6-4 — the days are the selection's home)");
            let retired = work();
            assert_eq!(retired, (stopped.0 + 1, stopped.1 + 1, stopped.2 + 1));
            let mut changed = style.peek().unwrap();
            changed.spacing.sm += 1.0;
            style.set(Some(changed));
            SignalRuntime::settle_derived();
            assert_eq!(work(), retired, "withdrawn bounds stop style dependencies");
        })
    });
}

#[test]
#[cfg(feature = "__test-support")]
fn missing_style_is_not_silently_replaced_by_old_prepared_geometry() {
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let widget = openapp_widgets::color_picker(Signal::new(Color::rgb(1, 2, 3)));
            let bounds = Signal::new(Some(Rect::new(30.0, 40.0, 200.0, 200.0)));
            let direction = Signal::new(LayoutDirection::Ltr);
            let style = Signal::new(None::<ComputedStyle>);
            let _binding = widget
                .geometry()
                .unwrap()
                .bind(GeometryBinding::detached_with_style(
                    bounds.read_only(),
                    direction.read_only(),
                    style.read_only(),
                ));
            SignalRuntime::settle_derived();
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || widget.sv_rect_for_test()
            ))
            .is_err());
            style.set(Some(ComputedStyle::from_theme(&Theme::light())));
            SignalRuntime::settle_derived();
            assert!(widget.sv_rect_for_test().size.width > 0.0);
        })
    });
}
