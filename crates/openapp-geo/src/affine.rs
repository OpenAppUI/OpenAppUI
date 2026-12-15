//! [`Affine`] — a 2x3 affine transform matrix.

use crate::{approx_eq, EPSILON};

/// A 2x3 affine transformation matrix in row-major order.
///
/// The internal representation is a single `[f32; 6]` array `[a, b, c, d,
/// e, f]` interpreted as the homogeneous matrix
///
/// ```text
/// [ a  c  e ]
/// [ b  d  f ]
/// [ 0  0  1 ]   (implicit row)
/// ```
///
/// where columns 0 and 1 are the linear part (rotation / scale / shear) and
/// column 2 is the translation. [`Affine::transform_point`] computes
/// `(a*x + c*y + e, b*x + d*y + f)`.
///
/// # Composition convention
///
/// [`Affine::compose`] is matrix multiplication `self * other`, with the
/// post-multiplication convention: `A.compose(B).transform_point(p)` is
/// equivalent to `A.transform_point(B.transform_point(p))`. Read aloud:
/// **`A.compose(B)` means "A after B."** This convention is pinned here so
/// downstream paint code can be written without ambiguity.
///
/// # Example
///
/// ```
/// use openapp_geo::{Affine, Point};
///
/// let translate = Affine::translate(10.0, 20.0);
/// let p = translate.transform_point(Point::new (  1.0,  2.0 ));
/// assert_eq!(p, Point::new (  11.0,  22.0 ));
///
/// let scale = Affine::scale(2.0, 3.0);
/// // "scale after translate" — translate first, then scale.
/// let chain = scale.compose(translate);
/// let q = chain.transform_point(Point::new (  1.0,  2.0 ));
/// assert_eq!(q, Point::new (  22.0,  66.0 ));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine([f32; 6]);

impl Affine {
    /// The identity transform — leaves every input point unchanged.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::{Affine, Point};
    ///
    /// let p = Point::new (  3.0,  4.0 );
    /// assert_eq!(Affine::IDENTITY.transform_point(p), p);
    /// ```
    pub const IDENTITY: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// A pure translation by `(dx, dy)`.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::{Affine, Point};
    ///
    /// let t = Affine::translate(5.0, -2.0);
    /// assert_eq!(t.transform_point(Point::default()), Point::new (  5.0,  -2.0 ));
    /// ```
    #[inline]
    pub fn translate(dx: f32, dy: f32) -> Affine {
        Affine([1.0, 0.0, 0.0, 1.0, dx, dy])
    }

    /// A pure non-uniform scale by `(sx, sy)` about the origin.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::{Affine, Point};
    ///
    /// let s = Affine::scale(2.0, 3.0);
    /// assert_eq!(s.transform_point(Point::new (  1.0,  1.0 )), Point::new (  2.0,  3.0 ));
    /// ```
    #[inline]
    pub fn scale(sx: f32, sy: f32) -> Affine {
        Affine([sx, 0.0, 0.0, sy, 0.0, 0.0])
    }

    /// A pure rotation by `radians` about the origin (positive angle rotates
    /// the +x axis toward the +y axis, i.e. clockwise in screen space where
    /// y points downward).
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::{Affine, Point};
    ///
    /// // 90° rotation maps (1, 0) to ~(0, 1).
    /// let r = Affine::rotate(std::f32::consts::FRAC_PI_2);
    /// let p = r.transform_point(Point::new (  1.0,  0.0 ));
    /// assert!((p.x - 0.0).abs() < 1e-6);
    /// assert!((p.y - 1.0).abs() < 1e-6);
    /// ```
    #[inline]
    pub fn rotate(radians: f32) -> Affine {
        let (s, c) = radians.sin_cos();
        Affine([c, s, -s, c, 0.0, 0.0])
    }

    /// Compose two transforms. `A.compose(B)` is "A after B" — equivalent to
    /// matrix multiplication `A * B`, so applying it to a point gives
    /// `A.transform_point(B.transform_point(p))`.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::{Affine, Point};
    ///
    /// let a = Affine::translate(0.0, 10.0);
    /// let b = Affine::scale(2.0, 2.0);
    /// // a.compose(b) means "translate after scale": scale first, then translate.
    /// let chain = a.compose(b);
    /// let p = chain.transform_point(Point::new (  1.0,  1.0 ));
    /// assert_eq!(p, Point::new (  2.0,  12.0 ));
    /// ```
    #[inline]
    pub fn compose(self, other: Affine) -> Affine {
        let [a1, b1, c1, d1, e1, f1] = self.0;
        let [a2, b2, c2, d2, e2, f2] = other.0;
        Affine([
            a1 * a2 + c1 * b2,
            b1 * a2 + d1 * b2,
            a1 * c2 + c1 * d2,
            b1 * c2 + d1 * d2,
            a1 * e2 + c1 * f2 + e1,
            b1 * e2 + d1 * f2 + f1,
        ])
    }

