//! SHIPPED-CONFORMANCE GREEN witness — Phase 4.11 (architectural_debt.md
//! Entry 13, now CLOSED) seam gate.
//! SEAM-GATE #2: Interception §5.5 — `dispatch::dispatch` consults the
//! per-window InterceptionStack before the three-phase walk and routes a
//! matching event to the registered interceptor widget FIRST (ARCH §5.5 /
//! INV14).
//!
//! GREEN on `main` since the **Phase 4.11 card P4.11.13b — wire
//! `dispatch::dispatch` to consult the InterceptionStack before the
//! three-phase walk** landed: the consultation branch lives at
//! `crates/openapp-widget/src/dispatch.rs:172` (immediately after the parent
//! `event::dispatch` span opens, after the `target_path.split_last()` guard
//! at `:129`, and BEFORE the CAPTURE-phase loop at `:208`). It walks
//! `ctx.interception` top-of-stack-first (`entries_top_first()`), tests each
//! entry's `EventFilter` against the incoming `UiEvent` (`EventFilter::matches`),
//! and on a match routes the event to the registered widget via the existing
//! `invoke_handle` primitive FIRST. The runtime-owned early-return ladder
//! still runs earlier (it lives in `dispatch_event_inner`, pre-`dispatch`),
//! so framework chrome retains top precedence — ladder → user
//! interceptors → three-phase. See Registry / INDEX below.
//!
//! # The seam
//!
//! ARCHITECTURE.md §5.5 (INV14) specifies that, before the normal
//! three-phase (capture / target / bubble) dispatch, the runtime consults
//! the per-window [`InterceptionStack`] top-of-stack-first. If an active
//! interceptor's [`EventFilter`] matches the incoming event, the event is
//! routed to the registered widget FIRST — that widget gets first crack,
//! ahead of the spatial target path. This is how modal dialogs and popups
//! capture events globally.
//!
//! # Production reality at HEAD (the shipped mechanism this gate pins)
//!
//!   - The type ships its push/pop lifecycle
//!     (`crates/openapp-widget/src/interception.rs`), `EventCtx` carries a
//!     live `&mut InterceptionStack`
//!     (`crates/openapp-widget/src/event.rs`), and
//!     `EventCtx::push_interceptor` / `Runtime::register_interceptor` record
//!     entries.
//!   - `dispatch::dispatch`
//!     (`crates/openapp-widget/src/dispatch.rs:119`) walks from the
//!     `split_last()` guard (`dispatch.rs:129`) into the INTERCEPTION CONSULT
//!     (`dispatch.rs:172`) — reading `ctx.interception` via
//!     `entries_top_first()` and routing a filter-matching event to
//!     `entry.widget` — BEFORE the CAPTURE phase (`dispatch.rs:208`).
//!   - The `Entry { widget, filter }` fields are LIVE
//!     (`interception.rs`), read by the consult; `push_interceptor` /
//!     `register_interceptor` are the production registration doors.
//!
//! # Why this test COMPILES and PASSES today
//!
//! Every symbol the test drives exists and is public:
//! - the driving API: `openapp_widget::test_support::dispatch` (the public
//!   shim over the crate-internal `crate::dispatch::dispatch`, the SINGLE
//!   chokepoint card P4.11.13b wired) + `EventCtx::new` +
//!   `InterceptionStack::push` + `EventFilter::All`,
//! - the band-aid-immune observable sink: the registered interceptor
//!   widget's real `Widget::handle` body, which records its name into
//!   a shared ordered invocation log.
//!
//! With the consult wired, the interceptor whose `EventFilter::All` matches
//! the dispatched `MouseDown` runs FIRST — the log's first entry is
//! `"interceptor"`, ahead of the spatial path `outer → inner → button`.
//!
//! # Why this test is band-aid-immune (the assertion is the REAL effect)
//!
//! The assertion is the GENUINE spec-mandated downstream effect — the
//! ordered handler-execution log — NOT a return value / trace / NextWake
//! proxy. The observable is the REAL ordered sequence of `handle()` bodies
//! that actually ran, so the interceptor's name appears FIRST only if it
//! genuinely received the event before the spatial path. If the consult
//! REGRESSED (was removed from `dispatch::dispatch`), the interceptor would
//! never run, the log would become `["outer", "inner", "button", ...]`, and
//! the `log[0] == "interceptor"` assertion would flip this witness back to
//! RED — exactly the tripwire this gate is here to provide.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `dispatch.rs:172` consultation branch (alone) MUST flip
//! this witness back to RED with the `["outer", "inner", "button", ...]`
//! log — the revert-replay arm that proves the wiring, not an unrelated
//! change, is what keeps it GREEN.
//!
//! # DO NOT delete or `#[ignore]` this test.
//!
//! It is the dispatch-level ordering ship-gate for ARCH §5.5 / INV14
//! ("InterceptionStack + EventFilter consulted before three-phase"). A GREEN
//! bar here is the signal the consult is wired; a RED bar would signal a
//! regression. Removing or ignoring it would erase the only enforcement that
//! the interception stack is actually consulted at the dispatch chokepoint.
//!
//! # Registry
//!
//! Phase 4.11 plan: `docs/build/phase4.11/INDEX.md` (Entry 13 — Interception
//! §5.5 live-mechanism migration; cards P4.11.13a–13d). This is one of the
//! three witnesses that collectively make INV14 a tested invariant
//! (dispatch-level ordering here; runtime-level ordering + filter
//! discrimination in the sibling `seam_p4_11_red_*` witnesses).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent};
use openapp_signals::SignalScope;
use openapp_widget::{
    test_support::dispatch, EventCtx, EventFilter, InterceptionStack, PaintCtx, Renderable, Widget,
    WidgetArena,
};

