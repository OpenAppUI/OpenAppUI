//! Mount ownership: signals and callbacks must retire with the actual node.
use super::composite_child_readiness::{Counts, Probe};
use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_widget::{CaretView, WidgetArena};
use openapp_widgets_testkit::on_main;
use std::{any::Any, cell::Cell, rc::Rc};
type FixtureAccept =
    Rc<dyn Fn(&dyn std::any::Any, openapp_geo::space::Point<openapp_geo::space::Local>) -> bool>;
type FixtureEnter = Rc<dyn Fn(&dyn std::any::Any)>;
fn node(arena: &mut WidgetArena) -> openapp_geo::WidgetId {
    arena.insert(Box::new(Probe(Rc::new(Counts::default())))).0
}
macro_rules! signal_lifetime {
    ($name:ident,$ty:ty,$first:expr,$second:expr,$register:ident,$get:ident) => {
        mod $name {
            use super::*;
            #[test]
            fn observes_the_original_signal() {
                on_main(|| {
                    let mut a = WidgetArena::new();
                    let id = node(&mut a);
                    let s = Signal::<$ty>::new($first);
                    a.$register(id, s.clone());
                    s.set($second);
                    assert_eq!(a.$get(id).unwrap().peek(), $second);
                });
            }
            #[test]
            fn removal_releases_signal() {
                on_main(|| {
                    let mut a = WidgetArena::new();
                    let id = node(&mut a);
                    let s = Signal::<$ty>::new($first);
                    let weak = s.downgrade();
                    a.$register(id, s);
                    drop(a.remove(id));
                    assert!(a.$get(id).is_none());
                    assert!(weak.upgrade().is_none());
                });
            }
            #[test]
            fn replacement_releases_previous_signal() {
                on_main(|| {
                    let mut a = WidgetArena::new();
                    let id = node(&mut a);
                    let s = Signal::<$ty>::new($first);
                    let weak = s.downgrade();
                    a.$register(id, s);
                    a.$register(id, Signal::<$ty>::new($second));
                    assert!(weak.upgrade().is_none());
                    assert_eq!(a.$get(id).unwrap().peek(), $second);
                });
            }
            #[test]
            fn sibling_removal_preserves_own_signal() {
                on_main(|| {
                    let mut a = WidgetArena::new();
                    let first = node(&mut a);
                    let second = node(&mut a);
                    a.$register(first, Signal::<$ty>::new($first));
                    a.$register(second, Signal::<$ty>::new($second));
                    drop(a.remove(first));
                    assert_eq!(a.$get(second).unwrap().peek(), $second);
                });
            }
            #[test]
            fn separate_arenas_isolate_colliding_ids() {
                on_main(|| {
                    let mut a = WidgetArena::new();
                    let mut b = WidgetArena::new();
                    let x = node(&mut a);
                    let y = node(&mut b);
                    assert_ne!(x, y, "live arenas mint process-unique ids");
                    a.$register(x, Signal::<$ty>::new($first));
                    b.$register(y, Signal::<$ty>::new($second));
                    drop(a);
                    assert_eq!(b.$get(y).unwrap().peek(), $second);
                });
            }
            #[test]
            fn stale_registration_cannot_resurrect_a_removed_node() {
                on_main(|| {
                    let mut a = WidgetArena::new();
                    let id = node(&mut a);
                    drop(a.remove(id));
                    let s = Signal::<$ty>::new($first);
                    let weak = s.downgrade();
                    a.$register(id, s);
                    assert!(a.$get(id).is_none());
                    assert!(weak.upgrade().is_none());
                });
            }
        }
    };
}
signal_lifetime!(
    size,
    Size,
    Size {
        width: 1.,
        height: 2.
    },
    Size {
        width: 3.,
        height: 4.
    },
    register_size_reporter,
    reported_size_signal
);
// w5-61: the `hover` signal-lifetime arm went with the hover-reporter door.
signal_lifetime!(
    natural_height,
    f32,
    1.,
    2.,
    register_natural_body_height,
    natural_body_height_signal
);
// Lane-A closer: the caret observation is the caret's PLACEMENT.
signal_lifetime!(
    caret_position,
    openapp_widget::CaretPlacement,
    openapp_widget::CaretPlacement::new(1, openapp_widget::Affinity::Downstream),
    openapp_widget::CaretPlacement::new(1, openapp_widget::Affinity::Upstream),
    register_caret_position,
    caret_position_signal
);
#[test]
fn caret_view_retirement_releases_resolver_capture() {
    on_main(|| {
        let mut a = WidgetArena::new();
        let id = node(&mut a);
        let capture = Rc::new(());
        let weak = Rc::downgrade(&capture);
        a.register_caret_view(
            id,
            CaretView::new(
                Signal::new(true),
                Rc::new(move || {
                    let _ = &capture;
                    None
                }),
            ),
        );
        assert!(weak.upgrade().is_some());
        drop(a.remove(id));
        assert!(weak.upgrade().is_none());
    });
}
#[test]
fn drag_source_retirement_releases_snapshot_capture() {
    on_main(|| {
        let mut a = WidgetArena::new();
        let id = node(&mut a);
        let capture = Rc::new(());
        let weak = Rc::downgrade(&capture);
        a.declare_mount_for_test(id, move |mount| {
            mount.drag_source(
                openapp_widget::DragSourceDecl::new(move |_| {
                    let _ = &capture;
                    1u32
                })
                .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default),
            )
        });
        drop(a.remove(id));
        assert!(weak.upgrade().is_none());
        assert!(!a.has_drag_source(id));
    });
}
#[test]
fn every_payload_type_retires_with_its_node() {
    on_main(|| {
        let mut a = WidgetArena::new();
        let id = node(&mut a);
        a.declare_mount_for_test(id, move |mount| {
            mount.drop_target({
                let handler = Rc::new(|_, _| {});
                let accept: FixtureAccept = Rc::new(|_, _| true);
                openapp_widget::DropDecl::new(move |value: u32, pos| handler(value, pos)).resolve(
                    move |value, pos| {
                        accept(value as &dyn std::any::Any, pos)
                            .then_some(openapp_widget::DropPlacement::Accept)
                    },
                )
            })
        });
        a.declare_mount_for_test(id, move |mount| {
            mount.drop_target({
                let handler = Rc::new(|_, _| {});
                let accept: FixtureAccept = Rc::new(|_, _| true);
                openapp_widget::DropDecl::new(move |value: String, pos| handler(value, pos))
                    .resolve(move |value, pos| {
                        accept(value as &dyn std::any::Any, pos)
                            .then_some(openapp_widget::DropPlacement::Accept)
                    })
            })
        });
        a.declare_mount_for_test(id, move |mount| {
            mount.drop_target({
                let handler = Rc::new(|_, _| {});
                let accept: FixtureAccept = Rc::new(|_, _| true);
                let enter: FixtureEnter = Rc::new(|_| {});
                let leave = Rc::new(|| {});
                openapp_widget::DropDecl::new(move |value: u32, pos| handler(value, pos))
                    .resolve(move |value, pos| {
                        accept(value as &dyn std::any::Any, pos)
                            .then_some(openapp_widget::DropPlacement::Accept)
                    })
                    .enter_probe_for_test(move |value| enter(value as &dyn std::any::Any))
                    .leave_probe_for_test(move || leave())
            })
        });
        a.declare_mount_for_test(id, move |mount| {
            mount.drop_target({
                let handler = Rc::new(|_, _| {});
                let accept: FixtureAccept = Rc::new(|_, _| true);
                let enter: FixtureEnter = Rc::new(|_| {});
                let leave = Rc::new(|| {});
                openapp_widget::DropDecl::new(move |value: String, pos| handler(value, pos))
                    .resolve(move |value, pos| {
                        accept(value as &dyn std::any::Any, pos)
                            .then_some(openapp_widget::DropPlacement::Accept)
                    })
                    .enter_probe_for_test(move |value| enter(value as &dyn std::any::Any))
                    .leave_probe_for_test(move || leave())
            })
        });
        drop(a.remove(id));
        assert!(!a.has_drop_target::<u32>(id));
        assert!(!a.has_drop_target::<String>(id));
        assert!(!a.has_drop_target::<u32>(id));
        assert!(!a.has_drop_target::<String>(id));
    });
}
#[test]
fn typed_and_erased_delivery_keep_the_same_payload_and_position() {
    on_main(|| {
        let mut a = WidgetArena::new();
        let id = node(&mut a);
        let calls = Rc::new(Cell::new(0));
        let c = calls.clone();
        let handler: Rc<dyn Fn(u32, openapp_geo::space::Point<openapp_geo::space::Local>)> =
            Rc::new(move |n, p| {
                assert_eq!(n, 7);
                assert_eq!(p, openapp_geo::space::Point::new(3., 4.));
                c.set(c.get() + 1);
            });
        let verdict = Rc::new(
            |p: &dyn Any, _: openapp_geo::space::Point<openapp_geo::space::Local>| p.is::<u32>(),
        );
        a.declare_mount_for_test(id, move |mount| {
            mount.drop_target({
                let handler = handler;
                let accept = verdict;
                let enter: FixtureEnter = Rc::new(|_| {});
                let leave = Rc::new(|| {});
                openapp_widget::DropDecl::new(move |value, pos| handler(value, pos))
                    .resolve(move |value, pos| {
                        accept(value as &dyn std::any::Any, pos)
                            .then_some(openapp_widget::DropPlacement::Accept)
                    })
                    .enter_probe_for_test(move |value| enter(value as &dyn std::any::Any))
                    .leave_probe_for_test(move || leave())
            })
        });
        assert!(a.invoke_drop_target(id, 7u32, openapp_geo::space::Point::new(3., 4.)));
        assert!(a.invoke_drop_target::<u32>(id, 7u32, openapp_geo::space::Point::new(3., 4.)));
        assert_eq!(calls.get(), 2);
    });
}
#[test]
fn initial_focus_is_consumed_once_and_removed_request_is_cleared() {
    on_main(|| {
        let mut a = WidgetArena::new();
        let first = node(&mut a);
        let second = node(&mut a);
        a.register_initial_focus(first);
        a.register_initial_focus(second);
        drop(a.remove(first));
        assert_eq!(a.take_initial_focus(), Some(second));
        assert_eq!(a.take_initial_focus(), None);
        a.register_initial_focus(second);
        drop(a.remove(second));
        assert_eq!(a.take_initial_focus(), None);
    });
}
