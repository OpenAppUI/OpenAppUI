//! **P1 — Symmetric drag-source ancestor walk (runtime).**
//!
//! ROOT CAUSE this witness pins: the runtime's `MouseDown { button: Left }`
//! arm resolved the drag SOURCE **leaf-only** (`hit_test(..).last()`), while
//! the `MouseUp`→Drop arm resolves the drop TARGET **leaf→root** (walking
//! every ancestor). That asymmetry meant a COMPOSED container that registers
//! a `DragSource` on its OWN id never fired as a source: its hit leaf is an
//! inner descendant (a child that carries no drag-source registration), so
//! `path.last()` pointed at the child and `has_drag_source(child)` was
//! `false` — nothing armed, no drag ever originated. `Tree<N>` / `ListView`
//! only worked because they are single self-painting arena leaves (the widget
//! IS the hit leaf).
//!
//! After the fix the MouseDown arm walks `path.iter().rev()` (leaf→root): the
//! hit LEAF always arms its own registered source (leaf sources unchanged),
//! and an ANCESTOR source arms when it opts in via
//! `Widget::composed_drag_source()` (default `false`) — then gating THAT node
//! on `Widget::drag_allowed()`. The opt-in keeps a whole-content source that
//! relied on the old leaf-only resolution to stay dormant-via-mouse
//! (`TabPanel` tear, `DockArea` float) unchanged; only a container that
//! declares its whole subtree a drag handle (`reorderable_column`) is reached
//! through the walk. `non_opted_composed_source_stays_leaf_only` pins that
//! opt-in gate.
//!
//! Harness mirrors the canonical live-drag pattern in
//! `cov_s3_drag_state_machine.rs`: a singleton worker thread (signals are
//! single-thread-pinned), a `SignalScope`, a real widget tree, a `tick` to
//! populate `WidgetBounds`, then live `dispatch_event` MouseDown/MouseMove.
//! The observable is the `drag::start` trace event the runtime emits at
//! threshold-cross promotion (the same observable the sibling drag tests
//! assert on) — a BEHAVIORAL witness (drives real dispatch + asserts an
//! observable), not string-presence.

#![forbid(unsafe_code)]
// Drag/drop closure types are boxed `Rc<dyn Fn(..)>` adapters; a type alias
// per site would not improve clarity (clippy type_complexity).
#![allow(clippy::type_complexity)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::SignalScope;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement, Widget,
    WidgetArena,
};

// ─── Singleton worker thread (signals pin to one thread). ──────────────────

use openapp_test_worker::on_main;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

// ─── Widget fixtures. ──────────────────────────────────────────────────────

/// A plain leaf widget that is NOT a drag source. It fills its parent's
/// bounds so that at any press point INSIDE the parent it is the hit-test
/// LEAF — the exact shape that starved the leaf-only source resolution.
struct PlainChild;
impl Renderable for PlainChild {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PlainChild {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PlainChild"
    }
}

/// A plain leaf DRAG SOURCE (no children). Registers its snapshot on its OWN
/// id. Used both as the single-leaf regression fixture AND, when hosted
/// inside `ComposedDragSourcePane`, as the INNER source for the nested arm.
struct DragSourcePane {
    payload: NoteId,
}
impl Renderable for DragSourcePane {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DragSourcePane {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "DragSourcePane"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let payload = self.payload;
        mount.drag_source(
            openapp_widget::DragSourceDecl::<NoteId>::new(
                move |_press: openapp_geo::space::Point<openapp_geo::space::Local>| payload,
            )
            .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default),
        );
    }
}

