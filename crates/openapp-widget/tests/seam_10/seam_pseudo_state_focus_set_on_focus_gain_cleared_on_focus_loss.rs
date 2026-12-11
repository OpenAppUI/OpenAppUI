//! P3.3 T3 — Focus gain/loss transition.
//!
//! **Producer:** `UiEvent::MouseDown` on a focusable widget drives
//! the click-to-focus auto-fallback inside `Runtime::dispatch_event`.
//! The T3 arm captures `pre_dispatch_focus` BEFORE the auto-fallback
//! runs and compares with `self.focus.focused()` AFTER — the change
//! is observed via this comparison.
//!
//! **Consumer:** T3 transition arm. Clears
//! [`openapp_widget::pseudo::FOCUS`] on the loser, sets it on the
//! gainer.
//!
//! **Phase 4.2 P4.2.3 re-point.** The wake observable re-points from the
//! `repaint_request` closure fire-count to the framework's own one-state
//! pending-work channel (`SignalRuntime::has_pending()`): the FOCUS-gain
//! and FOCUS-move transitions are isolated with a `flush()` and observed
//! as `has_pending() == true`. The FOCUS-bit assertions are unchanged.
//! (The T3/focus arms also mark accessibility — that is OUT OF SCOPE for
//! P4.2.3 and untouched here; this test never observed it.)
//!
//! # Why two focusable widgets?
//!
//! We need both a focus GAIN (None → id1) and a focus LOSS (id1 →
//! id2). Two clicks on two non-overlapping focusable widgets is the
//! cleanest producer pair. A `focus_mut().blur()` call would leave
//! pre_dispatch_focus = None on the next dispatch (the blur ran
//! BEFORE dispatch entered), so the T3 arm would not see a transition.
//! The T3 arm fires only on transitions that occur INSIDE a single
//! `dispatch_event` call — exactly the click-to-focus + explicit
//! `focus_request` + Tab-cycling paths.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::{
    pseudo, EventCtx, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena, WidgetId,
};

use openapp_test_worker::on_main;

/// A focusable widget so the click-to-focus auto-fallback fires.
struct FocusableWidget;

impl Renderable for FocusableWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FocusableWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 50.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

/// Test-only container with two focusable children laid out
/// side-by-side. Child 0 at [0, 50] x [0, 100]; child 1 at
/// [50, 100] x [0, 100]. Hit-test at x=25 reaches child 0; x=75
/// reaches child 1.
struct TwoChildContainer {
    children: std::cell::RefCell<Vec<Option<Box<dyn Widget>>>>,
    child_ids: std::cell::RefCell<Vec<WidgetId>>,
}

impl TwoChildContainer {
    fn new() -> Self {
        let c0: Box<dyn Widget> = Box::new(FocusableWidget);
        let c1: Box<dyn Widget> = Box::new(FocusableWidget);
        Self {
            children: std::cell::RefCell::new(vec![Some(c0), Some(c1)]),
            child_ids: std::cell::RefCell::new(Vec::new()),
        }
    }
}

impl Renderable for TwoChildContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for TwoChildContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_ids.borrow().iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let mut taken: Vec<Box<dyn Widget>> = self
            .children
            .borrow_mut()
            .iter_mut()
            .filter_map(|slot| slot.take())
            .collect();
        let mut ids = Vec::new();
        for child in taken.drain(..) {
            let (id, _h) = arena.insert_dyn(child);
            ids.push(id);
        }
        *self.child_ids.borrow_mut() = ids;
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // P4.15.14-a2 — enroll in the post-solve structural-placement pass
        // (ADR §(e)/ruling #8: the driver-independent successor to the
        // retired `__lay_out_children` placement Vec). Children EMPTY —
        // the placement is supplied post-solve by `structural_placement`.
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        // The SAME side-by-side 50×100 parent-local rects the retired
        // `__lay_out_children` override returned (child 0 at [0,50]×[0,100],
        // child 1 at [50,100]×[0,100]), re-stamped post-solve by the
        // connected structural-placement pass — hit-test at x=25 reaches
        // child 0, x=75 reaches child 1, exactly as before.
        let ids = self.child_ids.borrow().clone();
        let children = ids
            .iter()
            .enumerate()
            .map(|(i, &id)| {
                StructuralChildPlacement::new(
                    id,
                    openapp_geo::space::Rect::<openapp_geo::space::Local> {
                        origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                            i as f32 * 50.0,
                            0.0,
                        ),
                        size: Size {
                            width: 50.0,
                            height: 100.0,
                        },
                    },
                )
            })
            .collect();
        Some(StructuralPlacement::new(children))
    }
}

