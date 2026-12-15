//! **`WindowChrome::Custom` routes title-bar presses: a draggable region moves
//! the window, the window controls answer close / minimize / zoom, and the
//! title bar is exactly `title_bar_height` tall.**
//!
//! Driven through the headless harness, whose primary window takes the chrome
//! with `HeadlessHarness::with_window_chrome`. The harness resolves a press with
//! the same chrome hit map the live window loop uses; minimize and zoom go
//! through the same window-op queue the window-menu roles use (read back with
//! `take_pending_window_ops_for_test_support`), and the native-only actions
//! (move, resize, close) are logged by the harness (`chrome_actions`).
//!
//! The witnesses pin the invariants, not geometry: the controls are found by
//! scanning the rect the public `WindowChrome::window_controls_rect` reports,
//! and the title-bar boundary is probed half a pixel on either side.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::{take_pending_window_ops_for_test_support, validate_chrome};
use openapp_platform::{
    App, EventResult, Modifiers, MouseButton, PlatformError, Rect, UiEvent, WindowChrome,
    WindowConfig, WindowId, WindowOp,
};

const SIZE: Size = Size {
    width: 480.0,
    height: 320.0,
};
const BAR: f32 = 36.0;
const FILL: Color = Color::rgb(30, 90, 160);

/// Records every pointer press the app receives; fills the window with one colour.
#[derive(Clone, Default)]
struct Recorder {
    presses: Rc<RefCell<Vec<Point>>>,
    releases: Rc<RefCell<u32>>,
}

impl App for Recorder {
    fn on_event(&mut self, _window: WindowId, event: &UiEvent) -> EventResult {
        match event {
            UiEvent::MouseDown { pos, .. } => {
                self.presses.borrow_mut().push(Point::new(pos.x, pos.y))
            }
            UiEvent::MouseUp { .. } => *self.releases.borrow_mut() += 1,
            _ => {}
        }
        EventResult::Ignored
    }
    fn draw(&mut self, _window: WindowId, painter: &mut dyn Painter, size: Size) {
        painter.fill_rect(
            openapp_geo::space::Rect::new(0.0, 0.0, size.width, size.height),
            &Paint::Solid(FILL),
        );
    }
}

fn harness(chrome: WindowChrome) -> (HeadlessHarness<Recorder>, Recorder) {
    let app = Recorder::default();
    let _ = take_pending_window_ops_for_test_support();
    (
        HeadlessHarness::new(app.clone(), SIZE).with_window_chrome(chrome),
        app,
    )
}

fn click(h: &mut HeadlessHarness<Recorder>, at: Point) {
    h.raw_mouse(MouseButton::Left, true, at, Modifiers::default());
    h.raw_mouse(MouseButton::Left, false, at, Modifiers::default());
}

/// A point in the title bar clear of the window controls and of the edges.
fn bar_point(chrome: &WindowChrome) -> Point {
    let controls = chrome.window_controls_rect(SIZE);
    let x = match controls {
        Some(c) if c.origin.x < SIZE.width / 2.0 => c.origin.x + c.size.width + 40.0,
        Some(c) => c.origin.x - 40.0,
        None => SIZE.width / 2.0,
    };
    Point::new(x, BAR / 2.0)
}

#[test]
fn a_press_on_the_title_bar_moves_the_window_and_never_reaches_the_app() {
    let chrome = WindowChrome::custom(BAR);
    let at = bar_point(&chrome);
    let (mut h, app) = harness(chrome);
    click(&mut h, at);
    assert_eq!(
        h.chrome_actions(),
        ["move"],
        "a press on a draggable title bar starts the OS move"
    );
    assert!(
        app.presses.borrow().is_empty(),
        "the move press is the OS's, not the app's: {:?}",
        app.presses.borrow()
    );
    assert_eq!(
        *app.releases.borrow(),
        0,
        "its release is swallowed with it"
    );
}

#[test]
fn the_title_bar_is_exactly_title_bar_height_tall() {
    let chrome = WindowChrome::custom(BAR);
    let x = bar_point(&chrome).x;
    let (mut h, app) = harness(chrome);
    click(&mut h, Point::new(x, BAR - 0.5));
    assert_eq!(
        h.chrome_actions(),
        ["move"],
        "half a pixel above the bar's bottom edge is still title bar"
    );
    click(&mut h, Point::new(x, BAR + 0.5));
    assert_eq!(
        h.chrome_actions(),
        ["move"],
        "half a pixel below it is content"
    );
    assert_eq!(
        app.presses.borrow().len(),
        1,
        "content below the bar receives its press"
    );
}

