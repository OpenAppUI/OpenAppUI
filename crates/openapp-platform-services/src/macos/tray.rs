//! macOS [`TrayService`] real impl — **install / update / remove**.
//!
//! The install/update/remove bodies of the macOS tray REUSE the shipped
//! `status_item::macos` NSStatusBar plumbing: the
//! `pub(crate)` `icon_to_nsimage` /
//! `build_nsmenu` translations + the
//! `NSStatusBar::systemStatusBar().statusItemWithLength:` /
//! `removeStatusItem:` lifecycle. The tray leaves `status_item/mod.rs` untouched
//! (pinned by the `seam_p5ps_tray_does_not_false_green_s11_guards` fence).
//!
//! # What this module does
//!
//! - [`install`](TrayService::install) — `MainThreadMarker` gate →
//!   `NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength)`
//!   → icon (via `icon_to_nsimage` →
//!   `button.setImage:`) + tooltip (`button.setToolTip:`) + menu (via
//!   `build_nsmenu` → `item.setMenu:`); the returned
//!   [`TrayHandle`] RETAINS the `NSStatusItem` for its lifetime
//!   (`TrayHandle::from_macos_item`).
//! - [`update`](TrayService::update) — re-apply the icon/tooltip/menu setters
//!   onto the handle's retained `NSStatusItem` (same setter path as `install`).
//! - [`remove`](TrayService::remove) — `NSStatusBar::systemStatusBar().
//!   removeStatusItem:` the handle's item, then drop the retain (consumes the
//!   handle).
//! - [`flash`](crate::TrayHandle::flash) — the NSStatusItem attention
//!   indication is the button highlight (objc2-app-kit exposes no dedicated
//!   NSStatusItem attention API).
//!
//! # Live click/scroll producer (the riskiest Tray binding)
//!
//! `OpenAppTrayClickTarget` (crate-private) is the `declare_class!` action-target
//! object that turns real `NSStatusBarButton` mouse + scroll events into a
//! `Signal::set(Some(TrayClick { button, kind }))` on the AppKit main thread —
//! the live PRODUCER half of [`TrayHandle::click_signal`](crate::TrayHandle::click_signal).
//! Structurally identical to the shipped [`crate::macos::power::MacosPowerService`]'s
//! `SleepObserver` (`power.rs:84-152`) and `OpenAppMenuActionTarget`
//! (`menu_action_helper.rs:102-164`): a `MainThreadOnly` `NSResponder` subclass
//! holding a `RefCell<Signal<Option<TrayClick>>>` ivar.
//!
//! - **`performAction:`** (an action selector) reads
//!   `NSApplication::currentEvent()`'s `r#type()` / `clickCount()` →
//!   `decode_click` (a thin PURE-Rust mapper, separately unit-testable) →
//!   `Signal::set(Some(TrayClick { .. }))`.
//! - **`scrollWheel:`** (a method OVERRIDE taking the `NSEvent` directly — the
//!   one novel piece with no in-crate precedent) reads `scrollingDeltaY()` →
//!   `decode_scroll` → `Signal::set(Some(TrayClick { button: None-equivalent,
//!   kind: Scroll { delta } }))`.
//!
//! The target is attached to the status button at the [`install`](TrayService::install)
//! site via `setTarget:` + `setAction:(performAction:)` + `sendActionOn:` with an
//! `NSEventMask` of `LeftMouseUp | RightMouseUp` (so right-clicks reach the
//! action, not only the menu). The returned [`TrayHandle`] RETAINS the target for
//! its lifetime (the natural owner — a deliberate divergence from
//! `menu_action_helper.rs`'s process-global `TARGET_REGISTRY`, since a tray entry
//! has a clear "definitively gone" signal: the handle drop / `remove(handle)`).
//!
//! All click/scroll DECODING lives in the pure-Rust `decode_click` /
//! `decode_scroll` fns so the objc2 surface inside the selector methods stays
//! minimal (read the event, call the decoder, `Signal::set`). Those decoders
//! carry the CI-runnable unit coverage (the `NSStatusBarButton` mouse binding
//! itself is manual-only — no headless driver).
//!
//! There is no `show_balloon` (a Windows-only idea; macOS has no balloon),
//! so it is NOT a method on this surface.
//!
//! Every `unsafe` block carries a `// SAFETY:` comment per the
//! `status_item/macos.rs` + `macos/power.rs` discipline; `#![deny(unsafe_op_in_
//! unsafe_fn)]` (lib.rs) is honored.

