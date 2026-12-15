//! **Unsafe tests, T4 — the native window's `unsafe` on a REAL AppKit loop.**
//!
//! Each probe opens a real `WidgetApp` window (Metal backend) on a pumped event
//! loop and reads the answer back from AppKit / CoreAnimation — the effect of
//! one `unsafe` site group in `openapp-platform` / `openapp-widget`:
//!
//! - `compositor_window_has_a_live_metal_drawable` — native surface size matches the window.
//! - `compositor_drawable_tracks_native_resize` — AppKit resize reaches the compositor drawable.
//! - `window_view_carries_the_accesskit_subclass` — `WidgetApp::window_created`
//!   builds the accesskit adapter on the view (`openapp-widget` `app.rs`);
//! - `owned_window_is_an_appkit_child_of_its_owner` — `window_owner.rs`: a
//!   window opened `owned_by` another is the owner's AppKit child window;
//! - `native_pointer_sample_reads_the_cursor_in_view_points` — `pointer.rs`:
//!   the cursor warped to the view's centre samples as the centre in points;
//! - `appkit_terminate_asks_the_quit_policy_and_a_cancel_keeps_running` — the
//!   `applicationShouldTerminate:` interception (`app.rs`): AppKit's own
//!   `terminate:` reaches the quit policy with `QuitReason::Command`, and a
//!   cancel leaves the app running;
//! - `custom_chrome_window_extends_content_under_a_transparent_title_bar` —
//!   `macos/chrome.rs`: a `WindowChrome::Custom` window is full-size under a
//!   transparent, title-less band AppKit does not drag, with the traffic
//!   lights centred in the band (and hidden when the controls are off);
//! - `system_theme_follows_the_app_appearance_until_uninstalled` —
//!   `macos/appearance.rs`: the KVO observer turns an `NSApp` appearance change
//!   into the system theme signal, and stops once uninstalled.
//!
//! # Why `harness = false`, and why gate-only
//!
//! AppKit needs the process MAIN thread, which libtest never gives a `#[test]`
//! (the `native_lifecycle` pattern): this `main()` IS the main thread and
//! speaks nextest's `--list` protocol. The probes open real OS windows (and
//! one moves the cursor), so they need a GUI session: the dev loop's nextest
//! `default-filter` excludes this binary and `scripts/legs.toml`'s
//! native-lifecycle leg (`OPENAPP_NATIVE_E2E=1`) runs it. A probe asserts only
//! what this process owns — never key focus or stacking against other apps.

#[cfg(target_os = "macos")]
mod probes {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{class, msg_send, sel};
    use objc2_foundation::{NSPoint, NSRect, NSString};
    use openapp_geo::space::{Committed, Rect};
    use openapp_geo::Size;
    use openapp_platform::{
        EventResult, PlatformError, QuitDecision, QuitPolicy, QuitReason, UiEvent, WindowConfig,
        WindowHandle, WindowId,
    };
    use openapp_style::Theme;
    use openapp_widget::{
        EventCtx, PaintCtx, Renderable, StyleProps, TaffyStyleContribution, Widget, WidgetApp,
    };

    thread_local! {
        /// Frames painted per window (a body's `paint` runs once per frame).
        static PAINTS: RefCell<HashMap<WindowId, u32>> = RefCell::new(HashMap::new());
    }

    fn paints(id: WindowId) -> u32 {
        PAINTS.with(|p| p.borrow().get(&id).copied().unwrap_or(0))
    }

    /// A body that fills its window and counts its frames.
    struct Body(WindowId);
    impl Renderable for Body {
        fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {
            PAINTS.with(|p| *p.borrow_mut().entry(self.0).or_insert(0) += 1);
        }
    }
    impl Widget for Body {
        fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
            Some(TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&StyleProps> {
            None
        }
        fn handle(&self, _: &mut EventCtx<'_>, _: &UiEvent<Committed>) -> EventResult {
            EventResult::Ignored
        }
    }

    fn app() -> WidgetApp {
        WidgetApp::new(|| WidgetApp::root(Body(WindowId::MAIN)))
            .with_per_window_body(|id| Box::new(Body(id)))
    }

