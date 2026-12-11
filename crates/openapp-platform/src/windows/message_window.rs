//! The hidden top-level message window — the one `HWND` the Windows service
//! backends share for
//! broadcasts: `WM_POWERBROADCAST`, `WM_SETTINGCHANGE` (locale and
//! theme), the tray callback + `TaskbarCreated`, and
//! `WM_HOTKEY`.
//!
//! # Threading
//!
//! Win32 delivers a window's messages on the thread that created it, and
//! winit pumps the main thread's queue with `PeekMessageW(hwnd = 0)` +
//! `DispatchMessageW` (winit 0.30.13 `event_loop.rs:408-419`), so a window
//! created on the winit thread has its `WndProc` run **synchronously inside
//! winit's pump** — on the main thread, with no proxy wake needed (the
//! message itself wakes `MsgWaitForMultipleObjectsEx`). Every `Signal` /
//! `Event` write below therefore happens on the reactive runtime's thread.
//! `install` runs in `run_app` right after the event loop is built, before
//! the first window.
//!
//! The handle lives in a `thread_local` and the type is `!Send` by
//! construction (`Rc` + reactive handles): [`message_window`] returns `None`
//! on any other thread, which is the invariant, not a limitation.
//!
//! # Why top-level and hidden, not message-only
//!
//! A message-only window (`HWND_MESSAGE` parent) does not receive broadcast
//! messages (`WM_SETTINGCHANGE`, `WM_POWERBROADCAST`, `TaskbarCreated`), so
//! this is a real top-level window that is simply never shown:
//! `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`, zero size, no `ShowWindow`.
//!
//! # SAFETY
//!
//! Every Win32 call is wrapped in an `unsafe {}` block with a `// SAFETY:`
//! comment naming the contract. The `WndProc` is an `extern "system"`
//! trampoline: Rust aborts on an unwind across that boundary, so the body is
//! wrapped in `catch_unwind`; a caught panic is logged and the message falls
//! through to `DefWindowProcW`, a second one aborts the process (the reactive
//! graph may be inconsistent after the first).

use std::cell::{Cell, OnceCell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::Once;

use openapp_signals::{Event, ReadSignal, Signal};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW,
    RegisterWindowMessageW, MSGFLT_ALLOW, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_OVERLAPPED,
};

use super::msg_decode::{
    decode, Decoded, PowerPhase, RawMessage, SettingChange, TrayMessage, MAX_SETTING_SECTION_UNITS,
};
use crate::error::PlatformError;

// The pure decoder's constants must be the SDK's — pinned at compile time
// against windows-rs so the cross-platform witness and the live window agree.
const _: () = {
    use super::msg_decode as d;
    use windows::Win32::UI::WindowsAndMessaging as w;
    assert!(d::WM_QUERYENDSESSION == w::WM_QUERYENDSESSION);
    assert!(d::WM_ENDSESSION == w::WM_ENDSESSION);
    assert!(d::WM_SETTINGCHANGE == w::WM_SETTINGCHANGE);
    assert!(d::WM_SYSCOLORCHANGE == w::WM_SYSCOLORCHANGE);
    assert!(d::WM_POWERBROADCAST == w::WM_POWERBROADCAST);
    assert!(d::WM_HOTKEY == w::WM_HOTKEY);
    assert!(d::WM_APP == w::WM_APP);
    assert!(d::PBT_APMSUSPEND == w::PBT_APMSUSPEND as usize);
    assert!(d::PBT_APMRESUMESUSPEND == w::PBT_APMRESUMESUSPEND as usize);
    assert!(d::PBT_APMRESUMEAUTOMATIC == w::PBT_APMRESUMEAUTOMATIC as usize);
};

const CLASS_NAME: PCWSTR = w!("OpenAppMsgWin");

thread_local! {
    static MESSAGE_WINDOW: RefCell<Option<Rc<MessageWindow>>> = const { RefCell::new(None) };
    static CHANNELS: OnceCell<ServiceChannels> = const { OnceCell::new() };
}

struct ServiceChannels {
    power: Signal<PowerPhase>,
    settings: Event<SettingChange>,
}

fn with_channels<T>(f: impl FnOnce(&ServiceChannels) -> T) -> T {
    // The thread-local is named only in the non-generic fn below (tests/misc_12/conf_tls_outside_hot_patches.rs).
    let mut f = Some(f);
    let mut out = None;
    with_channels_dyn(&mut |channels| {
        out = Some((Option::take(&mut f)
            .expect("with_channels_dyn runs its closure once"))(
            channels
        ))
    });
    out.expect("with_channels_dyn ran its closure")
}

