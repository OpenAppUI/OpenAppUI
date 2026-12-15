//! Per-window native menu bars with enqueue-only synchronous HWND subclassing.
use super::hmenu::{error, OwnedMenu};
use crate::menu::MenuDef;
use openapp_platform::{PlatformError, WindowHandle, WindowId};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
const SUBCLASS_ID: usize = 0x4f41504d;
struct State {
    window: WindowId,
    hwnd: HWND,
    live: Cell<bool>,
    tracking: Cell<bool>,
    updating: Cell<bool>,
    next_id: Cell<u32>,
    menu: RefCell<Option<OwnedMenu>>,
    pending_def: RefCell<Option<MenuDef>>,
    effect: RefCell<Option<openapp_signals::EffectHandle>>,
}
thread_local! {
    static WINDOWS: RefCell<HashMap<WindowId, Rc<State>>> = RefCell::new(HashMap::new());
    static PENDING: RefCell<VecDeque<(Weak<State>, u16)>> = const { RefCell::new(VecDeque::new()) };
    static PUMPING: Cell<bool> = const { Cell::new(false) };
    static DELIVERED_EPOCH: Cell<Option<u64>> = const { Cell::new(None) };
}
#[cfg_attr(debug_assertions, inline(never))]
fn state(id: WindowId) -> Option<Rc<State>> {
    WINDOWS.with(|w| w.borrow().get(&id).cloned())
}
#[cfg_attr(debug_assertions, inline(never))]
fn for_hwnd(hwnd: HWND) -> Option<Rc<State>> {
    WINDOWS.with(|w| w.borrow().values().find(|s| s.hwnd == hwnd).cloned())
}
impl State {
    fn update(&self, def: &MenuDef) -> Result<(), PlatformError> {
        if !self.live.get() {
            return Err(error("native menu window closed"));
        }
        if self.tracking.get() || self.updating.get() {
            *self.pending_def.borrow_mut() = Some(def.clone());
            return Ok(());
        }
        self.updating.set(true);
        struct Updating<'a>(&'a Cell<bool>);
        impl Drop for Updating<'_> {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }
        let _updating = Updating(&self.updating);
        let mut next = self.next_id.get();
        let menu = OwnedMenu::build(def, true, &mut next)?;
        // SAFETY: same-thread live HWND and fresh tree. SetMenu transfers attachment but does not destroy a replaced tree.
        unsafe { SetMenu(self.hwnd, menu.handle) }.map_err(error)?;
        self.next_id.set(next);
        let previous = self.menu.replace(Some(menu));
        drop(previous);
        // SAFETY: redraw the owned live window's nonclient menu strip.
        unsafe { DrawMenuBar(self.hwnd) }.map_err(error)
    }
    fn detach(&self, destroyed: bool) {
        if !self.live.replace(false) {
            return;
        }
        self.effect.borrow_mut().take();
        self.pending_def.borrow_mut().take();
        let mut menu = self.menu.borrow_mut().take();
        if destroyed {
            // Windows owns and destroys an attached menu with its window.
            if let Some(menu) = menu.as_mut() {
                menu.handle.take();
            }
        } else {
            // SAFETY: detach before destroying our tree; no other thread/window owns it.
            if unsafe { SetMenu(self.hwnd, None) }.is_err() {
                // If detachment failed, leave ownership to Windows instead of destroying an attached handle.
                if let Some(menu) = menu.as_mut() {
                    menu.handle.take();
                }
            }
            // SAFETY: `self.hwnd` is the live window this menu bar belongs to, on its owner thread;
            // `DrawMenuBar` only repaints that window's menu bar.
            let _ = unsafe { DrawMenuBar(self.hwnd) };
        }
        // SAFETY: removes only our exact callback/cookie on the same owner thread.
        unsafe {
            let _ = RemoveWindowSubclass(self.hwnd, Some(subclass), SUBCLASS_ID);
        }
        drop(menu);
    }
}
#[cfg_attr(debug_assertions, inline(never))]
fn closed(id: WindowId) {
    let removed = WINDOWS.with(|w| w.borrow_mut().remove(&id));
    if let Some(s) = removed {
        s.detach(false);
    }
}
/// Bind the live framework window before installing its native menu. Headless handles are harmless.
#[cfg_attr(debug_assertions, inline(never))]
pub fn register_menu_window(handle: &WindowHandle) -> Result<(), PlatformError> {
    let Some(hwnd) = handle.hwnd().map(|h| HWND(h as *mut _)) else {
        return Ok(());
    };
    // SAFETY: only query the framework-owned HWND; subclassing must occur on its owner thread.
    if unsafe { GetWindowThreadProcessId(hwnd, None) != GetCurrentThreadId() } {
        return Err(error("native menu requires the window owner thread"));
    }
    if let Some(existing) = state(handle.id()) {
        if existing.hwnd == hwnd && existing.live.get() {
            return Ok(());
        }
        closed(handle.id());
    }
    let s = Rc::new(State {
        window: handle.id(),
        hwnd,
        live: Cell::new(true),
        tracking: Cell::new(false),
        updating: Cell::new(false),
        next_id: Cell::new(1),
        menu: RefCell::new(None),
        pending_def: RefCell::new(None),
        effect: RefCell::new(None),
    });
    // SAFETY: same-thread framework-owned HWND; callback stores no raw Rust pointer and coexists with winit/AccessKit subclasses.
    if !unsafe { SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, 0) }.as_bool() {
        return Err(error(windows::core::Error::from_thread()));
    }
    WINDOWS.with(|w| w.borrow_mut().insert(handle.id(), s));
    openapp_platform::__private::register_window_close_hook(closed);
    Ok(())
}
/// Whether this window owns an installed native bar (suppresses only its drawn fallback).
pub fn is_active(window: WindowId) -> bool {
    state(window).is_some_and(|s| s.live.get() && s.menu.borrow().is_some())
}
pub(crate) fn install(window: WindowId, def: &MenuDef) -> Result<bool, PlatformError> {
    let Some(s) = state(window) else {
        return Ok(false);
    };
    s.update(def)?;
    let weak = Rc::downgrade(&s);
    *s.effect.borrow_mut() = Some(crate::menu::follow_menu(def.clone(), move |def| {
        if let Some(s) = weak.upgrade() {
            if let Err(e) = s.update(def) {
                log::warn!("native menu update failed: {e}");
            }
        }
    }));
    Ok(true)
}
/// Remove native ownership and cancel queued selections for a closed or replaced window menu.
pub fn clear_window_menu(window: WindowId) {
    closed(window);
}

