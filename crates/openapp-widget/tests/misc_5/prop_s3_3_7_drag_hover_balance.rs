//! PROPERTY / STATE-MACHINE witness — ARCHITECTURE.md §3.7 DD-3 drag-hover
//! BALANCE invariant ("every enter paired with exactly one leave — no stuck
//! hover-highlight").
//!
//! DD-3 (§3.7) owner ruling (defensive): the runtime's drag-hover state
//! machine must fire `DropTarget::on_drag_enter` / `on_drag_leave` so that,
//! across ANY sequence of drag-over moves terminated by a drop OR a cancel /
//! focus-loss:
//!
//!   1. `leave_count` is NEVER greater than `enter_count` at any point (no
//!      double-leave — a leave without a preceding matching enter is a bug);
//!   2. after every TERMINAL (Drop / Cancel / FocusLost), `leave_count ==
//!      enter_count` — every enter has been balanced by exactly one leave, so
//!      the net hover-highlight is ZERO (no target left highlighted).
//!
//! This file drives many RANDOMIZED-but-DETERMINISTIC live-mouse sequences
//! through the production `Runtime::dispatch_event` path (MouseDown over the
//! source → MouseMove past threshold → a random walk of MouseMoves in/out of
//! the DropZone → a random terminal: MouseUp-drop, or FocusLost-cancel). A
//! `DropZone` increments a per-target `enter_count` / `leave_count`
//! (`Rc<Cell<u32>>`) in its `on_drag_enter` / `on_drag_leave` bodies. After
//! each terminal, the invariants above are asserted.
//!
//! # Band-aid immunity
//!
//! * a fire-enter-only impl (never leaves) fails invariant 2 at the terminal
//!   (enter_count > leave_count → net imbalance);
//! * a fire-leave-unconditionally impl fails invariant 1 (leave_count races
//!   ahead of enter_count on a move that enters no target);
//! * a Drop / Cancel arm that FORGETS the terminal-leave leaves
//!   `enter_count > leave_count` at the terminal (net stuck highlight) →
//!   fails invariant 2.
//!
//! The sequences deterministically cover: never-entering walks (0/0),
//! single enter+exit+drop, enter-with-no-exit-then-drop (terminal-leave
//! carries the balance), enter-with-no-exit-then-cancel, and multi-crossing
//! ping-pong walks. Determinism (a fixed LCG seed) makes any failure exactly
//! reproducible.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{
    EventCtx, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement, Widget,
    WidgetArena,
};

use openapp_test_worker::on_main;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

// ─── DragSourcePane — a `DragSource<NoteId>` occupying the LEFT half. ────────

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

// ─── DropZone — a `DropTarget<NoteId>` counting enter/leave notifications. ──

struct DropZone {
    enter_count: Rc<Cell<u32>>,
    leave_count: Rc<Cell<u32>>,
}

impl DropZone {
    fn new(enter_count: Rc<Cell<u32>>, leave_count: Rc<Cell<u32>>) -> Self {
        Self {
            enter_count,
            leave_count,
        }
    }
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
        let can_accept: Rc<
            dyn Fn(
                &dyn std::any::Any,
                openapp_geo::space::Point<openapp_geo::space::Local>,
            ) -> bool,
        > = Rc::new(
            |any: &dyn std::any::Any,
             _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {
                any.downcast_ref::<NoteId>().is_some()
            },
        );

