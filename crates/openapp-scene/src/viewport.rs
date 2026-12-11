//! Typed finite scene viewport: pan, rotation and positive scale on each axis.
//! Ordinary `with_zoom` and zoom gestures preserve uniform scaling. Editors such
//! as TimelineView opt into independent axes through `with_axis_zoom` and
//! `zoomed_axes_at`, keeping track heights fixed while expanding time.
//!
//! Each axis uses the same bounded `Zoom` type. The derived affine stays
//! invertible; shear, reflections and per-object distortion remain the concern
//! of `SceneNode::scene_transform`. No second matrix or inverse is stored.
//!
//! Non-singularity is necessary but not sufficient: `pan` and `rotation` are a
//! `Point` and an `f32`, so a non-finite *input* (`NaN`/±∞) would still poison
//! the derived matrix even though it stays "invertible in form". The mutators
//! ([`Viewport::with_pan`] / [`Viewport::panned_by`] / [`Viewport::with_rotation`]
//! / [`Viewport::rotated_at`]) therefore neutralise non-finite inputs to a
//! no-op, the pan/rotation analogue of [`Zoom::new`]'s NaN clamp — so every
//! viewport is fully finite. Fields are private; overflowing mutation results
//! leave the prior viewport intact, so `to_affine()` never yields NaN or infinity.
//!
//! Rotation supports angled drafting; independent scale supports time-oriented
//! editors. Reflections and shear remain per-object concerns.

use openapp_geo::space::{Local, Point};
use openapp_geo::{finite_or, Affine};

/// The stock lower zoom bound — [`ZoomBounds::default`]'s `min`.
pub(crate) const STOCK_ZOOM_MIN: f32 = 0.1;
/// The stock upper zoom bound — [`ZoomBounds::default`]'s `max`.
pub(crate) const STOCK_ZOOM_MAX: f32 = 10.0;

/// The band a viewport's zoom is clamped into — finite, strictly positive and
/// ordered by construction, so a [`Zoom`] clamped into it always yields an
/// invertible viewport. The stock band is `0.1 ..= 10` ([`Self::default`]); a
/// [`crate::SceneView`] takes its band from [`ViewportGestures::zoom_bounds`].
///
/// ```
/// use openapp_scene::ZoomBounds;
/// let stock = ZoomBounds::default();
/// assert!(stock.min() > 0.0 && stock.min() < 1.0 && stock.max() > 1.0);
/// let narrow = ZoomBounds::new(0.5, 2.0);
/// assert_eq!(narrow.clamp(9.0), 2.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomBounds {
    pub(crate) min: f32,
    pub(crate) max: f32,
}

impl ZoomBounds {
    /// The band `min ..= max`, sanitised so the invariant always holds: a
    /// non-finite or non-positive `min` falls back to the stock floor, a
    /// non-finite `max` to the stock ceiling, and a reversed pair is swapped.
    pub fn new(min: f32, max: f32) -> Self {
        let min = if min.is_finite() && min > 0.0 {
            min
        } else {
            STOCK_ZOOM_MIN
        };
        let max = if max.is_finite() && max > 0.0 {
            max
        } else {
            STOCK_ZOOM_MAX
        };
        if min <= max {
            Self { min, max }
        } else {
            Self { min: max, max: min }
        }
    }

    /// The smallest zoom the band permits (`> 0`).
    pub fn min(self) -> f32 {
        self.min
    }

    /// The largest zoom the band permits (`>= min`).
    pub fn max(self) -> f32 {
        self.max
    }

    /// `factor` clamped into the band; a `NaN` factor is read as `1.0` first,
    /// so the result is always finite and in band.
    pub fn clamp(self, factor: f32) -> f32 {
        let factor = if factor.is_nan() { 1.0 } else { factor };
        factor.clamp(self.min, self.max)
    }
}

impl Default for ZoomBounds {
    /// The stock band, `0.1 ..= 10`.
    fn default() -> Self {
        Self {
            min: STOCK_ZOOM_MIN,
            max: STOCK_ZOOM_MAX,
        }
    }
}

/// A uniform zoom factor, clamped-by-construction into a [`ZoomBounds`] band.
///
/// There is no way to construct a [`Zoom`] outside a band (or a `NaN` one):
/// [`Zoom::new`] (the stock band) and [`Zoom::clamped`] (a given band) are the
/// only constructors and both clamp. This is the "parse, don't validate" core
/// of the viewport — every consumer can rely on `0 < min ≤ zoom ≤ max` without
/// re-checking, which is exactly what makes the derived matrix unconditionally
/// invertible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom(f32);

impl Zoom {
    /// Zoom factor `1.0` (no magnification).
    pub const ONE: Zoom = Zoom(1.0);

