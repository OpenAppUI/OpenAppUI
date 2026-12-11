//! lplat-01: native handle decisions are exercised on every test host.

use openapp_platform::linux::window_handle::{
    portal_parent_identifier, wayland_surface_from_raw_handle, x11_window_from_raw_handle,
};
use std::num::{NonZeroIsize, NonZeroU32};
use std::ptr::NonNull;
use winit::raw_window_handle::{
    AppKitWindowHandle, RawWindowHandle, WaylandWindowHandle, Win32WindowHandle, XcbWindowHandle,
    XlibWindowHandle,
};

#[test]
fn xlib_and_xcb_extract_exact_ids_and_hex_portal_parents() {
    for raw in [
        RawWindowHandle::Xlib(XlibWindowHandle::new(0x1234)),
        RawWindowHandle::Xcb(XcbWindowHandle::new(NonZeroU32::new(0x1234).unwrap())),
    ] {
        assert_eq!(x11_window_from_raw_handle(raw), Some(0x1234));
        assert_eq!(portal_parent_identifier(raw).as_deref(), Some("x11:1234"));
        assert_eq!(wayland_surface_from_raw_handle(raw), None);
    }
}

#[test]
fn portal_ids_use_lowercase_hex_without_a_pointer_prefix() {
    let raw = RawWindowHandle::Xlib(XlibWindowHandle::new(0xabcd));
    assert_eq!(portal_parent_identifier(raw).as_deref(), Some("x11:abcd"));
}

#[test]
fn wayland_surface_is_preserved_but_never_used_as_a_portal_token() {
    let surface: NonNull<std::ffi::c_void> = NonNull::dangling();
    let raw = RawWindowHandle::Wayland(WaylandWindowHandle::new(surface));
    assert_eq!(wayland_surface_from_raw_handle(raw), Some(surface));
    assert_eq!(x11_window_from_raw_handle(raw), None);
    assert_eq!(portal_parent_identifier(raw), None);
}

#[test]
fn foreign_handles_and_zero_xlib_ids_are_refused() {
    for raw in [
        RawWindowHandle::Xlib(XlibWindowHandle::new(0)),
        RawWindowHandle::Win32(Win32WindowHandle::new(NonZeroIsize::new(0x1234).unwrap())),
        RawWindowHandle::AppKit(AppKitWindowHandle::new(NonNull::dangling())),
    ] {
        assert_eq!(x11_window_from_raw_handle(raw), None);
        assert_eq!(wayland_surface_from_raw_handle(raw), None);
        assert_eq!(portal_parent_identifier(raw), None);
    }
}

#[cfg(feature = "__test-support")]
#[test]
fn registry_less_window_accessors_return_none() {
    let handle = openapp_platform::window::empty_window_handle_for_test_support(
        openapp_platform::WindowId::MAIN,
    );
    assert_eq!(handle.x11_window(), None);
    assert_eq!(handle.wayland_surface(), None);
}

// LNX-HANDLES (lplat-01): the native arm needs a Linux display; pure decisions above run everywhere.
#[cfg(all(target_os = "linux", feature = "__test-support"))]
mod live {
    use openapp_geo::Size;
    use openapp_paint::Painter;
    use openapp_platform::{
        App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
    };

    struct Probe {
        handles_checked: bool,
    }

    impl App for Probe {
        fn window_created(&mut self, _: WindowId, _: &WindowConfig, handle: &WindowHandle) {
            let wayland = openapp_env::configured("WAYLAND_DISPLAY")
                || openapp_env::configured("WAYLAND_SOCKET");
            if wayland {
                assert!(
                    handle.wayland_surface().is_some(),
                    "live Wayland surface must resolve"
                );
                assert_eq!(handle.x11_window(), None);
            } else {
                assert!(
                    handle.x11_window().is_some_and(|id| id != 0),
                    "live X11 ID must resolve"
                );
                assert_eq!(handle.wayland_surface(), None);
            }
            self.handles_checked = true;
        }

        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }

        fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {
            assert!(
                self.handles_checked,
                "the native callback must validate before exit"
            );
            // Same isolated nextest-process convention as window_smoke.rs.
            std::process::exit(0);
        }

        fn about_to_wait(&mut self) -> NextWake {
            NextWake::Soon
        }
    }

    // IGNORE: lplat-01 native verification requires Xvfb or headless Weston.
    #[test]
    #[ignore = "requires a Linux display: xvfb-run or scripts/with_headless_weston.sh"]
    fn native_window_accessors_resolve_the_active_backend() {
        openapp_platform::allow_event_loop_off_main_thread_for_test();
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(10));
            eprintln!("lplat-01 native handle watchdog fired");
            std::process::exit(2);
        });
        let config = WindowConfig::default()
            .title("lplat-01 native handles")
            .size(Size {
                width: 320.0,
                height: 240.0,
            });
        openapp_platform::run_app(
            config,
            Probe {
                handles_checked: false,
            },
        )
        .expect("run native handle probe");
        panic!("the probe must validate a native window and draw before returning");
    }
}
