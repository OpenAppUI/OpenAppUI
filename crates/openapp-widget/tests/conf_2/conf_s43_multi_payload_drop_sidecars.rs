//! CONFORMANCE — §43 (Tree `on_drop`) erased drop-sidecar MULTI-PAYLOAD
//! registry.
//!
//! Pre-§43 the erased drop-target registry
//! (`WidgetArena::drop_target_erased_registry`) was keyed by `WidgetId`
//! alone, so a widget registering sidecars for TWO payload types — the
//! shipped example is `Tree<N>`, which accepts its internal reorder
//! `N::NodeId` AND the external file-drag `DragPayload` — silently
//! CLOBBERED its first registration with its second. The §43 re-key makes
//! the map `(WidgetId, TypeId)`-keyed (matching the typed
//! `drop_target_registry`), and `fire_drag_leave` gained the `type_id` its
//! enter twin always had so the enter/leave balance invariant holds per
//! ADAPTER, not merely per widget.
//!
//! These tests pin the re-key at the arena seam:
//!   1. two erased sidecars on ONE widget coexist and route by TypeId
//!      (`has` / `can_accept` / `invoke` / `fire_drag_enter` /
//!      `fire_drag_leave`);
//!   2. re-registering the SAME payload type is last-write-wins (the typed
//!      registry's documented semantics);
//!   3. `WidgetArena::remove` sweeps EVERY payload-type sidecar of the
//!      removed widget.
//!
//! Band-aid immunity: every routing assertion is paired with a
//! NOT-the-other-adapter assertion (flag cells per payload type), so a
//! fire-everything regression over-fires and a single-entry regression
//! under-registers — both trip.

// The erased registry's closure types are genuinely this shape (the
// `conf_s3_3_7_drag_enter_leave.rs` precedent).
#![allow(clippy::type_complexity)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena, WidgetId};

/// Minimal widget stub (the `arena_basic.rs` shape) — bodies are no-ops;
/// these tests exercise the registry seam only.
struct Stub;

impl Renderable for Stub {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Stub {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input: openapp_widget::MeasureInput| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(100.0),
                height: input.height.unwrap_or(100.0),
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
}

/// The internal-reorder payload stand-in (a `Tree<N>`'s `N::NodeId`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ReorderId(u32);

/// The external file-drag payload stand-in (`DragPayload`-shaped: NOT
/// `Copy`, distinct TypeId).
#[derive(Clone, Debug)]
struct FilePayload(#[allow(dead_code)] String);

/// Per-payload-type observation cells for one registered sidecar.
#[derive(Clone, Default)]
struct SidecarProbe {
    dropped: Rc<Cell<u32>>,
    accepted_asks: Rc<Cell<u32>>,
    entered: Rc<Cell<u32>>,
    left: Rc<Cell<u32>>,
}

/// Register an erased sidecar for payload type `T` on `id`, wired to
/// `probe`'s counters. `accepts` is the fixed `can_accept` verdict.
fn register_probe_sidecar<T: 'static>(
    arena: &WidgetArena,
    id: WidgetId,
    probe: &SidecarProbe,
    accepts: bool,
) {
    let dropped = Rc::clone(&probe.dropped);
    let handler: Rc<dyn Fn(T, openapp_geo::space::Point<openapp_geo::space::Local>)> = Rc::new(
        move |_payload: T, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
            dropped.set(dropped.get() + 1);
        },
    );
    let asks = Rc::clone(&probe.accepted_asks);
    let can_accept: Rc<
        dyn Fn(&dyn std::any::Any, openapp_geo::space::Point<openapp_geo::space::Local>) -> bool,
    > = Rc::new(
        move |any: &dyn std::any::Any,
              _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
            if any.downcast_ref::<T>().is_none() {
                return false;
            }
            asks.set(asks.get() + 1);
            accepts
        },
    );
    let entered = Rc::clone(&probe.entered);
    let on_enter: Rc<dyn Fn(&dyn std::any::Any)> = Rc::new(move |_any: &dyn std::any::Any| {
        entered.set(entered.get() + 1);
    });
    let left = Rc::clone(&probe.left);
    let on_leave: Rc<dyn Fn()> = Rc::new(move || {
        left.set(left.get() + 1);
    });
    arena.declare_mount_for_test(id, move |mount| {
        mount.drop_target({
            let handler = handler;
            let accept = can_accept;
            let enter = on_enter;
            let leave = on_leave;
            openapp_widget::DropDecl::new(move |value: T, pos| handler(value, pos))
                .resolve(move |value, pos| {
                    accept(value as &dyn std::any::Any, pos)
                        .then_some(openapp_widget::DropPlacement::Accept)
                })
                .enter_probe_for_test(move |value| enter(value as &dyn std::any::Any))
                .leave_probe_for_test(move || leave())
        })
    });
}

