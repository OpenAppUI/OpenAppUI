//! Windows-port Wave 2 (plat-01): the `HWND` accessor beside `ns_view_ptr`.
//!
//! `WindowHandle::hwnd` resolves the registry's winit window and delegates
//! to `openapp_platform::windows::window_handle::hwnd_from_winit`, whose
//! load-bearing decision — `RawWindowHandle::Win32(h) => Some(h.hwnd)`,
//! anything else `None` — is hoisted into `hwnd_from_raw_handle` and driven
//! here WITHOUT a live event loop, on every host. This mirrors the macOS
//! `ns_view_ptr_from_raw_handle` witness (P4.9.5 / ax-mac-2 T2): a real
//! `winit::Window` is main-thread-only and unreachable under `cargo test`,
//! a `RawWindowHandle` VALUE is a plain constructor call.
//!
//! The live arm (real window, `IsWindow` on the resolved handle) needs a
//! Windows desktop and the explicit __test-support off-main-thread opt-in.
//! Run it with `--ignored`; it is step 21 of the acceptance protocol
//! (`docs/build/windows-port/ACCEPTANCE.md`).
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 2, plat-01).

use std::num::NonZeroIsize;
use std::ptr::NonNull;

use openapp_platform::windows::window_handle::hwnd_from_raw_handle;
#[cfg(feature = "__test-support")]
use openapp_platform::WindowId;
use winit::raw_window_handle::{AppKitWindowHandle, RawWindowHandle, Win32WindowHandle};

/// The Win32 arm returns the numeric HWND exactly as carried by the handle.
#[test]
fn win32_handle_yields_its_hwnd_value() {
    let hwnd = NonZeroIsize::new(0x1234).unwrap();
    let raw = RawWindowHandle::Win32(Win32WindowHandle::new(hwnd));
    assert_eq!(hwnd_from_raw_handle(raw), Some(0x1234));
}

/// The Win32 arm does not depend on the optional `hinstance` field.
#[test]
fn win32_handle_with_hinstance_still_yields_hwnd() {
    let mut handle = Win32WindowHandle::new(NonZeroIsize::new(0x5678).unwrap());
    handle.hinstance = NonZeroIsize::new(0x9abc);
    assert_eq!(
        hwnd_from_raw_handle(RawWindowHandle::Win32(handle)),
        Some(0x5678)
    );
}

/// A non-Win32 handle (the macOS shape) yields `None` — the expected outcome
/// for platform-neutral callers on every other host, not an error.
#[test]
fn appkit_handle_yields_none() {
    let view: NonNull<std::ffi::c_void> = NonNull::dangling();
    let raw = RawWindowHandle::AppKit(AppKitWindowHandle::new(view));
    assert_eq!(hwnd_from_raw_handle(raw), None);
}

/// A handle with no live window behind it (minted pre-creation / post-close)
/// resolves to `None` through the public accessor on every host.
#[cfg(feature = "__test-support")]
#[test]
fn registry_less_window_handle_resolves_to_none() {
    let handle = openapp_platform::window::empty_window_handle_for_test_support(WindowId::MAIN);
    assert_eq!(handle.hwnd(), None);
    // The macOS sibling keeps its own contract on the same handle.
    assert!(handle.ns_view_ptr().is_none());
}

/// Live arm: a real window's `hwnd()` is `Some` and names a window the OS
/// recognises. The __test-support opt-in permits libtest's owner thread to build
/// the loop. Requires a real desktop, hence `--ignored`; acceptance step 21.
#[cfg(all(windows, feature = "__test-support"))]
mod live {
    use openapp_geo::Size;
    use openapp_paint::Painter;
    use openapp_platform::{
        run_app, App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
    };

    struct HwndProbe;

    impl App for HwndProbe {
        fn window_created(&mut self, _: WindowId, _: &WindowConfig, handle: &WindowHandle) {
            let Some(hwnd) = handle.hwnd() else {
                eprintln!("plat-01 live: WindowHandle::hwnd() returned None for a live window");
                std::process::exit(3);
            };
            // SAFETY: `IsWindow` only inspects the handle table; an invalid
            // value yields FALSE rather than UB.
            let recognised = unsafe {
                windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(
                    windows::Win32::Foundation::HWND(hwnd as *mut core::ffi::c_void),
                ))
            }
            .as_bool();
            if !recognised {
                eprintln!("plat-01 live: IsWindow({hwnd:#x}) is FALSE");
                std::process::exit(4);
            }
            std::process::exit(0);
        }
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        fn about_to_wait(&mut self) -> NextWake {
            NextWake::Soon
        }
        fn on_window_close(&mut self, _: WindowId) -> bool {
            true
        }
    }

    #[test]
    #[ignore = "real Windows desktop required; run with __test-support and --ignored (acceptance step 21)"]
    fn live_window_hwnd_is_recognised_by_the_os() {
        openapp_platform::allow_event_loop_off_main_thread_for_test();
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(10));
            eprintln!("plat-01 live watchdog fired — winit did not exit");
            std::process::exit(2);
        });
        let config = WindowConfig::default()
            .title("plat-01 hwnd probe")
            .size(Size {
                width: 320.0,
                height: 240.0,
            });
        run_app(config, HwndProbe).expect("native HWND probe starts");
        panic!("native HWND probe returned without verifying its registered window");
    }
}
