//! Multi-window lifecycle — the window-close fan-out seam.
//!
//! Re-pointed by card api-leftovers-5 (policy P11): the public fn-pointer
//! registry `register_window_close_observer` is gone. Pins:
//!
//! - [`openapp_platform::window_closed`] — the app door, an
//!   `Event<WindowId>`: each subscription sees each close exactly ONCE, in
//!   close order, delivered by the signal flush (never inside the teardown),
//!   and a handler may re-enter the window system (`request_window_close`
//!   defers through the per-thread queue). Subscribing twice is two
//!   subscriptions, explicitly — the old best-effort fn-pointer dedup and its
//!   "observers must tolerate a double call" caveat are gone from the app API.
//! - `openapp_platform::__private::register_window_close_hook` — the
//!   framework's synchronous hook (workspace-only, outside semver), still
//!   idempotent per fn pointer and run inside the teardown.
//! - the teardown fan-out (driven here via the __test-support notify — the
//!   exact call `OpenAppHandler::teardown_window` makes on BOTH the
//!   OS-initiated `CloseRequested` arm and the programmatic
//!   `WindowHandle::close` / `request_window_close` drain).
//! - [`openapp_platform::request_window_close`] enqueues a close-by-id on the
//!   same per-thread deferred queue `WindowHandle::close` uses.
//!
//! Per-thread state; nextest's process-per-test model keeps it fresh.
//!
//! `#![cfg(feature = "__test-support")]` per the crate's own
//! integration-test pattern (`behav_p61_window_config_position.rs`):
//! the notify / pending-count accessors are test-support-gated, and
//! workspace-unified builds (the real nextest gate) activate the
//! feature via the downstream dev-deps.

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use openapp_platform::window::{
    notify_window_close_observers_for_test_support, pending_close_count_for_test_support,
};
use openapp_platform::{request_window_close, window_closed, WindowId};
use openapp_signals::SignalRuntime;

static OBSERVED_COUNT: AtomicU64 = AtomicU64::new(0);
static LAST_OBSERVED_RAW: AtomicU64 = AtomicU64::new(0);

fn recording_hook(id: WindowId) {
    OBSERVED_COUNT.fetch_add(1, Ordering::SeqCst);
    LAST_OBSERVED_RAW.store(id.raw().get(), Ordering::SeqCst);
}

fn wid(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).unwrap())
}

fn recorder() -> (Rc<RefCell<Vec<u64>>>, impl Fn(&WindowId) + 'static) {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = seen.clone();
    (seen, move |id: &WindowId| {
        sink.borrow_mut().push(id.raw().get())
    })
}

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=mechanism-witness; mechanism=framework-close-hook-registration-is-idempotent-and-fanout-fires-once-per-close
#[test]
fn framework_hook_registers_idempotently_and_fires_once_per_close() {
    // Double registration of the same fn keeps a single entry.
    openapp_platform::__private::register_window_close_hook(recording_hook);
    openapp_platform::__private::register_window_close_hook(recording_hook);

    notify_window_close_observers_for_test_support(wid(7));
    assert_eq!(
        OBSERVED_COUNT.load(Ordering::SeqCst),
        1,
        "a doubly-registered hook must fire ONCE per close \
         (registration is idempotent by fn pointer)"
    );
    assert_eq!(
        LAST_OBSERVED_RAW.load(Ordering::SeqCst),
        7,
        "the hook runs inside the teardown, synchronously"
    );

    // Every close notifies again.
    notify_window_close_observers_for_test_support(wid(9));
    assert_eq!(OBSERVED_COUNT.load(Ordering::SeqCst), 2);
    assert_eq!(LAST_OBSERVED_RAW.load(Ordering::SeqCst), 9);
}

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=mechanism-witness; mechanism=window-closed-event-delivers-each-close-once-in-order-on-the-flush
#[test]
fn window_closed_delivers_each_close_once_in_order_on_the_flush() {
    let (seen, record) = recorder();
    let _sub = window_closed().subscribe(record);

    notify_window_close_observers_for_test_support(wid(7));
    notify_window_close_observers_for_test_support(wid(9));
    assert!(
        seen.borrow().is_empty(),
        "delivery rides the signal flush, never the teardown itself"
    );
    SignalRuntime::flush();
    assert_eq!(*seen.borrow(), [7, 9], "each close once, in close order");

    SignalRuntime::flush();
    assert_eq!(
        *seen.borrow(),
        [7, 9],
        "a second flush re-delivers nothing (guaranteed once)"
    );

    // Every call returns a handle to the same per-thread event.
    assert_eq!(window_closed().id(), window_closed().id());
}

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=mechanism-witness; mechanism=two-subscriptions-each-see-each-close-once-and-a-dropped-one-sees-none
//
// The old doc's caveat — best-effort dedup by fn address, so an observer had to
// tolerate a double call — is replaced by an explicit contract: subscribing
// twice holds two subscriptions, each sees each close exactly once, and a
// dropped subscription sees nothing.
#[test]
fn each_subscription_sees_each_close_once_and_a_dropped_one_sees_none() {
    let (first, record_first) = recorder();
    let (second, record_second) = recorder();
    let (dropped, record_dropped) = recorder();
    let _a = window_closed().subscribe(record_first);
    let _b = window_closed().subscribe(record_second);
    drop(window_closed().subscribe(record_dropped));

    notify_window_close_observers_for_test_support(wid(11));
    SignalRuntime::flush();
    assert_eq!(*first.borrow(), [11]);
    assert_eq!(*second.borrow(), [11]);
    assert!(
        dropped.borrow().is_empty(),
        "dropping the subscription unsubscribes"
    );
}

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=mechanism-witness; mechanism=a-close-handler-may-re-enter-the-window-system-through-the-deferred-queue
//
// The defer-through-queue property the old observer doc promised, now on the
// Event door: a handler that requests another close does not re-enter the
// teardown — the request is queued for the next drain.
#[test]
fn a_close_handler_may_request_another_close_through_the_queue() {
    let handled = Rc::new(RefCell::new(0));
    let count = handled.clone();
    let _sub = window_closed().subscribe(move |id: &WindowId| {
        *count.borrow_mut() += 1;
        if id.raw().get() == 5 {
            request_window_close(wid(6));
        }
    });
    assert_eq!(pending_close_count_for_test_support(), 0);
    notify_window_close_observers_for_test_support(wid(5));
    SignalRuntime::flush();
    assert_eq!(*handled.borrow(), 1, "the handler ran once");
    assert_eq!(
        pending_close_count_for_test_support(),
        1,
        "the re-entrant close is QUEUED for the next drain, not run inside the handler"
    );
}

