//! Owned Windows DevTools registration over the existing message-window event.

use crate::hotkey_service::{dispatch_hotkey_action, Hotkey, HotkeyError, HotkeyService};
use openapp_signals::{Event, EventSubscription, SignalScope};
use std::cell::Cell;
use std::rc::Rc;

// Portable wire values so the ownership/dispatch core is tested on every host.
const DEVTOOLS_MODIFIERS: u32 = 0x0002 | 0x0004 | 0x4000; // CONTROL | SHIFT | NOREPEAT
const DEVTOOLS_KEY: u32 = b'I' as u32;

trait Registrar: 'static {
    fn register(&self, id: i32, modifiers: u32, key: u32) -> Result<(), HotkeyError>;
    fn unregister(&self, id: i32);
}

struct Registration<B: Registrar> {
    backend: B,
    id: i32,
    owned: Cell<Option<Hotkey>>,
    result: Cell<Option<Result<(), HotkeyError>>>,
}

impl<B: Registrar> Registration<B> {
    fn new(backend: B, id: i32) -> Self {
        Self {
            backend,
            id,
            owned: Cell::new(None),
            result: Cell::new(None),
        }
    }

    fn register(&self, hotkey: Hotkey) -> Result<(), HotkeyError> {
        // Repeated consumer polls/installs never stack an OS registration or
        // retry a failed collision every frame.
        if let Some(result) = self.result.get() {
            return result;
        }
        let result = if !(0..=0xBFFF).contains(&self.id) {
            Err(HotkeyError::BackendUnavailable)
        } else {
            match hotkey {
                Hotkey::CmdShiftI => {
                    self.backend
                        .register(self.id, DEVTOOLS_MODIFIERS, DEVTOOLS_KEY)
                }
            }
        };
        if result.is_ok() {
            self.owned.set(Some(hotkey));
        }
        self.result.set(Some(result));
        result
    }

    fn dispatch(&self, id: u32) -> bool {
        if id == self.id as u32 {
            if let Some(hotkey) = self.owned.get() {
                dispatch_hotkey_action(hotkey, crate::focused_window());
                return true;
            }
        }
        false
    }
}

struct Binding<B: Registrar> {
    registration: Rc<Registration<B>>,
    _subscription: Option<EventSubscription>,
    _scope: SignalScope,
}

impl<B: Registrar> Binding<B> {
    fn new(backend: B, id: i32, event: Option<Event<u32>>) -> Self {
        let registration = Rc::new(Registration::new(backend, id));
        let scope = SignalScope::new();
        let subscription = event.map(|event| {
            let weak = Rc::downgrade(&registration);
            scope.run(|| {
                event.subscribe(move |id| {
                    if weak.upgrade().is_some_and(|owner| owner.dispatch(*id)) {
                        crate::wake_event_loop();
                    }
                })
            })
        });
        Self {
            registration,
            _subscription: subscription,
            _scope: scope,
        }
    }
}

impl<B: Registrar> HotkeyService for Binding<B> {
    fn register_global_hotkey(&self, hotkey: Hotkey) -> Result<(), HotkeyError> {
        self.registration.register(hotkey)
    }
}

impl<B: Registrar> Drop for Registration<B> {
    fn drop(&mut self) {
        // Clear first: reentrant/queued delivery cannot fire a dropped owner.
        if self.owned.take().is_some() {
            self.backend.unregister(self.id);
        }
    }
}

