//! macOS `NSAppleEventManager` `kAEOpenDocuments` Apple Event handler — the
//! inbound "open document(s)" route for OpenApp.
//!
//! # Why this exists (the empirical breakage this closes)
//!
//! Double-clicking a document in Finder, `open doc.cow`, and the Dock's
//! "Open With" all deliver the target file(s) to an already-running (or
//! cold-launched) app via the **`kAEOpenDocuments` Apple Event**
//! (`kCoreEventClass` / `'odoc'`) — NOT via the `argv` a CLI would see. Before
//! this module OpenApp had no `odoc` handler, so a bundled OpenApp app launched
//! but the document never arrived. This is the exact sibling of the inbound-URL
//! route in [`crate::macos::url_apple_event`] (`kAEGetURL`), and it is built by
//! mirroring that route END TO END.
//!
//! # Why the Apple Event manager, NOT an `NSApplicationDelegate`
//!
//! winit 0.30 already installs its own `ApplicationDelegate` inside
//! `EventLoop::new()`, and `-[NSApplication setDelegate:]` is a **single-slot**
//! setter — a second `NSApp.setDelegate(...)` REPLACES winit's delegate, whose
//! `applicationDidFinishLaunching:` is the load-bearing launch bootstrap. So
//! OpenApp registers on the shared **`NSAppleEventManager`** (delegate-slot
//! independent), exactly as `url_apple_event.rs` does — winit's delegate stays
//! installed and intact while OpenApp owns the inbound handler. See
//! `url_apple_event.rs:1-22` for the full rationale.
//!
//! # The document list (the difference from the URL route)
//!
//! `kAEGetURL` carries ONE URL string in its `keyDirectObject`. `kAEOpenDocuments`
//! carries the `keyDirectObject` as an **`AEDescList` of file descriptors**
//! (file-URL / alias), one per document — and, for the single-document case, may
//! carry a **bare single descriptor** (not wrapped in a list). This module
//! handles both:
//!
//! - Each item descriptor is coerced to a file URL via
//!   `-[NSAppleEventDescriptor fileURLValue]` (which coerces `typeFileURL`,
//!   `typeAlias`, and friends to an `NSURL`), then reduced to a
//!   [`std::path::PathBuf`] via `-[NSURL path]`.
//! - A non-file / uncoercible descriptor is **skipped gracefully** — the rest of
//!   the list is kept, so one bad item does not drop the valid documents.
//! - An **empty list**, an **all-bad list**, or a missing `keyDirectObject`
//!   delivers **nothing** (the callback is not invoked with an empty `Vec`).
//!
//! # One callback per event (NOT flattened)
//!
//! Each `kAEOpenDocuments` event is ONE user gesture opening a set of documents,
//! so it becomes exactly ONE callback invocation carrying that event's ordered
//! `Vec<PathBuf>`. Multiple events are never flattened into one call — this
//! mirrors the URL route's one-delivery-per-event discipline (`url_apple_event.rs`
//! "One-per-flush" section), only here the delivered value is a whole document list
//! rather than a single URL.
//!
//! # Launch route (cold double-click launch)
//!
//! A cold double-click launches the app AND posts the `kAEOpenDocuments` event
//! before any subscriber / sink exists. The handler is a pure **producer**: each
//! event's document list goes, as ONE delivery, to
//! [`crate::launch_routes::push_open_documents`], whose platform-neutral route
//! buffers it while no sink exists and drains the queue one event per call
//! (preserving per-event boundaries + order) once the consumer registers
//! ([`crate::launch_routes::bind_opened_documents`]). The route lives
//! outside this module so the Windows argv and
//! single-instance producers feed the same consumer.
//!
//! But the launch-queue only helps if OUR handler is the one AppKit dispatches the
//! cold event to. AppKit dispatches a cold `'odoc'` DURING
//! `-[NSApplication finishLaunching]` — after our early `run_app` install but
//! before winit's `resumed` re-register — so AppKit's own launch-time handler wins
//! that slot and the queue is starved (G61 cold leg). The fix:
//! `install_will_finish_launching_observer` registers the handler as an observer
//! of `NSApplicationWillFinishLaunchingNotification` (posted BEFORE the launch odoc
//! is dispatched), and its `handleWillFinishLaunching:` selector re-applies our
//! registration there — winning the slot in time, so the cold event reaches this
//! handler and lands in the launch route. See that fn's rustdoc for the full
//! rationale. (The warm case is served by the `OpenAppHandler::resumed`
//! re-register — K10.)
//!
//! # Main-thread delivery is FREE by type
//!
//! The `NSAppleEventManager` dispatches the handler on the AppKit main runloop,
//! and the sink the consumer registers is `!Send` / main-thread-pinned — so the
//! handler-callback → sink path is main-thread by construction (mirroring
//! `url_apple_event.rs`'s "Main-thread delivery is FREE by type" section). The route's
//! sink + queue are a main-thread `thread_local` in `crate::launch_routes`.
//!
//! # SAFETY
//!
//! This module bridges Rust → AppKit via `objc2 0.5` + `objc2-foundation 0.2`,
//! modeled byte-for-byte on the shipped [`crate::macos::url_apple_event`]. Every
//! `unsafe { ... }` block carries a per-block `// SAFETY:` comment. Bridges used:
//!
//! - `declare_class!` produces an `NSObject` subclass (NOT an
//!   `NSApplicationDelegate`) carrying a `handleOpenDocumentsEvent:withReplyEvent:`
//!   selector the `NSAppleEventManager` dispatches. `MainThreadOnly` matches the
//!   manager's documented main-thread delivery.
//! - `NSAppleEventManager::sharedAppleEventManager()` + the raw-`msg_send!`
//!   `setEventHandler:andSelector:forEventClass:andEventID:` registration (NOT
//!   generated by objc2-foundation 0.2.2 — same raw call as `url_apple_event.rs`).
//! - `-[NSAppleEventDescriptor paramDescriptorForKeyword:]` (raw `msg_send_id!` —
//!   not generated) reads the `keyDirectObject` sub-descriptor.
//! - `numberOfItems` / `descriptorAtIndex:` (bound) iterate the `AEDescList`.
//! - `fileURLValue` (bound, `NSURL` feature) coerces each item to an `NSURL`;
//!   `-[NSURL path]` (bound) yields the file-system path string.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::cell::RefCell;
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::{declare_class, msg_send, msg_send_id, mutability, sel, ClassType, DeclaredClass};
use objc2_app_kit::NSApplicationWillFinishLaunchingNotification;
use objc2_foundation::{
    MainThreadMarker, NSAppleEventDescriptor, NSAppleEventManager, NSNotification,
    NSNotificationCenter, NSObject, NSObjectProtocol,
};

