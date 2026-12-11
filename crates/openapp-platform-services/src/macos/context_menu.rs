//! macOS NSMenu backend for CONTEXT menus — the
//! `ContextMenuPolicy::PlatformNative` (DEFAULT) dispatch path.
//!
//! # Reachability contrasts with the menu-BAR backend
//!
//! Unlike [`crate::macos::menu`], whose `objc2_app_kit::NSMenu` surface is
//! reachable ONLY behind the opt-in `MenuPolicy::Native` (the NSMenu symbol
//! must NOT link into a default-policy test binary), THIS
//! module sits on the DEFAULT right-click path:
//! [`openapp_platform::ContextMenuPolicy::PlatformNative`] is the default, so
//! native context menus are the out-of-the-box behavior on macOS. There is no
//! symbol-absence binding to preserve here — the `crate::context_menu` policy
//! cell is decoupled from the menu-bar `MenuPolicy`, and the
//! NSMenu-absence check scopes itself to the menu-BAR entry points only.
//!
//! # The dependency-direction seam
//!
//! `openapp-widgets` / `openapp-widget` depend on `openapp-platform-services`,
//! not vice versa, so this crate CANNOT see `ContextMenuEntry` /
//! `EventCtx`. The portable door
//! [`crate::context_menu::native_context_menu`] therefore FLATTENS each row
//! into a [`NativeContextItem`] (the seam type of `crate::context_menu`) and
//! this module translates the resulting slice.
//!
//! # Scope (v1)
//!
//! Flat menu only: no separators, no submenus (`ContextMenuEntry` has
//! neither). Each item carries a label, an optional
//! [`Shortcut`](openapp_platform::Shortcut), a static `enabled` flag, and an
//! keyed row data. Building the `NSMenu` is main-thread-only (AppKit); the
//! popUp PRESENTATION (`popUpMenuPositioningItem:atLocation:inView:`) is
//! [`show_native_context_menu`] (CM-4), which translates via
//! `build_context_menu` then pops the menu against the live `NSView`.

#![cfg(target_os = "macos")]

use objc2::rc::Retained;
use objc2_app_kit::NSMenu;
use objc2_foundation::MainThreadMarker;

use crate::macos::menu_realize::{DynamicRows, Realizer};
use crate::menu_spec::{NativeAction, NativeItemSpec};

// SAFETY: every `unsafe` call site below is into objc2-app-kit's typed
// bindings for `NSMenu` / `NSMenuItem`. The contract for each method
// (mirroring the `crate::macos::menu::inner` SAFETY note) is:
//
// - The caller holds a `MainThreadMarker` (`build_context_menu`'s `mtm`
//   parameter), so every method marked `unsafe` solely because it requires
//   main-thread invocation is upheld at the call site.
// - Every NSString / NSMenuItem argument is constructed immediately above its
//   use; the pointers are non-null and point to validly-initialized
//   Objective-C objects.
// - No raw pointers cross the FFI boundary; arguments are `&NSString` /
//   `&NSMenuItem` references whose layout + lifetime match the binding's
//   contract.
//
// The methods are marked `unsafe` in objc2-app-kit 0.2 because they mutate
// AppKit-side state and the main-thread invariant is delegated to the caller;
// we satisfy that invariant via the `MainThreadMarker` chain.

use crate::context_menu::NativeContextItem;

/// A context item's row: title, the key equivalent through the ONE shared
/// translation (`crate::menu_spec::key_equivalent`, via `with_shortcut`), the
/// `enabled` flag verbatim, and the keyed row data. An item with NO
/// shortcut carries the EMPTY key and the EMPTY mask — the realizer always
/// sets the mask, so no phantom ⌘ (`NSMenuItem` defaults to Command).
///
/// Pure (no AppKit calls) — unit-tested below without a main thread.
fn context_item_spec(item: &NativeContextItem) -> NativeItemSpec {
    NativeItemSpec {
        enabled: item.enabled,
        action: NativeAction::DeferredKeyed(item.item.clone()),
        ..NativeItemSpec::row(item.label.clone()).with_shortcut(item.shortcut.as_ref())
    }
}

