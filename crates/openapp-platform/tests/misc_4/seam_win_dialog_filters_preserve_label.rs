//! plat-04: preserve filter labels and skip unusable empty extension groups.
use openapp_platform::dialog::{rfd_filter_specs, FileDialog};
#[test]
fn filters_preserve_label_order_and_extension_spelling() {
    let dialog = FileDialog::new()
        .add_filter("Text documents", &["txt", "md"])
        .add_filter("Empty", &[])
        .add_filter("Images", &["png", "jpg"]);
    assert_eq!(
        rfd_filter_specs(&dialog),
        vec![
            (
                "Text documents".to_owned(),
                vec!["txt".to_owned(), "md".to_owned()]
            ),
            (
                "Images".to_owned(),
                vec!["png".to_owned(), "jpg".to_owned()]
            ),
        ]
    );
    assert!(rfd_filter_specs(&FileDialog::new()).is_empty());
}

#[cfg(all(windows, feature = "__test-support"))]
mod live {
    use super::*;
    use openapp_geo::Size;
    use openapp_paint::Painter;
    use openapp_platform::{
        App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
    };
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, IsWindowEnabled, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
        KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VK_A, VK_CONTROL, VK_ESCAPE, VK_RETURN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, EnumThreadWindows, GetClassNameW, GetDlgCtrlID, GetForegroundWindow,
        GetGUIThreadInfo, GetWindow, IsChild, IsWindowVisible, PostMessageW, SendMessageW,
        GUITHREADINFO, GW_OWNER, WM_COMMAND, WM_GETTEXT, WM_NEXTDLGCTL,
    };

    // Enumeration is confined to this test's owner thread. The callback only
    // collects handles, and the later selector requires our unique title/class.
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: EnumThreadWindows synchronously uses the passed local Vec.
        unsafe {
            (&mut *(data.0 as *mut Vec<HWND>)).push(hwnd);
        }
        BOOL(1)
    }
    #[derive(Clone)]
    enum Action {
        Cancel,
        Escape,
        Select(PathBuf),
    }
    fn drive_own_dialog(
        owner_thread: u32,
        title: String,
        expected_parent: isize,
        action: Action,
    ) -> std::thread::JoinHandle<bool> {
        std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let mut observed = false;
            while std::time::Instant::now() < deadline {
                let mut handles = Vec::new();
                // SAFETY: collection is synchronous; Vec outlives the call.
                unsafe {
                    let _ = EnumThreadWindows(
                        owner_thread,
                        Some(collect),
                        LPARAM(&mut handles as *mut Vec<HWND> as isize),
                    );
                }
                for hwnd in handles {
                    let mut text = [0u16; 512];
                    let mut class = [0u16; 32];
                    // SAFETY: writable arrays; the APIs respect their lengths.
                    let class_length = unsafe { GetClassNameW(hwnd, &mut class) };
                    // Do not send WM_GETTEXT to the owner window while it may
                    // be joining this worker. Only a real modal dialog pumps it.
                    if String::from_utf16_lossy(&class[..class_length as usize]) != "#32770" {
                        continue;
                    }
                    // SAFETY: the buffer stays alive until native processing
                    // finishes. The test's process watchdog bounds a stuck call.
                    let length = unsafe {
                        SendMessageW(
                            hwnd,
                            WM_GETTEXT,
                            Some(WPARAM(text.len())),
                            Some(LPARAM(text.as_mut_ptr() as isize)),
                        )
                    }
                    .0 as usize;
                    if length == 0 {
                        continue;
                    }
                    if String::from_utf16_lossy(&text[..length.min(text.len())]) == title {
                        if !observed {
                            eprintln!("plat-04: observed owned native dialog {title}");
                            observed = true;
                        }
                        // SAFETY: read ownership for this test's named dialog.
                        if unsafe { GetWindow(hwnd, GW_OWNER) }
                            .ok()
                            .map(|h| h.0 as isize)
                            != Some(expected_parent)
                        {
                            return false;
                        }
                        let acted = match &action {
                            // SAFETY: only this thread's named, owned modal dialog.
                            Action::Cancel => unsafe {
                                PostMessageW(Some(hwnd), WM_COMMAND, WPARAM(2), LPARAM(0)).is_ok()
                            },
                            Action::Escape => {
                                // SAFETY: read the verified dialog's own state. The
                                // dialog is foreground with focus inside before it is
                                // shown; an Escape sent then is dropped while the
                                // dialog is still being built, and it stays open.
                                if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
                                    continue;
                                }
                                let mut info = GUITHREADINFO {
                                    cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                                    ..Default::default()
                                };
                                // SAFETY: query only this test's native owner thread.
                                if unsafe { GetGUIThreadInfo(owner_thread, &mut info) }.is_err()
                                    || (info.hwndFocus != hwnd
                                        && !unsafe { IsChild(hwnd, info.hwndFocus) }.as_bool())
                                    || unsafe { GetForegroundWindow() } != hwnd
                                {
                                    continue;
                                }
                                // SAFETY: do not alter an already held Escape/modifier.
                                if [27, 16, 17, 18]
                                    .into_iter()
                                    .any(|key| unsafe { GetAsyncKeyState(key) } < 0)
                                {
                                    continue;
                                }
                                let key = KEYBDINPUT {
                                    wVk: VK_ESCAPE,
                                    ..Default::default()
                                };
                                let inputs = [
                                    INPUT {
                                        r#type: INPUT_KEYBOARD,
                                        Anonymous: INPUT_0 { ki: key },
                                    },
                                    INPUT {
                                        r#type: INPUT_KEYBOARD,
                                        Anonymous: INPUT_0 {
                                            ki: KEYBDINPUT {
                                                dwFlags: KEYEVENTF_KEYUP,
                                                ..key
                                            },
                                        },
                                    },
                                ];
                                // SAFETY: recheck immediately before sending one paired
                                // Escape to this test's foreground modal window. Posted
                                // key messages do not traverse the Shell's keyboard filter.
                                let foreground = unsafe { GetForegroundWindow() };
                                foreground == hwnd
                                    && unsafe {
                                        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) == 2
                                    }
                            }
                            Action::Select(path) => {
                                // SAFETY: wait for the actual modal UI to be shown,
                                // rather than editing controls during construction.
                                if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
                                    continue;
                                }
                                let mut children = Vec::new();
                                // SAFETY: enumeration stays within the verified dialog.
                                unsafe {
                                    let _ = EnumChildWindows(
                                        Some(hwnd),
                                        Some(collect),
                                        LPARAM(&mut children as *mut Vec<HWND> as isize),
                                    );
                                }
                                let edit = children.into_iter().find(|child| {
                                    let mut class = [0u16; 32];
                                    // SAFETY: live child handle and bounded writable array.
                                    let count = unsafe { GetClassNameW(*child, &mut class) };
                                    let id = unsafe { GetDlgCtrlID(*child) };
                                    // Observed Open and Save use different filename
                                    // fields; reject their hidden compatibility controls.
                                    (id == 1148 || id == 1001)
                                        && String::from_utf16_lossy(&class[..count as usize])
                                            == "Edit"
                                        && unsafe { IsWindowVisible(*child) }.as_bool()
                                        && unsafe { IsWindowEnabled(*child) }.as_bool()
                                });
                                let Some(edit) = edit else { continue };
                                // SAFETY: the field belongs to this verified dialog.
                                if !unsafe { IsWindowVisible(edit) }.as_bool()
                                    || !unsafe { IsWindowEnabled(edit) }.as_bool()
                                {
                                    continue;
                                }
                                // SAFETY: focus only the verified dialog's own visible
                                // filename control, using its native dialog procedure.
                                unsafe {
                                    SendMessageW(
                                        hwnd,
                                        WM_NEXTDLGCTL,
                                        Some(WPARAM(edit.0 as usize)),
                                        Some(LPARAM(1)),
                                    );
                                }
                                let mut info = GUITHREADINFO {
                                    cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                                    ..Default::default()
                                };
                                // SAFETY: query this test's owner thread and key state.
                                if unsafe { GetGUIThreadInfo(owner_thread, &mut info) }.is_err()
                                    || info.hwndFocus != edit
                                    || [27, 16, 17, 18]
                                        .into_iter()
                                        .any(|key| unsafe { GetAsyncKeyState(key) } < 0)
                                {
                                    continue;
                                }
                                let make_input = |key| INPUT {
                                    r#type: INPUT_KEYBOARD,
                                    Anonymous: INPUT_0 { ki: key },
                                };
                                let control = KEYBDINPUT {
                                    wVk: VK_CONTROL,
                                    ..Default::default()
                                };
                                let select_all = KEYBDINPUT {
                                    wVk: VK_A,
                                    ..Default::default()
                                };
                                let mut inputs = vec![
                                    make_input(control),
                                    make_input(select_all),
                                    make_input(KEYBDINPUT {
                                        dwFlags: KEYEVENTF_KEYUP,
                                        ..select_all
                                    }),
                                    make_input(KEYBDINPUT {
                                        dwFlags: KEYEVENTF_KEYUP,
                                        ..control
                                    }),
                                ];
                                use std::os::windows::ffi::OsStrExt;
                                for unit in path.as_os_str().encode_wide() {
                                    let key = KEYBDINPUT {
                                        wScan: unit,
                                        dwFlags: KEYEVENTF_UNICODE,
                                        ..Default::default()
                                    };
                                    inputs.push(make_input(key));
                                    inputs.push(make_input(KEYBDINPUT {
                                        dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                                        ..key
                                    }));
                                }
                                let accept = KEYBDINPUT {
                                    wVk: VK_RETURN,
                                    ..Default::default()
                                };
                                inputs.push(make_input(accept));
                                inputs.push(make_input(KEYBDINPUT {
                                    dwFlags: KEYEVENTF_KEYUP,
                                    ..accept
                                }));
                                // SAFETY: guarded paired native input updates the Shell's
                                // actual filename binding. Direct WM_SETTEXT can change
                                // displayed text without updating the Save selection.
                                let foreground = unsafe { GetForegroundWindow() };
                                foreground == hwnd
                                    && unsafe {
                                        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32)
                                            == inputs.len() as u32
                                    }
                            }
                        };
                        eprintln!("plat-04: native action queued={acted}");
                        return acted;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            false
        })
    }
    struct Probe {
        window: Option<WindowHandle>,
        verified: Rc<Cell<bool>>,
        ran: bool,
        directory: PathBuf,
    }
    impl App for Probe {
        fn window_created(&mut self, _: WindowId, _: &WindowConfig, handle: &WindowHandle) {
            self.window = Some(handle.clone());
        }
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        fn on_window_close(&mut self, _: WindowId) -> bool {
            true
        }
        fn about_to_wait(&mut self) -> NextWake {
            if !self.ran {
                self.ran = true;
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    // SAFETY: read this test's native owner thread id.
                    let thread = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
                    let opened = self.directory.join("open-\u{4e2d}-\u{1f600}.txt");
                    let saved = self.directory.join("save-\u{65e5}-\u{1f600}.txt");
                    std::fs::write(&opened, b"owned Unicode open fixture").unwrap();
                    assert!(
                        !saved.exists(),
                        "save selection must not overwrite a user file"
                    );
                    for (case, save, action) in [
                        ("open-cancel", false, Action::Cancel),
                        ("save-cancel", true, Action::Cancel),
                        ("open-escape", false, Action::Escape),
                        ("save-escape", true, Action::Escape),
                        ("open-select", false, Action::Select(opened.clone())),
                        ("save-select", true, Action::Select(saved.clone())),
                    ] {
                        let title = format!("OpenApp plat-04 {} {}", std::process::id(), case);
                        let driver = drive_own_dialog(
                            thread,
                            title.clone(),
                            self.window.as_ref().unwrap().hwnd().unwrap(),
                            action.clone(),
                        );
                        let dialog = FileDialog::new()
                            .title(&title)
                            .parent(self.window.as_ref().unwrap())
                            .add_filter("Text documents", &["txt", "md"])
                            .default_name("draft.txt");
                        eprintln!("plat-04: showing owned dialog {title}");
                        let selected = if save {
                            dialog.save_file()
                        } else {
                            dialog.open_file()
                        };
                        assert!(
                            driver.join().unwrap(),
                            "the real named dialog must be driven"
                        );
                        match action {
                            Action::Cancel | Action::Escape => {
                                assert!(selected.is_none(), "{case} must return None");
                            }
                            Action::Select(expected) => {
                                assert_eq!(
                                    selected.as_ref(),
                                    Some(&expected),
                                    "{case}: exact Unicode path"
                                );
                                if save {
                                    assert!(
                                        !expected.exists(),
                                        "dialog selects a path, it does not write"
                                    );
                                    std::fs::write(&expected, b"owned Unicode save fixture")
                                        .unwrap();
                                    assert_eq!(
                                        std::fs::read(&expected).unwrap(),
                                        b"owned Unicode save fixture"
                                    );
                                } else {
                                    assert_eq!(
                                        std::fs::read(&expected).unwrap(),
                                        b"owned Unicode open fixture"
                                    );
                                }
                            }
                        }
                        eprintln!("plat-04: {case} result and file semantics verified");
                        // SAFETY: this owner thread is already STA; balance only
                        // this probe's extra COM reference before asserting S_FALSE.
                        let hr = unsafe {
                            windows::Win32::System::Com::CoInitializeEx(
                                None,
                                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                            )
                        };
                        if hr.is_ok() {
                            unsafe {
                                windows::Win32::System::Com::CoUninitialize();
                            }
                        }
                        assert_eq!(hr, windows::Win32::Foundation::S_FALSE);
                        assert_eq!(
                            openapp_platform::windows::com::current_apartment(),
                            Some(openapp_platform::windows::com::ApartmentKind::Sta)
                        );
                        eprintln!("plat-04: {case} preserves STA and S_FALSE");
                    }
                }));
                self.verified.set(result.is_ok());
                if result.is_err() {
                    eprintln!("plat-04 native dialog assertion failed");
                }
                openapp_platform::request_quit();
            }
            NextWake::Soon
        }
    }
    /// The fixture directory under its long name. `%TEMP%` may spell a
    /// folder in its 8.3 short form (`RUNNER~1`), while the Shell names a
    /// chosen file by its long form; the selection witness compares against
    /// the name the file system reports, still exactly.
    fn long_path(path: &std::path::Path) -> PathBuf {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut buffer = vec![0u16; 32_768];
        // SAFETY: `wide` is NUL-terminated and outlives the call; the
        // output buffer is this function's own and its length is passed.
        let len = unsafe {
            windows::Win32::Storage::FileSystem::GetLongPathNameW(
                windows::core::PCWSTR(wide.as_ptr()),
                Some(&mut buffer),
            )
        } as usize;
        assert!(
            len > 0 && len < buffer.len(),
            "long form of the fixture directory {path:?}"
        );
        PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len]))
    }
    #[test]
    #[ignore = "real native open/save dialogs; opt in with OPENAPP_LIVE_DIALOG=1 and --run-ignored only"]
    fn native_open_save_cancel_preserves_sta() {
        assert!(openapp_env::env_flag(
            "OPENAPP_LIVE_DIALOG",
            openapp_env::Default::Off
        ));
        openapp_platform::allow_event_loop_off_main_thread_for_test();
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(20));
            std::process::exit(2);
        });
        let verified = Rc::new(Cell::new(false));
        let directory = tempfile::Builder::new()
            .prefix("openapp-plat04-acceptance-")
            .tempdir()
            .unwrap();
        openapp_platform::run_app(
            WindowConfig::default()
                .title("plat-04 dialog owner")
                .backend(openapp_platform::Backend::Softbuffer),
            Probe {
                window: None,
                verified: verified.clone(),
                ran: false,
                directory: long_path(directory.path()),
            },
        )
        .unwrap();
        assert!(
            verified.get(),
            "real open/save Cancel, Escape, Unicode selection and COM witnesses must complete"
        );
    }
}