/// `'aevt'` — `kCoreEventClass`, the Apple-Event **class** for the core suite
/// events (open/print/quit). A big-endian four-char code (`OSType`/
/// `FourCharCode` = `u32`); NOT provided by objc2, so defined here.
/// `b'a'=0x61 b'e'=0x65 b'v'=0x76 b't'=0x74`.
const K_CORE_EVENT_CLASS: u32 = 0x6165_7674;
/// `'odoc'` — `kAEOpenDocuments`, the Apple-Event **id** for "open document(s)".
/// NOT provided by objc2, so defined here. `b'o'=0x6F b'd'=0x64 b'o'=0x6F
/// b'c'=0x63`.
const K_AE_OPEN_DOCUMENTS: u32 = 0x6F64_6F63;
/// `'----'` — `keyDirectObject`, the param keyword carrying the document
/// descriptor (list or bare) on the event. NOT provided by objc2, so defined
/// here. `b'-' = 0x2D` ×4.
const KEY_DIRECT_OBJECT: u32 = 0x2D2D_2D2D;

/// Ivars of the handler — empty: the sink +
/// launch-queue live in `crate::launch_routes`. Mirrors
/// [`crate::macos::url_apple_event::UrlAppleEventHandlerIvars`].
pub(crate) struct OpenDocumentsAppleEventHandlerIvars {}

declare_class!(
    /// OpenApp-owned Apple-Event handler for `kAEOpenDocuments`. Subclasses
    /// `NSObject` (NOT an `NSApplicationDelegate` — winit owns the single NSApp
    /// delegate slot) and carries a `handleOpenDocumentsEvent:withReplyEvent:`
    /// selector the `NSAppleEventManager` dispatches for `kCoreEventClass` /
    /// `kAEOpenDocuments`. Instances are OWNED by the process-lifetime
    /// [`INSTALLED_HANDLER`] registry (the manager does NOT retain its handler
    /// target — the `url_apple_event.rs` / `appearance.rs` `INSTALLED_*` pattern).
    pub(crate) struct OpenDocumentsAppleEventHandler;

    // SAFETY:
    // - Superclass `NSObject` has no subclassing requirements.
    // - `MainThreadOnly` matches the `NSAppleEventManager`'s documented
    //   main-thread delivery of the handler selector.
    // - No custom `Drop`; the ivars are empty (the sink + launch-queue live in
    //   `crate::launch_routes` since plat-13). In practice the handler is
    //   process-lifetime (held by INSTALLED_HANDLER), so dealloc runs only at
    //   process teardown.
    unsafe impl ClassType for OpenDocumentsAppleEventHandler {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "OpenAppOpenDocumentsAppleEventHandler";
    }

    impl DeclaredClass for OpenDocumentsAppleEventHandler {
        type Ivars = OpenDocumentsAppleEventHandlerIvars;
    }

    unsafe impl NSObjectProtocol for OpenDocumentsAppleEventHandler {}

    unsafe impl OpenDocumentsAppleEventHandler {
        /// The `NSAppleEventManager` calls this on the main thread when the OS
        /// posts a `kCoreEventClass` / `kAEOpenDocuments` Apple Event (Finder
        /// double-click, `open doc.cow`, Dock "Open With"). The event's
        /// `keyDirectObject` param carries the document descriptor (an
        /// `AEDescList` of file descriptors, or a bare single descriptor); we
        /// parse it into an ordered `Vec<PathBuf>` and deliver it to the sink (or
        /// buffer it in the launch-queue if no sink is registered yet). An empty
        /// list, an all-bad list, or a missing param delivers NOTHING (skipped,
        /// never panicked — the runloop-panic discipline).
        ///
        /// (winit's delegate is untouched — this handler is the inbound
        /// open-documents route, coexisting with winit's launch bootstrap.)
        #[method(handleOpenDocumentsEvent:withReplyEvent:)]
        fn handle_open_documents_event(
            &self,
            event: &NSAppleEventDescriptor,
            _reply: &NSAppleEventDescriptor,
        ) {
            let paths = parse_paths_from_event(event);
            if paths.is_empty() {
                // Nothing coercible to a document path — skip (do NOT invoke the
                // sink with an empty Vec, and do NOT buffer an empty event).
                // `parse_paths_from_event` already logged the reason.
                return;
            }
            self.deliver(paths);
        }

        /// The default `NSNotificationCenter` calls this on the main thread when
        /// AppKit posts `NSApplicationWillFinishLaunchingNotification` — which it
        /// does DURING `-[NSApplication finishLaunching]`, BEFORE it dispatches the
        /// cold-launch `kAEOpenDocuments` event. We re-apply our manager
        /// registration here (last-write-wins) so OpenApp owns the `(aevt, odoc)`
        /// slot IN TIME to receive that cold event — the window `resumed` (which
        /// fires only at/after `applicationDidFinishLaunching:`) is too late for.
        /// See [`install_will_finish_launching_observer`] for the full G61 cold-leg
        /// rationale. The notification carries nothing we need — the whole payload
        /// is the timing.
        #[method(handleWillFinishLaunching:)]
        fn handle_will_finish_launching(&self, _notification: &NSNotification) {
            register_handler_with_manager(self);
            log::debug!(
                "openapp-platform::macos::open_documents_apple_event: kAEOpenDocuments \
                 handler re-registered from applicationWillFinishLaunching — winning \
                 the odoc slot before AppKit's finishLaunching dispatch (G61 cold leg)"
            );
        }
    }
);

