//! **The ONE native menu realizer.**
//!
//! [`crate::menu_spec`] decides what a native row carries (pure, every OS);
//! this module turns a [`NativeItemSpec`] into an `NSMenuItem` — the crate's
//! ONLY `NSMenuItem` construction site. The menu bar (`macos::menu`), a status
//! item's / tray's menu (`status_item::macos`, `macos::tray`) and the native
//! context menu (`macos::context_menu`) all realize through
//! [`Realizer::item`] / [`Realizer::menu`].
//!
//! What differs per installed menu is HOW a dynamic submenu stays live
//! ([`DynamicRows`]) — never what a row carries.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2::sel;
use objc2_app_kit::{NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::{MainThreadMarker, NSString};

use crate::menu::{MenuDef, MenuItem};
use crate::menu_spec::{
    native_item_spec, KeyMask, NativeAction, NativeItemSpec, NativeSelector, NativeSubmenu,
};

// SAFETY: every `unsafe` call below is into objc2-app-kit's typed bindings for
// `NSMenu` / `NSMenuItem` (`setTitle:`, `setKeyEquivalent:`, `setEnabled:`,
// `setState:`, `setAction:`, `setSubmenu:`, `removeAllItems`). Each is
// `unsafe` solely because it mutates AppKit state and requires the main
// thread; the `MainThreadMarker` every `Realizer` carries upholds that. All
// arguments are `&NSString` / `Option<&NSMenu>` references built immediately
// above their use — non-null, validly initialised, no raw pointers.

/// How a realized tree keeps its dynamic submenus live.
#[derive(Clone, Copy)]
pub(crate) enum DynamicRows<'a> {
    /// One rebuild effect per dynamic submenu, rebuilding ONLY that submenu's
    /// `NSMenu` in place on a `set()`; each handle goes to the owner (the
    /// menu bar's installed generation).
    Effects(&'a dyn Fn(openapp_signals::EffectHandle)),
    /// Materialise the current rows once: the owner follows the rows itself
    /// (a tray's installed item re-applies its whole menu),
    /// or this is a dynamic submenu's own rebuild (one reactive level).
    Snapshot,
}

/// Realizes specs into AppKit objects on the main thread.
#[derive(Clone, Copy)]
pub(crate) struct Realizer<'a> {
    pub(crate) mtm: MainThreadMarker,
    pub(crate) dynamic: DynamicRows<'a>,
}

