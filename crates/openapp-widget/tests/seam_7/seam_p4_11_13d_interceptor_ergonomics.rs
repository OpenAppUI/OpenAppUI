//! ════════════════════════════════════════════════════════════════════════
//! GREEN coverage/example seam — Phase 4.11 / Entry 13 / card P4.11.13d
//! (Public interception ergonomics — rustdoc + example + RAII guard).
//! ════════════════════════════════════════════════════════════════════════
//!
//! `is_red = false` — this is a GREEN mutation-resistant coverage/example
//! seam (the Phase-4.10 Entry-19 shape), NOT a banner-bearing INTENTIONAL-RED
//! witness. Card P4.11.13d adds DOCS, an EXAMPLE, and the RAII guard on the
//! now-live (post-13b/13c) interception surface; it ships NO new behavioral
//! contract (the consultation behavior is already pinned by 13b's three RED
//! witnesses + 13c's `KeyChord` witness). A clean behavioral AP#15 RED is
//! INFEASIBLE for "docs + example + guard"; the gate is mutation-resistance.
//!
//! This file lands the card's acceptance observable (the scope-bound guard it
//! also pinned is removed: a stack built outside a runtime is never consulted):
//!
//!   * **AC#2 — the command-palette example (AP#11 production consumer).**
//!     A global Cmd-K command-palette router registers via the PUBLIC
//!     `Runtime::register_interceptor` (13b) with a 13c `EventFilter::KeyChord`
//!     and gets first crack at Cmd-K regardless of focus. The observable is a
//!     real spy (`Rc<RefCell<bool>>`) flipped by the router's REAL
//!     `Widget::handle` body — true after a Cmd-K `KeyDown`, false after a
//!     non-chord key (the `Exact` `KeyChord` discriminates). NOT a return value.
//!     **Mutation-resistance:** delete the `register_interceptor` call → the
//!     router is never registered → the spy stays false on Cmd-K → FAIL. An
//!     always-fire router → the spy is true on the non-chord key → FAIL.
//!
//! It runs through the SAME singleton-worker-thread harness the 13b witnesses
//! use (signal-runtime thread-affinity).

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_widget::{EventCtx, EventFilter, PaintCtx, Renderable, Runtime, Widget, WidgetHandle};

// ─── singleton worker thread (signal-runtime thread-affinity) ───────────────

use openapp_test_worker::on_main;

// ─── AC#2: the command-palette router (the AP#11 production consumer) ────────

type Spy = Rc<RefCell<bool>>;

/// A "global Cmd-K command-palette router" — the canonical third-party
/// global-router use case. Registered via the PUBLIC
/// `Runtime::register_interceptor` with a `KeyChord` filter, it flips its spy
/// when its `Widget::handle` runs (i.e. when it got first crack at the
/// matching chord through the live interception consultation). The spy flip is
/// the band-aid-immune observable: only genuine arena-routing to this widget
/// (driven by the real `register_interceptor` + `KeyChord::matches` path) sets
/// it.
struct CommandPaletteRouter {
    fired: Spy,
}

impl Renderable for CommandPaletteRouter {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CommandPaletteRouter {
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
        // The router got first crack — open the palette (here: flip the spy)
        // and consume the chord so it does not also reach the focused widget.
        *self.fired.borrow_mut() = true;
        EventResult::Handled
    }
}

/// A focused widget that is NOT on the router's path — it exists so keyboard
/// events have a focused target to route to when the chord does NOT match.
/// (No spy: the assertion is entirely on the router's spy.)
struct FocusedContent;

impl Renderable for FocusedContent {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FocusedContent {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Build a runtime with a Cmd-K `KeyChord` command-palette router registered
/// via the PUBLIC `Runtime::register_interceptor`, dispatch `event` through the
/// REAL `Runtime::dispatch_event`, and return whether the router fired.
///
/// `register` selects whether the `register_interceptor` call is made — the
/// mutation-resistance lever: with `register = false` (the "deleted the
/// register call" mutation) the router is never on the stack and the spy must
/// stay false even on Cmd-K.
fn run_router(event: UiEvent, register: bool) -> bool {
    let fired: Spy = Rc::new(RefCell::new(false));

    let mut runtime = Runtime::new(WindowId::MAIN);

    // The router widget — reachable ONLY via interception-stack consultation
    // (NOT focused, NOT on the focused target path).
    let (router_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(CommandPaletteRouter {
            fired: fired.clone(),
        }));
    let router = WidgetHandle::<dyn Widget>::from_id(router_id);

    // A focused content widget so non-chord key events have a target.
    let (focused_id, _) = runtime.arena_mut().insert_dyn(Box::new(FocusedContent));
    runtime.set_root(focused_id);
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(focused_id));

    if register {
        // THE PUBLIC AP#11 PRODUCTION CONSUMER: a global Cmd-K router via the
        // runtime-level register door + a 13c `KeyChord` (Exact: Cmd-K must NOT
        // fire on Cmd-Shift-K). Deleting THIS call is the AC#2 re-RED mutation.
        let _handle = runtime.register_interceptor(
            router,
            EventFilter::key_chord(
                Key::Character("k".to_string()),
                Modifiers::CMD,
                openapp_platform::ModifierMatch::Exact,
            ),
        );
    }

    let _ = runtime.dispatch_event(&event);

    *fired.borrow()
}

/// **AC#2 — command-palette example (AP#11 consumer).** The router fires on
/// the EXACT Cmd-K chord (it got first crack via the public
/// `register_interceptor` + `KeyChord` path) and stays silent on a non-chord
/// key (`Exact` discriminates). Mutation-resistant in both directions.
#[test]
fn command_palette_router_fires_on_cmd_k_only() {
    on_main(|| {
        // ── Cmd-K → the router fires (first crack at the matching chord).
        let cmd_k = openapp_platform::input_recipe::KeyDown {
            key: Key::Character("k".to_string()),
            modifiers: Modifiers::CMD,
            repeat: false,
        }
        .build();
        assert!(
            run_router(cmd_k, /* register */ true),
            "AC#2: the command-palette router registered via the PUBLIC \
             Runtime::register_interceptor with a KeyChord {{ k, Cmd, Exact }} \
             MUST get first crack at Cmd-K and flip its spy. The spy stayed \
             false — either register_interceptor did not land the interceptor \
             or dispatch did not consult the stack / the KeyChord arm."
        );

        // ── Plain 'A' (no modifiers) → the router does NOT fire (Exact chord
        // discriminates; the non-chord key falls through to the focused widget).
        let plain_a = openapp_platform::input_recipe::KeyDown {
            key: Key::Character("a".to_string()),
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build();
        assert!(
            !run_router(plain_a, /* register */ true),
            "AC#2: a plain 'A' KeyDown is NOT the Cmd-K chord, so the \
             command-palette router MUST NOT fire (an always-fire router is a \
             band-aid). The spy was wrongly set."
        );

        // ── Mutation-resistance lever: WITHOUT the register_interceptor call,
        // even Cmd-K must not fire the router (it was never on the stack).
        let cmd_k_again = openapp_platform::input_recipe::KeyDown {
            key: Key::Character("k".to_string()),
            modifiers: Modifiers::CMD,
            repeat: false,
        }
        .build();
        assert!(
            !run_router(cmd_k_again, /* register */ false),
            "AC#2 mutation-resistance: with the register_interceptor call \
             removed the router is never registered, so even Cmd-K must leave \
             the spy false. A true here means the spy is reachable WITHOUT the \
             public register door — the example would not prove the path."
        );
    });
}
