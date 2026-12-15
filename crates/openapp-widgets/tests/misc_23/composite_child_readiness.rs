//! Characterize lifecycle behavior before consolidating child ownership.
use openapp_geo::{Size, WidgetId};
use openapp_widget::build_arena::with_build_arena_scope;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};
use openapp_widgets_testkit::on_main;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Default)]
pub(super) struct Counts {
    pub(super) registrations: Cell<usize>,
    pub(super) drops: Cell<usize>,
    pub(super) id: openapp_widget::IdPublication,
}
pub(super) struct Probe(pub(super) Rc<Counts>);
impl Drop for Probe {
    fn drop(&mut self) {
        self.0.drops.set(self.0.drops.get() + 1);
    }
}
impl Renderable for Probe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Probe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 12.0,
            height: 8.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn register_children(&mut self, _: &mut WidgetArena) {
        self.0.registrations.set(self.0.registrations.get() + 1);
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.0.id);
    }
}
fn children(arena: &WidgetArena, parent: WidgetId) -> Vec<WidgetId> {
    let mut ids = Vec::new();
    arena.get(parent).unwrap().children(&mut ids);
    ids
}
// The toolbar's one internal trigger is independently resident; keep the exact
// caller-id/drop oracle.
fn toolbar_children(arena: &WidgetArena, parent: WidgetId) -> Vec<WidgetId> {
    let mut ids = children(arena, parent);
    let trigger = ids.pop().expect("one mounted toolbar overflow trigger");
    assert_eq!(
        arena.get(trigger).expect("resident trigger").type_name(),
        "ToolbarOverflowChip"
    );
    ids
}
// U4-7a: the caller body lives inside the dedicated mounted clip host.
// Keep exact caller identity, registration and removal/drop checks through it.
fn disclosure_children(arena: &WidgetArena, parent: WidgetId) -> Vec<WidgetId> {
    let hosts = children(arena, parent);
    assert_eq!(
        hosts.len(),
        1,
        "the default-header fixture owns one body host"
    );
    let host = hosts[0];
    assert_eq!(
        arena
            .get(host)
            .expect("resident disclosure body host")
            .type_name(),
        "DisclosureBodyHost"
    );
    children(arena, host)
}
/// w5-62 (R4): a `Dialog`'s actions live in ITS action row — the composite's
/// view of its children is its body plus that row's children (the row's
/// leading flex spacer is chrome, not a declared child).
fn dialog_children(arena: &WidgetArena, parent: WidgetId) -> Vec<WidgetId> {
    let mut out = Vec::new();
    for id in children(arena, parent) {
        if arena.get(id).is_some_and(|w| w.type_name() == "Row") {
            out.extend(
                children(arena, id)
                    .into_iter()
                    .filter(|c| arena.get(*c).is_some_and(|w| w.type_name() != "Spacer")),
            );
        } else {
            out.push(id);
        }
    }
    out
}
fn check_with(
    factory: fn(Vec<Probe>) -> Box<dyn Widget>,
    n: usize,
    pending: bool,
    forget: bool,
    children: fn(&WidgetArena, WidgetId) -> Vec<WidgetId>,
) {
    on_main(move || {
        let counts: Vec<_> = (0..n).map(|_| Rc::new(Counts::default())).collect();
        let probes = counts.iter().cloned().map(Probe).collect();
        let arena = Rc::new(RefCell::new(WidgetArena::new()));
        let mut parent = with_build_arena_scope(&arena, || {
            let guard = pending.then(|| arena.borrow_mut());
            let value = factory(probes);
            drop(guard);
            value
        });
        for count in &counts {
            assert_eq!(count.registrations.get(), usize::from(!pending));
        }
        let root = with_build_arena_scope(&arena, || {
            let mut arena = arena.borrow_mut();
            parent.as_mut().register_children(&mut arena);
            parent.as_mut().register_children(&mut arena);
            arena.insert_dyn(parent).0
        });
        let expected: Vec<_> = counts
            .iter()
            .map(|c| c.id.read_only().peek().expect("registered probe"))
            .collect();
        assert_eq!(children(&arena.borrow(), root), expected);
        for count in &counts {
            assert_eq!(count.registrations.get(), 1);
            assert_eq!(count.drops.get(), 0);
        }
        if forget {
            let index = n / 2;
            drop(
                arena
                    .borrow_mut()
                    .remove(expected[index])
                    .expect("remove child"),
            );
            assert_eq!(counts[index].drops.get(), 1);
            let mut remaining = expected;
            remaining.remove(index);
            assert_eq!(children(&arena.borrow(), root), remaining);
        }
        drop(arena);
        for count in &counts {
            assert_eq!(count.drops.get(), 1, "each child drops exactly once");
        }
    });
}
macro_rules! composite {
    ($name:ident, $n:expr, $factory:expr) => {
        composite!($name, $n, $factory, children);
    };
    ($name:ident, $n:expr, $factory:expr, $view:expr) => {
        mod $name {
            use super::*;
            fn factory(probes: Vec<Probe>) -> Box<dyn Widget> {
                ($factory)(probes)
            }
            fn check(
                factory: fn(Vec<Probe>) -> Box<dyn Widget>,
                n: usize,
                pending: bool,
                forget: bool,
            ) {
                check_with(factory, n, pending, forget, $view)
            }
            #[test]
            fn live_realization_is_idempotent() {
                check(factory, $n, false, false);
            }
            #[test]
            fn pending_realization_is_idempotent() {
                check(factory, $n, true, false);
            }
            #[test]
            fn live_child_removal_forgets_only_that_child() {
                check(factory, $n, false, true);
            }
            #[test]
            fn pending_child_removal_forgets_only_that_child() {
                check(factory, $n, true, true);
            }
        }
    };
}
composite!(column, 3, |p| Box::new(
    openapp_widgets::column().children(p)
));
composite!(row, 3, |p| Box::new(openapp_widgets::row().children(p)));
composite!(stack, 3, |p| Box::new(openapp_widgets::stack().children(p)));
composite!(container, 1, |mut p: Vec<Probe>| Box::new(
    openapp_widgets::container().body(p.remove(0))
));
composite!(group_box, 1, |mut p: Vec<Probe>| Box::new(
    openapp_widgets::group_box("group").body(p.remove(0))
));
composite!(sticky, 1, |mut p: Vec<Probe>| Box::new(
    openapp_widgets::sticky(p.remove(0))
));
composite!(scroll, 1, |mut p: Vec<Probe>| Box::new(
    openapp_widgets::scroll_area(p.remove(0))
));

