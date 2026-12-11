//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 4.11 / Entry 13 (Interception §5.5 dead scaffold)
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until Phase 4.11 card 13b** (card:
//! `docs/build/phase4.11/p4-11-13b-wire-interception-consultation.md`).
//!
//! This is an AP#15 behavioral RED witness. It drives the **production**
//! event-dispatch path (`Runtime::dispatch_event` over a real `Runtime` +
//! arena + focus) and asserts the **genuine spec-mandated downstream effect**
//! via a band-aid-immune observable: an **ordered invocation log** (a shared
//! `Rc<RefCell<Vec<&str>>>` mutated from inside each widget's real
//! `Widget::handle`). The assertion is "the registered interceptor's
//! handler ran, and ran FIRST — before the focused widget's handler". This is
//! NOT a return-value / trace / NextWake proxy: the log records the actual
//! handler-execution order, which only a genuine "consult the InterceptionStack
//! before the three-phase walk" wiring can satisfy.
//!
//! It is **un-`#[ignore]`'d** and **MUST COMPILE** today — every symbol it
//! drives (`Runtime::dispatch_event`, `EventCtx::push_interceptor`,
//! `EventFilter`, `InterceptorHandle`) is shipping public API; only the WIRING
//! between `EventCtx::push_interceptor` (which records the entry) and
//! `dispatch::dispatch` (which never reads `ctx.interception`) is absent. So
//! this is a runtime assertion failure, not a build/setup error.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Spec mandate (ARCH §5.5 / INV14)
//!
//! `docs/ARCHITECTURE.md` §5.5 (lines 1924-1951) — Event Interception:
//!
//! > Some widgets (modal dialogs, popups) need to intercept events globally.
//! > The runtime maintains an **interception stack** … Events match the
//! > filter run through this widget BEFORE normal dispatch.
//!
//! INV14 (per `docs/build/TEST_CONFORMANCE_AUDIT.md:360`): "**Interception**
//! (§5.5/INV14): `InterceptionStack` + `EventFilter` consulted BEFORE
//! three-phase." A pushed interceptor whose `EventFilter` matches the incoming
//! event MUST receive that event before the spatial / focused three-phase
//! walk — that widget gets FIRST crack. This is how a third-party widget (a
//! rich-text editor's global key-router, a spreadsheet's cell-edit overlay)
//! registers a global pre-dispatch interceptor as a first-class citizen.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## On-disk gap (evidence re-derived on THIS tree, HEAD c009a61)
//!
//! * `crates/openapp-widget/src/event.rs:283-289` — `EventCtx::push_interceptor`
//!   records an entry onto `self.interception` (the live per-window
//!   `InterceptionStack`), returning an `InterceptorHandle`. The push works;
//!   nothing consults the result.
//! * `crates/openapp-widget/src/dispatch.rs:118-188` — `dispatch::dispatch`
//!   walks straight into the CAPTURE phase (`for &ancestor_id in
//!   ancestors.iter()` at line 151) WITHOUT ever reading `ctx.interception`.
//!   There is no "consult the interception stack top-of-stack-first, match the
//!   filter, route to the registered widget" branch before the capture loop.
//! * `crates/openapp-widget/src/runtime.rs:4148-4154` —
//!   `Runtime::dispatch_event_inner` builds the `EventCtx` with
//!   `&mut self.interception` and calls `dispatch::dispatch`, but because the
//!   dispatcher never reads the stack, the registered interceptor is inert.
//! * `crates/openapp-widget/src/interception.rs:71-79` — `Entry { handle,
//!   _widget, _filter }`: the `_widget` and `_filter` fields are
//!   deliberately underscore-prefixed (dead) — nothing reads them.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Why RED today
//!
//! On the FIRST dispatch a focused "registrar" widget calls
//! `ctx.push_interceptor(interceptor_handle, EventFilter::All)` — this records
//! the interceptor on the runtime's `InterceptionStack` (which persists across
//! dispatches, being a `Runtime` field). On the SECOND dispatch the spec
//! mandates the interceptor get first crack. But `dispatch::dispatch` never
//! consults the stack, so the interceptor's `handle` is NEVER invoked and the
//! log's first (and only) entry for dispatch #2 is `"focused"`, not
//! `"interceptor"`. The assertions FAIL.
//!
//! When card 13b wires the consultation branch (consult `ctx.interception`
//! top-of-stack-first in `dispatch::dispatch` before the capture loop, match
//! each `Entry`'s filter via `EventFilter::matches`, and route to the
//! registered widget via the arena), the interceptor runs first and this
//! witness turns GREEN.
//!
//! ## Band-aid immunity
//!
//! The observable is the REAL handler-execution order, not a return value. A
//! band-aid that (e.g.) makes `dispatch_event` return `Handled` when the stack
//! is non-empty would NOT add `"interceptor"` to the log — only genuinely
//! invoking the registered widget's `Widget::handle` through the arena
//! does. Mutating the planned consultation back to a no-op re-reds this test.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## AP#18 revert-replay note
//!
//! Under AP#18 revert-replay (revert the card-13b consultation wiring, re-run
//! this witness): this test MUST return to RED with the failure "the
//! interceptor's handler never ran" / "log[0] != interceptor". If it stays
//! GREEN after the revert, the green was a band-aid (e.g. a return-value
//! short-circuit) and the wiring is non-canonical — investigate before
//! shipping.
//!
//! **DO NOT delete or `#[ignore]` this test** to make CI green. It is a
//! ship-gate for Entry 13 / card 13b. Registry pointer:
//! `docs/build/phase4.11/INDEX.md` (Entry 13 row).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_widget::{
    EventCtx, EventFilter, InterceptorHandle, PaintCtx, Renderable, Runtime, Widget, WidgetHandle,
};

