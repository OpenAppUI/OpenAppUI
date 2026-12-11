//! Shared content box for the checkbox/switch labeled-control family.
use openapp_geo::{ContentInsets, Insets, RectEdge, Size};

/// The labeled-control padding box — the stock pack over the cascade's spacing
/// ramp, mirrored under RTL.
fn insets(rtl: bool, spacing: &openapp_style::SpacingScale) -> ContentInsets {
    let ltr = openapp_style::defaults::labeled_control_padding(spacing);
    ContentInsets::new(Insets {
        top: ltr.top,
        bottom: ltr.bottom,
        left: if rtl { ltr.right } else { ltr.left },
        right: if rtl { ltr.left } else { ltr.right },
    })
}
pub(crate) fn intrinsic(
    control: Size,
    label: Size,
    gap: f32,
    spacing: &openapp_style::SpacingScale,
) -> Size {
    insets(false, spacing).expand(Size {
        width: control.width + gap + label.width,
        height: control.height.max(label.height),
    })
}
pub(crate) fn regions<S>(
    bounds: openapp_geo::space::Rect<S>,
    preferred: Size,
    gap: f32,
    rtl: bool,
    spacing: &openapp_style::SpacingScale,
) -> (openapp_geo::space::Rect<S>, openapp_geo::space::Rect<S>) {
    let content = insets(rtl, spacing).content_rect(bounds);
    let preferred = Size {
        width: openapp_geo::finitize_length(preferred.width),
        height: openapp_geo::finitize_length(preferred.height),
    };
    let scale = if preferred.width > 0.0 && preferred.height > 0.0 {
        (content.size.width / preferred.width)
            .min(content.size.height / preferred.height)
            .min(1.0)
    } else {
        0.0
    };
    let width = preferred.width * scale;
    let height = preferred.height * scale;
    let (mut control, label) = content.split_edge(
        if rtl { RectEdge::Right } else { RectEdge::Left },
        width,
        gap,
    );
    control.origin.y += (content.size.height - height) * 0.5;
    control.size.height = height;
    (control, label)
}
/// Prepared geometry shared by single- and two-thumb linear controls.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct LinearTrack {
    pub direction: openapp_geo::LayoutDirection,
    pub start: f32,
    pub len: f32,
    pub cross: f32,
    pub readout: f32,
    pub radius: f32,
}
impl LinearTrack {
    /// Inverse projection for pointer input. The epsilon guard is shared by
    /// single and range sliders; vertical value grows toward the top.
    pub(crate) fn fraction(
        self,
        axis: openapp_geo::Orientation,
        point: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> f32 {
        let travel = self.len.max(f32::EPSILON);
        match axis {
            openapp_geo::Orientation::Horizontal => {
                self.direction.fraction((point.x - self.start) / travel)
            }
            openapp_geo::Orientation::Vertical => 1.0 - (point.y - self.start) / travel,
        }
        .clamp(0.0, 1.0)
    }
    pub(crate) fn position(self, axis: openapp_geo::Orientation, fraction: f32) -> f32 {
        self.start
            + match axis {
                openapp_geo::Orientation::Horizontal => self.direction.fraction(fraction),
                openapp_geo::Orientation::Vertical => 1.0 - fraction,
            } * self.len
    }
    pub(crate) fn point(
        self,
        axis: openapp_geo::Orientation,
        fraction: f32,
    ) -> openapp_geo::space::Point<openapp_geo::space::Local> {
        let position = self.position(axis, fraction);
        match axis {
            openapp_geo::Orientation::Horizontal => {
                openapp_geo::space::Point::new(position, self.cross)
            }
            openapp_geo::Orientation::Vertical => {
                openapp_geo::space::Point::new(self.cross, position)
            }
        }
    }
    /// A typed visual interval, including RTL placement within the rail.
    pub(crate) fn interval(
        self,
        axis: openapp_geo::Orientation,
        from: f32,
        to: f32,
        thickness: f32,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Visual> {
        use openapp_geo::{
            space::{Local, Rect},
            Orientation,
        };
        let (lo, hi) = (from.min(to), from.max(to));
        let (rail, interval) = match axis {
            Orientation::Horizontal => (
                Rect::<Local>::new(
                    self.start,
                    self.cross - thickness * 0.5,
                    self.len,
                    thickness,
                ),
                Rect::<Local>::new(
                    self.start + lo * self.len,
                    self.cross - thickness * 0.5,
                    ((hi - lo) * self.len).max(0.0),
                    thickness,
                ),
            ),
            Orientation::Vertical => (
                Rect::<Local>::new(
                    self.cross - thickness * 0.5,
                    self.start,
                    thickness,
                    self.len,
                ),
                Rect::<Local>::new(
                    self.cross - thickness * 0.5,
                    self.position(axis, hi),
                    thickness,
                    ((hi - lo) * self.len).max(0.0),
                ),
            ),
        };
        self.direction.visual(rail, interval)
    }
    pub(crate) fn horizontal(
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        readout: f32,
        diameter: f32,
        geometry: &openapp_widget::GeometryBounds,
    ) -> Self {
        let direction = geometry
            .direction()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        Self::horizontal_in_direction(bounds, readout, diameter, direction)
    }
    pub(crate) fn horizontal_in_direction(
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        readout: f32,
        diameter: f32,
        direction: openapp_geo::LayoutDirection,
    ) -> Self {
        let (readout, rail) = bounds.split_edge(RectEdge::Right, readout, 0.0);
        let rail = direction.visual(bounds, rail);
        let radius = rail.normalized_corner_radius(openapp_geo::finitize_length(diameter) * 0.5);
        Self {
            direction,
            start: rail.origin.x + radius,
            len: (rail.size.width - 2.0 * radius).max(0.0),
            cross: rail.origin.y + rail.size.height * 0.5,
            readout: readout.size.width,
            radius,
        }
    }
    pub(crate) fn vertical(
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        readout: f32,
        diameter: f32,
        geometry: &openapp_widget::GeometryBounds,
    ) -> Self {
        let direction = geometry
            .direction()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        Self::vertical_in_direction(bounds, readout, diameter, direction)
    }
    pub(crate) fn vertical_in_direction(
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        readout: f32,
        diameter: f32,
        direction: openapp_geo::LayoutDirection,
    ) -> Self {
        let (rail, _) = bounds.split_edge(RectEdge::Left, diameter, 0.0);
        let rail = direction.visual(bounds, rail);
        let radius = rail.capsule_radius();
        Self {
            direction,
            start: rail.origin.y + radius,
            len: (rail.size.height - 2.0 * radius).max(0.0),
            cross: rail.origin.x + rail.size.width * 0.5,
            readout: openapp_geo::finitize_length(readout),
            radius,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_geo::Rect;
    #[test]
    fn labeled_controls_share_intrinsic_insets() {
        assert_eq!(
            intrinsic(
                Size {
                    width: 20.0,
                    height: 20.0
                },
                Size {
                    width: 40.0,
                    height: 14.0
                },
                5.0,
                &openapp_style::SpacingScale::baseline(),
            ),
            // control + gap + label, inside the stock padding box: `sm` on the
            // leading / top / bottom edges, `half(lg)` trailing.
            Size {
                width: 4.0 + 20.0 + 5.0 + 40.0 + 6.0,
                height: 4.0 + 20.0 + 4.0
            }
        );
    }
    #[test]
    fn rtl_mirrors_control_and_label_regions() {
        let b = Rect::new(10.0, 20.0, 100.0, 32.0);
        let (a, l) = regions(
            b,
            Size {
                width: 20.0,
                height: 20.0,
            },
            5.0,
            false,
            &openapp_style::SpacingScale::baseline(),
        );
        let (r, rl) = regions(
            b,
            Size {
                width: 20.0,
                height: 20.0,
            },
            5.0,
            true,
            &openapp_style::SpacingScale::baseline(),
        );
        assert_eq!(r.origin.x, 120.0 - a.origin.x - a.size.width);
        assert_eq!(rl.size, l.size);
    }
    #[test]
    fn tiny_content_has_no_chrome() {
        let (c, l) = regions(
            Rect::new(10.0, 20.0, 1.0, 1.0),
            Size {
                width: 20.0,
                height: 20.0,
            },
            5.0,
            false,
            &openapp_style::SpacingScale::baseline(),
        );
        assert_eq!(c.size, Size::default());
        assert_eq!(l.size, Size::default());
        assert_eq!(c.origin.x, 11.0);
    }
}

#[cfg(test)]
mod linear_projection_tests {
    use super::*;
    use openapp_geo::{
        space::{Local, Point},
        LayoutDirection, Orientation,
    };
    #[test]
    fn track_projection_and_intervals_agree_for_both_axes_directions_and_offsets() {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for axis in [Orientation::Horizontal, Orientation::Vertical] {
                let track = LinearTrack {
                    direction,
                    start: 10.0,
                    len: 80.0,
                    cross: 30.0,
                    radius: 8.0,
                    readout: 0.0,
                };
                for fraction in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    let point = track.point(axis, fraction);
                    assert!((track.fraction(axis, point) - fraction).abs() < 0.00001);
                }
                let full = track.interval(axis, 0.0, 1.0, 4.0);
                let part = track.interval(axis, 0.0, 0.25, 4.0);
                match axis {
                    Orientation::Horizontal => {
                        assert_eq!(full.size.width, 80.0);
                        assert_eq!(part.size.width, 20.0);
                        assert_eq!(part.origin.x, if direction.is_rtl() { 70.0 } else { 10.0 });
                    }
                    Orientation::Vertical => {
                        assert_eq!(full.size.height, 80.0);
                        assert_eq!(part.size.height, 20.0);
                        assert_eq!(part.origin.y, 70.0);
                    }
                }
                let empty = LinearTrack { len: 0.0, ..track };
                let fraction = empty.fraction(axis, Point::<Local>::new(10.0, 10.0));
                assert!(fraction.is_finite() && (0.0..=1.0).contains(&fraction));
                assert!(
                    empty.interval(axis, 0.0, 1.0, 4.0).size.width == 0.0
                        || empty.interval(axis, 0.0, 1.0, 4.0).size.height == 0.0
                );
            }
        }
    }
}