/// A COMPOSED container that impls `DragSource` (registers on its OWN id via
/// `register_drag_sources`) AND hosts a single child that fills the whole
/// area. The child is the hit-test leaf at every interior press point, so the
/// container's drag source is only reachable via a leaf→root ancestor walk.
struct ComposedDragSourcePane {
    payload: NoteId,
    /// Whether this container OPTS IN to whole-subtree drag resolution
    /// (`Widget::composed_drag_source`). `true` = the ancestor source is
    /// reachable through the leaf→root walk (the `reorderable_column` case);
    /// `false` = leaf-only, so the ancestor source stays dormant under a
    /// content press (the `TabPanel` / `DockArea` whole-content-source case).
    composed: bool,
    /// Child(ren) held pre-registration; drained into the arena in
    /// `register_children`.
    inline: RefCell<Vec<Box<dyn Widget>>>,
    /// Shared so the test can read the minted child id after `tick`.
    child_ids: Rc<RefCell<Vec<WidgetId>>>,
}
impl ComposedDragSourcePane {
    fn new(
        payload: NoteId,
        composed: bool,
        child: Box<dyn Widget>,
        child_ids: Rc<RefCell<Vec<WidgetId>>>,
    ) -> Self {
        Self {
            payload,
            composed,
            inline: RefCell::new(vec![child]),
            child_ids,
        }
    }
}
impl Renderable for ComposedDragSourcePane {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ComposedDragSourcePane {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ComposedDragSourcePane"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_ids.borrow().iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut *self.inline.borrow_mut());
        let mut ids = self.child_ids.borrow_mut();
        ids.reserve(drained.len());
        for child_box in drained {
            let (id, _h) = arena.insert_dyn(child_box);
            ids.push(id);
        }
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // The container's OWN drag source, registered on its OWN id. The hit
        // leaf at any interior press point is the child (a descendant), so
        // this entry is only reachable through a leaf→root ancestor walk —
        // and only when this container opts in via `composed_drag_source`.
        let payload = self.payload;
        let composed = self.composed;
        mount.drag_source(
            openapp_widget::DragSourceDecl::<NoteId>::new(
                move |_press: openapp_geo::space::Point<openapp_geo::space::Local>| payload,
            )
            .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default)
            .composed(composed),
        );
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        // Enroll in the post-solve structural-placement pass. Children EMPTY
        // here — placement supplied post-solve by `structural_placement`.
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        // Place every child filling the FULL own rect so the child is the hit
        // leaf at every interior press point.
        let ids = self.child_ids.borrow();
        let children = ids
            .iter()
            .map(|&child_id| {
                StructuralChildPlacement::new(
                    child_id,
                    openapp_geo::space::Rect::<openapp_geo::space::Local> {
                        origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                            0.0, 0.0,
                        ),
                        size: own_solved_size,
                    },
                )
            })
            .collect();
        Some(StructuralPlacement::new(children))
    }
}

use openapp_paint::test_support::mock::MockPainter;
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

fn none() -> Modifiers {
    Modifiers::NONE
}

/// The `source_id` field of the single `drag::start` record (the runtime
/// records it as `pending.widget_id.raw().get()` ⇒ `U64`). Panics if there is
/// not exactly one start record or it lacks a `U64` `source_id` field.
fn sole_drag_start_source_id(subscriber: &TestSubscriber) -> u64 {
    let starts = subscriber.find("drag::start", &[]);
    assert_eq!(
        starts.len(),
        1,
        "expected exactly one drag::start record; got {}: {:?}",
        starts.len(),
        subscriber.records()
    );
    let rec = &starts[0];
    rec.fields
        .iter()
        .find(|(k, _)| k == "source_id")
        .and_then(|(_, v)| match v {
            OwnedFieldValue::U64(n) => Some(*n),
            _ => None,
        })
        .expect("drag::start record must carry a U64 source_id field")
}

