//! Coordinates whose spaces are part of their types.
//!
//! A space marker prevents accidental mixing of coordinate systems. It does
//! not identify a particular window or widget: mounted crossings additionally
//! require the widget crate's owner-bound Frame. The geometry types here have
//! no cast and no cross-space From/Into conversion. Explicit scalar
//! construction declares a point in a space; it is not a substitute for a
//! Frame conversion. (A paint value that carries geometry — a gradient, a
//! pattern — can be re-tagged with its `in_space` method once the caller has
//! already made its numbers local to the target space.)
//!
//! The crate-root Point/Rect names alias these same carriers in Window space.
//! Internal committed/local consumers must declare their own marker; a default
//! Window alias does not by itself prove an internal callsite was migrated.
//!
//! ```
//! use openapp_geo::space::{Local, Point, Rect};
//! let bounds = Rect::<Local>::new(0.0, 0.0, 20.0, 30.0);
//! assert!(bounds.contains(Point::<Local>::new(3.0, 4.0)));
//! ```
//! A window point cannot be compared with a local rectangle:
//! ```compile_fail
//! use openapp_geo::space::{Local, Window, Point, Rect};
//! let bounds = Rect::<Local>::new(0.0, 0.0, 20.0, 30.0);
//! bounds.contains(Point::<Window>::new(3.0, 4.0));
//! ```
//! Committed recipient coordinates are distinct from window coordinates:
//! ```compile_fail
//! use openapp_geo::space::{Committed, Window, Point};
//! let _: Point<Committed> = Point::<Window>::new(3.0, 4.0);
//! ```
use crate::Size;
use std::{fmt, marker::PhantomData};

/// Window-local coordinates in logical pixels (before the scale factor),
/// before conversion for a receiving widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {}
/// A recipient's committed, offset-free coordinates after ancestor conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Committed {}
/// Coordinates relative to a receiving widget's own origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Local {}

/// Scroll-content coordinates belonging to a named viewport frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {}
/// Coordinates after the frame's horizontal direction mapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visual {}
/// Coordinates produced by a widget-owned view transform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {}
/// Root-relative coordinates of an ordinary detached popup solve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popup {}
/// Coordinates of an explicitly prepared detached fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detached {}

/// Bitmap source pixels, independent of the receiving drawing frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImagePixels {}

/// A logical-pixel point declared in coordinate space `S`.
///
/// The space is part of the type: a point in one space cannot be passed where
/// another space is expected, and there is no cast between spaces.
pub struct Point<S = Window> {
    /// Horizontal coordinate in this space.
    pub x: f32,
    /// Vertical coordinate in this space.
    pub y: f32,
    space: PhantomData<fn() -> S>,
}
impl<S> Point<S> {
    /// The origin in this declared coordinate space.
    pub const ZERO: Self = Self::new(0.0, 0.0);
    /// Declare a point in `S`; converting an existing point needs its Frame.
    pub const fn new(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            space: PhantomData,
        }
    }
}
impl<S> Copy for Point<S> {}
impl<S> Clone for Point<S> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<S> Default for Point<S> {
    fn default() -> Self {
        Self::new(0.0, 0.0)
    }
}
impl<S> PartialEq for Point<S> {
    fn eq(&self, other: &Self) -> bool {
        self.x == other.x && self.y == other.y
    }
}
impl<S> fmt::Debug for Point<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Point")
            .field("x", &self.x)
            .field("y", &self.y)
            .finish()
    }
}

/// An axis-aligned rectangle whose origin and point operations share `S`.
///
/// Its operations, `contains` and `intersection` among them, only accept
/// geometry declared in the same space; mixing spaces does not compile.
pub struct Rect<S = Window> {
    /// Origin in the declared coordinate space.
    pub origin: Point<S>,
    /// Logical-pixel extent; a size alone has no origin or coordinate frame.
    pub size: Size,
}
impl<S> Rect<S> {
    /// Declare a rectangle in `S` from logical coordinates and extents.
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            origin: Point::new(x, y),
            size: Size { width, height },
        }
    }
}
impl<S> Copy for Rect<S> {}
impl<S> Clone for Rect<S> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<S> Default for Rect<S> {
    fn default() -> Self {
        Self::new(0.0, 0.0, 0.0, 0.0)
    }
}
impl<S> PartialEq for Rect<S> {
    fn eq(&self, other: &Self) -> bool {
        self.origin == other.origin && self.size == other.size
    }
}
impl<S> fmt::Debug for Rect<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rect")
            .field("origin", &self.origin)
            .field("size", &self.size)
            .finish()
    }
}