    /// Construct a zoom clamped into the stock band ([`ZoomBounds::default`]);
    /// a `NaN` factor maps to [`Zoom::ONE`] so the invariant (a finite, in-band
    /// factor) always holds. A view with its own band uses [`Self::clamped`].
    pub fn new(factor: f32) -> Self {
        Self::clamped(factor, ZoomBounds::default())
    }

    /// Construct a zoom clamped into `bounds` (`NaN` reads as `1.0` first).
    pub fn clamped(factor: f32, bounds: ZoomBounds) -> Self {
        Zoom(bounds.clamp(factor))
    }

    /// The clamped factor, guaranteed finite and inside the band it was
    /// constructed with.
    pub fn get(self) -> f32 {
        self.0
    }
}

impl Default for Zoom {
    fn default() -> Self {
        Zoom::ONE
    }
}

/// A scene viewport: pan, positive axis scales and rotation.
///
/// Finite and always-invertible by construction (see the module docs). The `Affine` consumers need is derived via [`Self::to_affine`]; the
/// total screen→scene inverse is [`Self::screen_to_scene`].
///
/// Convention: a scene-space point `p` maps to screen space as
/// `screen = pan + R(rotation) · (zoom · p)` — i.e. scale, then rotate, then
/// translate. `rotation` is in radians and matches [`Affine::rotate`]
/// (clockwise in the y-down screen space).
/// Public mutation cannot bypass validation:
/// ```compile_fail
/// let mut viewport = openapp_scene::Viewport::IDENTITY;
/// viewport.rotation = f32::NAN;
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Viewport {
    /// Screen-space translation of the scene origin (the pan offset).
    pan: Point<Local>,
    /// Horizontal zoom factor (clamped by [`Zoom`]).
    zoom: Zoom,
    vertical_zoom: Zoom,
    /// Rotation in radians (clockwise, matching [`Affine::rotate`]).
    rotation: f32,
}

impl Viewport {
    /// The identity viewport: no pan, zoom `1.0`, no rotation.
    pub const IDENTITY: Viewport = Viewport {
        pan: Point::<Local>::new(0.0, 0.0),
        zoom: Zoom::ONE,
        vertical_zoom: Zoom::ONE,
        rotation: 0.0,
    };

    /// Alias for [`Viewport::IDENTITY`].
    pub fn new() -> Self {
        Self::IDENTITY
    }

    /// Screen-space translation of the scene origin.
    pub fn pan(self) -> Point<Local> {
        self.pan
    }

    /// The finite, positive horizontal zoom (also vertical for uniform views).
    pub fn zoom(self) -> Zoom {
        self.zoom
    }

    /// Vertical zoom, equal to zoom() for ordinary uniform viewports.
    pub fn vertical_zoom(self) -> Zoom {
        self.vertical_zoom
    }

    /// This viewport with independent horizontal and vertical zooms, set
    /// through the same transform. Build each with [`Zoom::new`] or
    /// [`Zoom::clamped`], as for [`Self::with_zoom`].
    pub fn with_axis_zoom(mut self, horizontal: Zoom, vertical: Zoom) -> Self {
        self.zoom = horizontal;
        self.vertical_zoom = vertical;
        self
    }

    /// Zoom one or both axes about a fixed screen point, each axis clamped into
    /// `bounds` — the caller's configured [`ViewportGestures::zoom_bounds`], as
    /// in [`Self::zoomed_at_within`].
    pub fn zoomed_axes_at(
        self,
        focal: Point<Local>,
        horizontal: f32,
        vertical: f32,
        bounds: ZoomBounds,
    ) -> Self {
        self.reanchored(
            finite_point(focal),
            Zoom::clamped(self.zoom.get() * horizontal, bounds),
            Zoom::clamped(self.vertical_zoom.get() * vertical, bounds),
            self.rotation,
        )
    }

    /// Clockwise rotation in radians.
    pub fn rotation(self) -> f32 {
        self.rotation
    }

    /// This viewport with `pan` replaced. Non-finite components (`NaN`/±∞)
    /// are neutralised to `0.0` so the finiteness invariant always holds.
    pub fn with_pan(mut self, pan: Point<Local>) -> Self {
        self.pan = Point::new(finite_or(pan.x, 0.0), finite_or(pan.y, 0.0));
        self
    }

    /// This viewport with `zoom` replaced. Build the zoom with [`Zoom::new`]
    /// (the stock band) or [`Zoom::clamped`] (any band, such as the view's
    /// [`ViewportGestures::zoom_bounds`]); [`crate::SceneView::set_viewport`]
    /// clamps it into the view's band either way.
    pub fn with_zoom(mut self, zoom: Zoom) -> Self {
        self.zoom = zoom;
        self.vertical_zoom = zoom;
        self
    }