        // DD-3 (§3.7): the erased enter/leave adapters reproduce this zone's
        // counter increments so the runtime's non-generic hover arm can fire
        // them.
        let enter_count = self.enter_count.clone();
        let leave_count = self.leave_count.clone();
        let on_drag_enter: Rc<dyn Fn(&dyn std::any::Any)> =
            Rc::new(move |any: &dyn std::any::Any| {
                if any.downcast_ref::<NoteId>().is_some() {
                    enter_count.set(enter_count.get() + 1);
                }
            });
        let on_drag_leave: Rc<dyn Fn()> = Rc::new(move || {
            leave_count.set(leave_count.get() + 1);
        });
        mount.drop_target({
            let handler = Rc::new(
                |_payload: NoteId, _pos: openapp_geo::space::Point<openapp_geo::space::Local>| {},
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

// ─── SplitStack — child[0] LEFT half (source), child[1] RIGHT half (zone). ──

struct SplitStack {
    inline: RefCell<Vec<Box<dyn Widget>>>,
    child_ids: RefCell<Vec<WidgetId>>,
}

impl SplitStack {
    fn new(left: Box<dyn Widget>, right: Box<dyn Widget>) -> Self {
        Self {
            inline: RefCell::new(vec![left, right]),
            child_ids: RefCell::new(Vec::new()),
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

// ─── MockPainter. ──────────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};
const PRESS: Point = openapp_geo::space::Point::new(40.0, 100.0);
// A point in the LEFT half (x < 100) — OUTSIDE the drop zone but past the
// 4-px Manhattan threshold from PRESS (so a move here promotes the drag
// without entering the zone).
const LEFT_OUT: Point = openapp_geo::space::Point::new(60.0, 100.0);
// A point in the RIGHT half — INSIDE the drop zone.
const RIGHT_IN: Point = openapp_geo::space::Point::new(150.0, 100.0);

fn none() -> Modifiers {
    Modifiers::NONE
}

/// Deterministic LCG (Numerical Recipes constants) — reproducible pseudo-random
/// so any invariant violation is exactly replayable from the seed.
struct Lcg(u64);
impl Lcg {
    fn next_u32(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    fn coin(&mut self) -> bool {
        self.next_u32() & 1 == 1
    }
}

/// How a randomized drag sequence terminates.
#[derive(Copy, Clone, Debug)]
enum Terminal {
    Drop,
    Cancel,
}

/// Run ONE randomized live-mouse drag sequence on a fresh runtime and assert
/// the balance invariants throughout + at the terminal. Returns
/// `(enter_count, leave_count)` at the terminal (both must be equal).
fn run_one_sequence(window_seed: u64, moves: &[Point], terminal: Terminal) -> (u32, u32) {
    let enter_count: Rc<Cell<u32>> = Rc::new(Cell::new(0));
    let leave_count: Rc<Cell<u32>> = Rc::new(Cell::new(0));

    let raw = NonZeroU64::new(window_seed).expect("non-zero window id");
    let mut runtime = Runtime::new(WindowId::from_raw(raw));

    let source = DragSourcePane { payload: NoteId(7) };
    let zone = DropZone::new(enter_count.clone(), leave_count.clone());
    let root = SplitStack::new(Box::new(source), Box::new(zone));
    let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
    runtime.set_root(root_id);

    let mut painter = MockPainter::default();
    runtime.tick(&[], VIEWPORT, &mut painter);

    // Begin the drag: MouseDown over the source, then a first MouseMove past
    // the threshold (STILL in the left half) to promote WITHOUT entering.
    runtime.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: PRESS,
            button: MouseButton::Left,
            modifiers: none(),
            click_count: 1,
        }
        .build(),
    );
    runtime.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: LEFT_OUT,
            modifiers: none(),
        }
        .build(),
    );

    // Invariant 1 must hold after every move: leave_count <= enter_count.
    let check_no_double_leave = |where_: &str, e: &Rc<Cell<u32>>, l: &Rc<Cell<u32>>| {
        assert!(
            l.get() <= e.get(),
            "§3.7 balance invariant 1 VIOLATED ({where_}): leave_count ({}) > \
             enter_count ({}) — a leave fired without a matching preceding \
             enter (double-leave / leave-unconditionally bug).",
            l.get(),
            e.get()
        );
    };
    check_no_double_leave("after-promote", &enter_count, &leave_count);

    for (i, &pos) in moves.iter().enumerate() {
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: none(),
            }
            .build(),
        );
        check_no_double_leave(&format!("after-move-{i}"), &enter_count, &leave_count);
    }

    // Terminal.
    match terminal {
        Terminal::Drop => {
            // Drop wherever the last move left the cursor (or LEFT_OUT if empty).
            let final_pos = moves.last().copied().unwrap_or(LEFT_OUT);
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: final_pos,
                    button: MouseButton::Left,
                    modifiers: none(),
                }
                .build(),
            );
        }
        Terminal::Cancel => {
            runtime.dispatch_event(&UiEvent::FocusLost);
        }
    }

    // Invariant 2 at the terminal: enter_count == leave_count (net-zero hover).
    assert_eq!(
        enter_count.get(),
        leave_count.get(),
        "§3.7 balance invariant 2 VIOLATED at terminal {terminal:?}: \
         enter_count ({}) != leave_count ({}) — every on_drag_enter must be \
         paired with exactly one on_drag_leave by the terminal (a drop / cancel \
         that forgets the terminal-leave leaves a STUCK hover-highlight). \
         moves={moves:?}",
        enter_count.get(),
        leave_count.get()
    );
    check_no_double_leave("at-terminal", &enter_count, &leave_count);

