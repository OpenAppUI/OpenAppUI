//! SPEC-RED witnesses for untestable-band inspection ledger #9
//! (docs/openapp-platform-deficiency.md, "Verified production bugs"):
//!
//! > **`find_bar()` minted before window materialization is permanently
//! > severed** — snapshots FIND_BAR_STATES once at construction
//! > (`find_bar.rs:218-223`) unlike every other per-call-resolving handle
//! > method; show/hide/toggle silently no-op forever.
//!
//! # Mechanism
//!
//! `FindBarController::new` (src/find_bar.rs:218-223) resolves the
//! per-window state registry exactly ONCE, at construction, into a
//! `Weak<FindBarState>`:
//!
//! ```text
//! let state = find_bar_state_for(window_id)
//!     .map(|s| Rc::downgrade(&s))
//!     .unwrap_or_default();          // <- Weak::default(): can NEVER upgrade
//! ```
//!
//! If the controller is minted before the window's runtime registers its
//! state (via `register_find_bar_state`, which `openapp_widget::Runtime::new`
//! calls during the deferred `about_to_wait` materialization drain), the
//! controller holds `Weak::default()` — a weak that did not come from any
//! `Rc` and therefore fails `upgrade()` FOREVER, even after registration
//! happens. `show()` / `hide()` / `toggle()` silently no-op for the life of
//! the controller.
//!
//! # The documented contract these tests assert
//!
//! `WindowHandle::open`'s rustdoc (src/window.rs:642-652) promises the
//! recover-after-materialization semantic for handle methods: they "may
//! silently no-op **until** the OS window has been materialized on the next
//! event-loop tick — they look up the handle's id in the runtime registry"
//! per call. `focus()`, `set_title()`, `request_redraw()`,
//! `set_cursor_icon()`, `set_ime_cursor_area()` all do exactly that
//! (re-resolve on every call) and so recover once the window exists.
//! `find_bar()` is the lone exception: the mint-time snapshot makes the
//! pre-materialization window PERMANENT. A user who writes the natural
//!
//! ```text
//! let handle = WindowHandle::open(config)?;
//! let find = handle.find_bar();          // minted before the next tick
//! // ... later, long after the window materialized ...
//! find.show();                           // silently does nothing, forever
//! ```
//!
//! gets a dead controller with no error and no recovery path.
//!
//! # Fix shape (what greens these tests)
//!
//! `FindBarController` must bind to the REGISTERED per-window state at call
//! time like every other `WindowHandle` method — e.g. re-resolve
//! `find_bar_state_for(self.window_id)` per method call (or re-resolve when
//! the cached `Weak` fails to upgrade, then retry). Greening by mutating the
//! test, pre-registering state earlier in the test, or special-casing a
//! test-only hook is NOT the fix: the assert must pass with the production
//! mint-then-register order below.
//!
//! # Test shape
//!
//! BEHAVIORAL RED — the inverse order of the GREEN inline test
//! `for_window_binds_registered_state_and_drives_visibility`
//! (src/find_bar.rs inline tests): mint FIRST (unregistered), THEN register
//! (as `Runtime::new` would), then drive the controller and assert the
//! REGISTERED visible signal + command queue react. Each test carries a
//! late-minted CONTROL controller proving the registry/harness is sound, so
//! the only variable is mint order.
//!
//! `FindBarController::for_window(id)` is the public entry and delegates to
//! the same crate-private `FindBarController::new(id)` that
//! `WindowHandle::find_bar` calls (src/window.rs:788-790), so these tests
//! exercise the identical construction path without needing a real window.
//!
//! # Thread discipline
//!
//! `openapp-signals` pins its runtime to the first-touching thread, and
//! `FIND_BAR_STATES` is a thread-local — so ALL signal/registry touches are
//! routed through one singleton worker thread (`on_main`, mirrored from the
//! src/find_bar.rs inline-test harness). This file is its own integration
//! binary; nothing here touches signals from cargo's test threads directly.

use std::num::NonZeroU64;

use openapp_platform::find_bar::{
    register_find_bar_state, unregister_find_bar_state, FindBarCommand,
};
use openapp_platform::window::WindowId;
use openapp_platform::FindBarController;
use openapp_signals::Signal;

// ─────────────────────────────────────────────────────────────────────────
// Singleton-worker harness (signals thread-pin discipline)
// ─────────────────────────────────────────────────────────────────────────
//
// Mirrors `openapp_platform::find_bar::tests_support::on_main` (which is
// `cfg(test)`-private to the lib target and thus invisible here): one shared
// worker thread is the sole toucher of openapp-signals state and of the
// thread-local FIND_BAR_STATES registry. Jobs serialize through a channel,
// so the three tests below never interleave registry access.
mod on_main_support {

