//! Pure frame repair, applied at native creation with the backend's monitors.
use openapp_geo::{Point, Rect, Size};
/// One monitor's rect in the logical space a remembered frame is saved in.
///
/// `WindowHandle::outer_position` saves a window's origin as its physical
/// position divided by THAT window's scale factor, so each monitor is converted
/// with its own scale too: a window on a monitor is then inside that monitor's
/// rect exactly when its physical origin is inside the monitor's physical rect.
/// On macOS winit reports physical monitor origins as logical points times the
/// monitor's own scale, so this also yields the true global logical layout;
/// converting every monitor with one (the primary's) scale would misplace each
/// secondary monitor whose scale differs. Rects of different scales may leave
/// gaps or overlap in this space on Windows/X11; a window saved on a present
/// monitor still lies inside that monitor's rect and is kept where it was.
/// A non-finite or non-positive scale yields a non-finite rect, which
/// [`repair_window_frame`] ignores (never a panic).
pub(crate) fn monitor_logical_rect(position: (i32, i32), size: (u32, u32), scale: f64) -> Rect {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        f64::NAN
    };
    Rect::new(
        (f64::from(position.0) / scale) as f32,
        (f64::from(position.1) / scale) as f32,
        (f64::from(size.0) / scale) as f32,
        (f64::from(size.1) / scale) as f32,
    )
}
/// What [`repair_window_frame`] restores of a saved frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameRepairMode {
    /// Restore the origin (moved onto a present monitor) and the size.
    PositionAndSize,
    /// Restore the size only; the system places the window (Wayland, where an
    /// application cannot position its own windows).
    SizeOnly,
}

/// Repair a saved logical frame against current monitor bounds.
/// Greatest intersection wins, otherwise `primary`; invalid monitors are ignored.
/// Size is bounded to the chosen monitor and the entire window remains reachable.
/// [`FrameRepairMode::SizeOnly`] retains the size but returns no origin.
pub fn repair_window_frame(
    origin: Option<Point>,
    size: Size,
    monitors: &[Rect],
    primary: usize,
    mode: FrameRepairMode,
) -> (Option<Point>, Size) {
    let positioning = mode == FrameRepairMode::PositionAndSize;
    let valid = |r: &&Rect| {
        r.origin.x.is_finite()
            && r.origin.y.is_finite()
            && r.size.width.is_finite()
            && r.size.height.is_finite()
            && r.size.width > 0.0
            && r.size.height > 0.0
    };
    let sane = Size {
        width: if size.width.is_finite() && size.width > 0.0 {
            size.width
        } else {
            800.0
        },
        height: if size.height.is_finite() && size.height > 0.0 {
            size.height
        } else {
            600.0
        },
    };
    let origin = origin.filter(|p| p.x.is_finite() && p.y.is_finite());
    let area = |monitor: &Rect| {
        origin.map_or(0.0, |p| {
            let width = ((p.x + sane.width).min(monitor.origin.x + monitor.size.width)
                - p.x.max(monitor.origin.x))
            .max(0.0);
            let height = ((p.y + sane.height).min(monitor.origin.y + monitor.size.height)
                - p.y.max(monitor.origin.y))
            .max(0.0);
            width as f64 * height as f64
        })
    };
    let best = monitors
        .iter()
        .filter(valid)
        .max_by(|a, b| area(a).total_cmp(&area(b)))
        .filter(|m| area(m) > 0.0)
        .or_else(|| monitors.get(primary).filter(valid))
        .or_else(|| monitors.iter().find(valid));
    let Some(monitor) = best else {
        return (if positioning { origin } else { None }, sane);
    };
    let size = Size {
        width: sane.width.min(monitor.size.width),
        height: sane.height.min(monitor.size.height),
    };
    let position = origin.map(|p| {
        Point::new(
            p.x.clamp(
                monitor.origin.x,
                monitor.origin.x + (monitor.size.width - size.width),
            ),
            p.y.clamp(
                monitor.origin.y,
                monitor.origin.y + (monitor.size.height - size.height),
            ),
        )
    });
    (if positioning { position } else { None }, size)
}