    /// Pump `app` until `step` (run between ticks, outside the handler borrow,
    /// on the main thread) says it is done; then quit. Panics on the tick bound.
    fn run(app: WidgetApp, mut step: impl FnMut() -> bool) {
        let done = Rc::new(Cell::new(false));
        let finished = done.clone();
        let result = openapp_platform::app::run_app_pumped_with_hook(
            WindowConfig::default().title("unsafe T4 probe").size(Size {
                width: 240.0,
                height: 160.0,
            }),
            app,
            2_000,
            Duration::from_millis(10),
            move || {
                if !finished.get() && step() {
                    finished.set(true);
                    openapp_platform::request_quit();
                }
            },
        );
        assert!(result.is_ok(), "the pumped loop ran: {:?}", result.err());
        assert!(done.get(), "the probe finished within its tick budget");
    }

    /// Open one probed window once the runtime is up; `None` until it is.
    fn open(slot: &mut Option<WindowHandle>, config: WindowConfig) -> Option<WindowHandle> {
        if slot.is_none() {
            match WindowHandle::open(config) {
                Ok(handle) => *slot = Some(handle),
                Err(PlatformError::RuntimeNotStarted { .. }) => {}
                Err(error) => panic!("probe window creation: {error}"),
            }
        }
        slot.clone()
    }

    fn probe_window() -> WindowConfig {
        WindowConfig::default()
            .title("unsafe T4 probed window")
            .size(Size {
                width: 200.0,
                height: 120.0,
            })
    }

    fn view(handle: &WindowHandle) -> &'static AnyObject {
        let ptr = handle.ns_view_ptr().expect("a live window has an NSView");
        // SAFETY: the pointer is the live window's NSView, which outlives every
        // use in a probe step (the window stays open until the probe quits).
        unsafe { &*(ptr as *const AnyObject) }
    }

    fn layer(view: &AnyObject) -> &AnyObject {
        // SAFETY: layer/sublayers/count/objectAtIndex are read-only getters on
        // the live NSView and its retained layer tree, inspected on the main
        // thread while the test keeps the window alive. raw-window-metal may
        // add a CAMetalLayer beneath the view's existing root layer.
        unsafe {
            let root: *mut AnyObject = msg_send![view, layer];
            let root = root.as_ref().expect("the view is layer-backed");
            let is_metal: bool = msg_send![root, isKindOfClass: class!(CAMetalLayer)];
            if is_metal {
                return root;
            }
            let children: *mut AnyObject = msg_send![root, sublayers];
            if let Some(children) = children.as_ref() {
                let count: usize = msg_send![children, count];
                for index in 0..count {
                    let child: *mut AnyObject = msg_send![children, objectAtIndex: index];
                    let child = child.as_ref().expect("non-null layer child");
                    let is_metal: bool = msg_send![child, isKindOfClass: class!(CAMetalLayer)];
                    if is_metal {
                        return child;
                    }
                }
            }
            panic!("wgpu did not attach a CAMetalLayer");
        }
    }

    fn nswindow(view: &AnyObject) -> *mut AnyObject {
        // SAFETY: `window` is a no-argument object getter on NSView.
        unsafe { msg_send![view, window] }
    }

    pub fn compositor_window_has_a_live_metal_drawable() {
        let mut window = None;
        run(app(), || {
            let Some(handle) = open(&mut window, probe_window().always_on_top(true)) else {
                return false;
            };
            if paints(handle.id()) == 0 {
                return false;
            }
            let native_layer = layer(view(&handle));
            // SAFETY: drawableSize is a CGSize getter on the live CAMetalLayer,
            // inspected on the main thread while its window remains alive.
            let size: objc2_foundation::NSSize = unsafe { msg_send![native_layer, drawableSize] };
            let logical = handle.size();
            let scale = f64::from(handle.scale_factor());
            assert!((size.width - f64::from(logical.width) * scale).abs() <= 1.);
            assert!((size.height - f64::from(logical.height) * scale).abs() <= 1.);
            assert!(size.width > 0. && size.height > 0.);
            true
        });
    }