#[cfg(windows)]
mod native {
    use super::{Binding, Hotkey, HotkeyError, HotkeyService, Registrar};
    use crate::windows::message_window::{message_window, MessageWindow};
    use std::{cell::Cell, rc::Rc};
    use windows::core::HRESULT;
    use windows::Win32::Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, HWND};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
    };

    thread_local! {
        // Application-owned ids; never recycle an id into a queued stale event.
        static NEXT_ID: Cell<i32> = const { Cell::new(0x4000) };
    }

    fn next_id() -> Option<i32> {
        NEXT_ID.with(|next| {
            let id = next.get();
            if id > 0xBFFF {
                return None;
            }
            next.set(id + 1);
            Some(id)
        })
    }

    struct WindowsRegistrar {
        // Rc enforces owner-thread access and keeps the HWND alive until after
        // the exact successful registration is unregistered.
        window: Option<Rc<MessageWindow>>,
    }

    impl Registrar for WindowsRegistrar {
        fn register(&self, id: i32, modifiers: u32, key: u32) -> Result<(), HotkeyError> {
            let window = self
                .window
                .as_ref()
                .ok_or(HotkeyError::BackendUnavailable)?;
            if id < 0 {
                return Err(HotkeyError::BackendUnavailable);
            }
            let hwnd = HWND(window.hwnd() as *mut core::ffi::c_void);
            // SAFETY: the retained Rc is the calling thread's message window;
            // id is never reused and lies in the application range 0..=0xBFFF.
            unsafe { RegisterHotKey(Some(hwnd), id, HOT_KEY_MODIFIERS(modifiers), key) }.map_err(
                |error| {
                    if error.code() == HRESULT::from_win32(ERROR_HOTKEY_ALREADY_REGISTERED.0) {
                        HotkeyError::AlreadyRegistered
                    } else {
                        HotkeyError::BackendUnavailable
                    }
                },
            )
        }

        fn unregister(&self, id: i32) {
            if let Some(window) = &self.window {
                let hwnd = HWND(window.hwnd() as *mut core::ffi::c_void);
                // SAFETY: called only for this owner's successful registration,
                // on its creating thread while its exact HWND remains retained.
                if let Err(error) = unsafe { UnregisterHotKey(Some(hwnd), id) } {
                    log::warn!("Windows DevTools hotkey unregister failed (id {id}): {error}");
                }
            }
        }
    }

    pub(crate) struct WindowsHotkeyService {
        binding: Binding<WindowsRegistrar>,
    }

    impl WindowsHotkeyService {
        pub(crate) fn new() -> Self {
            let window = message_window();
            let event = window.as_ref().map(|window| window.hotkey());
            Self {
                binding: Binding::new(WindowsRegistrar { window }, next_id().unwrap_or(-1), event),
            }
        }
    }

    impl HotkeyService for WindowsHotkeyService {
        fn register_global_hotkey(&self, hotkey: Hotkey) -> Result<(), HotkeyError> {
            self.binding.register_global_hotkey(hotkey)
        }
    }
}

