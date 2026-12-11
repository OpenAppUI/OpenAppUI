//! **w5-128 — opening DevTools changes nothing in the inspected app.**
//!
//! The Environment pane overrides the inspected app's theme, accessibility
//! preferences, device scale, focus, occlusion and power state — but only when
//! the user CHOOSES an override, and it gives back what it overrode when the
//! override is cleared or the tool is closed. Measured on sniff a589aafeb: the
//! pane fired all six of its request effects at CONSTRUCTION — a dark app
//! turned light and stopped following the system's appearance, and the
//! process-global accessibility backend was replaced by fixed defaults (a
//! user's reduce-motion dropped on open).
//!
//! The pane is mounted in the inspected window itself (its requests target
//! `WindowId::MAIN`), full-window through a structural parent that places its
//! one child at its whole box (the placement reaches the pane through the
//! `show` wrapper — w5-118); the window's ground at the bottom-left corner
//! (outside the pane's card margin) shows the window's theme.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_devtools::EnvironmentPane;
use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, Modifiers, MouseButton, UiEvent, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::{AccessibilityBackend, AccessibilityPreferences, Theme};
use openapp_widget::{devtools_bridge, WidgetApp};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 620.0,
    height: 520.0,
};

/// A structural parent that places its one child at its whole box.
struct FullWindow {
    inline: Option<Box<dyn openapp_widget::Widget>>,
    id: Option<WidgetId>,
}
impl FullWindow {
    fn new(child: impl openapp_widget::Widget + 'static) -> Self {
        Self {
            inline: Some(Box::new(child)),
            id: None,
        }
    }
}
impl openapp_widget::Renderable for FullWindow {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for FullWindow {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "FullWindow"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.id);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if let Some(child) = self.inline.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.id = Some(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _style: &openapp_style::ComputedStyle,
        own: Size,
        _solved: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        Some(openapp_widget::StructuralPlacement::new(vec![
            openapp_widget::StructuralChildPlacement::new(
                self.id?,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    0.0, 0.0, own.width, own.height,
                ),
            ),
        ]))
    }
}

/// A system accessibility backend reporting reduce-motion.
struct SystemReducesMotion;
impl AccessibilityBackend for SystemReducesMotion {
    fn current(&self) -> AccessibilityPreferences {
        let mut prefs = AccessibilityPreferences::default();
        prefs.reduce_motion = true;
        prefs
    }
    fn install_change_callback(&self, _callback: Box<dyn Fn(AccessibilityPreferences)>) {}
}

/// Capture every `Theme::system_signal()` the app makes, so the test can play
/// the system's appearance changing (what the NSAppearance observer does).
fn capture_system_theme_signals() -> Rc<RefCell<Vec<Signal<Theme>>>> {
    let signals: Rc<RefCell<Vec<Signal<Theme>>>> = Rc::new(RefCell::new(Vec::new()));
    let hook = Rc::clone(&signals);
    openapp_style::platform_bridge::register_appearance_observer_hook(Box::new(
        move |s: Signal<Theme>| hook.borrow_mut().push(s),
    ));
    signals
}

fn system_turns(signals: &Rc<RefCell<Vec<Signal<Theme>>>>, dark: bool) {
    for s in signals.borrow().iter() {
        s.set(if dark { Theme::dark() } else { Theme::light() });
    }
}