    pub fn compositor_drawable_tracks_native_resize() {
        let mut window = None;
        let mut resized_at = None;
        run(app(), || {
            let Some(handle) = open(&mut window, probe_window().always_on_top(true)) else {
                return false;
            };
            if paints(handle.id()) == 0 {
                return false;
            }
            if resized_at.is_none() {
                let window = nswindow(view(&handle));
                // SAFETY: this probe owns the live NSWindow on the main thread;
                // setContentSize requests the same resize delivered by AppKit.
                unsafe {
                    let _: () = msg_send![window, setContentSize: objc2_foundation::NSSize::new(260., 180.)];
                }
                resized_at = Some(Instant::now());
                return false;
            }
            let logical = handle.size();
            let native_layer = layer(view(&handle));
            // SAFETY: no-argument getter on this window's live CAMetalLayer.
            let size: objc2_foundation::NSSize = unsafe { msg_send![native_layer, drawableSize] };
            let scale = f64::from(handle.scale_factor());
            if (logical.width - 260.).abs() > 1.
                || (logical.height - 180.).abs() > 1.
                || (size.width - 260. * scale).abs() > 1.
                || (size.height - 180. * scale).abs() > 1.
            {
                assert!(
                    resized_at.unwrap().elapsed() < Duration::from_secs(3),
                    "drawable did not follow native resize"
                );
                handle.request_redraw();
                return false;
            }
            true
        });
    }

    pub fn window_view_carries_the_accesskit_subclass() {
        let mut window = None;
        run(app(), || {
            let Some(handle) = open(&mut window, probe_window()) else {
                return false;
            };
            if paints(handle.id()) == 0 {
                return false;
            }
            let class = view(&handle).class().name().to_string();
            assert!(
                class.starts_with("AccessKitSubclassOf"),
                "window_created subclasses the view for the accesskit adapter: {class}"
            );
            true
        });
    }