#[cfg(windows)]
pub(crate) use native::WindowsHotkeyService;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotkey_service::{clear_devtools_hotkey_callback, set_devtools_hotkey_callback};
    use std::{cell::RefCell, rc::Rc};

    #[derive(Clone, Default)]
    struct FakeRegistrar {
        calls: Rc<RefCell<Vec<(i32, u32, u32)>>>,
        drops: Rc<RefCell<Vec<i32>>>,
        error: Option<HotkeyError>,
    }
    impl Registrar for FakeRegistrar {
        fn register(&self, id: i32, modifiers: u32, key: u32) -> Result<(), HotkeyError> {
            self.calls.borrow_mut().push((id, modifiers, key));
            self.error.map_or(Ok(()), Err)
        }
        fn unregister(&self, id: i32) {
            self.drops.borrow_mut().push(id);
        }
    }
    thread_local! { static FIRES: Cell<usize> = const { Cell::new(0) }; }
    fn fired(_inspected: Option<crate::WindowId>) {
        FIRES.with(|count| count.set(count.get() + 1));
    }

    #[test]
    fn owned_id_fires_existing_action_once_and_unknown_or_unregistered_ids_do_not() {
        FIRES.with(|count| count.set(0));
        let _ = set_devtools_hotkey_callback(fired);
        let backend = FakeRegistrar::default();
        let owner = Registration::new(backend, 42);
        owner.dispatch(42);
        owner.register(Hotkey::CmdShiftI).unwrap();
        owner.dispatch(41);
        owner.dispatch(42);
        assert_eq!(FIRES.with(Cell::get), 1);
        clear_devtools_hotkey_callback();
    }

    #[test]
    fn registration_is_idempotent_and_drop_unregisters_only_its_owned_id() {
        let backend = FakeRegistrar::default();
        let owner = Registration::new(backend.clone(), 42);
        owner.register(Hotkey::CmdShiftI).unwrap();
        owner.register(Hotkey::CmdShiftI).unwrap();
        assert_eq!(*backend.calls.borrow(), vec![(42, 0x4006, b'I' as u32)]);
        drop(owner);
        assert_eq!(*backend.drops.borrow(), vec![42]);
    }

    #[test]
    fn collision_is_cached_does_not_fire_and_never_unregisters_another_owner() {
        FIRES.with(|count| count.set(0));
        let _ = set_devtools_hotkey_callback(fired);
        let backend = FakeRegistrar {
            error: Some(HotkeyError::AlreadyRegistered),
            ..Default::default()
        };
        let owner = Registration::new(backend.clone(), 42);
        assert_eq!(
            owner.register(Hotkey::CmdShiftI),
            Err(HotkeyError::AlreadyRegistered)
        );
        assert_eq!(
            owner.register(Hotkey::CmdShiftI),
            Err(HotkeyError::AlreadyRegistered)
        );
        owner.dispatch(42);
        drop(owner);
        assert_eq!(backend.calls.borrow().len(), 1);
        assert!(backend.drops.borrow().is_empty());
        assert_eq!(FIRES.with(Cell::get), 0);
        clear_devtools_hotkey_callback();
    }

    #[test]
    fn stale_id_cannot_fire_a_new_owner() {
        FIRES.with(|count| count.set(0));
        let _ = set_devtools_hotkey_callback(fired);
        let backend = FakeRegistrar::default();
        let old = Registration::new(backend.clone(), 42);
        old.register(Hotkey::CmdShiftI).unwrap();
        drop(old);
        let new = Registration::new(backend, 43);
        new.register(Hotkey::CmdShiftI).unwrap();
        new.dispatch(42);
        assert_eq!(FIRES.with(Cell::get), 0);
        clear_devtools_hotkey_callback();
    }

    #[test]
    fn event_subscription_survives_ambient_scope_and_ends_with_registration_owner() {
        openapp_test_worker::on_main(|| {
            FIRES.with(|count| count.set(0));
            let _ = set_devtools_hotkey_callback(fired);
            let event = Event::new();
            let backend = FakeRegistrar::default();
            let ambient = SignalScope::new();
            let owner = ambient.run(|| Binding::new(backend.clone(), 42, Some(event.clone())));
            owner.register_global_hotkey(Hotkey::CmdShiftI).unwrap();
            drop(ambient);
            event.fire(42);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(FIRES.with(Cell::get), 1);
            assert_eq!(event.subscriber_count(), 1);
            drop(owner);
            event.fire(42);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(FIRES.with(Cell::get), 1);
            assert_eq!(event.subscriber_count(), 0);
            assert_eq!(*backend.drops.borrow(), vec![42]);
            clear_devtools_hotkey_callback();
        });
    }

    #[test]
    fn native_registration_delivers_the_window_captured_when_it_fires() {
        struct Restore {
            focused: Option<crate::WindowId>,
            callback: Option<fn(Option<crate::WindowId>)>,
        }
        impl Drop for Restore {
            fn drop(&mut self) {
                crate::window::set_focused_window_for_test_support(self.focused);
                clear_devtools_hotkey_callback();
                if let Some(callback) = self.callback {
                    let _ = set_devtools_hotkey_callback(callback);
                }
            }
        }
        thread_local! { static SUBJECT: Cell<Option<crate::WindowId>> = const { Cell::new(None) }; }
        fn capture(subject: Option<crate::WindowId>) {
            SUBJECT.with(|slot| slot.set(subject));
        }
        let _restore = Restore {
            focused: crate::focused_window(),
            callback: set_devtools_hotkey_callback(capture),
        };
        let first = crate::WindowId::MAIN;
        let second = crate::WindowId::from_raw(std::num::NonZeroU64::new(42).unwrap());
        let owner = Registration::new(FakeRegistrar::default(), 42);
        owner.register(Hotkey::CmdShiftI).unwrap();
        crate::window::set_focused_window_for_test_support(Some(first));
        assert!(owner.dispatch(42));
        crate::window::set_focused_window_for_test_support(Some(second));
        assert_eq!(
            SUBJECT.with(Cell::get),
            Some(first),
            "later focus cannot change the fired subject"
        );
        assert!(owner.dispatch(42));
        assert_eq!(
            SUBJECT.with(Cell::get),
            Some(second),
            "the next fire captures its own subject"
        );
    }
}
