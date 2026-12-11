//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 4.11 / Entry 13 (Interception §5.5 EventFilter)
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until Phase 4.11 card 13b** (filter consultation; card:
//! `docs/build/phase4.11/p4-11-13b-wire-interception-consultation.md`).
//! Card 13c (`p4-11-13c-expressive-event-filter.md`) generalizes the same
//! `matches()` machinery to `KeyChord` / per-mouse-button cases; this witness
//! pins the FILTER-DISCRIMINATION contract using the variants that ship TODAY
//! (`EventFilter::KeyboardOnly` / `MouseOnly`) so it compiles now.
//!
//! This is an AP#15 behavioral RED witness. It drives the **production**
//! `dispatch::dispatch` path (via the `test_support::dispatch` shim — the same
//! `pub(crate) fn dispatch` the runtime calls at `runtime.rs:4154`) and
//! asserts the **genuine spec-mandated downstream effect** via a band-aid-
//! immune observable: an **ordered invocation log** mutated from inside each
//! widget's real `Widget::handle`. Two sub-assertions pin BOTH halves of
//! the filter contract:
//!   1. a `KeyboardOnly` interceptor DOES get first crack at a `KeyDown`, and
//!   2. the SAME interceptor does NOT fire for a `MouseDown` (filter
//!      discriminates — the mouse event flows to the spatial path untouched).
//!
//! It is **un-`#[ignore]`'d** and **MUST COMPILE** today — `EventFilter::All`,
//! `EventFilter::KeyboardOnly`, `EventFilter::MouseOnly`, and
//! `InterceptionStack::push` are all shipping public API. Only the WIRING (the
//! "consult the stack, match the filter against the event, route to the
//! registered widget" branch in `dispatch::dispatch`) is absent.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Spec mandate (ARCH §5.5 / INV14)
//!
//! `docs/ARCHITECTURE.md` §5.5 (lines 1924-1947): "Events match the FILTER run
//! through this widget before normal dispatch." The filter is load-bearing:
//! an interceptor registered for keyboard events must NOT swallow mouse events
//! (and vice-versa). The card-13c `EventFilter::matches(&self, &UiEvent) ->
//! bool` method is the canonical predicate; card 13b wires `dispatch::dispatch`
//! to call it. This witness asserts the discrimination behavior the predicate
//! must produce — a mutation that ignores the filter (always-route or
//! never-route) fails one of the two sub-assertions.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## On-disk gap (evidence re-derived on THIS tree, HEAD c009a61)
//!
//! * `crates/openapp-widget/src/interception.rs:38-79` — `EventFilter` has
//!   `All` / `MouseOnly` / `KeyboardOnly` but NO `matches()` method and the
//!   `Entry::_filter` field is dead (underscore-prefixed, never read).
//! * `crates/openapp-widget/src/dispatch.rs:118-188` — `dispatch::dispatch`
//!   never reads `ctx.interception`, so no filter is ever evaluated against
//!   any event.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Why RED today
//!
//! `dispatch::dispatch` never consults the stack, so the `KeyboardOnly`
//! interceptor is never invoked for the `KeyDown` — sub-assertion 1 FAILS
//! (log[0] != "interceptor"). When card 13b/13c wire the
//! consult-and-match-filter branch, the keyboard interceptor fires first on
//! `KeyDown` and stays silent on `MouseDown`, and this witness turns GREEN.
//!
//! ## Band-aid immunity
//!
//! Two opposing sub-assertions bracket the filter. An always-route band-aid
//! (ignore the filter, route every event) passes sub-assertion 1 but FAILS
//! sub-assertion 2 (the interceptor wrongly fires on the mouse event). A
//! never-route band-aid fails sub-assertion 1. Only a genuine
//! `EventFilter::matches`-gated route passes both.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## AP#18 revert-replay note
//!
//! Revert the card-13b/13c filter-consultation wiring and re-run: this witness
//! MUST return to RED at sub-assertion 1 ("the keyboard interceptor never ran
//! for the KeyDown"). A green-after-revert means the wiring was a band-aid.
//!
//! **DO NOT delete or `#[ignore]` this test.** Ship-gate for Entry 13 cards
//! 13b/13c. Registry pointer: `docs/build/phase4.11/INDEX.md` (Entry 13 row).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent};
use openapp_signals::SignalScope;
use openapp_widget::{
    test_support::dispatch, EventCtx, EventFilter, InterceptionStack, PaintCtx, Renderable, Widget,
    WidgetArena,
};

// ─── singleton worker thread (signal-runtime thread-affinity) ───────────────

use openapp_test_worker::on_main;

type Log = Rc<RefCell<Vec<&'static str>>>;

struct LoggingWidget {
    name: &'static str,
    log: Log,
    on_event: Cell<EventResult>,
}

impl Renderable for LoggingWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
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

/// **Entry 13 / ARCH §5.5 / INV14 — EventFilter discrimination witness.**
///
/// A `KeyboardOnly` interceptor must fire FIRST for a `KeyDown` event AND must
/// stay silent for a `MouseDown` event (the filter discriminates by event
/// kind). Drives the production `dispatch::dispatch` shim.
#[test]
fn keyboard_filter_interceptor_fires_on_keydown_not_on_mousedown() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let log: Log = Rc::new(RefCell::new(Vec::new()));

        let interceptor = LoggingWidget {
            name: "interceptor",
            log: log.clone(),
            on_event: Cell::new(EventResult::Handled),
        };
        let target = LoggingWidget {
            name: "target",
            log: log.clone(),
            on_event: Cell::new(EventResult::Ignored),
        };

        let (interceptor_id, _) = arena.insert(Box::new(interceptor));
        let (target_id, _) = arena.insert(Box::new(target));

        // Spatial / focused target path: just the `target` widget. The
        // interceptor is NOT on it — reachable only via stack consultation.
        let target_path: Vec<WidgetId> = vec![target_id];

        let scope = SignalScope::new();

        // Register a KEYBOARD-ONLY interceptor.
        let mut interception = InterceptionStack::new();
        let _h = interception.push(interceptor_id, EventFilter::KeyboardOnly);
        assert_eq!(
            interception.len(),
            1,
            "precondition: one interceptor active"
        );

        let key_event = openapp_platform::input_recipe::KeyDown {
            key: Key::Character("a".to_string()),
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build();
        let mouse_event = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(5.0, 5.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();

        // ── Sub-dispatch A: a KeyDown — the KeyboardOnly filter MATCHES.
        {
            let mut focus_request = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
            let _ = dispatch(&arena, &target_path, &key_event, &mut ctx);
        }
        let after_key = log.borrow().clone();

        // SUB-ASSERTION 1: keyboard interceptor got FIRST crack at the KeyDown.
        assert_eq!(
            after_key.first().copied(),
            Some("interceptor"),
            "ARCH §5.5/INV14: a KeyboardOnly interceptor MUST receive the \
             KeyDown FIRST (its EventFilter matches keyboard events). The first \
             handler invoked was {:?}, not \"interceptor\" — dispatch::dispatch \
             did not consult ctx.interception / evaluate the filter. Observed: \
             {after_key:?}",
            after_key.first().copied()
        );

        log.borrow_mut().clear();

        // ── Sub-dispatch B: a MouseDown — the KeyboardOnly filter does NOT
        // match, so the interceptor must STAY SILENT and the mouse event must
        // flow to the spatial target untouched.
        {
            let mut focus_request = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
            let _ = dispatch(&arena, &target_path, &mouse_event, &mut ctx);
        }
        let after_mouse = log.borrow().clone();

        // SUB-ASSERTION 2: the keyboard interceptor did NOT fire on the mouse
        // event (filter discriminates). The mouse event reached the spatial
        // target only.
        assert!(
            !after_mouse.contains(&"interceptor"),
            "ARCH §5.5/INV14: a KeyboardOnly interceptor MUST NOT fire for a \
             MouseDown — the EventFilter::matches predicate discriminates by \
             event kind. The interceptor wrongly ran on the mouse event, which \
             means the filter was ignored (always-route band-aid). Observed: \
             {after_mouse:?}"
        );
        assert_eq!(
            after_mouse.first().copied(),
            Some("target"),
            "ARCH §5.5/INV14: the MouseDown must reach the spatial target \
             (the KeyboardOnly interceptor does not match it). First handler \
             was {:?}. Observed: {after_mouse:?}",
            after_mouse.first().copied()
        );
    });
}