    pub fn owned_window_is_an_appkit_child_of_its_owner() {
        let (mut owner, mut child) = (None, None);
        run(app(), || {
            let Some(owner) = open(&mut owner, probe_window()) else {
                return false;
            };
            if paints(owner.id()) == 0 {
                return false;
            }
            let Some(child) = open(
                &mut child,
                probe_window()
                    .title("unsafe T4 owned window")
                    .owned_by(owner.id()),
            ) else {
                return false;
            };
            if paints(child.id()) == 0 {
                return false;
            }
            let (owner_window, child_window) = (nswindow(view(&owner)), nswindow(view(&child)));
            // SAFETY: `parentWindow` is a no-argument object getter on NSWindow.
            let parent: *mut AnyObject = unsafe { msg_send![child_window, parentWindow] };
            assert_eq!(
                parent, owner_window,
                "the owned window is the owner's AppKit child window"
            );
            true
        });
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CgPoint {
        x: f64,
        y: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGWarpMouseCursorPosition(point: CgPoint) -> i32;
    }

    /// Height of the primary screen (Cocoa screen space flips against it).
    fn primary_screen_height() -> f64 {
        // SAFETY: class getters on NSScreen; `screens` is never empty on a GUI session.
        unsafe {
            let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
            let first: *mut AnyObject = msg_send![screens, firstObject];
            let frame: NSRect = msg_send![first, frame];
            frame.size.height
        }
    }

    /// The cursor position in global top-left (CoreGraphics) coordinates.
    fn cursor() -> CgPoint {
        // SAFETY: a class getter on NSEvent.
        let at: NSPoint = unsafe { msg_send![class!(NSEvent), mouseLocation] };
        CgPoint {
            x: at.x,
            y: primary_screen_height() - at.y,
        }
    }

    /// Puts the cursor back where it was when the probe began.
    struct RestoreCursor(CgPoint);
    impl Drop for RestoreCursor {
        fn drop(&mut self) {
            // SAFETY: CGWarpMouseCursorPosition takes a point by value.
            unsafe { CGWarpMouseCursorPosition(self.0) };
        }
    }

    pub fn native_pointer_sample_reads_the_cursor_in_view_points() {
        let _restore = RestoreCursor(cursor());
        let mut window = None;
        let mut warped_at: Option<Instant> = None;
        run(app(), || {
            let Some(handle) = open(&mut window, probe_window()) else {
                return false;
            };
            if paints(handle.id()) == 0 {
                return false;
            }
            let view = view(&handle);
            // SAFETY: NSView / NSWindow geometry getters and conversions, main thread.
            let (bounds, screen): (NSRect, NSRect) = unsafe {
                let bounds: NSRect = msg_send![view, bounds];
                let in_window: NSRect =
                    msg_send![view, convertRect: bounds, toView: std::ptr::null::<AnyObject>()];
                (
                    bounds,
                    msg_send![nswindow(view), convertRectToScreen: in_window],
                )
            };
            let centre = CgPoint {
                x: screen.origin.x + screen.size.width / 2.0,
                y: primary_screen_height() - (screen.origin.y + screen.size.height / 2.0),
            };
            let Some(at) = warped_at else {
                // SAFETY: CGWarpMouseCursorPosition takes a point by value.
                unsafe { CGWarpMouseCursorPosition(centre) };
                warped_at = Some(Instant::now());
                return false;
            };
            if at.elapsed() < Duration::from_millis(100) {
                return false;
            }
            let now = cursor();
            if (now.x - centre.x).abs() > 0.5 || (now.y - centre.y).abs() > 0.5 {
                // Someone moved the mouse after the warp: warp again.
                warped_at = None;
                return false;
            }
            let facts = handle
                .sample_native_pointer_for_test()
                .expect("a live window samples the native pointer");
            let position = facts
                .position
                .expect("a sample carries the cursor position");
            let (want_x, want_y) = (bounds.size.width / 2.0, bounds.size.height / 2.0);
            assert!(
                (f64::from(position.x) - want_x).abs() < 1.0 && (f64::from(position.y) - want_y).abs() < 1.0,
                "the cursor at the view's centre samples as ({want_x}, {want_y}) in view points, top-left origin: {position:?}"
            );
            assert_eq!(
                facts.present, facts.authority,
                "presence and authority are one decision"
            );
            true
        });
    }

    pub fn appkit_terminate_asks_the_quit_policy_and_a_cancel_keeps_running() {
        let reasons = Rc::new(RefCell::new(Vec::new()));
        let cancel = Rc::new(Cell::new(true));
        let (seen, veto) = (reasons.clone(), cancel.clone());
        let app = app().quit_policy(QuitPolicy::Decide(Rc::new(move |reason| {
            seen.borrow_mut().push(reason);
            if veto.get() {
                QuitDecision::Cancel
            } else {
                QuitDecision::Allow
            }
        })));
        let mut window = None;
        let mut ticks_after_terminate = None;
        run(app, || {
            let Some(handle) = open(&mut window, probe_window()) else {
                return false;
            };
            if paints(handle.id()) == 0 {
                return false;
            }
            let Some(ticks) = ticks_after_terminate.as_mut() else {
                let delegate = AnyClass::get("WinitApplicationDelegate")
                    .expect("winit's application delegate class");
                assert!(
                    delegate.responds_to(sel!(applicationShouldTerminate:)),
                    "the run loop's start installed the termination interception"
                );
                // An ignored cancel would `exit(0)` inside `terminate:`, which a
                // harness-less binary reports as a pass: fail that exit instead.
                static TERMINATE_RETURNED: AtomicBool = AtomicBool::new(false);
                extern "C" fn fail_unless_terminate_returned() {
                    if !TERMINATE_RETURNED.load(Ordering::SeqCst) {
                        eprintln!("native_window_macos: AppKit terminated the process although the quit policy cancelled");
                        // SAFETY: `_exit` ends the process without running further exit handlers.
                        unsafe { _exit(1) }
                    }
                }
                unsafe extern "C" {
                    fn atexit(callback: extern "C" fn()) -> i32;
                    fn _exit(code: i32) -> !;
                }
                // SAFETY: registers a `'static` handler that only reads an atomic.
                assert_eq!(
                    unsafe { atexit(fail_unless_terminate_returned) },
                    0,
                    "atexit registered the guard"
                );
                openapp_platform::app::terminate_appkit_for_test();
                TERMINATE_RETURNED.store(true, Ordering::SeqCst);
                assert_eq!(
                    *reasons.borrow(),
                    vec![QuitReason::Command],
                    "AppKit's terminate asked the quit policy, as a quit command"
                );
                ticks_after_terminate = Some(0);
                return false;
            };
            // An allowed terminate exits inside `terminate:`; a cancelled one returns
            // and the pumped loop keeps ticking with the window up.
            *ticks += 1;
            if *ticks < 3 {
                return false;
            }
            // SAFETY: a BOOL getter on NSWindow, main thread.
            let visible: bool = unsafe { msg_send![nswindow(view(&handle)), isVisible] };
            assert!(visible, "the window outlived the cancelled terminate");
            cancel.set(false);
            true
        });
    }

    fn set_app_appearance(name: Option<&str>) {
        // SAFETY: NSApplication / NSAppearance class messages on the main thread;
        // `setAppearance:` takes an NSAppearance or nil.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let appearance: *mut AnyObject = match name {
                Some(name) => {
                    msg_send![class!(NSAppearance), appearanceNamed: &*NSString::from_str(name)]
                }
                None => std::ptr::null_mut(),
            };
            let _: () = msg_send![app, setAppearance: appearance];
        }
    }

    pub fn system_theme_follows_the_app_appearance_until_uninstalled() {
        let app = app();
        let theme = app.global_signals().run(Theme::system_signal);
        let mut stage = 0;
        let mut since = Instant::now();
        run(app, || {
            let dark = theme.get().is_dark();
            match stage {
                // The run loop's start installed the observer (it seeds the signal).
                0 => {
                    set_app_appearance(Some("NSAppearanceNameDarkAqua"));
                    (stage, since) = (1, Instant::now());
                }
                1 if dark => {
                    set_app_appearance(Some("NSAppearanceNameAqua"));
                    (stage, since) = (2, Instant::now());
                }
                2 if !dark => {
                    openapp_platform::macos::appearance::uninstall_observers();
                    set_app_appearance(Some("NSAppearanceNameDarkAqua"));
                    (stage, since) = (3, Instant::now());
                }
                3 if since.elapsed() > Duration::from_millis(300) => {
                    assert!(
                        !dark,
                        "an uninstalled observer delivers no further appearance change"
                    );
                    set_app_appearance(None);
                    return true;
                }
                1 | 2 => assert!(
                    since.elapsed() < Duration::from_secs(3),
                    "the appearance change reached the system theme (stage {stage})"
                ),
                _ => {}
            }
            false
        });
    }

    /// The title band of a custom-chrome probe window, in points.
    const CHROME_BAR: f64 = 44.0;

    /// The vertical centre of a standard window button, in points from the window's top edge.
    fn button_centre_from_top(window: *mut AnyObject, button: usize) -> Option<f64> {
        // SAFETY: NSWindow / NSView geometry getters and a coordinate conversion
        // on the main thread; the probe keeps the window open while it reads.
        unsafe {
            let button: *mut AnyObject = msg_send![window, standardWindowButton: button];
            let button = button.as_ref()?;
            let hidden: bool = msg_send![button, isHidden];
            if hidden {
                return None;
            }
            let bounds: NSRect = msg_send![button, bounds];
            let in_window: NSRect =
                msg_send![button, convertRect: bounds, toView: std::ptr::null::<AnyObject>()];
            let frame: NSRect = msg_send![window, frame];
            Some(frame.size.height - (in_window.origin.y + in_window.size.height / 2.0))
        }
    }

    pub fn custom_chrome_window_extends_content_under_a_transparent_title_bar() {
        let (mut shown, mut hidden) = (None, None);
        let mut resized = false;
        run(app(), || {
            let chrome = openapp_platform::WindowChrome::custom(CHROME_BAR as f32);
            let Some(shown) = open(&mut shown, probe_window().chrome(chrome.clone())) else {
                return false;
            };
            let Some(hidden) = open(
                &mut hidden,
                probe_window().chrome(chrome.with_window_controls(false)),
            ) else {
                return false;
            };
            if paints(shown.id()) == 0 || paints(hidden.id()) == 0 {
                return false;
            }
            let window = nswindow(view(&shown));
            // SAFETY: NSWindow / NSView getters on the main thread while the window is open.
            let (mask, transparent, title_visibility, movable, frame, content): (
                usize,
                bool,
                isize,
                bool,
                NSRect,
                NSRect,
            ) = unsafe {
                let content: *mut AnyObject = msg_send![window, contentView];
                (
                    msg_send![window, styleMask],
                    msg_send![window, titlebarAppearsTransparent],
                    msg_send![window, titleVisibility],
                    msg_send![window, isMovable],
                    msg_send![window, frame],
                    msg_send![&*content, frame],
                )
            };
            assert_ne!(
                mask & (1 << 15),
                0,
                "the content view is full-size: it extends under the title bar"
            );
            assert!(
                transparent,
                "the native title bar is transparent over the app's own"
            );
            assert_eq!(title_visibility, 1, "the native title text is hidden");
            assert!(
                !movable,
                "AppKit does not drag the band itself: the chrome's draggable regions decide"
            );
            assert!(
                (content.size.height - frame.size.height).abs() < 0.5,
                "the content covers the whole window, title band included"
            );
            for button in 0..3 {
                let centre = button_centre_from_top(window, button)
                    .expect("custom chrome keeps the traffic lights");
                assert!(
                    (centre - CHROME_BAR / 2.0).abs() <= 1.0,
                    "traffic light {button} is centred in the {CHROME_BAR}-point title band (centre {centre} from the top)"
                );
            }
            let bare = nswindow(view(&hidden));
            assert!(
                button_centre_from_top(bare, 0).is_none(),
                "with_window_controls(false) hides the traffic lights"
            );
            if !resized {
                // SAFETY: this probe owns the live NSWindow on the main thread.
                unsafe {
                    let _: () = msg_send![window, setContentSize: objc2_foundation::NSSize::new(280., 200.)];
                }
                resized = true;
                return false;
            }
            true
        });
    }

    /// Each listed probe and the function that runs it.
    pub const PROBES: [(&str, fn()); 8] = [
        (
            "compositor_window_has_a_live_metal_drawable",
            compositor_window_has_a_live_metal_drawable,
        ),
        (
            "compositor_drawable_tracks_native_resize",
            compositor_drawable_tracks_native_resize,
        ),
        (
            "window_view_carries_the_accesskit_subclass",
            window_view_carries_the_accesskit_subclass,
        ),
        (
            "owned_window_is_an_appkit_child_of_its_owner",
            owned_window_is_an_appkit_child_of_its_owner,
        ),
        (
            "native_pointer_sample_reads_the_cursor_in_view_points",
            native_pointer_sample_reads_the_cursor_in_view_points,
        ),
        (
            "appkit_terminate_asks_the_quit_policy_and_a_cancel_keeps_running",
            appkit_terminate_asks_the_quit_policy_and_a_cancel_keeps_running,
        ),
        (
            "system_theme_follows_the_app_appearance_until_uninstalled",
            system_theme_follows_the_app_appearance_until_uninstalled,
        ),
        (
            "custom_chrome_window_extends_content_under_a_transparent_title_bar",
            custom_chrome_window_extends_content_under_a_transparent_title_bar,
        ),
    ];
}