/// Build a flat `NSMenu` from `items` for native context-menu presentation.
///
/// Main-thread-only (the `mtm` witnesses it). The returned `Retained<NSMenu>`
/// is handed to `popUpMenuPositioningItem:atLocation:inView:` by
/// [`show_native_context_menu`] (CM-4); this function only translates. Every
/// row realizes through the ONE native menu realizer from its
/// own spec builder ([`context_item_spec`]).
pub(crate) fn build_context_menu(
    items: &[NativeContextItem],
    mtm: MainThreadMarker,
) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    // TRAP: NSMenu AUTOENABLES its items by default — an item's enabled state
    // otherwise follows whether its target/action responds, which would
    // OVERRIDE the explicit per-row `enabled`. Turn autoenabling OFF so the
    // per-item `enabled` flag is honored verbatim.
    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_context_menu_pops_up_in_a_view
    // SAFETY: see module-level SAFETY note above.
    unsafe {
        menu.setAutoenablesItems(false);
    }
    let realizer = Realizer {
        mtm,
        dynamic: DynamicRows::Snapshot,
    };
    for item in items {
        menu.addItem(&realizer.item(&context_item_spec(item)));
    }
    menu
}

/// Present a native macOS context menu at `at`, rooted at the live `NSView`
/// carried by `ns_view`, and return once AppKit's nested modal tracking loop
/// finishes (an item was chosen, or the user dismissed the menu).
///
/// # Arguments
///
/// - `ns_view: *mut std::ffi::c_void` — the opaque `NSView*` the widget layer
///   obtained from
///   [`WindowHandle::ns_view_ptr`](openapp_platform::WindowHandle::ns_view_ptr)
///   and forwarded across the AccessKit boundary. `ns_view_ptr()` yields `None`
///   in headless / pre-create / post-close, which the chokepoint flattens to a
///   null pointer — this fn rejects a null view (see the null-view guard below).
/// - `at: openapp_geo::Point` — the LOGICAL, view-local, top-left click
///   location. winit's `WinitView` is FLIPPED (`isFlipped() == true`,
///   winit-0.30.13 `platform_impl/macos/view.rs:159`), so top-left logical
///   coordinates pass STRAIGHT THROUGH to `popUpMenuPositioningItem`'s location
///   with NO y-flip — AppKit interprets the location in the flipped view's own
///   top-left-origin space.
/// - `items: &[NativeContextItem]` — the flattened context-menu items (CM-2's
///   seam type), translated to an `NSMenu` by `build_context_menu`.
///
/// # Errors
///
/// Returns [`PlatformError::MenuCreation`](openapp_platform::PlatformError::MenuCreation)
/// — the closest error variant — when:
///
/// - called OFF the AppKit main thread (the `MainThreadMarker::new()` gate
///   fails), mirroring [`menu::inner::build_and_install`](crate::macos::menu)
///   (`macos/menu.rs:155`); or
/// - `ns_view` is null (headless / pre-create / post-close). The pointer is
///   `is_null()`-checked BEFORE any dereference, so a null view can never be
///   dereferenced (no UB).
///
/// # Re-entrancy
///
/// `popUpMenuPositioningItem:atLocation:inView:` spins AppKit's NESTED modal
/// tracking loop until the menu closes. Under the typed selection queue's
/// contract, the caller supplies enqueue-only closures that touch no `Runtime`
/// state directly.
pub fn show_native_context_menu(
    ns_view: *mut std::ffi::c_void,
    at: openapp_geo::Point,
    items: &[NativeContextItem],
) -> Result<(), openapp_platform::PlatformError> {
    use objc2_app_kit::NSView;
    use objc2_foundation::NSPoint;
    use openapp_platform::PlatformError;

    // Main-thread gate: every NSMenu / NSView method below is AppKit
    // main-thread-only, so bail with an Err OFF the main thread rather than
    // reaching AppKit on the wrong thread. Mirrors build_and_install
    // (macos/menu.rs:155). This gate is what makes the off-main unit test
    // (`off_main_thread_returns_err_never_crashes`) return Err — it fires
    // BEFORE the view pointer is ever inspected or dereferenced.
    crate::menu_spec::validate_context_menu(items)?;
    let mtm = MainThreadMarker::new().ok_or_else(|| PlatformError::MenuCreation {
        message: "show_native_context_menu must run on the AppKit main thread".to_string(),
    })?;

    // Null-view guard: WindowHandle::ns_view_ptr() yields None in headless /
    // pre-create / post-close, which the chokepoint flattens to a null pointer.
    // Reject it with an Err rather than dereferencing it (no UB).
    if ns_view.is_null() {
        return Err(PlatformError::MenuCreation {
            message: "show_native_context_menu got a null NSView pointer (headless / \
                      pre-create / post-close window)"
                .to_string(),
        });
    }

    let menu = build_context_menu(items, mtm);

    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_context_menu_pops_up_in_a_view
    // SAFETY: `ns_view` is a non-null (guarded above) `NSView*` obtained from
    // `WindowHandle::ns_view_ptr()` (winit's live AppKit view), valid for the
    // duration of this synchronous call — `popUpMenuPositioningItem` runs its
    // nested loop before we return, so the view cannot be torn down under us.
    // Reborrowing as `&NSView` matches the binding's `Option<&NSView>` arg.
    let view: &NSView = unsafe { &*(ns_view as *const NSView) };

    // COORDINATE CONTRACT: winit's `WinitView` is FLIPPED (`isFlipped() == true`,
    // winit-0.30.13 `platform_impl/macos/view.rs:159`), so the LOGICAL top-left
    // view-local point passes straight through — no y-flip — into
    // `popUpMenuPositioningItem`'s location (AppKit reads it in the flipped
    // view's own top-left-origin space).
    let location = NSPoint::new(f64::from(at.x), f64::from(at.y));

    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_context_menu_pops_up_in_a_view
    // SAFETY: see module-level SAFETY note. `mtm` witnesses the main thread;
    // `menu` and `view` are validly-initialized Objective-C objects; passing
    // `None` for the positioning item pops the menu at `location` with its top
    // item under the cursor.
    unsafe {
        menu.popUpMenuPositioningItem_atLocation_inView(None, location, Some(view));
    }

    Ok(())
}

