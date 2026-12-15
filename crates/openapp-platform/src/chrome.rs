//! Custom window chrome ([`WindowChrome::Custom`]): the one hit map that turns a
//! title-bar press into a window action, shared by the live window loop and the
//! headless harness.
//!
//! The contract is the same on every host: the OS draws no title bar, the
//! window's content covers the whole window, and the top `title_bar_height`
//! logical pixels are the app's title bar. A primary press there
//!
//! - on a window control answers it (close / minimize / zoom),
//! - on a draggable region (anywhere in the bar when no region is given) moves
//!   the window; the second press of a double-click zooms it instead,
//! - anywhere else reaches the app like any other press.
//!
//! Where the host keeps its window controls is the one per-host value
//! ([`ControlsConvention`]): macOS keeps the native traffic lights at the
//! leading edge (AppKit draws and answers them; `crate::macos::chrome` centres
//! them in the bar); Windows and Linux have no native frame on an undecorated
//! window, so the framework draws the controls at the trailing edge and routes
//! a press on the window's edges to the OS resize.

#![deny(unsafe_code)]

use openapp_geo::space::Committed;
use openapp_geo::{Point, Rect, Size};
use openapp_paint::{Color, Paint, Painter, PathBuilder, Stroke};

use crate::event::{MouseButton, UiEvent};
use crate::window::{WindowChrome, WindowConfig, WindowOp};
use crate::WindowId;

/// Where a host keeps the window controls of a custom title bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ControlsConvention {
    /// macOS: the native traffic lights at the leading edge, drawn and
    /// answered by AppKit; the native frame keeps the resize edges.
    NativeLeading,
    /// Windows and Linux: caption buttons drawn by the framework at the
    /// trailing edge; the framework routes the edges to the OS resize.
    DrawnTrailing,
}

impl ControlsConvention {
    /// This host's convention.
    pub(crate) const fn host() -> Self {
        if cfg!(target_os = "macos") {
            Self::NativeLeading
        } else {
            Self::DrawnTrailing
        }
    }
}

/// The edge (or corner) a resize press grabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResizeEdge {
    North,
    South,
    East,
    West,
    NorthEast,
    NorthWest,
    SouthEast,
    SouthWest,
}

/// What a primary press on custom chrome does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChromeAction {
    /// Start the OS window move.
    Move,
    /// The close control: the same request as the OS close button.
    Close,
    /// The minimize control.
    Minimize,
    /// The zoom control, or a double-click on the title bar.
    ToggleZoom,
    /// Start the OS resize from an edge (hosts without a native frame).
    Resize(ResizeEdge),
}

impl ChromeAction {
    /// A stable name, for the harness log and the trace.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Close => "close",
            Self::Minimize => "minimize",
            Self::ToggleZoom => "zoom",
            Self::Resize(ResizeEdge::North) => "resize-north",
            Self::Resize(ResizeEdge::South) => "resize-south",
            Self::Resize(ResizeEdge::East) => "resize-east",
            Self::Resize(ResizeEdge::West) => "resize-west",
            Self::Resize(ResizeEdge::NorthEast) => "resize-north-east",
            Self::Resize(ResizeEdge::NorthWest) => "resize-north-west",
            Self::Resize(ResizeEdge::SouthEast) => "resize-south-east",
            Self::Resize(ResizeEdge::SouthWest) => "resize-south-west",
        }
    }
}

/// Native traffic-light geometry, in points: a button's frame size and the
/// distance between two buttons' origins (AppKit's own layout).
pub(crate) const TRAFFIC_LIGHT_SIZE: Size = Size {
    width: 14.0,
    height: 16.0,
};
pub(crate) const TRAFFIC_LIGHT_PITCH: f32 = 20.0;
/// Width of one framework-drawn caption button (the Windows caption metric).
const CAPTION_BUTTON_WIDTH: f32 = 46.0;
/// How far in from a window edge a press resizes (hosts without a native frame).
const RESIZE_BAND: f32 = 6.0;

