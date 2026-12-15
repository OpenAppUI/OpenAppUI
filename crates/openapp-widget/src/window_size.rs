//! The ambient reactive WINDOW size and the `SizeClass` breakpoint helper.
//!
//! [`window_size`] hands the app the per-window viewport `Size` as a reactive
//! handle, in logical pixels (the platform has already converted from physical
//! pixels). [`size_class`] derives a width-only [`SizeClass`] from it.
//!
//! The signal is owned by the window's `Runtime` and installed on a per-thread
//! scope stack by `Runtime::scope_run` / `Runtime::dispatch_event`, exactly as
//! the timer scope is installed; the stack element is the window's
//! `Signal<Size>` handle itself.
//!
//! `size_class()` is `derived(|| SizeClass::classify(window_size().get()))`,
//! composed over the existing `derived` primitive, whose equality memo
//! collapses per-pixel resize churn to ONE fire per breakpoint crossing.
//!
//! `SizeClass::classify` compares logical WIDTH numbers; there is no
//! scale-factor math anywhere in this module.

use openapp_geo::Size;
use openapp_signals::{derived, ReadSignal, Signal};

thread_local! {
    /// Per-thread stack of per-window `Signal<Size>` handles. `Runtime::scope_run`
    /// / `Runtime::dispatch_event` push on entry and pop on exit (RAII).
    /// `window_size()` reads the top to clone the active window's signal.
    /// Mirrors `TIMER_SCOPE_STACK` (timer.rs:266) — but the element is a
    /// `Signal<Size>` handle itself (one signal per window), not a registry.
    static WINDOW_SIZE_SCOPE_STACK: crate::scope_stack::ScopeStack<Signal<Size>> = const { crate::scope_stack::ScopeStack::new() };
}

// Keep the TLS accessor in the framework even when app types monomorphize scope entry.
#[cfg_attr(debug_assertions, inline(never))]
fn with_window_stack(f: &mut dyn FnMut(&crate::scope_stack::ScopeStack<Signal<Size>>)) {
    WINDOW_SIZE_SCOPE_STACK.with(f);
}

/// Push `signal` and run `f` (RAII pop on return/panic). Called from
/// `Runtime::scope_run` / `Runtime::dispatch_event`. Mirrors `with_timer_scope`
/// (timer.rs:273). Takes `&Signal<Size>` for call-site symmetry with the timer
/// scope; clones the cheap shared signal handle onto the stack.
pub(crate) fn with_window_size_scope<R>(signal: &Signal<Size>, f: impl FnOnce() -> R) -> R {
    crate::scope_stack::ScopeStack::run_with(with_window_stack, signal.clone(), f)
}

/// Top window-size signal on this thread's stack, if any. `None` outside any
/// `Runtime::scope_run` (rare; tests only). Mirrors `current_timer_registry`
/// (timer.rs:291).
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn current_window_size() -> Option<Signal<Size>> {
    WINDOW_SIZE_SCOPE_STACK.with(|stack| stack.top())
}

/// The per-window viewport size, as a reactive `ReadSignal<Size>` (LOGICAL
/// pixels). The window's `Runtime` owns the cell and is its one writer (the
/// top-of-tick viewport write); the app reads.
///
/// Reactive: capture the returned handle and `.get()` it in a
/// `derived`/effect/`dynamic` closure — the closure re-runs when the
/// window resizes. Steer toward [`size_class`] for responsive layout —
/// `size_class()` fires once per breakpoint CROSSING, where a captured
/// `window_size` handle fires on every pixel of a drag-resize.
///
/// **Scope binding — call ONCE at body-build time and CAPTURE the handle
/// (cross-window isolation).** Call inside a `Runtime::scope_run` / event
/// dispatch (the runtime installs the window-size scope there) so it resolves
/// to THIS window's signal; the returned handle is scope-independent (clone it
/// into each closure that needs it), so
/// `let ws = window_size(); derived(move || …ws.get()…)` stays pinned to this
/// window forever. Do NOT call `window_size()` (or
/// [`size_class`]) INSIDE a re-running reactive closure: the process-global
/// signal flush re-runs dirty computations under whichever window
/// is currently ticking, so an in-closure ambient resolve in a closure that
/// also deps on a cross-window-writable signal reads the WRONG window's size
/// and permanently migrates the closure's dependency to that window (dep sets
/// are re-recorded per run). Outside any scope (tests not run through
/// `scope_run`) this panics — the same ambient-scope contract as
/// `timer::interval()`.
///
/// # Panics
///
/// Outside a window-size scope (`Runtime::scope_run` or event dispatch installs one).
pub fn window_size() -> ReadSignal<Size> {
    current_window_size()
        .expect(
            "window_size() called outside a Runtime scope — call it inside the \
         per-window body (Runtime::scope_run installs the window-size scope, \
         exactly as it installs the timer/animation scopes)",
        )
        .read_only()
}