#[test]
fn only_the_draggable_regions_move_the_window() {
    let region = Rect::new(200.0, 0.0, 100.0, BAR);
    let chrome = WindowChrome::custom(BAR)
        .with_window_controls(false)
        .with_draggable_regions(vec![region]);
    let (mut h, app) = harness(chrome);
    click(&mut h, Point::new(250.0, BAR / 2.0));
    assert_eq!(
        h.chrome_actions(),
        ["move"],
        "a press inside a draggable region moves the window"
    );
    click(&mut h, Point::new(120.0, BAR / 2.0));
    assert_eq!(
        h.chrome_actions(),
        ["move"],
        "a press in the bar outside every region does not"
    );
    assert_eq!(
        app.presses.borrow().len(),
        1,
        "it reaches the app (a tab, a button in the bar)"
    );
}

#[test]
fn a_double_click_on_the_title_bar_zooms() {
    let chrome = WindowChrome::custom(BAR);
    let at = bar_point(&chrome);
    let (mut h, _app) = harness(chrome);
    click(&mut h, at);
    click(&mut h, at);
    assert_eq!(
        h.chrome_actions(),
        ["move", "zoom"],
        "the second press of a double-click zooms"
    );
    assert_eq!(
        take_pending_window_ops_for_test_support(),
        vec![(h.window_id(), WindowOp::ToggleZoom)],
        "zoom goes through the window-op queue the Zoom menu role uses"
    );
}

#[test]
fn the_window_controls_answer_close_minimize_and_zoom() {
    let chrome = WindowChrome::custom(BAR);
    let controls = chrome
        .window_controls_rect(SIZE)
        .expect("custom chrome shows the window controls by default");
    assert!(
        controls.size.height <= BAR,
        "the controls sit inside the title bar: {controls:?}"
    );
    let (mut h, app) = harness(chrome);
    let mut x = controls.origin.x + 0.5;
    while x < controls.origin.x + controls.size.width {
        h.raw_mouse(
            MouseButton::Left,
            true,
            Point::new(x, controls.origin.y + controls.size.height / 2.0),
            Modifiers::default(),
        );
        h.raw_mouse(
            MouseButton::Left,
            false,
            Point::new(x, controls.origin.y + controls.size.height / 2.0),
            Modifiers::default(),
        );
        h.advance(std::time::Duration::from_secs(1));
        x += 2.0;
    }
    let actions = h.chrome_actions();
    for control in ["close", "minimize", "zoom"] {
        assert!(
            actions.contains(&control),
            "the controls region answers {control}: {actions:?}"
        );
    }
    let ops = take_pending_window_ops_for_test_support();
    assert!(
        ops.contains(&(h.window_id(), WindowOp::Minimize)),
        "minimize goes through the window-op queue: {ops:?}"
    );
    assert!(
        ops.contains(&(h.window_id(), WindowOp::ToggleZoom)),
        "zoom goes through the window-op queue: {ops:?}"
    );
    assert!(
        app.presses.borrow().is_empty(),
        "a press in the controls region never reaches the app: {:?}",
        app.presses.borrow()
    );
}

#[test]
fn the_controls_rect_is_chrome_even_where_the_draggable_regions_exclude_it() {
    // Regions that cover the bar everywhere EXCEPT the controls rect: a press
    // between two controls, or in the leading inset, is still chrome-owned
    // (it drags), never the app's. This is the contract `window_controls_rect`
    // documents: the app keeps its bar content clear of that rect because no
    // press inside it reaches the app.
    let shown = WindowChrome::custom(BAR)
        .window_controls_rect(SIZE)
        .expect("shown controls");
    let right_of = shown.origin.x + shown.size.width;
    let regions = vec![
        Rect::new(0.0, 0.0, shown.origin.x, BAR),
        Rect::new(right_of, 0.0, SIZE.width - right_of, BAR),
    ];
    let chrome = WindowChrome::custom(BAR).with_draggable_regions(regions);
    assert_eq!(
        chrome.window_controls_rect(SIZE),
        Some(shown),
        "the regions do not move the controls"
    );
    let (mut h, app) = harness(chrome);
    let mut x = shown.origin.x + 0.5;
    let mut presses = 0;
    while x < right_of {
        click(
            &mut h,
            Point::new(x, shown.origin.y + shown.size.height / 2.0),
        );
        h.advance(std::time::Duration::from_secs(1));
        presses += 1;
        x += 1.0;
    }
    let actions = h.chrome_actions();
    assert_eq!(
        actions.len(),
        presses,
        "each press in the reserved rect is owned by chrome"
    );
    assert!(
        actions
            .iter()
            .all(|a| ["close", "minimize", "zoom", "move", "resize-east"].contains(a)),
        "presses are handled by the controls, drag region, or overlapping east resize edge: {actions:?}"
    );
    assert!(
        app.presses.borrow().is_empty(),
        "no press in the controls rect reaches the app: {:?}",
        app.presses.borrow()
    );
}

