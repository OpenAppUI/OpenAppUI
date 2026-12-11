//! ════════════════════════════════════════════════════════════════════════
//! AP#15 behavioral RED witness — global interceptor SKIPPED on empty path
//! ════════════════════════════════════════════════════════════════════════
//!
//! **BUG (wave2 / card `dispatch-empty-path`):** a registered GLOBAL
//! interceptor (a modal / overlay / command-palette router that should grab
//! all events regardless of focus) NEVER fires when the `target_path` is
//! empty — i.e. when nothing is focused and nothing is hit spatially.
//!
//! `crate::dispatch::dispatch` (`crates/openapp-widget/src/dispatch.rs`)
//! computes `let Some((target_id, ancestors)) = target_path.split_last()
//! else { return EventResult::Ignored; };` as its FIRST act — an empty
//! `target_path` early-returns `Ignored` BEFORE the InterceptionStack
//! consultation (`ctx.interception.entries_top_first()`) that lives further
//! down in the same function. So a globally-registered interceptor is
//! consulted on EVERY non-empty dispatch but is SILENTLY SKIPPED on the one
//! case it most needs to fire on: an event that hits no widget (no focus /
//! spatial miss). ARCH §5.5 / INV14 says the interceptor "gets FIRST crack"
//! at matching events — "first crack at nothing" is still first crack; a
//! modal that swallows-all must swallow the background click / unfocused key.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Why this drives the PRODUCTION path
//!
//! Both tests drive the real `Runtime::dispatch_event` over a real `Runtime`
//! + arena + InterceptionStack. The interceptor is registered through the
//! shipping public `Runtime::register_interceptor` door (the runtime-level,
//! no-in-flight-`EventCtx` registrant — exactly a mount-time global router).
//! The observable is a band-aid-immune ordered invocation log (a shared
//! `Rc<RefCell<Vec<&str>>>` mutated from INSIDE each widget's real
//! `Widget::handle`) — only genuine arena-routing to the registered
//! interceptor adds `"interceptor"` to the log.
//!
//! ## Test 1 (the bug) — RED at HEAD
//!
//! No widget is focused and the event is a plain keyboard `KeyDown` (a
//! non-spatial event the runtime resolves to the focused-widget path —
//! which, with NO focus, is `Vec::new()` → empty `target_path`,
//! `runtime.rs` line ~5030 `None => Vec::new()`). A global `EventFilter::All`
//! interceptor is registered. The interceptor MUST fire — but at HEAD the
//! empty-path early-return short-circuits before the interception consult, so
//! the log is EMPTY and the assertion FAILS.
//!
//! ## Test 2 (the regression guard) — GREEN at HEAD and after the fix
//!
//! The NON-empty path: a focused widget IS present, so the same global
//! interceptor must STILL get first crack ahead of the focused widget. This
//! is the already-shipped P4.11.13b behavior; it pins that the fix does not
//! break normal interception ordering.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## AP#18 revert-replay
//!
//! Revert the `dispatch.rs` reorder (restore the empty-path early-return
//! BEFORE the interception consult) → Test 1 returns to RED with "interceptor
//! never ran on the empty path". Test 2 stays GREEN throughout.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_widget::{EventCtx, EventFilter, PaintCtx, Renderable, Runtime, Widget, WidgetHandle};

// ─── singleton worker thread (signal-runtime thread-affinity) ───────────────

use openapp_test_worker::on_main;

type Log = Rc<RefCell<Vec<&'static str>>>;

/// A test "third-party" global interceptor widget (a modal / command-palette
/// router). Records `"interceptor"` into the shared log when its real
/// `Widget::handle` runs, and consumes the event.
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

/// An ordinary focused widget. Records `"focused"` when its handler runs.
/// Returns `Ignored` so it does not consume (irrelevant to the ordering
/// assertion in Test 2, which is about WHO ran first).
struct FocusedWidget {
    log: Log,
}

impl Renderable for FocusedWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FocusedWidget {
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
        self.log.borrow_mut().push("focused");
        EventResult::Ignored
    }
}

