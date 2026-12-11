//! winit→AccessKit NSView pointer extraction shim.
//!
//! The cross-crate AccessKit publish wiring lives in
//! `openapp_widget::adapter_handle` (where it can hold the per-window
//! `Runtime` field directly + sit next to the channel-poll seam in
//! `accessibility_publish`). This module's job: extract the raw
//! `NSView *` pointer from a winit `Window` so the widget-crate
//! constructor can call `accesskit_macos::Adapter::new` with it.
//!
//! # Why the NSView extraction lives in `openapp-platform`
//!
//! `openapp-widget` does NOT depend on `winit` / `raw_window_handle`
//! (and cannot — `openapp-platform` depends on `openapp-widget` would
//! be a cycle). The NSView extraction needs those types, so the
//! extraction lives here; the resulting `*mut c_void` opaque pointer
//! crosses the crate boundary to
//! `openapp_widget::AdapterHandle::macos_from_ns_view` which constructs
//! the `accesskit_macos::Adapter`.
//!
//! # Lifetime / safety contract
//!
//! The returned pointer aliases the `NSView` owned by the supplied
//! `winit::Window`. Callers MUST ensure the `winit::Window` outlives
//! the resulting `accesskit_macos::Adapter` (the platform layer keeps
//! the `Rc<winit::Window>` in `OpenAppHandler::OwnedWindow.inner` for
//! the window's full lifetime; the adapter lives on the per-window
//! `Runtime` which the orchestrator drops at the same time via
//! `App::on_window_close`).

/// Extract the raw `NSView *` pointer from a `winit::Window`.
///
/// Returns `None` if the window's raw window handle is not an `AppKit`
/// variant (should not happen on macOS — would signal a winit
/// regression). The caller treats `None` as "fall back to noop
/// adapter" per the safe-fail discipline.
///
/// # Safety
///
/// The returned pointer is borrowed from the winit window for the
/// duration of the window's lifetime. Callers must not retain the
/// pointer past the winit window's drop.
pub(crate) fn ns_view_ptr_from_winit(
    window: &winit::window::Window,
) -> Option<*mut std::ffi::c_void> {
    use winit::raw_window_handle::HasWindowHandle;
    let handle = match window.window_handle() {
        Ok(h) => h,
        Err(e) => {
            log::error!("[P4.4-fix1] ns_view_ptr_from_winit: window.window_handle() failed ({e})");
            return None;
        }
    };
    ns_view_ptr_from_raw_handle(handle.as_raw())
}

