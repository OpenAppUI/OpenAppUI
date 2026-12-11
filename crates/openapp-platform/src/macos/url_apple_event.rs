//! macOS `NSAppleEventManager` `kAEGetURL` Apple Event handler — the inbound-URL
//! route for OpenApp.
//!
//! # Why the Apple Event manager, NOT an `NSApplicationDelegate`
//!
//! winit 0.30 **already** installs its own `ApplicationDelegate` inside
//! `EventLoop::new()` (`winit` `event_loop.rs:240` `app.setDelegate(...)`), and
//! `-[NSApplication setDelegate:]` is a **single-slot** setter — a second
//! `NSApp.setDelegate(...)` REPLACES winit's delegate, whose
//! `applicationDidFinishLaunching:` is the load-bearing launch bootstrap (sets
//! `is_launched=true`, applies the activation policy, activates the app, gates
//! `dispatch_init_events`). So OpenApp must **never** call `NSApp.setDelegate` —
//! that would clobber winit's launch sequence and break the app on the real macOS
//! run path (the defect is invisible to `cargo check` + pure-logic CI tests; only
//! the manual witness catches it).
//!
//! The delegate-slot-independent inbound route is the **`NSAppleEventManager`
//! `kAEGetURL` Apple Event handler** — the original (predates
//! `application:openURLs:`) AppKit mechanism for inbound URLs. It registers a
//! handler on the shared `NSAppleEventManager` and does **not** contend for the
//! single NSApp delegate slot, so winit's delegate stays installed and intact while
//! OpenApp owns the inbound-URL handler.
//!
//! # Cross-crate ownership
//!
//! The inbound `Signal<Option<Url>>` and the `UrlService` trait live in
//! `openapp-platform-services` (a crate `openapp-platform` does **not** — and must
//! not — depend on; that would invert the dependency direction). So the parsed
//! `Url` reaches the service-owned signal through a **registration hook**, exactly
//! mirroring how `openapp-style::platform_bridge` registers a `Box<dyn Fn>` that
//! `openapp-platform` calls (`appearance.rs:511-521`) — only here the direction is
//! reversed: `openapp-platform` (this crate) exposes the sink slot, and the
//! consumer bridge (a crate that DOES depend on `openapp-platform`) registers a
//! closure that `Signal::set(Some(url))`s the service-owned signal. The handler is
//! a pure objc2 producer that never names `openapp-platform-services`.
//!
//! # Launch route (cold-launch buffering)
//!
//! A URL can arrive (the OS posts the `kAEGetURL` Apple Event) BEFORE any
//! subscriber / effect — and hence the sink — is installed. The handler is a
//! pure **producer**: each parsed URL goes to
//! [`crate::launch_routes::push_deep_link`], whose platform-neutral route
//! buffers it while no sink exists and drains the queue one URL per call once
//! the consumer registers ([`crate::launch_routes::bind_deep_links`]).
//! The route lives outside this module so the Windows producers feed the
//! same consumer.
//!
//! # One-per-flush (the load-bearing nuance — `signal.rs` coalescing)
//!
//! `Signal::set` coalesces to the **latest** value before a flush
//! (`crates/openapp-signals/src/signal.rs`), so N URLs arriving in one runloop
//! turn would collapse to the last one if the sink were called in a tight loop
//! without a flush between them. The sink the consumer bridge registers does exactly one
//! `Signal::set` per call; the producer's job is to call the sink **once per URL**.
//! A single `kAEGetURL` event carries one URL in its `keyDirectObject` param, and
//! the launch-queue drains one element per delivery. The
//! `seam_p5ps_url_deep_link_mock_to_signal.rs` ordered-`Vec` seam pins this.
//!
//! # Main-thread delivery is FREE by type
//!
//! The `NSAppleEventManager` dispatches the registered handler on the AppKit main
//! runloop, and `Signal<T>` is `!Send` / main-thread-pinned (`signal.rs`). So the
//! handler-callback → sink → `Signal::set` path is main-thread by construction
//! (delivered immediately on the main thread) — no channel-poll seam
//! (contrast FileSystem's worker-thread bridge). The route's sink +
//! queue are a main-thread `thread_local` in `crate::launch_routes`.
//!
//! # SAFETY
//!
//! This module bridges Rust → AppKit via `objc2 0.5` + `objc2-foundation 0.2`.
//! Every `unsafe { ... }` block carries a per-block `// SAFETY:` comment naming the
//! contract that makes it sound (Apple-documented behavior, lifetime rules, thread
//! safety), per the `crate::macos::mod.rs:1-23` discipline and modeled
//! byte-for-byte on the shipped `crate::macos::appearance::AppearanceObserver`
//! (`appearance.rs:83-178`).
//!
//! Bridges used:
//!
//! - `declare_class!` produces an `NSObject` subclass (NOT an
//!   `NSApplicationDelegate`) carrying a `handleGetURLEvent:withReplyEvent:`
//!   selector. The `NSAppleEventManager` dispatches this arbitrary selector — no
//!   protocol conformance is needed. The subclass is `MainThreadOnly` — the
//!   `NSAppleEventManager` delivers on the main thread (Apple-documented), so the
//!   type system + the runtime contract converge.
//! - `NSAppleEventManager::sharedAppleEventManager()` (objc2-foundation, the NEW
//!   `NSAppleEventManager` feature) — the shared manager singleton.
//! - `-[NSAppleEventManager setEventHandler:andSelector:forEventClass:andEventID:]`
//!   — registers the handler. NOT generated by objc2-foundation 0.2.2, so it is
//!   called via raw `msg_send!` (the codebase already uses raw `msg_send!` in
//!   `appearance.rs:164`). The manager does NOT retain the handler target, so the
//!   install stashes a process-lifetime `Retained<…>` in a `thread_local` exactly
//!   as `appearance.rs`'s `INSTALLED_OBSERVERS` does.
//! - `-[NSAppleEventDescriptor paramDescriptorForKeyword:]` — reads the
//!   `keyDirectObject` sub-descriptor off the event. NOT generated by
//!   objc2-foundation 0.2.2, so it is called via raw `msg_send_id!` (the `+0`
//!   autoreleased return + `@__retain_semantics Other` default semantics).
//! - `NSAppleEventDescriptor::stringValue() -> Option<Retained<NSString>>` (the
//!   bound NSString accessor, the already-enabled `NSString` feature) — reads the
//!   URL string for `url::Url::parse`.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use objc2::rc::Retained;
use objc2::{declare_class, msg_send, msg_send_id, mutability, sel, ClassType, DeclaredClass};
use objc2_foundation::{
    MainThreadMarker, NSAppleEventDescriptor, NSAppleEventManager, NSObject, NSObjectProtocol,
    NSString,
};
use std::cell::RefCell;