    /// This viewport with both axis zooms clamped into `bounds`.
    pub(crate) fn clamped_to(mut self, bounds: ZoomBounds) -> Self {
        self.zoom = Zoom::clamped(self.zoom.get(), bounds);
        self.vertical_zoom = Zoom::clamped(self.vertical_zoom.get(), bounds);
        self
    }

    /// This viewport with `rotation` (radians) replaced. A non-finite
    /// `radians` (`NaN`/±∞) is neutralised to `0.0`.
    pub fn with_rotation(mut self, radians: f32) -> Self {
        self.rotation = finite_or(radians, 0.0);
        self
    }

    /// Translate the pan by `(dx, dy)` **screen-space** pixels. A non-finite
    /// delta component (`NaN`/±∞ — e.g. from a degenerate trackpad gesture) is
    /// treated as `0.0`. If the resulting pan overflows, the operation is a no-op.
    pub fn panned_by(mut self, dx: f32, dy: f32) -> Self {
        let dx = finite_or(dx, 0.0);
        let dy = finite_or(dy, 0.0);
        let pan = Point::new(self.pan.x + dx, self.pan.y + dy);
        if pan.x.is_finite() && pan.y.is_finite() {
            self.pan = pan;
        }
        self
    }

    /// Multiply the zoom by `factor` (clamped into the stock band), keeping the
    /// scene point under the screen-space `focal` point fixed on screen.
    ///
    /// This is the standard "zoom toward the cursor" gesture: the scene point
    /// the cursor was over stays under the cursor after the zoom. A non-finite
    /// `focal` (`NaN`/±∞) is treated as the origin and `factor` is clamped by
    /// [`Zoom::new`], so the result is always finite. A view with its own band
    /// uses [`Self::zoomed_at_within`].
    pub fn zoomed_at(self, focal: Point<Local>, factor: f32) -> Self {
        self.zoomed_at_within(focal, factor, ZoomBounds::default())
    }

    /// [`Self::zoomed_at`] with the new zoom clamped into `bounds` — the
    /// [`crate::SceneView`] gesture path, which applies the configured
    /// [`ViewportGestures::zoom_bounds`]. The focal stays fixed for any
    /// factor, clamped or not. An unrepresentable pan leaves the viewport unchanged,
    /// so a band never breaks the zoom-toward-cursor
    /// invariant.
    pub fn zoomed_at_within(self, focal: Point<Local>, factor: f32, bounds: ZoomBounds) -> Self {
        // Guard the focal so a non-finite point can't poison `pan` (the gesture
        // path always supplies a finite cursor pos; this guards a direct caller).
        let focal = finite_point(focal);
        let new_zoom = Zoom::clamped(self.zoom.get() * factor, bounds);
        self.reanchored(
            focal,
            new_zoom,
            Zoom::clamped(self.vertical_zoom.get() * factor, bounds),
            self.rotation,
        )
    }

    /// Rotate by `delta` radians, keeping the scene point under the
    /// screen-space `focal` point fixed on screen. A non-finite `delta`
    /// (`NaN`/±∞) is treated as `0.0` (no rotation) and a non-finite `focal` as
    /// the origin. An overflowing rotation or pan leaves the viewport unchanged.
    pub fn rotated_at(self, focal: Point<Local>, delta: f32) -> Self {
        let focal = finite_point(focal);
        let rotation = self.rotation + finite_or(delta, 0.0);
        if !rotation.is_finite() {
            return self;
        }
        self.reanchored(focal, self.zoom, self.vertical_zoom, rotation)
    }

    // Evaluate focal arithmetic in f64 so finite f32 operands do not overflow
    // intermediate sums/products. Reject a final pan outside f32's range as a
    // whole operation, preserving both the focal and finite-transform contract.
    fn reanchored(
        self,
        focal: Point<Local>,
        zoom: Zoom,
        vertical_zoom: Zoom,
        rotation: f32,
    ) -> Self {
        let (sin, cos) = (self.rotation as f64).sin_cos();
        let dx = focal.x as f64 - self.pan.x as f64;
        let dy = focal.y as f64 - self.pan.y as f64;
        let x = (cos * dx + sin * dy) / self.zoom.get() as f64 * zoom.get() as f64;
        let y =
            (-sin * dx + cos * dy) / self.vertical_zoom.get() as f64 * vertical_zoom.get() as f64;
        let (sin, cos) = (rotation as f64).sin_cos();
        let pan = Point::new(
            (focal.x as f64 - (cos * x - sin * y)) as f32,
            (focal.y as f64 - (sin * x + cos * y)) as f32,
        );
        if pan.x.is_finite() && pan.y.is_finite() {
            Self {
                pan,
                zoom,
                vertical_zoom,
                rotation,
            }
        } else {
            self
        }
    }

