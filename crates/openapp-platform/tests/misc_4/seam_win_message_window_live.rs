//! Windows-port Wave 2 (svc-03 / WIN-MSGWIN): the live message window on a
//! Windows host. Win32 delivers a window's messages on its creating thread,
//! so the test thread installs the window and pumps its own queue — no winit
//! loop, no main-thread requirement. Runs on the windows-latest job.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 2, svc-03).

use std::cell::RefCell;
use std::rc::Rc;

use openapp_platform::windows::message_window::{
    install, message_window, power_signal, setting_changes,
};
use openapp_platform::windows::msg_decode::{
    PowerPhase, PBT_APMSUSPEND, WM_HOTKEY, WM_POWERBROADCAST, WM_SETTINGCHANGE,
};
use openapp_signals::{SignalRuntime, SignalScope};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, IsWindow, PeekMessageW, PostMessageW, SendMessageW, MSG, PM_REMOVE,
};

fn hwnd_of(v: isize) -> HWND {
    HWND(v as *mut core::ffi::c_void)
}

/// Drain the calling thread's queue once (what winit's pump does per tick).
fn pump_once() {
    let mut msg = MSG::default();
    // SAFETY: `msg` is a valid out-param; PeekMessageW/DispatchMessageW on the
    // calling thread's own queue.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

#[test]
fn install_is_idempotent_and_yields_a_real_window() {
    let scope = SignalScope::new();
    scope.run(|| {
        let first = install().expect("message window installs");
        assert_ne!(first.hwnd(), 0);
        // SAFETY: IsWindow only inspects the handle table.
        assert!(unsafe { IsWindow(Some(hwnd_of(first.hwnd()))) }.as_bool());
        let again = install().expect("second install is the same window");
        assert_eq!(again.hwnd(), first.hwnd());
        assert_eq!(message_window().map(|mw| mw.hwnd()), Some(first.hwnd()));
        assert!(
            first.taskbar_created_msg().is_some(),
            "TaskbarCreated registered"
        );
    });
}

#[test]
fn late_window_routes_preinstalled_service_channels() {
    let scope = SignalScope::new();
    scope.run(|| {
        assert!(message_window().is_none());
        let power = power_signal();
        let sections = Rc::new(RefCell::new(Vec::new()));
        let sink = sections.clone();
        let _subscription = setting_changes().subscribe(move |change| {
            sink.borrow_mut().push(change.section.clone());
        });
        let window = install().expect("late message-window install");
        let section: Vec<u16> = "intl".encode_utf16().chain(Some(0)).collect();
        // SAFETY: same-thread synchronous dispatch; section outlives the call.
        unsafe {
            SendMessageW(
                hwnd_of(window.hwnd()),
                WM_SETTINGCHANGE,
                Some(WPARAM(0)),
                Some(LPARAM(section.as_ptr() as isize)),
            );
            SendMessageW(
                hwnd_of(window.hwnd()),
                WM_POWERBROADCAST,
                Some(WPARAM(PBT_APMSUSPEND)),
                Some(LPARAM(0)),
            );
        }
        SignalRuntime::flush();
        assert_eq!(&*sections.borrow(), &["intl".to_owned()]);
        assert_eq!(power.get(), PowerPhase::WillSleep);
    });
}

#[test]
fn thread_exit_with_live_message_window_does_not_reenter_destroyed_tls() {
    std::thread::spawn(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let _window = install().expect("live window on worker");
        });
        // The retained TLS owner destroys the HWND as this thread exits.
    })
    .join()
    .expect("native window thread exits normally");
}

#[test]
fn send_setting_change_fires_the_section_synchronously() {
    let scope = SignalScope::new();
    scope.run(|| {
        let mw = install().expect("message window installs");
        let seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let _sub = mw
            .setting_change()
            .subscribe(move |c| sink.borrow_mut().push(c.section.clone()));
        let section: Vec<u16> = "intl".encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: same-thread SendMessageW runs the WndProc before returning;
        // `section` outlives the call.
        unsafe {
            SendMessageW(
                hwnd_of(mw.hwnd()),
                WM_SETTINGCHANGE,
                Some(WPARAM(0)),
                Some(LPARAM(section.as_ptr() as isize)),
            );
        }
        SignalRuntime::flush();
        assert_eq!(*seen.borrow(), vec!["intl".to_string()]);
    });
}

