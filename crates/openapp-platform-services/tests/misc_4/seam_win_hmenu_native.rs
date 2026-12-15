//! svc-19 actual HMENU, synchronous native selection, reactive state and ownership.
use openapp_paint::Painter;
use openapp_platform::{App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId};
use openapp_platform_services::windows::menu::{
    clear_window_menu, is_active, pump_pending_menu_actions, register_menu_window,
};
use openapp_platform_services::{ActionId, MenuDef, MenuItem, MenuRole};
use openapp_signals::{Event, Signal, SignalRuntime};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use windows::core::PWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;
fn text(menu: HMENU, position: u32) -> String {
    let mut buffer = [0u16; 128];
    let mut info = MENUITEMINFOW {
        cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_STRING,
        dwTypeData: PWSTR(buffer.as_mut_ptr()),
        cch: buffer.len() as u32,
        ..Default::default()
    };
    // SAFETY: live menu query, bounded owned UTF-16 output.
    unsafe {
        GetMenuItemInfoW(menu, position, true, &mut info).unwrap();
    }
    String::from_utf16(&buffer[..info.cch as usize]).unwrap()
}
fn send(hwnd: HWND, message: u32, wparam: usize, lparam: isize) {
    // SAFETY: same-thread live owned window; values carry no borrowed pointers.
    unsafe {
        SendMessageW(hwnd, message, Some(WPARAM(wparam)), Some(LPARAM(lparam)));
    }
}
#[test]
#[ignore = "real owned Windows menu window; run separately on the native desktop"]
fn native_app_global_installs_a_real_window_menu() {
    openapp_test_worker::on_main(|| {
        struct Probe {
            handle: Option<WindowHandle>,
            popup_tested: bool,
            completed: Rc<Cell<bool>>,
        }
        impl App for Probe {
            fn window_created(&mut self, id: WindowId, _: &WindowConfig, handle: &WindowHandle) {
                openapp_platform_services::set_menu_policy(openapp_platform::MenuPolicy::Native)
                    .unwrap();
                let enabled = Signal::new(true);
                let checked = Signal::new(false);
                let title = Signal::new(String::from("&Run 空"));
                let runs = Rc::new(Cell::new(0));
                let count = runs.clone();
                let caller = std::thread::current().id();
                let selections = Event::new();
                let _selection_subscription = selections.subscribe(move |id: &ActionId| {
                    assert_eq!(id, &ActionId::from("native-menu.run"));
                    assert_eq!(std::thread::current().id(), caller);
                    count.set(count.get() + 1);
                    // Re-entry cannot deliver another pending menu selection during this flush.
                    pump_pending_menu_actions();
                });
                let action = MenuItem::item(
                    title.clone(),
                    Some(openapp_platform::Shortcut::new(
                        openapp_platform::Modifiers::ACCELERATOR,
                        openapp_platform::Key::Character("n".into()),
                    )),
                    "native-menu.run",
                    selections,
                )
                .enabled_when(enabled.clone())
                .checked(checked.clone());
                let dynamic = Signal::new_shared_payload(vec![MenuItem::disabled("old recent")]);
                let def = MenuDef::new(
                    "root",
                    vec![MenuItem::Submenu(MenuDef::new(
                        "&File",
                        vec![
                            action,
                            MenuItem::predefined(MenuRole::Copy),
                            MenuItem::Separator,
                            MenuItem::disabled("header"),
                            MenuItem::submenu_dynamic("Recent", dynamic.clone()),
                        ],
                    ))],
                );
                register_menu_window(handle).unwrap();
                openapp_platform_services::set_menu_bar(id, &def).unwrap();
                let hwnd = HWND(handle.hwnd().unwrap() as *mut _);
                // SAFETY: live owned native menu tree, read-only queries.
                let menu = unsafe { GetMenu(hwnd) };
                assert!(
                    !menu.0.is_null(),
                    "Native must install an actual native HMENU"
                );
                assert_eq!(unsafe { GetMenuItemCount(Some(menu)) }, 1);
                assert!(is_active(id));
                assert!(!openapp_platform_services::menu::registry::has_menu_bar(id));
                assert_eq!(text(menu, 0), "&File");
                assert!(openapp_platform_services::set_menu_bar(
                    id,
                    &MenuDef::new("invalid", vec![MenuItem::disabled("bad\0label")])
                )
                .is_err());
                assert_eq!(
                    unsafe { GetMenu(hwnd) },
                    menu,
                    "a failed replacement must retain the attached native generation"
                );
                openapp_platform_services::menu::registry::register_menu_bar(id, def.clone());
                let file = unsafe { GetSubMenu(menu, 0) };
                assert_eq!(unsafe { GetMenuItemCount(Some(file)) }, 5);
                assert_eq!(text(file, 0), "&Run 空\tCtrl+N");
                let command = unsafe { GetMenuItemID(file, 0) } as usize;
                let copy = unsafe { GetMenuItemID(file, 1) } as usize;
                send(hwnd, WM_COMMAND, command, 0);
                send(hwnd, WM_COMMAND, command, 0);
                assert_eq!(
                    runs.get(),
                    0,
                    "the synchronous WndProc must never invoke user code"
                );
                SignalRuntime::flush();
                pump_pending_menu_actions();
                assert_eq!(runs.get(), 0, "keyed activation waits for Event delivery");
                pump_pending_menu_actions();
                SignalRuntime::flush();
                assert_eq!(
                    runs.get(),
                    1,
                    "one action per completed flush, including subscriber re-entry"
                );
                pump_pending_menu_actions();
                SignalRuntime::flush();
                assert_eq!(runs.get(), 2);
                send(hwnd, WM_COMMAND, (1 << 16) | command, 0); // accelerator source is not a menu.
                send(hwnd, WM_COMMAND, command, 1); // control notification is not a menu.
                SignalRuntime::flush();
                pump_pending_menu_actions();
                assert_eq!(runs.get(), 2);
                send(hwnd, WM_COMMAND, copy, 0);
                assert!(openapp_platform_services::take_pending_menu_roles().is_empty());
                SignalRuntime::flush();
                pump_pending_menu_actions();
                assert_eq!(
                    openapp_platform_services::take_pending_menu_roles(),
                    [MenuRole::Copy]
                );
                // A queued command is revalidated against the current reactive gate.
                send(hwnd, WM_COMMAND, command, 0);
                enabled.set(false);
                pump_pending_menu_actions();
                assert_eq!(runs.get(), 2);
                SignalRuntime::flush();
                assert!(
                    !unsafe { IsMenu(menu) }.as_bool(),
                    "the immediately replaced tree must be destroyed"
                );
                // All native state follows reactive writes, including dynamic rows.
                checked.set(true);
                title.set("&Changed 🦀".into());
                dynamic.set(vec![
                    MenuItem::disabled("new recent"),
                    MenuItem::disabled("second"),
                ]);
                SignalRuntime::flush();
                let updated = unsafe { GetMenu(hwnd) };
                let updated_file = unsafe { GetSubMenu(updated, 0) };
                assert_eq!(text(updated_file, 0), "&Changed 🦀\tCtrl+N");
                let flags = unsafe { GetMenuState(updated_file, 0, MF_BYPOSITION) };
                assert_ne!(flags & MF_GRAYED.0, 0);
                assert_ne!(flags & MF_CHECKED.0, 0);
                assert_eq!(
                    unsafe { GetMenuItemCount(Some(GetSubMenu(updated_file, 4))) },
                    2
                );

                send(hwnd, WM_COMMAND, command, 0);
                SignalRuntime::flush();
                pump_pending_menu_actions();
                assert_eq!(
                    runs.get(),
                    2,
                    "retired identifiers must not select a new generation"
                );
                // Native tracking retains the attached tree until the nested menu loop exits.
                send(hwnd, WM_ENTERMENULOOP, 0, 0);
                enabled.set(true);
                SignalRuntime::flush();
                assert_eq!(unsafe { GetMenu(hwnd) }, updated);
                send(hwnd, WM_INITMENUPOPUP, updated_file.0 as usize, 0);
                assert_eq!(
                    unsafe { GetMenuState(updated_file, 0, MF_BYPOSITION) } & MF_GRAYED.0,
                    0
                );
                send(hwnd, WM_EXITMENULOOP, 0, 0);
                pump_pending_menu_actions();
                assert_ne!(unsafe { GetMenu(hwnd) }, updated);
                clear_window_menu(id);
                assert!(unsafe { GetMenu(hwnd) }.0.is_null());
                assert!(!is_active(id));
                assert!(openapp_platform_services::menu::registry::has_menu_bar(id));
                // Dropping the native generation cancels its queued work and owned effects.
                send(hwnd, WM_COMMAND, command, 0);
                SignalRuntime::flush();
                pump_pending_menu_actions();
                assert_eq!(runs.get(), 2);
                register_menu_window(handle).unwrap();
                openapp_platform_services::set_menu_bar(id, &def).unwrap();
                self.handle = Some(handle.clone());
            }
            fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
                EventResult::Ignored
            }
            fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: openapp_geo::Size) {}
            fn about_to_wait(&mut self) -> NextWake {
                if !self.popup_tested {
                    self.popup_tested = true;
                    let handle = self.handle.as_ref().unwrap();
                    let hwnd = handle.hwnd().unwrap();
                    let capture = std::env::var_os("OPENAPP_MENU_CAPTURE_MANIFEST");
                    if let Some(path) = &capture {
                        std::fs::write(path, format!("{} {}", std::process::id(), hwnd)).unwrap();
                    }
                    let popup_seen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                    let seen = popup_seen.clone();
                    let owner_thread =
                        unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
                    let observe = std::thread::spawn(move || {
                        let deadline = std::time::Instant::now() + Duration::from_secs(3);
                        unsafe extern "system" fn enumerate(
                            window: HWND,
                            data: LPARAM,
                        ) -> windows::core::BOOL {
                            // SAFETY: bounded synchronous EnumWindows call owns this tuple and class output.
                            let (thread, seen) = unsafe { &mut *(data.0 as *mut (u32, bool)) };
                            let mut name = [0u16; 32];
                            if unsafe { GetWindowThreadProcessId(window, None) } == *thread
                                && unsafe { GetClassNameW(window, &mut name) } == 6
                                && name[..6] == [35, 51, 50, 55, 54, 56]
                            {
                                *seen = true;
                            }
                            windows::core::BOOL(1)
                        }
                        while std::time::Instant::now() < deadline {
                            let mut data = (owner_thread, false);
                            // SAFETY: synchronous enumeration, local tuple valid until return; read-only own-thread identification.
                            unsafe {
                                EnumWindows(Some(enumerate), LPARAM(&mut data as *mut _ as isize))
                                    .unwrap();
                            }
                            if data.1 {
                                seen.store(true, std::sync::atomic::Ordering::SeqCst);
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        std::thread::sleep(if capture.is_some() {
                            Duration::from_secs(2)
                        } else {
                            Duration::from_millis(40)
                        });
                        // SAFETY: cancel only this test's known live popup owner, never another app/menu.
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
                    let chosen = Rc::new(Cell::new(0));
                    let count = chosen.clone();
                    let popup_selections = Event::new();
                    let _popup_subscription = popup_selections.subscribe(move |id: &ActionId| {
                        assert_eq!(
                            id,
                            &ActionId::from("native-popup.enabled"),
                            "disabled popup row selected"
                        );
                        let mut state = (
                            unsafe { windows::Win32::System::Threading::GetCurrentThreadId() },
                            false,
                        );
                        unsafe extern "system" fn find(
                            window: HWND,
                            data: LPARAM,
                        ) -> windows::core::BOOL {
                            let (thread, found) = unsafe { &mut *(data.0 as *mut (u32, bool)) };
                            let mut name = [0u16; 32];
                            if unsafe { GetWindowThreadProcessId(window, None) } == *thread
                                && unsafe { GetClassNameW(window, &mut name) } == 6
                                && name[..6] == [35, 51, 50, 55, 54, 56]
                            {
                                *found = true;
                            }
                            windows::core::BOOL(1)
                        }
                        // SAFETY: bounded synchronous own-thread popup query, no callback dispatch.
                        unsafe {
                            EnumWindows(Some(find), LPARAM(&mut state as *mut _ as isize)).unwrap();
                        }
                        assert!(
                            !state.1,
                            "user callback must run after the native tracking window is destroyed"
                        );
                        count.set(count.get() + 1);
                    });
                    let items = [
                        openapp_platform_services::windows::context_menu::NativeContextItem {
                            label: "Native popup 空".into(),
                            shortcut: None,
                            enabled: true,
                            item: MenuItem::item(
                                "Native popup 空",
                                None,
                                "native-popup.enabled",
                                popup_selections.clone(),
                            ),
                        },
                        openapp_platform_services::windows::context_menu::NativeContextItem {
                            label: "Disabled row".into(),
                            shortcut: None,
                            enabled: false,
                            item: MenuItem::item(
                                "Disabled row",
                                None,
                                "native-popup.disabled",
                                popup_selections,
                            )
                            .enabled_when(Signal::new(false)),
                        },
                    ];
                    openapp_platform_services::windows::context_menu::show_native_context_menu(
                        handle,
                        openapp_geo::Point::new(20.0, 30.0),
                        &items,
                    )
                    .unwrap();
                    observe.join().unwrap();
                    assert!(
                        popup_seen.load(std::sync::atomic::Ordering::SeqCst),
                        "the OS must display a real owned #32768 popup"
                    );
                    assert_eq!(chosen.get(), 0, "cancel must not invoke a row");
                    assert!(
                        openapp_platform_services::context_menu::take_native_context_items()
                            .is_empty(),
                        "cancellation queues no canonical item"
                    );
                    // Address keyboard messages only to this owner, with a bounded cancellation fallback.
                    let owner = hwnd;
                    let select = std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(70));
                        unsafe {
                            PostMessageW(
                                Some(HWND(owner as *mut _)),
                                WM_KEYDOWN,
                                WPARAM(0x28),
                                LPARAM(0),
                            )
                            .unwrap();
                            PostMessageW(
                                Some(HWND(owner as *mut _)),
                                WM_KEYDOWN,
                                WPARAM(0x0d),
                                LPARAM(0),
                            )
                            .unwrap();
                        }
                        std::thread::sleep(Duration::from_millis(250));
                        unsafe {
                            PostMessageW(
                                Some(HWND(owner as *mut _)),
                                WM_CANCELMODE,
                                Default::default(),
                                Default::default(),
                            )
                            .unwrap();
                        }
                    });
                    openapp_platform_services::windows::context_menu::show_native_context_menu(
                        handle,
                        openapp_geo::Point::new(20.0, 30.0),
                        &items,
                    )
                    .unwrap();
                    select.join().unwrap();
                    assert_eq!(
                        chosen.get(),
                        0,
                        "selection queues data until the post-tracking drain"
                    );
                    let selected =
                        openapp_platform_services::context_menu::take_native_context_items();
                    assert_eq!(selected.len(), 1);
                    assert!(selected[0].activate());
                    SignalRuntime::flush();
                    assert_eq!(
                    chosen.get(),
                    1,
                    "native keyboard selection must deliver one callback after tracking returns"
                );
                    assert!(
                        openapp_platform_services::windows::context_menu::show_native_context_menu(
                            handle,
                            openapp_geo::Point::new(f32::NAN, 0.0),
                            &items
                        )
                        .is_err()
                    );
                    assert!(
                        is_active(handle.id()),
                        "popup cancellation must retain the native bar"
                    );
                }
                self.completed.set(true);
                openapp_platform::request_quit();
                NextWake::Idle
            }
        }
        openapp_platform::allow_event_loop_off_main_thread_for_test();
        let config = WindowConfig::default()
            .title("svc-19 owned native menu")
            .backend(openapp_platform::Backend::Softbuffer);
        let completed = Rc::new(Cell::new(false));
        openapp_platform::run_app_pumped(
            config,
            Probe {
                handle: None,
                popup_tested: false,
                completed: completed.clone(),
            },
            8,
            Duration::from_millis(10),
        )
        .unwrap();
        assert!(
            completed.get(),
            "native popup selection and cancellation must complete before loop exit"
        );
    });
}
