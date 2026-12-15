//! svc-15 real alias regression before native tray implementation.
use openapp_platform_services::{PlatformTrayService, ServiceBackendKind, TrayService};
#[test]
fn native_tray_alias_selects_windows_backend() {
    openapp_test_worker::on_main(|| {
        let service = PlatformTrayService::new();
        assert_eq!(
            service.backend_kind(),
            ServiceBackendKind::WindowsTray,
            "the Windows alias must not select the unsupported NoopTrayService"
        );
    });
}

#[test]
#[cfg(feature = "skia")]
#[ignore = "real owned Windows notification-area entry and popup; run on native desktop"]
fn seam_skia_native_tray_encoded_icon_lifecycle_clicks_and_recovery() {
    openapp_test_worker::on_main(|| {
        use openapp_platform_services::windows::tray::{
            native_tray_identity_for_test, pump_tray_events,
        };
        use openapp_platform_services::{
            ActionId, MenuDef, MenuItem, TrayButton, TrayClick, TrayClickKind, TrayConfig, TrayIcon,
        };
        use openapp_signals::{Event, SignalRuntime};
        use std::cell::RefCell;
        use std::rc::Rc;
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::Graphics::Gdi::{DeleteObject, GetObjectW, BITMAP};
        use windows::Win32::UI::Shell::{Shell_NotifyIconW, NIM_DELETE, NOTIFYICONDATAW};
        use windows::Win32::UI::WindowsAndMessaging::{
            GetIconInfo, PostMessageW, SendMessageW, HICON, ICONINFO, WM_CANCELMODE, WM_KEYDOWN,
        };
        let service = PlatformTrayService::new();
        assert!(
            openapp_platform::windows::message_window::message_window().is_none(),
            "factory must be inert before installation"
        );
        let icon = TrayIcon::from_bytes(std::sync::Arc::<[u8]>::from(
            include_bytes!("tray_icon_test.png").as_slice(),
        ));
        let chosen = Rc::new(std::cell::Cell::new(0));
        let count = chosen.clone();
        let selections = Event::new();
        let _selection_subscription = selections.subscribe(move |id: &ActionId| {
            assert_eq!(id, &ActionId::from("native-tray.select"));
            count.set(count.get() + 1);
        });
        let menu = MenuDef::new(
            "tray",
            vec![
                MenuItem::item(
                    "Native tray popup 空",
                    None,
                    "native-tray.select",
                    selections,
                ),
                MenuItem::disabled("Disabled tray row"),
            ],
        );
        let installed = service.install(
            TrayConfig::new()
                .with_icon(icon.clone())
                .with_tooltip("Owned tray 空 🦀")
                .with_menu(menu.clone()),
        );
        assert!(
            installed.is_ok(),
            "audited encoded-icon decoder and actual Shell ADD must succeed"
        );
        let handle = installed.unwrap();
        let (uid, hwnd, icon_handle, version4) = native_tray_identity_for_test(&handle).unwrap();
        assert!(uid > 0 && uid <= u16::MAX as u32);
        assert!(version4);
        assert_ne!(icon_handle, 0);
        fn bitmap_size(icon: isize) -> (i32, i32) {
            let mut info = ICONINFO::default();
            // SAFETY: query a live private icon; GetIconInfo returns two new caller-owned bitmap copies.
            unsafe {
                GetIconInfo(HICON(icon as *mut _), &mut info).unwrap();
            }
            let mut bitmap = BITMAP::default();
            let size = unsafe {
                GetObjectW(
                    info.hbmColor.into(),
                    std::mem::size_of::<BITMAP>() as i32,
                    Some((&mut bitmap as *mut BITMAP).cast()),
                )
            };
            let _ = unsafe { DeleteObject(info.hbmColor.into()) };
            let _ = unsafe { DeleteObject(info.hbmMask.into()) };
            assert_eq!(size as usize, std::mem::size_of::<BITMAP>());
            assert_eq!(bitmap.bmBitsPixel, 32);
            (bitmap.bmWidth, bitmap.bmHeight)
        }
        assert_eq!(bitmap_size(icon_handle), (32, 32));
        let signal = handle.click_signal();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let record = seen.clone();
        let _effect = openapp_signals::guarded_root_effect(move || {
            record.borrow_mut().push(signal.get());
            pump_tray_events();
        });
        SignalRuntime::flush();
        let send = |message: u32, icon: u32| {
            // SAFETY: same owned message HWND, version4 integer payload, no borrowed native pointers.
            unsafe {
                SendMessageW(
                    HWND(hwnd as *mut _),
                    openapp_platform::windows::msg_decode::WM_OPENAPP_TRAY,
                    Some(WPARAM(0)),
                    Some(LPARAM(
                        (((icon as usize) << 16) | message as usize) as isize,
                    )),
                );
            }
        };
        send(0x400, uid);
        send(0x400, uid);
        send(0x202, uid);
        send(0x400, uid + 1);
        assert_eq!(handle.click_signal().get(), None, "WndProc only enqueues");
        SignalRuntime::flush();
        pump_tray_events();
        let left = TrayClick::new(TrayButton::Left, TrayClickKind::Single);
        assert_eq!(handle.click_signal().get(), Some(left.clone()));
        pump_tray_events();
        assert_eq!(seen.borrow().len(), 1);
        SignalRuntime::flush();
        pump_tray_events();
        SignalRuntime::flush();
        assert_eq!(
            seen.borrow().as_slice(),
            [None, Some(left.clone()), Some(left)]
        );
        handle.set_tooltip(Some("new tooltip 🦀".into()));
        assert_eq!(
            native_tray_identity_for_test(&handle).unwrap().2,
            icon_handle,
            "tooltip-only update must retain icon ownership"
        );
        handle.set_icon(Some(icon.clone()));
        let replacement = native_tray_identity_for_test(&handle).unwrap().2;
        assert_ne!(replacement, icon_handle);
        let mut retired = ICONINFO::default();
        assert!(
            unsafe { GetIconInfo(HICON(icon_handle as *mut _), &mut retired) }.is_err(),
            "replacement destroys the retired private HICON"
        );
        assert_eq!(bitmap_size(replacement), (32, 32));
        let invalid = TrayIcon::from_bytes(std::sync::Arc::<[u8]>::from(&b"not an image"[..]));
        assert!(service
            .update(&handle, TrayConfig::new().with_icon(invalid))
            .is_err());
        assert_eq!(
            native_tray_identity_for_test(&handle).unwrap().2,
            replacement,
            "failed decode must retain the prior native image"
        );
        // Delete only this owned Shell entry, then simulate its actual TaskbarCreated event.
        let delete = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: HWND(hwnd as *mut _),
            uID: uid,
            ..Default::default()
        };
        assert!(unsafe { Shell_NotifyIconW(NIM_DELETE, &delete) }.as_bool());
        let message_window = openapp_platform::windows::message_window::message_window().unwrap();
        let restart = message_window.taskbar_created_msg().unwrap();
        unsafe {
            SendMessageW(
                HWND(hwnd as *mut _),
                restart,
                Default::default(),
                Default::default(),
            );
        }
        SignalRuntime::flush();
        pump_tray_events();
        assert!(
            unsafe { Shell_NotifyIconW(NIM_DELETE, &delete) }.as_bool(),
            "kernel must recognize the actually re-added entry"
        );
        unsafe {
            SendMessageW(
                HWND(hwnd as *mut _),
                restart,
                Default::default(),
                Default::default(),
            );
        }
        SignalRuntime::flush();
        pump_tray_events();
        // A real native popup starts only at the safe pump boundary, and keyboard selection retires it before callback.
        send(0x7b, uid);
        assert_eq!(chosen.get(), 0);
        let capture = std::env::var_os("OPENAPP_TRAY_CAPTURE_MANIFEST");
        if let Some(path) = &capture {
            std::fs::write(path, format!("{} {}", std::process::id(), hwnd)).unwrap();
        }
        let select = std::thread::spawn(move || {
            std::thread::sleep(if capture.is_some() {
                std::time::Duration::from_secs(2)
            } else {
                std::time::Duration::from_millis(100)
            });
            unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut _)),
                    WM_KEYDOWN,
                    WPARAM(0x28),
                    LPARAM(0),
                )
                .unwrap();
                PostMessageW(
                    Some(HWND(hwnd as *mut _)),
                    WM_KEYDOWN,
                    WPARAM(0x0d),
                    LPARAM(0),
                )
                .unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(350));
            unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut _)),
                    WM_CANCELMODE,
                    Default::default(),
                    Default::default(),
                )
                .unwrap();
            }
        });
        SignalRuntime::flush();
        pump_tray_events();
        select.join().unwrap();
        assert_eq!(
            chosen.get(),
            0,
            "tracking queues keyed activation without invoking app code"
        );
        SignalRuntime::flush();
        assert_eq!(chosen.get(), 1);
        handle.set_menu(None);
        let after_remove = handle.click_signal();
        send(0x400, uid);
        service.remove(handle);
        SignalRuntime::flush();
        pump_tray_events();
        assert!(
            unsafe { GetIconInfo(HICON(replacement as *mut _), &mut retired) }.is_err(),
            "remove destroys the final private icon"
        );
        assert!(
            !unsafe { Shell_NotifyIconW(NIM_DELETE, &delete) }.as_bool(),
            "removed entry is absent from the Shell"
        );
        assert_eq!(
            after_remove.get(),
            Some(TrayClick::new(TrayButton::Right, TrayClickKind::Single)),
            "removed handle cancels queued clicks"
        );
    });
}

