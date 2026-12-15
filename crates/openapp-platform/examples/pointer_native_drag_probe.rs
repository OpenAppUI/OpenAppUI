//! Actual CoreGraphics input through the native event loop; never dispatches
//! framework events. Run on macOS with --features __test-support. Requires existing
//! Input Monitoring/Accessibility event-post permission; never requests it.
//! Temporarily moves the pointer and restores it, including on assertion failure.
#[cfg(not(all(target_os = "macos", feature = "__test-support")))]
fn main() {
    eprintln!("UNVERIFIED: macOS + __test-support required");
}

#[cfg(all(target_os = "macos", feature = "__test-support"))]
#[allow(unsafe_code)]
mod native {
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct Position {
        pub x: f64,
        pub y: f64,
    }
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn CGPreflightPostEventAccess() -> bool;
        fn CGEventCreate(source: *const c_void) -> *mut c_void;
        fn CGEventGetLocation(event: *const c_void) -> Position;
        fn CGEventCreateMouseEvent(
            source: *const c_void,
            kind: u32,
            position: Position,
            button: u32,
        ) -> *mut c_void;
        fn CGEventPost(tap: u32, event: *const c_void);
        fn CFRelease(object: *const c_void);
    }
    pub fn allowed() -> bool {
        // SAFETY: Read-only OS permission query, with no authorization prompt.
        unsafe { CGPreflightPostEventAccess() }
    }
    pub fn position() -> Position {
        // SAFETY: Own/release a CoreGraphics event; no input is posted here.
        unsafe {
            let event = CGEventCreate(std::ptr::null());
            assert!(!event.is_null());
            let point = CGEventGetLocation(event);
            CFRelease(event);
            point
        }
    }
    pub fn post(kind: u32, point: Position) {
        // SAFETY: Called only after event-post preflight succeeds. This creates,
        // posts, and releases one owned native left-button event at a finite point.
        unsafe {
            let event = CGEventCreateMouseEvent(std::ptr::null(), kind, point, 0);
            assert!(!event.is_null());
            CGEventPost(0, event);
            CFRelease(event);
        }
    }
    pub struct Restore(pub Position);
    impl Drop for Restore {
        fn drop(&mut self) {
            post(2, self.0);
            post(5, self.0);
        }
    }
}

