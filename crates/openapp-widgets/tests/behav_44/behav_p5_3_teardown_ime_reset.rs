//! phase5.3 p5-3-08 — **B10: IME COMPOSE-THEN-SWAP returns the machine to Idle**
//! (D5).
//!
//! ## INTENTIONAL RED (until the p5-3-08 Step-5 teardown IME-reset wiring lands)
//!
//! - **Gap pinned:** `Runtime::drive_ime_disabled` (`runtime.rs:4792`) — the §9.4
//!   focus-event IME cancel path that transitions the `ImeStateMachine` from
//!   `Composing` back to `Idle` and drops the orphaned marked preedit — has its
//!   SOLE call site in the `UiEvent::FocusLost` arm of `dispatch_event_inner`
//!   (`runtime.rs:4499`). On a reactive-subtree swap, the focus settle runs
//!   through the next-frame `drain_and_redispatch_focus_events` (`runtime.rs:7727`)
//!   which calls `dispatch::dispatch` DIRECTLY (`runtime.rs:7736`) and BYPASSES
//!   `dispatch_event_inner` entirely — so `drive_ime_disabled` never fires. The
//!   machine is left `ImeState::Composing` against a token whose owning widget was
//!   torn down: the marked preedit is orphaned; the next real focus/commit observes
//!   a stuck-Composing machine.
//! - **Why RED now:** with no co-located teardown IME reset, after a compose-
//!   then-swap the machine is still `Composing` (NOT `Idle`).
//! - **What greens it:** the p5-3-08 wiring dispatches the synthetic `FocusLost`
//!   for the dying focused id THROUGH `Runtime::dispatch_event` (so
//!   `dispatch_event_inner`'s FocusLost arm — and therefore `drive_ime_disabled` —
//!   is reached for the still-resolvable dying token), settling the machine to
//!   `Idle`; a co-located defensive reset covers the no-focus / unfocused-composing
//!   edge.
//! - **AP#18 revert-replay:** reverting the step-3 co-located IME reset AND the
//!   step-2 dispatch-through-`dispatch_event_inner` coupling that drives
//!   `drive_ime_disabled` MUST re-RED this witness — the machine stays `Composing`.
//! - **Band-aid-immune:** the observable is the REAL `ImeStateMachine` state read
//!   via `Runtime::ime_state()` (the `ime_state_machine.borrow().state().clone()`
//!   path at `runtime.rs:3011`) — actual machine state, NOT a return value. A
//!   band-aid that clears focus without reaching the cancel path leaves the
//!   machine `Composing` → stays RED.
//! - **DO NOT** delete / `#[ignore]` / invert this witness to make the suite
//!   pass. It greens ONLY when the real teardown IME-reset wiring lands.
//! - **Registry:** phase5.3 INDEX.md BEHAVIORAL registry, row B10 (p5-3-08).
//!
//! ## Harness
//!
//! `on_main` single-worker serializer (verbatim template — task_7cb0d392). Mount
//! a public `Dynamic<LoadState>` whose `Ready` branch is a real
//! `openapp_widgets::text_field` (an IME-capable editable widget with a registered
//! `TextModel` + `__ime_text_model_token`); focus it; drive a real
//! `UiEvent::ImeComposition` so the machine is `Composing`; flip the keying
//! `Signal` to `Failed` (drops the TextField subtree); **pump ≥2 frames** before
//! asserting the machine returned to `Idle`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{ImeState, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_text::EditHistory;
use openapp_widget::{
    dynamic, Dynamic, PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetArena,
    WidgetId,
};
use openapp_widgets::text_field;

// ── `on_main` single-worker serializer (canonical template) ──────────────────

use openapp_widgets_testkit::on_main;

// ── Fixture ──────────────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 200.0,
};

/// The 4-state async key. `Ready` mounts the IME-capable TextField; `Failed`
/// mounts an inert leaf (drops the TextField subtree).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LoadState {
    Ready,
    Failed,
}

/// An inert leaf for the `Failed` branch (no model, no IME).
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

/// A single concrete host so `dynamic`'s `build: Fn(&K) -> W` returns ONE `W`
/// wrapping a heterogeneous branch (the real `TextField` for Ready, the
/// `InertLeaf` for Failed). Mirrors `phase1_dynamic_four_state_pixel.rs`'s
/// `BoxedHost`. The TextField becomes the host's single arena child — its
/// `__register_text_model` runs at `insert_dyn` so the IME token resolves.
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

/// The `Dynamic`'s single child id — the `BoxedHost` host.
fn dynamic_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let node = (w as &dyn ::std::any::Any).downcast_ref::<Dynamic<LoadState>>()?;
    let mut kids = Vec::new();
    node.children(&mut kids);
    kids.first().copied()
}