    /// The screen-space affine projection of this viewport:
    /// `translate(pan) · rotate(rotation) · scale(zoom, vertical_zoom)`.
    ///
    /// This is what the paint pass composes onto the painter and what the
    /// cull maps node bounds through — derived fresh each time, never stored.
    pub fn to_affine(self) -> Affine {
        let z = self.zoom.get();
        Affine::translate(self.pan.x, self.pan.y)
            .compose(Affine::rotate(self.rotation))
            .compose(Affine::scale(z, self.vertical_zoom.get()))
    }

    /// Uniform absolute `zoom` about a fixed screen point. Independent axes are
    /// reset to the same scale by this command. The zoom carries its band:
    /// build it with [`Zoom::clamped`] for a view's
    /// [`ViewportGestures::zoom_bounds`]. A relative change is a factor, not a
    /// zoom, and goes through [`Self::zoomed_at_within`].
    pub fn zoomed_to(self, focal: Point<Local>, zoom: Zoom) -> Self {
        self.reanchored(finite_point(focal), zoom, zoom, self.rotation)
    }

    /// Center a finite, positive content rectangle in a positive logical viewport.
    /// Retains both axis scales and rotation. Invalid or overflowing geometry
    /// returns None rather than poisoning the camera.
    pub fn centered_on(
        self,
        content: openapp_geo::space::Rect<Local>,
        size: openapp_geo::Size,
    ) -> Option<Self> {
        let b = content;
        if !valid_frame(content, size) {
            return None;
        }
        let x = (f64::from(b.origin.x) + f64::from(b.size.width) / 2.) * f64::from(self.zoom.get());
        let y = (f64::from(b.origin.y) + f64::from(b.size.height) / 2.)
            * f64::from(self.vertical_zoom.get());
        let (sin, cos) = f64::from(self.rotation).sin_cos();
        let pan = Point::new(
            (f64::from(size.width) / 2. - cos * x + sin * y) as f32,
            (f64::from(size.height) / 2. - sin * x - cos * y) as f32,
        );
        (pan.x.is_finite() && pan.y.is_finite()).then_some(Self { pan, ..self })
    }

    /// Fit a finite positive content rectangle, preserving rotation. The
    /// existing contain-size helper chooses uniform scale; `bounds` can limit
    /// containment. Padding is logical pixels on every edge. Empty, invalid or
    /// unrepresentable inputs return None and callers retain their prior view.
    pub fn fitted_to(
        self,
        content: openapp_geo::space::Rect<Local>,
        size: openapp_geo::Size,
        padding: f32,
        bounds: ZoomBounds,
    ) -> Option<Self> {
        self.fit_frame(content, size, padding, bounds, false)
    }

    /// Fit the rotated content width, keeping its top visible when taller than
    /// the viewport. Shares validation, rotation and centering with `fitted_to`.
    pub fn fitted_to_width(
        self,
        content: openapp_geo::space::Rect<Local>,
        size: openapp_geo::Size,
        padding: f32,
        bounds: ZoomBounds,
    ) -> Option<Self> {
        self.fit_frame(content, size, padding, bounds, true)
    }

    fn fit_frame(
        self,
        content: openapp_geo::space::Rect<Local>,
        size: openapp_geo::Size,
        padding: f32,
        bounds: ZoomBounds,
        width_only: bool,
    ) -> Option<Self> {
        if !padding.is_finite() || padding < 0. {
            return None;
        }
        if !valid_frame(content, size) {
            return None;
        }
        let (sin, cos) = self.rotation.sin_cos();
        let rotated = openapp_geo::Size {
            width: cos.abs() * content.size.width + sin.abs() * content.size.height,
            height: sin.abs() * content.size.width + cos.abs() * content.size.height,
        };
        let room = openapp_geo::Size {
            width: size.width - 2. * padding,
            height: size.height - 2. * padding,
        };
        let fitted = openapp_geo::fit_intrinsic_size(rotated, room, false)?;
        let zoom = Zoom::clamped(
            if width_only {
                room.width / rotated.width
            } else {
                fitted.width / rotated.width
            },
            bounds,
        );
        let centered = Self {
            zoom,
            vertical_zoom: zoom,
            ..self
        }
        .centered_on(content, size)?;
        if width_only {
            let shift = ((f64::from(rotated.height) * f64::from(zoom.get())
                - f64::from(room.height))
            .max(0.)
                / 2.) as f32;
            shift.is_finite().then(|| centered.panned_by(0., shift))
        } else {
            Some(centered)
        }
    }