impl OpenDocumentsAppleEventHandler {
    /// Construct a new handler with an empty sink + launch-queue. Main-thread
    /// only (the `MainThreadOnly` class requires a `MainThreadMarker` to alloc).
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>();
        let this = this.set_ivars(OpenDocumentsAppleEventHandlerIvars {});
        // TESTED-BY: openapp-platform::macos_apple_events::odoc_event_dispatches_through_the_installed_handler
        // SAFETY: `init` on `Allocated<Self>` is the canonical objc2 construction
        // pattern; the ivars are populated via `set_ivars` immediately above,
        // satisfying the `DeclaredClass::Ivars` contract. The returned
        // `Retained<Self>` carries a +1 retain count owned by the caller (stashed
        // in INSTALLED_HANDLER).
        unsafe { msg_send_id![super(this), init] }
    }

    /// Deliver one event's document list as ONE push into the platform-neutral
    /// open-documents route (`crate::launch_routes`), which hands it to the
    /// registered sink or buffers it until one exists.
    fn deliver(&self, docs: Vec<PathBuf>) {
        crate::launch_routes::push_open_documents(docs);
    }
}

/// Reduce ONE file descriptor to a [`PathBuf`]: coerce it to a file `NSURL` via
/// `fileURLValue`, then read `-[NSURL path]`. Returns `None` (skip) for a
/// non-file / uncoercible descriptor or a nil path.
fn path_from_descriptor(desc: &NSAppleEventDescriptor) -> Option<PathBuf> {
    // TESTED-BY: openapp-platform::macos::open_documents_apple_event::tests::bare_single_file_descriptor_yields_one_path
    // SAFETY: `fileURLValue` IS the bound objc2-foundation accessor (gated by the
    // enabled `NSURL` feature). It coerces the descriptor (typeFileURL /
    // typeAlias / …) to an `NSURL`, returning `nil` (→ `None`) for a descriptor
    // that does not denote a file. `desc` is a live descriptor handed to us by the
    // manager or held by the caller's `Retained`.
    let url = unsafe { desc.fileURLValue() }?;
    // TESTED-BY: openapp-platform::macos::open_documents_apple_event::tests::bare_single_file_descriptor_yields_one_path
    // SAFETY: `-[NSURL path]` IS the bound accessor (enabled `NSURL` feature); it
    // returns the file-system path as `Option<Retained<NSString>>` (`nil` for a
    // non-path URL). `url` is a live `Retained<NSURL>` just obtained above.
    let path_ns = unsafe { url.path() }?;
    Some(PathBuf::from(path_ns.to_string()))
}

/// Parse an ordered `Vec<PathBuf>` from the `keyDirectObject` descriptor of a
/// `kAEOpenDocuments` event: iterate the `AEDescList` (or handle a bare single
/// descriptor), coercing each item to a file path and SKIPPING non-file /
/// uncoercible items. An empty list or an all-bad list yields an empty `Vec`.
///
/// Split from [`parse_paths_from_event`] so the in-module witnesses can drive it
/// with constructed `NSAppleEventDescriptor` values (the band-aid-immune parsing
/// witness), without synthesizing a full Apple event + `paramDescriptorForKeyword`.
fn paths_from_direct_object(direct: &NSAppleEventDescriptor) -> Vec<PathBuf> {
    // TESTED-BY: openapp-platform::macos::open_documents_apple_event::tests::bare_single_file_descriptor_yields_one_path
    // SAFETY: `numberOfItems` IS the bound accessor; on a non-list (bare)
    // descriptor it returns 0. `direct` is a live descriptor.
    let count = unsafe { direct.numberOfItems() };
    if count <= 0 {
        // Bare single descriptor (the single-document case is not always wrapped
        // in a list) — coerce it directly; empty `Vec` if it is not a file.
        return path_from_descriptor(direct).into_iter().collect();
    }
    let mut out = Vec::with_capacity(count as usize);
    // `AEDescList` indices are 1-based.
    for i in 1..=count {
        // TESTED-BY: openapp-platform::macos::open_documents_apple_event::tests::multi_document_list_arrives_intact_and_ordered
        // SAFETY: `descriptorAtIndex:` IS the bound accessor; it returns the item
        // at the 1-based index as `Option<Retained<…>>` (`nil` → `None` for an
        // out-of-range index, which cannot happen for `1..=count`). `direct` is a
        // live list descriptor.
        let Some(item) = (unsafe { direct.descriptorAtIndex(i) }) else {
            continue;
        };
        if let Some(path) = path_from_descriptor(&item) {
            out.push(path);
        } else {
            log::warn!(
                "openapp-platform::macos::open_documents_apple_event: item {i} of a \
                 kAEOpenDocuments list was not coercible to a file path; skipping it \
                 (the rest of the list is kept)"
            );
        }
    }
    out
}