#[cfg(all(target_os = "macos", feature = "__test-support"))]
fn main() {
    use openapp_geo::{Point, Size};
    use openapp_platform::{
        App, EventResult, NextWake, PointerFacts, UiEvent, WindowConfig, WindowHandle, WindowId,
    };
    use std::time::{Duration, Instant};
    if !native::allowed() {
        eprintln!("UNVERIFIED captured-outside native release: CGPreflightPostEventAccess denied; no prompt requested");
        return;
    }
    let original = native::position();
    let _restore = native::Restore(original);
    struct Probe {
        handle: Option<WindowHandle>,
        sibling: Option<WindowHandle>,
        sibling_facts: Option<PointerFacts>,
        facts: Option<PointerFacts>,
        stage: u8,
        next: Instant,
        original: native::Position,
        downs: usize,
        ups: usize,
        outside_moves: usize,
        complete: bool,
    }
    impl App for Probe {
        fn draw(&mut self, _: WindowId, _: &mut dyn openapp_paint::Painter, _: Size) {}
        fn window_created(&mut self, id: WindowId, _: &WindowConfig, handle: &WindowHandle) {
            if id == WindowId::MAIN {
                self.handle = Some(handle.clone());
            } else {
                self.sibling = Some(handle.clone());
            }
        }
        fn pointer_facts_changed(&mut self, id: WindowId, facts: PointerFacts) {
            if id == WindowId::MAIN {
                self.facts = Some(facts);
            } else {
                self.sibling_facts = Some(facts);
            }
        }
        fn on_event(&mut self, id: WindowId, event: &UiEvent) -> EventResult {
            if id != WindowId::MAIN {
                return EventResult::Ignored;
            }
            match event {
                UiEvent::MouseDown { .. } => self.downs += 1,
                UiEvent::MouseUp { .. } => self.ups += 1,
                UiEvent::MouseMove { pos, .. }
                    if self.downs > 0
                        && (pos.x < 0.0 || pos.x >= 320.0 || pos.y < 0.0 || pos.y >= 200.0) =>
                {
                    self.outside_moves += 1
                }
                _ => {}
            }
            EventResult::Handled
        }
        fn about_to_wait(&mut self) -> NextWake {
            if Instant::now() < self.next {
                return NextWake::At(self.next);
            }
            self.next = Instant::now() + Duration::from_millis(150);
            match self.stage {
                0 => {
                    let handle = self.handle.as_ref().expect("native window");
                    let pos = self
                        .facts
                        .and_then(|f| f.position)
                        .expect("native sampled position");
                    let origin = handle.outer_position().unwrap();
                    handle.set_native_outer_position_for_test_support(Point::new(
                        origin.x + pos.x - 100.0,
                        origin.y + pos.y - 80.0,
                    ));
                    let direction = if self.original.x > 400.0 {
                        -400.0
                    } else {
                        400.0
                    };
                    WindowHandle::open(
                        WindowConfig::default()
                            .title("Native drag sibling")
                            .size(Size {
                                width: 240.0,
                                height: 160.0,
                            })
                            .position(Point::new(
                                origin.x + pos.x - 100.0 + direction as f32,
                                origin.y + pos.y - 80.0,
                            )),
                    )
                    .expect("queue sibling");
                }
                1 => {
                    self.handle.as_ref().unwrap().focus();
                }
                2 => {
                    assert!(
                        self.facts.unwrap().present,
                        "pointer must be over probe client surface"
                    );
                    native::post(1, self.original);
                }
                3 => {
                    assert_eq!(
                        self.downs, 1,
                        "native posted press must reach the real translator"
                    );
                    let direction = if self.original.x > 400.0 {
                        -400.0
                    } else {
                        400.0
                    };
                    native::post(
                        6,
                        native::Position {
                            x: self.original.x + direction,
                            y: self.original.y,
                        },
                    );
                }
                4 => {
                    assert!(
                        self.outside_moves > 0,
                        "native drag must deliver a position outside the original client bounds"
                    );
                    let owner = self.facts.unwrap();
                    assert!(
                        !owner.present && owner.authority && owner.gesture_authority,
                        "native initiating stream owns outside cursor authority: {owner:?}"
                    );
                    let sibling = self.sibling_facts.expect("native sibling facts");
                    assert!(
                        sibling.present && !sibling.authority && !sibling.gesture_authority,
                        "topmost sibling must not overwrite captured owner's cursor: {sibling:?}"
                    );
                    native::post(2, native::position());
                }
                5 => {
                    assert_eq!(
                        self.ups, 1,
                        "outside release must reach the initiating native window"
                    );
                    assert!(!self.facts.unwrap().gesture_authority);
                    assert!(
                        self.sibling_facts.unwrap().authority,
                        "release restores sibling surface authority"
                    );
                    native::post(5, self.original);
                    self.sibling.take().unwrap().close();
                    self.handle.take().unwrap().close();
                    self.complete = true;
                    eprintln!("PASS actual native down, captured outside move, and release delivered; pointer restored");
                    return NextWake::Idle;
                }
                _ => return NextWake::Idle,
            }
            self.stage += 1;
            NextWake::At(self.next)
        }
    }
    let probe = openapp_platform::run_app_pumped(
        WindowConfig::default()
            .title("Native pointer drag probe")
            .size(Size {
                width: 320.0,
                height: 200.0,
            }),
        Probe {
            handle: None,
            sibling: None,
            sibling_facts: None,
            facts: None,
            stage: 0,
            next: Instant::now() + Duration::from_millis(150),
            original,
            downs: 0,
            ups: 0,
            outside_moves: 0,
            complete: false,
        },
        150,
        Duration::from_millis(20),
    )
    .expect("native loop");
    assert!(
        probe.complete,
        "native drag probe timed out before completion"
    );
}