    /// Map a screen-space point back into scene space.
    ///
    /// **Total** — never `None` — because `zoom ≥ its band's floor > 0` makes the
    /// transform always invertible. This is the closed-form inverse of
    /// [`Self::to_affine`] (inverse rotation followed by division by each axis scale),
    /// Finite screen coordinates use f64 intermediates; unrepresentable scene
    /// coordinates saturate at the finite f32 limits.
    pub fn screen_to_scene(self, screen: Point<Local>) -> Point<Local> {
        let z = f64::from(self.zoom.get());
        let (sin, cos) = f64::from(self.rotation).sin_cos();
        let dx = f64::from(screen.x) - f64::from(self.pan.x);
        let dy = f64::from(screen.y) - f64::from(self.pan.y);
        // f64 represents every finite f32 difference and positive zoom ratio.
        // Coordinates outside f32's representable scene saturate at its edges.
        let finite = |v: f64| v.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
        Point::new(
            finite((cos * dx + sin * dy) / z),
            finite((-sin * dx + cos * dy) / f64::from(self.vertical_zoom.get())),
        )
    }
}

fn valid_frame(b: openapp_geo::space::Rect<Local>, size: openapp_geo::Size) -> bool {
    [
        b.origin.x,
        b.origin.y,
        b.size.width,
        b.size.height,
        size.width,
        size.height,
    ]
    .iter()
    .all(|v| v.is_finite())
        && b.size.width > 0.
        && b.size.height > 0.
        && size.width > 0.
        && size.height > 0.
}

impl Default for Viewport {
    fn default() -> Self {
        Viewport::IDENTITY
    }
}

// ─── Gesture → viewport-action map ──────────────────────────────────────────

/// Default zoom sensitivity (per logical scroll pixel) fed to
/// [`ViewportGestures::zoom_rate`]: `0.01`. Calibrated for the framework's
/// `PIXELS_PER_LINE`-normalised scroll delta so one wheel notch is a
/// comfortable ~17% zoom step under [`ZoomCurve::Exponential`]
/// (`exp(16 px · 0.01) ≈ 1.17`).
pub(crate) const DEFAULT_ZOOM_RATE: f32 = 0.01;

/// What a scroll-wheel event does to the viewport. Configured per-axis
/// (plain vs accelerator-held) on [`ViewportGestures`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScrollAction {
    /// Scroll pans the viewport (screen-space). The 2D-canvas default.
    Pan,
    /// Scroll zooms the viewport toward the cursor. The conventional
    /// accelerator-scroll action, and the plain-scroll default a map / GIS
    /// viewer chooses.
    Zoom,
    /// Scroll does nothing here (the SceneView ignores it, letting it bubble).
    Ignore,
}

/// How a scroll distance maps to a zoom factor. The exponential recipe composes
/// multiplicatively and is direction-symmetric; the linear recipe is floored
/// and clamped by the viewport’s existing zoom bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ZoomCurve {
    /// `factor = exp(distance · rate)` — always positive, multiplicatively
    /// composable, and direction-symmetric (an equal zoom-in then zoom-out
    /// returns to the same zoom). The default; never yields a non-positive
    /// factor that would snap to the band's floor ([`ZoomBounds::min`]).
    Exponential,
    /// `factor = 1 + distance · rate` — linear; simpler but asymmetric, and a
    /// large scroll can drive it non-positive (floored, then clamped by [`Zoom`]).
    Linear,
}