/// **THE BUG (card `dispatch-empty-path`).** A global interceptor registered
/// via `Runtime::register_interceptor` MUST fire for an event whose
/// `target_path` is EMPTY (no focused widget → non-spatial event resolves to
/// `Vec::new()`). At HEAD the empty-path early-return in `dispatch::dispatch`
/// runs BEFORE the interception consult, so the interceptor is skipped — RED.
#[test]
fn global_interceptor_fires_on_empty_target_path() {
    on_main(|| {
        let log: Log = Rc::new(RefCell::new(Vec::new()));

        let mut runtime = Runtime::new(WindowId::MAIN);

        // Insert the interceptor widget. NOTE: it is NOT focused and NOT the
        // root — it is reachable ONLY through the interception-stack consult.
        let (interceptor_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(InterceptorWidget { log: log.clone() }));
        let interceptor = WidgetHandle::<dyn Widget>::from_id(interceptor_id);

        // Register a GLOBAL (EventFilter::All) interceptor via the shipping
        // runtime-level door — a mount-time global router with no in-flight
        // EventCtx. This is the production-reachable registration surface.
        let _handle = runtime.register_interceptor(interceptor, EventFilter::All);

        // CRITICAL: do NOT focus anything and do NOT set a root. The keyboard
        // event is non-spatial; with no focused widget the runtime builds an
        // EMPTY target_path (runtime.rs `None => Vec::new()`), which is the
        // exact branch the bug skips.
        assert!(
            runtime.focus().focused().is_none(),
            "precondition: nothing focused so the non-spatial target_path is empty"
        );

        // Dispatch through the REAL production path.
        let result = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("a".to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        let observed = log.borrow().clone();

        // CANONICAL ASSERTION (ARCH §5.5 / INV14): the global interceptor's
        // `Widget::handle` was actually invoked through the real runtime
        // dispatch, EVEN THOUGH the target_path was empty. Band-aid-immune:
        // only genuine arena-routing to the registered widget adds
        // "interceptor" to the log.
        assert!(
            observed.contains(&"interceptor"),
            "ARCH §5.5/INV14: a global interceptor registered via \
             Runtime::register_interceptor MUST fire even when the event hits \
             no widget (empty target_path). But the interceptor's handle was \
             never invoked: dispatch::dispatch early-returns Ignored on the \
             empty path BEFORE consulting ctx.interception (dispatch.rs \
             split_last() else-return). Observed log: {observed:?}"
        );

        // The interceptor consumed the event (its handle returns Handled), so
        // the whole dispatch must report Handled — not the empty-path Ignored.
        assert_eq!(
            result,
            EventResult::Handled,
            "ARCH §5.5/INV14: the EventFilter::All interceptor returned Handled, \
             so the dispatch must report Handled — not the empty-path Ignored. \
             Observed log: {observed:?}"
        );
    });
}

/// **REGRESSION GUARD (P4.11.13b first-crack ordering).** The NON-empty path
/// must be UNCHANGED: with a focused widget present, the same global
/// interceptor still gets FIRST crack ahead of the focused widget. Green at
/// HEAD and after the fix — the fix must not perturb normal interception.
#[test]
fn global_interceptor_still_first_on_non_empty_target_path() {
    on_main(|| {
        let log: Log = Rc::new(RefCell::new(Vec::new()));

        let mut runtime = Runtime::new(WindowId::MAIN);

        let (interceptor_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(InterceptorWidget { log: log.clone() }));
        let interceptor = WidgetHandle::<dyn Widget>::from_id(interceptor_id);
        let _handle = runtime.register_interceptor(interceptor, EventFilter::All);

        // A focused widget → the non-spatial target_path is NON-empty.
        let (focused_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(FocusedWidget { log: log.clone() }));
        runtime.set_root(focused_id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(focused_id));

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("a".to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        let observed = log.borrow().clone();

        // The interceptor ran AND ran first (ahead of the focused widget).
        assert_eq!(
            observed.first().copied(),
            Some("interceptor"),
            "P4.11.13b: with a focused widget present (non-empty target_path), \
             the registered interceptor must STILL get FIRST crack — ahead of \
             the focused widget's three-phase dispatch. First handler invoked \
             was {:?}. Observed log: {observed:?}",
            observed.first().copied()
        );
    });
}