#![cfg(target_os = "macos")]

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{declare_class, msg_send_id, mutability, sel, ClassType, DeclaredClass};
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventMask, NSEventType, NSImage, NSMenu, NSResponder, NSStatusBar,
    NSVariableStatusItemLength,
};
use objc2_foundation::{MainThreadMarker, NSData, NSObjectProtocol, NSString};

use openapp_platform::PlatformError;
use openapp_signals::Signal;

use crate::tray::TrayIcon;
use crate::tray::{
    ServiceBackendKind, TrayButton, TrayClick, TrayClickKind, TrayConfig, TrayHandle, TrayService,
};

// ─────────────────────────────────────────────────────────────────────
// Pure-Rust click/scroll decoders (the §6 mitigation — minimal objc2 surface,
// CI-unit-testable in isolation from the NSStatusBarButton binding)
// ─────────────────────────────────────────────────────────────────────

/// **Test support** — the `NSMenu` a tray / status item
/// installs for `def`, built exactly as the installed item builds it
/// ([`build_nsmenu`]) but without an `NSStatusItem`, so the
/// main-thread smoke (`tests/native_menu_macos_smoke.rs`) compares its rows
/// with the menu bar's, `NSMenuItem` by `NSMenuItem`.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn tray_menu_probe(
    def: &crate::menu::MenuDef,
    mtm: MainThreadMarker,
) -> Retained<objc2_app_kit::NSMenu> {
    build_nsmenu(def, mtm)
}

/// **Test support (unsafe tests T1)** — the `NSStatusItem` an installed tray
/// handle retains, so the main-thread smoke reads the live status button back
/// (image, tooltip, title, target / action, menu) and sees `remove` detach it.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn tray_status_item_probe(
    handle: &TrayHandle,
) -> Option<Retained<objc2_app_kit::NSStatusItem>> {
    handle.macos_item().cloned()
}

/// Decode an `NSStatusBarButton` action event into a [`TrayClick`] from the raw
/// scalar fields read off `NSApp.currentEvent` — a PURE function (no objc2) so it
/// carries CI-runnable unit coverage for the click discrimination even though the
/// `NSStatusBarButton` binding itself is manual-only.
///
/// - `event_type` is the `NSEventType` raw discriminant (`NSEvent::r#type().0`):
///   `RightMouseUp` (4) / `RightMouseDown` (3) → [`TrayButton::Right`], anything
///   else → [`TrayButton::Left`] (the common left-up case + a sensible default).
/// - `click_count >= 2` → [`TrayClickKind::Double`], else [`TrayClickKind::Single`].
///
/// A right double-click decodes to `{ Right, Double }`; the band-aid the witnesses
/// defeat is a constant return that ignores either field (right reads as left, or
/// double reads as single).
pub(crate) fn decode_click(event_type: usize, click_count: isize) -> TrayClick {
    // `NSEventType` raw values (objc2-app-kit 0.2.2 `NSEvent.rs:14-20`):
    // LeftMouseDown=1, LeftMouseUp=2, RightMouseDown=3, RightMouseUp=4.
    let right_down = NSEventType::RightMouseDown.0;
    let right_up = NSEventType::RightMouseUp.0;
    let button = if event_type == right_down || event_type == right_up {
        TrayButton::Right
    } else {
        TrayButton::Left
    };
    let kind = if click_count >= 2 {
        TrayClickKind::Double
    } else {
        TrayClickKind::Single
    };
    TrayClick { button, kind }
}

/// Decode a `scrollWheel:` event into a [`TrayClick`] from the raw vertical scroll
/// delta — a PURE function (no objc2) so it carries CI-runnable unit coverage.
///
/// A scroll is button-less (PS.md's `on_scroll` folds into the single click
/// stream): `TrayButton` has no "no button" variant, so a pure scroll labels
/// its button [`TrayButton::Left`] — the conventional "primary" surface the app
/// reads alongside `kind: Scroll` (the `kind` is the discriminator). The
/// `delta` is carried
/// verbatim so the app can react to scroll magnitude + direction (positive = up /
/// away from the user, AppKit convention).
pub(crate) fn decode_scroll(delta_y: f64) -> TrayClick {
    TrayClick {
        button: TrayButton::Left,
        kind: TrayClickKind::Scroll { delta: delta_y },
    }
}

