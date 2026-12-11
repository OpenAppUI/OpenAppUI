//! NSMenuItem `setAction:` / `setTarget:` shared closure-binding helper.
//!
//! # Why a shared target
//!
//! An `NSMenuItem` built with `setTitle:` / `setKeyEquivalent:` /
//! `setEnabled:` only — no `setAction:` + `setTarget:` — invokes nothing
//! when clicked: the row's [`crate::menu::MenuItem::Action`] closure
//! would be unreachable (a menu-bar "Quit" or a tray-menu item would do
//! nothing).
//!
//! This module provides a SHARED `objc2::declare_class!`-defined target
//! object [`OpenAppMenuActionTarget`] that holds an
//! `Rc<dyn Fn()>` ivar + a single `performAction:` selector method;
//! [`attach_target_action_to_nsmenuitem`] wires this target object onto
//! a fresh `NSMenuItem` via `setTarget:` + `setAction:(performAction:)`.
//! Every native menu row (menu bar, status-item / tray menu, context
//! menu) goes through this one helper, so no call site can drop the
//! closure.
//!
//! # Lifecycle + retention
//!
//! `NSMenuItem`'s `target` property is a **weak (non-retaining)**
//! reference — `setTarget:` does NOT keep the target object alive. The
//! `Retained<OpenAppMenuActionTarget>` handle the helper constructs is
//! released when the helper returns, so on its own the target would
//! deallocate immediately and AppKit's weak `target` would zero out,
//! leaving the NSMenuItem click-inert (or messaging a freed object).
//! The actual keep-alive is therefore the helper's own strong retain:
//! it stores the `Retained<OpenAppMenuActionTarget>` in a process-scoped
//! [`TARGET_REGISTRY`], which owns the target for the lifetime of the
//! menu (and process). It is not an optional safety net — under the weak
//! `target` property it is the SOLE owner; remove it and every menu
//! click dangles.
//!
//! The registry is never drained — targets accumulate for the lifetime
//! of the process (an NSMenuItem outlives its containing menu's
//! `MenuDef`, and there is no "menu definitively gone" signal). For the
//! examples that install a fixed menu once, that is a small bounded
//! set (counter installs 5 actions; status-item installs 3). An app that
//! REBUILDS its menus — each `MenuDef` replacement installing fresh
//! `MenuItem::Action`s — accumulates one entry per distinct action ever
//! installed: an unbounded growth. Keying the registry by menu
//! generation and draining it on `MenuDef` replacement is the deferred
//! fix.
//!
//! # Thread safety
//!
//! [`OpenAppMenuActionTarget`] is declared `MainThreadOnly`. The
//! `Rc<dyn Fn()>` ivar is `!Send`; the target's `performAction:`
//! selector method is dispatched by AppKit on the main thread per
//! Apple's NSMenu contract. The thread_local registry is implicitly
//! main-thread-pinned through the `MainThreadMarker` requirement to
//! construct an `OpenAppMenuActionTarget` in the first place.
//!
//! # Memory safety
//!
//! - No raw pointer arithmetic; all NSMenuItem field manipulation goes
//!   through objc2's typed bindings.
//! - The `Rc<dyn Fn()>` is moved into the target's ivar at construction;
//!   the `Drop` impl on `OpenAppMenuActionTarget` releases it via Rust's
//!   normal ownership flow (objc2's `declare_class!`-emitted dealloc
//!   walks the ivars).
//! - No dangling target: the local `Retained<T>` handle releases when
//!   the helper returns, and `NSMenuItem`'s `target` is weak (it holds no
//!   ownership), so the [`TARGET_REGISTRY`]'s strong `Retained` is the
//!   object's sole owner past that point — it releases only when the
//!   process exits.
//! - No use-after-free: every dispatched `performAction:` call messages a
//!   target the registry still strongly owns; the weak NSMenuItem
//!   `target` reference could not by itself keep it alive.
//!
//! # Production callers
//!
//! - `crates/openapp-platform-services/src/macos/menu.rs` —
//!   menu-bar items invoked via `set_app_global_menu` under
//!   `MenuPolicy::Native`.
//! - `crates/openapp-platform-services/src/status_item/macos.rs`
//!   — status-item tray menu invoked via `NSStatusItemBackend::install`
//!   + `set_menu`.
//!
//! The one realizer creates private invocation adapters over keyed row data,
//! registry commands and stock roles. Public menu rows carry no callback.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{declare_class, msg_send_id, mutability, sel, ClassType, DeclaredClass};
use objc2_app_kit::NSMenuItem;
use objc2_foundation::{MainThreadMarker, NSObjectProtocol};

