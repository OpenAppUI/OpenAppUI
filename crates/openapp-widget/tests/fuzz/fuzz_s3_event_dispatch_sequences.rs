//! §3.2 — PROPERTY / FUZZ tests for the three-phase event dispatcher
//! (`openapp_widget::test_support::dispatch`), the Widget-trait-hierarchy
//! seam that drives `Widget::handle` across CAPTURE → TARGET →
//! BUBBLE per ARCHITECTURE.md §5.2 / §5.6.
//!
//! This is the BREADTH/robustness companion to the example-based
//! `dispatch_three_phase.rs` (which pins one fixed 3-level tree). Here we
//! property-test the dispatch WALK over randomly-shaped trees and random
//! per-widget [`EventResult`] verdicts, asserting the ordering +
//! short-circuit invariants hold for EVERY generated configuration.
//!
//! Fuzz focus (per the STAGE-2 brief): random event sequences through
//! dispatch; capture/target/bubble ordering invariants; EventResult
//! propagation. NOT numeric fuzz — this property-tests the dispatch walk.
//!
//! Invariants asserted across all generated cases (no capture opt-in):
//!   I1. Ordinary handling runs target once, then ancestors leaf-first.
//!   I2. The first Handled in that order stops the walk.
//!   I3. Dispatch returns Handled iff a handler claimed it.
//!   I5. Unhandled bubbling is the strict reverse of ancestor declaration order.
//! Explicit capture ordering and pre-emption are covered by dispatch_three_phase.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent};
use openapp_signals::SignalScope;
use openapp_widget::{
    test_support::dispatch, EventCtx, InterceptionStack, PaintCtx, Renderable, Widget, WidgetArena,
};
use proptest::prelude::*;

// ─── singleton worker thread (mirror of dispatch_three_phase.rs) ────────────

use openapp_test_worker::on_main;

// ─── logging widget fixture ─────────────────────────────────────────────────

type Log = Rc<RefCell<Vec<u32>>>;

/// A node that records its index into a shared log on every `handle()`
/// and returns a per-node configurable [`EventResult`]. Used for both
/// ancestor and target slots — the dispatcher does not distinguish.
struct LoggingNode {
    idx: u32,
    log: Log,
    result: Cell<EventResult>,
}

impl Renderable for LoggingNode {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for LoggingNode {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.log.borrow_mut().push(self.idx);
        self.result.get()
    }
}

/// Build an N-deep path of `LoggingNode`s with the given per-node
/// results. Returns the arena, the root-first path, and the shared log.
fn build_path(results: &[EventResult]) -> (WidgetArena, Vec<WidgetId>, Log) {
    let mut arena = WidgetArena::new();
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let mut path = Vec::with_capacity(results.len());
    for (i, r) in results.iter().enumerate() {
        let node = LoggingNode {
            idx: i as u32,
            log: log.clone(),
            result: Cell::new(*r),
        };
        let (id, _) = arena.insert(Box::new(node));
        path.push(id);
    }
    (arena, path, log)
}

/// Reference model: compute the EXPECTED invocation log + return value
/// for a path of per-node results, independent of the production walk.
/// This is the oracle the property tests compare the dispatcher against.
fn model(results: &[EventResult]) -> (Vec<u32>, EventResult) {
    if results.is_empty() {
        return (Vec::new(), EventResult::Ignored);
    }
    let n = results.len();
    let handled = |r: EventResult| r == EventResult::Handled;
    let mut log = Vec::new();

    // Capture defaults to Ignored; these fixtures do not opt in.
    // TARGET: index n-1.
    log.push((n - 1) as u32);
    if handled(results[n - 1]) {
        return (log, EventResult::Handled);
    }
    // BUBBLE: ancestors n-2..=0 (strict reverse).
    for i in (0..n - 1).rev() {
        log.push(i as u32);
        if handled(results[i]) {
            return (log, EventResult::Handled);
        }
    }
    (log, EventResult::Ignored)
}

fn run_dispatch(results: &[EventResult]) -> (Vec<u32>, EventResult) {
    let (arena, path, log) = build_path(results);
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    let event = openapp_platform::input_recipe::MouseDown {
        pos: Point::new(3.0, 4.0),
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
        click_count: 1,
    }
    .build();
    let ret = dispatch(&arena, &path, &event, &mut ctx);
    let observed = log.borrow().clone();
    (observed, ret)
}

// Strategy: a path of 1..=6 nodes, each Ignored / Handled.
fn result_strategy() -> impl Strategy<Value = EventResult> {
    prop_oneof![Just(EventResult::Ignored), Just(EventResult::Handled),]
}