// ─────────────────────────────────────────────────────────────────────
// OpenAppTrayClickTarget — the declare_class! action target (the new objc2 surface)
// ─────────────────────────────────────────────────────────────────────

/// Ivars carried by every [`OpenAppTrayClickTarget`] instance — the
/// `Signal<Option<TrayClick>>` the action / scroll callbacks write into.
///
/// `RefCell` because `declare_class!`'s selector methods receive `&self`
/// (Objective-C `instancemethod` semantics) and `Signal::set` writes through an
/// immutable receiver — the identical rationale as
/// [`crate::macos::power::SleepObserver`]'s `SleepObserverIvars` (`power.rs:84-86`)
/// and `OpenAppMenuActionTargetIvars` (`menu_action_helper.rs:102-108`).
pub(crate) struct OpenAppTrayClickTargetIvars {
    /// The click signal written on every real `NSStatusBarButton` click/scroll.
    /// This IS the same `Signal` the issued [`TrayHandle::click_signal`] returns,
    /// so a subscribed effect observes the write inside its body.
    signal: RefCell<Signal<Option<TrayClick>>>,
}

declare_class!(
    /// macOS-side action + scroll target for an `NSStatusBarButton`'s
    /// `setTarget:` / `setAction:` wiring. Subclasses
    /// `NSResponder`; declares a `performAction:` action selector (AppKit
    /// dispatches it on the main thread for the `sendActionOn:` event mask) + a
    /// `scrollWheel:` override, reached because [`attach_click_target`] splices
    /// the target in as the button's next responder (a scroll over the button
    /// goes up its responder chain).
    ///
    /// Both callbacks `Signal::set` the [`TrayClick`] decoded from the event onto
    /// the ivar signal — the live PRODUCER half of
    /// [`TrayHandle::click_signal`](crate::TrayHandle::click_signal).
    ///
    /// `pub(crate)` (matching `OpenAppMenuActionTarget`): the cross-platform
    /// [`TrayHandle`] holds a `Retained<Self>` in a PRIVATE field, so the type
    /// only needs crate visibility — it is not part of the public surface.
    pub(crate) struct OpenAppTrayClickTarget;

    // SAFETY:
    // - Superclass `NSResponder` imposes no subclassing constraints beyond the
    //   main thread (below); `scrollWheel:` is an `NSResponder` method we override.
    // - `MainThreadOnly` matches AppKit's documented main-thread delivery of
    //   NSControl actions + responder scrollWheel events (NSStatusBarButton
    //   tracks its mouse + scroll on the main thread; the callbacks arrive
    //   synchronously from the AppKit event loop). This is the same
    //   main-thread-delivery contract `SleepObserver` (NSWorkspace
    //   notifications) and `OpenAppMenuActionTarget` (NSMenu actions) rely on.
    // - No custom `Drop` impl — the auto-generated dealloc drops the
    //   `RefCell<Signal<…>>` ivar via Rust's normal ownership flow (the
    //   `Signal<T>` is a `Copy` 16-byte id pair, nothing to release).
    unsafe impl ClassType for OpenAppTrayClickTarget {
        type Super = NSResponder;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "OpenAppTrayClickTarget";
    }

    impl DeclaredClass for OpenAppTrayClickTarget {
        type Ivars = OpenAppTrayClickTargetIvars;
    }

    unsafe impl NSObjectProtocol for OpenAppTrayClickTarget {}

    unsafe impl OpenAppTrayClickTarget {
        /// `performAction:` callback. AppKit's NSControl action dispatch invokes
        /// this selector on the main thread when the user clicks the
        /// `NSStatusBarButton` this target is bound to (for the
        /// `LeftMouseUp | RightMouseUp` mask set via `sendActionOn:`).
        ///
        /// Reads `NSApplication::currentEvent()` (the event that triggered the
        /// action) for the button (`r#type`) + click count, runs the PURE
        /// [`decode_click`] mapper, then `Signal::set`s the resulting
        /// [`TrayClick`]. The `_sender` (the `NSStatusBarButton*`) is unused — the
        /// discriminating data lives on the current event.
        #[method(performAction:)]
        fn perform_action(&self, _sender: Option<&NSObject>) {
            // The action is delivered on the main thread (the `MainThreadOnly`
            // class invariant); obtain the marker to read `NSApp.currentEvent`.
            let Some(mtm) = MainThreadMarker::new() else {
                // Defensive: AppKit only dispatches this on the main thread, so
                // this branch is unreachable in practice. No silent drop of a
                // real click — we simply cannot read the event off-main.
                return;
            };
            // SAFETY: `sharedApplication(mtm)` is the process-singleton NSApp
            // accessor (requires the main-thread marker we just obtained).
            let app = NSApplication::sharedApplication(mtm);
            // `currentEvent()` is the event currently being dispatched — the
            // mouse-up that fired this action. `None` only outside an event
            // dispatch (not our case); decode a default single-left then.
            let event = app.currentEvent();
            let click = match event {
                Some(ev) => {
                    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_click_reads_the_current_event
                    // SAFETY: `r#type()` / `clickCount()` are simple scalar
                    // accessors on `NSEvent`; reading them requires no
                    // main-thread marker (they touch no UI), and the event is a
                    // live `Retained<NSEvent>` from `currentEvent()`.
                    let event_type = unsafe { ev.r#type() }.0;
                    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_click_reads_the_current_event
                    // SAFETY: as `type` above — `clickCount` is a readonly accessor on the live
                    // `Retained<NSEvent>` from `currentEvent()`.
                    let click_count = unsafe { ev.clickCount() };
                    decode_click(event_type, click_count)
                }
                None => decode_click(NSEventType::LeftMouseUp.0, 1),
            };
            // Write the decoded click onto the ivar signal — subscribers re-fire
            // on the next `SignalRuntime::flush()` (the write-now / observe-next-
            // frame contract, `power.rs:135`).
            self.ivars().signal.borrow().set(Some(click));
        }

        /// `scrollWheel:` override. A scroll over the `NSStatusBarButton` goes up
        /// the button's responder chain, where [`attach_click_target`] put this
        /// target right after the button.
        ///
        /// Reads the event's `scrollingDeltaY` directly (this override takes the
        /// `NSEvent` as its argument — unlike `performAction:`, no
        /// `NSApp.currentEvent` lookup is needed), runs the PURE [`decode_scroll`]
        /// mapper, then `Signal::set`s the resulting [`TrayClick`]
        /// (`kind: Scroll { delta }`).
        #[method(scrollWheel:)]
        fn scroll_wheel(&self, event: &NSEvent) {
            // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_scroll_reaches_the_click_signal
            // SAFETY: `scrollingDeltaY()` is a simple scalar accessor on the live
            // `&NSEvent` AppKit handed us; it touches no UI and needs no
            // main-thread marker (and `scrollWheel:` is delivered on the main
            // thread regardless, per the `MainThreadOnly` class invariant).
            let delta_y = unsafe { event.scrollingDeltaY() };
            let click = decode_scroll(delta_y);
            self.ivars().signal.borrow().set(Some(click));
        }
    }
);

impl OpenAppTrayClickTarget {
    /// Construct a new target bound to `signal`. Main-thread-only (the
    /// `MainThreadMarker` witnesses the AppKit context the `declare_class!`
    /// `MainThreadOnly` mutability requires).
    ///
    /// Mirrors `SleepObserver::new` (`power.rs:156-166`) and
    /// `OpenAppMenuActionTarget::new` (`menu_action_helper.rs:174-185`).
    fn new(signal: Signal<Option<TrayClick>>, mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>();
        let this = this.set_ivars(OpenAppTrayClickTargetIvars {
            signal: RefCell::new(signal),
        });
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_install_update_remove
        // SAFETY: `init` on `Allocated<Self>` is the canonical objc2 construction
        // pattern; the ivars are populated via `set_ivars` immediately above,
        // satisfying the `DeclaredClass::Ivars` contract. The returned
        // `Retained<Self>` carries a +1 retain; the caller's `setTarget:` adds
        // AppKit's retain on top, and the issued `TrayHandle` holds this one for
        // the handle's lifetime.
        unsafe { msg_send_id![super(this), init] }
    }
}

/// Attach `target` to `button` as its click/scroll producer: wire
/// `setTarget:` + `setAction:(performAction:)` + `sendActionOn:(LeftMouseUp |
/// RightMouseUp)` so both left- and right-button mouse-ups reach
/// `performAction:`, and splice the target in as the button's next responder so
/// a scroll over the button reaches its `scrollWheel:` override.
///
/// Returns nothing; the caller retains `target` in the issued [`TrayHandle`].
fn attach_click_target(button: &objc2_app_kit::NSStatusBarButton, target: &OpenAppTrayClickTarget) {
    // Down-cast the typed target to `&AnyObject` for the `setTarget:` arg (every
    // `NSObject` subclass AsRefs to `AnyObject`) — the same idiom
    // `menu_action_helper.rs:291` uses.
    let target_any: &AnyObject = target.as_ref();
    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_install_update_remove
    // SAFETY: `setTarget:` retains the target via standard Cocoa property
    // semantics; the `&AnyObject` is our `OpenAppTrayClickTarget` (an `NSResponder`
    // subclass). NSControl mutators require the AppKit main thread, upheld by the
    // caller's `mtm` (the install path obtained it via `Self::mtm()?`).
    unsafe {
        button.setTarget(Some(target_any));
    }
    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_install_update_remove
    // SAFETY: `sel!(performAction:)` is a compile-time-resolved selector handle
    // naming the method declared in the `declare_class!` block above;
    // `setAction:` accepts `Option<Sel>`.
    unsafe {
        button.setAction(Some(sel!(performAction:)));
    }
    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_install_update_remove
    // SAFETY: `sendActionOn:` sets the event mask on which the control fires its
    // action. We request `LeftMouseUp | RightMouseUp` so right-clicks reach
    // `performAction:` (not only the menu) — without this the default
    // `LeftMouseUp`-only mask would drop right-click discrimination. The return
    // value (the PREVIOUS mask) is intentionally discarded.
    unsafe {
        let _previous = button.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
    }
    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_scroll_reaches_the_click_signal
    // SAFETY: `nextResponder` / `setNextResponder:` are plain NSResponder
    // accessors, called on the AppKit main thread (the caller's `mtm`). The target
    // takes the button's old next responder, so the rest of the chain is intact;
    // the button's `nextResponder` reference is weak, and the issued `TrayHandle`
    // retains the target for as long as the item lives.
    unsafe {
        target.setNextResponder(button.nextResponder().as_deref());
        button.setNextResponder(Some(&**target));
    }
}

/// macOS production [`TrayService`] real implementation: install/update/remove
/// reusing the shipped `status_item` plumbing, plus the live click/scroll
/// producer.
///
/// Reached via the [`crate::PlatformTrayService`] alias on macOS. The service
/// itself holds no `NSStatusItem` — each [`TrayHandle`] returned from
/// [`install`](TrayService::install) OWNS its own retained `NSStatusItem` (the
/// natural owner; `remove` consumes the handle and releases the retain). The
/// `click` signal is seeded `None` here; the `NSStatusBarButton` action
/// target / `scrollWheel:` override drives it.
pub struct MacosTrayService {
    /// Click signal seeded to `None`. The live PRODUCER that `Signal::set`s it
    /// from the `NSStatusBarButton` action target / `scrollWheel:` override; the
    /// [`TrayHandle`]s this service issues carry THIS signal so the producer + the
    /// app subscriber share one slot.
    click: Signal<Option<TrayClick>>,
}

impl MacosTrayService {
    /// Construct a new `MacosTrayService` with the click signal seeded to `None`.
    ///
    /// Infallible — the service struct holds no AppKit object, so it needs no
    /// `MainThreadMarker` at construction (exactly like `NSStatusItemBackend::new`,
    /// which constructs freely and gates the main-thread invariant per-call). The
    /// inner signal is allocated under the currently-active `SignalScope`. The
    /// main-thread gate lives in `install` / `update` / `remove` (each calls
    /// `Self::mtm`).
    pub fn new() -> Self {
        Self {
            click: Signal::new(None),
        }
    }

    /// Common preamble: obtain `MainThreadMarker` or return a typed error if off
    /// the main thread (mirrors `NSStatusItemBackend::mtm`'s shape — no panic).
    /// `NSStatusBar` / `NSStatusItem` operations require the AppKit main
    /// thread.
    fn mtm() -> Result<MainThreadMarker, PlatformError> {
        MainThreadMarker::new().ok_or_else(|| PlatformError::MenuCreation {
            message: "Tray operations must run on the AppKit main thread".to_string(),
        })
    }

    /// Apply a [`TrayConfig`]'s icon / tooltip / menu onto a retained
    /// `NSStatusItem` (the shared setter path of both `install` and `update`).
    ///
    /// REUSES the `status_item` plumbing: icon →
    /// `icon_to_nsimage` → `button.setImage:`; tooltip →
    /// `button.setToolTip:`; menu → `build_nsmenu` →
    /// `item.setMenu:`. A `None` field clears that aspect (matching the
    /// `NSStatusItemBackend::set_icon` / `set_menu` `None`-clears contract).
    fn apply_config(
        item: &objc2_app_kit::NSStatusItem,
        config: &TrayConfig,
        mtm: MainThreadMarker,
        img: Option<Retained<NSImage>>,
    ) {
        // Icon + tooltip route through the status button per the modern AppKit
        // pattern (NSStatusItem::setImage/setTitle are deprecated as of
        // macOS 10.10; the documented replacement is `item.button().setImage:`).
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_install_update_remove
        // SAFETY: `button(mtm)` returns `Option<Retained<NSStatusBarButton>>`; a
        // fresh status item from `statusItemWithLength:` always has a button, but
        // we tolerate `None` as a no-op for forward-compat. The main-thread
        // invariant is upheld by the `mtm` the caller obtained via `Self::mtm()`.
        let button_opt = unsafe { item.button(mtm) };
        if let Some(button) = &button_opt {
            // Icon: `None` clears (setImage(None)); `Some(icon)` decodes via the
            // reused translation. `TrayIcon` IS `status_item::TrayIcon` on macOS (D7
            // re-export), so the icon is handed straight in with no conversion.

            // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_install_update_remove
            // SAFETY: `setImage:` is the documented modern status-button image
            // setter; `as_deref()` passes `Option<&NSImage>` (None clears).
            // Main-thread upheld by `mtm`.
            unsafe {
                button.setImage(img.as_deref());
            }

            // Tooltip: on the status button per the modern AppKit pattern
            // (`NSStatusItem::setToolTip:` is deprecated in favor of
            // `button.toolTip`). `None` clears it. `setToolTip:` reaches the
            // button via the NSView super (NSStatusBarButton → NSButton →
            // NSControl → NSView).
            let tooltip_ns = config.tooltip.as_deref().map(NSString::from_str);
            // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_install_update_remove
            // SAFETY: `setToolTip:` accepts `Option<&NSString>` (None clears);
            // the NSString (if any) was just built. Main-thread upheld by `mtm`
            // (NSView mutators require the AppKit main thread).
            unsafe {
                button.setToolTip(tooltip_ns.as_deref());
            }

            // Title: `TrayConfig::title`, the text beside the icon. An
            // empty string clears it.
            let title_ns = NSString::from_str(config.title.as_deref().unwrap_or(""));
            // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_install_update_remove
            // SAFETY: `setTitle:` takes a non-null `&NSString` just built;
            // main-thread upheld by `mtm` (the same call status_item/macos.rs makes).
            unsafe {
                button.setTitle(&title_ns);
            }
        }

        // Menu: clicking the status item opens this NSMenu. `None` clears it
        // (`setMenu(None)` makes the click inert — the `set_menu` contract).
        let ns_menu = config.menu.as_ref().map(|def| build_nsmenu(def, mtm));
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_install_update_remove
        // SAFETY: `setMenu:` accepts `Option<&NSMenu>` (None clears); the menu
        // (if any) was just built via the reused `build_nsmenu`. Main-thread
        // upheld by `mtm`.
        unsafe {
            item.setMenu(ns_menu.as_deref());
        }
    }
}

impl Default for MacosTrayService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for MacosTrayService {}
impl TrayService for MacosTrayService {
    fn install(&self, config: TrayConfig) -> Result<TrayHandle, PlatformError> {
        let mtm = Self::mtm()?;
        let img = config.icon.as_ref().map(icon_to_nsimage).transpose()?;
        if let Some(menu) = &config.menu {
            crate::menu_spec::validate_menu(&menu.items)?;
        }
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_install_update_remove
        // SAFETY: `NSStatusBar::systemStatusBar()` is the process-singleton
        // status-bar accessor; `statusItemWithLength:` allocates a fresh
        // `NSStatusItem` retained by the system status bar (and by us). Both
        // calls require the AppKit main thread, just verified via `Self::mtm()`.
        let item = unsafe {
            let bar = NSStatusBar::systemStatusBar();
            bar.statusItemWithLength(NSVariableStatusItemLength)
        };
        // Apply icon / tooltip / menu (REUSES the status_item plumbing, D7).
        Self::apply_config(&item, &config, mtm, img);

        // Wire the live click/scroll PRODUCER (card p5ps-22): construct the action
        // target bound to THIS service's click signal, then attach it to the
        // status button via setTarget:/setAction:/sendActionOn:. The handle RETAINS
        // the target (and the NSStatusItem) for its lifetime — see below.
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_install_update_remove
        // SAFETY: `button(mtm)` returns the status button (or `None`); a fresh
        // status item from `statusItemWithLength:` always has a button, but we
        // tolerate `None` (no producer wired — the click signal stays inert). The
        // main-thread invariant is upheld by the `mtm` from `Self::mtm()`.
        let button_opt = unsafe { item.button(mtm) };
        let target = button_opt.map(|button| {
            let target = OpenAppTrayClickTarget::new(self.click.clone(), mtm);
            attach_click_target(&button, &target);
            target
        });

        // The handle RETAINS the `NSStatusItem` AND the click target for its
        // lifetime (the natural owner; `remove` / drop releases both) and carries
        // the click signal the p5ps-22 producer now drives.
        let handle = TrayHandle::from_macos_item(self.click.clone(), item, target);
        // Card `w5-164` — the installed menu follows its live state.
        handle.follow_menu(config.menu.as_ref());
        Ok(handle)
    }

    fn update(&self, handle: &TrayHandle, config: TrayConfig) -> Result<(), PlatformError> {
        let mtm = Self::mtm()?;
        let item = handle
            .macos_item()
            .ok_or_else(|| PlatformError::MenuCreation {
                message: "TrayService::update called on a handle with no installed NSStatusItem"
                    .to_string(),
            })?;
        // Re-apply the icon / tooltip / menu setters onto the handle's retained
        // item — the same `apply_config` path `install` used (D7 reuse).
        let img = config.icon.as_ref().map(icon_to_nsimage).transpose()?;
        if let Some(menu) = &config.menu {
            crate::menu_spec::validate_menu(&menu.items)?;
        }
        Self::apply_config(item, &config, mtm, img);
        // Card `w5-164` — the updated menu (or none) is the one followed.
        handle.follow_menu(config.menu.as_ref());
        Ok(())
    }

    fn remove(&self, handle: TrayHandle) {
        // Dropping the handle runs the one removal path (`remove_status_item`).
        drop(handle);
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        // The band-aid-immune type-identity observable p5ps-90's witness reads.
        ServiceBackendKind::MacosTray
    }
}

// ─────────────────────────────────────────────────────────────────────
// NSImage / NSMenu plumbing — crate-private helpers of the one tray backend.
// ─────────────────────────────────────────────────────────────────────

/// Translate a [`TrayIcon`] into a `Retained<NSImage>`, lazily decoding the
/// path / bytes / SF Symbol per variant. `None` when no image results (a
/// missing or undecodable file; an unknown symbol on pre-Big-Sur macOS).
/// Callers hold the AppKit main thread.
pub(crate) fn icon_to_nsimage(icon: &TrayIcon) -> Result<Retained<NSImage>, PlatformError> {
    let (image, template) = match icon {
        TrayIcon::SystemTemplate(name) => {
            let name = NSString::from_str(name);
            // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_handle_setters_reach_the_button
            // SAFETY: main-thread caller, live NSString, nil is handled as a conversion error.
            let image =
                unsafe { NSImage::imageWithSystemSymbolName_accessibilityDescription(&name, None) };
            (image, true)
        }
        TrayIcon::FromPath { path, template } => {
            let bytes = crate::icon_image::read(path)?;
            crate::icon_image::validate(&bytes)?;
            let data = NSData::with_bytes(&bytes);
            let image = NSImage::initWithData(NSImage::alloc(), &data);
            (
                image,
                *template
                    || path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.ends_with("Template")),
            )
        }
        TrayIcon::FromBytes { bytes, template } => {
            crate::icon_image::validate(bytes)?;
            let data = NSData::with_bytes(bytes);
            (NSImage::initWithData(NSImage::alloc(), &data), *template)
        }
    };
    let image = image.ok_or_else(|| crate::icon_image::error("native icon conversion failed"))?;
    if template {
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_handle_setters_reach_the_button
        // SAFETY: the retained image is live; callers uphold the AppKit main-thread requirement.
        unsafe {
            image.setTemplate(true);
        }
    }
    Ok(image)
}