impl Realizer<'_> {
    /// `def` as an `NSMenu`: its title, then every row through the one
    /// translation and [`Self::item`].
    pub(crate) fn menu(&self, def: &MenuDef) -> Retained<NSMenu> {
        let menu = NSMenu::new(self.mtm);
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::p4_8_fix2_appglobal_actually_installs_nsapp_mainmenu
        // SAFETY: see the module-level SAFETY note.
        unsafe {
            menu.setTitle(&NSString::from_str(&def.label.get()));
        }
        self.fill(&menu, &def.items);
        menu
    }

    /// Append `items` to `menu`, each through the one translation.
    pub(crate) fn fill(&self, menu: &NSMenu, items: &[MenuItem]) {
        if let Err(error) = crate::menu_spec::validate_menu(items) {
            log::warn!("macOS menu: {error}");
            return;
        }
        for item in items {
            menu.addItem(&self.item(&native_item_spec(item)));
        }
    }

    /// **The one realization** of a native row — the crate's only
    /// `NSMenuItem` construction.
    pub(crate) fn item(&self, spec: &NativeItemSpec) -> Retained<NSMenuItem> {
        if spec.separator {
            return NSMenuItem::separatorItem(self.mtm);
        }
        let ns_item = NSMenuItem::new(self.mtm);
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::p4_8_fix2_appglobal_actually_installs_nsapp_mainmenu
        // SAFETY: see the module-level SAFETY note.
        unsafe {
            ns_item.setTitle(&NSString::from_str(&crate::menu_spec::native_label(
                &spec.title,
                None,
            )));
            ns_item.setKeyEquivalent(&NSString::from_str(&spec.key));
            ns_item.setEnabled(spec.enabled);
            ns_item.setState(if spec.checked {
                objc2_app_kit::NSControlStateValueOn
            } else {
                objc2_app_kit::NSControlStateValueOff
            });
        }
        // Always set the mask explicitly: NSMenuItem DEFAULTS to Command, so an
        // unset mask would silently turn a plain / absent shortcut into ⌘.
        ns_item.setKeyEquivalentModifierMask(modifier_flags(spec.mask));
        match &spec.action {
            NativeAction::None => {}
            // P4.8-fix2 (CRITICAL.md § 4 Defect A): the closure is wired
            // through the shared target-action helper — a dropped closure is a
            // click-inert row.
            NativeAction::Keyed(item) => {
                let item = item.clone();
                attach(
                    &ns_item,
                    Rc::new(move || {
                        item.activate();
                    }),
                );
            }
            NativeAction::DeferredKeyed(item) => {
                let window = crate::commands::current_action_window();
                let item = item.clone();
                attach(
                    &ns_item,
                    Rc::new(move || {
                        crate::context_menu::queue_native_context_item(item.clone(), window)
                    }),
                );
            }
            NativeAction::RunCommand(id) => {
                let id = id.clone();
                attach(
                    &ns_item,
                    Rc::new(move || {
                        let _ = crate::commands::run_action(&id);
                    }),
                );
            }
            // Edit roles and `Quit` QUEUE the role for the widget layer's
            // drain (`dispatch_menu_role`); the item claims the role's key
            // equivalent, so a menu click and the physical keystroke are
            // indistinguishable downstream. `Quit` resolves to the graceful
            // `request_quit()` — never AppKit's `terminate:` (CLASS E / G98).
            NativeAction::Role(role) => {
                let role = *role;
                attach(
                    &ns_item,
                    Rc::new(move || crate::menu::dispatch_menu_role(role)),
                );
            }
            // A stock responder-chain selector with a nil target (the key
            // window / NSApplication resolves it), as every AppKit template.
            NativeAction::Selector(selector) => {
                let action = match selector {
                    NativeSelector::OrderFrontStandardAboutPanel => {
                        sel!(orderFrontStandardAboutPanel:)
                    }
                    NativeSelector::Hide => sel!(hide:),
                    NativeSelector::HideOtherApplications => sel!(hideOtherApplications:),
                    NativeSelector::UnhideAllApplications => sel!(unhideAllApplications:),
                    NativeSelector::PerformClose => sel!(performClose:),
                    NativeSelector::PerformMiniaturize => sel!(performMiniaturize:),
                    NativeSelector::PerformZoom => sel!(performZoom:),
                };
                // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::p4_8_fix2_appglobal_actually_installs_nsapp_mainmenu
                // SAFETY: see the module-level SAFETY note.
                unsafe {
                    ns_item.setAction(Some(action));
                }
            }
        }
        if let Some(submenu) = &spec.submenu {
            let sub = match submenu {
                NativeSubmenu::Static(def) => self.menu(def),
                NativeSubmenu::Rows(rows) => {
                    let menu = NSMenu::new(self.mtm);
                    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::p4_8_fix2_appglobal_actually_installs_nsapp_mainmenu
                    // SAFETY: see the module-level SAFETY note.
                    unsafe {
                        menu.setTitle(&NSString::from_str(&crate::menu_spec::native_label(
                            &spec.title,
                            None,
                        )));
                    }
                    for row in rows {
                        menu.addItem(&self.item(row));
                    }
                    menu
                }
                NativeSubmenu::Dynamic(item) => self.dynamic_submenu(&spec.title, item),
            };
            ns_item.setSubmenu(Some(&sub));
        }
        ns_item
    }

    /// A dynamic submenu's `NSMenu`, live per [`DynamicRows`].
    fn dynamic_submenu(&self, title: &str, item: &MenuItem) -> Retained<NSMenu> {
        let sub = NSMenu::new(self.mtm);
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::native_submenu_item_count_follows_a_set
        // SAFETY: see the module-level SAFETY note.
        unsafe {
            sub.setTitle(&NSString::from_str(title));
        }
        // A dynamic submenu's own rows realize as snapshots (one reactive level).
        let rows_realizer = Realizer {
            dynamic: DynamicRows::Snapshot,
            ..*self
        };
        match self.dynamic {
            DynamicRows::Effects(own) => {
                // G108 — subscribe EXACTLY ONE effect to the row source: it runs
                // once now (populating the submenu) and once per later `set()`,
                // rebuilding ONLY this submenu in place. A row dropped from the
                // signal drops its NSMenuItem and with it the key equivalent, so
                // no stale accelerator survives. G108-W: the rows are read
                // through the ONE shared reader `submenu_dynamic_items`.
                let item = item.clone();
                let sub_for_effect = sub.clone();
                own(openapp_signals::guarded_root_effect(move || {
                    let rows = item
                        .submenu_dynamic_items()
                        .expect("a NativeSubmenu::Dynamic carries a SubmenuDynamic item");
                    if let Err(error) = crate::menu_spec::validate_menu(&rows) {
                        log::warn!("macOS menu update: {error}");
                        return;
                    }
                    let mtm = MainThreadMarker::new()
                        .expect("dynamic submenu rebuild must run on the AppKit main thread");
                    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::native_submenu_item_count_follows_a_set
                    // SAFETY: see the module-level SAFETY note.
                    unsafe {
                        sub_for_effect.removeAllItems();
                    }
                    Realizer {
                        mtm,
                        dynamic: DynamicRows::Snapshot,
                    }
                    .fill(&sub_for_effect, &rows);
                }));
            }
            DynamicRows::Snapshot => {
                let rows = item.submenu_dynamic_snapshot().unwrap_or_default();
                rows_realizer.fill(&sub, &rows);
            }
        }
        sub
    }
}