/// Width-only breakpoint class (logical pixels): `Compact` below 600,
/// `Medium` from 600 up to 840, `Expanded` from 840. Height is not a
/// breakpoint axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SizeClass {
    /// width `< 600` logical pixels.
    Compact,
    /// `600 <= width < 840` logical pixels.
    Medium,
    /// width `>= 840` logical pixels.
    Expanded,
}

// `SizeClass` is a fieldless `Eq` enum, so it rides the `ReflexiveEq` marker
// and picks up `MemoEq` (the equality `derived` memoizes on) from the blanket
// impl. Declared with this crate's other value types in `memo_eq_impls.rs`.

impl SizeClass {
    /// Classify a window/container `Size` into a width-only breakpoint class.
    /// `const`, pure, width-only (logical pixels; the platform already
    /// converted — no scale-factor math).
    ///
    /// A NaN or negative width classifies `Compact`, the conservative class;
    /// an infinite width classifies `Expanded`.
    pub const fn classify(size: Size) -> SizeClass {
        // `Size::width` is `f32` logical px (a `pub` field on a `Copy` struct, so
        // field access is const-stable). A `<` ladder on the ratified
        // thresholds, left-closed (`600.0` → Medium, `840.0` → Expanded); a NaN
        // width is `Compact`.
        let w = size.width;
        if w.is_nan() || w < 600.0 {
            SizeClass::Compact
        } else if w < 840.0 {
            SizeClass::Medium
        } else {
            SizeClass::Expanded
        }
    }
}

/// The current window `SizeClass`, as a reactive `ReadSignal<SizeClass>`.
///
/// The `derived` [`MemoEq`](openapp_signals::MemoEq) memo (openapp-signals)
/// means this fires ONCE per
/// breakpoint CROSSING — not on every pixel of a resize. This is the handle
/// apps should drive `dynamic(size_class(), …)` responsive subtree swaps
/// from.
///
/// **Cross-window isolation (capture-at-construction).** The ambient
/// window-size scope is resolved ONCE, here, at build time — and the returned
/// signal handle is moved into the derived's closure. The closure must
/// NOT call [`window_size`] itself: the signal flush is process-global
/// and re-runs every window's dirty computations under whichever window is
/// currently ticking, so an in-closure ambient resolve inside a derived that
/// ALSO deps on a cross-window-writable signal would (a) classify the WRONG
/// window's size and (b) permanently re-subscribe the derived to the flushing
/// window's size signal (dep sets are re-recorded per run) — window B's
/// responsive layout silently driven by window A forever. Captured handles are
/// scope-independent, so this derived stays pinned to ITS window no matter
/// whose flush re-runs it. (The same rule applies to app code — see
/// [`window_size`]'s contract.)
pub fn size_class() -> ReadSignal<SizeClass> {
    let ws = window_size();
    derived(move || SizeClass::classify(ws.get()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_geo::Size;

    fn sz(width: f32) -> Size {
        Size { width, height: 0.0 }
    }

    /// Boundary unit for the left-closed thresholds:
    /// Compact `<600` / Medium `600–840` / Expanded `≥840`,
    /// width-only, logical pixels.
    ///
    /// Pure fn touching NO signal → no `on_main` needed (it is not
    /// thread-affine). Asserts the CLASSIFIED VARIANT at each of the four
    /// boundary widths, not "the symbol exists" — band-aid-immune.
    ///
    /// Mutation target: flipping the ladder boundary
    /// (`<600.0` → `<=600.0`, or `<840.0` → `<=840.0`) flips a concrete
    /// assertion below back to RED.
    #[test]
    fn size_class_classify_left_closed_boundaries() {
        // Compact: strictly below 600.
        assert_eq!(SizeClass::classify(sz(599.9)), SizeClass::Compact);
        // 600 is the left-closed start of Medium (`<600` is Compact, so `==600`
        // falls to the `else` → Medium).
        assert_eq!(SizeClass::classify(sz(600.0)), SizeClass::Medium);
        // Right interior of Medium.
        assert_eq!(SizeClass::classify(sz(839.9)), SizeClass::Medium);
        // 840 is the left-closed start of Expanded (`<840` is Medium).
        assert_eq!(SizeClass::classify(sz(840.0)), SizeClass::Expanded);
    }
}