/// Extract the ordered document paths from a `kAEOpenDocuments` event: read the
/// `keyDirectObject` param descriptor, then [`paths_from_direct_object`]. Returns
/// an empty `Vec` (and logs) when the param is missing — the defensive arm the
/// runloop callback skips over rather than panicking.
fn parse_paths_from_event(event: &NSAppleEventDescriptor) -> Vec<PathBuf> {
    // TESTED-BY: openapp-platform::macos_apple_events::odoc_event_dispatches_through_the_installed_handler
    // SAFETY:
    // - `event` is the live `NSAppleEventDescriptor` the `NSAppleEventManager`
    //   handed the handler (valid for the callback body).
    // - `paramDescriptorForKeyword:` is NOT generated by objc2-foundation 0.2.2,
    //   so it is called via raw `msg_send_id!`. It returns the `keyDirectObject`
    //   sub-descriptor as an autoreleased (`+0`) `Option<Retained<…>>` — the
    //   default `@__retain_semantics Other` `msg_send_id!` semantics are correct
    //   for this `-0` return. The arg is the `OSType` (u32) FourCharCode keyword.
    let param: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send_id![event, paramDescriptorForKeyword: KEY_DIRECT_OBJECT] };
    let Some(param) = param else {
        log::warn!(
            "openapp-platform::macos::open_documents_apple_event: kAEOpenDocuments \
             event had no keyDirectObject param; delivering no documents"
        );
        return Vec::new();
    };
    paths_from_direct_object(&param)
}

thread_local! {
    /// Main-thread registry holding the single installed
    /// [`OpenDocumentsAppleEventHandler`] alive for the process. The
    /// `NSAppleEventManager` does NOT retain its handler target, so without this
    /// the `Retained` would release at the end of
    /// [`install_open_documents_apple_event_handler`] and the handler would
    /// dealloc out from under the manager. A `thread_local` (not a `OnceLock`)
    /// because `Retained<…>` is `!Send` and the whole route is main-thread-only —
    /// the `url_apple_event.rs` `INSTALLED_HANDLER` rationale. Holds at most one
    /// handler: it is created on the first install (first-CREATION-wins via the
    /// `Option`, so the sink + launch-queue persist), then REUSED — and its manager
    /// registration re-applied — by every later install / post-launch reregister.
    static INSTALLED_HANDLER: RefCell<Option<Retained<OpenDocumentsAppleEventHandler>>> =
        const { RefCell::new(None) };
}

/// (Re-)apply the `kAEOpenDocuments` registration for `handler` on the shared
/// `NSAppleEventManager`. **Last-write-wins per `(class, id)`:** calling this
/// AFTER AppKit's own launch-time `kAEOpenDocuments` registration (which AppKit
/// installs during `applicationDidFinishLaunching:`) makes OUR `handler` the one
/// the manager dispatches to. The handler OBJECT is created once (see
/// [`ensure_handler_and_register`]) and reused across every re-registration, so
/// its sink + launch-queue survive.
///
/// Factored out of the install path so BOTH the initial
/// [`install_open_documents_apple_event_handler`] and the post-launch
/// [`reregister_open_documents_apple_event_handler`] re-apply the SAME
/// registration to the SAME handler.
fn register_handler_with_manager(handler: &OpenDocumentsAppleEventHandler) {
    // TESTED-BY: openapp-platform::macos_apple_events::will_finish_launching_reregisters_the_odoc_handler
    // SAFETY:
    // - `sharedAppleEventManager()` returns the live shared manager singleton
    //   (Apple-documented).
    // - `setEventHandler:andSelector:forEventClass:andEventID:` is NOT generated
    //   by objc2-foundation 0.2.2, so it is called via raw `msg_send!`. The args:
    //     * `handler` — our retained `NSObject` subclass instance, kept alive for
    //       the process by `INSTALLED_HANDLER` (the manager does NOT retain its
    //       handler target).
    //     * `sel!(handleOpenDocumentsEvent:withReplyEvent:)` — the selector we
    //       `declare_class!`'d above; its `&self, &NSAppleEventDescriptor,
    //       &NSAppleEventDescriptor` shape matches the Apple-documented open-event
    //       handler signature the manager invokes.
    //     * `K_CORE_EVENT_CLASS` / `K_AE_OPEN_DOCUMENTS` — the `OSType` (u32)
    //       FourCharCodes for the core suite + open-documents id.
    //   The selector args + FourCharCodes implement `Encode`, so the raw
    //   `msg_send!` argument marshalling is sound. Returns `()` (the method is
    //   `void`). Re-calling for the same `(class, id)` simply replaces the prior
    //   registration with itself (or, post-launch, replaces AppKit's default).
    unsafe {
        let manager = NSAppleEventManager::sharedAppleEventManager();
        let _: () = msg_send![
            &*manager,
            setEventHandler: handler,
            andSelector: sel!(handleOpenDocumentsEvent:withReplyEvent:),
            forEventClass: K_CORE_EVENT_CLASS,
            andEventID: K_AE_OPEN_DOCUMENTS,
        ];
    }
}

