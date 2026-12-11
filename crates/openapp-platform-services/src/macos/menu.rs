//! macOS NSMenu backend — `MenuPolicy::Native` opt-in path.
//!
//! # `objc2_app_kit::NSMenu` is OPT-IN
//!
//! `MenuPolicy::Drawn` is the default (in-canvas menu rendering using
//! `Popup<MenuBar>`). `MenuPolicy::Native` is the opt-in that activates
//! real NSMenu via objc2. The `objc2_app_kit::NSMenu` symbol MUST NOT
//! link into the test binary unless `set_menu_policy(Native)` was
//! explicitly called.
//!
//! This module is referenced ONLY from
//! [`crate::menu::set_menu_bar`]'s `MenuPolicy::Native`-guarded
//! arm. Test binaries calling [`crate::set_menu_policy`] with
//! [`openapp_platform::MenuPolicy::Drawn`] (default) AND
//! never calling [`crate::set_menu_bar`] have no compile-time
//! reachability path into this module — the linker's
//! `-dead_strip` (macOS default `cargo test` profile) drops every
//! `objc2_app_kit::NSMenu` symbol the module references.
//!
//! # Scope
//!
//! The translation is complete for the `MenuItem` vocabulary:
//!
//! - top-level [`MenuDef`] → `NSMenu` root, prefixed by a SYNTHESIZED
//!   **application menu** (About / Hide / Hide Others / Show All / Quit
//!   wired to the standard AppKit responder-chain selectors) — macOS
//!   reserves the main menu's FIRST item for the app menu, so without
//!   the synthesis the caller's first submenu would land in the bold
//!   app-name slot and the app would lose ⌘Q/⌘H;
//! - [`MenuItem::Submenu`](crate::menu::MenuItem::Submenu) → child
//!   `NSMenu` recursion;
//! - [`MenuItem::Action`](crate::menu::MenuItem::Action) → `NSMenuItem`
//!   with the closure wired via
//!   `crate::macos::menu_action_helper::attach_target_action_to_nsmenuitem`
//!   AND the [`Shortcut`](openapp_platform::Shortcut) translated to a REAL
//!   AppKit key equivalent (`bare key` + modifier mask via
//!   `crate::menu_spec::key_equivalent`) so ⌘-shortcuts route natively —
//!   the DISPLAY string ("⌘P") is never passed to `setKeyEquivalent`, which
//!   would both render wrong and never route;
//! - [`MenuItem::Separator`](crate::menu::MenuItem::Separator) →
//!   `NSMenuItem::separatorItem`;
//! - [`MenuItem::Disabled`](crate::menu::MenuItem::Disabled) → disabled
//!   `NSMenuItem`.
//!
//! The `Predefined(...)` item vocabulary ships:
//! [`MenuItem::Predefined`](crate::menu::MenuItem::Predefined) translates
//! to an `NSMenuItem` here — edit roles and `Quit` attach a closure that
//! queues the role for the widget layer's drain, window roles ride AppKit
//! responder-chain selectors — alongside the synthesized app menu's
//! standard About/Hide/Quit set.
//!
//! Reactive menu updates also ship: `WidgetApp::with_menu_bar` homes a
//! root effect that touches every `enabled_when`/`checked` signal in the
//! def and re-installs the menu bar on any write, rebuilding this NSMenu
//! tree with fresh enabled/checkmark state (see
//! `openapp-widget/src/app.rs`, "Menu Tier-2").
//!
//! G108 — [`MenuItem::SubmenuDynamic`](crate::menu::MenuItem::SubmenuDynamic)
//! adds a FINER-GRAINED reactive path: a submenu whose ROWS are carried by a
//! signal. This backend subscribes one effect per such submenu (parked in the
//! `DYNAMIC_SUBMENU_EFFECTS` thread-local, disposed at the next install) and,
//! on each `set()`, rebuilds ONLY that submenu's `NSMenu` in place
//! (`removeAllItems` + re-add) — it does NOT re-install `NSApp.mainMenu`, so an
//! "Open Recent" list updating live never rebuilds the whole bar. The
//! framework-DRAWN `Menu` widget (in-canvas `MenuPolicy::Drawn`)
//! materialises the same variant's live rows itself.

#![cfg(target_os = "macos")]

use openapp_platform::PlatformError;

use crate::menu::MenuDef;