/// Translate a [`MenuDef`](crate::menu::MenuDef) into an `NSMenu` through the ONE native menu
/// realizer the menu bar uses; a dynamic submenu realizes its
/// current rows (the installed item's re-install effect follows them).
pub(crate) fn build_nsmenu(def: &crate::menu::MenuDef, mtm: MainThreadMarker) -> Retained<NSMenu> {
    crate::macos::menu_realize::Realizer {
        mtm,
        dynamic: crate::macos::menu_realize::DynamicRows::Snapshot,
    }
    .menu(def)
}

// ─────────────────────────────────────────────────────────────────────
// CI unit coverage for the PURE click/scroll decoders (the §6 mitigation).
//
// The NSStatusBarButton mouse binding itself is manual-only (no headless driver,
// D9 #2/#4) — but the DECODE logic (NSEvent scalars → TrayButton / TrayClickKind)
// is pure Rust and fully CI-testable in isolation. These cover the exact
// discrimination the live `performAction:` / `scrollWheel:` callbacks delegate to.
// AP#18 revert-replay for the decoder: a constant-return `decode_click` (ignoring
// `event_type` / `click_count`) fails the right-vs-left + double-vs-single
// assertions below; a constant-delta `decode_scroll` fails the delta-passthrough.
// ─────────────────────────────────────────────────────────────────────
/// Remove `item` from the system status bar, then release it. Best-effort off
/// the AppKit main thread: the retain is released without the
/// `removeStatusItem:` call (no panic; the item lingers until process exit,
/// the honest behaviour of an off-main teardown).
pub(crate) fn remove_status_item(item: objc2::rc::Retained<objc2_app_kit::NSStatusItem>) {
    if MainThreadMarker::new().is_some() {
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_install_update_remove
        // SAFETY: `removeStatusItem:` removes the item from the system status
        // bar; the main-thread invariant is upheld by the check above.
        // Dropping the `Retained<NSStatusItem>` afterwards releases our
        // refcount.
        unsafe {
            NSStatusBar::systemStatusBar().removeStatusItem(&item);
        }
    }
}