/// Register `handler` as an observer of `NSApplicationWillFinishLaunchingNotification`
/// on the **default** `NSNotificationCenter`, so its `handleWillFinishLaunching:`
/// selector re-applies our `kAEOpenDocuments` registration the moment AppKit
/// posts that notification.
///
/// # Why (G61 cold leg — the case `resumed` cannot serve)
///
/// AppKit dispatches a COLD double-click's `'odoc'` event DURING
/// `-[NSApplication finishLaunching]`, in the window between the
/// `WillFinishLaunching` and `DidFinishLaunching` notifications. OpenApp's early
/// `install_open_documents_apple_event_handler` (in `run_app`, before the event
/// loop) lands FIRST, so AppKit's own launch-time `(aevt, odoc)` registration
/// lands after and wins; and the post-launch reregister wired into
/// `OpenAppHandler::resumed` runs only at/after `applicationDidFinishLaunching:` —
/// AFTER that cold dispatch. So the cold odoc is eaten by AppKit and the
/// process-lifetime launch-queue is never handed anything to replay (starved, not
/// broken). Apple's Apple-Event Programming Guide prescribes installing AE
/// handlers in `applicationWillFinishLaunching:` (or earlier) for exactly this
/// reason: the app may receive the launch Apple Event before
/// `applicationDidFinishLaunching:`. winit owns the single NSApp delegate slot, so
/// OpenApp cannot implement `applicationWillFinishLaunching:` on the delegate —
/// instead it observes the notification on the default center (delegate-slot
/// independent, mirroring how the odoc handler registers on the manager rather
/// than the delegate), and re-registers from there. `WillFinishLaunching` is
/// posted before the launch odoc is dispatched, so this re-registration wins the
/// slot in time.
///
/// Installed ONCE, on the handler-CREATION path (see
/// [`ensure_handler_and_register`]) — the observer, like the handler, is
/// process-lifetime, so it is never removed (there is no uninstall path; the
/// handler is held for the process by [`INSTALLED_HANDLER`]). The default center
/// does NOT retain its observer, which is sound precisely because
/// `INSTALLED_HANDLER` keeps the handler retained for the whole process.
fn install_will_finish_launching_observer(handler: &OpenDocumentsAppleEventHandler) {
    // TESTED-BY: openapp-platform::macos_apple_events::will_finish_launching_reregisters_the_odoc_handler
    // SAFETY:
    // - `NSNotificationCenter::defaultCenter()` returns the live default center
    //   singleton (Apple-documented) — the center AppKit posts
    //   `NSApplicationWillFinishLaunchingNotification` on.
    // - `handler.as_super()` is a live `&NSObject` (our retained handler, kept
    //   alive for the process by `INSTALLED_HANDLER`); `addObserver:...` accepts it
    //   where an `&AnyObject` observer is wanted (the exact shape
    //   `accessibility.rs` uses for its workspace-center observer).
    // - `sel!(handleWillFinishLaunching:)` is the selector `declare_class!`'d on
    //   this class with the matching one-`NSNotification`-argument shape the center
    //   invokes.
    // - Reading the `NSApplicationWillFinishLaunchingNotification` extern static is
    //   the unsafe op that yields the `&NSNotificationName`; `object: None` observes
    //   the notification regardless of poster (AppKit posts it with the NSApp as the
    //   object).
    // - Selector-based registration does NOT retain the observer — sound because
    //   `INSTALLED_HANDLER` owns the handler for the process (no dangling observer,
    //   no removal path needed).
    unsafe {
        let center = NSNotificationCenter::defaultCenter();
        center.addObserver_selector_name_object(
            handler.as_super(),
            sel!(handleWillFinishLaunching:),
            Some(NSApplicationWillFinishLaunchingNotification),
            None,
        );
    }
}

/// Get-or-create the process-lifetime handler in `slot` (first-creation-wins),
/// then re-apply its manager registration. Split from
/// [`ensure_handler_and_register`] so the module's unit tests can drive the
/// get-or-create + re-register DECISION on a plain `Option<T>` — no
/// `MainThreadMarker`, no AppKit — proving band-aid-immune that a repeat call
/// REUSES the handler (so its sink + launch-queue survive) yet RE-APPLIES the
/// registration (so a post-launch call beats AppKit's default).
fn ensure_and_register_in<T>(
    slot: &mut Option<T>,
    create: impl FnOnce() -> T,
    register: impl FnOnce(&T),
) {
    if slot.is_none() {
        *slot = Some(create());
    }
    // The handler is now present; re-apply the registration to it every call.
    register(slot.as_ref().expect("handler just ensured present"));
}

/// Get-or-create the single process-lifetime [`OpenDocumentsAppleEventHandler`]
/// and (re-)register it with the shared `NSAppleEventManager`. First call creates
/// + stashes the handler (preserving it — and its sink + launch-queue — for the
/// process); EVERY call re-applies the manager registration. Re-applying is the
/// mechanism that lets the post-launch [`reregister_open_documents_apple_event_handler`]
/// beat AppKit's `applicationDidFinishLaunching:` default (last-write-wins).
#[cfg_attr(debug_assertions, inline(never))]
fn ensure_handler_and_register(mtm: MainThreadMarker) {
    INSTALLED_HANDLER.with(|slot| {
        ensure_and_register_in(
            &mut slot.borrow_mut(),
            || {
                // Create the process-lifetime handler AND install its
                // WillFinishLaunching observer together, on the once-only creation
                // path — so the observer is live before the event loop pumps the
                // cold-launch odoc (G61 cold leg), and is NOT re-added on every
                // `resumed` re-registration.
                let handler = OpenDocumentsAppleEventHandler::new(mtm);
                install_will_finish_launching_observer(&handler);
                handler
            },
            |handler| register_handler_with_manager(handler),
        );
    });
}

