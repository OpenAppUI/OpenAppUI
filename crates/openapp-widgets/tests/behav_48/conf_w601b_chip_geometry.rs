use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::LayoutDirection;
use openapp_signals::{Signal, SignalRuntime};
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
    SignalRuntime::flush();
}

#[test]
#[cfg(feature = "__test-support")]
fn chip_dismiss_follows_live_size_without_preparation_at_offset_owner() {
    use std::{cell::Cell, rc::Rc};
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let chip = openapp_widgets::chip("A").removable(true);
            let bounds = Signal::new(Some(Rect::new(100.0, 200.0, 100.0, 30.0)));
            let direction = Signal::new(LayoutDirection::Ltr);
            let _binding = chip.geometry().unwrap().bind(GeometryBinding::detached(
                bounds.read_only(),
                direction.read_only(),
            ));
            crate::common::refresh_widget_geometry(&chip, bounds.peek().unwrap());
            let count = Rc::new(Cell::new(0));
            let sink = count.clone();
            let _sub = chip.removed().subscribe(move |_| sink.set(sink.get() + 1));
            release(&chip, Point::new(185.0, 215.0));
            assert_eq!(count.get(), 1);
            bounds.set(Some(Rect::new(100.0, 200.0, 200.0, 30.0)));
            SignalRuntime::settle_derived();
            release(&chip, Point::new(185.0, 215.0));
            assert_eq!(count.get(), 1, "old dismiss is now body");
            release(&chip, Point::new(285.0, 215.0));
            assert_eq!(
                count.get(),
                2,
                "new dismiss follows canonical width without prepare"
            );
        })
    });
}