#[cfg_attr(debug_assertions, inline(never))]
fn with_channels_dyn(f: &mut dyn FnMut(&ServiceChannels)) {
    CHANNELS.with(|slot| {
        f(slot.get_or_init(|| ServiceChannels {
            power: Signal::new(PowerPhase::Active),
            settings: Event::new(),
        }))
    })
}

/// The calling thread's power channel, available before the HWND is installed.
/// Services subscribe during WidgetApp construction; the later window uses
/// this same channel when its owner thread pumps broadcasts.
pub fn power_signal() -> ReadSignal<PowerPhase> {
    with_channels(|channels| channels.power.read_only())
}

/// The calling thread's setting-change channel, available before HWND creation.
/// Retaining a subscription before run_app does not require creating a window.
pub fn setting_changes() -> Event<SettingChange> {
    with_channels(|channels| channels.settings.clone())
}

static REGISTER_CLASS: Once = Once::new();
static CLASS_REGISTERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The message window and its reactive decoders. Obtain it through
/// [`message_window`]; construct it through [`install`].
pub struct MessageWindow {
    hwnd: isize,
    taskbar_created_msg: Option<u32>,
    raw: Event<RawMessage>,
    power: Signal<PowerPhase>,
    setting_change: Event<SettingChange>,
    tray: Event<TrayMessage>,
    hotkey: Event<u32>,
    taskbar_created: Event<()>,
    panics: Cell<u32>,
}

impl MessageWindow {
    /// The window's `HWND` as its numeric value (never zero).
    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    /// The `"TaskbarCreated"` message id, when registration succeeded.
    pub fn taskbar_created_msg(&self) -> Option<u32> {
        self.taskbar_created_msg
    }

    /// Every message the window receives, verbatim, before decoding.
    pub fn raw(&self) -> Event<RawMessage> {
        self.raw.clone()
    }

    /// Sleep/wake phase from `WM_POWERBROADCAST`; starts `Active`.
    pub fn power(&self) -> ReadSignal<PowerPhase> {
        self.power.read_only()
    }

    /// `WM_SETTINGCHANGE` sections.
    pub fn setting_change(&self) -> Event<SettingChange> {
        self.setting_change.clone()
    }

    /// Tray-icon callbacks ([`super::msg_decode::WM_OPENAPP_TRAY`]).
    pub fn tray(&self) -> Event<TrayMessage> {
        self.tray.clone()
    }

    /// `WM_HOTKEY` registration ids.
    pub fn hotkey(&self) -> Event<u32> {
        self.hotkey.clone()
    }

    /// Explorer restarted — tray icons must be re-added.
    pub fn taskbar_created(&self) -> Event<()> {
        self.taskbar_created.clone()
    }

    /// Route one message: fire `raw`, then the decoded channel. Returns the
    /// `LRESULT` to hand back, or `None` for `DefWindowProcW`.
    fn dispatch(&self, msg: u32, wparam: usize, lparam: isize) -> Option<LRESULT> {
        if msg == super::msg_decode::WM_QUERYENDSESSION {
            return Some(LRESULT(isize::from(crate::quit::native_request(
                crate::quit::NativeRequest::SessionQuery,
            ))));
        }
        if msg == super::msg_decode::WM_ENDSESSION {
            crate::quit::native_request(crate::quit::NativeRequest::SessionEnd(wparam != 0));
            return Some(LRESULT(0));
        }
        self.raw.fire(RawMessage {
            msg,
            wparam,
            lparam,
        });
        match decode(msg, wparam, lparam, self.taskbar_created_msg, &|ptr| {
            // SAFETY: for WM_SETTINGCHANGE the sender guarantees `lparam`
            // points at a NUL-terminated wide string that outlives the
            // synchronous delivery; the read is bounded to
            // MAX_SETTING_SECTION_UNITS so a missing terminator cannot walk
            // past a short buffer by more than the documented cap.
            unsafe { read_wide_bounded(ptr) }
        }) {
            Decoded::Power(phase) => {
                self.power.set(phase);
                // TRUE: the application has processed the power event.
                Some(LRESULT(1))
            }
            Decoded::SettingChange(change) => {
                self.setting_change.fire(change);
                None
            }
            Decoded::Tray(tray) => {
                self.tray.fire(tray);
                Some(LRESULT(0))
            }
            Decoded::Hotkey(id) => {
                self.hotkey.fire(id);
                Some(LRESULT(0))
            }
            Decoded::TaskbarCreated => {
                self.taskbar_created.fire(());
                None
            }
            Decoded::SessionQuery | Decoded::SessionEnd(_) => {
                unreachable!("session messages handled synchronously before events")
            }
            Decoded::Ignored => None,
        }
    }
}