#[test]
fn seam_pseudo_state_focus_set_on_focus_gain_cleared_on_focus_loss() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // P4.2.3 — `Runtime::new` still needs a closure, but it is no
            // longer the wake; the wake observable is `has_pending()`.

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(34).unwrap()));
            // Two focusable siblings side-by-side at [0,50] and
            // [50,100] on the x axis.
            let container = TwoChildContainer::new();
            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(container));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // Resolve child ids via root's children() accessor.
            let mut ids = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut ids);
            assert_eq!(ids.len(), 2, "two-child container registered two ids");
            let id1 = ids[0];
            let id2 = ids[1];

            // Pre-condition: FOCUS bit clear on both children.
            assert_eq!(
                runtime.arena().pseudo_state_bits(id1) & pseudo::FOCUS,
                0,
                "P3.3 T3 pre: FOCUS bit must be clear on id1"
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(id2) & pseudo::FOCUS,
                0,
                "P3.3 T3 pre: FOCUS bit must be clear on id2"
            );

            // Drain the pending-work channel after warmup layout so the
            // FOCUS-gain transition's wake is isolated.
            SignalRuntime::flush();

            // Step 1: click on left child (x=25). Click-to-focus
            // auto-fallback inside dispatch_event sets focus to id1.
            // T3 arm sees pre=None / post=Some(id1) → FOCUS bit set
            // on id1 + mark_paint_dirty fires.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(25.0, 50.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            assert_ne!(
                runtime.arena().pseudo_state_bits(id1) & pseudo::FOCUS,
                0,
                "P3.3 T3 — click-to-focus on id1 MUST set FOCUS bit on id1"
            );
            // T2 (ACTIVE) also fired on id1; both transitions wake via the
            // same one-state pending-work channel. The FOCUS transition
            // definitely fired (FOCUS bit set above), so has_pending() is
            // armed. (P4.2.3 re-point: was "repaint_count > before_click1".)
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 T3 (P4.2.3) — FOCUS gain MUST wake via \
                 SignalRuntime::has_pending(), not the repaint_request closure."
            );

            // Isolate the FOCUS-move transition: drain the gain wake.
            SignalRuntime::flush();
            assert!(
                !SignalRuntime::has_pending(),
                "P3.3 T3: pending-work channel drained between focus gain and move"
            );

            // Step 2: click on right child (x=75). Click-to-focus
            // moves focus from id1 → id2. T3 arm sees
            // pre=Some(id1) / post=Some(id2) → FOCUS cleared on id1
            // + set on id2.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(75.0, 50.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );

            // Post-condition observables: id1's FOCUS cleared, id2's
            // FOCUS set.
            assert_eq!(
                runtime.arena().pseudo_state_bits(id1) & pseudo::FOCUS,
                0,
                "P3.3 T3 — focus-loss MUST clear FOCUS bit on previously-focused widget (id1)"
            );
            assert_ne!(
                runtime.arena().pseudo_state_bits(id2) & pseudo::FOCUS,
                0,
                "P3.3 T3 — focus-gain MUST set FOCUS bit on newly-focused widget (id2)"
            );
            // The focus-move transition (loss on id1 + gain on id2) wakes
            // via the framework's own pending-work channel, isolated from
            // the gain wake by the intervening flush().
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 T3 — focus-move (loss + gain) MUST wake via \
                 SignalRuntime::has_pending() (the one-state pending-work \
                 channel), not the repaint_request closure."
            );
        });
    });
}