/// Decide the `NSView *` extraction from a `RawWindowHandle` value.
///
/// This is the load-bearing match (the `AppKit => Some(ptr)` /
/// `other => None` decision) hoisted out of [`ns_view_ptr_from_winit`]
/// so it is exercisable WITHOUT a live `winit::EventLoop`.
///
/// # Why this hoist exists
///
/// `winit::EventLoop::new` is **macOS-main-thread-only** (it panics on a
/// worker thread; see `tests/window_smoke.rs`'s `#[ignore]`'d real-window
/// test). `cargo test` runs every test body on a libtest worker thread,
/// so a *real* `winit::Window` (and therefore the
/// [`ns_view_ptr_from_winit`] entry point) is **structurally
/// unreachable** under `cargo test` on macOS. A `RawWindowHandle::AppKit`
/// VALUE, by contrast, is constructible directly from a `NonNull` pointer
/// (`raw_window_handle::AppKitWindowHandle::new`) with no event loop.
/// Hoisting the match lets the T2 witness drive the REAL extraction
/// decision (AppKit-arm → `Some(non-null)`; other-arm → `None`) and lets
/// the mutation (make the AppKit arm return `None`, or route AppKit
/// into the catch-all) genuinely re-RED it — neither of which a
/// substring grep over source (forbidden by the TEST DOCTRINE) could do.
///
/// Behavior is byte-identical to the prior inline match;
/// [`ns_view_ptr_from_winit`] simply delegates here.
pub(crate) fn ns_view_ptr_from_raw_handle(
    raw: winit::raw_window_handle::RawWindowHandle,
) -> Option<*mut std::ffi::c_void> {
    use winit::raw_window_handle::RawWindowHandle;
    match raw {
        RawWindowHandle::AppKit(appkit) => Some(appkit.ns_view.as_ptr()),
        other => {
            log::error!("[P4.4-fix1] ns_view_ptr_from_winit: expected AppKit, got {other:?}");
            None
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=P4.9.5 ax-mac-2 × L7; kind=mechanism-witness; mechanism=ns_view_ptr_from_raw_handle (the real RawWindowHandle match hoisted from ns_view_ptr_from_winit) returns Some(non-null NSView *) for a RawWindowHandle::AppKit value and None for a non-AppKit variant — the extraction shim's load-bearing decision (S7), driven WITHOUT a live winit EventLoop (macOS-main-thread-only under cargo test).
#[cfg(test)]
mod tests {
    use super::ns_view_ptr_from_raw_handle;
    use std::ptr::NonNull;
    use winit::raw_window_handle::{AppKitWindowHandle, RawWindowHandle, UiKitWindowHandle};

    // ── T2 — ns_view_ptr extraction returns Some(non-null) for an AppKit
    //    window (the production extraction decision, S7). ─────────────────
    //
    // **Home deviation (D5 resolution).** The P4.9.5 card names this
    // witness `crates/openapp-platform/tests/ns_view_ptr_extraction.rs`
    // (an integration test). That home is infeasible for TWO independent
    // reasons resolved in-card: (1) `ns_view_ptr_from_winit` /
    // `ns_view_ptr_from_raw_handle` are `pub(crate)`, which an integration
    // test cannot reach; (2) the card's literal shape ("build a real
    // `winit::Window`, call the shim") cannot run under `cargo test` on
    // macOS because `winit::EventLoop::new` is main-thread-only and panics
    // on the libtest worker thread (the same reason `window_smoke.rs`'s
    // real-window test is `#[ignore]`'d). The honest, load-bearing
    // resolution is this in-crate unit test over the REAL extraction
    // match (hoisted to `ns_view_ptr_from_raw_handle`), driving a
    // `RawWindowHandle::AppKit` VALUE built from a `NonNull` pointer with
    // no event loop. The witness is the returned `Option<*mut c_void>`,
    // never a source grep.

    /// **Mutation that re-REDs this witness:** in
    /// `ns_view_ptr_from_raw_handle` change the AppKit arm
    /// `RawWindowHandle::AppKit(appkit) => Some(appkit.ns_view.as_ptr())`
    /// to `=> None` (or fold AppKit into the catch-all `other => None`).
    /// Then the assertion below (`Some` + non-null) FAILS. Restore → GREEN.
    /// This proves the test reads the real winit→AppKit extraction
    /// decision, not a constant.
    #[test]
    fn ns_view_ptr_extraction_returns_some_for_appkit_window() {
        // A sentinel NSView pointer. `ns_view_ptr_from_raw_handle` never
        // dereferences it — it only forwards the pointer the AppKit handle
        // carries — so a non-null sentinel exercises the real arm safely.
        let sentinel: *mut std::ffi::c_void = 0xDEAD_BEEF as *mut std::ffi::c_void;
        let ns_view = NonNull::new(sentinel).expect("sentinel is non-null by construction");
        let raw = RawWindowHandle::AppKit(AppKitWindowHandle::new(ns_view));

        let extracted = ns_view_ptr_from_raw_handle(raw);

        let ptr = extracted.expect(
            "[P4.9.5 T2] ns_view_ptr_from_raw_handle must return Some(ptr) for a \
             RawWindowHandle::AppKit value (S7 — the production extraction shim's \
             AppKit arm). If None, the AppKit match arm has regressed (the AP#18 \
             mutation that re-REDs this test).",
        );
        assert!(
            !ptr.is_null(),
            "[P4.9.5 T2] extracted NSView pointer must be non-null; the AppKit handle \
             carried {sentinel:?} but the shim returned a null pointer."
        );
        assert_eq!(
            ptr, sentinel,
            "[P4.9.5 T2] extracted pointer must be exactly the NSView pointer the \
             AppKit raw-window-handle carried (the shim forwards `appkit.ns_view.as_ptr()` \
             verbatim, S7)."
        );
    }

    /// **T3-companion (cross-platform None-fallback at the extraction
    /// granularity).** The T3 witness pins the *install-arm* None-fallback
    /// (in `tests/ax_mac_adapter_outbound_leg.rs`); this unit asserts the
    /// EXTRACTION-level None arm the install arm depends on: a non-AppKit
    /// raw handle yields `None` (the shim's `other => None` arm, S7). It
    /// shares the mutation surface with the test above (folding
    /// AppKit into the catch-all would GREEN-swap the two arms).
    #[test]
    fn ns_view_ptr_extraction_returns_none_for_non_appkit_window() {
        // A UiKit (non-AppKit) raw handle — the `other =>` catch-all arm.
        // UiKit is an Apple variant distinct from AppKit, so it exercises
        // the "valid handle, wrong variant" fallback, not a parse failure.
        let uikit = UiKitWindowHandle::new(NonNull::new(0x1234 as *mut _).unwrap());
        let raw = RawWindowHandle::UiKit(uikit);

        assert!(
            ns_view_ptr_from_raw_handle(raw).is_none(),
            "[P4.9.5 T2-none] ns_view_ptr_from_raw_handle must return None for a \
             non-AppKit raw-window-handle (the `other => None` arm, S7) — this is the \
             extraction-level fallback the install arm's safe-fail (T3) relies on."
        );
    }
}