use url::Url;

/// `'GURL'` — `kInternetEventClass`, the Apple-Event **class** for inbound-URL
/// events. A big-endian four-char code (`OSType`/`FourCharCode` = `u32`); NOT
/// provided by objc2, so defined here. `b'G'=0x47 b'U'=0x55 b'R'=0x52 b'L'=0x4C`.
const K_INTERNET_EVENT_CLASS: u32 = 0x4755_524C;
/// `'GURL'` — `kAEGetURL`, the Apple-Event **id** (identical four-char code to the
/// class). NOT provided by objc2, so defined here.
const K_AE_GET_URL: u32 = 0x4755_524C;
/// `'----'` — `keyDirectObject`, the param keyword carrying the URL string in the
/// event descriptor. NOT provided by objc2, so defined here.
/// `b'-' = 0x2D` ×4.
const KEY_DIRECT_OBJECT: u32 = 0x2D2D_2D2D;

pub(crate) struct UrlAppleEventHandlerIvars {}

declare_class!(
    /// OpenApp-owned Apple-Event handler. Subclasses `NSObject` (NOT an
    /// `NSApplicationDelegate` — winit owns the single NSApp delegate slot) and
    /// carries a `handleGetURLEvent:withReplyEvent:` selector that the
    /// `NSAppleEventManager` dispatches for `kInternetEventClass`/`kAEGetURL`.
    /// Instances are OWNED by the process-lifetime [`INSTALLED_HANDLER`] registry
    /// (the `NSAppleEventManager` does NOT retain the handler target, so something
    /// Rust-side must keep the `Retained` alive — exactly the `appearance.rs`
    /// `INSTALLED_OBSERVERS` pattern).
    pub(crate) struct UrlAppleEventHandler;

    // SAFETY:
    // - Superclass `NSObject` has no subclassing requirements.
    // - `MainThreadOnly` matches the `NSAppleEventManager`'s documented
    //   main-thread delivery of the handler selector (it fires on the main
    //   runloop).
    // - `UrlAppleEventHandler` does NOT implement a custom `Drop`; the
    //   auto-generated dealloc drops the `RefCell<DeepLinkState>` ivar (and hence
    //   the boxed sink + the launch-queue) via Rust's normal ownership flow. In
    //   practice the handler is process-lifetime (held by INSTALLED_HANDLER), so
    //   dealloc runs only at process teardown.
    unsafe impl ClassType for UrlAppleEventHandler {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "OpenAppUrlAppleEventHandler";
    }

    impl DeclaredClass for UrlAppleEventHandler {
        type Ivars = UrlAppleEventHandlerIvars;
    }

    unsafe impl NSObjectProtocol for UrlAppleEventHandler {}

    unsafe impl UrlAppleEventHandler {
        /// The `NSAppleEventManager` calls this on the main thread when the OS
        /// posts a `kInternetEventClass`/`kAEGetURL` Apple Event (the `myapp://…`
        /// deep-link path). The event's `keyDirectObject` param carries the URL
        /// string; we read it via `paramDescriptorForKeyword:` →
        /// `stringValue()`, parse it with `url::Url::parse`, and deliver it to the
        /// sink (or buffer it in the launch-queue if no sink is registered yet).
        /// A nil param, a nil string, or a malformed URL is logged and skipped —
        /// never panicked (the runloop-panic discipline, mirroring
        /// `appearance.rs`'s defensive arms).
        ///
        /// (winit's delegate is untouched — this handler is the inbound URL route,
        /// coexisting with winit's launch bootstrap.)
        #[method(handleGetURLEvent:withReplyEvent:)]
        fn handle_get_url_event(
            &self,
            event: &NSAppleEventDescriptor,
            _reply: &NSAppleEventDescriptor,
        ) {
            let Some(parsed) = parse_url_from_event(event) else {
                // Defensive: a nil param / nil string / malformed URL is skipped,
                // not a panic (the runloop must not abort on a hostile or
                // unexpected open). `parse_url_from_event` already logged the
                // reason.
                return;
            };
            self.deliver(parsed);
        }
    }
);