// ─── singleton worker thread (signal-runtime thread-affinity) ───────────────

use openapp_test_worker::on_main;

type Log = Rc<RefCell<Vec<&'static str>>>;

/// A test "third-party" interceptor widget. Stands in for a rich-text editor's
/// global key-router or a spreadsheet cell-edit overlay that registers a
/// global pre-dispatch interceptor. Records `"interceptor"` into the shared
/// log and consumes the event (a global interceptor that matches typically
/// claims the event).
struct InterceptorWidget {
    log: Log,
}

impl Renderable for InterceptorWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InterceptorWidget {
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
        self.log.borrow_mut().push("interceptor");
        EventResult::Handled
    }
}

/// The focused widget. On its FIRST `handle` invocation it registers the
/// interceptor onto the runtime's live `InterceptionStack` via the shipping
/// public `EventCtx::push_interceptor` API, then records `"focused"`. On
/// subsequent dispatches it just records `"focused"`.
struct FocusedRegistrarWidget {
    log: Log,
    /// WidgetId (as a WidgetHandle) of the interceptor widget to register.
    interceptor: WidgetHandle<dyn Widget>,
    /// Set once the interceptor has been registered, so the registrar only
    /// pushes one interceptor.
    registered: Cell<bool>,
    /// Records the handle returned by `push_interceptor` for documentation /
    /// future pop, so the type is exercised (band-aid-immune: the handle is a
    /// real `InterceptorHandle`, not a sentinel).
    handle: RefCell<Option<InterceptorHandle>>,
}

impl Renderable for FocusedRegistrarWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FocusedRegistrarWidget {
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
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if !self.registered.get() {
            // SHIPPING public API: record an interceptor on the runtime's
            // per-window InterceptionStack. This is the ONLY production-
            // reachable door onto the stack today (no runtime-level register
            // API exists yet — see card 13b's planned addition). Drives the
            // real `EventCtx::push_interceptor` → `InterceptionStack::push`.
            let h = ctx.push_interceptor(self.interceptor, EventFilter::All);
            *self.handle.borrow_mut() = Some(h);
            self.registered.set(true);
        }
        self.log.borrow_mut().push("focused");
        // Ignored so the event is not consumed by the focused widget on the
        // registration dispatch (irrelevant to the assertion, which is about
        // dispatch #2's ORDERING).
        EventResult::Ignored
    }
}