/// Declarative gesture → viewport-action map for [`crate::SceneView`].
///
/// This is a PLAIN-DATA config value, **not** a behaviour closure: the
/// SceneView reads it in `handle` to decide what each recognised gesture does,
/// then drives the viewport only through the clamped mutators
/// ([`crate::SceneView::pan_by`] / `zoom_at` / `rotate_at`) — so no setting can
/// produce a degenerate or non-finite viewport. It covers the common
/// conventions (pan-vs-zoom-on-scroll, pinch, rotate) plus the usual knobs
/// (curve, rate, invert, rotation-snap, zoom-limits). An app needing bespoke
/// per-gesture *logic* (custom curves beyond these knobs, velocity, modal
/// state) wraps its own `Widget` adapter — the deliberate escape hatch —
/// rather than the framework growing a gesture-policy hook.
///
/// Construct via [`Default`] and the builder setters (forward-compatible — the
/// struct is `#[non_exhaustive]`, so a new knob lands with a sane default
/// without breaking a caller):
/// ```
/// use openapp_scene::{ViewportGestures, ScrollAction, ZoomBounds};
/// // A map-style viewer: plain scroll zooms; two-finger rotate enabled;
/// // zoom kept between a quarter and four times.
/// let g = ViewportGestures::default()
///     .plain_scroll(ScrollAction::Zoom)
///     .rotate_gesture(true)
///     .zoom_bounds(ZoomBounds::new(0.25, 4.0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ViewportGestures {
    /// What a plain (un-modified) scroll does. Default [`ScrollAction::Pan`].
    pub(crate) plain_scroll: ScrollAction,
    /// What an accelerator-held scroll does (`Cmd`+scroll on macOS, `Ctrl`
    /// elsewhere — gated on [`openapp_platform::Modifiers::accelerator`], not a
    /// raw key, so it is platform-correct without a `cfg!`).
    /// Default [`ScrollAction::Zoom`] (the `Cmd+Scroll → zoom` convention).
    pub(crate) accel_scroll: ScrollAction,
    /// Whether a trackpad pinch ([`openapp_platform::UiEvent::Magnify`]) zooms
    /// the viewport. Default `true`.
    pub(crate) pinch_zoom: bool,
    /// Whether a trackpad two-finger rotation
    /// ([`openapp_platform::UiEvent::Rotate`]) rotates the viewport.
    /// Default `false` — rotation is rare and surprising for most apps; a
    /// drafting / CAD view opts in.
    pub(crate) rotate_gesture: bool,
    /// How a scroll distance maps to a zoom factor.
    /// Default [`ZoomCurve::Exponential`].
    pub(crate) zoom_curve: ZoomCurve,
    /// Zoom sensitivity (per logical scroll pixel) fed to the zoom curve.
    /// Default `0.01`.
    pub(crate) zoom_rate: f32,
    /// Invert the pan direction. Default `false` (scroll down/right reveals
    /// content below/right — the `ScrollArea` convention).
    pub(crate) invert_pan: bool,
    /// If `Some(step)`, snap the viewport rotation to the nearest multiple of
    /// `step` **degrees** after each rotation gesture. Default `None` (free).
    pub(crate) rotate_snap_deg: Option<f32>,
    /// The band every zoom this view applies — a gesture or
    /// [`crate::SceneView::zoom_at`] — is clamped into. Default
    /// [`ZoomBounds::default`] (`0.1 ..= 10`).
    pub(crate) zoom_bounds: ZoomBounds,
}

impl ViewportGestures {
    /// What a plain (un-modified) scroll does. Default [`ScrollAction::Pan`].
    pub fn plain_scroll(mut self, action: ScrollAction) -> Self {
        self.plain_scroll = action;
        self
    }

    /// What an accelerator-held scroll does. Default [`ScrollAction::Zoom`].
    pub fn accel_scroll(mut self, action: ScrollAction) -> Self {
        self.accel_scroll = action;
        self
    }

    /// Whether a trackpad pinch zooms the viewport. Default `true`.
    pub fn pinch_zoom(mut self, enabled: bool) -> Self {
        self.pinch_zoom = enabled;
        self
    }

    /// Whether a trackpad two-finger rotation rotates the viewport. Default
    /// `false`.
    pub fn rotate_gesture(mut self, enabled: bool) -> Self {
        self.rotate_gesture = enabled;
        self
    }

    /// How a scroll distance maps to a zoom factor. Default
    /// [`ZoomCurve::Exponential`].
    pub fn zoom_curve(mut self, curve: ZoomCurve) -> Self {
        self.zoom_curve = curve;
        self
    }

    /// Zoom sensitivity per logical scroll pixel. Default `0.01` (one wheel
    /// notch is about a 17 % step under [`ZoomCurve::Exponential`]); a
    /// non-finite rate is ignored (the previous rate stays).
    pub fn zoom_rate(mut self, rate: f32) -> Self {
        if rate.is_finite() {
            self.zoom_rate = rate;
        }
        self
    }

    /// Invert the pan direction. Default `false`.
    pub fn invert_pan(mut self, inverted: bool) -> Self {
        self.invert_pan = inverted;
        self
    }

    /// Snap the viewport rotation to the nearest multiple of `step` degrees
    /// after each rotation gesture; `None` is free rotation (the default).
    pub fn rotate_snap_deg(mut self, step: Option<f32>) -> Self {
        self.rotate_snap_deg = step;
        self
    }

    /// The band every zoom this view applies is clamped into. Default
    /// [`ZoomBounds::default`].
    pub fn zoom_bounds(mut self, bounds: ZoomBounds) -> Self {
        self.zoom_bounds = bounds;
        self
    }
}

