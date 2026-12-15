//! **ARCHITECTURE.md §3.7 conformance — Type matching (line 946).**
//!
//! §3.7 NORMATIVE (L946): "Payload types are erased to `TypeId` for
//! routing. A `DropTarget<FilePath>` only sees drops whose source
//! produced a `FilePath`; a `DropTarget<ListItemId>` only sees
//! `ListItemId` drops. This is checked at runtime; mismatches are
//! no-ops (drop is rejected silently with no error)."
//!
//! These tests pin the GENUINELY-CONFORMANT half of §3.7. They assert
//! the DOC contract directly — not a rubber stamp of whatever the code
//! happens to return:
//!   - same-T routing reaches the matching DropTarget<T> handler  GREEN
//!   - a different-T lookup never reaches it (TypeId-keyed)        GREEN
//!   - a full-runtime cross-T Start/Drop is a silent no-op         GREEN
//!
//! The routing primitive §3.7 L946 describes (TypeId-keyed dispatch)
//! lives on [`openapp_widget::WidgetArena`]
//! (`register_drop_target::<T>` keyed by `(node, TypeId::of::<T>())`).
//! Driving that surface asserts the routing contract WITHOUT needing a
//! laid-out widget tree (bounds population) — the cross-type no-op test
//! additionally drives the full `Runtime::dispatch_drag_event`
//! Start→Drop lifecycle, where the empty-payload-slot short-circuit
//! makes the no-op observable with no bounds.
//!
//! All tests run on the dedicated worker thread (the runtime/arena are
//! `!Send`; mirrors the `drag_typed_payload_runtime.rs` exemplar).

#![forbid(unsafe_code)]
// Drop handler / can_accept closures are boxed `Rc<dyn Fn ...>` adapters;
// a type alias per site would not improve clarity (clippy 1.96
// type_complexity, newly reached at 1.96).
#![allow(clippy::type_complexity)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_platform::WindowId;
use openapp_widget::{drag::DragEvent, Runtime, WidgetArena};

use openapp_test_worker::on_main;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct FilePath(u64);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct ListItemId(u64);

// Registration belongs to a real mounted node; TypeId routing itself still
// needs no layout or paint. This keeps the negative case non-vacuous.
struct Target;
impl openapp_widget::Renderable for Target {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for Target {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// CONFORMANT (GREEN) — §3.7 L946: "A `DropTarget<FilePath>` only sees
// drops whose source produced a `FilePath`." A same-T lookup reaches
// the registered FilePath handler with the EXACT payload value; the
// TypeId-keyed registry is the literal "erased to TypeId for routing"
// mechanism.
#[test]
fn same_type_routing_invokes_matching_target_with_payload() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let target = arena.insert(Box::new(Target)).0;

        let received: Rc<Cell<Option<u64>>> = Rc::new(Cell::new(None));
        {
            let witness = received.clone();
            // DD-2 (§3.7): the pos-carrying arena shape — the closures take a
            // target-LOCAL `Point` (ignored here; this test pins TypeId
            // routing, not position).
            let handler: Rc<
                dyn Fn(FilePath, openapp_geo::space::Point<openapp_geo::space::Local>),
            > = Rc::new(
                move |p: FilePath, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    witness.set(Some(p.0))
                },
            );
            let can_accept: Rc<
                dyn Fn(
                    &dyn std::any::Any,
                    openapp_geo::space::Point<openapp_geo::space::Local>,
                ) -> bool,
            > = Rc::new(
                |any: &dyn std::any::Any,
                 _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    any.downcast_ref::<FilePath>().is_some()
                },
            );
            arena.declare_mount_for_test(target, move |mount| {
                mount.drop_target({
                    let handler = handler;
                    let accept = can_accept;
                    openapp_widget::DropDecl::new(move |value: FilePath, pos| handler(value, pos))
                        .resolve(move |value, pos| {
                            accept(value as &dyn std::any::Any, pos)
                                .then_some(openapp_widget::DropPlacement::Accept)
                        })
                })
            });
            assert!(
                arena.has_drop_target::<FilePath>(target),
                "fixture must register a live target"
            );
        }

        // The routing primitive: a FilePath drop resolves the FilePath
        // entry and fires the handler with the exact value.
        let invoked = arena.invoke_drop_target::<FilePath>(
            target,
            FilePath(777),
            openapp_geo::space::Point::new(0.0, 0.0),
        );

        assert!(
            invoked,
            "§3.7 L946: a FilePath drop must reach the registered \
             DropTarget<FilePath> (TypeId-keyed routing match)"
        );
        assert_eq!(
            received.get(),
            Some(777),
            "§3.7 L946: the matching DropTarget<FilePath> must receive the \
             EXACT payload value the source produced (FilePath(777))"
        );
    });
}