    (enter_count.get(), leave_count.get())
}

/// State-machine property sweep: many deterministic randomized in/out walks
/// terminated by drop OR cancel, each asserting the balance invariants.
#[test]
fn drag_hover_enter_leave_balanced_across_random_sequences() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut lcg = Lcg(0x0DD3_BA1A_11CE_5EED);
            // A generous sweep — every case runs a fresh runtime, so this is
            // fast (no real painting) but broad enough to cover 0-cross,
            // 1-cross, no-exit-before-terminal, and multi-ping-pong walks.
            let mut window_seed: u64 = 900_000;
            let mut saw_some_enter = false;
            for _ in 0..400 {
                // Random walk length 1..=8 of in/out points.
                let len = 1 + (lcg.next_u32() % 8) as usize;
                let mut moves = Vec::with_capacity(len);
                for _ in 0..len {
                    // Bias slightly toward crossings so the enter/leave path is
                    // genuinely exercised (coin decides in vs out).
                    moves.push(if lcg.coin() { RIGHT_IN } else { LEFT_OUT });
                }
                let terminal = if lcg.coin() {
                    Terminal::Drop
                } else {
                    Terminal::Cancel
                };
                window_seed += 1;
                let (e, l) = run_one_sequence(window_seed, &moves, terminal);
                debug_assert_eq!(e, l);
                if e > 0 {
                    saw_some_enter = true;
                }
            }
            // Guard against a vacuous pass: the sweep MUST have entered the zone
            // at least once (otherwise the enter/leave path was never exercised
            // and the balance would be trivially 0==0 everywhere).
            assert!(
                saw_some_enter,
                "sweep never entered the DropZone — the enter/leave path was \
                 not exercised, so the balance assertions were vacuous. This is \
                 a test-scaffold bug, not a §3.7 conformance signal."
            );
        });
    });
}

/// Explicit fixed cases pinning the load-bearing corners (not left to chance):
/// enter-then-no-exit-then-DROP (terminal-leave must balance) and
/// enter-then-no-exit-then-CANCEL, plus a never-enter walk (0/0).
#[test]
fn drag_hover_balance_load_bearing_corners() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // (a) Enter the zone, DROP inside — no explicit exit move; the
            //     terminal-leave in the Drop arm must supply the balancing leave.
            let (e, l) = run_one_sequence(950_001, &[RIGHT_IN], Terminal::Drop);
            assert_eq!((e, l), (1, 1), "enter+drop-inside must balance 1==1");

            // (b) Enter the zone, CANCEL inside — the terminal-leave in the
            //     FocusLost cancel arm must supply the balancing leave.
            let (e, l) = run_one_sequence(950_002, &[RIGHT_IN], Terminal::Cancel);
            assert_eq!((e, l), (1, 1), "enter+cancel-inside must balance 1==1");

            // (c) Enter then EXIT then drop — the boundary-exit leave already
            //     balanced; the terminal fires no extra leave.
            let (e, l) = run_one_sequence(950_003, &[RIGHT_IN, LEFT_OUT], Terminal::Drop);
            assert_eq!((e, l), (1, 1), "enter+exit+drop must balance 1==1");

            // (d) Never enter (stay in the left half), drop — 0 enters, 0 leaves.
            let (e, l) = run_one_sequence(950_004, &[LEFT_OUT, LEFT_OUT], Terminal::Drop);
            assert_eq!((e, l), (0, 0), "never-enter walk must be 0==0");

            // (e) Ping-pong: in, out, in, out, in — 3 enters, and a drop-inside
            //     terminal-leave brings leaves to 3 as well.
            let (e, l) = run_one_sequence(
                950_005,
                &[RIGHT_IN, LEFT_OUT, RIGHT_IN, LEFT_OUT, RIGHT_IN],
                Terminal::Drop,
            );
            assert_eq!(
                (e, l),
                (3, 3),
                "3-crossing ping-pong + drop-inside must balance 3==3"
            );
        });
    });
}

