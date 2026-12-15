//! **§3.7 (Drag-and-drop) — STAGE-2 robustness coverage (BREADTH, all GREEN).**
//!
//! Property-style coverage of the LIVE drag state machine driven through the
//! production `Runtime::dispatch_event` mouse arm (MouseDown → MouseMove →
//! MouseUp / FocusLost), per ARCHITECTURE.md §3.7. These are NOT RED gap-pins
//! (those live in PR #14 / branch `arch-s3-test-hardening`, files `arch_s3_*`);
//! these exercise the EXISTING green surface for edge cases + invariants that
//! survive mutation of the threshold comparison / payload-clear / cancel arms.
//!
//! Idiom: proptest random mouse-event sequences → state invariants observed
//! through the runtime's OBSERVABLE trace stream (`drag::start` / `drag::over`
//! / `drag::drop` / `drag::cancel`). The runtime's pending/active carriers are
//! private, so the invariants are stated over the trace stream the runtime
//! emits — the same observable surface the orchestrator + DevTools consume.
//!
//! Harness mirrors the canonical live-drag pattern in
//! `seam_p4_8_red_drop_target_can_accept_gate_erased_path.rs`: a singleton
//! worker thread (signals are single-thread-pinned), a `SignalScope`, a real
//! widget tree, a `tick` to populate `WidgetBounds`, then `dispatch_event`.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_trace::TestSubscriber;
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement, Widget,
    WidgetArena,
};
use proptest::prelude::*;

// ─── Singleton worker thread (signals pin to one thread). ──────────────────

use openapp_test_worker::on_main;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

// ─── Widget fixtures (the canonical live-drag shapes). ─────────────────────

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

/// Drop zone that records whether its registered `on_drop` adapter ran.
struct DropZone {
    accepts: bool,
    dropped: Rc<Cell<bool>>,
}
impl Renderable for DropZone {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DropZone {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "DropZone"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let accepts = self.accepts;
        // DD-2 (§3.7): the mirror closures take a target-LOCAL `Point`
        // (ignored here; this file pins the drag state machine).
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

        let dropped_erased = self.dropped.clone();
        // DD-3 (§3.7): default no-op enter/leave adapters (this coverage test
        // pins the drop state machine, not drag-hover highlight).
        let on_drag_enter: Rc<dyn Fn(&dyn std::any::Any)> = Rc::new(|_any: &dyn std::any::Any| {});
        let on_drag_leave: Rc<dyn Fn()> = Rc::new(|| {});
        mount.drop_target({
            let handler = Rc::new(
                move |_p: NoteId, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                    dropped_erased.set(true)
                },
            );
            let accept = can_accept;
            let enter = on_drag_enter;
            let leave = on_drag_leave;
            openapp_widget::DropDecl::new(move |value: NoteId, pos| handler(value, pos))
                .resolve(move |value, pos| {
                    accept(value as &dyn std::any::Any, pos)
                        .then_some(openapp_widget::DropPlacement::Accept)
                })
                .enter_probe_for_test(move |value| enter(value as &dyn std::any::Any))
                .leave_probe_for_test(move || leave())
        });
    }
}

