use super::composite_child_readiness::{Counts, Probe};
use openapp_geo::{Size, WidgetId};
use openapp_signals::Signal;
use openapp_widget::{CaretView, MountCtx, Widget, WidgetArena};
use openapp_widgets_testkit::on_main;
use std::{cell::Cell, rc::Rc};

/// Lane-A closer: a caret observation is the caret's PLACEMENT (USV +
/// affinity).
fn at(usv: usize) -> openapp_widget::CaretPlacement {
    openapp_widget::CaretPlacement::new(usv, openapp_widget::Affinity::Downstream)
}
type FixtureAccept =
    Rc<dyn Fn(&dyn std::any::Any, openapp_geo::space::Point<openapp_geo::space::Local>) -> bool>;
type FixtureEnter = Rc<dyn Fn(&dyn std::any::Any)>;
fn node(a: &mut WidgetArena) -> WidgetId {
    a.insert(Box::new(Probe(Rc::new(Counts::default())))).0
}
#[test]
fn weak_lookup_handle_does_not_retain_an_arena() {
    on_main(|| {
        let mut a = WidgetArena::new();
        let id = node(&mut a);
        let signal = Signal::new(at(3));
        let weak = signal.downgrade();
        a.register_caret_position(id, signal);
        let handle = a.mounted_capabilities_handle();
        assert_eq!(handle.caret_position_signal(id).unwrap().peek().usv, 3);
        drop(a);
        assert!(handle.caret_position_signal(id).is_none());
        assert!(weak.upgrade().is_none());
    });
}
#[test]
fn weak_lookup_observes_removal_but_preserves_siblings() {
    on_main(|| {
        let mut a = WidgetArena::new();
        let x = node(&mut a);
        let y = node(&mut a);
        a.register_caret_position(x, Signal::new(at(1)));
        a.register_caret_position(y, Signal::new(at(2)));
        let h = a.mounted_capabilities_handle();
        drop(a.remove(x));
        assert!(h.caret_position_signal(x).is_none());
        assert_eq!(h.caret_position_signal(y).unwrap().peek().usv, 2);
    });
}
#[test]
fn weak_lookup_does_not_follow_another_arenas_colliding_id() {
    on_main(|| {
        let mut a = WidgetArena::new();
        let id = node(&mut a);
        let h = a.mounted_capabilities_handle();
        drop(a);
        let mut b = WidgetArena::new();
        assert_ne!(node(&mut b), id, "live arenas mint process-unique ids");
        b.register_caret_position(id, Signal::new(at(3)));
        assert!(h.caret_position_signal(id).is_none());
    });
}
// w5-61: `hover_presence_tracks_all_owners_and_replacements` and
// `non_hover_capabilities_do_not_enable_the_hover_scan` are gone with the
// hover-reporter door they pinned (hover-within is the runtime's bits).
macro_rules! stale {
    ($name:ident,$register:expr,$absent:expr) => {
        #[test]
        fn $name() {
            on_main(|| {
                let mut a = WidgetArena::new();
                let id = node(&mut a);
                drop(a.remove(id));
                ($register)(&a, id);
                assert!(($absent)(&a, id));
            });
        }
    };
}
stale!(
    stale_caret_view_is_rejected,
    |a: &WidgetArena, id| a
        .register_caret_view(id, CaretView::new(Signal::new(true), Rc::new(|| None))),
    |a: &WidgetArena, id| a.caret_view_for(id, |_| ()).is_none()
);
stale!(
    stale_drag_source_is_rejected,
    |a: &WidgetArena, id| a.declare_mount_for_test(id, move |mount| mount.drag_source(
        openapp_widget::DragSourceDecl::new(|_| 1u32)
            .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default)
    )),
    |a: &WidgetArena, id| !a.has_drag_source(id)
);
stale!(
    stale_typed_drop_is_rejected,
    |a: &WidgetArena, id| a.declare_mount_for_test(id, move |mount| mount.drop_target({
        let handler = Rc::new(|_, _| {});
        let accept: FixtureAccept = Rc::new(|_, _| true);
        openapp_widget::DropDecl::new(move |value: u32, pos| handler(value, pos)).resolve(
            move |value, pos| {
                accept(value as &dyn std::any::Any, pos)
                    .then_some(openapp_widget::DropPlacement::Accept)
            },
        )
    })),
    |a: &WidgetArena, id| !a.has_drop_target::<u32>(id)
);
stale!(
    stale_erased_drop_is_rejected,
    |a: &WidgetArena, id| a.declare_mount_for_test(id, move |mount| mount.drop_target({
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
    })),
    |a: &WidgetArena, id| !a.has_drop_target::<u32>(id)
);
stale!(
    stale_focus_request_is_rejected,
    |a: &WidgetArena, id| a.register_initial_focus(id),
    |a: &WidgetArena, _| a.take_initial_focus().is_none()
);
#[test]
fn caret_resolver_can_register_another_capability() {
    on_main(|| {
        let mut a = WidgetArena::new();
        let id = node(&mut a);
        let a = Rc::new(a);
        let weak = Rc::downgrade(&a);
        a.register_caret_view(
            id,
            CaretView::new(
                Signal::new(true),
                Rc::new(move || {
                    weak.upgrade()
                        .unwrap()
                        .register_size_reporter(id, Signal::new(Size::default()));
                    None
                }),
            ),
        );
        a.caret_view_for(id, |view| view.local_rect());
        assert!(a.reported_size_signal(id).is_some());
    });
}
#[test]
fn typed_handler_can_replace_a_capability_without_a_borrow_conflict() {
    on_main(|| {
        let mut a = WidgetArena::new();
        let id = node(&mut a);
        let a = Rc::new(a);
        let weak = Rc::downgrade(&a);
        a.declare_mount_for_test(id, move |mount| {
            mount.drop_target({
                let handler = Rc::new(move |_, _| {
                    weak.upgrade()
                        .unwrap()
                        .register_size_reporter(id, Signal::new(Size::default()))
                });
                let accept: FixtureAccept = Rc::new(|_, _| true);
                openapp_widget::DropDecl::new(move |value: u32, pos| handler(value, pos)).resolve(
                    move |value, pos| {
                        accept(value as &dyn std::any::Any, pos)
                            .then_some(openapp_widget::DropPlacement::Accept)
                    },
                )
            })
        });
        assert!(a.invoke_drop_target(id, 1u32, openapp_geo::space::Point::ZERO));
        assert!(a.reported_size_signal(id).is_some());
    });
}
#[test]
fn erased_handler_can_replace_a_capability_without_a_borrow_conflict() {
    on_main(|| {
        let mut a = WidgetArena::new();
        let id = node(&mut a);
        let a = Rc::new(a);
        let weak = Rc::downgrade(&a);
        a.declare_mount_for_test(id, move |mount| {
            mount.drop_target({
                let handler = Rc::new(move |_, _| {
                    weak.upgrade()
                        .unwrap()
                        .register_size_reporter(id, Signal::new(Size::default()))
                });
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
        assert!(a.invoke_drop_target::<u32>(id, 1u32, openapp_geo::space::Point::ZERO));
        assert!(a.reported_size_signal(id).is_some());
    });
}
#[test]
fn source_snapshot_can_query_its_own_capabilities() {
    on_main(|| {
        let mut a = WidgetArena::new();
        let id = node(&mut a);
        let a = Rc::new(a);
        let weak = Rc::downgrade(&a);
        a.declare_mount_for_test(id, move |mount| {
            mount.drag_source(
                openapp_widget::DragSourceDecl::new(move |_| {
                    let a = weak.upgrade().unwrap();
                    a.register_size_reporter(id, Signal::new(Size::default()));
                    7u32
                })
                .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default),
            )
        });
        let payload = a
            .drag_snapshot_for_test::<u32>(id, openapp_geo::space::Point::ZERO)
            .unwrap();
        assert_eq!(payload, 7);
        assert!(a.reported_size_signal(id).is_some());
    });
}
struct MountProbe {
    id: openapp_widget::IdPublication,
    phase: Rc<Cell<u8>>,
    mounts: Rc<Cell<usize>>,
    signal: Signal<openapp_widget::CaretPlacement>,
}
impl openapp_widget::Renderable for MountProbe {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for MountProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn register_children(&mut self, _: &mut WidgetArena) {
        self.phase.set(1);
    }

    fn mount(&self, mount: &MountCtx<'_>) {
        mount.publish_id(&self.id);
        assert_eq!(self.phase.get(), 1);
        let phase = Rc::clone(&self.phase);
        let position = self.signal.clone();
        let payload =
            openapp_text::caret::pack_text_model(Box::new(openapp_text::GapBuffer::new()));
        mount.editor(openapp_widget::EditorMount::ime(
            openapp_widget::ImeBinding::model(payload, move |_| {
                assert_eq!(phase.get(), 1);
                phase.set(2);
                (
                    position.into(),
                    openapp_widget::CaretView::new(Signal::new(false), Rc::new(|| None)),
                )
            }),
        ));
        assert_eq!(self.phase.get(), 2);
        assert_eq!(self.id.read_only().peek(), Some(mount.widget_id()));
        assert!(mount.arena().get(mount.widget_id()).is_some());
        self.mounts.set(self.mounts.get() + 1);
        mount.size_reporter(Signal::new(Size::default()));
        mount.initial_focus();
        mount.drag_source(
            openapp_widget::DragSourceDecl::new(|_| 42u32)
                .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default),
        );
        mount.drop_target({
            let handler = Rc::new(|_, _| {});
            let accept: FixtureAccept = Rc::new(|_, _| true);
            openapp_widget::DropDecl::new(move |value: u32, pos| handler(value, pos)).resolve(
                move |value, pos| {
                    accept(value as &dyn std::any::Any, pos)
                        .then_some(openapp_widget::DropPlacement::Accept)
                },
            )
        });
    }
}
fn mount_probe(boxed: bool) {
    on_main(move || {
        let mut a = WidgetArena::new();
        let count = Rc::new(Cell::new(0));
        let signal = Signal::new(at(3));
        let widget = MountProbe {
            id: openapp_widget::IdPublication::new(),
            phase: Rc::new(Cell::new(0)),
            mounts: count.clone(),
            signal: signal.clone(),
        };
        let id = if boxed {
            a.insert_dyn(Box::new(widget)).0
        } else {
            a.insert(Box::new(widget)).0
        };
        assert_eq!(count.get(), 1);
        assert_eq!(a.take_initial_focus(), Some(id));
        signal.set(at(9));
        assert_eq!(a.caret_position_signal(id).unwrap().peek().usv, 9);
        assert!(a.has_drag_source(id));
        assert!(a.has_drop_target::<u32>(id));
        assert!(a.reported_size_signal(id).is_some());
        drop(a.remove(id));
        assert!(!a.has_drag_source(id));
        assert!(!a.has_drop_target::<u32>(id));
        assert!(a.reported_size_signal(id).is_none());
        assert!(a.caret_position_signal(id).is_none());
    });
}
#[test]
fn typed_insertion_declares_all_capabilities_once_after_id_binding() {
    mount_probe(false)
}
#[test]
fn erased_insertion_declares_all_capabilities_once_after_id_binding() {
    mount_probe(true)
}
macro_rules! editor {
    ($name:ident,$make:expr,$ime:expr) => {
        #[test]
        fn $name() {
            on_main(|| {
                openapp_text::install_default_text_model_registry_factory();
                let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
                let widget = runtime.scope_run(|| ($make).into_boxed_widget());
                let mut a = runtime.arena_mut();
                let id = a.insert_dyn(widget).0;
                assert!(a.caret_position_signal(id).is_some());
                assert_eq!(a.ime_text_model_for(id).is_some(), $ime);
                assert!(a.caret_view_for(id, |_| ()).is_some());
                drop(a.remove(id));
                assert!(a.caret_position_signal(id).is_none());
                assert!(a.caret_view_for(id, |_| ()).is_none());
                assert!(a.ime_text_model_for(id).is_none());
            });
        }
    };
}
editor!(
    plain_field_mount_and_retirement,
    openapp_widgets::text_field(openapp_text::GapBuffer::from("hello")).build(),
    true
);
editor!(
    plain_area_mount_and_retirement,
    openapp_widgets::text_area(openapp_text::GapBuffer::from("hello")).build(),
    true
);
editor!(
    styled_field_mount_and_retirement,
    openapp_widgets::rich_text_field(openapp_text::StyledString::new()).build(),
    true
);
editor!(
    styled_area_mount_and_retirement,
    openapp_widgets::rich_text_area(openapp_text::StyledString::new()).build(),
    true
);
editor!(
    code_area_mount_and_retirement,
    openapp_widgets::code_area(openapp_text::GapBuffer::from("hello")),
    false
);
editor!(
    document_area_mount_and_retirement,
    openapp_widgets::rich_doc_area(),
    false
);

struct DropReader {
    handle: openapp_widget::MountedCapabilitiesHandle,
    id: WidgetId,
    expect_present: bool,
    dropped: Rc<Cell<bool>>,
}
impl Drop for DropReader {
    fn drop(&mut self) {
        assert_eq!(
            self.handle.caret_position_signal(self.id).is_some(),
            self.expect_present
        );
        self.dropped.set(true);
    }
}
fn destructor_reentry(removing: bool) {
    on_main(move || {
        let mut a = WidgetArena::new();
        let id = node(&mut a);
        a.register_caret_position(id, Signal::new(at(1)));
        let dropped = Rc::new(Cell::new(false));
        let reader = DropReader {
            handle: a.mounted_capabilities_handle(),
            id,
            expect_present: !removing,
            dropped: dropped.clone(),
        };
        a.declare_mount_for_test(id, move |mount| {
            mount.drag_source(
                openapp_widget::DragSourceDecl::new(move |_| {
                    let _ = &reader;
                    1u32
                })
                .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default),
            )
        });
        if removing {
            drop(a.remove(id));
        } else {
            a.declare_mount_for_test(id, move |mount| {
                mount.drag_source(
                    openapp_widget::DragSourceDecl::new(|_| 2u32)
                        .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default),
                )
            });
        }
        assert!(dropped.get());
    });
}
#[test]
fn replaced_callback_destructor_can_read_the_new_record() {
    destructor_reentry(false)
}
#[test]
fn retired_callback_destructor_can_observe_its_record_is_gone() {
    destructor_reentry(true)
}