// CONFORMANT (GREEN) — §3.7 L946: "a `DropTarget<ListItemId>` only sees
// `ListItemId` drops [...] mismatches are no-ops." A target registered
// for FilePath is NOT reached by a ListItemId-typed lookup: the
// `(node, TypeId)` key differs, so `invoke_drop_target::<ListItemId>`
// returns false and the FilePath handler never fires.
#[test]
fn different_type_lookup_never_reaches_a_filepath_target() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let target = arena.insert(Box::new(Target)).0;

        let file_fired: Rc<Cell<bool>> = Rc::new(Cell::new(false));
        {
            let witness = file_fired.clone();
            let handler: Rc<
                dyn Fn(FilePath, openapp_geo::space::Point<openapp_geo::space::Local>),
            > = Rc::new(
                move |_p: FilePath, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    witness.set(true)
                },
            );
            let can_accept: Rc<
                dyn Fn(
                    &dyn std::any::Any,
                    openapp_geo::space::Point<openapp_geo::space::Local>,
                ) -> bool,
            > = Rc::new(
                |any: &dyn std::any::Any,
                 _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    any.downcast_ref::<FilePath>().is_some()
                },
            );
            arena.declare_mount_for_test(target, move |mount| {
                mount.drop_target({
                    let handler = handler;
                    let accept = can_accept;
                    openapp_widget::DropDecl::new(move |value: FilePath, pos| handler(value, pos))
                        .resolve(move |value, pos| {
                            accept(value as &dyn std::any::Any, pos)
                                .then_some(openapp_widget::DropPlacement::Accept)
                        })
                })
            });
            assert!(
                arena.has_drop_target::<FilePath>(target),
                "fixture must register a live target"
            );
        }

        // ListItemId lookup on the same node — the registry is keyed by
        // (node, TypeId::of::<T>()), so this finds NOTHING.
        let invoked = arena.invoke_drop_target::<ListItemId>(
            target,
            ListItemId(5),
            openapp_geo::space::Point::new(0.0, 0.0),
        );

        assert!(
            !invoked,
            "§3.7 L946: a ListItemId lookup against a DropTarget<FilePath> \
             registration must miss (TypeId routing key differs)"
        );
        assert!(
            !file_fired.get(),
            "§3.7 L946: the FilePath handler must NOT fire for a ListItemId \
             lookup — the payload type only sees its own DropTarget<T>"
        );
    });
}

// CONFORMANT (GREEN) — §3.7 L946: "mismatches are no-ops (drop is
// rejected silently with no error)." End-to-end via the full runtime
// lifecycle: a FilePath drag Start followed by a ListItemId Drop is
// rejected silently (accepted=false, no panic, no handler fire).
#[test]
fn cross_type_drop_lifecycle_is_a_silent_noop() {
    on_main(|| {
        let raw = std::num::NonZeroU64::new(203).expect("non-zero window id");
        let mut runtime = Runtime::new(WindowId::from_raw(raw));

        let list_fired: Rc<Cell<bool>> = Rc::new(Cell::new(false));
        let (target, _) = runtime.arena_mut().insert_dyn(Box::new(Target));
        runtime.set_root(target);
        runtime.layout(openapp_geo::Size {
            width: 100.0,
            height: 100.0,
        });
        {
            let witness = list_fired.clone();
            let handler: Rc<
                dyn Fn(ListItemId, openapp_geo::space::Point<openapp_geo::space::Local>),
            > = Rc::new(
                move |_p: ListItemId,
                      _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    witness.set(true)
                },
            );
            let can_accept: Rc<
                dyn Fn(
                    &dyn std::any::Any,
                    openapp_geo::space::Point<openapp_geo::space::Local>,
                ) -> bool,
            > = Rc::new(
                |any: &dyn std::any::Any,
                 _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    any.downcast_ref::<ListItemId>().is_some()
                },
            );
            runtime
                .arena_mut()
                .declare_mount_for_test(target, move |mount| {
                    mount.drop_target({
                        let handler = handler;
                        let accept = can_accept;
                        openapp_widget::DropDecl::new(move |value: ListItemId, pos| {
                            handler(value, pos)
                        })
                        .resolve(move |value, pos| {
                            accept(value as &dyn std::any::Any, pos)
                                .then_some(openapp_widget::DropPlacement::Accept)
                        })
                    })
                });
        }

        let source_id = openapp_geo::WidgetId::from_raw(
            std::num::NonZeroU64::new(23).expect("non-zero source id"),
        );
        // Start a FilePath drag (persists (TypeId::of::<FilePath>(), Box<FilePath>)).
        runtime.dispatch_drag_event::<FilePath>(DragEvent::Start {
            source_id,
            payload: FilePath(42),
            cursor: openapp_geo::space::Point::new(5.0, 5.0),
        });
        // Drop dispatched with the ListItemId generic — a TypeId mismatch
        // at the persisted-slot gate.
        let dropped = runtime.dispatch_drag_event::<ListItemId>(DragEvent::Drop {
            cursor: openapp_geo::space::Point::new(5.0, 5.0),
        });

        assert!(
            !dropped,
            "§3.7 L946: a cross-type drop (FilePath start, ListItemId drop) \
             must be rejected silently — accepted=false"
        );
        assert!(
            !list_fired.get(),
            "§3.7 L946: the ListItemId DropTarget handler must NOT fire for a \
             FilePath payload (mismatches are no-ops, not mis-routes)"
        );
    });
}