/// Ivars carried by every [`OpenAppMenuActionTarget`] instance — the
/// `Rc<dyn Fn()>` closure invoked on `performAction:` selector dispatch.
///
/// Wrapped in `RefCell` because `declare_class!`'s selector methods
/// receive `&self` (Objective-C `instancemethod` semantics) and we need
/// the immutable receiver to clone the `Rc` for invocation. Mirrors
/// [`crate::macos::power::SleepObserverIvars`]'s shape.
pub(crate) struct OpenAppMenuActionTargetIvars {
    /// The closure invoked when the user clicks the menu item.
    /// Private `Rc<dyn Fn()>` adapter for the Objective-C target/action ABI.
    invoke: RefCell<Rc<dyn Fn()>>,
}

declare_class!(
    /// macOS-side target object for an NSMenuItem's `setAction:` +
    /// `setTarget:` wiring. Subclasses `NSObject`; declares one
    /// selector method `performAction:` that AppKit's NSMenu dispatch
    /// invokes when the user clicks the bound menu item.
    pub(crate) struct OpenAppMenuActionTarget;

    // SAFETY:
    // - Superclass `NSObject` imposes no subclassing constraints.
    // - `MainThreadOnly` matches AppKit's documented main-thread
    //   delivery of NSMenu actions (NSMenu tracks the menu mouse-down
    //   on the main thread; `performAction:` arrives synchronously
    //   from the AppKit event loop).
    // - No custom `Drop` impl — the auto-generated dealloc drops the
    //   `RefCell<Rc<dyn Fn()>>` ivar via Rust's normal ownership flow.
    unsafe impl ClassType for OpenAppMenuActionTarget {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "OpenAppMenuActionTarget";
    }

    impl DeclaredClass for OpenAppMenuActionTarget {
        type Ivars = OpenAppMenuActionTargetIvars;
    }

    unsafe impl NSObjectProtocol for OpenAppMenuActionTarget {}

    unsafe impl OpenAppMenuActionTarget {
        /// `performAction:` callback. AppKit's NSMenu dispatch invokes
        /// this selector on the main thread when the user clicks the
        /// NSMenuItem this target is bound to.
        ///
        /// The `_sender` argument is the standard `id` / `NSMenuItem*`
        /// payload that AppKit passes (`sender` in Cocoa parlance);
        /// we don't inspect it because the bound closure already
        /// captures everything it needs (signals, registries, etc.)
        /// via its `Rc` capture set.
        ///
        /// Clones the inner `Rc<dyn Fn()>` BEFORE invoking so the
        /// closure body can — if it chooses — re-enter the registry
        /// to mount additional menus / popups without tripping the
        /// `RefCell` borrow-check (the clone-then-invoke pattern is
        /// the canonical RAII-friendly form).
        #[method(performAction:)]
        fn perform_action(&self, _sender: Option<&NSObject>) {
            // Borrow the RefCell, clone the Rc out, drop the borrow,
            // THEN invoke. This sequence keeps the borrow scope as
            // narrow as possible so a re-entrant closure (e.g.,
            // mounting a follow-up menu) does not collide with the
            // outer borrow.
            let handler = self.ivars().invoke.borrow().clone();
            (handler)();
        }
    }
);

impl OpenAppMenuActionTarget {
    /// Construct a new target bound to `invoke`. Main-thread only.
    ///
    /// The target retains a clone of `invoke` in its ivar; when
    /// AppKit dispatches `performAction:` (after the user clicks the
    /// NSMenuItem this target is later bound to via
    /// [`attach_target_action_to_nsmenuitem`]), the ivar's `Rc<dyn Fn()>`
    /// is cloned and invoked.
    fn new(invoke: Rc<dyn Fn()>, mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>();
        let this = this.set_ivars(OpenAppMenuActionTargetIvars {
            invoke: RefCell::new(invoke),
        });
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::p4_8_fix2_nsmenu_action_click_fires_on_select_closure
        // SAFETY: `init` on `Allocated<Self>` is the canonical objc2
        // construction pattern; the ivars are populated above via
        // `set_ivars`, satisfying `DeclaredClass::Ivars`. The returned
        // `Retained<Self>` carries a +1 retain count; the caller's
        // subsequent `setTarget:` is WEAK and adds no retain, so this
        // handle (moved into `TARGET_REGISTRY`) is the object's owner.
        unsafe { msg_send_id![super(this), init] }
    }
}

thread_local! {
    /// Process-scoped registry holding strong refs to every
    /// [`OpenAppMenuActionTarget`] ever constructed.
    ///
    /// This registry is THE keep-alive described in the module rustdoc:
    /// `NSMenuItem`'s `target` property is weak (non-retaining), so
    /// `setTarget:` does not own the target. The strong `Retained` stored
    /// here is the sole owner — without it the target would deallocate as
    /// soon as the helper's local handle drops and the weak NSMenuItem
    /// `target` would zero. Targets accumulate for the process's lifetime
    /// (never drained); for the fixed-menu examples the count is a
    /// small bounded set (counter installs 5 distinct `MenuItem::Action`s;
    /// status-item installs 3), but a menu-rebuilding app grows it
    /// unboundedly.
    ///
    /// `thread_local!` rather than `OnceLock<Mutex<...>>` because
    /// `Retained<T>` is `!Send` and the helper is invoked exclusively
    /// from the AppKit main thread (the `MainThreadMarker` parameter
    /// chain enforces this at the type system).
    static TARGET_REGISTRY: RefCell<Vec<Retained<OpenAppMenuActionTarget>>> = const {
        RefCell::new(Vec::new())
    };
}