#[cfg(test)]
mod decoder_tests {
    use super::*;

    #[test]
    fn decode_click_left_single() {
        // Left mouse-up (NSEventType 2), one click → { Left, Single }.
        let c = decode_click(NSEventType::LeftMouseUp.0, 1);
        assert_eq!(c.button, TrayButton::Left);
        assert_eq!(c.kind, TrayClickKind::Single);
    }

    #[test]
    fn decode_click_right_single() {
        // Right mouse-up (NSEventType 4), one click → { Right, Single }. The
        // right-button discrimination is the band-aid-immune leg: a decoder that
        // ignores `event_type` would read this as Left.
        let c = decode_click(NSEventType::RightMouseUp.0, 1);
        assert_eq!(c.button, TrayButton::Right);
        assert_eq!(c.kind, TrayClickKind::Single);
    }

    #[test]
    fn decode_click_left_double() {
        // Left mouse-up, click_count == 2 → { Left, Double }. A decoder that
        // ignores `click_count` would read this as Single.
        let c = decode_click(NSEventType::LeftMouseUp.0, 2);
        assert_eq!(c.button, TrayButton::Left);
        assert_eq!(c.kind, TrayClickKind::Double);
    }

    #[test]
    fn decode_click_right_double() {
        // Right mouse-down (NSEventType 3) is also classified Right (a
        // belt-and-braces — some sendActionOn masks surface the down event);
        // click_count >= 2 → Double. Pins BOTH fields simultaneously.
        let c = decode_click(NSEventType::RightMouseDown.0, 3);
        assert_eq!(c.button, TrayButton::Right);
        assert_eq!(c.kind, TrayClickKind::Double);
    }

    #[test]
    fn decode_scroll_carries_delta_verbatim() {
        // A positive scroll delta is carried verbatim into Scroll { delta } and
        // the button is the conventional primary (Left) for the button-less
        // scroll. A constant-delta decoder fails the exact-delta assertion.
        let c = decode_scroll(12.5);
        assert_eq!(c.button, TrayButton::Left);
        match c.kind {
            TrayClickKind::Scroll { delta } => assert_eq!(delta, 12.5),
            other => panic!("expected TrayClickKind::Scroll, got {other:?}"),
        }
    }

    #[test]
    fn decode_scroll_carries_negative_delta() {
        // Negative delta (scroll down / toward the user, AppKit convention) is
        // carried with its sign — proving the decoder does not abs()/clamp it.
        let c = decode_scroll(-3.0);
        match c.kind {
            TrayClickKind::Scroll { delta } => assert_eq!(delta, -3.0),
            other => panic!("expected TrayClickKind::Scroll, got {other:?}"),
        }
    }
}
