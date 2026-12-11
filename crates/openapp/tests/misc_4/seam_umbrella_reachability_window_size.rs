//! RS-4 — Umbrella reachability for the Phase 5.6 reactive window-size surface.
//!
//! **Producer:** the two `pub use` lines RS-4 adds to
//! `crates/openapp/src/lib.rs` — the crate-root re-export
//! `pub use openapp_widget::{size_class, window_size, SizeClass};` (beside the
//! Phase-5.3 `dynamic` / `for_each` family) and the prelude entry
//! `pub use crate::{size_class, window_size, SizeClass};` inside
//! `pub mod prelude`.
//!
//! **Consumer:** external app code that imports the size surface through the
//! umbrella prelude ONLY — `use openapp::prelude::*;` — and NEVER names
//! `openapp_widget`. This file contains NO `openapp_widget` import for these
//! symbols; that absence is the load-bearing part of the AP#15 gate (§5 of the
//! card): the surface must be reachable through the umbrella alone, the way the
//! Phase-5.3 `dynamic` / `for_each` surface is — and the way the Phase-5.5
//! `interval` / `IntervalHandle` surface was NOT (the timer gap this card is the
//! antidote to).
//!
//! ## Compilation IS the assertion
//!
//! `window_size()` / `size_class()` are AMBIENT free fns that PANIC when called
//! outside a `Runtime` scope (they resolve the per-window signal from a TLS
//! scope stack — `crates/openapp-widget/src/window_size.rs:81` rustdoc). So this
//! witness binds the function ITEMS with their full type signatures rather than
//! INVOKING them — exactly the `_ime_state` shape in the sibling
//! `seam_umbrella_reachability.rs`. That keeps the test off the thread-affine
//! signal runtime (no `on_main` needed — nothing is executed) while still
//! pinning the REAL types, not a name-presence proxy:
//!   * `window_size` must resolve to `fn() -> Signal<Size>`,
//!   * `size_class` must resolve to `fn() -> Signal<SizeClass>`,
//!   * `SizeClass` + its `Compact` variant must resolve unqualified.
//! The only purely-functional, scope-free symbol — `SizeClass::classify` — IS
//! exercised (it is a `const` pure fn, no signal, no panic) to prove the enum's
//! real behavior is reachable too.
//!
//! ## AP#18 revert-replay mutation target
//!
//! Delete RS-4's two `pub use` lines from `crates/openapp/src/lib.rs` (the
//! crate-root `pub use openapp_widget::{size_class, window_size, SizeClass};` and
//! the prelude `pub use crate::{size_class, window_size, SizeClass};`). This
//! file then FAILS TO COMPILE — E0432/E0425 unresolved `window_size` /
//! `size_class` / `SizeClass` through `openapp::prelude::*`. A band-aid that
//! re-exported the symbols from `openapp_widget` *in this test* is forbidden:
//! the file carries no `openapp_widget` import for these names, so the only way
//! to green it is the genuine umbrella forward.

#![forbid(unsafe_code)]

// The ONLY size-surface import. NO `use openapp_widget::…` anywhere in this
// file — the umbrella prelude must carry the whole surface (Doctrine rule 9).
use openapp::prelude::*;

/// Compile-only reachability: every Phase 5.6 size symbol resolves through
/// `openapp::prelude::*` and binds to its REAL type. The function body never
/// runs (the ambient `window_size()` / `size_class()` would panic outside a
/// `Runtime` scope) — the assertion is "this file compiles".
#[test]
fn seam_umbrella_window_size_surface_resolves_through_prelude() {
    // ── `window_size()` resolves to the per-window viewport signal ───────────
    // Binding the fn ITEM (not calling it) pins the exact
    // `fn() -> ReadSignal<Size>` signature through the prelude (read-only since
    // w5-191: the runtime is the size's one writer). `ReadSignal`
    // (openapp_signals) + `Size` (openapp_geo) are already on the umbrella
    // prelude, so `ReadSignal<Size>` is nameable here without any extra import.
    let _window_size: fn() -> ReadSignal<Size> = window_size;

    // ── `size_class()` resolves to the derived breakpoint signal ─────────────
    let _size_class: fn() -> ReadSignal<SizeClass> = size_class;

    // ── `SizeClass` + a variant resolve UNQUALIFIED through the prelude ──────
    let _compact: SizeClass = SizeClass::Compact;
    let _medium: SizeClass = SizeClass::Medium;
    let _expanded: SizeClass = SizeClass::Expanded;

    // ── `SizeClass::classify` (pure `const` fn — safe to actually run; no
    //    signal, no ambient scope, no panic) proves the enum's real behavior is
    //    reachable, not just its name. Left-closed thresholds: Compact `<600`,
    //    Medium `600–840`, Expanded `≥840` (logical dp).
    assert_eq!(
        SizeClass::classify(Size {
            width: 599.0,
            height: 0.0
        }),
        SizeClass::Compact,
    );
    assert_eq!(
        SizeClass::classify(Size {
            width: 600.0,
            height: 0.0
        }),
        SizeClass::Medium,
    );
    assert_eq!(
        SizeClass::classify(Size {
            width: 840.0,
            height: 0.0
        }),
        SizeClass::Expanded,
    );

    // Silence unused-binding lints on the fn-item bindings (they exist purely to
    // pin the resolved types).
    let _ = (_window_size, _size_class, _compact, _medium, _expanded);
}

/// Companion: the same three names also resolve at the umbrella CRATE ROOT
/// (`openapp::window_size` / `openapp::size_class` / `openapp::SizeClass`), not
/// only through the prelude glob — the crate-root `pub use openapp_widget::…`
/// half of the two-step re-export shape. Compile-only.
#[test]
fn seam_umbrella_window_size_surface_resolves_at_crate_root() {
    let _window_size: fn() -> openapp::ReadSignal<openapp::Size> = openapp::window_size;
    let _size_class: fn() -> openapp::ReadSignal<openapp::SizeClass> = openapp::size_class;
    let _compact: openapp::SizeClass = openapp::SizeClass::Compact;
    let _ = (_window_size, _size_class, _compact);
}
