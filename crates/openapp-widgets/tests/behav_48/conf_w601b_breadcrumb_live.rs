use openapp_geo::{
    space::{Committed, Local, Point, Rect},
    LayoutDirection,
};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::WidgetInternals;
use openapp_widget::{GeometryBinding, Widget};
use openapp_widgets::Accessible as _;
use std::{cell::Cell, rc::Rc};
fn context<R>(f: impl FnOnce(&mut openapp_widget::EventCtx<'_>) -> R) -> R {
    let scope = openapp_signals::SignalScope::new();
    let mut stack = openapp_widget::InterceptionStack::new();
    let mut effects = openapp_widget::DispatchEffects::default();
    f(&mut openapp_widget::EventCtx::new(
        &scope,
        &mut stack,
        &mut effects,
    ))
}
fn middle(r: Rect<Local>) -> Point<Local> {
    Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}
#[test]
#[cfg(feature = "__test-support")]
fn breadcrumb_bundle_tracks_path_style_width_direction_origin_labels_icons_and_ax_without_prepare()
{
    crate::common::on_main(|| {
        let runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        runtime.scope_run(|| {
            let path = Signal::new(vec![
                String::from("home"),
                String::from("docs"),
                String::from("project"),
            ]);
            let extra = Signal::new(String::new());
            let icons = Signal::new(false);
            let reads = Rc::new(Cell::new(0));
            let labels = extra.clone();
            let enabled = icons.clone();
            let observed = reads.clone();
            let bc = openapp_widgets::breadcrumb(path.clone(), move |s: &String| {
                observed.set(observed.get() + 1);
                format!("{s}{}", labels.get())
            })
            .icon(move |_: &String| {
                enabled
                    .get()
                    .then(|| openapp_icons::owned_icon(openapp_icons::OpenIcon::ChevronRight))
            })
            .accessibility_role(openapp_a11y::AxRole::Navigation);
            let bounds = Signal::new(Some(Rect::<Committed>::new(40.0, 60.0, 600.0, 40.0)));
            let direction = Signal::new(LayoutDirection::Ltr);
            let style = Signal::new(Some(ComputedStyle::from_theme(&Theme::light())));
            let _binding = bc
                .geometry()
                .unwrap()
                .bind(GeometryBinding::detached_with_style(
                    bounds.read_only(),
                    direction.read_only(),
                    style.read_only(),
                ));
            SignalRuntime::settle_derived();
            let owner = openapp_widget::build_arena::current_build_arena().unwrap();
            let (id, _) = owner.borrow_mut().insert_dyn(Box::new(bc));
            let arena = owner.borrow();
            let bc = (arena.get(id).unwrap() as &dyn std::any::Any)
                .downcast_ref::<openapp_widgets::Breadcrumb<String>>()
                .unwrap();
            let old = bc.chip_regions_for_test();
            assert_eq!(old.len(), 3);
            let work = bc.geometry_evaluations_for_test();
            let calls = reads.get();
            let identity = bc.geometry_identity_for_test();
            let payload = openapp_widgets::DragPayload::default();
            for _ in 0..32 {
                assert!(arena.can_accept_drop_target(id, &payload, middle(old[1].1)));
                assert_eq!(bc.geometry_identity_for_test(), identity);
            }
            SignalRuntime::settle_derived();
            assert_eq!(bc.geometry_evaluations_for_test(), work);
            assert_eq!(
                reads.get(),
                calls,
                "pointer reads do not repeat labels or clone a path"
            );
            bounds.set_if_changed(bounds.peek());
            path.set_if_changed(path.peek());
            style.set_if_changed(style.peek());
            SignalRuntime::settle_derived();
            assert_eq!(bc.geometry_evaluations_for_test(), work);
            extra.set(String::from(" expanded"));
            SignalRuntime::settle_derived();
            let expanded = bc.chip_regions_for_test();
            assert!(expanded[0].1.size.width > old[0].1.size.width);
            assert_eq!(bc.geometry_evaluations_for_test(), work + 1);
            icons.set(true);
            SignalRuntime::settle_derived();
            assert!(bc.chip_regions_for_test()[0].1.size.width > expanded[0].1.size.width);
            let before = bc.chip_regions_for_test();
            let mut changed = style.peek().unwrap();
            changed.font_size *= 2.0;
            changed.type_scale.small *= 2.0;
            changed.spacing.sm *= 2.0;
            style.set(Some(changed));
            SignalRuntime::settle_derived();
            assert!(bc.chip_regions_for_test()[0].1.size.width > before[0].1.size.width);
            direction.set(LayoutDirection::Rtl);
            SignalRuntime::settle_derived();
            let rtl = bc.chip_regions_for_test();
            assert!(rtl[0].1.origin.x > rtl[2].1.origin.x);
            bounds.set(Some(Rect::new(140.0, 160.0, 700.0, 40.0)));
            SignalRuntime::settle_derived();
            let moved = bc.chip_regions_for_test();
            assert_eq!(moved[0].1.origin.x, rtl[0].1.origin.x + 100.0);
            let clicked = Rc::new(Cell::new(None));
            let seen = clicked.clone();
            let _click = bc
                .clicked()
                .subscribe(move |e: &(usize, String)| seen.set(Some(e.0)));
            let point = middle(moved[1].1);
            // The geometry assertion needs no paint:
            // ordinary keyboard navigation consumes the same live chip order here.
            // Actual pointer/RTL/AX routing is covered by the mounted U4-2b matrix.
            context(|ctx| {
                for key in [
                    openapp_platform::Key::Home,
                    openapp_platform::Key::ArrowRight,
                    openapp_platform::Key::Enter,
                ] {
                    bc.handle(
                        ctx,
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: openapp_platform::Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                }
            });
            SignalRuntime::flush();
            assert_eq!(clicked.get(), Some(1));
            let dropped = Rc::new(Cell::new(None));
            let seen = dropped.clone();
            let _drop = bc
                .dropped()
                .subscribe(move |e: &openapp_widgets::SegmentDrop<String>| seen.set(Some(e.index)));
            let _ = arena.invoke_drop_target(id, payload.clone(), point);
            SignalRuntime::flush();
            assert_eq!(dropped.get(), Some(1));
            let items = bc.accessibility_items().unwrap();
            assert_eq!(items.total, 3);
            assert_eq!(
                items.items[1].rect,
                Some([
                    moved[1].1.origin.x,
                    moved[1].1.origin.y,
                    moved[1].1.size.width,
                    moved[1].1.size.height
                ])
            );
            path.set(vec![String::from("home")]);
            SignalRuntime::settle_derived();
            assert_eq!(bc.__chip_count(), 1);
            assert!(
                !arena.can_accept_drop_target(id, &payload, point),
                "old middle target is refused without prepare"
            );
            path.set((0..6).map(|i| format!("p{i}")).collect());
            SignalRuntime::settle_derived();
            let collapsed = bc.chip_regions_for_test();
            assert_eq!(collapsed.len(), 4);
            assert_eq!(
                collapsed.iter().map(|c| c.0).collect::<Vec<_>>(),
                vec![Some(0), None, Some(4), Some(5)]
            );
            assert!(!arena.can_accept_drop_target(id, &payload, middle(collapsed[1].1)));
            bc.__open_ellipsis_popup_for_test().unwrap();
            let popup = bc.__popup_for_test();
            let region = popup
                .as_ref()
                .unwrap()
                .popup_anchor_region_for_overlay()
                .unwrap();
            let anchor = region.local_rect().unwrap();
            bounds.set(Some(Rect::new(140.0, 160.0, 800.0, 40.0)));
            SignalRuntime::settle_derived();
            assert_ne!(
                region.local_rect().unwrap(),
                anchor,
                "an already-open popup reads the live ellipsis attachment"
            );
            bounds.set(None);
            SignalRuntime::settle_derived();
            assert!(region.local_rect().is_none());
            assert!(bc.accessibility_items().is_none());
            assert!(!arena.can_accept_drop_target(id, &payload, point));
        });
    });
}