#[cfg_attr(debug_assertions, inline(never))]
unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(s) = for_hwnd(hwnd) else {
            return false;
        };
        match message {
            WM_COMMAND if lparam.0 == 0 && (wparam.0 >> 16) == 0 => {
                let id = wparam.0 as u16;
                if s.menu
                    .borrow()
                    .as_ref()
                    .is_some_and(|m| m.commands.contains_key(&id))
                {
                    PENDING.with(|q| {
                        let mut q = q.borrow_mut();
                        if q.len() < 128 {
                            q.push_back((Rc::downgrade(&s), id));
                        } else {
                            log::warn!("native menu selection queue full");
                        }
                    });
                    openapp_platform::wake_event_loop();
                    return true;
                }
            }
            WM_ENTERMENULOOP => s.tracking.set(true),
            WM_EXITMENULOOP => {
                s.tracking.set(false);
                openapp_platform::wake_event_loop();
            }
            WM_INITMENUPOPUP => {
                if let Some(menu) = s.menu.borrow().as_ref() {
                    menu.refresh_flags();
                }
            }
            WM_NCDESTROY => {
                s.detach(true);
                WINDOWS.with(|w| w.borrow_mut().remove(&s.window));
            }
            _ => {}
        }
        false
    }))
    .unwrap_or_else(|_| {
        log::error!("native menu subclass failed");
        false
    });
    if handled {
        LRESULT(0)
    } else {
        // SAFETY: always forward unhandled messages through the existing subclass chain.
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }
}
/// Run at most one queued selection per callback-free completed flush, outside native tracking and widget dispatch.
#[cfg_attr(debug_assertions, inline(never))]
pub fn pump_pending_menu_actions() {
    let Some(epoch) = openapp_signals::SignalRuntime::completed_flush_epoch() else {
        return;
    };
    if PUMPING.with(|p| p.replace(true)) {
        return;
    }
    struct Reset;
    impl Drop for Reset {
        #[cfg_attr(debug_assertions, inline(never))]
        fn drop(&mut self) {
            PUMPING.with(|p| p.set(false));
        }
    }
    let _reset = Reset;
    if DELIVERED_EPOCH.with(|e| e.get() != Some(epoch)) {
        let front = PENDING.with(|q| q.borrow().front().cloned());
        if let Some((weak, id)) = front {
            if weak.upgrade().is_none_or(|s| !s.tracking.get()) {
                PENDING.with(|q| q.borrow_mut().pop_front());
                if let Some(s) = weak.upgrade().filter(|s| s.live.get()) {
                    let item = s
                        .menu
                        .borrow()
                        .as_ref()
                        .and_then(|m| m.commands.get(&id).cloned());
                    if let Some(item) = item {
                        DELIVERED_EPOCH.with(|e| e.set(Some(epoch)));
                        super::hmenu::dispatch(item, Some(s.window));
                    }
                }
            }
        }
    }
    let windows: Vec<_> = WINDOWS.with(|w| w.borrow().values().cloned().collect());
    for s in windows {
        if s.live.get() && !s.tracking.get() {
            let pending = s.pending_def.borrow_mut().take();
            if let Some(def) = pending {
                if let Err(e) = s.update(&def) {
                    log::warn!("native menu deferred update failed: {e}");
                }
            }
        }
    }
    if PENDING.with(|q| !q.borrow().is_empty()) {
        openapp_platform::wake_event_loop();
    }
}