fn attach(ns_item: &NSMenuItem, invoke: Rc<dyn Fn()>) {
    crate::macos::menu_action_helper::attach_target_action_to_nsmenuitem(ns_item, invoke);
}

/// The portable [`KeyMask`] as AppKit's modifier flags.
pub(crate) fn modifier_flags(mask: KeyMask) -> NSEventModifierFlags {
    let mut flags = NSEventModifierFlags::empty();
    for (on, flag) in [
        (
            mask.command,
            NSEventModifierFlags::NSEventModifierFlagCommand,
        ),
        (mask.shift, NSEventModifierFlags::NSEventModifierFlagShift),
        (mask.option, NSEventModifierFlags::NSEventModifierFlagOption),
        (
            mask.control,
            NSEventModifierFlags::NSEventModifierFlagControl,
        ),
    ] {
        if on {
            flags |= flag;
        }
    }
    flags
}

#[cfg(test)]
mod tests {
    use objc2_app_kit::NSEventModifierFlags;

    use super::modifier_flags;
    use crate::menu_spec::KeyMask;

    #[test]
    fn every_key_mask_bit_maps_to_its_appkit_flag() {
        assert_eq!(
            modifier_flags(KeyMask::default()),
            NSEventModifierFlags::empty()
        );
        let all = KeyMask {
            command: true,
            shift: true,
            option: true,
            control: true,
        };
        assert_eq!(
            modifier_flags(all),
            NSEventModifierFlags::NSEventModifierFlagCommand
                | NSEventModifierFlags::NSEventModifierFlagShift
                | NSEventModifierFlags::NSEventModifierFlagOption
                | NSEventModifierFlags::NSEventModifierFlagControl
        );
    }
}
