//! Native Shell tray entries with owner-thread queued click/restart processing.
use super::tray_icon::{self, OwnedIcon};
use crate::{
    MenuDef, ServiceBackendKind, TrayButton, TrayClick, TrayClickKind, TrayConfig, TrayHandle,
    TrayIcon, TrayService,
};
use openapp_platform::{windows::message_window::MessageWindow, PlatformError};
use openapp_signals::{EventSubscription, Signal, SignalRuntime, SignalScope};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, HICON};

fn failure(reason: impl std::fmt::Display) -> PlatformError {
    log::warn!("Windows tray: {reason}");
    PlatformError::Unsupported {
        capability: "tray",
        backend: "windows-notifyicon",
    }
}
thread_local! {
    static NEXT_UID: Cell<u32> = const { Cell::new(1) };
    static ENTRIES: RefCell<Vec<Weak<WindowsTrayInner>>> = const { RefCell::new(Vec::new()) };
    static PUMPING: Cell<bool> = const { Cell::new(false) };
}
/// Windows tray factory whose construction does not install an icon.
///
/// [`TrayService::install`] acquires an owner-thread message window and returns
/// a [`TrayHandle`] that retains the native entry and its subscriptions. Keep the
/// handle alive for the lifetime of the tray icon.
pub struct WindowsTrayService {
    _owner: std::marker::PhantomData<Rc<()>>,
}
impl WindowsTrayService {
    /// Construct the owner-thread service without installing any icon.
    pub fn new() -> Self {
        Self {
            _owner: std::marker::PhantomData,
        }
    }
}
impl Default for WindowsTrayService {
    fn default() -> Self {
        Self::new()
    }
}
pub(crate) struct WindowsTrayInner {
    window: Rc<MessageWindow>,
    uid: u32,
    active: Cell<bool>,
    version4: Cell<bool>,
    icon: RefCell<Option<OwnedIcon>>,
    config: RefCell<TrayConfig>,
    click: Signal<Option<TrayClick>>,
    pending: RefCell<VecDeque<TrayClick>>,
    delivered_epoch: Cell<Option<u64>>,
    readd: Cell<bool>,
    // Native registrations belong to this entry, independently of its install caller.
    subscription_scope: SignalScope,
    clicks: RefCell<Option<EventSubscription>>,
    restarts: RefCell<Option<EventSubscription>>,
}
impl WindowsTrayInner {
    pub(crate) fn notification_key(&self) -> (isize, u32) {
        (self.window.hwnd(), self.uid)
    }
    pub(crate) fn is_live(&self) -> bool {
        self.active.get()
    }
    pub(crate) fn balloon(
        &self,
        title: [u16; 64],
        body: [u16; 256],
        silent: bool,
    ) -> Result<(), PlatformError> {
        if !self.active.get() {
            return Err(failure("notification tray removed"));
        }
        let mut data = self.identity();
        data.uFlags = NIF_INFO;
        data.szInfoTitle = title;
        data.szInfo = body;
        data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
        if silent {
            data.dwInfoFlags |= NIIF_NOSOUND;
        }
        // SAFETY: update only the exact owned live entry; bounded terminated buffers are copied by the Shell.
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool() {
            Ok(())
        } else {
            Err(failure("Shell rejected notification balloon update"))
        }
    }
    fn identity(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: HWND(self.window.hwnd() as *mut _),
            uID: self.uid,
            ..Default::default()
        }
    }
    fn data(&self, config: &TrayConfig, icon: Option<HICON>) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: openapp_platform::windows::msg_decode::WM_OPENAPP_TRAY,
            hIcon: icon.unwrap_or_default(),
            szTip: crate::tray_decode::fill_wide(config.tooltip.as_deref().unwrap_or("")),
            ..self.identity()
        }
    }
    fn add(&self) -> Result<(), PlatformError> {
        let data = self.data(
            &self.config.borrow(),
            self.icon.borrow().as_ref().map(|i| i.0),
        );
        // SAFETY: owned live HWND/UID and valid icon/text; the Shell copies these call arguments.
        if !unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
            return Err(failure("Shell rejected NIM_ADD"));
        }
        let mut version = self.identity();
        version.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: same exact entry identity; SETVERSION must follow every ADD, including recovery.
        self.version4
            .set(unsafe { Shell_NotifyIconW(NIM_SETVERSION, &version) }.as_bool());
        self.active.set(true);
        if !self.version4.get() {
            log::warn!("Windows tray uses legacy Shell callbacks: version4 rejected");
        }
        Ok(())
    }
    pub(crate) fn update(&self, config: TrayConfig) -> Result<(), PlatformError> {
        if !self.active.get() {
            return Err(failure("tray handle removed"));
        }
        if let Some(menu) = &config.menu {
            crate::hmenu_plan::plan(menu, openapp_geo::Platform::Windows)?;
        }
        let icon = tray_icon::load(config.icon.as_ref())?;
        let data = self.data(&config, icon.as_ref().map(|i| i.0));
        // SAFETY: exact live entry; candidate resources remain owned until copying completes.
        if !unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool() {
            return Err(failure("Shell rejected NIM_MODIFY"));
        }
        let old_icon = self.icon.replace(icon);
        self.config.replace(config);
        drop(old_icon);
        Ok(())
    }
    pub(crate) fn set_tooltip(&self, tooltip: Option<String>) {
        if !self.active.get() {
            return;
        }
        let mut data = self.identity();
        data.uFlags = NIF_TIP | NIF_SHOWTIP;
        data.szTip = crate::tray_decode::fill_wide(tooltip.as_deref().unwrap_or(""));
        // SAFETY: exact owned icon; a tooltip-only update leaves native image and menu untouched.
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool() {
            self.config.borrow_mut().tooltip = tooltip;
        } else {
            log::warn!("Windows tray tooltip update rejected");
        }
    }
    pub(crate) fn set_icon(&self, icon: Option<TrayIcon>) -> Result<(), PlatformError> {
        if !self.active.get() {
            return Err(failure("tray handle removed"));
        }
        let candidate = tray_icon::load(icon.as_ref())?;
        let mut data = self.identity();
        data.uFlags = NIF_ICON;
        data.hIcon = candidate.as_ref().map(|i| i.0).unwrap_or_default();
        // SAFETY: candidate owned HICON survives through the copying Shell call; other fields are not selected.
        if !unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool() {
            return Err(failure("Shell rejected icon replacement"));
        }
        let old = self.icon.replace(candidate);
        self.config.borrow_mut().icon = icon;
        drop(old);
        Ok(())
    }
    pub(crate) fn set_menu(&self, menu: Option<&MenuDef>) {
        if !self.active.get() {
            return;
        }
        if let Some(menu) = menu {
            if let Err(e) = crate::hmenu_plan::plan(menu, openapp_geo::Platform::Windows) {
                log::warn!("Windows tray menu rejected: {e}");
                return;
            }
        }
        self.config.borrow_mut().menu = menu.cloned();
    }
    pub(crate) fn remove(&self) {
        if !self.active.replace(false) {
            return;
        }
        self.clicks.borrow_mut().take();
        self.restarts.borrow_mut().take();
        self.pending.borrow_mut().clear();
        let data = self.identity();
        // SAFETY: delete only our own HWND/UID, never an Explorer process or another entry.
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
        self.icon.borrow_mut().take();
    }
    fn anchor(&self) -> POINT {
        let identifier = NOTIFYICONIDENTIFIER {
            cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: HWND(self.window.hwnd() as *mut _),
            uID: self.uid,
            ..Default::default()
        };
        // SAFETY: query the exact owned tray icon; WM_CONTEXTMENU wParam is not guaranteed to contain coordinates.
        if let Ok(rect) = unsafe { Shell_NotifyIconGetRect(&identifier) } {
            return POINT {
                x: rect.left,
                y: rect.bottom,
            };
        }
        let mut point = POINT::default();
        // SAFETY: local bounded POINT output, no cursor movement.
        let _ = unsafe { GetCursorPos(&mut point) };
        point
    }
}
impl Drop for WindowsTrayInner {
    fn drop(&mut self) {
        self.remove();
    }
}
impl crate::service_sealed::Sealed for WindowsTrayService {}
impl TrayService for WindowsTrayService {
    #[cfg_attr(debug_assertions, inline(never))]
    fn install(&self, config: TrayConfig) -> Result<TrayHandle, PlatformError> {
        if let Some(menu) = &config.menu {
            crate::hmenu_plan::plan(menu, openapp_geo::Platform::Windows)?;
        }
        let icon = tray_icon::load(config.icon.as_ref())?;
        let window = openapp_platform::windows::message_window::install()?;
        let uid = NEXT_UID.with(|next| {
            let id = next.get();
            if id > u16::MAX as u32 {
                return Err(failure("16-bit tray identifiers exhausted"));
            }
            next.set(id + 1);
            Ok(id)
        })?;
        let click = Signal::new(None);
        let entry = Rc::new(WindowsTrayInner {
            window,
            uid,
            active: Cell::new(false),
            version4: Cell::new(false),
            icon: RefCell::new(icon),
            config: RefCell::new(config.clone()),
            click: click.clone(),
            pending: RefCell::new(VecDeque::new()),
            delivered_epoch: Cell::new(None),
            readd: Cell::new(false),
            subscription_scope: SignalScope::new(),
            clicks: RefCell::new(None),
            restarts: RefCell::new(None),
        });
        entry.add()?;
        entry.subscription_scope.run(|| {
            let weak = Rc::downgrade(&entry);
            *entry.clicks.borrow_mut() = Some(entry.window.tray().subscribe(move |message| {
                if let Some(entry) = weak
                    .upgrade()
                    .filter(|s| s.active.get() && s.uid == message.uid)
                {
                    if let Some(click) = crate::tray_decode::decode_windows_click(
                        message.mouse_msg,
                        entry.version4.get(),
                    ) {
                        let mut pending = entry.pending.borrow_mut();
                        if pending.len() < 64 {
                            pending.push_back(click);
                        } else {
                            log::warn!("Windows tray click queue full");
                        }
                        openapp_platform::wake_event_loop();
                    }
                }
            }));
            let weak = Rc::downgrade(&entry);
            *entry.restarts.borrow_mut() =
                Some(entry.window.taskbar_created().subscribe(move |_| {
                    if let Some(entry) = weak.upgrade().filter(|s| s.active.get()) {
                        entry.readd.set(true);
                        openapp_platform::wake_event_loop();
                    }
                }));
        });
        ENTRIES.with(|entries| entries.borrow_mut().push(Rc::downgrade(&entry)));
        let handle = TrayHandle::from_windows(click, entry);
        handle.follow_menu(config.menu.as_ref());
        Ok(handle)
    }
    fn update(&self, handle: &TrayHandle, config: TrayConfig) -> Result<(), PlatformError> {
        let entry = handle
            .windows
            .as_ref()
            .ok_or_else(|| failure("foreign tray handle"))?;
        entry.update(config.clone())?;
        handle.follow_menu(config.menu.as_ref());
        Ok(())
    }
    fn remove(&self, handle: TrayHandle) {
        // Dropping the handle runs the one removal path.
        drop(handle);
    }
    fn backend_kind(&self) -> ServiceBackendKind {
        ServiceBackendKind::WindowsTray
    }
}
/// Drain native tray events at a callback-free completed flush; popup tracking starts only here.
#[cfg_attr(debug_assertions, inline(never))]
pub fn pump_tray_events() {
    let Some(epoch) = SignalRuntime::completed_flush_epoch() else {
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
    let entries: Vec<_> = ENTRIES.with(|entries| {
        let mut entries = entries.borrow_mut();
        entries.retain(|e| e.strong_count() > 0);
        entries.iter().filter_map(Weak::upgrade).collect()
    });
    for entry in entries.into_iter().filter(|s| s.active.get()) {
        if entry.readd.replace(false) {
            if let Err(e) = entry.add() {
                log::warn!("Windows tray recovery failed: {e}");
            }
        }
        if entry.delivered_epoch.get() == Some(epoch) {
            continue;
        }
        let click = entry.pending.borrow_mut().pop_front();
        if let Some(click) = click {
            entry.delivered_epoch.set(Some(epoch));
            entry.click.set(Some(click.clone()));
            if click.button == TrayButton::Right && click.kind == TrayClickKind::Single {
                let menu = entry.config.borrow().menu.clone();
                if let Some(menu) = menu {
                    match super::context_menu::track_popup(
                        HWND(entry.window.hwnd() as *mut _),
                        entry.anchor(),
                        &menu,
                    ) {
                        Ok(Some(item)) if entry.active.get() => super::hmenu::dispatch(item, None),
                        Ok(_) => {}
                        Err(e) => log::warn!("Windows tray popup failed: {e}"),
                    }
                    let data = entry.identity();
                    // SAFETY: return focus for only the owned tray entry after tracking completes.
                    let _ = unsafe { Shell_NotifyIconW(NIM_SETFOCUS, &data) };
                }
            }
        }
        if !entry.pending.borrow().is_empty() {
            openapp_platform::wake_event_loop();
        }
    }
}
/// Native owned entry identity for kernel-backed integration witnesses; absent on mock/removed handles.
#[cfg(any(test, feature = "__test-support"))]
pub fn native_tray_identity_for_test(handle: &TrayHandle) -> Option<(u32, isize, isize, bool)> {
    let entry = handle.windows.as_ref().filter(|s| s.active.get())?;
    Some((
        entry.uid,
        entry.window.hwnd(),
        entry
            .icon
            .borrow()
            .as_ref()
            .map(|i| i.0 .0 as isize)
            .unwrap_or(0),
        entry.version4.get(),
    ))
}

/// The floor uses an existing owned entry; it never creates an unsolicited tray icon.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn first_live_entry() -> Option<Rc<WindowsTrayInner>> {
    ENTRIES.with(|entries| {
        entries
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .find(|entry| entry.active.get())
    })
}