/// Side-by-side container — child[0] left half (the source), child[1] right
/// half (the drop zone). Distinct regions so hit-test disambiguates.
struct SplitStack {
    inline: std::cell::RefCell<Vec<Box<dyn Widget>>>,
    child_ids: std::cell::RefCell<Vec<WidgetId>>,
}
impl SplitStack {
    fn new(left: Box<dyn Widget>, right: Box<dyn Widget>) -> Self {
        Self {
            inline: std::cell::RefCell::new(vec![left, right]),
            child_ids: std::cell::RefCell::new(Vec::new()),
        }
    }
}
impl Renderable for SplitStack {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for SplitStack {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SplitStack"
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
        // Taffy model: the SAME 2-child horizontal half-width split the retired
        // `__lay_out_children` override produced, re-stamped post-solve by the
        // connected structural-placement pass. Children are measured by the
        // runtime's solve; this pass only assigns their final rects. Dead ids
        // are skipped by the pass.
        let ids = self.child_ids.borrow();
        let half_w = own_solved_size.width / 2.0;
        let children = ids
            .iter()
            .enumerate()
            .map(|(i, &child_id)| {
                StructuralChildPlacement::new(
                    child_id,
                    openapp_geo::space::Rect::<openapp_geo::space::Local> {
                        origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                            if i == 0 { 0.0 } else { half_w },
                            0.0,
                        ),
                        size: Size {
                            width: half_w,
                            height: own_solved_size.height,
                        },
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

/// Build a runtime with [source | drop-zone] split-stack root, ticked once so
/// `WidgetBounds` is populated. `accepts` controls the zone's verdict.
fn build_runtime(window_raw: u64, accepts: bool, dropped: Rc<Cell<bool>>) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
    let source = DragSourcePane {
        payload: NoteId(42),
    };
    let zone = DropZone { accepts, dropped };
    let root = SplitStack::new(Box::new(source), Box::new(zone));
    let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
    runtime.set_root(root_id);
    let mut painter = MockPainter::default();
    runtime.tick(&[], VIEWPORT, &mut painter);
    runtime
}

/// A symbolic step the proptest strategy emits, translated to a real UiEvent
/// inside the worker thread (UiEvent is not trivially `Send`-able as data, so
/// we ship plain coordinates + a tag).
#[derive(Copy, Clone, Debug)]
enum Step {
    Down { x: f32, y: f32 },
    Move { x: f32, y: f32 },
    Up { x: f32, y: f32 },
    FocusLost,
}

fn step_strategy() -> impl Strategy<Value = Step> {
    let coord = 0.0f32..200.0f32;
    prop_oneof![
        (coord.clone(), coord.clone()).prop_map(|(x, y)| Step::Down { x, y }),
        (coord.clone(), coord.clone()).prop_map(|(x, y)| Step::Move { x, y }),
        (coord.clone(), coord.clone()).prop_map(|(x, y)| Step::Up { x, y }),
        Just(Step::FocusLost),
    ]
}

fn apply(runtime: &mut Runtime, step: Step) {
    match step {
        Step::Down { x, y } => {
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: none(),
                    click_count: 1,
                }
                .build(),
            );
        }
        Step::Move { x, y } => {
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, y),
                    modifiers: none(),
                }
                .build(),
            );
        }
        Step::Up { x, y } => {
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: none(),
                }
                .build(),
            );
        }
        Step::FocusLost => {
            runtime.dispatch_event(&UiEvent::FocusLost);
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=property; mechanism=arbitrary MouseDown/Move/Up/FocusLost sequences through the LIVE Runtime::dispatch_event mouse arm never panic AND preserve the start/over/drop/cancel trace ordering invariants — pins the §3.7 state machine against any sequence
proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// INVARIANT 1 (no panic): an arbitrary sequence of mouse events drives
    /// the live drag state machine without panicking — including pathological
    /// orderings (Up without Down, Move without Down, repeated Down, FocusLost
    /// mid-drag). The runtime's pending/active carriers are an internal state
    /// machine; this property pins that NO input sequence can wedge it.
    ///
    /// INVARIANT 2 (drop/cancel are mutually exclusive terminals per cycle):
    /// across the whole sequence the number of `drag::drop` + `drag::cancel`
    /// terminals never exceeds the number of `drag::start` events (every
    /// terminal consumes a started drag; you cannot terminate more drags than
    /// you started).
    #[test]
    fn arbitrary_mouse_sequences_never_panic_and_respect_terminal_accounting(
        steps in proptest::collection::vec(step_strategy(), 0..24)
    ) {
        let counts = on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let guard = TestSubscriber::install();
                let subscriber = guard.subscriber();
                let dropped = Rc::new(Cell::new(false));
                let mut runtime = build_runtime(901, true, dropped);
                for step in steps {
                    apply(&mut runtime, step);
                }
                (
                    subscriber.count_events_named("drag::start"),
                    subscriber.count_events_named("drag::over"),
                    subscriber.count_events_named("drag::drop"),
                    subscriber.count_events_named("drag::cancel"),
                )
            })
        });
        let (starts, _overs, drops, cancels) = counts;
        // Terminal accounting: every Drop/Cancel that fires the drag::drop /
        // drag::cancel TRACE must correspond to a started drag. The runtime's
        // MouseUp/FocusLost arms only emit their terminal trace when
        // `runtime_active_drag.take()` was Some — i.e. a Start fired earlier.
        prop_assert!(
            drops + cancels <= starts,
            "more drag terminals ({drops} drop + {cancels} cancel) than drag::start \
             events ({starts}); a terminal fired without a matching start — the \
             active-drag carrier was not gated on a prior promotion"
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=property; mechanism=an Over trace event only ever appears AFTER a Start (the runtime emits drag::over only while runtime_active_drag.is_some(), which is set at promotion) — pins the "no Over without an in-flight drag" invariant
proptest! {
    #![proptest_config(ProptestConfig::with_cases(80))]

    /// INVARIANT 3 (no Over before Start): in any sequence, the FIRST
    /// `drag::over` (if any) is preceded in the record stream by at least one
    /// `drag::start`. The MouseMove Over-emit arm is gated on
    /// `runtime_active_drag.is_some()`, which is only set at threshold-cross
    /// promotion (which also emits the start). So an Over can never lead.
    #[test]
    fn over_never_precedes_start_in_the_record_stream(
        steps in proptest::collection::vec(step_strategy(), 0..24)
    ) {
        let (first_start_idx, first_over_idx) = on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let guard = TestSubscriber::install();
                let subscriber = guard.subscriber();
                let dropped = Rc::new(Cell::new(false));
                let mut runtime = build_runtime(902, true, dropped);
                for step in steps {
                    apply(&mut runtime, step);
                }
                let records = subscriber.records();
                let first_start = records.iter().position(|r| r.name == "drag::start");
                let first_over = records.iter().position(|r| r.name == "drag::over");
                (first_start, first_over)
            })
        });
        if let Some(over_idx) = first_over_idx {
            prop_assert!(
                first_start_idx.is_some_and(|s| s < over_idx),
                "a drag::over (record #{over_idx}) appeared with no preceding \
                 drag::start (first start at {first_start_idx:?}) — the Over emit \
                 arm fired without an in-flight active drag"
            );
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=a canonical Down(source)→Move(past threshold, over zone)→Up(over zone) sequence yields exactly one start, ≥1 over, exactly one drop with accepted=true on an ACCEPTING zone — pins the happy-path live drop
#[test]
fn canonical_live_drop_on_accepting_zone_fires_on_drop_once() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();
            let dropped = Rc::new(Cell::new(false));
            let mut runtime = build_runtime(903, /*accepts=*/ true, dropped.clone());
            // PRESS in left half (source); RELEASE in right half (zone), far
            // past the 4px threshold.
            apply(&mut runtime, Step::Down { x: 40.0, y: 100.0 });
            apply(&mut runtime, Step::Move { x: 150.0, y: 100.0 });
            apply(&mut runtime, Step::Up { x: 150.0, y: 100.0 });

            assert_eq!(
                subscriber.count_events_named("drag::start"),
                1,
                "exactly one start"
            );
            assert!(
                subscriber.count_events_named("drag::over") >= 1,
                "at least one over"
            );
            assert_eq!(
                subscriber.count_events_named("drag::drop"),
                1,
                "exactly one drop"
            );
            assert!(
                dropped.get(),
                "the accepting zone's on_drop adapter must have run"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=a pure click (Down→Up without crossing the 4px threshold) emits NO drag trace events and never fires on_drop — pins the "small jitter must not originate a drag" load-bearing invariant
#[test]
fn pure_click_below_threshold_originates_no_drag() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();
            let dropped = Rc::new(Cell::new(false));
            let mut runtime = build_runtime(904, true, dropped.clone());
            // Press, micro-move (2px Manhattan, below 4px), release — a click.
            apply(&mut runtime, Step::Down { x: 40.0, y: 100.0 });
            apply(&mut runtime, Step::Move { x: 41.0, y: 101.0 });
            apply(&mut runtime, Step::Up { x: 41.0, y: 101.0 });

            assert_eq!(
                subscriber.count_events_named("drag::start"),
                0,
                "sub-threshold jitter MUST NOT originate a drag (no drag::start)"
            );
            assert_eq!(
                subscriber.count_events_named("drag::drop"),
                0,
                "no drop on a click"
            );
            assert!(!dropped.get(), "on_drop must not run for a pure click");
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=FocusLost during an in-flight drag emits drag::cancel and does NOT fire on_drop — pins the macOS-HIG focus-loss interrupt arm
#[test]
fn focus_lost_mid_drag_cancels_without_dropping() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();
            let dropped = Rc::new(Cell::new(false));
            let mut runtime = build_runtime(905, true, dropped.clone());
            apply(&mut runtime, Step::Down { x: 40.0, y: 100.0 });
            apply(&mut runtime, Step::Move { x: 150.0, y: 100.0 }); // promote
            apply(&mut runtime, Step::FocusLost);

            assert_eq!(
                subscriber.count_events_named("drag::start"),
                1,
                "drag started"
            );
            assert_eq!(
                subscriber.count_events_named("drag::cancel"),
                1,
                "FocusLost mid-drag must emit drag::cancel"
            );
            assert_eq!(
                subscriber.count_events_named("drag::drop"),
                0,
                "FocusLost must NOT fire a drop"
            );
            assert!(
                !dropped.get(),
                "on_drop must not run after focus-loss cancel"
            );

            // After a cancel, a subsequent MouseUp must NOT resurrect a drop
            // (the active carrier was cleared by the FocusLost arm).
            apply(&mut runtime, Step::Up { x: 150.0, y: 100.0 });
            assert_eq!(
                subscriber.count_events_named("drag::drop"),
                0,
                "MouseUp after a focus-loss cancel must not emit a stale drop"
            );
        });
    });
}