// Escape is a runtime drag terminal, ahead of popup/dialog dismissal.
#[derive(Default)]
struct EscapeCounts {
    hold_on_press: Cell<bool>,
    disable_drag: Cell<bool>,
    gesture_active: Cell<bool>,
    gesture_cancels: Cell<usize>,
    release_actions: Cell<usize>,
    snapshots: Cell<usize>,
    starts: Cell<usize>,
    cancels: Cell<usize>,
    enters: Cell<usize>,
    leaves: Cell<usize>,
    drops: Cell<usize>,
    escape_keys: Cell<usize>,
}
struct EscapeProbe(Rc<EscapeCounts>);
impl Renderable for EscapeProbe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EscapeProbe {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn cancel_pointer_gesture(&self) {
        self.0.gesture_active.set(false);
        self.0.gesture_cancels.set(self.0.gesture_cancels.get() + 1);
    }
    fn type_name(&self) -> &'static str {
        "EscapeProbe"
    }
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        match event {
            UiEvent::MouseDown {
                button: MouseButton::Left,
                ..
            } if self.0.hold_on_press.get() => {
                self.0.gesture_active.set(true);
                ctx.hold_cursor_until_release(openapp_geo::CursorIcon::Move);
                return openapp_widget::EventResult::Handled;
            }
            UiEvent::MouseUp {
                button: MouseButton::Left,
                ..
            } if self.0.hold_on_press.get() => {
                if self.0.gesture_active.replace(false) {
                    self.0.release_actions.set(self.0.release_actions.get() + 1);
                }
                return openapp_widget::EventResult::Handled;
            }
            UiEvent::InternalDragStarted { .. } => self.0.starts.set(self.0.starts.get() + 1),
            UiEvent::InternalDragCancelled => self.0.cancels.set(self.0.cancels.get() + 1),
            UiEvent::KeyDown {
                key: openapp_platform::Key::Escape,
                ..
            } => self.0.escape_keys.set(self.0.escape_keys.get() + 1),
            _ => {}
        }
        openapp_widget::EventResult::Ignored
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        {
            let drops = self.0.clone();
            let enters = self.0.clone();
            let leaves = self.0.clone();
            mount.drop_target({
                let handler = Rc::new(move |payload, _| {
                    assert_eq!(payload, NoteId(42));
                    drops.drops.set(drops.drops.get() + 1);
                });
                let accept = Rc::new(
                    |payload: &dyn std::any::Any,
                     _: openapp_geo::space::Point<openapp_geo::space::Local>| {
                        payload.is::<NoteId>()
                    },
                );
                let enter = Rc::new(move |_: &dyn std::any::Any| {
                    enters.enters.set(enters.enters.get() + 1)
                });
                let leave = Rc::new(move || leaves.leaves.set(leaves.leaves.get() + 1));
                openapp_widget::DropDecl::new(move |value: NoteId, pos| handler(value, pos))
                    .resolve(move |value, pos| {
                        accept(value as &dyn std::any::Any, pos)
                            .then_some(openapp_widget::DropPlacement::Accept)
                    })
                    .enter_probe_for_test(move |value| enter(value as &dyn std::any::Any))
                    .leave_probe_for_test(move || leave())
            });
        }
        {
            let counts = self.0.clone();
            let allowed = self.0.clone();
            mount.drag_source(
                openapp_widget::DragSourceDecl::<NoteId>::new(move |_| {
                    counts.snapshots.set(counts.snapshots.get() + 1);
                    NoteId(42)
                })
                .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default)
                .allowed(move || !allowed.disable_drag.get()),
            );
        }
    }
}

fn escape_runtime() -> (Runtime, Rc<EscapeCounts>, WidgetId) {
    let counts = Rc::new(EscapeCounts::default());
    let mut rt = Runtime::new(WindowId::MAIN);
    let (id, _) = rt
        .arena_mut()
        .insert_dyn(Box::new(EscapeProbe(counts.clone())));
    rt.set_root(id);
    rt.tick(
        &[],
        Size {
            width: 400.0,
            height: 400.0,
        },
        &mut MockPainter::default(),
    );
    (rt, counts, id)
}