    /// Run `f` on the singleton worker thread and return its result,
    /// propagating panics to the calling test thread.
    pub(crate) use openapp_test_worker::on_main;
}

use on_main_support::on_main;

/// Distinct per-test ids: RED tests panic before their `unregister` cleanup
/// runs, so sharing an id across tests would cross-contaminate the
/// thread-local registry.
fn test_window_id(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).expect("test window id is non-zero"))
}

/// The registered deferred-command queue handle, as returned by
/// `register_find_bar_state` (aliased to keep signatures readable).
type CommandQueue = std::rc::Rc<std::cell::RefCell<Vec<FindBarCommand>>>;

/// Register fresh per-window state for `id` exactly the way
/// `openapp_widget::Runtime::new` does (same seam the GREEN inline tests
/// use), returning the visible signal + the registered command queue.
fn materialize_window_state(id: WindowId, initially_visible: bool) -> (Signal<bool>, CommandQueue) {
    let visible = Signal::new(initially_visible);
    let search_text: Signal<String> = Signal::new(String::new());
    let queue = register_find_bar_state(id, visible.clone(), search_text);
    (visible, queue)
}

// SPEC-RED(ledger #9): a FindBarController minted BEFORE the window's state
// registration must recover once the window materializes — show() must flip
// the REGISTERED visible signal and enqueue FindBarCommand::Show, exactly as
// WindowHandle::open's rustdoc promises for handle methods ("silently no-op
// UNTIL the OS window has been materialized", window.rs:642-652). Today
// find_bar.rs:218-223 snapshots Weak::default() once and show() no-ops
// forever -> this test FAILS at the `visible.get()` assert below.
// SEAM-TEST-TAXONOMY: cell=window-lifecycle × deferred-materialization; kind=spec-red-witness; mechanism=FindBarController minted pre-registration re-binds to the registered FindBarState so show() drives the registered visible signal + command queue after materialization
#[test]
fn find_bar_minted_before_registration_recovers_show_after_materialization() {
    on_main(|| {
        let id = test_window_id(901);

        // 1. Mint FIRST — the window is NOT yet materialized (no runtime
        //    has registered state). This is the natural production order:
        //    `WindowHandle::open(config)?.find_bar()` runs before the next
        //    event-loop tick's deferred-creation drain calls Runtime::new.
        let early = FindBarController::for_window(id);

        // 2. NOW the window materializes: register per-window state the
        //    way Runtime::new does.
        let (visible, queue) = materialize_window_state(id, false);

        // 3. CONTROL (GREEN today): a controller minted AFTER registration
        //    drives the registered state. If THIS fails the harness is
        //    broken — the bug under test is the EARLY controller below.
        let late = FindBarController::for_window(id);
        late.show();
        assert!(
            visible.get(),
            "CONTROL: a post-registration controller must drive the \
             registered visible signal (this is the existing GREEN \
             for_window_binds_registered_state_and_drives_visibility \
             behavior); if this fails the test harness is unsound"
        );
        late.hide();
        assert!(
            !visible.get(),
            "CONTROL: post-registration hide() must reset visible=false"
        );
        queue.borrow_mut().clear();

        // 4. SPEC-RED: the EARLY controller must ALSO drive the registered
        //    state now that the window exists.
        early.show();
        assert!(
            visible.get(),
            "ledger #9: show() on a FindBarController minted BEFORE window \
             materialization must flip the REGISTERED visible signal once \
             registration has happened — WindowHandle::open's rustdoc \
             (window.rs:642-652) promises handle methods no-op only UNTIL \
             materialization, and every other WindowHandle method \
             (focus/set_title/request_redraw/set_cursor_icon/\
             set_ime_cursor_area) re-resolves its registry per call. \
             FindBarController::new (find_bar.rs:218-223) instead snapshots \
             FIND_BAR_STATES once into Weak::default() and never re-resolves, \
             so this show() silently no-ops forever. FIX: bind to the \
             registered state at CALL time (re-resolve find_bar_state_for \
             per method, or re-resolve when the cached Weak fails to \
             upgrade) — do NOT green this by reordering the test's \
             mint/register steps"
        );
        assert_eq!(
            queue.borrow().as_slice(),
            &[FindBarCommand::Show],
            "ledger #9: the recovered show() must also enqueue \
             FindBarCommand::Show on the REGISTERED command queue (the \
             runtime's dispatch_event drain is what actually surfaces the \
             overlay) — flipping only the signal without reaching the \
             registered queue is NOT a fix"
        );

        unregister_find_bar_state(id);
    });
}

