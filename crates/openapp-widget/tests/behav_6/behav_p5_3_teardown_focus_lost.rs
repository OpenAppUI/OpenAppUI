//! phase5.3 p5-3-08 — **B9: FocusLost OBSERVED BY THE DYING WIDGET** (D4).
//!
//! ## INTENTIONAL RED (until the p5-3-08 Step-5 teardown focus-loss wiring lands)
//!
//! - **Gap pinned:** `runtime.rs` Step-5 teardown (the `Dynamic::rebuild` body in
//!   `reactive.rs`, run inside `Runtime::drain_reactive_rebuilds`) does NOT, at
//!   card-write time, synthesize a SYNCHRONOUS `UiEvent::FocusLost` to the
//!   still-live dying focused id before the deferred `remove_widget`. The only
//!   focus settle is the next-frame `rebuild_tab_ring` → `drain_and_redispatch_
//!   focus_events` (`runtime.rs:7727`), whose loop dispatches to
//!   `vec![handle.id()]` (`runtime.rs:7730`) — an id that, by the time the drain
//!   runs (after the frame-N+1 `remove_widget_now` `arena.remove`), no longer
//!   resolves in the arena. `dispatch::dispatch` walks a target that resolves to
//!   nothing → `Ignored` → the dying widget's `FocusLost` handler (commit-on-blur /
//!   close-dropdown) NEVER runs. The blur side-effect is silently skipped.
//! - **Why RED now:** with no synchronous-FocusLost-to-the-live-id wiring, the
//!   spy in the dying widget's `FocusLost` handler is never flipped → `spy == 0`.
//! - **What greens it:** the p5-3-08 wiring dispatches `UiEvent::FocusLost`
//!   through the NORMAL widget dispatch path (`Runtime::dispatch_event`, which
//!   builds the target path from `self.focus.focused()` — the STILL-RESOLVABLE
//!   dying id, since removal is deferred per the G2 deferred-teardown-liveness
//!   invariant) BEFORE clearing focus, so the dying widget's handler runs and the
//!   spy flips exactly once.
//! - **AP#18 revert-replay:** reverting the synchronous-dispatch wiring (so the
//!   path falls back to the `vec![handle.id()]`-against-a-removed-arena drain at
//!   `runtime.rs:7730`) MUST re-RED this witness — the spy never fires.
//! - **Band-aid-immune:** the observable is a REAL `Rc<Cell<u32>>` flipped INSIDE
//!   the dying widget's `FocusLost` handler — NOT a return value, NOT a trace
//!   span, NOT `NextWake`. A band-aid that merely calls `focus.blur()` without
//!   dispatching `FocusLost` to the live id leaves the spy at 0 → stays RED.
//! - **DO NOT** delete / `#[ignore]` / invert this witness to make the suite
//!   pass. It greens ONLY when the real teardown-focus-loss wiring lands.
//! - **Registry:** phase5.3 INDEX.md BEHAVIORAL registry, row B9 (p5-3-08).
//!
//! ## Harness
//!
//! `on_main` single-worker serializer (verbatim from
//! `seam_pseudo_state_sidecar_lifecycle_no_leaks.rs` — the thread-affinity-flake
//! fix task_7cb0d392: every body that touches the main-thread-pinned
//! `SignalRuntime` runs on the singleton worker, never a fresh cargo OS thread).
//! Mount a public `Dynamic<LoadState>` whose `Ready` branch is a focusable leaf
//! that flips a spy on `FocusLost`; focus the leaf; flip the keying `Signal` to
//! `Failed` (drops the Ready subtree); **pump ≥2 frames** (deferred removal lands
//! 1 frame later) before asserting.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    dynamic, Dynamic, EventCtx, PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget,
    WidgetArena, WidgetHandle, WidgetId,
};

// ── `on_main` single-worker serializer (canonical template) ──────────────────

use openapp_test_worker::on_main;

// ── Fixture ──────────────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