/// Repair `config`'s own frame against the monitors present at native creation.
///
/// A size that is not positive in both dimensions is unset
/// ([`WindowConfig::size`](crate::WindowConfig::size)): the OS picks it, so it
/// stays as given and bounds nothing. Its origin, if any, is still moved onto a
/// present monitor. A set size is bounded to the monitor, and the minimum size
/// with it.
pub(crate) fn repair_config_frame(
    config: &mut crate::WindowConfig,
    monitors: &[Rect],
    primary: usize,
    mode: FrameRepairMode,
) {
    let os_picks_size = !(config.size.width > 0.0 && config.size.height > 0.0);
    let (position, size) =
        repair_window_frame(config.position, config.size, monitors, primary, mode);
    config.position = position;
    if os_picks_size {
        return;
    }
    config.size = size;
    if let Some(minimum) = &mut config.min_size {
        minimum.width = minimum.width.min(config.size.width);
        minimum.height = minimum.height.min(config.size.height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window saved on a monitor (origin = physical / that monitor's scale,
    /// the `WindowHandle::outer_position` convention) is kept as saved.
    fn kept(monitors: &[Rect], saved: Point) {
        let size = Size {
            width: 400.0,
            height: 300.0,
        };
        assert_eq!(
            repair_window_frame(
                Some(saved),
                size,
                monitors,
                0,
                FrameRepairMode::PositionAndSize
            ),
            (Some(saved), size),
            "monitors {monitors:?}"
        );
    }

    #[test]
    fn mixed_dpi_macos_layout_is_one_consistent_space() {
        // Primary Retina 1440x900 pt at 2x; secondary 1920x1080 pt at 1x to its
        // right. winit's physical origin on macOS is logical x own scale.
        let monitors = [
            monitor_logical_rect((0, 0), (2880, 1800), 2.0),
            monitor_logical_rect((1440, 0), (1920, 1080), 1.0),
        ];
        assert_eq!(monitors[0], Rect::new(0.0, 0.0, 1440.0, 900.0));
        assert_eq!(monitors[1], Rect::new(1440.0, 0.0, 1920.0, 1080.0));
        kept(&monitors, Point::new(100.0, 100.0));
        kept(&monitors, Point::new(1600.0, 100.0));
        // Converting with the primary's scale instead would shrink the
        // secondary to 960x540 at x=720 and move this window off it.
        let primary_scale = monitor_logical_rect((1440, 0), (1920, 1080), 2.0);
        assert_eq!(primary_scale, Rect::new(720.0, 0.0, 960.0, 540.0));
    }

    #[test]
    fn mixed_dpi_virtual_screen_keeps_windows_on_their_own_monitor() {
        // Windows per-monitor DPI: a 4K primary at 2x and a 1080p secondary at
        // 1x to its right, both in physical virtual-screen pixels.
        let monitors = [
            monitor_logical_rect((0, 0), (3840, 2160), 2.0),
            monitor_logical_rect((3840, 0), (1920, 1080), 1.0),
        ];
        // Window at physical (200, 200) on the primary saves (100, 100); at
        // physical (4000, 100) on the secondary it saves (4000, 100).
        kept(&monitors, Point::new(100.0, 100.0));
        kept(&monitors, Point::new(4000.0, 100.0));
        // A saved frame on no present monitor still lands on the primary.
        let (origin, _) = repair_window_frame(
            Some(Point::new(9000.0, 9000.0)),
            Size {
                width: 400.0,
                height: 300.0,
            },
            &monitors,
            0,
            FrameRepairMode::PositionAndSize,
        );
        assert_eq!(origin, Some(Point::new(1520.0, 780.0)));
    }

    #[test]
    fn invalid_scale_factor_is_ignored_not_a_panic() {
        let monitors = [
            monitor_logical_rect((0, 0), (1920, 1080), 0.0),
            monitor_logical_rect((0, 0), (1920, 1080), f64::NAN),
            monitor_logical_rect((1920, 0), (1920, 1080), 1.0),
        ];
        kept(&monitors, Point::new(2000.0, 100.0));
    }

    #[test]
    fn valid_negative_monitor_frame_is_unchanged() {
        let monitors = [
            Rect::new(-1920.0, 0.0, 1920.0, 1080.0),
            Rect::new(0.0, 0.0, 1920.0, 1080.0),
        ];
        let origin = Some(Point::new(-1700.0, 100.0));
        let size = Size {
            width: 800.0,
            height: 600.0,
        };
        assert_eq!(
            repair_window_frame(origin, size, &monitors, 1, FrameRepairMode::PositionAndSize),
            (origin, size)
        );
    }
    #[test]
    fn removed_monitor_and_oversized_window_fit_primary() {
        let monitors = [Rect::new(0.0, 0.0, 1280.0, 720.0)];
        let result = repair_window_frame(
            Some(Point::new(-3000.0, 900.0)),
            Size {
                width: 2000.0,
                height: 1000.0,
            },
            &monitors,
            0,
            FrameRepairMode::PositionAndSize,
        );
        assert_eq!(
            result,
            (
                Some(Point::new(0.0, 0.0)),
                Size {
                    width: 1280.0,
                    height: 720.0
                }
            )
        );
    }
    #[test]
    fn invalid_monitors_and_frame_values_have_finite_fallbacks() {
        let monitors = [
            Rect::new(f32::NAN, 0.0, 100.0, 100.0),
            Rect::new(20.0, 30.0, 640.0, 480.0),
        ];
        let result = repair_window_frame(
            Some(Point::new(f32::NAN, 0.0)),
            Size {
                width: -1.0,
                height: f32::INFINITY,
            },
            &monitors,
            0,
            FrameRepairMode::PositionAndSize,
        );
        assert_eq!(
            result,
            (
                None,
                Size {
                    width: 640.0,
                    height: 480.0
                }
            )
        );
        let result = repair_window_frame(
            None,
            Size {
                width: -1.0,
                height: f32::NAN,
            },
            &[],
            99,
            FrameRepairMode::PositionAndSize,
        );
        assert_eq!(
            result,
            (
                None,
                Size {
                    width: 800.0,
                    height: 600.0
                }
            )
        );
    }
    /// One 1920 x 1080 monitor at the origin.
    fn desktop() -> [Rect; 1] {
        [Rect::new(0.0, 0.0, 1920.0, 1080.0)]
    }

    #[test]
    fn an_unset_size_is_left_for_the_os_to_pick() {
        // `WindowConfig::default()` remembers its frame and has no size.
        let mut config = crate::WindowConfig::default();
        assert!(config.remember_frame);
        repair_config_frame(&mut config, &desktop(), 0, FrameRepairMode::PositionAndSize);
        assert_eq!(
            (config.position, config.size),
            (None, Size::default()),
            "a zero size reaches native creation as zero: the OS picks the size"
        );
    }

    #[test]
    fn an_unset_size_keeps_the_minimum_size_and_still_repairs_the_origin() {
        let minimum = Size {
            width: 320.0,
            height: 240.0,
        };
        let mut config = crate::WindowConfig::default()
            .min_size(minimum)
            .position(Point::new(5000.0, 5000.0));
        repair_config_frame(&mut config, &desktop(), 0, FrameRepairMode::PositionAndSize);
        assert_eq!(config.size, Size::default(), "the OS still picks the size");
        assert_eq!(config.min_size, Some(minimum), "no size to bound it by");
        let origin = config.position.expect("an origin is repaired, not dropped");
        assert!(
            desktop()[0].contains(origin),
            "the origin moved onto the monitor: {origin:?}"
        );
    }

    #[test]
    fn a_set_size_is_bounded_to_the_monitor_with_its_minimum() {
        let mut config = crate::WindowConfig::default()
            .size(Size {
                width: 4000.0,
                height: 3000.0,
            })
            .min_size(Size {
                width: 2500.0,
                height: 500.0,
            });
        repair_config_frame(&mut config, &desktop(), 0, FrameRepairMode::PositionAndSize);
        assert_eq!(config.size, desktop()[0].size);
        assert_eq!(
            config.min_size,
            Some(Size {
                width: 1920.0,
                height: 500.0
            })
        );
    }

    #[test]
    fn wayland_keeps_repaired_size_without_forcing_position() {
        let result = repair_window_frame(
            Some(Point::new(50.0, 50.0)),
            Size {
                width: 1000.0,
                height: 800.0,
            },
            &[Rect::new(0.0, 0.0, 640.0, 480.0)],
            0,
            FrameRepairMode::SizeOnly,
        );
        assert_eq!(
            result,
            (
                None,
                Size {
                    width: 640.0,
                    height: 480.0
                }
            )
        );
    }
}