/// The three controls in their order along the bar, leading to trailing.
const LEADING_ORDER: [ChromeAction; 3] = [
    ChromeAction::Close,
    ChromeAction::Minimize,
    ChromeAction::ToggleZoom,
];
const TRAILING_ORDER: [ChromeAction; 3] = [
    ChromeAction::Minimize,
    ChromeAction::ToggleZoom,
    ChromeAction::Close,
];

/// A window's custom chrome, resolved for one host.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ChromeFrame {
    title_bar_height: f32,
    draggable_regions: Vec<Rect>,
    controls: bool,
    resizable: bool,
    convention: ControlsConvention,
}

impl ChromeFrame {
    /// The chrome of a window opened with `config`; `None` unless its chrome is
    /// [`WindowChrome::Custom`].
    pub(crate) fn for_config(config: &WindowConfig) -> Option<Self> {
        Self::new(&config.chrome, config.resizable, ControlsConvention::host())
    }

    /// `chrome` laid out under `convention`; `None` unless it is `Custom`.
    pub(crate) fn new(
        chrome: &WindowChrome,
        resizable: bool,
        convention: ControlsConvention,
    ) -> Option<Self> {
        match chrome {
            WindowChrome::Custom {
                title_bar_height,
                draggable_regions,
                show_window_controls,
            } => Some(Self {
                title_bar_height: *title_bar_height,
                draggable_regions: draggable_regions.clone(),
                controls: *show_window_controls,
                resizable,
                convention,
            }),
            _ => None,
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn title_bar_height(&self) -> f32 {
        self.title_bar_height
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn shows_controls(&self) -> bool {
        self.controls
    }

    /// Whether the framework draws the controls (no native ones on this host).
    pub(crate) fn draws_controls(&self) -> bool {
        self.controls && self.convention == ControlsConvention::DrawnTrailing
    }

    /// Leading inset of the first traffic light: AppKit's 7 points in its
    /// native 28-point bar, growing with the bar so the group stays balanced.
    pub(crate) fn traffic_light_inset(&self) -> f32 {
        ((self.title_bar_height - TRAFFIC_LIGHT_SIZE.width) / 2.0).clamp(7.0, 20.0)
    }

    /// Each control and its rect in window coordinates; `None` when hidden.
    pub(crate) fn controls(&self, window: Size) -> Option<[(ChromeAction, Rect); 3]> {
        if !self.controls {
            return None;
        }
        let bar = self.title_bar_height;
        Some(match self.convention {
            ControlsConvention::NativeLeading => {
                let inset = self.traffic_light_inset();
                let y = ((bar - TRAFFIC_LIGHT_SIZE.height) / 2.0).max(0.0);
                std::array::from_fn(|index| {
                    let x = inset + index as f32 * TRAFFIC_LIGHT_PITCH;
                    (
                        LEADING_ORDER[index],
                        Rect::new(x, y, TRAFFIC_LIGHT_SIZE.width, TRAFFIC_LIGHT_SIZE.height),
                    )
                })
            }
            ControlsConvention::DrawnTrailing => {
                let start = window.width - 3.0 * CAPTION_BUTTON_WIDTH;
                std::array::from_fn(|index| {
                    let x = start + index as f32 * CAPTION_BUTTON_WIDTH;
                    (
                        TRAILING_ORDER[index],
                        Rect::new(x, 0.0, CAPTION_BUTTON_WIDTH, bar),
                    )
                })
            }
        })
    }

    /// The rect the controls occupy together; `None` when hidden.
    pub(crate) fn controls_rect(&self, window: Size) -> Option<Rect> {
        let controls = self.controls(window)?;
        Some(match self.convention {
            ControlsConvention::NativeLeading => {
                let inset = self.traffic_light_inset();
                let last = controls[2].1;
                Rect::new(
                    0.0,
                    0.0,
                    last.origin.x + last.size.width + inset,
                    self.title_bar_height,
                )
            }
            ControlsConvention::DrawnTrailing => {
                let first = controls[0].1;
                Rect::new(
                    first.origin.x,
                    0.0,
                    3.0 * CAPTION_BUTTON_WIDTH,
                    self.title_bar_height,
                )
            }
        })
    }

    fn resize_edge(&self, window: Size, pos: Point) -> Option<ResizeEdge> {
        if !self.resizable || self.convention == ControlsConvention::NativeLeading {
            return None;
        }
        let north = pos.y < RESIZE_BAND;
        let south = pos.y >= window.height - RESIZE_BAND;
        let west = pos.x < RESIZE_BAND;
        let east = pos.x >= window.width - RESIZE_BAND;
        Some(match (north, south, west, east) {
            (true, _, true, _) => ResizeEdge::NorthWest,
            (true, _, _, true) => ResizeEdge::NorthEast,
            (_, true, true, _) => ResizeEdge::SouthWest,
            (_, true, _, true) => ResizeEdge::SouthEast,
            (true, ..) => ResizeEdge::North,
            (_, true, ..) => ResizeEdge::South,
            (_, _, true, _) => ResizeEdge::West,
            (_, _, _, true) => ResizeEdge::East,
            _ => return None,
        })
    }

    /// What a single primary press at `pos` does; `None` leaves it to the app.
    pub(crate) fn hit(&self, window: Size, pos: Point) -> Option<ChromeAction> {
        let inside = pos.x >= 0.0 && pos.y >= 0.0 && pos.x < window.width && pos.y < window.height;
        if !inside {
            return None;
        }
        if let Some(edge) = self.resize_edge(window, pos) {
            return Some(ChromeAction::Resize(edge));
        }
        if pos.y >= self.title_bar_height {
            return None;
        }
        if let Some(controls) = self.controls(window) {
            if let Some((action, _)) = controls.iter().find(|(_, rect)| rect.contains(pos)) {
                return Some(*action);
            }
            // The gaps between the controls and the leading inset are chrome
            // too: a press there drags the window, whatever the app's
            // draggable regions say, so the rect `window_controls_rect`
            // reports is exactly the area the app never receives a press in.
            if self
                .controls_rect(window)
                .is_some_and(|rect| rect.contains(pos))
            {
                return Some(ChromeAction::Move);
            }
        }
        let draggable = self.draggable_regions.is_empty()
            || self
                .draggable_regions
                .iter()
                .any(|region| region.contains(pos));
        draggable.then_some(ChromeAction::Move)
    }

    /// The action a translated event triggers: only a primary-button press
    /// does; the second press of a double-click on the bar zooms.
    pub(crate) fn press(&self, window: Size, event: &UiEvent) -> Option<ChromeAction> {
        let UiEvent::MouseDown {
            pos,
            button: MouseButton::Left,
            click_count,
            ..
        } = event
        else {
            return None;
        };
        match self.hit(window, Point::new(pos.x, pos.y))? {
            ChromeAction::Move if *click_count >= 2 => Some(ChromeAction::ToggleZoom),
            action => Some(action),
        }
    }

    /// Draw the framework's controls over the app's frame (hosts without
    /// native ones). Each control is a plate in the window's `background`
    /// with a glyph that contrasts with it, so it reads over whatever the app
    /// paints in its title bar.
    pub(crate) fn paint_controls(
        &self,
        painter: &mut dyn Painter,
        window: Size,
        background: Color,
    ) {
        if !self.draws_controls() {
            return;
        }
        let Some(controls) = self.controls(window) else {
            return;
        };
        // 0.18 relative luminance is the perceptual middle grey.
        let ink = if background.luminance() < 0.18 {
            openapp_style::palette::NEUTRAL_SURFACE_WHITE
        } else {
            openapp_style::palette::NEUTRAL_TEXT_BLACK
        };
        let plate = Paint::Solid(background.with_alpha(224));
        let paint = Paint::Solid(ink);
        let stroke = Stroke::default();
        let p = openapp_geo::space::Point::<Committed>::new;
        painter.save();
        for (action, rect) in controls {
            let cx = (rect.origin.x + rect.size.width / 2.0).round() + 0.5;
            let cy = (rect.origin.y + rect.size.height / 2.0).round() + 0.5;
            let plate_height = (rect.size.height - 8.0).clamp(12.0, 26.0);
            painter.fill_rrect(
                openapp_geo::space::Rect::<Committed>::new(
                    cx - 15.0,
                    cy - plate_height / 2.0,
                    30.0,
                    plate_height,
                ),
                4.0,
                &plate,
            );
            let r = 5.0;
            let path = match action {
                ChromeAction::Minimize => PathBuilder::new()
                    .move_to(p(cx - r, cy))
                    .line_to(p(cx + r, cy))
                    .build(),
                ChromeAction::ToggleZoom => PathBuilder::new()
                    .rect(openapp_geo::space::Rect::<Committed>::new(
                        cx - r,
                        cy - r,
                        2.0 * r,
                        2.0 * r,
                    ))
                    .build(),
                _ => PathBuilder::new()
                    .move_to(p(cx - r, cy - r))
                    .line_to(p(cx + r, cy + r))
                    .move_to(p(cx + r, cy - r))
                    .line_to(p(cx - r, cy + r))
                    .build(),
            };
            painter.stroke_path(&path, &paint, &stroke);
        }
        painter.restore();
    }
}

/// Queue the controls the window-menu roles share (minimize, zoom) for
/// `window`; the platform loop applies them on its next drain. Returns `false`
/// for the actions only the native window can perform (move, resize, close).
pub(crate) fn queue_window_op(window: WindowId, action: ChromeAction) -> bool {
    let op = match action {
        ChromeAction::Minimize => WindowOp::Minimize,
        ChromeAction::ToggleZoom => WindowOp::ToggleZoom,
        _ => return false,
    };
    crate::window::request_window_op(window, op);
    true
}

/// Validate the geometry of a [`WindowChrome::Custom`] before a window opens.
pub(crate) fn validate(chrome: &WindowChrome) -> Result<(), String> {
    let WindowChrome::Custom {
        title_bar_height,
        draggable_regions,
        ..
    } = chrome
    else {
        return Ok(());
    };
    if !(title_bar_height.is_finite() && *title_bar_height > 0.0) {
        return Err(format!(
            "title_bar_height must be finite and positive, got {title_bar_height}"
        ));
    }
    for region in draggable_regions {
        let values = [
            region.origin.x,
            region.origin.y,
            region.size.width,
            region.size.height,
        ];
        if values.iter().any(|v| !v.is_finite())
            || region.size.width < 0.0
            || region.size.height < 0.0
        {
            return Err(format!(
                "draggable region {region:?} must be finite with a non-negative size"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = Size {
        width: 600.0,
        height: 400.0,
    };

    fn frame(chrome: WindowChrome, resizable: bool, convention: ControlsConvention) -> ChromeFrame {
        ChromeFrame::new(&chrome, resizable, convention).expect("custom chrome")
    }

    #[test]
    fn only_custom_chrome_has_a_frame() {
        for chrome in [WindowChrome::Default, WindowChrome::None] {
            assert!(ChromeFrame::new(&chrome, true, ControlsConvention::host()).is_none());
        }
    }

    #[test]
    fn each_convention_places_three_distinct_controls_inside_the_bar() {
        for convention in [
            ControlsConvention::NativeLeading,
            ControlsConvention::DrawnTrailing,
        ] {
            let f = frame(WindowChrome::custom(40.0), true, convention);
            let controls = f.controls(WINDOW).expect("shown");
            let group = f.controls_rect(WINDOW).expect("shown");
            for (action, rect) in controls {
                assert!(
                    rect.origin.y >= 0.0 && rect.origin.y + rect.size.height <= 40.0,
                    "{action:?} {rect:?}"
                );
                let centre = Point::new(
                    rect.origin.x + rect.size.width / 2.0,
                    rect.origin.y + rect.size.height / 2.0,
                );
                assert!(
                    group.contains(centre),
                    "{convention:?}: {action:?} lies in the group rect"
                );
                assert_eq!(
                    f.hit(WINDOW, centre),
                    Some(action),
                    "{convention:?}: the centre of {action:?} answers it"
                );
            }
        }
    }

    #[test]
    fn leading_controls_sit_at_the_leading_edge_and_trailing_at_the_trailing() {
        let leading = frame(
            WindowChrome::custom(28.0),
            true,
            ControlsConvention::NativeLeading,
        );
        assert_eq!(leading.controls_rect(WINDOW).unwrap().origin.x, 0.0);
        assert_eq!(
            leading.traffic_light_inset(),
            7.0,
            "AppKit's own inset at the native bar height"
        );
        let trailing = frame(
            WindowChrome::custom(28.0),
            true,
            ControlsConvention::DrawnTrailing,
        );
        let rect = trailing.controls_rect(WINDOW).unwrap();
        assert_eq!(rect.origin.x + rect.size.width, WINDOW.width);
        assert_eq!(
            trailing.controls(WINDOW).unwrap()[2].0,
            ChromeAction::Close,
            "close is the trailing-most"
        );
    }

    #[test]
    fn edges_resize_only_without_a_native_frame_and_only_when_resizable() {
        let at = Point::new(2.0, 200.0);
        let drawn = frame(
            WindowChrome::custom(30.0),
            true,
            ControlsConvention::DrawnTrailing,
        );
        assert_eq!(
            drawn.hit(WINDOW, at),
            Some(ChromeAction::Resize(ResizeEdge::West))
        );
        assert_eq!(
            drawn.hit(WINDOW, Point::new(598.0, 398.0)),
            Some(ChromeAction::Resize(ResizeEdge::SouthEast))
        );
        assert_eq!(
            drawn.hit(WINDOW, Point::new(300.0, 1.0)),
            Some(ChromeAction::Resize(ResizeEdge::North))
        );
        let fixed = frame(
            WindowChrome::custom(30.0),
            false,
            ControlsConvention::DrawnTrailing,
        );
        assert_eq!(fixed.hit(WINDOW, at), None);
        assert_eq!(
            fixed.hit(WINDOW, Point::new(300.0, 1.0)),
            Some(ChromeAction::Move)
        );
        let native = frame(
            WindowChrome::custom(30.0),
            true,
            ControlsConvention::NativeLeading,
        );
        assert_eq!(native.hit(WINDOW, at), None);
    }

    #[test]
    fn a_double_click_zooms_but_a_control_stays_a_control() {
        let f = frame(
            WindowChrome::custom(30.0),
            false,
            ControlsConvention::DrawnTrailing,
        );
        let press = |x: f32, count: u8| UiEvent::MouseDown {
            pos: Point::new(x, 15.0),
            button: MouseButton::Left,
            modifiers: crate::event::Modifiers::default(),
            click_count: count,
        };
        assert_eq!(f.press(WINDOW, &press(200.0, 1)), Some(ChromeAction::Move));
        assert_eq!(
            f.press(WINDOW, &press(200.0, 2)),
            Some(ChromeAction::ToggleZoom)
        );
        assert_eq!(f.press(WINDOW, &press(590.0, 2)), Some(ChromeAction::Close));
        let right = UiEvent::MouseDown {
            pos: Point::new(200.0, 15.0),
            button: MouseButton::Right,
            modifiers: crate::event::Modifiers::default(),
            click_count: 1,
        };
        assert_eq!(
            f.press(WINDOW, &right),
            None,
            "only the primary button drives the chrome"
        );
    }

    #[test]
    fn malformed_geometry_is_refused() {
        assert!(validate(&WindowChrome::custom(30.0)).is_ok());
        assert!(validate(&WindowChrome::custom(0.0)).is_err());
        assert!(validate(&WindowChrome::custom(f32::NAN)).is_err());
        assert!(validate(
            &WindowChrome::custom(30.0)
                .with_draggable_regions(vec![Rect::new(0.0, 0.0, -1.0, 4.0)])
        )
        .is_err());
        assert!(validate(&WindowChrome::None).is_ok());
    }
}