#[test]
fn escape_cancels_live_drag_balances_hover_and_mouse_up_is_inert() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut rt, c, _) = escape_runtime();
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(40.0, 40.0),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(80.0, 40.0),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!((c.starts.get(), c.enters.get()), (1, 1));
            assert_eq!(
                rt.dispatch_event(&{
                    openapp_platform::input_recipe::KeyDown {
                        key: openapp_platform::Key::Escape,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build()
                }),
                openapp_widget::EventResult::Handled
            );
            assert_eq!(
                (c.cancels.get(), c.leaves.get(), c.escape_keys.get()),
                (1, 1, 0)
            );
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(80.0, 40.0),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: openapp_geo::space::Point::new(80.0, 40.0),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!(
                (
                    c.starts.get(),
                    c.cancels.get(),
                    c.leaves.get(),
                    c.drops.get()
                ),
                (1, 1, 1, 0)
            );
            // A fresh press still creates a working drag/drop; cancellation has
            // not disabled the source or stranded the registry's allowance.
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(40.0, 40.0),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(80.0, 40.0),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: openapp_geo::space::Point::new(80.0, 40.0),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!(
                (
                    c.starts.get(),
                    c.enters.get(),
                    c.leaves.get(),
                    c.drops.get()
                ),
                (2, 2, 2, 1)
            );
        });
    });
}
#[test]
fn escape_cancels_pending_drag_without_snapshot_or_false_started_terminal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut rt, c, _) = escape_runtime();
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(40.0, 40.0),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
            };
            assert_eq!(
                rt.dispatch_event(&{
                    openapp_platform::input_recipe::KeyDown {
                        key: openapp_platform::Key::Escape,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build()
                }),
                openapp_widget::EventResult::Handled
            );
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(80.0, 40.0),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: openapp_geo::space::Point::new(80.0, 40.0),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!(
                (
                    c.snapshots.get(),
                    c.starts.get(),
                    c.cancels.get(),
                    c.enters.get(),
                    c.leaves.get(),
                    c.drops.get()
                ),
                (0, 0, 0, 0, 0, 0)
            );
        });
    });
}
#[test]
fn escape_during_drag_does_not_dismiss_an_unrelated_popup() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut rt, c, _) = escape_runtime();
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(40.0, 40.0),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(80.0, 40.0),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            rt.push_popup(
                openapp_widget::Popup::new(EscapeProbe(Rc::new(EscapeCounts::default()))),
                openapp_widget::OverlayOrigin::Window,
            );
            assert_eq!(rt.popup_stack_depth(), 1);
            rt.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: openapp_platform::Key::Escape,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                rt.popup_stack_depth(),
                1,
                "the first Escape belongs to the drag"
            );
            assert_eq!(c.cancels.get(), 1);
            rt.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: openapp_platform::Key::Escape,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                rt.popup_stack_depth(),
                0,
                "after cancellation Escape resumes normal popup dismissal"
            );
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: openapp_geo::space::Point::new(80.0, 40.0),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!(c.drops.get(), 0);
        });
    });
}
#[test]
fn typed_cancel_and_focus_loss_clear_live_drag_carriers() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for typed in [true, false] {
                let (mut rt, c, _) = escape_runtime();
                {
                    let __w606_input_0 = &mut rt;
                    let rt: &mut Runtime = __w606_input_0;
                    rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: openapp_geo::space::Point::new(40.0, 40.0),
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                };
                {
                    let __w606_input_0 = &mut rt;
                    let rt: &mut Runtime = __w606_input_0;
                    rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: openapp_geo::space::Point::new(80.0, 40.0),
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                if typed {
                    rt.dispatch_drag_event::<NoteId>(openapp_widget::drag::DragEvent::Cancel);
                } else {
                    rt.dispatch_event(&UiEvent::FocusLost);
                }
                assert_eq!((c.cancels.get(), c.leaves.get()), (1, 1));
                {
                    let __w606_input_0 = &mut rt;
                    let rt: &mut Runtime = __w606_input_0;
                    rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: openapp_geo::space::Point::new(80.0, 40.0),
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let __w606_input_0 = &mut rt;
                    let rt: &mut Runtime = __w606_input_0;
                    rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: openapp_geo::space::Point::new(80.0, 40.0),
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                assert_eq!(
                    (
                        c.starts.get(),
                        c.cancels.get(),
                        c.enters.get(),
                        c.leaves.get(),
                        c.drops.get()
                    ),
                    (1, 1, 1, 1, 0)
                );
            }
        });
    });
}
#[test]
fn escape_clears_a_programmatic_typed_payload_and_balances_its_hover() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            use openapp_widget::drag::DragEvent;
            let (mut rt, c, id) = escape_runtime();
            rt.dispatch_drag_event(DragEvent::Start {
                source_id: id,
                payload: NoteId(42),
                cursor: openapp_geo::space::Point::new(40.0, 40.0),
            });
            rt.dispatch_drag_event::<NoteId>(DragEvent::Over {
                cursor: openapp_geo::space::Point::new(80.0, 40.0),
            });
            assert_eq!(c.enters.get(), 1);
            assert_eq!(
                rt.dispatch_event(&{
                    openapp_platform::input_recipe::KeyDown {
                        key: openapp_platform::Key::Escape,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build()
                }),
                openapp_widget::EventResult::Handled
            );
            assert!(!rt.dispatch_drag_event::<NoteId>(DragEvent::Drop {
                cursor: Point::new(80.0, 40.0)
            }));
            assert_eq!((c.leaves.get(), c.drops.get(), c.cancels.get()), (1, 0, 0));
        });
    });
}