impl UrlAppleEventHandler {
    /// Construct a new handler with an empty sink + launch-queue. Main-thread
    /// only (the `MainThreadOnly` class requires a `MainThreadMarker` to alloc).
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>();
        let this = this.set_ivars(UrlAppleEventHandlerIvars {});
        // TESTED-BY: openapp-platform::macos_apple_events::gurl_event_dispatches_through_the_installed_handler
        // SAFETY: `init` on `Allocated<Self>` is the canonical objc2 construction
        // pattern; the ivars are populated via `set_ivars` immediately above,
        // satisfying the `DeclaredClass::Ivars` contract. The returned
        // `Retained<Self>` carries a +1 retain count owned by the caller (stashed
        // in INSTALLED_HANDLER).
        unsafe { msg_send_id![super(this), init] }
    }

    /// Deliver one parsed `Url`: straight to the sink if one is registered, else
    /// buffer it in the launch-queue (cold-launch path). The sink is called WHILE
    /// holding only an immutable borrow of the sink slot — safe because a
    /// well-behaved sink does not re-enter the handler (it merely `Signal::set`s).
    fn deliver(&self, url: Url) {
        crate::launch_routes::push_deep_link(url);
    }
}

/// Extract one `url::Url` from a `kAEGetURL` event descriptor: read the
/// `keyDirectObject` param descriptor, its `stringValue()`, then `Url::parse`.
/// Returns `None` (and logs) for a nil param, a nil string, or a string
/// `url::Url::parse` rejects — the defensive arm the runloop callback skips over
/// rather than panicking.
fn parse_url_from_event(event: &NSAppleEventDescriptor) -> Option<Url> {
    // TESTED-BY: openapp-platform::macos_apple_events::gurl_event_dispatches_through_the_installed_handler
    // SAFETY:
    // - `event` is the live `NSAppleEventDescriptor` the `NSAppleEventManager`
    //   handed the handler (valid for the callback body).
    // - `paramDescriptorForKeyword:` is NOT generated by objc2-foundation 0.2.2,
    //   so it is called via raw `msg_send_id!`. It returns the `keyDirectObject`
    //   sub-descriptor as an autoreleased (`+0`) `Option<Retained<…>>` — the
    //   default `@__retain_semantics Other` `msg_send_id!` semantics (retain +
    //   autorelease-balanced) are correct for this `-0` return. The arg is the
    //   `OSType` (u32) FourCharCode keyword.
    let param: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send_id![event, paramDescriptorForKeyword: KEY_DIRECT_OBJECT] };
    let Some(param) = param else {
        log::warn!(
            "openapp-platform::macos::url_apple_event: kAEGetURL event had no \
             keyDirectObject param; skipping a delivered deep-link URL"
        );
        return None;
    };
    // TESTED-BY: openapp-platform::macos_apple_events::gurl_event_dispatches_through_the_installed_handler
    // SAFETY: `stringValue()` IS the bound objc2-foundation accessor (gated by the
    // already-enabled `NSString` feature); it returns the descriptor's string form
    // as `Option<Retained<NSString>>` (nil for a non-string descriptor). The
    // receiver `param` is a live `Retained<NSAppleEventDescriptor>` just obtained.
    let url_ns: Retained<NSString> = match unsafe { param.stringValue() } {
        Some(s) => s,
        None => {
            log::warn!(
                "openapp-platform::macos::url_apple_event: keyDirectObject \
                 stringValue() was nil; skipping a delivered deep-link URL"
            );
            return None;
        }
    };
    let s = url_ns.to_string();
    match Url::parse(&s) {
        Ok(u) => Some(u),
        Err(e) => {
            log::warn!(
                "openapp-platform::macos::url_apple_event: failed to parse \
                 delivered deep-link URL {s:?}: {e}; skipping"
            );
            None
        }
    }
}

