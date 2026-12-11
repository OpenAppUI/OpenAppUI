//! Run on a graphical macOS desktop, keeping the pointer stationary:
//! cargo run -p openapp-platform --features __test-support --example pointer_native_probe
//! Uses the same pumped native loop as xtask's window-handle probes.
//! Opens two windows briefly; proves native coordinate refresh after moving a
//! window and live/dead/recreated sink availability. It does not certify visual
//! cursor shape, application reactivation, DPI transitions, or captured-outside ownership.
//! Also validates stationary entry/reacquisition and focus/pointer disagreement.

/// Compare the actual system cursor's image and hotspot with AppKit's
/// crosshair. This observes OS cursor metadata, not a framework callback.
#[cfg(all(target_os = "macos", feature = "__test-support"))]
#[allow(unsafe_code)]
fn native_system_cursor_is_crosshair() -> Option<bool> {
    use objc2::{class, msg_send, runtime::AnyObject};
    use objc2_foundation::NSPoint;
    // SAFETY: Native probe runs on the AppKit main thread. Returned objects
    // are autoreleased AppKit objects consumed synchronously in this call.
    unsafe {
        let current: *mut AnyObject = msg_send![class!(NSCursor), currentSystemCursor];
        if current.is_null() {
            return None;
        }
        let expected: *mut AnyObject = msg_send![class!(NSCursor), crosshairCursor];
        let actual_image: *mut AnyObject = msg_send![current, image];
        let expected_image: *mut AnyObject = msg_send![expected, image];
        let actual_data: *mut AnyObject = msg_send![actual_image, TIFFRepresentation];
        let expected_data: *mut AnyObject = msg_send![expected_image, TIFFRepresentation];
        if actual_data.is_null() || expected_data.is_null() {
            return None;
        }
        let equal: bool = msg_send![actual_data, isEqualToData: expected_data];
        let actual_hotspot: NSPoint = msg_send![current, hotSpot];
        let expected_hotspot: NSPoint = msg_send![expected, hotSpot];
        Some(equal && actual_hotspot == expected_hotspot)
    }
}

/// Establish the native foreground precondition; never moves the pointer.
#[cfg(all(target_os = "macos", feature = "__test-support"))]
#[allow(unsafe_code)]
fn native_focus_and_order(handle: &openapp_platform::WindowHandle) {
    use objc2::{class, msg_send, runtime::AnyObject};
    let view = handle.ns_view_ptr().expect("live AppKit view");
    // SAFETY: Main-thread probe owns the live winit window. Public AppKit
    // activation/order calls establish native visibility before sampling.
    unsafe {
        let view = &*(view as *const AnyObject);
        let window: *mut AnyObject = msg_send![view, window];
        assert!(!window.is_null());
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, activateIgnoringOtherApps: true];
        let _: () = msg_send![window, makeKeyAndOrderFront: std::ptr::null::<AnyObject>()];
        let _: () = msg_send![window, orderFrontRegardless];
    }
}

#[cfg(not(all(target_os = "macos", feature = "__test-support")))]
fn main() {
    eprintln!("This native probe requires macOS and --features __test-support");
    std::process::exit(2);
}