impl Drop for MessageWindow {
    fn drop(&mut self) {
        // SAFETY: the window was created on this thread (the handle is
        // thread-local, so the destructor runs on the creating thread, as
        // DestroyWindow requires); a failure only means it is already gone.
        if let Err(e) = unsafe { DestroyWindow(HWND(self.hwnd as *mut core::ffi::c_void)) } {
            log::debug!("[svc-03] DestroyWindow({:#x}) failed: {e}", self.hwnd);
        }
    }
}

/// Read at most [`MAX_SETTING_SECTION_UNITS`] wide units at `ptr`, stopping
/// at NUL.
///
/// # Safety
///
/// `ptr` must be non-null and point at readable wide units up to a NUL or
/// [`MAX_SETTING_SECTION_UNITS`], whichever comes first.
unsafe fn read_wide_bounded(ptr: isize) -> Option<Vec<u16>> {
    if ptr == 0 {
        return None;
    }
    let base = ptr as *const u16;
    let mut units = Vec::with_capacity(16);
    for i in 0..MAX_SETTING_SECTION_UNITS {
        // SAFETY: per the function contract each unit up to the terminator is
        // readable; `i` never exceeds the documented cap.
        let unit = unsafe { base.add(i).read_unaligned() };
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    Some(units)
}

/// The `WndProc` trampoline. Never unwinds: a panic in a decoder or a
/// subscriber is caught, logged, and the message falls through to
/// `DefWindowProcW`; a second panic aborts (the graph is suspect).
#[cfg_attr(debug_assertions, inline(never))]
unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Session messages use the same canonical lifecycle as ordinary quit.
    // Contain their arbitrary panic payloads without logging or running Drop
    // across this foreign ABI boundary. Repeated query panics remain vetoes.
    if matches!(
        msg,
        super::msg_decode::WM_QUERYENDSESSION | super::msg_decode::WM_ENDSESSION
    ) {
        return catch_unwind(AssertUnwindSafe(|| {
            let owner = MESSAGE_WINDOW
                .try_with(|slot| slot.borrow().clone())
                .ok()
                .flatten()
                .filter(|mw| mw.hwnd == hwnd.0 as isize);
            let Some(owner) = owner else {
                return LRESULT(0);
            };
            owner
                .dispatch(msg, wparam.0, lparam.0)
                .unwrap_or(LRESULT(0))
        }))
        .unwrap_or_else(|payload| {
            std::mem::forget(payload);
            LRESULT(0)
        });
    }
    let handled = catch_unwind(AssertUnwindSafe(|| {
        // DestroyWindow re-enters here from the TLS owner's destructor. The
        // slot is then unavailable: forward without touching reactive state.
        MESSAGE_WINDOW
            .try_with(|slot| {
                // Release the slot borrow before app policy or teardown can re-enter.
                // Creation messages arrive before the slot is filled.
                let mw = slot.borrow().clone()?;
                if mw.hwnd != hwnd.0 as isize {
                    return None;
                }
                mw.dispatch(msg, wparam.0, lparam.0)
            })
            .ok()
            .flatten()
    }));
    match handled {
        Ok(Some(result)) => result,
        // SAFETY: plain forwarding of the received quadruple.
        Ok(None) => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        Err(payload) => {
            let what = payload
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "non-string panic payload".to_string());
            let repeated = MESSAGE_WINDOW
                .try_with(|slot| {
                    slot.borrow().as_ref().is_some_and(|mw| {
                        let n = mw.panics.get() + 1;
                        mw.panics.set(n);
                        n > 1
                    })
                })
                .unwrap_or(false);
            log::error!(
                "[svc-03] panic inside the message-window WndProc (msg {msg:#06x}): {what}"
            );
            if repeated {
                log::error!("[svc-03] second WndProc panic — aborting");
                std::process::abort();
            }
            // A panic in app policy must fail a session query closed; default
            // processing would approve without reserving the lifecycle.
            if msg == super::msg_decode::WM_QUERYENDSESSION {
                return LRESULT(0);
            }
            // SAFETY: plain forwarding of the received quadruple.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn register_class() -> Result<(), PlatformError> {
    REGISTER_CLASS.call_once(|| {
        // SAFETY: GetModuleHandleW(NULL) returns the executable's module and
        // cannot fail for the calling process.
        let hinstance = unsafe { GetModuleHandleW(None) }.map(|m| m.into());
        let Ok(hinstance) = hinstance else {
            return;
        };
        let class = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        // SAFETY: `class` is a fully initialised WNDCLASSW whose strings are
        // 'static; RegisterClassW copies what it needs.
        let atom = unsafe { RegisterClassW(&class) };
        CLASS_REGISTERED.store(atom != 0, std::sync::atomic::Ordering::Release);
    });
    if CLASS_REGISTERED.load(std::sync::atomic::Ordering::Acquire) {
        Ok(())
    } else {
        Err(PlatformError::WindowCreation {
            backend: "win32",
            message: "RegisterClassW(OpenAppMsgWin) failed".to_string(),
        })
    }
}

/// Create the message window on the calling thread (idempotent: a second
/// call on the same thread returns the existing handle). Production calls
/// it once from `run_app` on the winit thread, right after the event loop
/// is built.
///
/// # Errors
///
/// `PlatformError::WindowCreation { backend: "win32", .. }` when the window
/// class cannot be registered or
/// `CreateWindowExW` fails; the services that depend on the window then
/// degrade (no power/locale/tray broadcasts) and log the reason.
#[cfg_attr(debug_assertions, inline(never))]
pub fn install() -> Result<Rc<MessageWindow>, PlatformError> {
    if let Some(existing) = message_window() {
        return Ok(existing);
    }
    register_class()?;
    // SAFETY: the class is registered on this process; all pointer args are
    // None; the window is never shown.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CLASS_NAME,
            PCWSTR::null(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    }
    .map_err(|e| PlatformError::WindowCreation {
        backend: "win32",
        message: format!("CreateWindowExW(OpenAppMsgWin) failed: {e}"),
    })?;

    // SAFETY: RegisterWindowMessageW takes a 'static wide string; it returns 0
    // on failure, which we map to None (TaskbarCreated then stays undecoded).
    let taskbar_created_msg = match unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) } {
        0 => None,
        id => {
            // SAFETY: `hwnd` is the live window just created on this thread.
            // Allowing the message through UIPI matters when Explorer runs at
            // a different integrity level; a failure only loses that case.
            if let Err(e) = unsafe { ChangeWindowMessageFilterEx(hwnd, id, MSGFLT_ALLOW, None) } {
                log::warn!("[svc-03] ChangeWindowMessageFilterEx(TaskbarCreated) failed: {e}");
            }
            Some(id)
        }
    };

    let window = Rc::new(MessageWindow {
        hwnd: hwnd.0 as isize,
        taskbar_created_msg,
        raw: Event::new(),
        power: with_channels(|channels| channels.power.clone()),
        setting_change: setting_changes(),
        tray: Event::new(),
        hotkey: Event::new(),
        taskbar_created: Event::new(),
        panics: Cell::new(0),
    });
    MESSAGE_WINDOW.with(|slot| *slot.borrow_mut() = Some(Rc::clone(&window)));
    log::debug!("[svc-03] message window installed: hwnd {:#x}", window.hwnd);
    Ok(window)
}

/// The message window of the calling thread, if [`install`] ran on it.
#[cfg_attr(debug_assertions, inline(never))]
pub fn message_window() -> Option<Rc<MessageWindow>> {
    MESSAGE_WINDOW.with(|slot| slot.borrow().clone())
}

/// Send real synchronous session messages to the installed top-level WindowProc.
#[cfg(feature = "__test-support")]
pub fn send_session_message_for_test(query: bool, committed: bool) -> bool {
    let mw = message_window().expect("session probe requires installed message window");
    // SAFETY: the thread-local window is owned by this thread and remains alive
    // through the Rc. Session LPARAM is flags, not a borrowed pointer.
    let result = unsafe {
        windows::Win32::UI::WindowsAndMessaging::SendMessageW(
            HWND(mw.hwnd() as *mut _),
            if query {
                super::msg_decode::WM_QUERYENDSESSION
            } else {
                super::msg_decode::WM_ENDSESSION
            },
            Some(WPARAM(usize::from(committed))),
            Some(LPARAM(0)),
        )
    };
    result.0 != 0
}