// B#27: the same live-label/style/size assertions read actual mounted chips.
// Removable is a constructor boolean: changing it replaces item declarations;
// signal-backed label and typography update their retained node in place.
#[cfg(feature = "__test-support")]
fn mounted_group(
    items: Signal<Vec<(usize, bool)>>,
    label: Signal<String>,
    font: Signal<f32>,
    width: f32,
    count: std::rc::Rc<std::cell::Cell<usize>>,
) -> openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp> {
    use openapp_widget::{Sizable as _, Styled as _};
    let app = openapp_widget::WidgetApp::new_once(move || {
        let group = openapp_widgets::chip_group(items)
            .chip_builder(move |(_, removable)| {
                openapp_widgets::chip(label.clone())
                    .font_size(font.clone())
                    .removable(*removable)
            })
            .width(openapp_style::Dimension::Percent(1.0));
        group.removed().listen(move |_| count.set(count.get() + 1));
        openapp_widget::WidgetApp::root(
            openapp_widgets::container()
                .padding(openapp_geo::Insets {
                    left: 100.0,
                    top: 200.0,
                    ..Default::default()
                })
                .body(group),
        )
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
        width: width + 100.0,
        height: 500.0,
    })
    .unpainted()
    .install(app);
    h.tick_until_idle();
    h
}
#[cfg(feature = "__test-support")]
fn group_read<R>(
    h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    read: impl FnOnce(&openapp_widgets::ChipGroup<(usize, bool)>) -> R,
) -> R {
    let rt = h.app().runtime(h.window_id()).unwrap();
    let id = rt.find(openapp_platform::query::Query::of::<
        openapp_widgets::ChipGroup<(usize, bool)>,
    >())[0];
    let arena = rt.arena();
    read(
        (arena.get(id).unwrap() as &dyn std::any::Any)
            .downcast_ref()
            .unwrap(),
    )
}
#[cfg(feature = "__test-support")]
fn group_width(h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>) -> f32 {
    let id = h.find(openapp_platform::query::Query::of::<
        openapp_widgets::ChipGroup<(usize, bool)>,
    >())[0]
        .owner;
    h.widget_bounds(id).unwrap().size.width
}
#[test]
#[cfg(feature = "__test-support")]
fn inline_chips_follow_model_label_removable_and_style_without_preparation() {
    use std::{cell::Cell, rc::Rc};
    crate::common::on_main(|| {
        let items = Signal::new(vec![(0usize, false), (1, false), (2, false)]);
        let label = Signal::new(String::from("A"));
        let font = Signal::new(14.0);
        let count = Rc::new(Cell::new(0));
        let mut h = mounted_group(
            items.clone(),
            label.clone(),
            font.clone(),
            1000.0,
            count.clone(),
        );
        let original = group_read(&h, |g| g.chip_rects_for_test());
        assert_eq!(original.len(), 3);
        assert_eq!(group_read(&h, |g| g.row_count_for_test()), 1);
        label.set(String::from("A much longer label"));
        h.tick_until_idle();
        assert!(group_read(&h, |g| g.chip_rects_for_test()[0].size.width) > original[0].size.width);
        label.set(String::from("A"));
        items.set(vec![(0, true), (1, true), (2, true)]);
        h.tick_until_idle();
        assert_eq!(
            group_read(&h, |g| g.chip_rects_for_test()[0].size.width),
            original[0].size.width + 16.0
        );
        let first = h
            .ax_hits()
            .into_iter()
            .find(|hit| {
                hit.announced_label.as_deref() == Some("A")
                    && matches!(hit.target, openapp_platform::AxTarget::Widget(_))
            })
            .unwrap()
            .bounds
            .unwrap();
        let pos = openapp_geo::Point::new(
            first.origin.x + first.size.width - 15.0,
            first.origin.y + first.size.height * 0.5,
        );
        h.mouse_down(pos);
        h.mouse_up(pos);
        h.tick_until_idle();
        assert_eq!(count.get(), 1);
        let before = group_read(&h, |g| g.chip_rects_for_test());
        font.set(28.0);
        h.tick_until_idle();
        assert!(group_read(&h, |g| g.chip_rects_for_test()[0].size.width) > before[0].size.width);
        h.resize(openapp_geo::Size {
            width: 110.0,
            height: 500.0,
        });
        h.tick_until_idle();
        assert_eq!(group_read(&h, |g| g.row_count_for_test()), 3);
        assert_eq!(
            group_read(&h, |g| g.chip_rects_for_test()[0].origin),
            Point::ZERO
        );
        items.set(vec![(0, true)]);
        h.tick_until_idle();
        assert_eq!(group_read(&h, |g| g.chip_rects_for_test().len()), 1);
        assert_eq!(group_read(&h, |g| g.row_count_for_test()), 1);
    });
}
#[test]
#[cfg(feature = "__test-support")]
fn inline_chip_bundle_evaluates_once_per_relevant_change_and_never_on_pointer_reads() {
    crate::common::on_main(|| {
        let items = Signal::new(vec![(0usize, true), (1, true)]);
        let label = Signal::new(String::from("A"));
        let font = Signal::new(14.0);
        let mut h = mounted_group(
            items.clone(),
            label.clone(),
            font.clone(),
            400.0,
            Default::default(),
        );
        assert_eq!(
            group_width(&h),
            400.0,
            "actual assigned width replaces the old explicit geometry binding"
        );
        let baseline = group_read(&h, |g| g.geometry_evaluations_for_test());
        let before = group_read(&h, |g| g.chip_rects_for_test());
        for _ in 0..32 {
            assert_eq!(group_read(&h, |g| g.chip_rects_for_test()), before);
            assert_eq!(group_read(&h, |g| g.row_count_for_test()), 1);
            h.mouse_move(openapp_geo::Point::new(101.0, 201.0));
        }
        h.tick_until_idle();
        assert_eq!(
            group_read(&h, |g| g.geometry_evaluations_for_test()),
            baseline
        );
        label.set_if_changed(label.peek());
        font.set_if_changed(font.peek());
        items.set_if_changed(items.peek());
        h.tick_until_idle();
        assert_eq!(
            group_read(&h, |g| g.geometry_evaluations_for_test()),
            baseline,
            "identity publication does no work"
        );
        h.resize(openapp_geo::Size {
            width: 110.0,
            height: 500.0,
        });
        h.tick_until_idle();
        assert_eq!(group_width(&h), 10.0);
        assert_eq!(group_read(&h, |g| g.row_count_for_test()), 2);
        assert_eq!(
            group_read(&h, |g| g.geometry_evaluations_for_test()),
            baseline + 1
        );
        items.set(vec![(0, true), (1, true), (2, true)]);
        h.tick_until_idle();
        assert_eq!(group_read(&h, |g| g.chip_rects_for_test().len()), 3);
        assert_eq!(group_read(&h, |g| g.row_count_for_test()), 3);
        assert_eq!(
            group_read(&h, |g| g.geometry_evaluations_for_test()),
            baseline + 2
        );
    });
}