// SPEC-RED(ledger #9): same severed-snapshot defect via the toggle() path —
// the ledger pins "show/hide/toggle silently no-op forever", so the witness
// covers the whole method family, not just show(). FAILS today at the
// `visible.get()` assert (toggle() upgrades Weak::default(), fails, no-ops).
// SEAM-TEST-TAXONOMY: cell=window-lifecycle × deferred-materialization; kind=spec-red-witness; mechanism=pre-registration-minted FindBarController toggle() reaches the registered state after materialization (Show enqueued from hidden state)
#[test]
fn find_bar_minted_before_registration_recovers_toggle_after_materialization() {
    on_main(|| {
        let id = test_window_id(902);

        // Mint first (unregistered), then materialize hidden state.
        let early = FindBarController::for_window(id);
        let (visible, queue) = materialize_window_state(id, false);

        // CONTROL (GREEN today): registry sound for a late mint.
        let late = FindBarController::for_window(id);
        assert!(
            !late.visible_signal().get(),
            "CONTROL: freshly-registered state starts hidden"
        );

        // SPEC-RED: toggle() from hidden must show via the registered state.
        early.toggle();
        assert!(
            visible.get(),
            "ledger #9: toggle() on a FindBarController minted BEFORE the \
             window's state registration must flip the REGISTERED visible \
             signal true (hidden -> shown) once the window has materialized. \
             Today the mint-time FIND_BAR_STATES snapshot \
             (find_bar.rs:218-223) leaves the controller holding \
             Weak::default(), so toggle() — like show() and hide() — \
             silently no-ops forever. FIX: resolve the registered state at \
             call time like every other per-call-resolving WindowHandle \
             method"
        );
        assert_eq!(
            queue.borrow().as_slice(),
            &[FindBarCommand::Show],
            "ledger #9: the recovered toggle() (from hidden) must enqueue \
             FindBarCommand::Show on the REGISTERED command queue so the \
             runtime drain surfaces the overlay"
        );

        unregister_find_bar_state(id);
    });
}

// SPEC-RED(ledger #9): same severed-snapshot defect via the hide() path —
// state is materialized already-visible (the Cmd+F dispatcher path can have
// surfaced the bar before user code calls hide()); the early-minted
// controller's hide() must dismiss it. FAILS today at the `!visible.get()`
// assert (hide() upgrades Weak::default(), fails, no-ops; the bar stays up).
// SEAM-TEST-TAXONOMY: cell=window-lifecycle × deferred-materialization; kind=spec-red-witness; mechanism=pre-registration-minted FindBarController hide() reaches the registered state after materialization (visible flips false + Hide enqueued)
#[test]
fn find_bar_minted_before_registration_recovers_hide_after_materialization() {
    on_main(|| {
        let id = test_window_id(903);

        // Mint first (unregistered), then materialize VISIBLE state — as if
        // the runtime's Cmd+F path already surfaced the bar.
        let early = FindBarController::for_window(id);
        let (visible, queue) = materialize_window_state(id, true);

        // CONTROL (GREEN today): the registered state is visible and a
        // late-minted controller observes it.
        let late = FindBarController::for_window(id);
        assert!(
            late.visible_signal().get(),
            "CONTROL: a post-registration controller must observe the \
             registered visible=true state"
        );

        // SPEC-RED: the early controller's hide() must dismiss the bar.
        early.hide();
        assert!(
            !visible.get(),
            "ledger #9: hide() on a FindBarController minted BEFORE the \
             window's state registration must flip the REGISTERED visible \
             signal false once the window has materialized — otherwise user \
             code holding the natural `open().find_bar()` controller can \
             never programmatically dismiss the FindBar. Today the \
             construction-time snapshot (find_bar.rs:218-223) holds \
             Weak::default() and hide() silently no-ops forever. FIX: \
             per-call state resolution, matching WindowHandle::open's \
             documented no-op-only-UNTIL-materialization contract \
             (window.rs:642-652)"
        );
        assert_eq!(
            queue.borrow().as_slice(),
            &[FindBarCommand::Hide],
            "ledger #9: the recovered hide() must enqueue \
             FindBarCommand::Hide on the REGISTERED command queue so the \
             runtime drain dismisses the overlay"
        );

        unregister_find_bar_state(id);
    });
}