#[cfg(all(target_os = "macos", feature = "__test-support"))]
fn main() {
    use openapp_geo::{Point, Size};
    use openapp_platform::{
        App, CursorIcon, EventResult, NextWake, PointerFacts, UiEvent, WindowConfig, WindowHandle,
        WindowId,
    };
    use std::time::{Duration, Instant};

    #[derive(Default)]
    struct Probe {
        ticks: u32,
        main: Option<WindowHandle>,
        replacement: Option<WindowHandle>,
        original: Option<WindowHandle>,
        facts: Option<PointerFacts>,
        before: Option<Point>,
        stage: u8,
        stage_ready_at: Option<Instant>,
        under_pointer_origin: Option<Point>,
        entry_generation: u64,
        verified: bool,
        replaced: bool,
    }
    impl App for Probe {
        fn draw(&mut self, _: WindowId, _: &mut dyn openapp_paint::Painter, _: Size) {}
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn window_created(&mut self, id: WindowId, _: &WindowConfig, handle: &WindowHandle) {
            if id == WindowId::MAIN {
                self.main = Some(handle.clone());
            } else {
                self.replacement = Some(handle.clone());
            }
        }
        fn pointer_facts_changed(&mut self, id: WindowId, facts: PointerFacts) {
            if id == WindowId::MAIN {
                self.facts = Some(facts);
            }
        }
        fn about_to_wait(&mut self) -> NextWake {
            self.ticks += 1;
            if let Some(at) = self.stage_ready_at {
                if Instant::now() < at {
                    return NextWake::At(at);
                }
            }
            match self.stage {
                0 => {
                    if let (Some(handle), Some(facts)) = (&self.main, self.facts) {
                        native_focus_and_order(handle);
                        let pos = facts.position.expect("native sampler coordinates");
                        let origin = handle.outer_position().unwrap();
                        assert!(handle.try_set_cursor_icon(CursorIcon::Crosshair));
                        let scales = handle.native_monitor_scales_for_test_support();
                        eprintln!("NATIVE monitor scale factors: {scales:?}");
                        let mixed = scales.iter().any(|scale| {
                            scales
                                .first()
                                .is_some_and(|first| (scale - first).abs() > 0.01)
                        });
                        eprintln!("UNVERIFIED physical DPI transition (mixed-scale monitors available: {mixed}); no simulated DPI transition counts as native coverage");
                        self.before = Some(pos);
                        handle.set_native_outer_position_for_test_support(Point::new(
                            origin.x + 40.0,
                            origin.y + 30.0,
                        ));
                        self.stage = 1;
                    }
                }
                1 => {
                    let before = self.before.unwrap();
                    let after = self.facts.unwrap().position.unwrap();
                    assert!(
                        (before.x - after.x - 40.0).abs() < 2.0
                            && (before.y - after.y - 30.0).abs() < 2.0,
                        "native window delta: {before:?} -> {after:?}; keep pointer still"
                    );
                    eprintln!("PASS native movement refreshes logical coordinates");
                    let handle = self.main.as_ref().unwrap();
                    let origin = handle.outer_position().unwrap();
                    let under = Point::new(origin.x + after.x - 100.0, origin.y + after.y - 80.0);
                    self.under_pointer_origin = Some(under);
                    native_focus_and_order(handle);
                    handle.set_native_outer_position_for_test_support(under);
                    self.stage = 2;
                }
                2 => {
                    assert_eq!(self.main.as_ref().unwrap().native_has_focus_for_test_support(), Some(true),
                        "native foreground precondition must complete before checking pointer presence");
                    let facts = self.facts.unwrap();
                    assert!(facts.present && facts.authority,
                        "moving window beneath stationary pointer must acquire native authority: {facts:?}; keep pointer in desktop content area");
                    assert!(self
                        .main
                        .as_ref()
                        .unwrap()
                        .try_set_cursor_icon(CursorIcon::Crosshair));
                    match native_system_cursor_is_crosshair() {
                        Some(true) => {
                            eprintln!("PASS native system cursor image and hotspot match Crosshair")
                        }
                        Some(false) => {
                            panic!("native system cursor does not match requested Crosshair")
                        }
                        None => eprintln!("UNVERIFIED native system cursor metadata unavailable"),
                    }
                    self.entry_generation = facts.generation;
                    eprintln!("PASS stationary entry acquires native authority");
                    let origin = self.under_pointer_origin.unwrap();
                    let away_x = if origin.x > 400.0 {
                        origin.x - 400.0
                    } else {
                        origin.x + 400.0
                    };
                    self.main
                        .as_ref()
                        .unwrap()
                        .set_native_outer_position_for_test_support(Point::new(away_x, origin.y));
                    self.stage = 3;
                }
                3 => {
                    let facts = self.facts.unwrap();
                    assert!(
                        !facts.present && !facts.authority,
                        "moving away loses native surface authority: {facts:?}"
                    );
                    self.main
                        .as_ref()
                        .unwrap()
                        .set_native_outer_position_for_test_support(
                            self.under_pointer_origin.unwrap(),
                        );
                    self.stage = 4;
                }
                4 => {
                    let facts = self.facts.unwrap();
                    assert!(facts.present && facts.authority && facts.generation > self.entry_generation,
                        "returning window must reacquire a new native authority generation: {facts:?}");
                    eprintln!("PASS stationary move-away/return advances authority generation");
                    let origin = self.under_pointer_origin.unwrap();
                    let away_x = if origin.x > 400.0 {
                        origin.x - 400.0
                    } else {
                        origin.x + 400.0
                    };
                    WindowHandle::open(
                        WindowConfig::default()
                            .title("Focused sibling pointer probe")
                            .size(Size {
                                width: 240.0,
                                height: 160.0,
                            })
                            .position(Point::new(away_x, origin.y)),
                    )
                    .expect("queue sibling");
                    self.stage = 5;
                }
                5 => {
                    if let Some(sibling) = &self.replacement {
                        sibling.focus();
                        self.stage = 6;
                    }
                }
                6 => {
                    let sibling = self.replacement.as_ref().unwrap();
                    // Native focus getter deliberately bypasses the headless ledger.
                    assert_eq!(
                        sibling.native_has_focus_for_test_support(),
                        Some(true),
                        "sibling must really receive keyboard focus"
                    );
                    assert_eq!(
                        self.main
                            .as_ref()
                            .unwrap()
                            .native_has_focus_for_test_support(),
                        Some(false)
                    );
                    let facts = self.facts.unwrap();
                    assert!(
                        facts.present && facts.authority,
                        "unfocused main window retains physical pointer authority: {facts:?}"
                    );
                    eprintln!("PASS native focus on B leaves pointer authority on A");
                    let old = self.main.take().unwrap();
                    old.clone().close();
                    self.original = Some(old);
                    self.verified = true;
                    self.stage = 7;
                }
                7 => {
                    let replacement = self.replacement.take().unwrap();
                    assert!(!self
                        .original
                        .as_ref()
                        .unwrap()
                        .try_set_cursor_icon(CursorIcon::Crosshair));
                    assert!(replacement.try_set_cursor_icon(CursorIcon::Crosshair));
                    eprintln!("PASS old sink unavailable; new sink applies same icon");
                    replacement.close();
                    self.replaced = true;
                    self.stage = 8;
                    return NextWake::Idle;
                }
                _ => return NextWake::Idle,
            }
            self.stage_ready_at = Some(Instant::now() + Duration::from_millis(150));
            NextWake::Soon
        }
    }
    let app = openapp_platform::run_app_pumped(
        WindowConfig::default()
            .title("Pointer native probe — keep pointer still")
            .size(Size {
                width: 320.0,
                height: 200.0,
            }),
        Probe::default(),
        100,
        Duration::from_millis(20),
    )
    .expect("native loop");
    assert!(
        app.verified && app.replaced,
        "native probe did not reach all gates"
    );
}
