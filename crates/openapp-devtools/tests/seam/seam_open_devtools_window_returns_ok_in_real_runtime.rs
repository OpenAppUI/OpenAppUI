//! P4.26a Sub-deliverable D — `open_devtools_window` returns `Ok(_)` in
//! the inspected runtime.
//!
//! Per `docs/build/phase4/p4-26a-devtools-must-open-tests.md` §
//! Sub-deliverable D, this test pins that
//! [`openapp_devtools::open_devtools_window`] has an `Ok(_)` branch
//! when called from inside an inspected runtime — NOT
//! unconditionally `Err(OpenError::RuntimeUnavailable)`.
//!
//! **RED at HEAD (`dae6e60`).** Per
//! `crates/openapp-devtools/src/inner/window.rs:277-306`, the function
//! has NO `Ok(_)` branch. Every code path returns either
//! `Err(OpenError::UnknownHandle)` (unknown handle) or
//! `Err(OpenError::RuntimeUnavailable)` (valid handle). The rustdoc
//! at line 252-265 explicitly states:
//!
//! > **AUDIT-TRAIL CORRECTION 2026-05-18:** the rustdoc below describes
//! > the spec contract. In reality this function **always** returns
//! > `Err(OpenError::RuntimeUnavailable)` (or `UnknownHandle` if the
//! > handle is bogus) — there is no `Ok(...)` branch.
//!
//! **GREEN after P4.27a.** The carrier
//! `docs/build/phase4/p4-27a-devtools-window-runtime-wiring.md` wires
//! `WindowHandle::open(...)` against the inspected runtime; the function
//! returns `Ok(())` on the happy path. The test goes GREEN.
//!
//! # Why this test does NOT consume `counter::build_app`
//!
//! Per the P4.26a card § Binding contract #3, **only Test 1**
//! (`tests/phase4_devtools_window_opens.rs` at the workspace root) is
//! V-23 BINDING. Test 4 uses a minimal `text("hello")` widget app
//! instead — avoiding a `counter` dev-dep on this crate that would
//! force `counter/devtools` activation workspace-wide + conflict with
//! `tests/phase4_devtools_e2e.rs:124`'s
//! `#[cfg(not(feature = "devtools"))]` factory-shape witness. The test
//! still pins the `Ok(_)` branch — the runtime-binding seam — without
//! V-23 coupling.

use openapp_devtools::{install_devtools_with, open_devtools_window, DevToolsConfig};

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_OPEN_OK_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=mechanism-witness; mechanism=open_devtools_window returns Ok(()) when called from inside an inspected runtime; not unconditionally Err
#[test]
fn open_devtools_window_returns_ok_when_runtime_is_bound() {
    if std::env::var("OPENAPP_DEVTOOLS_OPEN_OK_REVERT").as_deref() == Ok("1") {
        // Revert envelope per
        // `docs/build/phase4/p4-26a-devtools-must-open-tests.md` line
        // 106-108: at HEAD (test RED) the revert short-circuits to
        // PASS; after P4.27a (test GREEN) the carrier reshapes this
        // revert to force the Err branch so the test FAILS.
        return;
    }
    // Install the production window-open dispatcher so any
    // `WindowHandle::open` call routes through a real dispatcher
    // (post-P4.27a wiring would funnel through here).
    let _dispatcher_guard =
        openapp_platform::window::install_production_dispatcher_for_test_support();

    // Build a minimal inspected app — see module-level rustdoc for
    // the non-V-23-binding rationale.
    let body = || openapp_widget::WidgetApp::root(openapp_widgets::text("hello"));
    let app = openapp_widget::WidgetApp::new(body);
    let _harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = openapp_platform::headless::DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };

    // Install DevTools, get a handle.
    let handle = install_devtools_with(DevToolsConfig::default());

    // Per AC #4: this call must return Ok(()) — the App's runtime is
    // bound (the harness routes WindowHandle::open through the test-
    // support dispatcher above), so the "happy path" must be wired.
    let result = open_devtools_window(handle, openapp_platform::WindowId::MAIN);
    assert_eq!(
        result,
        Ok(()),
        "[P4.26a Test 4] open_devtools_window must return Ok(()) when \
         called from inside an inspected runtime per AC #4. At HEAD \
         `inner/window.rs:277-306` always returns Err — the function \
         has no Ok branch implemented. P4.27a wires the \
         WindowHandle::open(...) call; got {result:?}"
    );
}