/// **Entry 13 / ARCH §5.5 / INV14 — end-to-end runtime witness.**
///
/// A third-party interceptor widget, registered via the shipping
/// `EventCtx::push_interceptor` surface, MUST get first crack at a matching
/// event through the REAL `Runtime::dispatch_event` — ahead of the focused
/// widget — once the InterceptionStack consultation is wired (card 13b).
#[test]
fn registered_interceptor_gets_first_crack_through_runtime_dispatch() {
    on_main(|| {
        let log: Log = Rc::new(RefCell::new(Vec::new()));

        let mut runtime = Runtime::new(WindowId::MAIN);

        // Insert the interceptor widget (NOT focused, NOT on the focused
        // target path — reachable only via interception-stack consultation).
        let (interceptor_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(InterceptorWidget { log: log.clone() }));
        let interceptor_handle = WidgetHandle::<dyn Widget>::from_id(interceptor_id);

        // Insert the focused registrar widget and make it the root + focused
        // widget so non-spatial (keyboard) events route to it via the
        // focused-widget target path in `Runtime::dispatch_event`.
        let (focused_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(FocusedRegistrarWidget {
                log: log.clone(),
                interceptor: interceptor_handle,
                registered: Cell::new(false),
                handle: RefCell::new(None),
            }));
        runtime.set_root(focused_id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(focused_id));

        // A keyboard event that is non-spatial → routes to the focused widget.
        let key_event = || {
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("a".to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        };

        // ── Dispatch #1: registration pass. The focused registrar's `handle`
        // runs and registers the interceptor on the runtime's stack. The
        // interceptor is NOT yet expected to run on this pass (it was pushed
        // DURING this dispatch).
        let _ = runtime.dispatch_event(&key_event());

        // Precondition: dispatch #1 reached the focused widget (sanity — the
        // focused-widget target path is wired and unrelated to Entry 13).
        assert!(
            log.borrow().contains(&"focused"),
            "precondition: dispatch #1 must reach the focused registrar widget \
             so the interceptor gets registered. Observed log: {:?}",
            log.borrow()
        );

        // Clear the log so dispatch #2's ordering is unambiguous.
        log.borrow_mut().clear();

        // ── Dispatch #2: the interceptor is now active on the stack. ARCH
        // §5.5/INV14 mandates it get FIRST crack — before the focused widget.
        let _ = runtime.dispatch_event(&key_event());

        let observed = log.borrow().clone();

        // CANONICAL ASSERTION 1 (ARCH §5.5/INV14): the registered interceptor's
        // `Widget::handle` was actually invoked through the real runtime
        // dispatch. Band-aid-immune: only genuine arena-routing to the
        // registered widget adds "interceptor" to the log.
        assert!(
            observed.contains(&"interceptor"),
            "ARCH §5.5/INV14: a matching interceptor registered via \
             EventCtx::push_interceptor MUST receive the event through \
             Runtime::dispatch_event — but the interceptor widget's handle was \
             never invoked. dispatch::dispatch walked the three-phase ladder \
             without consulting ctx.interception (dispatch.rs:118-188). \
             Observed log on dispatch #2: {observed:?}"
        );

        // CANONICAL ASSERTION 2 (ARCH §5.5/INV14): it ran FIRST — ahead of the
        // focused widget. This is the ordering contract that makes the
        // interceptor a first-class global pre-dispatch citizen.
        assert_eq!(
            observed.first().copied(),
            Some("interceptor"),
            "ARCH §5.5/INV14: the registered interceptor must get FIRST crack — \
             ahead of the focused widget's three-phase dispatch. The first \
             handler invoked on dispatch #2 was {:?}, not \"interceptor\". The \
             live path is still the hardcoded three-phase walk; the \
             InterceptionStack consultation branch in dispatch::dispatch is \
             unwired (Entry 13). Observed log: {observed:?}",
            observed.first().copied()
        );
    });
}