fn main() {
    #[cfg(target_os = "macos")]
    let probes: &[(&str, fn())] = &probes::PROBES;
    #[cfg(not(target_os = "macos"))]
    let probes: &[(&str, fn())] = &[];
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--list") {
        if !args.iter().any(|a| a == "--ignored") {
            for (name, _) in probes {
                println!("{name}: test");
            }
        }
        return;
    }
    let named: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| !a.starts_with("--"))
        .collect();
    let selected: Vec<&(&str, fn())> = probes
        .iter()
        .filter(|(name, _)| named.is_empty() || named.contains(name))
        .collect();
    match selected.as_slice() {
        [] if probes.is_empty() => eprintln!("native_window_macos: macOS-only probes; skipped"),
        [] => {
            eprintln!("native_window_macos: no probe named {named:?}");
            std::process::exit(2);
        }
        [(_, probe)] => {
            // Probes move windows and the cursor: one at a time across processes.
            use fs2::FileExt as _;
            let lock = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(std::env::temp_dir().join("openapp-native-window-probe.lock"))
                .expect("open the native-probe lock");
            lock.lock_exclusive().expect("serialize native probes");
            // A native event loop that cannot start blocks before the tick bound
            // applies. Armed once the lock is held: waiting for the other probes
            // is not this probe's time (a sanitizer build queues them for minutes).
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_secs(30));
                eprintln!("native_window_macos: probe timed out");
                std::process::exit(124);
            });
            openapp_text::install_default_text_model_registry_factory();
            probe();
        }
        several => {
            // A native event loop can be created once per process: one process per probe.
            let exe = std::env::current_exe().expect("this probe binary");
            let mut failed = Vec::new();
            for (name, _) in several {
                let status = std::process::Command::new(&exe)
                    .args([*name, "--exact", "--nocapture"])
                    .status()
                    .expect("run one probe");
                println!("native_window_macos {name}: {status}");
                if !status.success() {
                    failed.push(*name);
                }
            }
            if !failed.is_empty() {
                eprintln!("native_window_macos: failed probes {failed:?}");
                std::process::exit(1);
            }
        }
    }
}