// SEAM-TEST-TAXONOMY: cell=P1 × L7; kind=mechanism-witness; mechanism=a COMPOSED container that registers a DragSource on its OWN id originates a drag even though the hit leaf is a NON-source child — pins the leaf→root drag-source ancestor walk (symmetric with the Drop arm). RED at HEAD (leaf-only `path.last()` resolution finds only the non-source child ⇒ nothing arms ⇒ no drag::start).
#[test]
fn composed_container_originates_drag_from_ancestor_source() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();

            let child_ids: Rc<RefCell<Vec<WidgetId>>> = Rc::new(RefCell::new(Vec::new()));
            let pane = ComposedDragSourcePane::new(
                NoteId(42),
                true, // opts into whole-subtree drag resolution
                Box::new(PlainChild),
                child_ids.clone(),
            );

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1101).unwrap()));
            let (pane_id, _h) = runtime.arena_mut().insert_dyn(Box::new(pane));
            runtime.set_root(pane_id);
            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

            // Sanity: the child was inserted and (being a fill child) is the
            // hit leaf at the press point — NOT a drag source itself.
            let child_id = child_ids.borrow()[0];
            assert!(
                runtime.arena_mut().has_drag_source(pane_id),
                "container must have registered a drag source on its own id"
            );
            assert!(
                !runtime.arena_mut().has_drag_source(child_id),
                "the fill child must NOT be a drag source (it is the hit leaf)"
            );

            // Press over the child (interior of the container), then move past
            // the 4px Manhattan threshold.
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = 40.0;
                let __w606_input_2 = 100.0;
                let runtime: &mut Runtime = __w606_input_0;
                let x: f32 = __w606_input_1;
                let y: f32 = __w606_input_2;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers: none(),
                        click_count: 1,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = 150.0;
                let __w606_input_2 = 100.0;
                let runtime: &mut Runtime = __w606_input_0;
                let x: f32 = __w606_input_1;
                let y: f32 = __w606_input_2;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(x, y),
                        modifiers: none(),
                    }
                    .build(),
                );
            };

            // The container's ANCESTOR drag source must have armed + promoted.
            assert_eq!(
                subscriber.count_events_named("drag::start"),
                1,
                "a COMPOSED container source (registered on its own id) must \
                 originate a drag when the hit leaf is a non-source descendant \
                 — the MouseDown source resolution must walk leaf→root, not \
                 stop at the leaf. Records: {:?}",
                subscriber.records()
            );
            assert_eq!(
                sole_drag_start_source_id(subscriber),
                pane_id.raw().get(),
                "the armed source must be the ANCESTOR container (its own id), \
                 not the non-source child leaf"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=P1 × L7; kind=mechanism-witness; mechanism=a COMPOSED container source that does NOT opt into `composed_drag_source` stays DORMANT under a content press (the hit leaf is a non-source descendant, and the ancestor is not opted in) — pins the opt-in gate that keeps TabPanel-tear / DockArea-float whole-content sources from spuriously firing on ordinary content drags. Would go RED under an unconditional (non-opt-in) leaf→root scan.
#[test]
fn non_opted_composed_source_stays_leaf_only() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();

            let child_ids: Rc<RefCell<Vec<WidgetId>>> = Rc::new(RefCell::new(Vec::new()));
            // composed = FALSE — the whole-content-source case (TabPanel tear /
            // DockArea float): a source registered on the container's own id
            // that must NOT fire from a press on its content.
            let pane = ComposedDragSourcePane::new(
                NoteId(99),
                false,
                Box::new(PlainChild),
                child_ids.clone(),
            );

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1104).unwrap()));
            let (pane_id, _h) = runtime.arena_mut().insert_dyn(Box::new(pane));
            runtime.set_root(pane_id);
            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

            let child_id = child_ids.borrow()[0];
            assert!(
                runtime.arena_mut().has_drag_source(pane_id)
                    && !runtime.arena_mut().has_drag_source(child_id),
                "the container has a source on its own id; the fill child (hit leaf) does not"
            );

            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = 40.0;
                let __w606_input_2 = 100.0;
                let runtime: &mut Runtime = __w606_input_0;
                let x: f32 = __w606_input_1;
                let y: f32 = __w606_input_2;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers: none(),
                        click_count: 1,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = 150.0;
                let __w606_input_2 = 100.0;
                let runtime: &mut Runtime = __w606_input_0;
                let x: f32 = __w606_input_1;
                let y: f32 = __w606_input_2;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(x, y),
                        modifiers: none(),
                    }
                    .build(),
                );
            };

            assert_eq!(
                subscriber.count_events_named("drag::start"),
                0,
                "a COMPOSED container source that does NOT opt into \
                 `composed_drag_source` must stay DORMANT under a press on its \
                 content — the ancestor is skipped by the leaf→root walk and the \
                 leaf child is not a source, so nothing arms. This is the gate \
                 that keeps TabPanel-tear / DockArea-float whole-content sources \
                 from spuriously tearing on an ordinary content drag. Records: {:?}",
                subscriber.records()
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=P1 × L7; kind=mechanism-witness; mechanism=a plain single-leaf DragSource (no children — the widget IS the hit leaf) still originates a drag after the leaf→root change — pins NO regression for the Tree/ListView-shaped self-painting-leaf source.
#[test]
fn plain_single_leaf_source_still_originates_drag() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();

            let source = DragSourcePane { payload: NoteId(7) };
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1102).unwrap()));
            let (source_id, _h) = runtime.arena_mut().insert_dyn(Box::new(source));
            runtime.set_root(source_id);
            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = 40.0;
                let __w606_input_2 = 100.0;
                let runtime: &mut Runtime = __w606_input_0;
                let x: f32 = __w606_input_1;
                let y: f32 = __w606_input_2;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers: none(),
                        click_count: 1,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = 150.0;
                let __w606_input_2 = 100.0;
                let runtime: &mut Runtime = __w606_input_0;
                let x: f32 = __w606_input_1;
                let y: f32 = __w606_input_2;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(x, y),
                        modifiers: none(),
                    }
                    .build(),
                );
            };

            assert_eq!(
                subscriber.count_events_named("drag::start"),
                1,
                "a single self-painting-leaf source (the widget IS the hit \
                 leaf) must still originate a drag — the leaf→root walk finds \
                 it first, byte-identical to the old leaf-only behavior. \
                 Records: {:?}",
                subscriber.records()
            );
            assert_eq!(
                sole_drag_start_source_id(subscriber),
                source_id.raw().get(),
                "the leaf source is its own armed source"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=P1 × L7; kind=mechanism-witness; mechanism=with a source NESTED inside a source (both register on their own ids, the inner is the hit leaf), the INNERMOST source wins — pins that the leaf→root walk is find-FIRST-from-the-leaf, not outermost-wins.
#[test]
fn nested_source_in_source_innermost_wins() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();

            // Inner leaf source (fills the container) hosted by an outer
            // container source. Both register drag sources on their own ids.
            let child_ids: Rc<RefCell<Vec<WidgetId>>> = Rc::new(RefCell::new(Vec::new()));
            let outer = ComposedDragSourcePane::new(
                NoteId(1),                                       // outer payload
                true,                                            // outer opts in
                Box::new(DragSourcePane { payload: NoteId(2) }), // inner source
                child_ids.clone(),
            );

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1103).unwrap()));
            let (outer_id, _h) = runtime.arena_mut().insert_dyn(Box::new(outer));
            runtime.set_root(outer_id);
            let mut painter = MockPainter::default();
            runtime.tick(&[], VIEWPORT, &mut painter);

            let inner_id = child_ids.borrow()[0];
            assert!(
                runtime.arena_mut().has_drag_source(outer_id)
                    && runtime.arena_mut().has_drag_source(inner_id),
                "both the outer container and the inner leaf must be sources"
            );

            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = 40.0;
                let __w606_input_2 = 100.0;
                let runtime: &mut Runtime = __w606_input_0;
                let x: f32 = __w606_input_1;
                let y: f32 = __w606_input_2;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers: none(),
                        click_count: 1,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = 150.0;
                let __w606_input_2 = 100.0;
                let runtime: &mut Runtime = __w606_input_0;
                let x: f32 = __w606_input_1;
                let y: f32 = __w606_input_2;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(x, y),
                        modifiers: none(),
                    }
                    .build(),
                );
            };

            assert_eq!(
                subscriber.count_events_named("drag::start"),
                1,
                "exactly one drag originated"
            );
            assert_eq!(
                sole_drag_start_source_id(subscriber),
                inner_id.raw().get(),
                "the INNERMOST source must win — the leaf→root walk finds the \
                 first source scanning FROM the leaf, so the inner (leaf) \
                 source arms, not the outer container. Records: {:?}",
                subscriber.records()
            );
        });
    });
}