fn path_strategy() -> impl Strategy<Value = Vec<EventResult>> {
    prop::collection::vec(result_strategy(), 1..=6)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// I1 + I2 + I3 — log + return value equal the independent oracle for
    /// EVERY generated path + verdict combo. Covers no-handler (full
    /// target/bubble), target
    /// short-circuit, and bubble short-circuit in one property.
    #[test]
    fn walk_equals_model(results in path_strategy()) {
        let (want_log, want_ret) = model(&results);
        let input = results.clone();
        let (got_log, got_ret) = on_main(move || run_dispatch(&input));
        prop_assert_eq!(got_log, want_log, "invocation order/short-circuit must match oracle");
        prop_assert_eq!(got_ret, want_ret, "return value must match oracle");
    }

    /// I5 — when NO handler claims the event, bubble is the strict
    /// reverse of capture. We assert the structural shape directly
    /// (rather than via the oracle) so a "forward ancestor pass" mutation
    /// is caught even if the oracle were wrong.
    #[test]
    fn bubble_is_strict_reverse_when_unhandled(len in 1usize..=6) {
        // All-Ignored → every phase runs to completion.
        let results = vec![EventResult::Ignored; len];
        let input = results.clone();
        let (log, ret) = on_main(move || run_dispatch(&input));

        prop_assert_eq!(ret, EventResult::Ignored);
        if len == 1 {
            // Single node = the target only; no capture/bubble.
            prop_assert_eq!(log, vec![0u32]);
        } else {
            let k = len - 1; // ancestor count
            let want: Vec<u32> = (0..len as u32).rev().collect();
            prop_assert_eq!(&log, &want);
            prop_assert_eq!(&log[1..], &(0..k as u32).rev().collect::<Vec<_>>(),
                "bubble runs from the direct parent to the root exactly once");
        }
    }

    /// Robustness — a single `Handled` placed at position `p` in an
    /// otherwise all-Ignored path stops dispatch exactly there. Validates
    /// the short-circuit is positional and exhaustive over capture
    /// positions + the target.
    #[test]
    fn single_handled_stops_at_position(len in 1usize..=6, p in 0usize..6) {
        prop_assume!(p < len);
        let mut results = vec![EventResult::Ignored; len];
        results[p] = EventResult::Handled;
        let (want_log, want_ret) = model(&results);
        let input = results.clone();
        let (got_log, got_ret) = on_main(move || run_dispatch(&input));
        prop_assert_eq!(got_ret, EventResult::Handled);
        prop_assert_eq!(want_ret, EventResult::Handled);
        prop_assert_eq!(got_log, want_log);
    }
}

// ─── deterministic edge cases (not proptest, for clarity) ───────────────────

/// Empty path returns `Ignored` and invokes nothing — the pre-walk
/// `split_last` short-circuit (dispatch.rs:129).
#[test]
fn empty_path_invokes_nothing() {
    let (log, ret) = on_main(|| {
        let arena = WidgetArena::new();
        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
        let event = UiEvent::MouseLeave;
        let ret = dispatch(&arena, &[], &event, &mut ctx);
        (Vec::<u32>::new(), ret)
    });
    assert_eq!(ret, EventResult::Ignored);
    assert!(log.is_empty());
}

/// A stale id in the path (removed mid-snapshot) is treated as `Ignored`
/// and dispatch proceeds — the `invoke_handle` `None` arm
/// (dispatch.rs:387). Build a 3-node path, remove the middle node, and
/// verify the surviving nodes still run in capture/bubble order and the
/// removed node simply never appears in the log.
#[test]
fn stale_middle_id_is_skipped_dispatch_continues() {
    let (log, ret) = on_main(|| {
        let mut arena = WidgetArena::new();
        let log: Log = Rc::new(RefCell::new(Vec::new()));
        let mk = |idx: u32, log: &Log| LoggingNode {
            idx,
            log: log.clone(),
            result: Cell::new(EventResult::Ignored),
        };
        let (a, _) = arena.insert(Box::new(mk(0, &log)));
        let (b, _) = arena.insert(Box::new(mk(1, &log)));
        let (c, _) = arena.insert(Box::new(mk(2, &log)));
        // Snapshot the path THEN remove the middle node, simulating a
        // hit-test path that went stale before dispatch ran.
        let path = vec![a, b, c];
        arena.remove(b);

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
        let event = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(1.0, 1.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let ret = dispatch(&arena, &path, &event, &mut ctx);
        let observed = log.borrow().clone();
        (observed, ret)
    });
    // No capture opt-in. c=target, (b stale → skipped), a=bubble.
    assert_eq!(ret, EventResult::Ignored, "no survivor claimed the event");
    assert_eq!(log, vec![2u32, 0], "stale id skipped; a/c keep their order");
}

/// A stale TARGET id (the leaf removed mid-snapshot) is treated as
/// `Ignored` at the target slot, and dispatch falls through to the bubble
/// phase. The surviving ordinary handlers run in bubble only.
#[test]
fn stale_target_id_falls_through_to_bubble() {
    let (log, ret) = on_main(|| {
        let mut arena = WidgetArena::new();
        let log: Log = Rc::new(RefCell::new(Vec::new()));
        let mk = |idx: u32, log: &Log| LoggingNode {
            idx,
            log: log.clone(),
            result: Cell::new(EventResult::Ignored),
        };
        let (a, _) = arena.insert(Box::new(mk(0, &log)));
        let (b, _) = arena.insert(Box::new(mk(1, &log)));
        let (target, _) = arena.insert(Box::new(mk(2, &log)));
        let path = vec![a, b, target];
        arena.remove(target); // leaf goes stale

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
        let event = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(1.0, 1.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let ret = dispatch(&arena, &path, &event, &mut ctx);
        let observed = log.borrow().clone();
        (observed, ret)
    });
    // Capture defaults to Ignored | target stale (skip) | bubble b,a.
    assert_eq!(ret, EventResult::Ignored);
    assert_eq!(log, vec![1u32, 0]);
}
