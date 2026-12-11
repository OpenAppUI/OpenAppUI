//! **§3.7 (Drag-and-drop) — leaf→root drop-target walk property coverage (GREEN).**
//!
//! ARCHITECTURE.md §3.7 + the runtime Drop arm (`dispatch_drag_event::<T>`
//! `DragEvent::Drop`): after hit-test, the runtime walks the hit path
//! leaf→root; the FIRST node on that walk that has a registered
//! `DropTarget<T>` AND whose `can_accept` returns true receives `on_drop`; a
//! refusing target is SKIPPED and the walk continues toward the root. If no
//! node accepts, no handler runs (`accepted=false`).
//!
//! The existing `seam_p4_8_*` witnesses pin ONE refusing-child/accepting-parent
//! arrangement. This file makes the walk-direction + skip-and-continue
//! semantics a PROPERTY over a stack of N nested same-box zones with arbitrary
//! per-zone accept verdicts: the zone that receives the drop is always the
//! DEEPEST (leaf-most) accepting zone in the nest.
//!
//! Driven through the typed orchestrator-seam `Runtime::dispatch_drag_event`.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::drag::DragEvent;
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement, Widget,
    WidgetArena,
};
use proptest::prelude::*;

use openapp_test_worker::on_main;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

/// A nesting drop zone: registers a `DropTarget<NoteId>` whose verdict is
/// `self.accepts`, records its `depth` into a shared `Cell` when its `on_drop`
/// adapter runs, and owns a single inline child filling its own box (so the
/// child hit-tests at the same point — the leaf→root walk visits it first).
struct NestZone {
    depth: usize,
    accepts: bool,
    /// Set to `Some(depth)` by whichever zone's on_drop runs.
    landed_depth: Rc<Cell<i64>>,
    inline: RefCell<Vec<Box<dyn Widget>>>,
    child_ids: RefCell<Vec<WidgetId>>,
}

impl NestZone {
    fn new(
        depth: usize,
        accepts: bool,
        landed: Rc<Cell<i64>>,
        child: Option<Box<dyn Widget>>,
    ) -> Self {
        Self {
            depth,
            accepts,
            landed_depth: landed,
            inline: RefCell::new(child.into_iter().collect()),
            child_ids: RefCell::new(Vec::new()),
        }
    }
}

impl Renderable for NestZone {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for NestZone {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "NestZone"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_ids.borrow().iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut *self.inline.borrow_mut());
        let mut ids = self.child_ids.borrow_mut();
        for child_box in drained {
            let (id, _h) = arena.insert_dyn(child_box);
            ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        // Taffy model: enroll in the post-solve structural-placement pass (the
        // driver-independent successor to the retired `__lay_out_children`).
        // Children EMPTY here — placement supplied post-solve by
        // `structural_placement`.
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
        // Taffy model: each child fills this zone's whole box (same hit point),
        // re-stamped post-solve by the connected structural-placement pass.
        // Children are measured by the runtime's solve; this pass only assigns
        // their final rects. Dead ids are skipped by the pass.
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
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let accepts = self.accepts;
        // DD-2 (§3.7): the mirror closures take a target-LOCAL `Point`
        // (ignored here; this file pins the leaf→root walk, not position).
        let can_accept: Rc<
            dyn Fn(
                &dyn std::any::Any,
                openapp_geo::space::Point<openapp_geo::space::Local>,
            ) -> bool,
        > = Rc::new(
            move |any: &dyn std::any::Any,
                  _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                any.downcast_ref::<NoteId>().is_some() && accepts
            },
        );
        let landed = self.landed_depth.clone();
        let depth = self.depth as i64;
        mount.drop_target({
            let handler = Rc::new(
                move |_p: NoteId, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    landed.set(depth)
                },
            );
            let accept = can_accept;
            openapp_widget::DropDecl::new(move |value: NoteId, pos| handler(value, pos)).resolve(
                move |value, pos| {
                    accept(value as &dyn std::any::Any, pos)
                        .then_some(openapp_widget::DropPlacement::Accept)
                },
            )
        });
    }
}

use openapp_paint::test_support::mock::MockPainter;
const VIEWPORT: Size = Size {
    width: 100.0,
    height: 100.0,
};
const CURSOR: Point = openapp_geo::space::Point::new(50.0, 50.0);