/// The 4-state async key the `Dynamic` switches on. `Ready` mounts the focusable
/// blur-spy leaf; `Failed` mounts an inert leaf (drops the Ready subtree).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LoadState {
    Ready,
    Failed,
}

/// The focusable leaf mounted in the `Ready` branch. It is `is_focusable()` so a
/// programmatic `focus()` resolves it, and it flips the captured spy `Cell` on
/// `UiEvent::FocusLost` — the band-aid-immune "commit-on-blur observed BY the
/// dying widget" observable (D4).
struct BlurSpyLeaf {
    /// Incremented inside `handle` on `FocusLost`. A REAL handler side effect,
    /// NOT a return value.
    spy: Rc<Cell<u32>>,
}

impl Renderable for BlurSpyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for BlurSpyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(e, UiEvent::FocusLost) {
            self.spy.set(self.spy.get() + 1);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "BlurSpyLeaf"
    }
}

/// An inert leaf for the `Failed` branch (no focus, no spy).
struct InertLeaf;
impl Renderable for InertLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "InertLeaf"
    }
}

/// A single concrete host widget so `dynamic`'s `build: Fn(&K) -> W` can return
/// ONE `W` that wraps a heterogeneous `Box<dyn Widget>` branch (the focusable
/// `BlurSpyLeaf` for Ready, the `InertLeaf` for Failed). Mirrors the proven
/// `BoxedHost` shape in `phase1_dynamic_four_state_pixel.rs`. The wrapped leaf
/// becomes the host's single arena child, so the focused leaf is a DESCENDANT of
/// the dying `Dynamic` child (the teardown settle's reflexive `is_descendant_of`
/// check handles this).
struct BoxedHost {
    inner: std::cell::RefCell<Option<Box<dyn Widget>>>,
    child: std::cell::RefCell<Vec<WidgetId>>,
}
impl BoxedHost {
    fn new(inner: Box<dyn Widget>) -> Self {
        Self {
            inner: std::cell::RefCell::new(Some(inner)),
            child: std::cell::RefCell::new(Vec::new()),
        }
    }
}
impl Renderable for BoxedHost {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for BoxedHost {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BoxedHost"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child.borrow().iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::fill().with_anchor(openapp_geo::Alignment::TopLeft), // sizing-ssot-01 (S1): ordinary fill test double, not a transparent
                                                                                         // reactive wrapper.
        )
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(inner) = self.inner.borrow_mut().take() {
            let (id, _h) = arena.insert_dyn(inner);
            self.child.borrow_mut().push(id);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.child.borrow_mut().retain(|x| *x != id);
    }
}

fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}

/// The `Dynamic`'s single child id — the `BoxedHost` host (downcast the
/// arena-resident node).
fn dynamic_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let node = (w as &dyn ::std::any::Any).downcast_ref::<Dynamic<LoadState>>()?;
    let mut kids = Vec::new();
    node.children(&mut kids);
    kids.first().copied()
}

/// The inner leaf id — the `BoxedHost`'s single child (the focusable
/// `BlurSpyLeaf` in the Ready branch). This is the widget that actually receives
/// focus + the synthetic FocusLost.
fn inner_leaf_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let host_id = dynamic_child_id(rt, node_id)?;
    let arena_ref = rt.arena();
    let host = arena_ref.get(host_id)?;
    let mut kids = Vec::new();
    host.children(&mut kids);
    kids.first().copied()
}

// ── The witness ──────────────────────────────────────────────────────────────