    /// Compute the matrix inverse, or `None` if the matrix is singular.
    ///
    /// A matrix is treated as singular when the determinant `a*d - b*c`
    /// is within the crate's `EPSILON = 1e-6` of zero.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::{Affine, Point};
    ///
    /// // Translation-inverse witness: a transform carrying a NON-zero
    /// // translation (e, f != 0) must invert two-sided to the identity,
    /// // exercising the -(L^-1·t) translation-inverse terms. A pure
    /// // scale (e = f = 0) would leave those terms untested.
    /// let m = Affine::translate(7.0, -3.0).compose(Affine::scale(2.0, 4.0));
    /// assert!(m.compose(m.invert().unwrap()).is_identity());
    /// assert!(m.invert().unwrap().compose(m).is_identity());
    ///
    /// // The inverse maps a point back through the forward transform.
    /// let p = Point::new (  5.0,  9.0 );
    /// let round = m.invert().unwrap().transform_point(m.transform_point(p));
    /// assert!((round.x - p.x).abs() < 1e-4 && (round.y - p.y).abs() < 1e-4);
    ///
    /// // EPSILON-band singularity boundary: det just below the 1e-6
    /// // gate returns None; det above returns Some.
    /// assert!(Affine::from_array([1.0, 0.0, 0.0, 5e-7, 0.0, 0.0]).invert().is_none());
    /// assert!(Affine::from_array([1.0, 0.0, 0.0, 1e-3, 0.0, 0.0]).invert().is_some());
    ///
    /// // A scale-by-zero is singular and has no inverse.
    /// assert!(Affine::scale(0.0, 1.0).invert().is_none());
    /// ```
    #[inline]
    pub fn invert(self) -> Option<Affine> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        if det.abs() <= EPSILON {
            return None;
        }
        let inv_det = 1.0 / det;
        // Inverse of the linear part:
        //   [ a c ]^-1 = (1/det) * [  d -c ]
        //   [ b d ]                [ -b  a ]
        let ia = d * inv_det;
        let ib = -b * inv_det;
        let ic = -c * inv_det;
        let id = a * inv_det;
        // Inverse translation: -(linear_inverse * translation).
        let ie = -(ia * e + ic * f);
        let if_ = -(ib * e + id * f);
        Some(Affine([ia, ib, ic, id, ie, if_]))
    }

    /// Apply the transform to a [`Point`](crate::space::Point) in the same space.
    ///
    /// Computes `(a*x + c*y + e, b*x + d*y + f)`.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::{Affine, Point};
    ///
    /// let t = Affine::translate(1.0, 2.0);
    /// assert_eq!(t.transform_point(Point::new (  10.0,  20.0 )), Point::new (  11.0,  22.0 ));
    /// ```
    #[inline]
    pub fn transform_point<S>(self, p: crate::space::Point<S>) -> crate::space::Point<S> {
        let [a, b, c, d, e, f] = self.0;
        crate::space::Point::new(a * p.x + c * p.y + e, b * p.x + d * p.y + f)
    }

    /// Return the matrix as a `[f32; 6]` array in the same row-major
    /// order as the internal representation (`[a, b, c, d, e, f]`).
    ///
    /// Companion to [`Self::from_array`]. Useful for backends that
    /// need to push the transform into a foreign API row-by-row
    /// (e.g. forwarding pan + zoom to a `Painter::translate` +
    /// `Painter::scale` sequence in `openapp-scene`'s `SceneView<N>`).
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::Affine;
    ///
    /// let t = Affine::translate(5.0, 7.0);
    /// assert_eq!(t.as_array(), [1.0, 0.0, 0.0, 1.0, 5.0, 7.0]);
    /// ```
    #[inline]
    pub fn as_array(self) -> [f32; 6] {
        self.0
    }

    /// Construct an `Affine` from a `[f32; 6]` array in the same row-
    /// major order as [`Self::as_array`].
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::Affine;
    ///
    /// let t = Affine::from_array([1.0, 0.0, 0.0, 1.0, 5.0, 7.0]);
    /// assert_eq!(t, Affine::translate(5.0, 7.0));
    /// ```
    #[inline]
    pub fn from_array(arr: [f32; 6]) -> Affine {
        Affine(arr)
    }

    /// Test whether this transform is (approximately) the identity.
    ///
    /// Each component is compared against the corresponding identity entry
    /// (`[1, 0, 0, 1, 0, 0]`) using the crate's magnitude-relative
    /// `EPSILON = 1e-6` tolerance. The check is approximate so that a
    /// transform recovered via `compose(t, t.invert().unwrap())` reliably
    /// reports as identity even after one round of float drift.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::Affine;
    ///
    /// assert!(Affine::IDENTITY.is_identity());
    /// assert!(!Affine::translate(1.0, 0.0).is_identity());
    /// ```
    #[inline]
    pub fn is_identity(self) -> bool {
        let [a, b, c, d, e, f] = self.0;
        approx_eq(a, 1.0)
            && approx_eq(b, 0.0)
            && approx_eq(c, 0.0)
            && approx_eq(d, 1.0)
            && approx_eq(e, 0.0)
            && approx_eq(f, 0.0)
    }
}