thread_local! {
    /// Main-thread registry holding the single installed [`UrlAppleEventHandler`]
    /// alive for the process. The `NSAppleEventManager` does NOT retain the
    /// handler target, so without this the `Retained` would release at the end of
    /// [`install_url_apple_event_handler`] and the handler would dealloc out from
    /// under the manager. A `thread_local` (not a `OnceLock`) because
    /// `Retained<UrlAppleEventHandler>` is `!Send` and the whole inbound route is
    /// main-thread-only — exactly the `appearance.rs` `INSTALLED_OBSERVERS`
    /// rationale. Holds at most one handler (install is idempotent /
    /// first-install-wins via the `Option`).
    static INSTALLED_HANDLER: RefCell<Option<Retained<UrlAppleEventHandler>>> =
        const { RefCell::new(None) };
}

/// Register the OpenApp `kAEGetURL` Apple Event handler on the shared
/// `NSAppleEventManager` so inbound `myapp://…` deep links reach the deep-link
/// sink. **Does NOT call `NSApp.setDelegate`** — winit owns the single NSApp
/// delegate slot (its `applicationDidFinishLaunching:` is the load-bearing launch
/// bootstrap); this handler registers on the Apple-Event manager, which is
/// independent of the delegate slot.
///
/// Called from [`crate::run_app`] immediately after the `EventLoop` is built
/// (where winit's delegate already exists, the NSApp singleton is live, and a
/// `MainThreadMarker` is resolvable), mirroring exactly how
/// [`crate::macos::appearance::register_appearance_observer_hook`] sits at the top
/// of `run_app`.
///
/// **Idempotent / first-install-wins.** A second call is a no-op (the registry
/// already holds a handler). This preserves any sink already registered through
/// the live handler and avoids re-registering with the manager mid-run.
///
/// **Main-thread requirement.** The `NSAppleEventManager` + the `MainThreadOnly`
/// handler require the main thread. The function resolves a `MainThreadMarker` via
/// `MainThreadMarker::new()`; off-main (e.g. a test harness reaching this from a
/// spawned thread) it logs and returns without installing — the panic-free
/// graceful no-op the runloop discipline requires, mirroring
/// `appearance.rs`'s `require_main_thread_for_appearance_observer` release arm.
#[cfg_attr(debug_assertions, inline(never))]
pub fn install_url_apple_event_handler() {
    let Some(mtm) = MainThreadMarker::new() else {
        log::warn!(
            "openapp-platform::macos::url_apple_event::install_url_apple_event_handler \
             called off the main thread; handler NOT installed (ARCH §13.1 \
             main-thread contract — NSAppleEventManager requires the main thread)"
        );
        return;
    };

    // First-install-wins: if a handler is already installed, leave it (and any
    // sink it carries) in place.
    let already = INSTALLED_HANDLER.with(|slot| slot.borrow().is_some());
    if already {
        log::debug!(
            "openapp-platform::macos::url_apple_event: handler already installed; \
             install_url_apple_event_handler is a no-op (first-install-wins)"
        );
        return;
    }

    let handler = UrlAppleEventHandler::new(mtm);

    // TESTED-BY: openapp-platform::macos_apple_events::gurl_event_dispatches_through_the_installed_handler
    // SAFETY:
    // - `sharedAppleEventManager()` returns the live shared manager singleton
    //   (Apple-documented; objc2-foundation marks it `unsafe` only because it is a
    //   class method, not because the call has a precondition we violate).
    // - `setEventHandler:andSelector:forEventClass:andEventID:` is NOT generated
    //   by objc2-foundation 0.2.2, so it is called via raw `msg_send!`. The args:
    //     * `&*handler` — our retained `NSObject` subclass instance, kept alive
    //       for the process by `INSTALLED_HANDLER` below (the manager does NOT
    //       retain its handler target, so the registration target must outlive the
    //       registration — satisfied by the process-lifetime stash).
    //     * `sel!(handleGetURLEvent:withReplyEvent:)` — the selector we
    //       `declare_class!`'d above; its `&self, &NSAppleEventDescriptor,
    //       &NSAppleEventDescriptor` shape matches the Apple-documented
    //       Get-URL-event handler signature the manager invokes.
    //     * `K_INTERNET_EVENT_CLASS` / `K_AE_GET_URL` — the `OSType` (u32)
    //       FourCharCodes for the inbound-URL event class + id.
    //   The selector args + FourCharCodes implement `Encode`, so the raw
    //   `msg_send!` argument marshalling is sound. Returns `()` (the method is
    //   `void`).
    unsafe {
        let manager = NSAppleEventManager::sharedAppleEventManager();
        let _: () = msg_send![
            &*manager,
            setEventHandler: &*handler,
            andSelector: sel!(handleGetURLEvent:withReplyEvent:),
            forEventClass: K_INTERNET_EVENT_CLASS,
            andEventID: K_AE_GET_URL,
        ];
    }

    // Own the handler process-lifetime (the manager holds no strong reference).
    INSTALLED_HANDLER.with(|slot| *slot.borrow_mut() = Some(handler));

    log::info!(
        "openapp-platform::macos::url_apple_event: NSAppleEventManager kAEGetURL \
         handler installed — inbound deep-link route live (winit owns the NSApp \
         delegate slot; no setDelegate call)"
    );
}
