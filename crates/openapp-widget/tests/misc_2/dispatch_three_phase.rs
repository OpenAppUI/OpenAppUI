//! Integration tests for [`openapp_widget::test_support::dispatch`] —
//! three-phase event dispatch (capture → target → bubble) per
//! ARCHITECTURE.md §5.2 and §5.6, owning PLAN §8.2 widget #1
//! (three-phase order) and #2 (`Handled` short-circuit).
//!
//! # Why test-only fixtures?
//!
//! Phase 1's real `Button` widget (P1.10) doesn't exist at this point in
//! the dependency wave; even when it does, its semantics (state machine,
//! `:hover/:active/:focus`, click handlers) are too rich for the
//! capture/target/bubble order assertion. We use minimal `LoggingContainer`
//! and `LoggingButton` fixtures defined in this file: each handler
//! appends its name to a `Cell<Vec<&'static str>>`, and the test asserts
//! the recorded order.
//!
//! Per the P1.5 card AC #21, these fixtures live in `tests/` (not
//! `src/`) so they don't leak into `openapp-widget`'s public API or trip
//! the foreign-type audit.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent};
use openapp_signals::SignalScope;
use openapp_widget::{
    test_support::dispatch, EventCtx, InterceptionStack, PaintCtx, Renderable, Widget, WidgetArena,
};

// ─── singleton worker thread (mirror of P1.3's `tests/maybe_signal.rs`) ─────
//
// `openapp-signals` uses a process-global `OnceLock<ThreadId>` to enforce
// its single-threaded contract (P0.3 pattern). `cargo test` runs tests in
// parallel by default; without serialization the second test's thread
// would fail the debug-assert in `runtime.rs`. Mirror the established
// pattern: route every test that touches `Signal` / `SignalScope` through
// a singleton worker thread.

/// Run `f` on the singleton worker thread and propagate panics back.
use openapp_test_worker::on_main;

/// Shared mutable log of handler invocation order. `Rc<RefCell<Vec<...>>>`
/// because the fixtures are stored as `Box<dyn Widget>` inside the arena
/// and `&self` everywhere — interior mutability is the canonical pattern
/// per ARCH §3.2:191.
type Log = Rc<RefCell<Vec<&'static str>>>;

/// Test-only container that records every `handle()` invocation and
/// returns a configurable [`EventResult`]. Distinct from the real
/// Phase-1 `Container` widget (P1.8) — used only here to exercise the
/// dispatcher's capture/target/bubble ordering.
struct LoggingContainer {
    name: &'static str,
    log: Log,
    /// What this container's handler returns. `Ignored` in the
    /// three-phase-order test (so bubble runs); `Handled` in the
    /// short-circuit test (the middle container claims the event).
    on_event: Cell<EventResult>,
    capture_result: Cell<Option<EventResult>>,
}

impl Renderable for LoggingContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Tests do not invoke paint; body is a no-op stub.
    }
}

impl Widget for LoggingContainer {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn capture(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match self.capture_result.get() {
            Some(result) => {
                self.log.borrow_mut().push(self.name);
                result
            }
            None => EventResult::Ignored,
        }
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.log.borrow_mut().push(self.name);
        self.on_event.get()
    }

    // Default `children` impl is fine — the dispatcher operates on a
    // pre-baked `target_path` slice; it does not enumerate children
    // through this method.
}

/// Test-only "button" that records each invocation, optionally returns
/// `Handled`, and exposes an `activated` flag so the short-circuit test
/// can assert "the target widget never saw the event".
struct LoggingButton {
    name: &'static str,
    log: Log,
    /// What the button's handler returns when it runs.
    on_event: Cell<EventResult>,
    /// Set to `true` the first time `handle()` is called. The
    /// short-circuit test asserts this remains `false` because TARGET
    /// is skipped when CAPTURE returned `Handled`.
    activated: Cell<bool>,
}

impl Renderable for LoggingButton {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for LoggingButton {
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
        self.log.borrow_mut().push(self.name);
        self.activated.set(true);
        self.on_event.get()
    }
}

/// Build a 3-level fixture tree (`outer → inner → button`) populated
/// into a fresh arena, returning the arena, the root-first target path,
/// and a borrow on the shared log so callers can configure each
/// widget's `on_event` and inspect the log afterwards.
struct Fixture {
    arena: WidgetArena,
    path: Vec<WidgetId>,
    log: Log,
    /// Reference to the button widget's `activated` cell — accessed
    /// through the arena via the stored id, but lifted out here for
    /// ergonomic test assertions.
    button_id: WidgetId,
}

