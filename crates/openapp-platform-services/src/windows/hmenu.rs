//! Owned Win32 realization of the one shared bounded menu plan.
use crate::hmenu_plan::Row;
use crate::menu::{MenuDef, MenuItem, MenuRole};
use openapp_geo::Platform;
use openapp_platform::PlatformError;
use std::collections::HashMap;
use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::*;

pub(crate) fn error(error: impl std::fmt::Display) -> PlatformError {
    PlatformError::MenuCreation {
        message: error.to_string(),
    }
}
pub(crate) struct OwnedMenu {
    pub(crate) handle: Option<HMENU>,
    pub(crate) commands: HashMap<u16, MenuItem>,
    rows: Vec<(HMENU, u32, MenuItem)>,
}
impl Drop for OwnedMenu {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            // SAFETY: only unattached menus retain ownership here; DestroyMenu recursively owns children.
            let _ = unsafe { DestroyMenu(handle) };
        }
    }
}
impl OwnedMenu {
    pub(crate) fn build(
        def: &MenuDef,
        bar: bool,
        next_id: &mut u32,
    ) -> Result<Self, PlatformError> {
        let plan = crate::hmenu_plan::plan(def, Platform::Windows)?;
        Self::from_plan(plan, bar, next_id)
    }
    pub(crate) fn build_context(
        items: &[crate::NativeContextItem],
        next_id: &mut u32,
    ) -> Result<Self, PlatformError> {
        let plan = crate::hmenu_plan::context_plan(items, Platform::Windows)?;
        Self::from_plan(plan, false, next_id)
    }
    fn from_plan(plan: Vec<Row>, bar: bool, next_id: &mut u32) -> Result<Self, PlatformError> {
        // SAFETY: creates a fresh caller-owned empty menu.
        let handle = unsafe {
            if bar {
                CreateMenu()
            } else {
                CreatePopupMenu()
            }
        }
        .map_err(error)?;
        let mut result = Self {
            handle: Some(handle),
            commands: HashMap::new(),
            rows: Vec::new(),
        };
        result.append(handle, plan, next_id)?;
        Ok(result)
    }
    fn append(
        &mut self,
        handle: HMENU,
        rows: Vec<Row>,
        next: &mut u32,
    ) -> Result<(), PlatformError> {
        for (position, row) in rows.into_iter().enumerate() {
            let mut flags = MF_STRING;
            if !row.enabled {
                flags |= MF_GRAYED;
            }
            if row.checked {
                flags |= MF_CHECKED;
            }
            let label = openapp_platform::__private::wide_null(&row.label)?;
            let identifier = if row.separator {
                flags = MF_SEPARATOR;
                0
            } else if let Some(children) = row.children {
                // SAFETY: fresh child has no owner until AppendMenu succeeds.
                let child = unsafe { CreatePopupMenu() }.map_err(error)?;
                let child_guard = OwnedMenu {
                    handle: Some(child),
                    commands: HashMap::new(),
                    rows: Vec::new(),
                };
                self.append(child, children, next)?;
                flags |= MF_POPUP;
                // SAFETY: terminated bounded text; child is live and transfers to parent only on success.
                unsafe { AppendMenuW(handle, flags, child.0 as usize, PCWSTR(label.as_ptr())) }
                    .map_err(error)?;
                let mut child_guard = child_guard;
                child_guard.handle.take();
                self.rows.push((handle, position as u32, row.item));
                continue;
            } else {
                if *next == 0 || *next > u16::MAX as u32 {
                    return Err(error("native menu command identifiers exhausted"));
                }
                let id = *next as u16;
                *next += 1;
                self.commands.insert(id, row.item.clone());
                usize::from(id)
            };
            // SAFETY: live owned menu; text remains valid for this copying call; no foreign ownership for command rows.
            unsafe { AppendMenuW(handle, flags, identifier, PCWSTR(label.as_ptr())) }
                .map_err(error)?;
            self.rows.push((handle, position as u32, row.item));
        }
        Ok(())
    }
    pub(crate) fn refresh_flags(&self) {
        for (menu, position, item) in &self.rows {
            if matches!(item, MenuItem::Separator) {
                continue;
            }
            let mut state = MFS_ENABLED;
            if !item.is_enabled() {
                state |= MFS_DISABLED;
            }
            if item.is_checked() {
                state |= MFS_CHECKED;
            }
            let info = MENUITEMINFOW {
                cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_STATE,
                fState: state,
                ..Default::default()
            };
            // SAFETY: menu/positions are recorded from the live owned tree; reads reactive state only, never flushes/calls actions.
            if let Err(e) = unsafe { SetMenuItemInfoW(*menu, *position, true, &info) } {
                log::warn!("native menu state refresh failed: {e}");
            }
        }
    }
}
pub(crate) fn dispatch(item: MenuItem, window: Option<openapp_platform::WindowId>) {
    if !item.is_enabled() {
        return;
    }
    match &item {
        MenuItem::Action { .. } | MenuItem::Command { .. } => {
            item.activate();
        }
        MenuItem::Predefined(role) => match (*role, window) {
            (MenuRole::CloseWindow, Some(id)) => {
                openapp_platform::__private::request_user_window_close(id)
            }
            (MenuRole::Minimize, Some(id)) => {
                openapp_platform::request_window_op(id, openapp_platform::WindowOp::Minimize)
            }
            (MenuRole::Zoom, Some(id)) => {
                openapp_platform::request_window_op(id, openapp_platform::WindowOp::ToggleZoom)
            }
            _ => crate::menu::dispatch_menu_role(*role),
        },
        _ => {}
    }
}