/// **B9 — the synchronous FocusLost is OBSERVED BY the dying widget (D4).**
#[test]
fn behav_p5_3_teardown_focus_lost_observed_by_dying_widget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
            let mut painter = MockPainter::new();

            // The keying signal lives OUTSIDE `build` so it survives the swap.
            let state = Signal::new(LoadState::Ready);

            // The blur spy — flipped INSIDE the dying widget's `FocusLost`
            // handler. Captured by value into each `Ready` build so the resident
            // leaf shares it.
            let spy = Rc::new(Cell::new(0u32));

            let node: Dynamic<LoadState> = dynamic(state.clone(), (), {
                let spy = Rc::clone(&spy);
                move |k: &LoadState, _| -> BoxedHost {
                    let inner: Box<dyn Widget> = match k {
                        LoadState::Ready => Box::new(BlurSpyLeaf {
                            spy: Rc::clone(&spy),
                        }),
                        LoadState::Failed => Box::new(InertLeaf),
                    };
                    BoxedHost::new(inner)
                }
            });

            let (node_id, _h) = rt.arena_mut().insert_dyn(Box::new(node));
            rt.set_root(node_id);

            // Install the trigger (re-fires on the keying write → enqueues the swap).
            let queue = rt.reactive_rebuild_queue_clone_for_test();
            {
                let arena_ref = rt.arena();
                let w = arena_ref.get(node_id).expect("node resident");
                let node = (w as &dyn ::std::any::Any)
                    .downcast_ref::<Dynamic<LoadState>>()
                    .expect("node is Dynamic<LoadState>");
                node.finalize(queue);
            }

            // Settle the initial Ready build (layout + bounds for the leaf).
            pump(&mut rt, &mut painter, 2);

            let ready_leaf = inner_leaf_id(&rt, node_id)
                .expect("B9 setup: the Ready subtree must have a resident focusable leaf");

            // Focus the Ready leaf programmatically (the production click path
            // would also work; `focus_mut().focus(..)` is the minimal driver).
            rt.focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(ready_leaf));
            // Pump so the FocusGained drain settles and `focused()` is stable.
            pump(&mut rt, &mut painter, 1);
            assert_eq!(
                rt.focus().focused().map(|h| h.id()),
                Some(ready_leaf),
                "B9 setup: the Ready leaf must be focused before the swap"
            );
            assert_eq!(
                spy.get(),
                0,
                "B9 setup: the blur spy must be 0 before the swap (FocusGained must \
                 not flip the FocusLost spy)"
            );

            // ── THE SWAP: flip Ready→Failed. The trigger re-fires in flush; the
            //    Step-5 drain tears down the Ready subtree (the focused leaf). The
            //    p5-3-08 wiring synthesizes a SYNCHRONOUS FocusLost to the
            //    still-live dying leaf id BEFORE the deferred remove_widget, so the
            //    leaf's handler runs and the spy flips. Pump ≥2 frames (deferred
            //    removal lands 1 frame later). ────────────────────────────────────
            state.set(LoadState::Failed);
            pump(&mut rt, &mut painter, 2);

            // The dying Ready leaf OBSERVED the FocusLost (commit-on-blur fired).
            assert_eq!(
                spy.get(),
                1,
                "B9: the dying Ready leaf's `FocusLost` handler must have fired \
                 EXACTLY ONCE (commit-on-blur observed BY the dying widget). spy={}. \
                 A 0 means the synthetic FocusLost was dispatched to a removed arena \
                 slot (the `vec![handle.id()]`-against-a-removed-arena D4 defect) or \
                 the teardown merely blurred without dispatching to the live id.",
                spy.get()
            );

            // Focus is cleared after the swap (the dying leaf is gone from the ring).
            assert_eq!(
                rt.focus().focused().map(|h| h.id()),
                None,
                "B9: focus must be cleared after the swap tore down the focused subtree"
            );
        });
    });
}

struct PopupFocusLeaf(openapp_widget::IdPublication);
impl Renderable for PopupFocusLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PopupFocusLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let size = {
                Size {
                    width: 60.0,
                    height: 30.0,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.0);
    }
}
struct PopupOnBlurLeaf {
    popup_open: Signal<bool>,
    calls: Rc<Cell<u32>>,
}
impl Renderable for PopupOnBlurLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PopupOnBlurLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 60.0,
            height: 30.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(event, UiEvent::FocusLost) {
            self.calls.set(self.calls.get() + 1);
            self.popup_open.set_if_changed(true);
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }
}