#[test]
#[cfg(feature = "skia")]
#[ignore = "real owned Windows early-tray/bootstrap window; native desktop only"]
fn native_early_tray_install_preserves_later_window_dpi_bootstrap() {
    openapp_test_worker::on_main(|| {
        use openapp_platform::{
            App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
        };
        use openapp_platform_services::{TrayConfig, TrayIcon};
        let service = PlatformTrayService::new();
        let handle = service
            .install(
                TrayConfig::new()
                    .with_icon(TrayIcon::from_bytes(
                        include_bytes!("tray_icon_test.png").as_slice(),
                    ))
                    .with_tooltip("Owned early tray bootstrap"),
            )
            .unwrap();
        let observed = std::rc::Rc::new(std::cell::Cell::new(None));
        struct Probe(std::rc::Rc<std::cell::Cell<Option<f32>>>);
        impl App for Probe {
            fn window_created(&mut self, _: WindowId, _: &WindowConfig, handle: &WindowHandle) {
                self.0.set(Some(handle.scale_factor()));
            }
            fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
                EventResult::Ignored
            }
            fn draw(
                &mut self,
                _: WindowId,
                _: &mut dyn openapp_paint::Painter,
                _: openapp_geo::Size,
            ) {
            }
            fn about_to_wait(&mut self) -> NextWake {
                openapp_platform::request_quit();
                NextWake::Idle
            }
        }
        openapp_platform::allow_event_loop_off_main_thread_for_test();
        openapp_platform::run_app_pumped(
            WindowConfig::default()
                .title("svc-15 owned early-tray DPI control")
                .backend(openapp_platform::Backend::Softbuffer),
            Probe(observed.clone()),
            8,
            std::time::Duration::from_millis(10),
        )
        .unwrap();
        service.remove(handle);
        let expected: f32 = std::env::var("OPENAPP_EXPECT_NATIVE_SCALE")
            .expect("set independently measured native display scale for this desktop-only control")
            .parse()
            .unwrap();
        assert_eq!(
            observed.get(),
            Some(expected),
            "early tray must not pin later framework windows to DPI-unaware scaling"
        );
    });
}