#[cfg(test)]
mod tests {

    use openapp_platform::{Key, Modifiers, Shortcut};

    use super::{context_item_spec, show_native_context_menu, NativeContextItem};
    use crate::menu_spec::KeyMask;

    fn item(label: &str, shortcut: Option<Shortcut>) -> NativeContextItem {
        NativeContextItem {
            label: label.to_string(),
            shortcut: shortcut.clone(),
            enabled: true,
            item: crate::menu::MenuItem::item(
                label.to_string(),
                shortcut,
                "test.native",
                openapp_signals::Event::new(),
            ),
        }
    }

    /// An item with NO shortcut resolves to the EMPTY key string AND the EMPTY
    /// modifier mask — NOT the `NSMenuItem` default Command mask. This pins the
    /// no-phantom-⌘ guarantee the realizer relies on (it always sets the mask
    /// explicitly).
    #[test]
    fn no_shortcut_resolves_to_empty_key_and_empty_mask() {
        let spec = context_item_spec(&item("Copy", None));
        let (key, mask) = (spec.key, spec.mask);
        assert_eq!(key, "");
        assert_eq!(
            mask,
            KeyMask::default(),
            "a no-shortcut item must carry an EMPTY mask so build_context_menu \
             overrides NSMenuItem's Command default — not inherit a phantom ⌘"
        );
    }

    /// An item WITH a shortcut delegates to the shared translation
    /// (`menu_spec::key_equivalent`): Cmd+C → lowercase bare key "c" + the
    /// Command mask.
    #[test]
    fn shortcut_delegates_to_shared_key_equivalent_for() {
        let spec = context_item_spec(&item(
            "Copy",
            Some(Shortcut::new(
                Modifiers::CMD,
                Key::Character("C".to_string()),
            )),
        ));
        assert_eq!(spec.key, "c");
        assert_eq!(
            spec.mask,
            KeyMask {
                command: true,
                ..KeyMask::default()
            }
        );
    }

    /// The ONE runtime-observable slice of the presenter: called OFF the AppKit
    /// main thread it must return `Err` (the `MainThreadMarker::new()` gate
    /// fails) and NEVER crash — it must NOT reach AppKit, and it must NOT
    /// dereference the view pointer (the main-thread gate fires FIRST, before
    /// the null-view guard or any FFI). libtest runs each `#[test]` on a fresh
    /// worker thread — never the process main thread — so this body exercises
    /// the off-main arm directly.
    ///
    /// A null view pointer is passed deliberately: if the gate ever regressed to
    /// fire AFTER the view inspection, dereferencing null would crash — so a
    /// clean `Err` here proves the gate is genuinely first.
    #[test]
    fn off_main_thread_returns_err_never_crashes() {
        let items = [item("Copy", None)];
        let result = show_native_context_menu(
            std::ptr::null_mut(),
            openapp_geo::Point::new(10.0, 20.0),
            &items,
        );
        assert!(
            result.is_err(),
            "show_native_context_menu OFF the main thread must return Err via the \
             MainThreadMarker::new() gate (never reach AppKit, never crash)"
        );
    }
}