macro_rules! mixed {
    ($name:ident, $factory:path) => {
        #[test]
        fn $name() {
            on_main(|| {
                let arena = Rc::new(RefCell::new(WidgetArena::new()));
                let counts: Vec<_> = (0..3).map(|_| Rc::new(Counts::default())).collect();
                let root = with_build_arena_scope(&arena, || {
                    let parent = $factory().child(Probe(counts[0].clone()));
                    let parent = {
                        let _held = arena.borrow_mut();
                        parent.child(Probe(counts[1].clone()))
                    };
                    let mut parent = parent.child(Probe(counts[2].clone()));
                    assert_eq!(counts[0].registrations.get(), 1);
                    assert_eq!(counts[1].registrations.get(), 0);
                    assert_eq!(
                        counts[2].registrations.get(),
                        0,
                        "pending suffix remains in declaration order"
                    );
                    parent.register_children(&mut arena.borrow_mut());
                    arena.borrow_mut().insert_dyn(Box::new(parent)).0
                });
                assert_eq!(
                    children(&arena.borrow(), root),
                    counts
                        .iter()
                        .map(|c| c.id.read_only().peek().unwrap())
                        .collect::<Vec<_>>()
                );
            });
        }
    };
}
mixed!(
    column_mixed_adoption_preserves_order,
    openapp_widgets::column
);
mixed!(row_mixed_adoption_preserves_order, openapp_widgets::row);
mixed!(stack_mixed_adoption_preserves_order, openapp_widgets::stack);

composite!(
    disclosure,
    1,
    |mut p: Vec<Probe>| Box::new(
        openapp_widgets::disclosure_group("group", openapp_signals::Signal::new(true))
            .body(p.remove(0))
    ),
    disclosure_children
);
composite!(
    dialog,
    3,
    |mut p: Vec<Probe>| Box::new(openapp_widgets::dialog(p.remove(0)).set_actions(p)),
    dialog_children
);
composite!(modal, 3, |mut p: Vec<Probe>| Box::new(
    openapp_widgets::modal_dialog(openapp_signals::Signal::new(true), p.remove(0)).set_actions(p)
));
composite!(grid, 3, |p: Vec<Probe>| Box::new(
    p.into_iter()
        .fold(openapp_widgets::grid(), |g, p| g.child(p))
));
composite!(splitter, 3, |p: Vec<Probe>| Box::new(
    openapp_widgets::splitter(p)
));
composite!(
    toolbar,
    3,
    |p: Vec<Probe>| Box::new(openapp_widgets::toolbar().children(p)),
    toolbar_children
);

composite!(sidebar, 1, |mut p: Vec<Probe>| Box::new(
    openapp_widgets::sidebar(p.remove(0))
));
composite!(splitter_two, 2, |mut p: Vec<Probe>| Box::new(
    openapp_widgets::Splitter::new_boxed(vec![
        (p.remove(0)).into_boxed_widget(),
        (p.remove(0)).into_boxed_widget()
    ])
));
composite!(dock_panel, 1, |mut p: Vec<Probe>| Box::new(
    openapp_widgets::DockPanel::new(openapp_widgets::DockPanelId::named("1"), p.remove(0))
));