#[test]
#[cfg(feature = "skia")]
#[ignore = "real owned Windows tray without popup; native desktop only"]
fn native_retained_tray_survives_disposed_install_scope_with_shared_window() {
    retained_tray_scope_lifetime(true);
}

#[test]
#[cfg(feature = "skia")]
#[ignore = "real owned Windows first tray install without popup; native desktop only"]
fn native_first_tray_survives_disposed_install_scope_and_menu_following() {
    retained_tray_scope_lifetime(false);
}

#[cfg(feature = "skia")]
fn retained_tray_scope_lifetime(shared_window: bool) {
    use openapp_platform_services::windows::tray::{
        native_tray_identity_for_test, pump_tray_events,
    };
    use openapp_platform_services::{
        MenuDef, MenuItem, TrayButton, TrayClick, TrayClickKind, TrayConfig, TrayIcon,
    };
    use openapp_signals::{Signal, SignalRuntime, SignalScope};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_TIP, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, SendMessageW, HICON, ICONINFO};

    let service = PlatformTrayService::new();
    assert!(openapp_platform::windows::message_window::message_window().is_none());
    let existing =
        shared_window.then(|| openapp_platform::windows::message_window::install().unwrap());
    let baseline = existing.as_ref().map(|window| {
        (
            window.tray().subscriber_count(),
            window.taskbar_created().subscriber_count(),
        )
    });
    // Menu rows may contain signal handles; these disabled rows carry no back-reference.
    let rows = Signal::new_shared_payload(vec![MenuItem::disabled("Before caller disposal")]);
    let caller = SignalScope::new();
    let handle = caller.run(|| {
        service
            .install(
                TrayConfig::new()
                    .with_icon(TrayIcon::from_bytes(
                        include_bytes!("tray_icon_test.png").as_slice(),
                    ))
                    .with_tooltip("svc15 owned retained-scope control")
                    .with_menu(MenuDef::new(
                        "Retained tray",
                        vec![MenuItem::submenu_dynamic("Live rows", rows.read_only())],
                    )),
            )
            .unwrap()
    });
    let window = openapp_platform::windows::message_window::message_window().unwrap();
    let baseline = baseline.unwrap_or((0, 0));
    assert_eq!(window.tray().subscriber_count(), baseline.0 + 1);
    assert_eq!(window.taskbar_created().subscriber_count(), baseline.1 + 1);
    let (uid, hwnd, icon, version4) = native_tray_identity_for_test(&handle).unwrap();
    SignalRuntime::flush();
    drop(caller); // ONLY the caller's scope is disposed; the tray registration stays owned.
    SignalRuntime::flush();
    assert!(
        native_tray_identity_for_test(&handle).is_some(),
        "scope disposal must retain native entry"
    );
    assert_eq!(
        window.tray().subscriber_count(),
        baseline.0 + 1,
        "live tray handle must retain its native click subscription after caller scope disposal"
    );
    assert_eq!(
        window.taskbar_created().subscriber_count(),
        baseline.1 + 1,
        "live tray handle must retain its Explorer-restart subscription"
    );

    // The existing root menu follower must also survive the caller's disposal.
    rows.set(vec![
        MenuItem::disabled("After caller disposal"),
        MenuItem::disabled("Second row"),
    ]);
    let detail = SignalRuntime::dirty_signals_detail_for_test();
    assert!(
        detail
            .iter()
            .any(|(id, _, subscribers)| *id == rows.id_for_test_support() && *subscribers > 0),
        "dynamic menu row source retains its follower"
    );
    SignalRuntime::flush();
    rows.set(vec![MenuItem::disabled("After second change")]);
    assert!(
        SignalRuntime::dirty_signals_detail_for_test()
            .iter()
            .any(|(id, _, subscribers)| *id == rows.id_for_test_support() && *subscribers > 0),
        "menu follower remains live after refresh"
    );
    SignalRuntime::flush();

    let callback = if version4 { 0x400 } else { 0x202 };
    let lparam = if version4 {
        ((uid as usize) << 16) | callback
    } else {
        callback
    };
    let wparam = if version4 { 0 } else { uid as usize };
    // SAFETY: synchronous scalar click to this exact test-owned message HWND; no input injection.
    unsafe {
        SendMessageW(
            HWND(hwnd as *mut _),
            openapp_platform::windows::msg_decode::WM_OPENAPP_TRAY,
            Some(WPARAM(wparam)),
            Some(LPARAM(lparam as isize)),
        );
    }
    assert!(
        handle.click_signal().get().is_none(),
        "native callback must enqueue only"
    );
    SignalRuntime::flush();
    pump_tray_events();
    let expected = Some(TrayClick::new(TrayButton::Left, TrayClickKind::Single));
    assert_eq!(handle.click_signal().get(), expected);
    SignalRuntime::flush();

    let identity = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: HWND(hwnd as *mut _),
        uID: uid,
        ..Default::default()
    };
    // SAFETY: delete only this exact test-owned Shell entry, leaving Explorer and other icons alone.
    assert!(unsafe { Shell_NotifyIconW(NIM_DELETE, &identity) }.as_bool());
    let restart = window.taskbar_created_msg().unwrap();
    // SAFETY: owned HWND's actual registered scalar restart message; no borrowed pointers.
    unsafe {
        SendMessageW(
            HWND(hwnd as *mut _),
            restart,
            Some(WPARAM(0)),
            Some(LPARAM(0)),
        );
    }
    SignalRuntime::flush();
    pump_tray_events();
    // A tooltip-only update succeeds only if re-add restored the owned Shell entry.
    let present = NOTIFYICONDATAW {
        uFlags: NIF_TIP,
        ..identity
    };
    assert!(
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &present) }.as_bool(),
        "owned icon must re-add after caller disposal"
    );

    // Queue an undelivered click, then remove. Unsubscription/cleanup must be immediate.
    let queued_double = if version4 {
        ((uid as usize) << 16) | 0x203
    } else {
        0x203
    };
    unsafe {
        SendMessageW(
            HWND(hwnd as *mut _),
            openapp_platform::windows::msg_decode::WM_OPENAPP_TRAY,
            Some(WPARAM(wparam)),
            Some(LPARAM(queued_double as isize)),
        );
    }
    SignalRuntime::flush(); // Enqueue into the live entry, but do not pump the double click.
    let clicks = handle.click_signal();
    if shared_window {
        service.remove(handle);
    } else {
        drop(handle); // Last-handle drop must provide the same cleanup as explicit remove.
    }
    assert_eq!(window.tray().subscriber_count(), baseline.0);
    assert_eq!(window.taskbar_created().subscriber_count(), baseline.1);
    SignalRuntime::flush();
    pump_tray_events();
    assert_eq!(
        clicks.get(),
        expected,
        "removed entry cannot deliver its queued click"
    );
    assert!(!unsafe { Shell_NotifyIconW(NIM_DELETE, &identity) }.as_bool());
    let mut retired = ICONINFO::default();
    assert!(
        unsafe { GetIconInfo(HICON(icon as *mut _), &mut retired) }.is_err(),
        "owned icon destroyed during cleanup"
    );
    rows.set(vec![MenuItem::disabled("After removal")]);
    assert!(
        SignalRuntime::dirty_signals_detail_for_test()
            .iter()
            .filter(|(id, _, _)| *id == rows.id_for_test_support())
            .all(|(_, _, subscribers)| *subscribers == 0),
        "menu follower must be disposed with the tray owner"
    );
    SignalRuntime::flush();
}