fn build_fixture(
    outer_result: EventResult,
    inner_result: EventResult,
    button_result: EventResult,
) -> Fixture {
    let mut arena = WidgetArena::new();
    let log: Log = Rc::new(RefCell::new(Vec::new()));

    let outer = LoggingContainer {
        name: "outer",
        log: log.clone(),
        on_event: Cell::new(outer_result),
        capture_result: Cell::new(None),
    };
    let inner = LoggingContainer {
        name: "inner",
        log: log.clone(),
        on_event: Cell::new(inner_result),
        capture_result: Cell::new(None),
    };
    let button = LoggingButton {
        name: "button",
        log: log.clone(),
        on_event: Cell::new(button_result),
        activated: Cell::new(false),
    };

    let (outer_id, _) = arena.insert(Box::new(outer));
    let (inner_id, _) = arena.insert(Box::new(inner));
    let (button_id, _) = arena.insert(Box::new(button));

    Fixture {
        arena,
        path: vec![outer_id, inner_id, button_id],
        log,
        button_id,
    }
}

/// PLAN §8.2 widget #1 — three-phase capture / target / bubble order.
///
/// Each handler appends its name to a shared log; the order
/// `["outer", "inner", "button", "inner", "outer"]` proves:
///
/// 1. CAPTURE iterates root-first (`outer` then `inner`).
/// 2. TARGET runs once (`button`).
/// 3. BUBBLE iterates leaf-first (`inner` then `outer`).
///
/// The button returns `Ignored` so BUBBLE runs; the dispatcher returns
/// `Ignored` at the end since no handler claimed the event.
#[test]
fn three_phase_capture_target_bubble_order() {
    on_main(|| {
        let fixture = build_fixture(
            EventResult::Ignored, // outer ignores
            EventResult::Ignored, // inner ignores
            EventResult::Ignored, // button ignores → bubble runs
        );

        opt_in_capture(&fixture, EventResult::Ignored, EventResult::Ignored);

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

        let event = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(10.0, 10.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let result = dispatch(&fixture.arena, &fixture.path, &event, &mut ctx);

        let observed = fixture.log.borrow().clone();
        assert_eq!(
            observed,
            vec!["outer", "inner", "button", "inner", "outer"],
            "three-phase order must be capture (root→target's parent), \
             target, bubble (target's parent→root)"
        );
        assert_eq!(
            result,
            EventResult::Ignored,
            "no handler returned Handled; dispatch must return Ignored"
        );
    });
}

/// ARCH §5.6 L1947-1953 — when the TARGET widget returns `Handled`, the
/// BUBBLE phase is skipped entirely.
///
/// The order test above runs with the button `Ignored` so the bubble
/// loop runs unconditionally — it exercises the order invariant but NOT
/// the §5.6 TARGET-short-circuit rule. This case sets the LoggingButton
/// (the TARGET) to `Handled` with outer/inner `Ignored`, so the only
/// way the event is claimed is via the TARGET branch (dispatch.rs:160-
/// 164). The log must be exactly `["outer", "inner", "button"]` — each
/// ancestor runs once (CAPTURE only) and the post-target BUBBLE entries
/// (`"inner"`, `"outer"`) MUST be absent.
///
/// Under the perturbation that deletes the TARGET-block early-return,
/// dispatch falls through into the bubble loop and the log becomes
/// `["outer", "inner", "button", "inner", "outer"]`, flipping the
/// filter-count assertions RED.
#[test]
fn target_handled_skips_bubble() {
    on_main(|| {
        let fixture = build_fixture(
            EventResult::Ignored, // outer ignores → CAPTURE proceeds
            EventResult::Ignored, // inner ignores → CAPTURE proceeds
            EventResult::Handled, // button (TARGET) claims → BUBBLE skipped
        );

        opt_in_capture(&fixture, EventResult::Ignored, EventResult::Ignored);

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

        let event = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(10.0, 10.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let result = dispatch(&fixture.arena, &fixture.path, &event, &mut ctx);

        assert_eq!(
            result,
            EventResult::Handled,
            "the TARGET button returned Handled; dispatch must return Handled"
        );

        let observed = fixture.log.borrow().clone();
        assert_eq!(
            observed,
            vec!["outer", "inner", "button"],
            "TARGET returning Handled MUST skip BUBBLE: log is CAPTURE \
             (outer, inner) + TARGET (button) with NO trailing bubble \
             entries (ARCH §5.6 L1947-1953)"
        );
        // Each ancestor ran exactly ONCE (the capture pass only). If the
        // bubble phase had run, each would appear a second time.
        assert_eq!(
            observed.iter().filter(|n| **n == "inner").count(),
            1,
            "'inner' must run exactly once (CAPTURE only); a second \
             occurrence proves BUBBLE ran despite TARGET claiming the event"
        );
        assert_eq!(
            observed.iter().filter(|n| **n == "outer").count(),
            1,
            "'outer' must run exactly once (CAPTURE only); a second \
             occurrence proves BUBBLE ran despite TARGET claiming the event"
        );
    });
}

/// PLAN §8.2 widget #2 — `EventResult::Handled` during CAPTURE
/// short-circuits TARGET and BUBBLE.
///
/// The middle container's handler returns `Handled` during the CAPTURE
/// phase. Per ARCH §5.2 L1819-1821, "Any ancestor returning
/// `EventResult::Handled` stops propagation" — TARGET and BUBBLE are
/// both skipped. The button's `activated` flag must remain `false`
/// (the load-bearing assertion: the target widget never sees the
/// event).
///
/// NOTE: this case exercises the §5.2 CAPTURE short-circuit
/// (dispatch.rs:147-151), NOT the §5.6 TARGET-Handled-skips-BUBBLE rule
/// (dispatch.rs:160-164) — the TARGET handler is never reached here, so
/// it cannot witness the TARGET-block early-return. The dedicated
/// witness for §5.6 is [`target_handled_skips_bubble`] above. The test
/// is named to scope it honestly to the CAPTURE arm.
#[test]
fn handled_in_capture_short_circuits_target_and_bubble() {
    on_main(|| {
        let fixture = build_fixture(
            EventResult::Ignored, // outer ignores → CAPTURE proceeds to inner
            EventResult::Handled, // inner CLAIMS the event → dispatch ends
            EventResult::Ignored, // button is unreachable; this is unused
        );

        opt_in_capture(&fixture, EventResult::Ignored, EventResult::Handled);

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

        let event = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(10.0, 10.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let result = dispatch(&fixture.arena, &fixture.path, &event, &mut ctx);

        assert_eq!(result, EventResult::Handled, "inner claimed the event");

        let observed = fixture.log.borrow().clone();
        assert_eq!(
            observed,
            vec!["outer", "inner"],
            "CAPTURE stopped at inner; TARGET + BUBBLE were skipped"
        );
        assert!(
            !observed.contains(&"button"),
            "PLAN §8.2 #2: target widget must NEVER see the event"
        );
        // The button's `activated` cell stays `false` by construction:
        // the cell is set inside the same `handle()` that pushes
        // `"button"` to the log. `!observed.contains("button")` is
        // therefore equivalent to `!button.activated.get()`. The
        // `button_id` field is retained on the fixture for downstream
        // assertions in P1.6+ once arena-side downcast lands.
        let _ = fixture.button_id;
    });
}

// U4 dispatch: ordinary handlers get the innermost event first.
#[test]
fn u4_default_target_wins_before_plain_ancestors() {
    on_main(|| {
        let f = build_fixture(
            EventResult::Handled,
            EventResult::Handled,
            EventResult::Handled,
        );
        let scope = SignalScope::new();
        let mut stack = InterceptionStack::new();
        let mut effects = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut stack, &mut effects);
        let event = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(10.0, 10.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        assert_eq!(
            dispatch(&f.arena, &f.path, &event, &mut ctx),
            EventResult::Handled
        );
        assert_eq!(
            *f.log.borrow(),
            vec!["button"],
            "plain ancestor handlers must not pre-empt the target"
        );
    });
}
#[test]
fn u4_default_unhandled_walk_is_target_then_bubble_once() {
    on_main(|| {
        let f = build_fixture(
            EventResult::Ignored,
            EventResult::Ignored,
            EventResult::Ignored,
        );
        let scope = SignalScope::new();
        let mut stack = InterceptionStack::new();
        let mut effects = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut stack, &mut effects);
        let event = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(10.0, 10.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        assert_eq!(
            dispatch(&f.arena, &f.path, &event, &mut ctx),
            EventResult::Ignored
        );
        assert_eq!(
            *f.log.borrow(),
            vec!["button", "inner", "outer"],
            "ordinary handlers run exactly once, innermost first"
        );
    });
}

fn opt_in_capture(f: &Fixture, outer: EventResult, inner: EventResult) {
    for (&id, result) in f.path[..2].iter().zip([outer, inner]) {
        (f.arena.get(id).unwrap() as &dyn std::any::Any)
            .downcast_ref::<LoggingContainer>()
            .unwrap()
            .capture_result
            .set(Some(result));
    }
}

#[test]
fn u4_explicit_capture_includes_keys_and_scroll() {
    on_main(|| {
        let f = build_fixture(
            EventResult::Ignored,
            EventResult::Ignored,
            EventResult::Ignored,
        );
        opt_in_capture(&f, EventResult::Ignored, EventResult::Ignored);
        let scope = SignalScope::new();
        let mut stack = InterceptionStack::new();
        let mut effects = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut stack, &mut effects);
        for event in [
            openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
            UiEvent::Scroll {
                pos: Point::new(10.0, 10.0),
                delta_x: 0.0,
                delta_y: 1.0,
                phase: openapp_platform::ScrollPhase::Moved,
                modifiers: Modifiers::NONE,
            },
        ] {
            f.log.borrow_mut().clear();
            assert_eq!(
                dispatch(&f.arena, &f.path, &event, &mut ctx),
                EventResult::Ignored
            );
            assert_eq!(
                *f.log.borrow(),
                ["outer", "inner", "button", "inner", "outer"]
            );
        }
    });
}
type BubbleLog = Rc<RefCell<Vec<(WidgetId, Option<WidgetId>)>>>;
struct BubbleNode {
    log: BubbleLog,
    nested: Option<Rc<(WidgetArena, Vec<WidgetId>)>>,
    once: Cell<bool>,
}
impl Renderable for BubbleNode {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for BubbleNode {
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
        ctx: &mut EventCtx<'_>,
        _: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        let before = ctx.bubbled_from();
        self.log
            .borrow_mut()
            .push((ctx.widget_id().unwrap(), before));
        if before.is_some() && !self.once.replace(true) {
            if let Some(nested) = &self.nested {
                dispatch(&nested.0, &nested.1, &UiEvent::MouseLeave, ctx);
                assert_eq!(
                    ctx.bubbled_from(),
                    before,
                    "nested dispatch restores the enclosing bubble child"
                );
            }
        }
        EventResult::Ignored
    }
}
#[test]
fn u4_bubbled_from_is_the_direct_child_and_nested_dispatch_restores_it() {
    on_main(|| {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut nested = WidgetArena::new();
        let (nested_root, _) = nested.insert(Box::new(BubbleNode {
            log: log.clone(),
            nested: None,
            once: Cell::new(false),
        }));
        let (nested_leaf, _) = nested.insert(Box::new(BubbleNode {
            log: log.clone(),
            nested: None,
            once: Cell::new(false),
        }));
        let nested = Rc::new((nested, vec![nested_root, nested_leaf]));
        let mut arena = WidgetArena::new();
        let (root, _) = arena.insert(Box::new(BubbleNode {
            log: log.clone(),
            nested: None,
            once: Cell::new(false),
        }));
        let (inner, _) = arena.insert(Box::new(BubbleNode {
            log: log.clone(),
            nested: Some(nested),
            once: Cell::new(false),
        }));
        let (leaf, _) = arena.insert(Box::new(BubbleNode {
            log: log.clone(),
            nested: None,
            once: Cell::new(false),
        }));
        let scope = SignalScope::new();
        let mut stack = InterceptionStack::new();
        let mut effects = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut stack, &mut effects);
        dispatch(&arena, &[root, inner, leaf], &UiEvent::MouseLeave, &mut ctx);
        assert_eq!(
            *log.borrow(),
            [
                (leaf, None),
                (inner, Some(leaf)),
                (nested_leaf, None),
                (nested_root, Some(nested_leaf)),
                (root, Some(inner))
            ]
        );
        assert_eq!(
            ctx.bubbled_from(),
            None,
            "no recipient metadata leaks outside dispatch"
        );
    });
}