#[test]
fn drag_cancellation_retires_the_held_gesture_without_a_release_action() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for active in [false, true] {
                for terminal in ["escape", "typed", "focus"] {
                    let (mut rt, counts, _) = escape_runtime();
                    counts.hold_on_press.set(true);
                    {
                        let __w606_input_0 = &mut rt;
                        let rt: &mut Runtime = __w606_input_0;
                        rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseDown {
                                pos: openapp_geo::space::Point::new(40.0, 40.0),
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                        );
                    };
                    if active {
                        {
                            let __w606_input_0 = &mut rt;
                            let rt: &mut Runtime = __w606_input_0;
                            rt.dispatch_event(
                                &openapp_platform::input_recipe::MouseMove {
                                    pos: openapp_geo::space::Point::new(80.0, 40.0),
                                    modifiers: Modifiers::NONE,
                                }
                                .build(),
                            );
                        };
                    }
                    assert!(counts.gesture_active.get(), "pointer gesture accepted");
                    match terminal {
                        "escape" => {
                            rt.dispatch_event(&{
                                openapp_platform::input_recipe::KeyDown {
                                    key: openapp_platform::Key::Escape,
                                    modifiers: Modifiers::NONE,
                                    repeat: false,
                                }
                                .build()
                            });
                        }
                        "typed" => {
                            rt.dispatch_drag_event::<NoteId>(
                                openapp_widget::drag::DragEvent::Cancel,
                            );
                        }
                        "focus" => {
                            rt.dispatch_event(&UiEvent::FocusLost);
                        }
                        _ => unreachable!(),
                    }
                    assert!(
                        !counts.gesture_active.get(),
                        "{terminal}: held gesture must retire, active={active}"
                    );
                    assert_eq!(
                        counts.gesture_cancels.get(),
                        1,
                        "the owner hook fires exactly once"
                    );
                    {
                        let __w606_input_0 = &mut rt;
                        let rt: &mut Runtime = __w606_input_0;
                        rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos: openapp_geo::space::Point::new(80.0, 40.0),
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                    };
                    {
                        let __w606_input_0 = &mut rt;
                        let rt: &mut Runtime = __w606_input_0;
                        rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseUp {
                                pos: openapp_geo::space::Point::new(80.0, 40.0),
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                    };
                    assert_eq!(
                        counts.release_actions.get(),
                        0,
                        "cancel cannot turn later release into an action"
                    );
                    assert_eq!(counts.drops.get(), 0);
                    assert_eq!(counts.gesture_cancels.get(), 1);
                }
            }
        });
    });
}

#[test]
fn typed_only_cancel_preserves_an_unrelated_held_pointer_gesture() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut rt, counts, source_id) = escape_runtime();
            counts.hold_on_press.set(true);
            counts.disable_drag.set(true);
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(40.0, 40.0),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
            };
            assert!(counts.gesture_active.get());
            rt.dispatch_drag_event(openapp_widget::drag::DragEvent::Start {
                source_id,
                payload: NoteId(42),
                cursor: openapp_geo::space::Point::new(40.0, 40.0),
            });
            rt.dispatch_drag_event::<NoteId>(openapp_widget::drag::DragEvent::Cancel);
            assert!(
                counts.gesture_active.get(),
                "typed drag cancellation does not own the held gesture"
            );
            assert_eq!(counts.gesture_cancels.get(), 0);
            {
                let __w606_input_0 = &mut rt;
                let rt: &mut Runtime = __w606_input_0;
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: openapp_geo::space::Point::new(80.0, 40.0),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!(
                counts.release_actions.get(),
                1,
                "the unrelated gesture can complete normally"
            );
            assert_eq!(counts.drops.get(), 0);
        });
    });
}