#[test]
fn hidden_window_controls_leave_the_bar_to_dragging() {
    let chrome = WindowChrome::custom(BAR).with_window_controls(false);
    assert_eq!(
        chrome.window_controls_rect(SIZE),
        None,
        "hidden controls occupy no rect"
    );
    let shown = WindowChrome::custom(BAR)
        .window_controls_rect(SIZE)
        .expect("shown controls");
    let (mut h, _app) = harness(chrome);
    click(
        &mut h,
        Point::new(shown.origin.x + shown.size.width / 2.0, BAR / 2.0),
    );
    assert_eq!(
        h.chrome_actions(),
        ["move"],
        "where the controls would sit, the bar drags"
    );
}

#[test]
fn default_and_none_chrome_route_nothing() {
    for chrome in [WindowChrome::Default, WindowChrome::None] {
        assert_eq!(chrome.window_controls_rect(SIZE), None);
        let (mut h, app) = harness(chrome);
        click(&mut h, Point::new(SIZE.width / 2.0, 10.0));
        click(&mut h, Point::new(2.0, 200.0));
        assert!(
            h.chrome_actions().is_empty(),
            "no chrome routing without Custom chrome"
        );
        assert_eq!(app.presses.borrow().len(), 2, "every press reaches the app");
    }
}

/// Where the host draws no native frame, the window keeps its resize edges and
/// the framework draws the controls; on macOS AppKit keeps both.
#[test]
fn edges_resize_and_controls_are_drawn_where_the_host_has_no_frame() {
    let chrome = WindowChrome::custom(BAR);
    let controls = chrome.window_controls_rect(SIZE).expect("shown controls");
    let (mut h, app) = harness(chrome);
    click(&mut h, Point::new(1.0, SIZE.height / 2.0));
    h.tick();
    let ink = (controls.origin.x as u32..(controls.origin.x + controls.size.width) as u32)
        .flat_map(|x| {
            (controls.origin.y as u32..(controls.origin.y + controls.size.height) as u32)
                .map(move |y| (x, y))
        })
        .filter(|&(x, y)| {
            let [r, g, b, _] = h.pixel_at_logical(x as f32, y as f32);
            (r, g, b) != (FILL.r(), FILL.g(), FILL.b())
        })
        .count();
    if cfg!(target_os = "macos") {
        assert!(
            h.chrome_actions().is_empty(),
            "AppKit resizes a macOS window from its native edges"
        );
        assert_eq!(app.presses.borrow().len(), 1);
        assert_eq!(
            ink, 0,
            "AppKit draws the traffic lights; the framework paints nothing over the app"
        );
    } else {
        assert_eq!(
            h.chrome_actions(),
            ["resize-west"],
            "the left edge resizes an undecorated window"
        );
        assert!(app.presses.borrow().is_empty());
        assert!(
            ink > 0,
            "the framework draws the window controls over the app's title bar"
        );
    }
}

#[test]
fn malformed_custom_chrome_is_refused_with_a_typed_error() {
    for chrome in [
        WindowChrome::custom(f32::NAN),
        WindowChrome::custom(0.0),
        WindowChrome::custom(-4.0),
        WindowChrome::custom(f32::INFINITY),
        WindowChrome::custom(30.0).with_draggable_regions(vec![Rect::new(
            0.0,
            0.0,
            f32::NAN,
            30.0,
        )]),
        WindowChrome::custom(30.0).with_draggable_regions(vec![Rect::new(10.0, 0.0, -5.0, 30.0)]),
    ] {
        let verdict = validate_chrome(&WindowConfig::default().chrome(chrome.clone()));
        assert!(
            matches!(verdict, Err(PlatformError::InvalidChrome { .. })),
            "{chrome:?} cannot lay out a title bar; it must be refused, got {verdict:?}"
        );
    }
}