/// Register the OpenApp `kAEOpenDocuments` Apple Event handler on the shared
/// `NSAppleEventManager` so inbound "open document(s)" gestures (Finder
/// double-click, `open doc.cow`, Dock "Open With") reach the open-documents sink.
/// **Does NOT call `NSApp.setDelegate`** — winit owns the single NSApp delegate
/// slot; this handler registers on the Apple-Event manager, which is independent
/// of the delegate slot (see the module rustdoc + `url_apple_event.rs`).
///
/// Called from [`crate::run_app`] immediately beside
/// [`crate::macos::url_apple_event::install_url_apple_event_handler`] (where
/// winit's delegate already exists, the NSApp singleton is live, and a
/// `MainThreadMarker` is resolvable) — but this early site lands BEFORE AppKit's
/// own launch-time registration, so it MUST be followed by a post-launch
/// [`reregister_open_documents_apple_event_handler`] (wired into
/// `OpenAppHandler::resumed`) to win last for the WARM case. See that fn's rustdoc
/// for the last-write-wins mechanism.
///
/// **Cold-launch coverage (G61 cold leg).** Because this early call also creates
/// the handler, it installs the handler's
/// `NSApplicationWillFinishLaunchingNotification` observer (see
/// `install_will_finish_launching_observer`) on the same once-only creation
/// path. That observer re-registers our handler mid-`finishLaunching` — BEFORE
/// AppKit dispatches a cold double-click's odoc — which `resumed` (running only
/// at/after `applicationDidFinishLaunching:`) is too late to do. So both the warm
/// (`resumed`) and cold (`WillFinishLaunching`) legs are covered.
///
/// **Handler created once; registration always re-applied.** The handler OBJECT
/// is created on the first call and reused (so any sink already registered
/// through the live handler survives); the manager registration is re-applied on
/// every call. This is NOT the old first-install-wins no-op — a repeat call
/// (or the post-launch re-register) MUST re-apply the registration, or AppKit's
/// default silently wins.
///
/// **Main-thread requirement.** Off-main it logs and returns without installing —
/// the panic-free graceful no-op the runloop discipline requires,
/// mirroring `url_apple_event.rs`'s release arm.
pub fn install_open_documents_apple_event_handler() {
    let Some(mtm) = MainThreadMarker::new() else {
        log::warn!(
            "openapp-platform::macos::open_documents_apple_event::\
             install_open_documents_apple_event_handler called off the main thread; \
             handler NOT installed (ARCH §13.1 main-thread contract — \
             NSAppleEventManager requires the main thread)"
        );
        return;
    };

    ensure_handler_and_register(mtm);

    log::info!(
        "openapp-platform::macos::open_documents_apple_event: NSAppleEventManager \
         kAEOpenDocuments handler installed — inbound open-documents route live \
         (winit owns the NSApp delegate slot; no setDelegate call). A post-launch \
         reregister (from resumed) re-applies this over AppKit's default."
    );
}

/// Re-apply the OpenApp `kAEOpenDocuments` registration on the shared
/// `NSAppleEventManager` AFTER AppKit's launch-time default registration — the
/// **last-write-wins** step that makes OpenApp's handler the one the manager
/// actually dispatches to.
///
/// # Why this is needed (G61 / K10)
///
/// `NSApplication` installs its OWN `kAEOpenDocuments` handler during
/// `applicationDidFinishLaunching:`, and
/// `-[NSAppleEventManager setEventHandler:…]` is last-write-wins per
/// `(class, id)`. OpenApp's early install (in `run_app`, BEFORE the event loop
/// takes the main thread) lands FIRST, so AppKit's registration lands AFTER and
/// silently replaces it — the odoc event is then answered by AppKit (as an
/// unimplemented `application:openFiles:` on winit's delegate) and never reaches
/// [`crate::launch_routes::bind_opened_documents`]. `kAEGetURL` needs no such re-register: AppKit
/// registers no competing handler for it.
///
/// This is called from `OpenAppHandler::resumed` — the winit hook that fires
/// at/after `applicationDidFinishLaunching:`, i.e. AFTER AppKit's registration —
/// so re-applying our registration there wins last. It REUSES the process-lifetime
/// handler (created by the earlier [`install_open_documents_apple_event_handler`]),
/// so the launch-queue buffered on a cold double-click and any registered sink are
/// preserved across the re-registration. Idempotent: safe to call on every
/// `resumed`.
///
/// **Main-thread requirement.** Off-main it logs and returns without doing
/// anything (mirroring the install's release arm).
pub fn reregister_open_documents_apple_event_handler() {
    let Some(mtm) = MainThreadMarker::new() else {
        log::warn!(
            "openapp-platform::macos::open_documents_apple_event::\
             reregister_open_documents_apple_event_handler called off the main thread; \
             re-registration skipped (NSAppleEventManager requires the main thread)"
        );
        return;
    };

    ensure_handler_and_register(mtm);

    log::debug!(
        "openapp-platform::macos::open_documents_apple_event: kAEOpenDocuments handler \
         re-registered post-launch — last-write-wins over AppKit's \
         applicationDidFinishLaunching default (inbound open-documents route now live)"
    );
}