// Total floating-point equality is identical for every marker. Explicit
// destructuring retains the old exhaustive-field pin, including the phantom.
impl<S> crate::MemoEq for Point<S> {
    fn memo_eq(&self, other: &Self) -> bool {
        let Self {
            x: _,
            y: _,
            space: _,
        } = self;
        crate::MemoEq::memo_eq(&self.x, &other.x) && crate::MemoEq::memo_eq(&self.y, &other.y)
    }
}
impl<S> crate::MemoEq for Rect<S> {
    fn memo_eq(&self, other: &Self) -> bool {
        let Self { origin: _, size: _ } = self;
        crate::MemoEq::memo_eq(&self.origin, &other.origin)
            && crate::MemoEq::memo_eq(&self.size, &other.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn markers_add_no_storage_and_containment_is_half_open() {
        assert_eq!(
            std::mem::size_of::<Point<Window>>(),
            std::mem::size_of::<crate::Point>()
        );
        assert_eq!(
            std::mem::size_of::<Rect<Local>>(),
            std::mem::size_of::<crate::Rect>()
        );
        let rect = Rect::<Local>::new(10.0, 20.0, 30.0, 40.0);
        assert!(rect.contains(Point::new(10.0, 20.0)));
        assert!(!rect.contains(Point::new(40.0, 30.0)));
        assert!(!rect.contains(Point::new(20.0, 60.0)));
        assert!(!rect.contains(Point::new(f32::NAN, 30.0)));
        assert!(!Rect::<Local>::default().contains(Point::default()));
    }
    #[test]
    fn generic_rect_keeps_the_existing_region_math_without_marker_bounds() {
        struct MarkerWithoutTraits;
        let r = Rect::<MarkerWithoutTraits>::new(10.0, 20.0, 100.0, 80.0);
        let copy = r;
        assert_eq!(r, copy);
        assert_eq!(r.inset(-2.0), Rect::new(8.0, 18.0, 104.0, 84.0));
        let (strip, content) = r.split_edge(crate::RectEdge::Right, 20.0, 5.0);
        assert_eq!(strip, Rect::new(90.0, 20.0, 20.0, 80.0));
        assert_eq!(content, Rect::new(10.0, 20.0, 75.0, 80.0));
        assert_eq!(
            r.grid_cell(4, 2, 3, 1),
            Some(Rect::new(85.0, 60.0, 25.0, 40.0))
        );
        assert_eq!(r.intersection(Rect::new(110.0, 20.0, 10.0, 80.0)), None);
        assert_eq!(r.intersection(Rect::new(20.0, 25.0, f32::NAN, 10.0)), None);
        assert_eq!(r.centered_square(200.0), Rect::new(20.0, 20.0, 80.0, 80.0));
        assert_eq!(r.normalized_corner_radius(f32::INFINITY), 0.0);
        assert_eq!(r.capsule_radius(), 40.0);
    }

    #[test]
    fn generic_memo_equality_retains_nan_and_signed_zero_policies() {
        use crate::MemoEq;
        let a = Rect::<Local>::new(f32::from_bits(0x7fc0_0001), -0.0, 20.0, 30.0);
        let b = Rect::<Local>::new(f32::from_bits(0x7fc0_0011), 0.0, 20.0, 30.0);
        assert!(a.memo_eq(&b));
        assert_ne!(a, b);
        assert!(!a.memo_eq(&Rect::new(f32::NAN, 0.0, 21.0, 30.0)));
        assert_eq!(
            Point::<Local>::new(-0.0, 0.0).x.to_bits(),
            (-0.0f32).to_bits()
        );
        assert_eq!(Point::<Local>::ZERO, Point::default());
    }

    #[test]
    fn default_window_aliases_are_the_same_carriers_with_stable_debug() {
        let point: crate::Point = Point::<Window>::new(1.0, -0.0);
        let rect: crate::Rect = Rect::<Window>::new(1.0, 2.0, 3.0, 4.0);
        assert_eq!(format!("{point:?}"), "Point { x: 1.0, y: -0.0 }");
        assert_eq!(
            format!("{rect:?}"),
            "Rect { origin: Point { x: 1.0, y: 2.0 }, size: Size { width: 3.0, height: 4.0 } }"
        );
        assert_eq!(
            std::mem::size_of::<Point<Local>>(),
            2 * std::mem::size_of::<f32>()
        );
        assert_eq!(
            std::mem::size_of::<Rect<Local>>(),
            4 * std::mem::size_of::<f32>()
        );
    }
}