// SEAM-TEST-TAXONOMY: cell=D8 × L2; kind=structural-tripwire; mechanism=windowhandle-close-must-not-eagerly-remove-the-registry-entry
//
// The geometry-save asymmetry fix: `WindowHandle::close` used to remove
// its `RuntimeWindows` entry at CALL time, which blinded the App's
// `on_window_close` SAVE arm at drain time (`outer_position()` resolved
// `None` — the live-frame read goes through that registry), so
// handle-initiated closes silently skipped the geometry save while
// `request_window_close` ones persisted. The registry entry is now
// removed only by the canonical drain-time teardown.
//
// A live-window behavioral witness needs a real winit window (the
// production `outer_position` arm), so this pins the mechanism at the
// source layer instead — the same stripped-source idiom
// `spec_red_window_close_contract.rs` uses for handler internals: the
// body of `pub fn close(self)` must NOT touch `windows.remove`.
#[test]
fn close_body_does_not_eagerly_remove_the_registry_entry() {
    let src = std::fs::read_to_string(format!("{}/src/window.rs", env!("CARGO_MANIFEST_DIR")))
        .expect("read window.rs");
    // Extract `pub fn close(self)`'s brace-matched body.
    let sig = src.find("pub fn close(self)").expect("close() present");
    let open = src[sig..].find('{').expect("body opens") + sig;
    let mut depth = 0usize;
    let mut end = open;
    for (i, ch) in src[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = open + i;
                    break;
                }
            }
            _ => {}
        }
    }
    let body = &src[open..=end];
    assert!(
        !body.contains("windows.remove"),
        "WindowHandle::close must NOT eagerly remove its RuntimeWindows \
         entry — the drain-time teardown owns the removal so the App's \
         on_window_close geometry-SAVE arm can still read the live frame \
         (outer_position) off a stashed handle. Re-adding the eager \
         removal re-opens the handle-close-skips-save asymmetry."
    );
    assert!(
        body.contains("CLOSE_DEFERRED_QUEUE"),
        "sanity: close() still signals the handler (ledger #3)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=mechanism-witness; mechanism=request-window-close-enqueues-on-the-deferred-close-queue
#[test]
fn request_window_close_enqueues_a_close_request() {
    assert_eq!(pending_close_count_for_test_support(), 0);
    request_window_close(wid(42));
    assert_eq!(
        pending_close_count_for_test_support(),
        1,
        "request_window_close must enqueue on the same deferred-close \
         queue WindowHandle::close uses (drained by the handler's \
         about_to_wait tick)"
    );
    // A second request for the same id is allowed (stale ids are
    // documented no-ops at drain time).
    request_window_close(wid(42));
    assert_eq!(pending_close_count_for_test_support(), 2);
}