/// Build a nest of zones whose `accepts` verdicts are given outermost-first
/// (index 0 = root/outermost = depth 0, last index = innermost leaf). Returns
/// the runtime + the shared `landed_depth` cell (-1 = nobody received).
fn build_nest(window_raw: u64, verdicts: &[bool]) -> (Runtime, Rc<Cell<i64>>) {
    let landed = Rc::new(Cell::new(-1i64));
    // Build innermost-first so each zone owns the next-inner as its child.
    let mut current: Option<Box<dyn Widget>> = None;
    for depth in (0..verdicts.len()).rev() {
        let zone = NestZone::new(depth, verdicts[depth], landed.clone(), current.take());
        current = Some(Box::new(zone));
    }
    let root_box = current.expect("at least one zone");
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
    let (root_id, _h) = rt.arena_mut().insert_dyn(root_box);
    rt.set_root(root_id);
    let mut painter = MockPainter::default();
    rt.tick(&[], VIEWPORT, &mut painter);
    (rt, landed)
}

fn run_drop(rt: &mut Runtime) -> bool {
    let source_id = rt.root().expect("the mounted root is the live drag source");
    rt.dispatch_drag_event::<NoteId>(DragEvent::Start {
        source_id,
        payload: NoteId(123),
        cursor: CURSOR,
    });
    rt.dispatch_drag_event::<NoteId>(DragEvent::Drop { cursor: CURSOR })
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=property; mechanism=in a nest of same-box DropTarget<NoteId> zones with arbitrary accept verdicts, the drop lands on the DEEPEST accepting zone (leaf→root walk picks the leaf-most accepter, skipping refusers) — pins the §3.7 walk direction + skip-and-continue over arbitrary verdict vectors
proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn drop_lands_on_deepest_accepting_zone(
        verdicts in proptest::collection::vec(any::<bool>(), 1..6)
    ) {
        let verdicts_for_run = verdicts.clone();
        let (accepted, landed) = on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let (mut rt, landed) = build_nest(720, &verdicts_for_run);
                let accepted = run_drop(&mut rt);
                (accepted, landed.get())
            })
        });

        // The expected target is the DEEPEST (max depth = leaf-most) zone
        // whose verdict is true; depth N-1 is the leaf.
        let expected = verdicts
            .iter()
            .enumerate()
            .rev()
            .find(|&(_, &v)| v)
            .map(|(d, _)| d as i64);

        match expected {
            Some(d) => {
                prop_assert!(accepted, "some zone accepts (depth {d}) but drop returned accepted=false");
                prop_assert_eq!(
                    landed, d,
                    "drop landed on depth {} but the deepest accepting zone is depth {} (verdicts={:?})",
                    landed, d, verdicts
                );
            }
            None => {
                prop_assert!(!accepted, "no zone accepts but drop returned accepted=true (verdicts={:?})", verdicts);
                prop_assert_eq!(landed, -1, "no zone accepts yet some on_drop ran (landed depth {})", landed);
            }
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=a refusing leaf with an accepting ancestor lands on the ancestor (skip-and-continue), NOT the leaf — pins the canonical selectivity arrangement on the typed Drop arm
#[test]
fn refusing_leaf_skipped_accepting_ancestor_receives() {
    let (accepted, landed) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // depth0 = accepting ancestor, depth1 = refusing leaf.
            let (mut rt, landed) = build_nest(721, &[true, false]);
            let accepted = run_drop(&mut rt);
            (accepted, landed.get())
        })
    });
    assert!(accepted, "the accepting ancestor must receive the drop");
    assert_eq!(
        landed, 0,
        "the drop must land on the accepting ancestor (depth 0), NOT the refusing leaf (depth 1)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=a single accepting leaf wins over an accepting ancestor (leaf-most-first) — pins the leaf→root direction (NOT root→leaf)
#[test]
fn accepting_leaf_wins_over_accepting_ancestor() {
    let (accepted, landed) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Both accept; leaf (depth1) must win.
            let (mut rt, landed) = build_nest(722, &[true, true]);
            let accepted = run_drop(&mut rt);
            (accepted, landed.get())
        })
    });
    assert!(accepted);
    assert_eq!(
        landed, 1,
        "with both accepting, the LEAF (depth 1) must win — the walk is leaf→root, \
         so the first (leaf-most) accepter receives the drop, not the root"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=all-refusing nest → no on_drop, accepted=false — pins the "no target accepts ⇒ no-op" arm
#[test]
fn all_refusing_nest_is_a_noop() {
    let (accepted, landed) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut rt, landed) = build_nest(723, &[false, false, false]);
            let accepted = run_drop(&mut rt);
            (accepted, landed.get())
        })
    });
    assert!(!accepted, "all-refusing nest must return accepted=false");
    assert_eq!(landed, -1, "no on_drop may run when every target refuses");
}
