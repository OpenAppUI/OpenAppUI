//! Shared camera command owner for retained handles and SceneView's gestures.
use super::*;
use openapp_geo::space::Local;
use openapp_geo::Size;

/// How content framing responds to later source, viewport or device-scale changes.
///
/// `Manual` keeps the pan and zoom as they are, the fit modes frame the content again after such a change, and [`SceneViewHandle::view_mode_signal`] reports the current mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneViewMode {
    /// Preserve the viewport until another explicit navigation command.
    Manual,
    /// Refit the current content bounds when content or viewport size changes.
    FitContent,
    /// Refit the content width on resize/load; align tall content to the top.
    FitWidth,
    /// Keep one scene unit per chosen pixel unit, centering on resize/load.
    ActualSize(ScenePixelUnit),
}
/// Meaning of one scene unit at actual size. Image scene units are source pixels.
///
/// `Logical` maps one unit to one logical pixel and `Device` to one device pixel, as passed to [`SceneViewHandle::actual_size`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScenePixelUnit {
    /// One scene unit per logical window pixel; zoom is 1 regardless of DPI.
    Logical,
    /// One scene unit per physical device pixel; logical zoom is 1/device scale.
    /// Rotation still applies and may resample the image.
    Device,
}
openapp_geo::reflexive_eq!(SceneViewMode, ScenePixelUnit);

pub(super) struct SceneController {
    pub viewport: Signal<Viewport>,
    pub viewport_cell: Cell<Viewport>,
    pub rotation_continuous: Cell<Option<f64>>,
    pub gestures: Cell<ViewportGestures>,
    pub geometry: openapp_widget::GeometryBounds,
    pub repaint: Rc<RefCell<Option<openapp_widget::RepaintHandle>>>,
    pub alive: Cell<bool>,
    pub mode: Signal<SceneViewMode>,
    pub scale: Signal<f32>,
    pub viewing_keys: Cell<bool>,
    /// Whether a node holds a press. The view stays where it is meanwhile: a
    /// fit that followed a dragged node would move it from under the pointer.
    pub pressed: Signal<bool>,
    padding: Cell<f32>,
    content_bounds: Box<dyn Fn() -> Option<Rect<Local>>>,
}
impl SceneController {
    pub fn new(content_bounds: impl Fn() -> Option<Rect<Local>> + 'static) -> Self {
        Self {
            viewport: Signal::new(Viewport::IDENTITY),
            viewport_cell: Cell::new(Viewport::IDENTITY),
            rotation_continuous: Cell::new(None),
            gestures: Cell::new(ViewportGestures::default()),
            geometry: Default::default(),
            repaint: Rc::new(RefCell::new(None)),
            alive: Cell::new(true),
            mode: Signal::new(SceneViewMode::Manual),
            scale: Signal::new(1.),
            viewing_keys: Cell::new(false),
            pressed: Signal::new(false),
            padding: Cell::new(16.),
            content_bounds: Box::new(content_bounds),
        }
    }
    pub fn is_live(&self) -> bool {
        self.alive.get()
            && self.viewport.is_alive()
            && self.mode.is_alive()
            && self.repaint.borrow().as_ref().is_none_or(|r| r.is_live())
    }
    pub fn request_paint(&self) {
        if self.is_live() {
            if let Some(r) = self.repaint.borrow().as_ref() {
                r.paint();
            }
        }
    }
    pub fn publish(&self, v: Viewport) {
        if !self.is_live() {
            return;
        }
        let changed = self.viewport_cell.replace(v) != v;
        self.viewport.set_if_changed(v);
        if changed {
            self.request_paint();
        }
    }
    /// `v` with both axis zooms clamped into this view's band.
    pub fn clamped_to_band(&self, v: Viewport) -> Viewport {
        v.clamped_to(self.gestures.get().zoom_bounds)
    }
    pub fn manual_publish(&self, v: Viewport) {
        if !self.is_live() {
            return;
        }
        self.mode.set_if_changed(SceneViewMode::Manual);
        self.publish(v);
    }
    pub fn size(&self) -> Option<Size> {
        self.geometry.get().map(|b| b.size).filter(|s| {
            s.width.is_finite() && s.height.is_finite() && s.width > 0. && s.height > 0.
        })
    }
    pub fn bounds(&self) -> Option<Rect<Local>> {
        if !self.is_live() {
            return None;
        }
        (self.content_bounds)()
    }
    /// [`Self::refresh_auto`] after a change of the content or of the view's box,
    /// once no node holds a press.
    pub fn follow_content(&self) {
        if self.is_live() && !self.pressed.get() {
            self.refresh_auto();
        }
    }
    pub fn refresh_auto(&self) -> bool {
        if !self.is_live() {
            return false;
        }
        let mode = self.mode.get();
        if mode == SceneViewMode::Manual {
            return false;
        }
        let Some(size) = self.size() else {
            return false;
        };
        let Some(content) = self.bounds() else {
            return false;
        };
        let current = self.viewport_cell.get();
        let next = match mode {
            SceneViewMode::FitContent => current.fitted_to(
                content,
                size,
                self.padding.get(),
                self.gestures.get().zoom_bounds,
            ),
            SceneViewMode::FitWidth => current.fitted_to_width(
                content,
                size,
                self.padding.get(),
                self.gestures.get().zoom_bounds,
            ),
            SceneViewMode::ActualSize(unit) => {
                let scale = self.scale.get();
                let z = if unit == ScenePixelUnit::Device {
                    1. / scale
                } else {
                    1.
                };
                let bounds = self.gestures.get().zoom_bounds;
                if z < bounds.min() || z > bounds.max() {
                    self.mode.set_if_changed(SceneViewMode::Manual);
                    return false;
                }
                let v = Viewport::new()
                    .with_rotation(current.rotation())
                    .zoomed_to(Point::new(0., 0.), crate::Zoom::clamped(z, bounds));
                v.centered_on(content, size).map(|v| {
                    if unit == ScenePixelUnit::Device {
                        let p = v.pan();
                        v.with_pan(Point::new(
                            ((f64::from(p.x) * f64::from(scale)).round() / f64::from(scale)) as f32,
                            ((f64::from(p.y) * f64::from(scale)).round() / f64::from(scale)) as f32,
                        ))
                    } else {
                        v
                    }
                })
            }
            SceneViewMode::Manual => None,
        };
        if let Some(v) = next {
            self.rotation_continuous.set(None);
            self.publish(v);
            true
        } else {
            false
        }
    }
}

