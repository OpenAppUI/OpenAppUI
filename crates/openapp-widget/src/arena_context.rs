//! Widget construction context.
//!
//! Mirrors `SignalScope::run`'s call shape. [`enter_arena_context`]
//! wraps a closure with a (currently no-op) marker that establishes "this
//! widget construction is happening inside an arena scope." The call-site
//! shape exists so per-window factories and `WidgetApp::new`'s body
//! activation can adopt it; the load-bearing migration mechanism is the
//! lazy [`crate::__Registerable::__register_into`] hook the runtime invokes
//! at insert time.
//!
//! # Lazy registration, without thread-local raw pointers
//!
//! An eager "thread-local arena context" — builders consult a thread-local
//! active arena and register children inside `.child(...)` — would store
//! a `*mut WidgetArena` in a thread-local and dereference it inside
//! `current_arena_with`, which requires `unsafe`. Introducing `unsafe` needs
//! per-block SAFETY comments and a soundness review, so the context stays
//! safe code.
//!
//! The context therefore takes the **lazy migration** form:
//! [`enter_arena_context`] is structurally present (so call-sites that
//! semantically "enter an arena scope" are documented and forward-
//! compatible), but it does not install a thread-local pointer. Builders
//! defer registration to the canonical lazy hook —
//! [`crate::Widget::register_children`] — which the runtime calls
//! transitively from [`crate::WidgetArena::insert_dyn`]. The end-state is
//! identical to the eager path: parent stores `Vec<WidgetId>`, arena owns
//! the children, hit-test reaches them through the canonical
//! `Widget::children` traversal.
//!
//! # When eager registration would help
//!
//! If `unsafe` is ever authorized here under a documented soundness review,
//! [`enter_arena_context`] is the entry
//! point that would gain a thread-local pointer install. Builders'
//! `.child(...)` would consult [`current_arena_with`] (currently always
//! `None`) and register eagerly when active. The user-facing API
//! (`column().child(text(...))`) and the end-state (`Vec<WidgetId>`)
//! remain identical — only the lifetime of the migration shifts.
//!
//! # Stack discipline
//!
//! `enter_arena_context(arena, f)` runs `f` to completion on the current
//! thread, then returns. There is no actual scope state to clean up in
//! the current form (a thread-local-bearing form would use an
//! RAII guard that restores the prior pointer on drop / panic). The
//! function's signature matches the would-be eager form so adopters
//! (`WidgetApp::new`, per-window factories) write the future-compatible
//! call-site today.

use crate::arena::WidgetArena;

/// Run `f` inside a (marker-only) widget construction context.
///
/// `arena` is the [`WidgetArena`] that subsequent
/// [`crate::WidgetArena::insert_dyn`] calls (made from inside `f` or from
/// inside [`crate::__Registerable::__register_into`] invocations the
/// runtime issues thereafter) will populate. Builders do
/// **not** consult `arena` synchronously — children are registered lazily
/// when the parent itself is inserted. The function's call-site is
/// forward-compatible: if eager registration is ever enabled, this entry
/// point is the natural place to install a thread-local pointer that
/// makes eager registration possible.
///
/// # Intended adoption sites (not yet adopted)
///
/// This function has **no production callers** — the
/// marker form is structurally a no-op, so adopting it would only write
/// the future-eager-form-compatible call-site today with no runtime
/// effect. The two sites below are where a future eager-form activation
/// would thread the borrow; neither wraps `enter_arena_context` yet, and
/// adoption can land alongside the eager-form activation:
///
/// - `WidgetApp::new(body)` would wrap the construction-time arena
///   activation. The body is already constructed before `WidgetApp::new`
///   is called, so the wrap is moot today — but adopters of the
///   per-window factory pattern (where the factory closure runs INSIDE
///   the framework's window_created hook) would use this entry point so
///   the future eager-registration form lands without API churn.
/// - `WidgetApp::with_per_window_body(factory)` — when
///   `App::window_created` fires, an eager-form framework would wrap
///   `factory(id)` with
///   `enter_arena_context(runtime.arena_mut(), || factory(id))` so the
///   per-window arena is the active context for any builder calls
///   inside the factory closure.
///
/// # Re-entry
///
/// Re-entry is permitted (a nested `enter_arena_context(inner, ||
/// enter_arena_context(outer, || ...))` runs both closures to
/// completion). There is no stateful nesting to manage; the future
/// eager form would maintain a stack of thread-local pointers and
/// restore the outer on inner-drop.
///
/// # Current behavior
///
/// Equivalent to running `f()` directly. The `arena` borrow is held
/// across `f`'s execution (it is an `&mut WidgetArena` parameter); user
/// code inside `f` cannot independently mutably borrow the arena. This
/// is the same shape `SignalScope::run` uses for its scope handle.
pub fn enter_arena_context<R>(arena: &mut WidgetArena, f: impl FnOnce() -> R) -> R {
    // The `arena` parameter is held by `&mut` borrow for `f`'s lifetime.
    // In Phase 1.5 we don't install a thread-local pointer (per AC #18),
    // but the borrow itself is the marker — callers that semantically
    // "open an arena scope" thread the borrow through this function so
    // the future eager form lands without changing call sites.
    let _ = arena; // marker: explicit consumption documents the intent.
    f()
}

/// Look up the active widget construction arena (always `None`).
///
/// It answers `None` because installing a thread-local arena pointer would
/// require `unsafe` for the `*mut WidgetArena` dereference. The signature is
/// forward-compatible with an eager form.
///
/// **Always `None`.** Builders calling this in their `.child(...)`
/// methods always observe `None` and fall back to the inline-boxed
/// buffer + lazy [`crate::Widget::register_children`] path. The
/// migration end-state is identical to the eager form.
///
/// `cfg(any(test, doc))`-gated because no production caller consults it (the
/// lazy migration path bypasses the lookup entirely). An eager form would
/// ungate it and call it from builders' `.child(...)` methods.
#[cfg(any(test, doc))]
pub(crate) fn current_arena_with<R>(_f: impl FnOnce(&mut WidgetArena) -> R) -> Option<R> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::WidgetArena;

    #[test]
    fn enter_arena_context_runs_f() {
        let mut arena = WidgetArena::new();
        let observed = enter_arena_context(&mut arena, || 42);
        assert_eq!(observed, 42, "f's return value propagates");
    }

    #[test]
    fn current_arena_returns_none_in_phase_1_5() {
        let res: Option<usize> = current_arena_with(|arena| arena.len());
        assert!(
            res.is_none(),
            "Phase-1.5 ships marker-only enter_arena_context; current_arena is always None"
        );
    }

    #[test]
    fn current_arena_returns_none_inside_enter_arena_context() {
        let mut arena = WidgetArena::new();
        let observed = enter_arena_context(&mut arena, || current_arena_with(|_| ()));
        assert!(
            observed.is_none(),
            "Phase-1.5: enter_arena_context does not install a thread-local pointer"
        );
    }
}