/// Install `def` as the application-global menu bar via
/// `NSApp::setMainMenu_`.
///
/// Called from [`crate::menu::set_menu_bar`]'s
/// `MenuPolicy::Native`-guarded arm. **This is the ONLY menu-BAR
/// entry point into the `objc2_app_kit::NSMenu` symbol surface from
/// `openapp-platform-services`** — keep it that way BINDING
/// (which is scoped to the menu bar; the CONTEXT-menu backend at
/// [`crate::macos::context_menu`] sits on the default right-click
/// path by design — see its module docs).
///
/// # Implementation status (native-menu buildout, 2026-07-06)
///
/// Builds the `NSMenu` tree from `def` (root + recursive submenus +
/// items + separators + disabled labels), PREFIXED by the synthesized
/// application menu (About/Hide/Hide Others/Show All/Quit on the
/// standard responder-chain selectors — see the module docs). Action
/// callbacks ARE wired (through the shared target-action helper) and
/// `Shortcut`s become real key equivalents (bare key + modifier
/// mask). Symbol presence in the `Native` binary + symbol absence
/// in the default-policy binary is the ship gate.
///
/// Re-installing (calling this again) is idempotent apart from the
/// bounded target-object accumulation documented on
/// `crate::macos::menu_action_helper`; the `WidgetApp` layer relies
/// on that to re-install on `window_created` so the menu survives
/// winit's launch-time default menu.
///
/// # Thread safety
///
/// Must be called on the AppKit main thread (the same constraint as
/// every other `NSApp.*` API). Called off the main thread, it returns
/// [`PlatformError::MenuCreation`] without touching AppKit.
///
/// # Errors
///
/// Returns the item list's validation error first. Returns
/// [`PlatformError::MenuCreation`] when called off the main thread; the
/// build does not check AppKit's return values (NSMenu init does not
/// return `nil` for valid input).
pub fn set_app_global_menu(def: &MenuDef) -> Result<(), PlatformError> {
    crate::menu_spec::validate_menu(&def.items)?;
    // The full NSMenu wiring lives in a separate function so this
    // module's top level only references `set_app_global_menu` —
    // keeping the public-surface signature clean. SAFETY contract
    // (main-thread invocation) is enforced inside `build_and_install`
    // via `MainThreadMarker::new()`'s `Option` return shape.
    inner::build_and_install(def)
}

// Card `w7-20` — the ONE `Shortcut` → AppKit key-equivalent translation is `crate::menu_spec::key_equivalent` (portable, returning a
// `KeyMask`), realized by `crate::macos::menu_realize::modifier_flags`.

/// `objc2_app_kit::NSMenu` glue. Kept in a sub-module so its symbol
/// references are NOT pulled in by name-only access to the parent
/// `set_app_global_menu` (the parent's reachable surface is one
/// function; the actual NSMenu type references hide behind it).
mod inner {
    use openapp_platform::PlatformError;

    use crate::macos::menu_realize::{DynamicRows, Realizer};
    use crate::menu::MenuDef;
    use crate::menu_spec::app_menu_entry_spec;

    thread_local! {
        /// G108 — live per-[`MenuItem::SubmenuDynamic`](crate::menu::MenuItem::SubmenuDynamic)
        /// rebuild effects for the CURRENTLY installed menu tree. Each effect
        /// subscribes one dynamic submenu's row-source signal and rebuilds
        /// ONLY that submenu's `NSMenu` in place on change (never
        /// `NSApp.mainMenu`).
        ///
        /// Cleared — disposing the old effects — at the start of every
        /// [`build_and_install`], so the live effect set is bounded to a
        /// single generation of the installed bar and a replaced menu never
        /// leaves a stale rebuilder firing against a detached `NSMenu`.
        static DYNAMIC_SUBMENU_EFFECTS: std::cell::RefCell<Vec<openapp_signals::EffectHandle>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    /// Build an `NSMenu` tree from `def` — with the synthesized
    /// application menu in the reserved first slot — and install it as
    /// `NSApp::setMainMenu_(...)`. Every row realizes through the ONE
    /// translation + realizer.
    #[cfg_attr(debug_assertions, inline(never))]
    pub(super) fn build_and_install(def: &MenuDef) -> Result<(), PlatformError> {
        use objc2_app_kit::NSApplication;
        use objc2_foundation::{MainThreadMarker, NSProcessInfo};

        let mtm = MainThreadMarker::new().ok_or_else(|| PlatformError::MenuCreation {
            message: "set_app_global_menu must run on the AppKit main thread".to_string(),
        })?;

        // G108 — drop the previous generation's dynamic-submenu rebuild
        // effects (disposing them, so they stop firing against the NSMenu
        // tree we are about to replace) BEFORE building the fresh tree, which
        // re-registers the current generation's effects.
        DYNAMIC_SUBMENU_EFFECTS.with(|v| v.borrow_mut().clear());

        let own = |handle| DYNAMIC_SUBMENU_EFFECTS.with(|v| v.borrow_mut().push(handle));
        let realizer = Realizer {
            mtm,
            dynamic: DynamicRows::Effects(&own),
        };
        // The root main menu: macOS reserves item 0 for the application menu
        // (the bold app-name menu: About / Hide / Hide Others / Show All /
        // Quit — `menu_spec::app_menu_specs`). Synthesize it, then append the
        // caller's top-level rows after it. The displayed app name comes from
        // `NSProcessInfo.processName` (the binary name for un-bundled
        // `cargo run` binaries, the bundle's display name for `.app` bundles).
        let app_name = NSProcessInfo::processInfo().processName().to_string();
        let root = realizer.menu(&MenuDef::new(def.label.clone(), Vec::new()));
        root.addItem(&realizer.item(&app_menu_entry_spec(&app_name)));
        realizer.fill(&root, &def.items);

        let app = NSApplication::sharedApplication(mtm);
        // `setMainMenu` is safe in objc2-app-kit 0.2 (the main-thread
        // invariant is type-system-encoded via the `NSApplication`
        // accessor's `MainThreadMarker` requirement above).
        app.setMainMenu(Some(&root));
        Ok(())
    }
}