/// The inspected window, with the tool (the Environment pane) mounted while
/// `open` holds.
fn mount(open: Signal<bool>) -> HeadlessHarness<WidgetApp> {
    let mut app = WidgetApp::new_once(move || {
        let open = open.clone();
        WidgetApp::root(FullWindow::new(openapp_widget::show(
            move || open.get(),
            || {
                openapp_devtools::with_instrument_palette(EnvironmentPane::new(
                    openapp_platform::WindowId::MAIN,
                ))
            },
        )))
    });
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default().title("w5128"),
        &handle,
    );
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEWPORT;
        let __w606_mount_scale = 1.0;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn node(h: &HeadlessHarness<WidgetApp>, type_name: &str, nth: usize) -> Option<(WidgetId, Rect)> {
    let rt = h.app().runtime(WindowId::MAIN)?;
    let root = rt.root()?;
    let arena = rt.arena();
    let id = std::iter::once(root)
        .chain(rt.descendants(root))
        .filter(|id| {
            arena.get(*id).is_some_and(|w| {
                let tn = w.type_name();
                tn == type_name
                    || tn.ends_with(&format!("::{type_name}"))
                    || tn.contains(&format!("::{type_name}<"))
            })
        })
        .nth(nth)?;
    Some((id, h.widget_bounds(id)?))
}