/// The inner leaf id — the `BoxedHost`'s single child (the real `TextField` in
/// the Ready branch). This is the widget that receives focus + the IME
/// composition.
fn inner_leaf_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let host_id = dynamic_child_id(rt, node_id)?;
    let arena_ref = rt.arena();
    let host = arena_ref.get(host_id)?;
    let mut kids = Vec::new();
    host.children(&mut kids);
    kids.first().copied()
}

/// Centroid of a widget's post-layout bounds (for the click-to-focus path).
fn widget_centroid(rt: &Runtime, id: WidgetId) -> Point {
    let r = rt
        .bounds_for_test_support()
        .get(id)
        .expect("widget must have post-layout bounds");
    Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

// ── The witness ──────────────────────────────────────────────────────────────

/// **B10 — compose-then-swap returns the IME machine to Idle (D5).**
#[test]
fn behav_p5_3_teardown_ime_compose_then_swap_returns_to_idle() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
            let mut painter = MockPainter::new();

            // The keying signal lives OUTSIDE `build` so it survives the swap.
            let state = Signal::new(LoadState::Ready);

            // Stash the Ready TextField's model so the build closure (which the
            // node owns + may re-invoke) holds a single canonical model handle;
            // only the Ready branch is ever built in this witness.
            let model: Rc<RefCell<Option<EditHistory<openapp_text::GapBuffer>>>> = Rc::new(
                RefCell::new(Some(EditHistory::new(openapp_text::GapBuffer::new()))),
            );

            let node: Dynamic<LoadState> = dynamic(state.clone(), (), {
                let model = Rc::clone(&model);
                move |k: &LoadState, _| -> BoxedHost {
                    let inner: Box<dyn Widget> = match k {
                        LoadState::Ready => {
                            let m = model
                                .borrow_mut()
                                .take()
                                .expect("Ready built exactly once in this witness");
                            Box::new(text_field(m).build())
                        }
                        LoadState::Failed => Box::new(InertLeaf),
                    };
                    BoxedHost::new(inner)
                }
            });

            let (node_id, _h) = rt.insert_dyn_scoped(Box::new(node));
            rt.set_root(node_id);

            let queue = rt.reactive_rebuild_queue_clone_for_test();
            {
                let arena_ref = rt.arena();
                let w = arena_ref.get(node_id).expect("node resident");
                let node = (w as &dyn ::std::any::Any)
                    .downcast_ref::<Dynamic<LoadState>>()
                    .expect("node is Dynamic<LoadState>");
                node.finalize(queue);
            }

            // Settle the initial Ready build (layout + bounds for the field).
            pump(&mut rt, &mut painter, 2);

            let ready_host_id = dynamic_child_id(&rt, node_id)
                .expect("B10 setup: the Ready subtree must have a resident host");
            let field_id = inner_leaf_id(&rt, node_id)
                .expect("B10 setup: the Ready subtree must have a resident TextField");

            // Click to focus (the production click→focus seam, P1.9.1).
            let click = widget_centroid(&rt, field_id);
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: click,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: click,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            pump(&mut rt, &mut painter, 1);
            assert_eq!(
                rt.focus().focused().map(|h| h.id()),
                Some(field_id),
                "B10 setup: the Ready TextField must be focused before composing"
            );

            // Begin a real IME composition → the machine transitions to Composing
            // against the TextField's `__ime_text_model_token`.
            let _ = rt.dispatch_event(&UiEvent::ImeComposition {
                preedit: "こん".to_string(),
                cursor: Some((0, 6)),
            });
            pump(&mut rt, &mut painter, 1);
            assert!(
                matches!(rt.ime_state(), ImeState::Composing { .. }),
                "B10 setup: the ImeComposition must transition the machine to \
                 Composing. Got {:?}.",
                rt.ime_state()
            );

            // ── THE SWAP: flip Ready→Failed mid-composition. The Step-5 teardown
            //    (p5-3-08) must reach the IME cancel for the dying token so the
            //    machine settles back to Idle (the orphaned preedit is cancelled,
            //    not stranded). Pump ≥2 frames (deferred removal lands 1 frame
            //    later). ─────────────────────────────────────────────────────────
            state.set(LoadState::Failed);
            pump(&mut rt, &mut painter, 2);

            assert!(
                matches!(rt.ime_state(), ImeState::Idle),
                "B10: after a compose-then-swap the ImeStateMachine must return to \
                 Idle (the orphaned marked preedit was cancelled). Got {:?} — a \
                 stuck-Composing machine means the teardown bypassed \
                 `drive_ime_disabled` (the drained-focus path does not route through \
                 `dispatch_event_inner`'s FocusLost arm).",
                rt.ime_state()
            );

            // Sanity: the swap actually happened (the TextField subtree is gone).
            let child = dynamic_child_id(&rt, node_id);
            assert!(
                child.is_some() && child != Some(ready_host_id),
                "B10 sanity: the swap must have replaced the Ready host with the \
                 Failed host (child={child:?}, old Ready host={ready_host_id:?})"
            );
        });
    });
}