// ─────────────────────────────────────────────────────────────────────
// CI-runnable unit coverage.
//
// The LIVE handler fire (the NSAppleEventManager invoking
// `handleOpenDocumentsEvent:withReplyEvent:`) requires a booted AppKit app +
// main-thread `MainThreadMarker`, so it is not reachable from a cargo-test worker
// thread. These tests instead drive the GENUINE production pieces that ARE
// thread-affinity-free:
//   * `paths_from_direct_object` — the descriptor-list → ordered `Vec<PathBuf>`
//     parser, driven with REAL constructed `NSAppleEventDescriptor` values
//     (single furl, list of furls, a mixed list with a non-file item, an empty
//     list). This is the band-aid-immune parsing witness — the actual coercion +
//     skip + ordering logic under test.
//   * the cold-launch buffer→drain, warm-delivery, per-event-boundary, and
//     last-write-wins contracts moved with the route to
//     `crate::launch_routes` (plat-13) and are pinned there.
// ─────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::{NSString, NSURL};

    /// Build a `typeFileURL` descriptor for `path` — the shape Finder / `open`
    /// place in a `kAEOpenDocuments` list, constructed here so the parser runs
    /// against genuine objc2 descriptors (not a mock).
    fn file_descriptor(path: &str) -> Retained<NSAppleEventDescriptor> {
        // TESTED-BY: openapp-platform::macos::open_documents_apple_event::tests::non_file_item_is_skipped_valid_ones_kept
        // SAFETY: `fileURLWithPath:` + `descriptorWithFileURL:` are the bound
        // objc2-foundation constructors (enabled `NSURL` feature); both are pure
        // value constructions with no thread affinity.
        unsafe {
            let url = NSURL::fileURLWithPath(&NSString::from_str(path));
            NSAppleEventDescriptor::descriptorWithFileURL(&url)
        }
    }

    /// Build an `AEDescList` from the given item descriptors (1-based insert).
    fn list_descriptor(
        items: &[Retained<NSAppleEventDescriptor>],
    ) -> Retained<NSAppleEventDescriptor> {
        // TESTED-BY: openapp-platform::macos::open_documents_apple_event::tests::non_file_item_is_skipped_valid_ones_kept
        // SAFETY: `listDescriptor` + `insertDescriptor:atIndex:` are bound
        // objc2-foundation methods; building a list is a pure value construction.
        unsafe {
            let list = NSAppleEventDescriptor::listDescriptor();
            for (i, item) in items.iter().enumerate() {
                list.insertDescriptor_atIndex(item, (i as isize) + 1);
            }
            list
        }
    }

    /// SINGLE DOCUMENT (bare descriptor, NOT wrapped in a list): a lone
    /// `typeFileURL` descriptor as the direct object yields exactly its one path.
    #[test]
    fn bare_single_file_descriptor_yields_one_path() {
        let direct = file_descriptor("/Users/me/Documents/doc.cow");
        assert_eq!(
            paths_from_direct_object(&direct),
            vec![PathBuf::from("/Users/me/Documents/doc.cow")],
            "a bare single file descriptor (the single-document open case) must \
             yield exactly its one path"
        );
    }

    /// MULTI-DOCUMENT LIST arrives INTACT and ORDERED: an `AEDescList` of three
    /// file descriptors yields the three paths in list order. A reorder / drop
    /// regression FAILS the ordered-Vec.
    #[test]
    fn multi_document_list_arrives_intact_and_ordered() {
        let list = list_descriptor(&[
            file_descriptor("/tmp/a.cow"),
            file_descriptor("/tmp/b.cow"),
            file_descriptor("/tmp/c.cow"),
        ]);
        assert_eq!(
            paths_from_direct_object(&list),
            vec![
                PathBuf::from("/tmp/a.cow"),
                PathBuf::from("/tmp/b.cow"),
                PathBuf::from("/tmp/c.cow"),
            ],
            "a kAEOpenDocuments list must be parsed into the ordered document paths \
             (one-to-one, in list order)"
        );
    }

    /// A NON-FILE item in the list is SKIPPED without dropping the valid ones: a
    /// list `[file, non-file-string, file]` yields the two file paths in order.
    #[test]
    fn non_file_item_is_skipped_valid_ones_kept() {
        // TESTED-BY: openapp-platform::macos::open_documents_apple_event::tests::non_file_item_is_skipped_valid_ones_kept
        // SAFETY: `descriptorWithInt32:` is a bound constructor; an integer
        // descriptor does not denote a file, so `fileURLValue` returns nil for it
        // → the parser skips it. (A *string* descriptor is NOT a valid negative
        // here: `fileURLValue` coerces any string to a POSIX path.)
        let bad = unsafe { NSAppleEventDescriptor::descriptorWithInt32(42) };
        let list = list_descriptor(&[
            file_descriptor("/tmp/keep1.cow"),
            bad,
            file_descriptor("/tmp/keep2.cow"),
        ]);
        assert_eq!(
            paths_from_direct_object(&list),
            vec![
                PathBuf::from("/tmp/keep1.cow"),
                PathBuf::from("/tmp/keep2.cow"),
            ],
            "a non-file descriptor in the list must be skipped gracefully — the \
             valid file paths on either side of it must survive, in order"
        );
    }

    /// A FULLY-INVALID event (an empty list) yields NOTHING — an empty `Vec`, so
    /// the handler delivers nothing and does not wedge (the handler's empty-guard
    /// then skips the sink call entirely).
    #[test]
    fn empty_list_yields_no_paths() {
        let empty = list_descriptor(&[]);
        assert!(
            paths_from_direct_object(&empty).is_empty(),
            "an empty kAEOpenDocuments list must yield no document paths"
        );
    }

    /// An ALL-BAD list (only non-file descriptors) yields NOTHING — the skips
    /// leave an empty `Vec`.
    #[test]
    fn all_bad_list_yields_no_paths() {
        // TESTED-BY: openapp-platform::macos::open_documents_apple_event::tests::all_bad_list_yields_no_paths
        // SAFETY: bound `descriptorWithInt32:` — an integer descriptor does not
        // coerce to a file URL, so `fileURLValue` returns nil (see
        // `non_file_item_is_skipped_valid_ones_kept`).
        let bad1 = unsafe { NSAppleEventDescriptor::descriptorWithInt32(1) };
        // TESTED-BY: openapp-platform::macos::open_documents_apple_event::tests::all_bad_list_yields_no_paths
        // SAFETY: as `bad1` — `descriptorWithInt32:` is a class factory taking a plain integer.
        let bad2 = unsafe { NSAppleEventDescriptor::descriptorWithInt32(2) };
        let list = list_descriptor(&[bad1, bad2]);
        assert!(
            paths_from_direct_object(&list).is_empty(),
            "a list of only non-file descriptors must yield no document paths (each \
             item skipped, nothing delivered)"
        );
    }

    /// K10 — the get-or-create-then-register CORE (`ensure_and_register_in`, the
    /// thread-affinity-free half of `ensure_handler_and_register` that both
    /// `install_…` and `reregister_…` route through). Drives it with a counter
    /// creator + register spy on a plain `Option<T>` (no `MainThreadMarker`, no
    /// AppKit), pinning the two-part contract the G61 fix rests on:
    ///
    ///   1. the SECOND call (the post-launch re-register) must NOT recreate the
    ///      handler — a recreate would drop the launch-queue + sink buffered on the
    ///      original object (band-aid-immune: `creates == 1`, and the slot still
    ///      holds the ORIGINAL value);
    ///   2. the second call MUST re-apply the manager registration — this is what
    ///      wins last over AppKit's `applicationDidFinishLaunching:` default; the
    ///      old first-install-wins no-op that SKIPPED re-registration is the bug
    ///      (band-aid-immune: `registers == 2`).
    #[test]
    fn reregister_reuses_handler_but_reapplies_registration() {
        use std::cell::Cell;

        let mut slot: Option<&'static str> = None;
        let creates = Cell::new(0u32);
        let registers = Cell::new(0u32);

        // First call (the early `run_app` install): creates + registers.
        ensure_and_register_in(
            &mut slot,
            || {
                creates.set(creates.get() + 1);
                "ORIGINAL-HANDLER"
            },
            |_| registers.set(registers.get() + 1),
        );
        assert_eq!(creates.get(), 1, "first call creates the handler");
        assert_eq!(registers.get(), 1, "first call registers with the manager");
        assert_eq!(slot, Some("ORIGINAL-HANDLER"));

        // Second call (the post-launch reregister from `resumed`): MUST reuse the
        // existing handler (creator not re-run) yet MUST re-apply the registration.
        ensure_and_register_in(
            &mut slot,
            || {
                creates.set(creates.get() + 1);
                "REPLACEMENT-HANDLER"
            },
            |_| registers.set(registers.get() + 1),
        );
        assert_eq!(
            creates.get(),
            1,
            "the handler must be REUSED, not recreated — a recreate would drop the \
             cold-launch launch-queue + the registered sink held on the original object"
        );
        assert_eq!(
            registers.get(),
            2,
            "the re-register MUST re-apply the manager registration (last-write-wins \
             over AppKit's applicationDidFinishLaunching default) — a first-install-wins \
             no-op that skips this is the G61 bug"
        );
        assert_eq!(
            slot,
            Some("ORIGINAL-HANDLER"),
            "the slot must still hold the ORIGINAL handler (identity preserved)"
        );
    }

    /// C8 (G61 cold leg) — the WillFinishLaunching observer install must ride on
    /// the once-only handler-CREATION path, NOT on every re-registration.
    ///
    /// `ensure_handler_and_register` bundles `install_will_finish_launching_observer`
    /// into the `create` closure of `ensure_and_register_in` (the AppKit-free core
    /// both `install_…` and `reregister_…` route through). This drives that core
    /// with a creator that ALSO counts observer-installs (exactly as the production
    /// creator does) + a register spy, and pins the cold-leg contract:
    ///
    ///   * the observer is installed EXACTLY ONCE — on the first (creation) call —
    ///     because a re-add on every `resumed` re-registration would pile up
    ///     duplicate observers (each firing a redundant re-register on the next
    ///     launch, and outliving nothing since the handler is process-lifetime);
    ///   * the manager registration is still re-applied on EVERY call (the K10
    ///     last-write-wins the warm leg depends on).
    ///
    /// Band-aid-immune: moving the observer-install out of the create closure into
    /// the register closure (so it fires per-call) makes `observer_installs == 2`
    /// and FAILS this. (Source-presence that the wiring exists at all is pinned by
    /// `tests/open_documents_cold_launch_will_finish_observer_wiring.rs`.)
    #[test]
    fn will_finish_observer_rides_on_handler_creation_once() {
        use std::cell::Cell;

        let mut slot: Option<&'static str> = None;
        let observer_installs = Cell::new(0u32);
        let registers = Cell::new(0u32);

        let create = || {
            // Mirrors the production `create` closure: make the handler AND install
            // its WillFinishLaunching observer together.
            observer_installs.set(observer_installs.get() + 1);
            "HANDLER"
        };
        let register = |_: &&str| registers.set(registers.get() + 1);

        // First call (early `run_app` install): creates + installs observer +
        // registers.
        ensure_and_register_in(&mut slot, create, register);
        assert_eq!(
            observer_installs.get(),
            1,
            "first call installs the observer"
        );
        assert_eq!(registers.get(), 1, "first call registers with the manager");

        // Second call (the post-launch reregister from `resumed`): re-applies the
        // registration but must NOT re-install the observer.
        ensure_and_register_in(&mut slot, create, register);
        assert_eq!(
            observer_installs.get(),
            1,
            "the WillFinishLaunching observer must be installed ONCE (on creation), \
             not re-added on every re-registration"
        );
        assert_eq!(
            registers.get(),
            2,
            "the manager registration must still be re-applied on every call \
             (K10 warm-leg last-write-wins)"
        );
    }
}