fn center(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

/// Press the reset chip of the pane's row `row`; a failure if it has none.
fn press_auto_chip(h: &mut HeadlessHarness<WidgetApp>, row: &str, failures: &mut Vec<String>) {
    let chip = node(h, "EnvironmentPane", 0).and_then(|(id, _)| {
        let rt = h.app().runtime(WindowId::MAIN)?;
        let arena = rt.arena();
        let w = arena.get(id)?;
        let pane = (w as &dyn std::any::Any).downcast_ref::<EnvironmentPane>()?;
        rt.with_geometry_frame_for_test(id, |frame| pane.auto_chip_rect_for_test(row, frame))
            .flatten()
    });
    match chip {
        Some(r) => {
            let __w606_input_0 = &mut *h;
            let __w606_input_1 = center(r);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let at: Point = __w606_input_1;

            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        None => failures.push(format!(
            "the \"{row}\" row has no way to clear its override (no reset chip)"
        )),
    }
}

/// The window's ground: the bottom-left pixel, outside the pane card's margin.
fn ground(h: &mut HeadlessHarness<WidgetApp>) -> Vec<u8> {
    let (w, ht) = h.physical_size();
    let i = ((ht as usize - 2) * w as usize + 1) * 4;
    h.framebuffer_rgba()[i..i + 4].to_vec()
}

fn reduce_motion() -> bool {
    AccessibilityPreferences::signal().peek().reduce_motion
}

fn window_is_dark(h: &HeadlessHarness<WidgetApp>) -> bool {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN")
        .app_theme_for_test()
        .is_dark()
}

// SEAM-TEST-TAXONOMY: cell=DEVTOOLS-BRIDGE × L3; kind=mechanism-witness; mechanism=constructing the Environment pane queues NO inspection request (theme, accessibility, focus, occlusion, power, scale all stay unsent until the user touches a control); precondition: the queue is empty before
#[test]
fn constructing_the_tool_sends_no_request() {
    on_main(|| {
        let _ = devtools_bridge::take_request_names_for_test();
        let _pane = openapp_widget::build_arena::paint_build(|| {
            EnvironmentPane::new(openapp_platform::WindowId::MAIN)
        });
        let sent = devtools_bridge::take_request_names_for_test();
        assert!(
            sent.is_empty(),
            "[w5-128] constructing the tool sent {} request(s): {sent:?}",
            sent.len()
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=DEVTOOLS-BRIDGE × L8; kind=mechanism-witness; mechanism=with the system reporting reduce-motion, the tool opened leaves the app reading reduce-motion; an override chosen (the Reduce motion switch pressed) applies; cleared (its reset chip) the system's value is back; chosen again and the tool closed, the system's value is back; precondition: the system backend reports reduce-motion before the tool opens
#[test]
fn the_tool_keeps_the_systems_accessibility_preferences() {
    on_main(|| {
        openapp_style::__test_support_install_backend(Box::new(SystemReducesMotion));
        assert!(
            reduce_motion(),
            "precondition: the system reports reduce-motion"
        );
        let open = Signal::new(true);
        let mut h = mount(open.clone());
        let mut failures = Vec::new();
        if !reduce_motion() {
            failures.push("opened: the app no longer reads the system's reduce-motion".to_string());
        }
        match node(&h, "Switch", 0) {
            Some((_, r)) => {
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = center(r);
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let at: Point = __w606_input_1;

                    for ev in [
                        openapp_platform::input_recipe::MouseDown {
                            pos: at,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                        openapp_platform::input_recipe::MouseUp {
                            pos: at,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    ] {
                        let _ = h.dispatch_event(&ev);
                    }
                    {
                        let __w606_frame_count: u64 = 3;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                if reduce_motion() {
                    failures.push(
                        "chosen: pressing Reduce motion did not override the system's value"
                            .to_string(),
                    );
                }
            }
            None => failures.push("the Reduce motion switch is not mounted".to_string()),
        }
        press_auto_chip(&mut h, "Reduce motion", &mut failures);
        if !reduce_motion() {
            failures.push("cleared: the system's reduce-motion is not back".to_string());
        }
        if let Some((_, r)) = node(&h, "Switch", 0) {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = center(r);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let at: Point = __w606_input_1;

                for ev in [
                    openapp_platform::input_recipe::MouseDown {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                    openapp_platform::input_recipe::MouseUp {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                ] {
                    let _ = h.dispatch_event(&ev);
                }
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
        }
        open.set(false);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if !reduce_motion() {
            failures.push("closed: the system's reduce-motion is not back".to_string());
        }
        assert!(
            failures.is_empty(),
            "[w5-128] accessibility:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=DEVTOOLS-BRIDGE × L8; kind=mechanism-witness; mechanism=in a dark system the tool opened leaves the window dark (theme and ground pixel unchanged) and the window still follows the system's appearance both ways; an override chosen (the Light segment) applies; cleared (the System segment) the window follows the system again; chosen again and the tool closed, the window follows the system again; precondition: the window is dark before the tool opens
#[test]
fn the_tool_keeps_the_windows_theme_following_the_system() {
    on_main(|| {
        let _forced = openapp_style::platform_bridge::force_system_theme_for_test(Theme::dark());
        let system = capture_system_theme_signals();
        let open = Signal::new(false);
        let mut h = mount(open.clone());
        assert!(
            window_is_dark(&h),
            "precondition: the window follows the dark system"
        );
        // The GROUND (the window's clear colour at the bottom-left corner,
        // outside the pane's card margin; the pane's header band covers the
        // top-left one) — never a widget's pixels: a window theme change
        // leaves theme-dependent WIDGETS stale until a full repaint (w5-131),
        // so a widget pixel here would pin the stale picture. The ground is
        // repainted on every theme change.
        let ground_before = ground(&mut h);
        open.set(true);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let mut failures = Vec::new();
        if !window_is_dark(&h) {
            failures.push("opened: the dark window turned light".to_string());
        }
        let ground_open = ground(&mut h);
        if ground_open != ground_before {
            failures.push(format!(
                "opened: the window's ground changed {ground_before:?} → {ground_open:?}"
            ));
        }
        system_turns(&system, false);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if window_is_dark(&h) {
            failures
                .push("opened: the window no longer follows the system turning light".to_string());
        }
        system_turns(&system, true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        // The theme control: [System | Light | Dark].
        let segment = |h: &HeadlessHarness<WidgetApp>, idx: usize| -> Option<Rect> {
            let (id, _) = node(h, "SegmentedControl", 0)?;
            let rt = h.app().runtime(WindowId::MAIN)?;
            let arena = rt.arena();
            let w = arena.get(id)?;
            let committed = (w as &dyn std::any::Any)
                .downcast_ref::<openapp_widgets::SegmentedControl<usize>>()?
                .segment_rect_for_test(idx)?;
            // This fixture deliberately installs no transform or scroll around
            // the configuration control. Verify that identity through its real
            // receiving Frame before using the band as a native click target.
            let native = Rect::new(
                committed.origin.x,
                committed.origin.y,
                committed.size.width,
                committed.size.height,
            );
            rt.with_geometry_frame_for_test(id, |frame| {
                assert_eq!(frame.window_rect_to_committed(native), Some(committed));
                for point in [
                    Point::new(0.0, 0.0),
                    Point::new(1.0, 0.0),
                    Point::new(0.0, 1.0),
                ] {
                    let mapped = frame
                        .window_to_committed(point)
                        .expect("live control mapping");
                    assert_eq!(
                        (mapped.x, mapped.y),
                        (point.x, point.y),
                        "identity fixture premise"
                    );
                }
                native
            })
        };
        match segment(&h, 1) {
            Some(r) => {
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = center(r);
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let at: Point = __w606_input_1;

                    for ev in [
                        openapp_platform::input_recipe::MouseDown {
                            pos: at,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                        openapp_platform::input_recipe::MouseUp {
                            pos: at,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    ] {
                        let _ = h.dispatch_event(&ev);
                    }
                    {
                        let __w606_frame_count: u64 = 3;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                if window_is_dark(&h) {
                    failures.push("chosen: the Light override did not apply".to_string());
                }
            }
            None => failures.push("the theme control has no second segment".to_string()),
        }
        match segment(&h, 0) {
            Some(r) => {
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = center(r);
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let at: Point = __w606_input_1;

                    for ev in [
                        openapp_platform::input_recipe::MouseDown {
                            pos: at,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                        openapp_platform::input_recipe::MouseUp {
                            pos: at,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    ] {
                        let _ = h.dispatch_event(&ev);
                    }
                    {
                        let __w606_frame_count: u64 = 3;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                if !window_is_dark(&h) {
                    failures.push(
                        "cleared: choosing System did not give the dark system's appearance back"
                            .to_string(),
                    );
                }
                system_turns(&system, false);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                if window_is_dark(&h) {
                    failures.push(
                        "cleared: the window does not follow the system turning light".to_string(),
                    );
                }
                system_turns(&system, true);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            }
            None => failures.push("the theme control has no first segment".to_string()),
        }
        if let Some(r) = segment(&h, 1) {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = center(r);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let at: Point = __w606_input_1;

                for ev in [
                    openapp_platform::input_recipe::MouseDown {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                    openapp_platform::input_recipe::MouseUp {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                ] {
                    let _ = h.dispatch_event(&ev);
                }
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
        }
        open.set(false);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if !window_is_dark(&h) {
            failures.push("closed: the dark system's appearance is not back".to_string());
        }
        system_turns(&system, false);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if window_is_dark(&h) {
            failures
                .push("closed: the window does not follow the system turning light".to_string());
        }
        assert!(
            failures.is_empty(),
            "[w5-128] theme:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=DEVTOOLS-BRIDGE × L8; kind=mechanism-witness; mechanism=on a 2x window the tool opened leaves the window's scale factor at 2; an override chosen (the 3x preset) applies; cleared (the Device scale reset chip) the window's own 2 is back; chosen again and the tool closed, the window's own 2 is back; precondition: the window's scale factor is 2 before the tool opens
#[test]
fn the_tool_keeps_the_windows_scale_factor() {
    on_main(|| {
        let open = Signal::new(false);
        let app = {
            let open = open.clone();
            WidgetApp::new_once(move || {
                let open = open.clone();
                WidgetApp::root(FullWindow::new(openapp_widget::show(
                    move || open.get(),
                    || {
                        openapp_devtools::with_instrument_palette(EnvironmentPane::new(
                            openapp_platform::WindowId::MAIN,
                        ))
                    },
                )))
            })
        };
        let mut app = app;
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        app.window_created(
            WindowId::MAIN,
            &WindowConfig::default().title("w5128-scale"),
            &handle,
        );
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            let __w606_mount_scale = 2.0;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .scale_factor(__w606_mount_scale)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let scale = |h: &HeadlessHarness<WidgetApp>| {
            h.app()
                .runtime(WindowId::MAIN)
                .expect("MAIN")
                .scale_factor()
        };
        assert_eq!(
            scale(&h),
            2.0,
            "precondition: the window's scale factor is 2"
        );
        open.set(true);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let mut failures = Vec::new();
        if scale(&h) != 2.0 {
            failures.push(format!(
                "opened: the window's scale factor became {}",
                scale(&h)
            ));
        }
        let preset = |h: &HeadlessHarness<WidgetApp>, idx: usize| -> Option<Rect> {
            let (id, _) = node(h, "SegmentedControl", 1)?;
            let rt = h.app().runtime(WindowId::MAIN)?;
            let arena = rt.arena();
            let w = arena.get(id)?;
            let committed = (w as &dyn std::any::Any)
                .downcast_ref::<openapp_widgets::SegmentedControl<usize>>()?
                .segment_rect_for_test(idx)?;
            // This fixture deliberately installs no transform or scroll around
            // the configuration control. Verify that identity through its real
            // receiving Frame before using the band as a native click target.
            let native = Rect::new(
                committed.origin.x,
                committed.origin.y,
                committed.size.width,
                committed.size.height,
            );
            rt.with_geometry_frame_for_test(id, |frame| {
                assert_eq!(frame.window_rect_to_committed(native), Some(committed));
                for point in [
                    Point::new(0.0, 0.0),
                    Point::new(1.0, 0.0),
                    Point::new(0.0, 1.0),
                ] {
                    let mapped = frame
                        .window_to_committed(point)
                        .expect("live control mapping");
                    assert_eq!(
                        (mapped.x, mapped.y),
                        (point.x, point.y),
                        "identity fixture premise"
                    );
                }
                native
            })
        };
        match preset(&h, 2) {
            Some(r) => {
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = center(r);
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let at: Point = __w606_input_1;

                    for ev in [
                        openapp_platform::input_recipe::MouseDown {
                            pos: at,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                        openapp_platform::input_recipe::MouseUp {
                            pos: at,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    ] {
                        let _ = h.dispatch_event(&ev);
                    }
                    {
                        let __w606_frame_count: u64 = 3;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                if scale(&h) != 3.0 {
                    failures.push(format!(
                        "chosen: the 3x preset did not apply (scale {})",
                        scale(&h)
                    ));
                }
            }
            None => failures.push("the Device scale control has no 3x preset".to_string()),
        }
        press_auto_chip(&mut h, "Device scale", &mut failures);
        if scale(&h) != 2.0 {
            failures.push(format!(
                "cleared: the window's own scale factor is not back (scale {})",
                scale(&h)
            ));
        }
        if let Some(r) = preset(&h, 2) {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = center(r);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let at: Point = __w606_input_1;

                for ev in [
                    openapp_platform::input_recipe::MouseDown {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                    openapp_platform::input_recipe::MouseUp {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                ] {
                    let _ = h.dispatch_event(&ev);
                }
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
        }
        open.set(false);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if scale(&h) != 2.0 {
            failures.push(format!(
                "closed: the window's own scale factor is not back (scale {})",
                scale(&h)
            ));
        }
        assert!(
            failures.is_empty(),
            "[w5-128] scale:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=DEVTOOLS-BRIDGE × L8; kind=mechanism-witness; mechanism=the Occlusion and Power pause controls apply when the user chooses them (the window reads occluded / power-paused), and opening the tool set neither; precondition: the window is neither occluded nor power-paused before the tool opens
#[test]
fn the_window_state_controls_apply_only_when_chosen() {
    on_main(|| {
        let open = Signal::new(false);
        let mut h = mount(open.clone());
        let state = |h: &HeadlessHarness<WidgetApp>| {
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN");
            (rt.is_occluded(), rt.is_power_paused())
        };
        assert_eq!(
            state(&h),
            (false, false),
            "precondition: neither occluded nor power-paused"
        );
        open.set(true);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let mut failures = Vec::new();
        if state(&h) != (false, false) {
            failures.push(format!(
                "opened: the window state changed to {:?}",
                state(&h)
            ));
        }
        // Switches in declaration order: reduce motion, contrast, focus, occlusion, power.
        for (nth, name, want) in [
            (3usize, "Occlusion", (true, false)),
            (4, "Power pause", (true, true)),
        ] {
            match node(&h, "Switch", nth) {
                Some((_, r)) => {
                    {
                        let __w606_input_0 = &mut h;
                        let __w606_input_1 = center(r);
                        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                        let at: Point = __w606_input_1;

                        for ev in [
                            openapp_platform::input_recipe::MouseDown {
                                pos: at,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseUp {
                                pos: at,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        ] {
                            let _ = h.dispatch_event(&ev);
                        }
                        {
                            let __w606_frame_count: u64 = 3;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                    };
                    if state(&h) != want {
                        failures.push(format!(
                            "chosen: {name} did not apply (state {:?}, want {want:?})",
                            state(&h)
                        ));
                    }
                }
                None => failures.push(format!("the {name} switch is not mounted")),
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-128] window state:\n{}",
            failures.join("\n")
        );
    });
}

/// What row `row` shows: its control's value, and whether its "auto" is
/// highlighted (no override).
fn row(h: &HeadlessHarness<WidgetApp>, row: &str) -> Option<(String, bool)> {
    let (id, _) = node(h, "EnvironmentPane", 0)?;
    let rt = h.app().runtime(WindowId::MAIN)?;
    let arena = rt.arena();
    let w = arena.get(id)?;
    (w as &dyn std::any::Any)
        .downcast_ref::<EnvironmentPane>()?
        .row_state_for_test(row)
}

/// A system accessibility backend reporting no reduce-motion.
struct SystemKeepsMotion;
impl AccessibilityBackend for SystemKeepsMotion {
    fn current(&self) -> AccessibilityPreferences {
        AccessibilityPreferences::default()
    }
    fn install_change_callback(&self, _callback: Box<dyn Fn(AccessibilityPreferences)>) {}
}

// SEAM-TEST-TAXONOMY: cell=DEVTOOLS-BRIDGE × L8; kind=mechanism-witness; mechanism=on "auto" an accessibility row shows the EFFECTIVE value, read live: with the system reporting reduce-motion the row shows on with auto highlighted; pressing the toggle sets the override OFF (the opposite of what was shown); cleared, and the system then turning reduce-motion off, the row shows off with auto highlighted; precondition: the system reports reduce-motion before the tool opens
#[test]
fn on_auto_the_accessibility_rows_show_the_systems_live_value() {
    on_main(|| {
        openapp_style::__test_support_install_backend(Box::new(SystemReducesMotion));
        assert!(
            reduce_motion(),
            "precondition: the system reports reduce-motion"
        );
        let open = Signal::new(true);
        let mut h = mount(open.clone());
        let mut failures = Vec::new();
        let shown = row(&h, "Reduce motion");
        if shown != Some(("on".to_string(), true)) {
            failures.push(format!(
                "opened: the Reduce motion row shows {shown:?}, want on with auto highlighted"
            ));
        }
        if let Some((_, r)) = node(&h, "Switch", 0) {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = center(r);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let at: Point = __w606_input_1;

                for ev in [
                    openapp_platform::input_recipe::MouseDown {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                    openapp_platform::input_recipe::MouseUp {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                ] {
                    let _ = h.dispatch_event(&ev);
                }
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
        }
        if reduce_motion() {
            failures.push(
                "pressed: the override is not OFF (the opposite of what the row showed)"
                    .to_string(),
            );
        }
        let shown = row(&h, "Reduce motion");
        if shown != Some(("off".to_string(), false)) {
            failures.push(format!(
                "pressed: the row shows {shown:?}, want off with auto not highlighted"
            ));
        }
        press_auto_chip(&mut h, "Reduce motion", &mut failures);
        openapp_style::__test_support_install_backend(Box::new(SystemKeepsMotion));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let shown = row(&h, "Reduce motion");
        if shown != Some(("off".to_string(), true)) {
            failures.push(format!("the system turned reduce-motion off: the row shows {shown:?}, want off with auto highlighted"));
        }
        assert!(
            failures.is_empty(),
            "[w5-128] live accessibility rows:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=DEVTOOLS-BRIDGE × L8; kind=mechanism-witness; mechanism=on "auto" the window rows show the inspected window's EFFECTIVE state, read live: a 2x window shows 2x; the window losing focus shows Window focus off; the window occluded shows Occlusion on; its clocks power-paused shows Power pause on — each with auto highlighted; precondition: the tool is open on a 2x window
#[test]
fn on_auto_the_window_rows_show_the_windows_state() {
    on_main(|| {
        let open = Signal::new(true);
        let mut app = {
            let open = open.clone();
            WidgetApp::new_once(move || {
                let open = open.clone();
                WidgetApp::root(FullWindow::new(openapp_widget::show(
                    move || open.get(),
                    || {
                        openapp_devtools::with_instrument_palette(EnvironmentPane::new(
                            openapp_platform::WindowId::MAIN,
                        ))
                    },
                )))
            })
        };
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        app.window_created(
            WindowId::MAIN,
            &WindowConfig::default().title("w5128-rows"),
            &handle,
        );
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            let __w606_mount_scale = 2.0;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .scale_factor(__w606_mount_scale)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            node(&h, "EnvironmentPane", 0).is_some(),
            "precondition: the tool is open"
        );
        let mut failures = Vec::new();
        let want = |h: &HeadlessHarness<WidgetApp>,
                    label: &str,
                    value: &str,
                    failures: &mut Vec<String>| {
            let shown = row(h, label);
            if shown != Some((value.to_string(), true)) {
                failures.push(format!(
                    "{label}: the row shows {shown:?}, want {value} with auto highlighted"
                ));
            }
        };
        want(&h, "Device scale", "2x", &mut failures);
        let _ = h.dispatch_event(&UiEvent::FocusLost);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        want(&h, "Window focus", "off", &mut failures);
        h.app_mut().set_headless_occluded(WindowId::MAIN, true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        want(&h, "Occlusion", "on", &mut failures);
        h.app_mut().set_headless_occluded(WindowId::MAIN, false);
        h.app_mut().set_headless_power_paused(WindowId::MAIN, true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        want(&h, "Power pause", "on", &mut failures);
        assert!(
            failures.is_empty(),
            "[w5-128] live window rows:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=DEVTOOLS-BRIDGE × L8; kind=mechanism-witness; mechanism=with the tool open on an idle inspected app, N frames of both windows (paint, then about_to_wait, where the Environment pane's window environment is published) record NO signal write of the tool in the shared ring — the Signal Backtrace never shows the tool's own bookkeeping; precondition: a write the app makes in those frames IS recorded
#[test]
fn an_idle_app_with_the_tool_open_records_no_write_of_the_tool() {
    on_main(|| {
        let mut inspector = common::lifecycle::Inspector::new();
        let app_signal = Signal::new(0u32);
        for frame in 0..30u32 {
            let mut painter = openapp_paint::test_support::MockPainter::new();
            inspector
                .app
                .draw(WindowId::MAIN, &mut painter, common::lifecycle::SIZE);
            inspector.paint(common::lifecycle::SIZE);
            let _ = inspector.app.about_to_wait();
            if frame == 15 {
                app_signal.set(1);
            }
        }
        let writes = openapp_devtools::with_current_subscriber(|sub| {
            openapp_devtools::panes::SignalGraph.writes(sub)
        })
        .expect("the tool's shared ring is installed");
        assert!(
            writes
                .iter()
                .any(|w| w.signal_id == app_signal.id().as_u64()),
            "precondition: the ring records a write the app makes in these frames"
        );
        let of_the_tool: Vec<String> = writes
            .iter()
            .filter_map(|w| {
                let file = w.file.as_deref()?;
                (file.contains("openapp-devtools/src/") || file.contains("devtools_bridge.rs"))
                    .then(|| format!("{file}:{}", w.line.unwrap_or(0)))
            })
            .collect();
        assert!(
            of_the_tool.is_empty(),
            "[w5-128] with the tool open on an idle app, the ring recorded {} write(s) of the tool: {of_the_tool:?}",
            of_the_tool.len()
        );
    });
}

// w7-06 / w5-132: the inspected window's actual scale is a value, not
// whichever manual override preset happens to be closest.
#[test]
fn w706_fractional_device_scale_rows_show_the_actual_inspected_value() {
    on_main(|| {
        for scale in [1.25, 1.5, 2.75] {
            let mut app = WidgetApp::new_once(|| {
                WidgetApp::root(FullWindow::new(openapp_devtools::with_instrument_palette(
                    EnvironmentPane::new(openapp_platform::WindowId::MAIN),
                )))
            });
            let handle = empty_window_handle_for_test_support(WindowId::MAIN);
            app.window_created(
                WindowId::MAIN,
                &WindowConfig::default().title("w706-fractional-scale"),
                &handle,
            );
            let mut h = openapp_widgets_testkit::MountSpec::new(VIEWPORT)
                .scale_factor(scale)
                .unpainted()
                .install(app);
            for _ in 0..4 {
                let _ = h.tick();
            }
            assert!(
                node(&h, "EnvironmentPane", 0).is_some(),
                "the real pane is mounted"
            );
            assert_eq!(
                row(&h, "Device scale"),
                Some((format!("{scale}x"), true)),
                "the auto row reads the inspected scale exactly"
            );
        }
    });
}

#[test]
fn w706_an_auto_scale_can_choose_the_matching_manual_preset() {
    on_main(|| {
        let mut app = WidgetApp::new_once(|| {
            WidgetApp::root(FullWindow::new(openapp_devtools::with_instrument_palette(
                EnvironmentPane::new(openapp_platform::WindowId::MAIN),
            )))
        });
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        app.window_created(
            WindowId::MAIN,
            &WindowConfig::default().title("w706-matching-scale"),
            &handle,
        );
        let mut h = openapp_widgets_testkit::MountSpec::new(VIEWPORT)
            .unpainted()
            .install(app);
        for _ in 0..4 {
            let _ = h.tick();
        }
        assert_eq!(row(&h, "Device scale"), Some(("1x".to_string(), true)));
        let (id, _) = node(&h, "SegmentedControl", 1).expect("actual scale control");
        let at = {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let control = (arena.get(id).unwrap() as &dyn std::any::Any)
                .downcast_ref::<openapp_widgets::SegmentedControl<usize>>()
                .unwrap();
            let rect = control.segment_rect_for_test(0).expect("1x preset");
            let native = Rect::new(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            );
            rt.with_geometry_frame_for_test(id, |frame| {
                assert_eq!(frame.window_rect_to_committed(native), Some(rect));
                center(native)
            })
            .unwrap()
        };
        for event in [
            openapp_platform::input_recipe::MouseDown {
                pos: at,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
            openapp_platform::input_recipe::MouseUp {
                pos: at,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        ] {
            let _ = h.dispatch_event(&event);
        }
        let _ = h.tick();
        assert_eq!(
            row(&h, "Device scale"),
            Some(("1x".to_string(), false)),
            "choosing the effective value is still a real manual choice"
        );
    });
}