#[test]
fn two_erased_sidecars_coexist_and_route_by_type_id() {
    openapp_test_worker::on_main(|| {
        let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        let (id, _) = runtime.arena_mut().insert_dyn(Box::new(Stub));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 100.0,
            height: 100.0,
        });
        let arena = runtime.arena();

        let reorder = SidecarProbe::default();
        let file = SidecarProbe::default();
        register_probe_sidecar::<ReorderId>(&arena, id, &reorder, true);
        register_probe_sidecar::<FilePayload>(&arena, id, &file, true);

        // 1. BOTH registrations are present — the pre-§43 WidgetId-keyed map
        //    kept only the second (this line is the RED-at-baseline core).
        assert!(
            arena.has_drop_target::<ReorderId>(id),
            "first-registered sidecar (ReorderId) must survive the second \
         registration — the WidgetId-keyed registry clobbered it"
        );
        assert!(
            arena.has_drop_target::<FilePayload>(id),
            "second-registered sidecar (FilePayload) must be present"
        );
        assert!(
            !arena.has_drop_target::<u64>(id),
            "an unregistered payload type must not match"
        );

        // 2. can_accept routes to the matching adapter only.
        let file_payload = FilePayload("a.txt".into());
        assert!(arena.can_accept_drop_target::<FilePayload>(
            id,
            &file_payload,
            openapp_geo::space::Point::new(1.0, 1.0)
        ));
        assert_eq!(file.accepted_asks.get(), 1);
        assert_eq!(
            reorder.accepted_asks.get(),
            0,
            "the ReorderId verdict must NOT be consulted for a FilePayload drag"
        );

        // 3. invoke routes the boxed payload to the matching adapter only.
        assert!(arena.invoke_drop_target::<FilePayload>(
            id,
            file_payload.clone(),
            openapp_geo::space::Point::new(1.0, 1.0)
        ));
        assert_eq!(file.dropped.get(), 1);
        assert_eq!(reorder.dropped.get(), 0);
        assert!(arena.invoke_drop_target::<ReorderId>(
            id,
            ReorderId(7),
            openapp_geo::space::Point::new(1.0, 1.0)
        ));
        assert_eq!(reorder.dropped.get(), 1);
        assert_eq!(
            file.dropped.get(),
            1,
            "FilePayload adapter must not re-fire"
        );

        // 4. enter/leave fire per (widget, type) — the balance invariant holds
        //    per ADAPTER.
        drop(arena);
        let cursor = openapp_geo::Point::new(10.0, 10.0);
        runtime.dispatch_drag_event(openapp_widget::DragEvent::Start {
            source_id: id,
            payload: file_payload,
            cursor,
        });
        runtime.dispatch_drag_event(openapp_widget::DragEvent::<FilePayload>::Over { cursor });
        assert_eq!((file.entered.get(), reorder.entered.get()), (1, 0));
        runtime.dispatch_drag_event(openapp_widget::DragEvent::<FilePayload>::Cancel);
        assert_eq!(
            (file.left.get(), reorder.left.get()),
            (1, 0),
            "leave fires on exactly the entered adapter"
        );
        runtime.dispatch_drag_event(openapp_widget::DragEvent::Start {
            source_id: id,
            payload: ReorderId(7),
            cursor,
        });
        runtime.dispatch_drag_event(openapp_widget::DragEvent::<ReorderId>::Over { cursor });
        runtime.dispatch_drag_event(openapp_widget::DragEvent::<ReorderId>::Cancel);
        assert_eq!((file.left.get(), reorder.left.get()), (1, 1));
        assert_eq!(
            reorder.entered.get(),
            1,
            "the second leave has its matching enter"
        );
    });
}

#[test]
fn re_registering_the_same_payload_type_is_last_write_wins() {
    let mut arena = WidgetArena::new();
    let (id, _h) = arena.insert(Box::new(Stub));

    let first = SidecarProbe::default();
    let second = SidecarProbe::default();
    register_probe_sidecar::<FilePayload>(&arena, id, &first, true);
    register_probe_sidecar::<FilePayload>(&arena, id, &second, true);

    assert!(arena.invoke_drop_target::<FilePayload>(
        id,
        FilePayload("b.txt".into()),
        openapp_geo::space::Point::new(0.0, 0.0)
    ));
    assert_eq!(
        (first.dropped.get(), second.dropped.get()),
        (0, 1),
        "same-type re-registration is last-write-wins (the typed registry's \
         documented semantics)"
    );
}

#[test]
fn removal_sweeps_every_payload_type_sidecar() {
    let mut arena = WidgetArena::new();
    let (id, _h) = arena.insert(Box::new(Stub));

    let reorder = SidecarProbe::default();
    let file = SidecarProbe::default();
    register_probe_sidecar::<ReorderId>(&arena, id, &reorder, true);
    register_probe_sidecar::<FilePayload>(&arena, id, &file, true);
    assert!(arena.has_drop_target::<ReorderId>(id));
    assert!(arena.has_drop_target::<FilePayload>(id));

    arena.remove(id);

    assert!(
        !arena.has_drop_target::<ReorderId>(id),
        "remove() must sweep the ReorderId sidecar"
    );
    assert!(
        !arena.has_drop_target::<FilePayload>(id),
        "remove() must sweep the FilePayload sidecar — a WidgetId-only \
         `remove(&id)` on the tuple-keyed map sweeps NOTHING"
    );
}
