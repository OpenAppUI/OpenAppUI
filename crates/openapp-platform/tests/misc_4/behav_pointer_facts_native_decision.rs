//! plat-10: one native hit/geometry decision on every host.
use openapp_geo::Point;
use openapp_platform::pointer::facts_from_native;

#[test]
fn native_hit_inside_client_grants_authority_at_logical_coordinates() {
    let facts = facts_from_native(true, (10.0, 20.0), (100.0, 80.0), 2.0).unwrap();
    assert_eq!(facts.position, Some(Point::new(5.0, 10.0)));
    assert!(facts.present && facts.authority);
    assert!(!facts.gesture_authority);
    assert_eq!(facts.generation, 0);
}

#[test]
fn foreign_hit_and_outside_client_do_not_grant_authority() {
    for (hit, local) in [
        (false, (10.0, 20.0)),
        (true, (-1.0, 20.0)),
        (true, (100.0, 20.0)),
        (true, (10.0, 80.0)),
    ] {
        let facts = facts_from_native(hit, local, (100.0, 80.0), 2.0).unwrap();
        assert!(!facts.present && !facts.authority);
        assert!(
            facts.position.is_some(),
            "outside remains a known coordinate"
        );
    }
}

#[test]
fn invalid_geometry_and_unrepresentable_logical_coordinates_are_unknown() {
    for (local, client, scale) in [
        ((f64::NAN, 0.0), (100.0, 80.0), 1.0),
        ((0.0, f64::INFINITY), (100.0, 80.0), 1.0),
        ((0.0, 0.0), (f64::NAN, 80.0), 1.0),
        ((0.0, 0.0), (100.0, -1.0), 1.0),
        ((0.0, 0.0), (100.0, 80.0), 0.0),
        ((0.0, 0.0), (100.0, 80.0), f64::INFINITY),
        ((f64::MAX, 0.0), (100.0, 80.0), 1.0),
    ] {
        assert!(facts_from_native(true, local, client, scale).is_none());
    }
}

#[test]
fn fractional_scale_and_zero_area_do_not_fabricate_presence() {
    let facts = facts_from_native(true, (15.0, 30.0), (100.0, 80.0), 1.5).unwrap();
    assert_eq!(facts.position, Some(Point::new(10.0, 20.0)));
    let empty = facts_from_native(true, (0.0, 0.0), (0.0, 0.0), 1.0).unwrap();
    assert!(!empty.present && !empty.authority);
}

#[cfg(all(windows, feature = "__test-support"))]
mod live {
    use openapp_platform::{
        App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
    };
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetCursorPos, IsWindowVisible, SetCursorPos, SetForegroundWindow,
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    };

    struct RestoreCursor(POINT);
    impl Drop for RestoreCursor {
        fn drop(&mut self) {
            // SAFETY: restore the original valid desktop cursor coordinates.
            unsafe {
                let _ = SetCursorPos(self.0.x, self.0.y);
            }
        }
    }
    struct Probe {
        window: Option<WindowHandle>,
        painted: bool,
    }
    impl Probe {
        fn verify_visible_client(&self) {
            let handle = self.window.as_ref().expect("created probe");
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let hwnd = HWND(handle.hwnd().expect("registered HWND") as *mut core::ffi::c_void);
                // plat-02 calls window_created while hidden. Sampling in that
                // hook correctly finds no topmost hit; wait for the real show
                // and first paint, rather than weakening pointer authority.
                assert!(
                    unsafe { IsWindowVisible(hwnd) }.as_bool(),
                    "pointer fixture must be shown before sampling"
                );
                let mut original = POINT::default();
                let mut client = RECT::default();
                // SAFETY: query the live probe and save the cursor before this
                // scoped witness moves it exclusively to our client rectangle.
                unsafe {
                    GetCursorPos(&mut original).unwrap();
                    GetClientRect(hwnd, &mut client).unwrap();
                }
                let _restore = RestoreCursor(original);
                let center = POINT {
                    x: client.right / 2,
                    y: client.bottom / 2,
                };
                let mut screen = center;
                // SAFETY: retained HWND owns this client point. The guard restores
                // the original cursor on normal return and assertion unwinding.
                unsafe {
                    assert!(ClientToScreen(hwnd, &mut screen).as_bool());
                    // Only this owned probe is raised, and its process exits
                    // immediately after the scoped cursor guard restores.
                    SetWindowPos(
                        hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    )
                    .unwrap();
                    let _ = SetForegroundWindow(hwnd);
                    SetCursorPos(screen.x, screen.y).unwrap();
                }
                let facts = handle
                    .sample_native_pointer_for_test()
                    .expect("real native sample, no event fallback");
                assert!(
                    facts.present && facts.authority,
                    "native topmost hit must grant authority: {facts:?}"
                );
                let position = facts.position.unwrap();
                let scale = handle.scale_factor();
                assert!((position.x - center.x as f32 / scale).abs() < 0.01);
                assert!((position.y - center.y as f32 / scale).abs() < 0.01);
            }));
            std::process::exit(if outcome.is_ok() { 0 } else { 1 });
        }
    }
    impl App for Probe {
        fn window_created(&mut self, _: WindowId, _: &WindowConfig, handle: &WindowHandle) {
            self.window = Some(handle.clone());
        }
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn openapp_paint::Painter, _: openapp_geo::Size) {
            self.painted = true;
        }
        fn about_to_wait(&mut self) -> NextWake {
            if self.painted {
                self.verify_visible_client();
            }
            NextWake::Soon
        }
        fn on_window_close(&mut self, _: WindowId) -> bool {
            true
        }
    }
    #[test]
    #[ignore = "live Windows desktop; temporarily moves cursor into own probe and restores it"]
    fn native_hwnd_sampler_observes_the_real_topmost_client_hit() {
        openapp_platform::allow_event_loop_off_main_thread_for_test();
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(10));
            std::process::exit(2);
        });
        openapp_platform::run_app(
            WindowConfig::default()
                .title("plat-10 pointer sampler probe")
                .backend(openapp_platform::Backend::Softbuffer),
            Probe {
                window: None,
                painted: false,
            },
        )
        .expect("native probe starts");
        panic!("probe returned without checking native sampling");
    }
}
