//! plat-06: shared sanitizer and callback replacement/detachment contracts.
use openapp_platform::accessibility::{sanitize_text_scale, TEXT_SCALE_MAX, TEXT_SCALE_MIN};
#[test]
fn sanitizer_is_shared_finite_positive_and_preserves_valid_scales() {
    for raw in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -1.0] {
        assert_eq!(sanitize_text_scale(raw), 1.0);
    }
    assert_eq!(sanitize_text_scale(1.5), 1.5);
    assert_eq!(sanitize_text_scale(f64::MAX), TEXT_SCALE_MAX);
    assert_eq!(sanitize_text_scale(f64::MIN_POSITIVE), TEXT_SCALE_MIN);
}
#[cfg(feature = "__test-support")]
#[test]
fn callback_replacement_and_uninstall_use_the_real_delivery_door() {
    use openapp_platform::accessibility::*;
    use std::sync::{Arc, Mutex};
    let calls = Arc::new(Mutex::new(Vec::new()));
    let first = calls.clone();
    install_change_observer(Box::new(move |s| first.lock().unwrap().push((1, s))));
    let second = calls.clone();
    install_change_observer(Box::new(move |s| second.lock().unwrap().push((2, s))));
    calls.lock().unwrap().clear();
    let snapshot = AccessibilityPreferencesSnapshot {
        text_scale: 1.5,
        ..Default::default()
    };
    deliver_snapshot_for_test(snapshot);
    assert_eq!(*calls.lock().unwrap(), vec![(2, snapshot)]);
    uninstall_change_observers();
    deliver_snapshot_for_test(snapshot);
    assert_eq!(*calls.lock().unwrap(), vec![(2, snapshot)]);
}

#[cfg(all(windows, feature = "__test-support"))]
mod live {
    use openapp_geo::Size;
    use openapp_paint::Painter;
    use openapp_platform::accessibility::*;
    use openapp_platform::{
        App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
    };
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    type Record = (u8, std::thread::ThreadId, AccessibilityPreferencesSnapshot);
    struct Probe {
        records: Arc<Mutex<Vec<Record>>>,
        owner: std::thread::ThreadId,
        phase: u8,
        verified: Rc<Cell<bool>>,
    }
    impl App for Probe {
        fn window_created(&mut self, _: WindowId, _: &WindowConfig, _: &WindowHandle) {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                assert!(
                    windows_observer_live_for_test(),
                    "both real UISettings event tokens must be installed after STA"
                );
                let settings = windows::UI::ViewManagement::UISettings::new().unwrap();
                let snapshot = read_current_snapshot();
                assert_eq!(
                    snapshot.text_scale,
                    sanitize_text_scale(settings.TextScaleFactor().unwrap())
                );
                assert_eq!(
                    snapshot.reduce_transparency,
                    !settings.AdvancedEffectsEnabled().unwrap()
                );
                self.records.lock().unwrap().clear();
                let section: Vec<u16> = "Accessibility".encode_utf16().chain(Some(0)).collect();
                let message_window =
                    openapp_platform::windows::message_window::message_window().unwrap();
                // SAFETY: only our message window; the UTF-16 section lives through synchronous delivery.
                unsafe {
                    windows::Win32::UI::WindowsAndMessaging::SendMessageW(
                        windows::Win32::Foundation::HWND(message_window.hwnd() as _),
                        windows::Win32::UI::WindowsAndMessaging::WM_SETTINGCHANGE,
                        Some(windows::Win32::Foundation::WPARAM(0)),
                        Some(windows::Win32::Foundation::LPARAM(section.as_ptr() as isize)),
                    );
                }
                // Shared Event subscribers deliver during the reactive flush,
                // exactly as the WidgetApp runtime drains its settings channel.
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    *self.records.lock().unwrap(),
                    vec![(1, self.owner, snapshot)]
                );
                self.records.lock().unwrap().clear();
                // Queue an old observer's update, then replace it before pumping.
                queue_windows_snapshot_for_test(AccessibilityPreferencesSnapshot {
                    text_scale: 1.25,
                    ..Default::default()
                });
                let records = self.records.clone();
                install_change_observer(Box::new(move |s| {
                    records
                        .lock()
                        .unwrap()
                        .push((2, std::thread::current().id(), s))
                }));
                self.phase = 1;
            }));
            if result.is_err() {
                openapp_platform::request_quit();
            }
        }
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        fn on_window_close(&mut self, _: WindowId) -> bool {
            true
        }
        fn about_to_wait(&mut self) -> NextWake {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if self.phase == 1 {
                    assert!(
                        self.records.lock().unwrap().is_empty(),
                        "queued detached observer must not deliver"
                    );
                    // A burst must publish the latest state, without replaying
                    // an obsolete intermediate content scale next frame.
                    queue_windows_snapshot_for_test(AccessibilityPreferencesSnapshot {
                        text_scale: 1.25,
                        ..Default::default()
                    });
                    queue_windows_snapshot_for_test(AccessibilityPreferencesSnapshot {
                        text_scale: 1.5,
                        ..Default::default()
                    });
                    assert!(
                        self.records.lock().unwrap().is_empty(),
                        "worker must only queue"
                    );
                    self.phase = 2;
                } else if self.phase == 2 {
                    assert_eq!(
                        *self.records.lock().unwrap(),
                        vec![(
                            2,
                            self.owner,
                            AccessibilityPreferencesSnapshot {
                                text_scale: 1.5,
                                ..Default::default()
                            }
                        )]
                    );
                    self.verified.set(true);
                    openapp_platform::request_quit();
                }
            }));
            if result.is_err() {
                openapp_platform::request_quit();
            }
            NextWake::Soon
        }
    }
    #[test]
    #[ignore = "real STA/WinRT/window message loop; execute separately with __test-support and --run-ignored only"]
    fn native_preferences_read_and_notifications_deliver_on_owner() {
        openapp_platform::allow_event_loop_off_main_thread_for_test();
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(15));
            std::process::exit(2);
        });
        let records = Arc::new(Mutex::new(Vec::new()));
        let initial = records.clone();
        install_change_observer(Box::new(move |s| {
            initial
                .lock()
                .unwrap()
                .push((1, std::thread::current().id(), s))
        }));
        let verified = Rc::new(Cell::new(false));
        let probe = Probe {
            records,
            owner: std::thread::current().id(),
            phase: 0,
            verified: verified.clone(),
        };
        openapp_platform::run_app(
            WindowConfig::default()
                .title("plat-06 preference probe")
                .backend(openapp_platform::Backend::Softbuffer),
            probe,
        )
        .unwrap();
        uninstall_change_observers();
        assert!(
            verified.get(),
            "native preference reads, message source, queued delivery and teardown must pass"
        );
    }
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=the primitive platform snapshot memo comparator includes all chosen system RGB values
#[test]
fn snapshot_memo_equality_includes_palette_only_changes() {
    use openapp_geo::MemoEq;
    let first = openapp_platform::accessibility::AccessibilityPreferencesSnapshot {
        chosen_system_colors: Some([[21, 35, 49]; 6]),
        ..Default::default()
    };
    let mut second = first;
    second.chosen_system_colors.as_mut().unwrap()[5] = [67, 79, 91];
    assert!(first.memo_eq(&first));
    assert!(!first.memo_eq(&second));
}