impl Default for ViewportGestures {
    fn default() -> Self {
        Self {
            plain_scroll: ScrollAction::Pan,
            accel_scroll: ScrollAction::Zoom,
            pinch_zoom: true,
            rotate_gesture: false,
            zoom_curve: ZoomCurve::Exponential,
            zoom_rate: DEFAULT_ZOOM_RATE,
            invert_pan: false,
            rotate_snap_deg: None,
            zoom_bounds: ZoomBounds::default(),
        }
    }
}

// The pan / rotation mutators keep those DOF finite when a caller — or a
// degenerate trackpad gesture delta (winit's `PinchGesture.delta` can be
// `NaN`) — supplies `NaN`/±∞; the `Zoom` DOF has its own NaN clamp in
// [`Zoom::new`].

/// Sanitise a `Point` to finite components (non-finite → `0.0`) — the `Point`
/// analogue of [`openapp_geo::finite_or`], used to guard focal points so a non-finite focal
/// can't poison the pan computed in [`Viewport::zoomed_at`] / [`Viewport::rotated_at`].
#[inline]
fn finite_point(p: Point<Local>) -> Point<Local> {
    Point::new(finite_or(p.x, 0.0), finite_or(p.y, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finite_operands_cannot_overflow_viewport_mutations() {
        let v = Viewport::IDENTITY.with_pan(p(f32::MAX, -f32::MAX));
        for next in [
            v.panned_by(f32::MAX, -f32::MAX),
            v.zoomed_at(p(-f32::MAX, f32::MAX), 10.0),
            v.rotated_at(p(-f32::MAX, f32::MAX), 1.0),
            Viewport::IDENTITY
                .with_rotation(f32::MAX)
                .rotated_at(p(0.0, 0.0), f32::MAX),
        ] {
            assert!(
                next.to_affine().as_array().iter().all(|v| v.is_finite()),
                "{next:?}"
            );
        }
    }

    fn approx(a: Point<Local>, b: Point<Local>) -> bool {
        (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3
    }

    fn p(x: f32, y: f32) -> Point<Local> {
        Point::new(x, y)
    }

    #[test]
    fn zoom_clamps_and_is_nan_safe() {
        assert_eq!(Zoom::new(5.0).get(), 5.0);
        assert_eq!(Zoom::new(0.001).get(), STOCK_ZOOM_MIN);
        assert_eq!(Zoom::new(1000.0).get(), STOCK_ZOOM_MAX);
        assert_eq!(Zoom::new(f32::NAN).get(), 1.0);
        // Both bounds are strictly positive → never a singular scale.
        assert!(Zoom::new(0.0).get() >= STOCK_ZOOM_MIN && STOCK_ZOOM_MIN > 0.0);
    }

    /// The band is configuration. A given band clamps
    /// both ways, a reversed pair is ordered, a degenerate bound falls back to
    /// the stock one, and the stock band is the retired constants' values.
    #[test]
    fn zoom_bounds_are_sanitised_and_clamp() {
        let stock = ZoomBounds::default();
        assert_eq!((stock.min(), stock.max()), (0.1, 10.0));
        let band = ZoomBounds::new(0.5, 2.0);
        assert_eq!(Zoom::clamped(9.0, band).get(), 2.0);
        assert_eq!(Zoom::clamped(0.01, band).get(), 0.5);
        assert_eq!(Zoom::clamped(1.5, band).get(), 1.5);
        assert_eq!(Zoom::clamped(f32::NAN, band).get(), 1.0);
        assert_eq!(
            ZoomBounds::new(2.0, 0.5),
            band,
            "a reversed pair is ordered"
        );
        assert_eq!(
            ZoomBounds::new(0.0, 2.0).min(),
            STOCK_ZOOM_MIN,
            "a zero floor is the stock floor"
        );
        assert_eq!(
            ZoomBounds::new(f32::NAN, f32::INFINITY),
            stock,
            "non-finite bounds are the stock band"
        );
        assert!(
            ZoomBounds::new(-1.0, -2.0).min() > 0.0,
            "a band is always strictly positive"
        );
        // A wider band than the stock one is honoured through `zoomed_at_within`.
        let wide = ZoomBounds::new(0.01, 40.0);
        let vp = Viewport::IDENTITY.zoomed_at_within(p(0.0, 0.0), 32.0, wide);
        assert_eq!(vp.zoom.get(), 32.0);
        assert_eq!(
            Viewport::IDENTITY.zoomed_at(p(0.0, 0.0), 32.0).zoom.get(),
            STOCK_ZOOM_MAX
        );
    }

    #[test]
    fn inverse_of_extreme_finite_inputs_stays_representable() {
        let bounds = ZoomBounds::new(f32::from_bits(1), f32::from_bits(1));
        let tiny =
            Viewport::IDENTITY.zoomed_at_within(Point::new(0.0, 0.0), f32::from_bits(1), bounds);
        for viewport in [tiny, tiny.panned_by(f32::MAX, f32::MAX).with_rotation(0.7)] {
            for screen in [Point::new(1.0, 1.0), Point::new(f32::MIN, f32::MIN)] {
                let scene = viewport.screen_to_scene(screen);
                assert!(scene.x.is_finite() && scene.y.is_finite(), "{scene:?}");
            }
        }
    }

    /// The closed-form `screen_to_scene` MUST equal the general affine inverse
    /// of `to_affine`, across pan / zoom / rotation combinations. A sign error
    /// in the inverse-rotation would fail here.
    #[test]
    fn screen_to_scene_matches_affine_inverse() {
        let cases = [
            Viewport::IDENTITY,
            Viewport::IDENTITY.with_pan(p(30.0, -12.0)),
            Viewport::IDENTITY.with_zoom(Zoom::new(2.5)),
            Viewport::IDENTITY.with_rotation(0.7),
            Viewport::IDENTITY
                .with_pan(p(40.0, 15.0))
                .with_zoom(Zoom::new(3.0))
                .with_rotation(-1.2),
        ];
        let probes = [p(0.0, 0.0), p(100.0, 50.0), p(-25.0, 80.0)];
        for vp in cases {
            let inv = vp.to_affine().invert().expect("zoom>0 ⇒ invertible");
            for q in probes {
                let typed = vp.screen_to_scene(q);
                let viaaff = inv.transform_point(q);
                assert!(
                    approx(typed, viaaff),
                    "screen_to_scene {:?} != affine-inverse {:?} for vp={:?} q={:?}",
                    typed,
                    viaaff,
                    vp,
                    q
                );
            }
        }
    }

    /// Round-trip: scene → screen → scene is the identity.
    #[test]
    fn scene_screen_round_trip() {
        let vp = Viewport::IDENTITY
            .with_pan(p(17.0, -9.0))
            .with_zoom(Zoom::new(2.0))
            .with_rotation(0.5);
        let aff = vp.to_affine();
        for s in [p(1.0, 2.0), p(-10.0, 7.0), p(0.0, 0.0)] {
            let screen = aff.transform_point(s);
            assert!(approx(vp.screen_to_scene(screen), s));
        }
    }

    /// `zoomed_at` keeps the scene point under the focal fixed on screen.
    #[test]
    fn zoomed_at_keeps_focal_fixed() {
        let vp = Viewport::IDENTITY
            .with_pan(p(5.0, 5.0))
            .with_zoom(Zoom::new(1.5));
        let focal = p(120.0, 90.0);
        let scene_under_focal = vp.screen_to_scene(focal);
        let zoomed = vp.zoomed_at(focal, 2.0);
        // The same scene point must still land on `focal`.
        assert!(approx(
            zoomed.to_affine().transform_point(scene_under_focal),
            focal
        ));
        assert_eq!(zoomed.zoom.get(), 3.0);
    }

    /// `zoomed_at` past the clamp ceiling still pins the focal (zoom clamps,
    /// pan adjusts to the clamped zoom).
    #[test]
    fn zoomed_at_respects_clamp() {
        let vp = Viewport::IDENTITY.with_zoom(Zoom::new(8.0));
        let focal = p(50.0, 50.0);
        let scene_under_focal = vp.screen_to_scene(focal);
        let zoomed = vp.zoomed_at(focal, 4.0); // 8*4=32 → clamps to the stock ceiling
        assert_eq!(zoomed.zoom.get(), STOCK_ZOOM_MAX);
        assert!(approx(
            zoomed.to_affine().transform_point(scene_under_focal),
            focal
        ));
    }

    /// `rotated_at` keeps the focal fixed and accumulates rotation.
    #[test]
    fn rotated_at_keeps_focal_fixed() {
        let vp = Viewport::IDENTITY
            .with_pan(p(10.0, 0.0))
            .with_zoom(Zoom::new(2.0));
        let focal = p(60.0, 40.0);
        let scene_under_focal = vp.screen_to_scene(focal);
        let rotated = vp.rotated_at(focal, 0.6);
        assert!((rotated.rotation - 0.6).abs() < 1e-6);
        assert!(approx(
            rotated.to_affine().transform_point(scene_under_focal),
            focal
        ));
    }

    /// to_affine of the identity viewport is the identity affine.
    #[test]
    fn identity_affine() {
        assert!(Viewport::IDENTITY.to_affine().is_identity());
    }
}