/// Attach a `setTarget:` + `setAction:(performAction:)` pair onto
/// `ns_item` such that clicking it in macOS's real NSMenu invokes
/// `invoke`.
///
/// # Production callers
///
/// - `crate::macos::menu_realize::Realizer::item` — the ONE
///   native menu realizer every native row goes through: the menu bar,
///   a status item's / tray's menu and the context menu.
///
/// The realizer supplies a private invocation adapter over canonical row data.
/// It rechecks gates and emits the row's typed event, or queues a typed native
/// context selection for the runtime drain. This is kernel glue.
///
/// # Thread safety
///
/// Must be called on the AppKit main thread; the function obtains a
/// `MainThreadMarker` via `MainThreadMarker::new()` and panics
/// gracefully if called off-main (the panic shape matches the existing
/// `set_app_global_menu` + `NSStatusItemBackend::install` discipline at
/// `crates/openapp-platform-services/src/macos/menu.rs:128` /
/// `status_item/macos.rs:77`). In practice every caller is reached
/// from `MainThreadMarker`-guarded code paths so the assertion never
/// fires in production.
///
/// # Logging on no-op
///
/// If `MainThreadMarker::new()` returns `None` (called off-main), the
/// function emits a `log::error!` + an `openapp_trace::event!` per the
/// Framework Quality Value #4 "no silent breakage" doctrine and
/// returns without wiring the action. The NSMenuItem ends up
/// click-inert in this edge case (the same failure this helper prevents
/// in the normal case), but a loud trace makes the regression visible
/// in production logs.
///
/// # One implementation
///
/// One implementation wires the action for every native menu surface:
/// the menu bar, the status-item / tray menu and the context menu.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn attach_target_action_to_nsmenuitem(ns_item: &NSMenuItem, invoke: Rc<dyn Fn()>) {
    let Some(mtm) = MainThreadMarker::new() else {
        // Off-main-thread invocation. Per Framework Quality Value #4,
        // emit loud diagnostics rather than silently dropping. The
        // NSMenuItem will be click-inert in this case — same defect
        // this card closes — but the trace makes the regression
        // visible in CI / production logs rather than masking it as a
        // silent UI bug.
        log::error!(
            target: "openapp::platform_services::menu",
            "attach_target_action_to_nsmenuitem called off the AppKit main thread; \
             NSMenuItem will be click-inert. This is a programming error — \
             every NSMenuItem construction path in v0.1 is reached from \
             MainThreadMarker-guarded code (set_app_global_menu, \
             NSStatusItemBackend::install/set_menu). If you see this in production \
             logs, a new caller is bypassing the main-thread guard."
        );
        openapp_trace::event!(
            "menu::action_attach_off_main_thread",
            "carrier" => "openapp_platform_services::macos::menu_action_helper",
        );
        return;
    };

    let target = OpenAppMenuActionTarget::new(invoke, mtm);

    let target_any: &AnyObject = target.as_ref().as_ref();
    // SAFETY: `setTarget:` stores the target as a WEAK (non-retaining)
    // reference — the strong keep-alive is the `TARGET_REGISTRY` push
    // below, NOT this call; the `&AnyObject` parameter is satisfied by
    // down-casting our `Retained<OpenAppMenuActionTarget>` to
    // `&AnyObject` via `AsRef::as_ref` — every `NSObject` subclass
    // (which `OpenAppMenuActionTarget` is, via the `declare_class!`
    // `Super = NSObject` declaration) AsRefs to `AnyObject`. Both
    // methods require main-thread invocation, which the `mtm` we
    // obtained above witnesses transitively. The two unsafe blocks are
    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::p4_8_fix2_nsmenu_action_click_fires_on_select_closure
    // separate so each carries its own per-block SAFETY note per the
    // workspace's unsafe-block discipline.
    unsafe {
        ns_item.setTarget(Some(target_any));
    }
    let action: Sel = sel!(performAction:);
    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::p4_8_fix2_nsmenu_action_click_fires_on_select_closure
    // SAFETY: `Sel` is `Copy`; `sel!(performAction:)` is a compile-time-
    // resolved selector handle that names the method declared in the
    // `declare_class!` block above. `setAction:` accepts `Option<Sel>`;
    // we pass `Some` to wire the action.
    unsafe {
        ns_item.setAction(Some(action));
    }

    // Keep-alive: stash the strong Retained handle in the per-thread
    // registry. `NSMenuItem`'s `target` is weak, so this is the SOLE owner
    // keeping the target alive for the menu's lifetime — without it the
    // click would message a freed (weak-zeroed) object. See module rustdoc.
    TARGET_REGISTRY.with(|r| r.borrow_mut().push(target));
}
