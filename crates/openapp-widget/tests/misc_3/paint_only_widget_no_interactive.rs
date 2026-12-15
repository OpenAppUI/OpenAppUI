//! **CARD F1 witness — `Interactive` is folded into `Widget`.**
//!
//! Before CARD F1, `pub trait Widget: Renderable + Interactive + Any` forced
//! EVERY widget — even a purely paint-only leaf — to write a dead
//! `impl Interactive for X { fn handle(..) -> EventResult::Ignored }` just to
//! satisfy the supertrait bound. `Interactive` was never used as a standalone
//! bound or trait object anywhere in the workspace.
//!
//! CARD F1 deletes `Interactive` and folds its three methods (`handle`,
//! `cursor_icon`, `is_focusable`) onto `Widget` as DEFAULTED methods. The
//! payoff a paint-only widget gets: its `Widget` implementation needs NO
//! event methods at all — compiles, and dispatching an event to it returns the
//! DEFAULT `EventResult::Ignored` (the event bubbles).
//!
//! ## RED-first (compile witness)
//!
//! At HEAD (before F1) THIS FILE DOES NOT COMPILE: `impl Widget for InertLeaf`
//! without an `impl Interactive for InertLeaf` fails with E0277 —
//! "the trait bound `InertLeaf: Interactive` is not satisfied" — because
//! `Widget: Interactive` still demands the second impl. That compile failure IS
//! the RED. After F1, a `Widget` impl without event overrides compiles and the
//! runtime assertion below (default `handle` → `Ignored`) passes → GREEN.
//!
//! ## AP#18 revert-replay
//!
//! Revert the F1 production hunk (restore `pub trait Interactive` + the
//! `Widget: ... + Interactive` bound) and re-run: this file returns to RED at
//! COMPILE time (the missing `impl Interactive for InertLeaf`). A
//! green-after-revert is impossible — proving the witness is load-bearing.
//!
//! **DO NOT delete or `#[ignore]` this test.**

use openapp_geo::WidgetId;
use openapp_platform::{EventResult, Key, Modifiers};
use openapp_signals::SignalScope;
use openapp_widget::{
    test_support::dispatch, EventCtx, InterceptionStack, PaintCtx, Renderable, Widget, WidgetArena,
};

// ─── singleton worker thread (signal-runtime thread-affinity) ───────────────

use openapp_test_worker::on_main;

/// A purely paint-only leaf. It implements ONLY [`Renderable`] and declares an
/// EMPTY `impl Widget` — NO `handle` / `cursor_icon` / `is_focusable`. Under
/// the folded trait, the `Widget` DEFAULTS cover all three.
struct InertLeaf;

impl Renderable for InertLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

// The load-bearing line: a bare `impl Widget` with NO event methods. This does
// NOT compile at HEAD (F1 not applied) — `Widget: Interactive` is unsatisfied.
impl Widget for InertLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// A paint-only widget dispatched an event returns the DEFAULT
/// `EventResult::Ignored` (the event bubbles) purely from the folded `Widget`
/// default `handle` — no `Interactive` impl exists.
#[test]
fn paint_only_widget_default_handle_ignores_event() {
    let out: EventResult = on_main(|| {
        let mut arena = WidgetArena::new();
        let (leaf_id, _h) = arena.insert(Box::new(InertLeaf));

        // The spatial target path is just the leaf itself.
        let target_path: Vec<WidgetId> = vec![leaf_id];

        let event = openapp_platform::input_recipe::KeyDown {
            key: Key::Enter,
            modifiers: Modifiers::default(),
            repeat: false,
        }
        .build();

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

        dispatch(&arena, &target_path, &event, &mut ctx)
    });

    assert_eq!(
        out,
        EventResult::Ignored,
        "a paint-only Widget with NO event methods must fall through to the \
         folded `Widget::handle` DEFAULT, which returns EventResult::Ignored \
         so the event bubbles"
    );
}