/// Retained commands for a SceneView, usable outside the build closure.
///
/// Create one up front with [`SceneViewHandle::new`] and give it to a view with
/// [`SceneView::with_handle`](crate::SceneView::with_handle), or take one from a
/// built view with [`SceneView::view_handle`](crate::SceneView::view_handle).
/// Shares the view's canonical viewport/geometry; does not retain the node
/// graph or mounted native children.
///
/// - **Before** a view given this handle mounts, it is inert: commands
///   refuse (`false` / no-op), reads give the identity viewport, `Manual`
///   mode, scale 1 and the default zoom band.
/// - **On a rebuild**, the new view given the same handle attaches when it
///   mounts: commands reach it, and signals taken before the first attach
///   ([`Self::viewport_signal`] and its siblings) follow it.
/// - **After unmount**, commands refuse and reads return the last snapshot.
///
/// The `*_signal()` accessors are cheap and safe to call anywhere, a computed
/// closure included, and mint nothing per call: while a widget is attached
/// they return that widget's own signals (read immediately); before the first
/// attach they return one cached signal per accessor that follows the attach.
/// A signal taken while attached belongs to that widget: after a rebuild,
/// take it again.
#[derive(Clone, Default)]
pub struct SceneViewHandle {
    pub(super) slot: openapp_widget::__private::HandleSlot<SceneController>,
}
impl std::fmt::Debug for SceneViewHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneViewHandle")
            .field("live", &self.is_live())
            .field("viewport", &self.viewport_peek())
            .finish()
    }
}
impl SceneViewHandle {
    /// A handle with no view yet: inert until a view given it with
    /// [`SceneView::with_handle`](crate::SceneView::with_handle) mounts.
    pub fn new() -> Self {
        Self::default()
    }
    pub(super) fn attached(control: Rc<SceneController>) -> Self {
        Self {
            slot: openapp_widget::__private::HandleSlot::attached(control),
        }
    }
    fn control(&self) -> Option<Rc<SceneController>> {
        self.slot.current()
    }
    /// Attach this handle to the view `source` is attached to.
    pub(crate) fn follow(&self, source: &SceneViewHandle) {
        if let Some(control) = source.slot.current() {
            self.slot.attach(control);
        }
    }
    /// The attached control while it may still touch the receiving scene.
    fn live(&self) -> Option<Rc<SceneController>> {
        self.control().filter(|c| c.is_live())
    }
    /// Whether commands may still touch the receiving scene's state.
    pub fn is_live(&self) -> bool {
        self.live().is_some()
    }
    /// Observe the canonical viewport.
    pub fn viewport_signal(&self) -> ReadSignal<Viewport> {
        self.slot.signal(
            "viewport",
            |c| c.viewport.read_only(),
            || Viewport::IDENTITY,
        )
    }
    /// Last viewport snapshot; remains safe after teardown.
    pub fn viewport_peek(&self) -> Viewport {
        self.control()
            .map_or(Viewport::IDENTITY, |c| c.viewport_cell.get())
    }
    /// Observe the framing policy.
    pub fn view_mode_signal(&self) -> ReadSignal<SceneViewMode> {
        self.slot.signal(
            "view-mode",
            |c| c.mode.read_only(),
            || SceneViewMode::Manual,
        )
    }
    /// Current configured zoom bounds.
    pub fn zoom_bounds(&self) -> crate::ZoomBounds {
        self.control()
            .map_or_else(crate::ZoomBounds::default, |c| c.gestures.get().zoom_bounds)
    }
    /// Replace the configured zoom band ([`crate::ViewportGestures::zoom_bounds`]);
    /// every later zoom of this view clamps into it.
    pub fn set_zoom_bounds(&self, bounds: crate::ZoomBounds) {
        let Some(c) = self.control() else {
            return;
        };
        let gestures = c.gestures.get().zoom_bounds(bounds);
        c.gestures.set(gestures);
        c.publish(c.clamped_to_band(c.viewport_cell.get()));
        c.refresh_auto();
    }
    /// Current positive device scale, updated by canonical geometry preparation.
    pub fn device_scale_signal(&self) -> ReadSignal<f32> {
        self.slot
            .signal("device-scale", |c| c.scale.read_only(), || 1.)
    }
    /// Current content union, including node transforms; empty/invalid bounds are omitted.
    pub fn content_bounds(&self) -> Option<Rect<Local>> {
        self.control()?.bounds()
    }
    /// Center of the local logical viewport (origin before layout).
    pub fn viewport_center(&self) -> Point<Local> {
        self.control()
            .and_then(|c| c.geometry.local_peek())
            .map_or(Point::new(0., 0.), |b| {
                Point::new(b.size.width / 2., b.size.height / 2.)
            })
    }
    /// Replace the viewport, its zoom clamped into this view's band, and
    /// switch to Manual mode.
    pub fn set_viewport(&self, v: Viewport) {
        let Some(c) = self.live() else {
            return;
        };
        c.rotation_continuous.set(None);
        c.manual_publish(c.clamped_to_band(v));
    }
    /// Pan in logical screen pixels and switch to Manual mode.
    pub fn pan_by(&self, x: f32, y: f32) {
        self.set_viewport(self.viewport_peek().panned_by(x, y));
    }
    /// Relative zoom around a local screen point; switches to Manual mode.
    pub fn zoom_at(&self, focal: Point<Local>, factor: f32) {
        self.set_viewport(
            self.viewport_peek()
                .zoomed_at_within(focal, factor, self.zoom_bounds()),
        );
    }
    /// Set uniform absolute logical zoom around a local screen point — the
    /// same argument order as [`Self::zoom_at`] and
    /// [`Viewport::zoomed_to`](crate::Viewport::zoomed_to). The view's
    /// configured zoom bounds still apply. `false` when no live view is attached.
    pub fn set_zoom(&self, focal: Point<Local>, zoom: crate::Zoom) -> bool {
        if !self.is_live() {
            return false;
        }
        self.set_viewport(
            self.viewport_peek()
                .zoomed_to(focal, crate::Zoom::clamped(zoom.get(), self.zoom_bounds())),
        );
        true
    }
    /// Rotate around a local screen point; switches to Manual mode.
    pub fn rotate_at(&self, focal: Point<Local>, delta: f32) {
        self.set_viewport(self.viewport_peek().rotated_at(focal, delta));
    }
    /// Enter FitContent mode. Refit on later load/resize while this mode remains
    /// active. False means pending/empty/invalid geometry, or invalid padding.
    pub fn fit_content(&self, padding: f32) -> bool {
        let Some(c) = self.live().filter(|_| padding.is_finite() && padding >= 0.) else {
            return false;
        };
        c.padding.set(padding);
        c.mode.set_if_changed(SceneViewMode::FitContent);
        c.refresh_auto()
    }
    /// Enter reactive width fitting, sharing the canonical camera and geometry.
    pub fn fit_width(&self, padding: f32) -> bool {
        let Some(c) = self.live().filter(|_| padding.is_finite() && padding >= 0.) else {
            return false;
        };
        c.padding.set(padding);
        c.mode.set_if_changed(SceneViewMode::FitWidth);
        c.refresh_auto()
    }
    /// Frame one positive scene rectangle once, preserving rotation and entering
    /// Manual mode. Invalid/unprepared geometry leaves the prior view unchanged.
    pub fn fit_rect(&self, rect: Rect<Local>, padding: f32) -> bool {
        let Some(c) = self.live() else {
            return false;
        };
        let Some(size) = c.size() else {
            return false;
        };
        let Some(v) = self
            .viewport_peek()
            .fitted_to(rect, size, padding, self.zoom_bounds())
        else {
            return false;
        };
        self.set_viewport(v);
        true
    }
    /// Center current content once, retaining rotation and both axis scales.
    pub fn center_content(&self) -> bool {
        let Some(c) = self.live() else {
            return false;
        };
        let Some(size) = c.size() else {
            return false;
        };
        let Some(rect) = self.content_bounds() else {
            return false;
        };
        let Some(v) = self.viewport_peek().centered_on(rect, size) else {
            return false;
        };
        self.set_viewport(v);
        true
    }
    /// Enter actual-size mode, centering content on load/resize. Device mode
    /// follows DPI changes; its pan snaps to device pixels. A request outside zoom
    /// bounds is refused; a later incompatible DPI change enters Manual mode
    /// without mislabelling a clamped scale as actual size.
    pub fn actual_size(&self, unit: ScenePixelUnit) -> bool {
        let Some(c) = self.live() else {
            return false;
        };
        let z = if unit == ScenePixelUnit::Device {
            1. / c.scale.peek()
        } else {
            1.
        };
        if z < self.zoom_bounds().min() || z > self.zoom_bounds().max() {
            return false;
        }
        c.mode.set_if_changed(SceneViewMode::ActualSize(unit));
        c.refresh_auto()
    }
    /// Reset rotation while preserving the scene point under the viewport center.
    /// Fit/actual-size policies remain active when already selected.
    pub fn reset_rotation(&self) {
        let Some(c) = self.live() else {
            return;
        };
        let mode = c.mode.peek();
        let v = self.viewport_peek();
        c.rotation_continuous.set(None);
        c.publish(v.rotated_at(self.viewport_center(), -v.rotation()));
        if mode != SceneViewMode::Manual {
            c.refresh_auto();
        }
    }
    /// Reset rotation and enter FitContent mode with the given padding.
    pub fn reset_view(&self, padding: f32) -> bool {
        if !padding.is_finite() || padding < 0. {
            return false;
        }
        self.reset_rotation();
        self.fit_content(padding)
    }
}