#[test]
fn posted_power_broadcast_lands_on_the_next_pump() {
    let scope = SignalScope::new();
    scope.run(|| {
        let mw = install().expect("message window installs");
        let power = mw.power();
        assert_eq!(power.peek(), PowerPhase::Active);
        // SAFETY: the window is live on this thread.
        unsafe {
            PostMessageW(
                Some(hwnd_of(mw.hwnd())),
                WM_POWERBROADCAST,
                WPARAM(PBT_APMSUSPEND),
                LPARAM(0),
            )
            .expect("PostMessageW");
        }
        assert_eq!(
            power.peek(),
            PowerPhase::Active,
            "a posted message is queued, not delivered, until the pump runs"
        );
        pump_once();
        assert_eq!(power.peek(), PowerPhase::WillSleep);
    });
}

#[test]
fn cross_thread_post_is_delivered_only_by_the_owning_threads_pump() {
    let scope = SignalScope::new();
    scope.run(|| {
        let mw = install().expect("message window installs");
        let seen: Rc<RefCell<Vec<u32>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let _sub = mw.hotkey().subscribe(move |id| sink.borrow_mut().push(*id));
        let hwnd = mw.hwnd();
        std::thread::spawn(move || {
            // SAFETY: HWNDs are process-wide; PostMessageW is documented as
            // callable from any thread.
            unsafe { PostMessageW(Some(hwnd_of(hwnd)), WM_HOTKEY, WPARAM(99), LPARAM(0)) }
                .expect("PostMessageW from a worker");
        })
        .join()
        .unwrap();
        SignalRuntime::flush();
        assert!(
            seen.borrow().is_empty(),
            "nothing lands before the owner pumps"
        );
        pump_once();
        SignalRuntime::flush();
        assert_eq!(*seen.borrow(), vec![99]);
    });
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=a real WM_SYSCOLORCHANGE dispatch refreshes the production accessibility snapshot through the existing settings subscription and uninstall detaches it
#[test]
fn native_system_color_change_refreshes_the_existing_accessibility_observer() {
    use openapp_platform::accessibility::{
        install_change_observer, read_current_snapshot, uninstall_change_observers,
    };
    use std::sync::{Arc, Mutex};
    let scope = SignalScope::new();
    scope.run(|| {
        let window = install().expect("owned message window installs");
        let snapshots = Arc::new(Mutex::new(Vec::new()));
        let sink = snapshots.clone();
        install_change_observer(Box::new(move |snapshot| {
            sink.lock().unwrap().push(snapshot)
        }));
        SignalRuntime::flush();
        snapshots.lock().unwrap().clear();
        let expected = read_current_snapshot();
        // SAFETY: synchronous dispatch to this thread's own live message window.
        // WM_SYSCOLORCHANGE has no pointer payload and changes no OS setting.
        unsafe {
            SendMessageW(
                hwnd_of(window.hwnd()),
                0x0015,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            );
        }
        SignalRuntime::flush();
        assert_eq!(*snapshots.lock().unwrap(), vec![expected]);
        uninstall_change_observers();
        // SAFETY: the same owned window remains live after observer teardown.
        unsafe {
            SendMessageW(
                hwnd_of(window.hwnd()),
                0x0015,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            );
        }
        SignalRuntime::flush();
        assert_eq!(*snapshots.lock().unwrap(), vec![expected]);
    });
}

// Append after reconciling the existing owner-HWND tests; this module uses
// current QuitDriver/QuitPolicy rather than removed TLS resolver/final hooks.
#[cfg(windows)]
mod canonical_session_tests {
    use openapp_platform::windows::message_window::{install, MessageWindow};
    use openapp_platform::{
        App, EventResult, QuitDecision, QuitDriver, QuitPolicy, QuitReason, UiEvent, WindowId,
    };
    use openapp_signals::{SignalRuntime, SignalScope};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        IsWindow, SendMessageW, WM_ENDSESSION, WM_QUERYENDSESSION,
    };

    struct SessionApp {
        policy: QuitPolicy,
        final_hook: Option<Box<dyn FnOnce()>>,
    }
    impl App for SessionApp {
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn openapp_paint::Painter, _: openapp_geo::Size) {}
        fn quit_policy(&self) -> QuitPolicy {
            self.policy.clone()
        }
        fn take_final_teardown(&mut self) -> Option<Box<dyn FnOnce()>> {
            self.final_hook.take()
        }
    }
    fn driver(policy: QuitPolicy, final_hook: impl FnOnce() + 'static) -> QuitDriver<SessionApp> {
        QuitDriver::new(SessionApp {
            policy,
            final_hook: Some(Box::new(final_hook)),
        })
    }
    fn case(run: impl FnOnce(Rc<MessageWindow>) + Send + 'static) {
        openapp_test_worker::on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| run(install().expect("owned session HWND")));
        });
    }
    fn send(window: &MessageWindow, message: u32, confirmed: usize) -> isize {
        // SAFETY: same-thread scalar delivery to this retained owned HWND only;
        // these messages do not ask Windows to log off or shut down.
        unsafe {
            SendMessageW(
                HWND(window.hwnd() as *mut core::ffi::c_void),
                message,
                Some(WPARAM(confirmed)),
                Some(LPARAM(0)),
            )
            .0
        }
    }

    #[test]
    fn native_session_query_veto_does_not_consume_final_or_quit() {
        case(|window| {
            let finals = Rc::new(Cell::new(0));
            let f = finals.clone();
            let _driver = driver(
                QuitPolicy::Decide(Rc::new(|reason| {
                    assert_eq!(reason, QuitReason::SessionTermination);
                    QuitDecision::Cancel
                })),
                move || f.set(f.get() + 1),
            );
            assert_eq!(send(&window, WM_QUERYENDSESSION, 0), 0);
            send(&window, WM_ENDSESSION, 0);
            assert_eq!(finals.get(), 0);
            // SAFETY: read-only liveness check of the retained owned HWND.
            assert!(
                unsafe { IsWindow(Some(HWND(window.hwnd() as *mut core::ffi::c_void))) }.as_bool()
            );
        });
    }

    #[test]
    fn native_session_cancel_then_confirmed_once_preserves_order() {
        case(|window| {
            let order = Rc::new(RefCell::new(Vec::new()));
            let q = order.clone();
            let f = order.clone();
            let _driver = driver(
                QuitPolicy::Decide(Rc::new(move |reason| {
                    assert_eq!(reason, QuitReason::SessionTermination);
                    q.borrow_mut().push("query");
                    QuitDecision::Allow
                })),
                move || f.borrow_mut().push("final"),
            );
            assert_eq!(send(&window, WM_QUERYENDSESSION, 0), 1);
            assert_eq!(send(&window, WM_QUERYENDSESSION, 0), 1);
            assert_eq!(
                &*order.borrow(),
                &["query"],
                "prepared query does not reconsult policy"
            );
            send(&window, WM_ENDSESSION, 0);
            assert_eq!(&*order.borrow(), &["query"]);
            assert_eq!(send(&window, WM_QUERYENDSESSION, 0), 1);
            send(&window, WM_ENDSESSION, 1);
            order.borrow_mut().push("native return");
            assert_eq!(
                &*order.borrow(),
                &["query", "query", "final", "native return"]
            );
            send(&window, WM_ENDSESSION, 1);
            assert_eq!(send(&window, WM_QUERYENDSESSION, 0), 1);
            assert_eq!(
                order.borrow().len(),
                4,
                "final is synchronous and once-only"
            );
        });
    }

    #[test]
    fn native_session_query_panic_returns_false_and_can_retry() {
        case(|window| {
            let panic_first = Rc::new(Cell::new(true));
            let p = panic_first.clone();
            let finals = Rc::new(Cell::new(0));
            let f = finals.clone();
            let _driver = driver(
                QuitPolicy::Decide(Rc::new(move |_| {
                    if p.replace(false) {
                        panic!("native query fixture");
                    }
                    QuitDecision::Allow
                })),
                move || f.set(f.get() + 1),
            );
            assert_eq!(send(&window, WM_QUERYENDSESSION, 0), 0);
            assert_eq!(finals.get(), 0);
            assert_eq!(send(&window, WM_QUERYENDSESSION, 0), 1);
            send(&window, WM_ENDSESSION, 1);
            assert_eq!(finals.get(), 1);
        });
    }

    #[test]
    fn native_session_nested_requests_cancel_without_reentering_app() {
        case(|window| {
            let weak = Rc::downgrade(&window);
            let queries = Rc::new(Cell::new(0));
            let q = queries.clone();
            let nested = Rc::new(Cell::new(-1));
            let n = nested.clone();
            let finals = Rc::new(Cell::new(0));
            let f = finals.clone();
            let _driver = driver(
                QuitPolicy::Decide(Rc::new(move |_| {
                    q.set(q.get() + 1);
                    let window = weak.upgrade().unwrap();
                    n.set(send(&window, WM_QUERYENDSESSION, 0));
                    send(&window, WM_ENDSESSION, 0);
                    QuitDecision::Allow
                })),
                move || f.set(f.get() + 1),
            );
            assert_eq!(send(&window, WM_QUERYENDSESSION, 0), 1,
                "canonical lifecycle refuses nested requests; outer synchronous policy still decides");
            assert_eq!(nested.get(), 0);
            assert_eq!(queries.get(), 1);
            assert_eq!(finals.get(), 0);
            send(&window, WM_ENDSESSION, 0);
            assert_eq!(finals.get(), 0);
            assert_eq!(send(&window, WM_QUERYENDSESSION, 0), 1);
            assert_eq!(queries.get(), 2);
            send(&window, WM_ENDSESSION, 1);
            assert_eq!(finals.get(), 1);
        });
    }

    struct Payload(std::sync::Arc<std::sync::atomic::AtomicU32>);
    impl Drop for Payload {
        fn drop(&mut self) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            panic!("caught payload destructor must not run across native ABI");
        }
    }
    #[test]
    fn native_session_panicking_payload_destructors_are_not_run_across_abi() {
        case(|window| {
            use std::sync::{
                atomic::{AtomicU32, Ordering},
                Arc,
            };
            let drops = Arc::new(AtomicU32::new(0));
            let q = drops.clone();
            let f = drops.clone();
            let attempts = Rc::new(Cell::new(0));
            let a = attempts.clone();
            let finals = Rc::new(Cell::new(0));
            let count = finals.clone();
            let _driver = driver(
                QuitPolicy::Decide(Rc::new(move |_| {
                    let attempt = a.get();
                    a.set(attempt + 1);
                    if attempt < 2 {
                        std::panic::panic_any(Payload(q.clone()));
                    }
                    QuitDecision::Allow
                })),
                move || {
                    count.set(count.get() + 1);
                    std::panic::panic_any(Payload(f));
                },
            );
            assert_eq!(send(&window, WM_QUERYENDSESSION, 0), 0);
            assert_eq!(send(&window, WM_QUERYENDSESSION, 0), 0);
            assert_eq!(drops.load(Ordering::SeqCst), 0);
            assert_eq!(send(&window, WM_QUERYENDSESSION, 0), 1);
            send(&window, WM_ENDSESSION, 1);
            send(&window, WM_ENDSESSION, 1);
            assert_eq!(finals.get(), 1);
            assert_eq!(drops.load(Ordering::SeqCst), 0);
            SignalRuntime::flush();
        });
    }

    #[test]
    fn native_session_unpaired_confirmation_does_not_bypass_current_policy_contract() {
        case(|window| {
            let finals = Rc::new(Cell::new(0));
            let f = finals.clone();
            let _driver = driver(QuitPolicy::Allow, move || f.set(f.get() + 1));
            send(&window, WM_ENDSESSION, 1);
            assert_eq!(finals.get(), 0, "upstream ignores an unpaired confirmation");
            assert_eq!(send(&window, WM_QUERYENDSESSION, 0), 1);
            send(&window, WM_ENDSESSION, 1);
            assert_eq!(finals.get(), 1);
        });
    }
}
