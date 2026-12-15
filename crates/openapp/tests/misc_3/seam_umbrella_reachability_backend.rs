//! Seam #8 (Phase 7 / p7h-07, P3) — Umbrella ↔ render-backend reachability.
//!
//! **Producer:** the `pub use openapp_platform::{…}` chain in
//! `crates/openapp/src/lib.rs` (top-level tier) AND the prelude tier.
//! **Consumer:** external code writing `use openapp::Backend;` /
//! `use openapp::prelude::*;` — the v0.1 stable boundary is the umbrella
//! crate alone (ARCH §3 + SA24 + SA25).
//!
//! ## Defect this pins
//!
//! `WindowConfig::backend` rustdoc (`openapp-platform/src/window.rs`)
//! advertises `WindowConfig::default().backend(Backend::Softbuffer)` as
//! the CPU opt-out, and the umbrella DOES gate the `.backend(_)` builder
//! (it re-exports `WindowConfig`). But the umbrella did NOT re-export
//! `Backend` (nor `resolve_backend` / `ResolvedBackend` / `DeviceHandle`),
//! so `use openapp::prelude::*; WindowConfig::default().backend(Backend::Softbuffer)`
//! failed with E0433 — the documented opt-out did not compile for examples,
//! which depend ONLY on the umbrella.
//!
//! ## Compilation IS the assertion (band-aid-immune)
//!
//! Each symbol below resolves through the umbrella's `pub use` chain to the
//! PRODUCTION definitions in `openapp_platform` (the `Backend` enum at the
//! crate root, the `resolve_backend` election fn, its `ResolvedBackend`
//! result, and the `DeviceHandle` payload). The `.backend(Backend::Softbuffer)`
//! call exercises the REAL `WindowConfig::backend` builder consuming the REAL
//! `Backend` enum — not a local re-declaration. If a future rename / removal
//! regresses umbrella reachability, this file fails to compile before it ships.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp::*;

/// Top-level tier: `openapp::Backend` (+ the election surface) is nameable,
/// and the documented `.backend(Backend::Softbuffer)` opt-out compiles
/// against the REAL `WindowConfig` builder.
#[test]
fn seam_umbrella_reachability_backend_toplevel_compiles() {
    // The `Backend` enum + its documented `Softbuffer` arm — the CPU opt-out.
    let _: openapp::Backend = openapp::Backend::Softbuffer;
    let _: openapp::Backend = openapp::Backend::Auto;
    let _: openapp::Backend = openapp::Backend::Metal;

    // The EXACT documented opt-out (window.rs rustdoc): a builder chain that
    // moves the real `Backend` value INTO the real `WindowConfig::backend`
    // method. If `Backend` were a local copy this would type-mismatch the
    // production `backend(b: Backend)` signature; it resolves only because the
    // re-export points at the SAME enum the builder consumes.
    let _cfg: openapp::WindowConfig =
        openapp::WindowConfig::default().backend(openapp::Backend::Softbuffer);

    // The election surface re-exported for completeness (R1 — ONE election
    // shape): the pure `resolve_backend` fn, its `ResolvedBackend` result,
    // and the `DeviceHandle` device-init payload. Calling the REAL fn binds
    // the REAL result type — `resolve_backend` is generic over the
    // `impl FnOnce() -> Option<DeviceHandle>` init seam, so we exercise it
    // with a genuine closure rather than a (non-existent) fn-pointer shape.
    let resolved: openapp::ResolvedBackend =
        openapp::resolve_backend(openapp::Backend::Softbuffer, || {
            Some(openapp::DeviceHandle::default())
        });
    fn _takes_resolved(_: &openapp::ResolvedBackend) {}
    _takes_resolved(&resolved);
    fn _takes_device_handle(_: &openapp::DeviceHandle) {}
    _takes_device_handle(&openapp::DeviceHandle::default());
}

/// Prelude tier: the same surface resolves via `use openapp::prelude::*;`
/// alone — the canonical "minimum import chain" an example body uses.
#[test]
fn seam_umbrella_reachability_backend_prelude_compiles() {
    use openapp::prelude::*;
    fn _smoke() {
        // The documented opt-out, prelude-only imports (the example shape).
        let _cfg: WindowConfig = WindowConfig::default().backend(Backend::Softbuffer);
        let _: Backend = Backend::Auto;
        let _resolved: ResolvedBackend =
            resolve_backend(Backend::Softbuffer, || Some(DeviceHandle::default()));
        fn _takes_device_handle(_: &DeviceHandle) {}
        _takes_device_handle(&DeviceHandle::default());
    }
    let _: fn() = _smoke;
}