// The host belongs to the surviving root, so a retiring leaf can request
// its opening through the shared Signal without retaining its dying scope.
struct PersistentPopupOwner {
    body: WidgetId,
    host: Option<openapp_widget::PopupWhen>,
    children: Vec<WidgetId>,
}
impl Renderable for PersistentPopupOwner {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PersistentPopupOwner {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.children.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(host) = self.host.take() {
            self.children.push(arena.insert_dyn(Box::new(host)).0);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.children.retain(|child| *child != id);
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        own: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        Some(openapp_widget::StructuralPlacement::new(
            self.children
                .iter()
                .map(|&id| {
                    openapp_widget::StructuralChildPlacement::new(
                        id,
                        openapp_geo::space::Rect::new(
                            0.0,
                            0.0,
                            own.width,
                            if id == self.body { own.height } else { 0.0 },
                        ),
                    )
                })
                .collect(),
        ))
    }
}

#[test]
fn teardown_blur_preserves_focus_acquired_by_its_handler() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::MAIN);
            let mut painter = MockPainter::new();
            let state = Signal::new(LoadState::Ready);
            let popup_open = Signal::new(false);
            let popup_focus = openapp_widget::IdPublication::new();
            let calls = Rc::new(Cell::new(0));
            let node: Dynamic<LoadState> = dynamic(state.clone(), (), {
                let popup_open = popup_open.clone();
                let calls = calls.clone();
                move |state: &LoadState, _| {
                    BoxedHost::new(match state {
                        LoadState::Ready => Box::new(PopupOnBlurLeaf {
                            popup_open: popup_open.clone(),
                            calls: calls.clone(),
                        }),
                        LoadState::Failed => Box::new(InertLeaf),
                    })
                }
            });
            let (node_id, _) = rt.arena_mut().insert_dyn(Box::new(node));
            let focus = popup_focus.clone();
            let host = openapp_widget::PopupWhen::from_popup(popup_open, move || {
                openapp_widget::Popup::new(PopupFocusLeaf(focus.clone()))
                    .anchor_target(node_id)
                    .autofocus()
            });
            let (root_id, _) = rt.insert_dyn_scoped(Box::new(PersistentPopupOwner {
                body: node_id,
                host: Some(host),
                children: vec![node_id],
            }));
            rt.set_root(root_id);
            let queue = rt.reactive_rebuild_queue_clone_for_test();
            {
                let arena = rt.arena();
                (arena.get(node_id).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<Dynamic<LoadState>>()
                    .unwrap()
                    .finalize(queue);
            }
            pump(&mut rt, &mut painter, 2);
            let old = inner_leaf_id(&rt, node_id).unwrap();
            rt.set_focus(Some(old));
            pump(&mut rt, &mut painter, 1);
            assert_eq!(
                rt.popup_stack_depth(),
                0,
                "the replacement popup is not pre-opened"
            );
            assert!(
                popup_focus.read_only().peek().is_none(),
                "no pre-existing replacement can satisfy the focus assertion"
            );
            state.set(LoadState::Failed);
            pump(&mut rt, &mut painter, 2);
            assert_eq!(
                rt.popup_stack_depth(),
                1,
                "the blur request mounts the surviving signal-owned popup"
            );
            assert_eq!(calls.get(), 1, "retiring widget receives exactly one blur");
            let replacement = popup_focus
                .read_only()
                .peek()
                .expect("blur handler mounted popup content");
            assert!(
                rt.native_bounds_for_test(replacement)
                    .is_some_and(|rect| rect.size.width > 0.0 && rect.size.height > 0.0),
                "replacement popup must have a visible allocation: {:?}; lifecycle {:?}",
                rt.native_bounds_for_test(replacement),
                rt.arena().state(replacement)
            );
            assert_eq!(
                rt.focus().focused().map(|handle| handle.id()),
                Some(replacement),
                "teardown must not blur the replacement chosen by the handler"
            );
            assert!(rt.arena().get(old).is_none());
        });
    });
}