// ─── singleton worker thread (mirror of tests/dispatch_three_phase.rs) ──────
//
// `openapp-signals` enforces a single-threaded contract via a
// process-global `OnceLock<ThreadId>`. `cargo test` runs tests in parallel
// by default; route every signal-touching body through one worker thread
// so the debug-assert in `runtime.rs` does not trip. This mirrors the
// established harness verbatim.

/// Run `f` on the singleton worker thread and propagate panics back.
use openapp_test_worker::on_main;

/// Shared mutable log of handler invocation order. Interior mutability via
/// `Rc<RefCell<..>>` because fixtures are `Box<dyn Widget>` + `&self`
/// everywhere (ARCH §3.2:191).
type Log = Rc<RefCell<Vec<&'static str>>>;

/// Test-only widget that records every `handle()` invocation and returns a
/// configurable [`EventResult`]. Used both as the spatial-path widgets and
/// as the interceptor target. Mirrors `LoggingContainer` in
/// `tests/dispatch_three_phase.rs`.
struct LoggingWidget {
    name: &'static str,
    log: Log,
    on_event: Cell<EventResult>,
}

impl Renderable for LoggingWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for LoggingWidget {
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
        self.on_event.get()
    }
}

/// SEAM-GATE #2 — ARCH §5.5 / INV14: a pushed interceptor whose
/// [`EventFilter`] matches the incoming event MUST receive the event
/// before the three-phase walk over the spatial target path.
///
/// ## Canonical scenario (drives real public APIs)
///
/// 1. Build an arena with the spatial target path `[outer, inner, button]`
///    (the same shape the three-phase harness uses), PLUS a separate
///    `interceptor` widget that is NOT on the target path (it stands in
///    for a modal/popup that captures events globally).
/// 2. Push an interceptor registering the `interceptor` widget with
///    `EventFilter::All` onto the [`InterceptionStack`] the [`EventCtx`]
///    carries — exactly the stack the dispatcher is specified to consult.
/// 3. Dispatch a `MouseDown` (matches `EventFilter::All`) along the
///    spatial path.
///
/// ## Canonical assertion (the wired behavior)
///
/// The `interceptor` widget got FIRST crack: the first entry in the
/// invocation log is `"interceptor"`, recorded before any of
/// `outer` / `inner` / `button`.
///
/// ## GREEN today — shipped conformance (Phase 4.11 Entry 13, CLOSED)
///
/// `dispatch::dispatch` consults `ctx.interception` before the three-phase
/// walk (the consultation branch wired by card P4.11.13b at
/// `dispatch.rs:172`: walk the stack top-first via `entries_top_first()`,
/// match the `EventFilter`, route to the registered widget). So the
/// interceptor runs FIRST: the log's first entry is `"interceptor"`, ahead
/// of `outer → inner → button`, and the assertion `log[0] == "interceptor"`
/// PASSES. It stays un-`#[ignore]`'d as a regression tripwire — if the
/// consult were removed the log would revert to
/// `["outer", "inner", "button", ...]` and this gate would flip RED. See the
/// file header banner and `docs/build/phase4.11/INDEX.md`.
#[test]
fn interceptor_gets_first_crack_before_three_phase_walk() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let log: Log = Rc::new(RefCell::new(Vec::new()));

        // The interceptor's registered widget. Returns `Handled` because a
        // global interceptor that matches typically consumes the event
        // (modal capture), but the load-bearing assertion below only cares
        // that it ran FIRST — not its return value.
        let interceptor = LoggingWidget {
            name: "interceptor",
            log: log.clone(),
            on_event: Cell::new(EventResult::Handled),
        };
        let outer = LoggingWidget {
            name: "outer",
            log: log.clone(),
            on_event: Cell::new(EventResult::Ignored),
        };
        let inner = LoggingWidget {
            name: "inner",
            log: log.clone(),
            on_event: Cell::new(EventResult::Ignored),
        };
        let button = LoggingWidget {
            name: "button",
            log: log.clone(),
            on_event: Cell::new(EventResult::Ignored),
        };

        let (interceptor_id, _) = arena.insert(Box::new(interceptor));
        let (outer_id, _) = arena.insert(Box::new(outer));
        let (inner_id, _) = arena.insert(Box::new(inner));
        let (button_id, _) = arena.insert(Box::new(button));

        // The spatial target path the runtime would compute from hit-test:
        // root-first `[outer, inner, button]`. The interceptor is
        // deliberately NOT on this path — it can only be reached via the
        // interception-stack consultation the migration must wire.
        let target_path: Vec<WidgetId> = vec![outer_id, inner_id, button_id];

        let scope = SignalScope::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();

        // Register the interceptor on the stack the EventCtx carries —
        // exactly the `&mut InterceptionStack` the dispatcher is specified
        // (§5.5) to consult before the three-phase walk. `EventFilter::All`
        // matches every event, including the `MouseDown` dispatched below.
        let mut interception = InterceptionStack::new();
        let _handle = interception.push(interceptor_id, EventFilter::All);
        assert_eq!(
            interception.len(),
            1,
            "precondition: exactly one interceptor is active on the stack"
        );

        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

        let event = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(10.0, 10.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let _result = dispatch(&arena, &target_path, &event, &mut ctx);

        let observed = log.borrow().clone();

        // CANONICAL ASSERTION (ARCH §5.5 / INV14): the interceptor's
        // registered widget received the event BEFORE the spatial target
        // path. It must appear in the log, and it must be FIRST.
        assert!(
            observed.contains(&"interceptor"),
            "ARCH §5.5/INV14: a matching interceptor on the InterceptionStack \
             MUST receive the event, but the interceptor widget was never \
             invoked — the dispatcher walked the three-phase ladder without \
             consulting ctx.interception. Observed log: {observed:?}"
        );
        assert_eq!(
            observed.first().copied(),
            Some("interceptor"),
            "ARCH §5.5/INV14: the interceptor must get FIRST crack — ahead of \
             the spatial target path (outer → inner → button). The first \
             handler invoked was {:?}, not \"interceptor\". The live path is \
             still the hardcoded three-phase walk; the InterceptionStack \
             consultation branch is unwired. Observed log: {observed:?}",
            observed.first().copied()
        );

        // Pin the spatial-path ids so the fixture intent is unambiguous and
        // the ids are not flagged as unused if the path construction is
        // ever refactored.
        let _ = (button_id, &target_path);
    });
}
