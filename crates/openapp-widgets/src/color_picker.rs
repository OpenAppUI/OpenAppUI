//! [`ColorPicker`] — an HSV color picker bound to one caller-owned
//! `Signal<Color>`, plus the [`ColorWell`] trigger that opens it in a popup.
//!
//! Opening writes one open signal; the popup mounts fresh content on each
//! open and stays anchored to the trigger while it is open.
//!
//! `ColorPicker` is a rectangular 2-D
//! saturation/value field plus a 1-D hue strip (NOT a hue wheel), an
//! optional alpha strip, draggable thumbs, and a `#RRGGBB(AA)` hex
//! read-out — all composed from EXISTING painter primitives:
//!
//! - The SV field is painted as **two overlaid [`Paint::LinearGradient`]
//!   fills**: a horizontal saturation ramp from white (`s=0`) → the **pure
//!   hue** (`s=1, v=1`, built via [`Color::from_hsv`]), overlaid with a
//!   vertical value ramp from transparent (`v=1`) → black (`v=0`). The two
//!   passes read white→hue→black across the corners.
//! - The hue strip is one 6-stop [`Paint::LinearGradient`] through the six
//!   pure-hue endpoints (`0°/60°/…/300°` via [`Color::from_hsv`]).
//! - The optional alpha strip (gated by [`ColorPicker::alpha`]) ramps the
//!   current color from `α=0` → `α=255`.
//!
//! There is **NO new Painter primitive** — the SV/hue/alpha fields ride
//! [`Paint::LinearGradient`] + [`openapp_paint::Painter::fill_rect`] and the
//! thumbs ride [`openapp_paint::Painter::fill_circle`].
//!
//! # State model (state lives in signals)
//!
//! The color is held in a **caller-owned** [`Signal<Color>`] handle, **not**
//! a `Color`/`Cell<Color>` widget field — all trait methods take `&self`
//! and the widget never mutates its own color field: state lives in
//! signals, not widget fields. [`ColorPicker::new`] stores that handle; the
//! rendered SV / hue / alpha thumb positions are a **pure function** of `color.get()`
//! decomposed via the [`Color::hue`] / [`Color::saturation`] /
//! [`Color::value`] accessors.
//!
//! A drag does NOT mutate the widget; it reads the CURRENT `color`, maps the
//! window-local cursor against the cached sub-control rect to the dragged
//! channel, recomposes the WHOLE color via [`Color::from_hsv`] **preserving
//! the non-dragged channels**, and writes the bound `Signal<Color>` via
//! [`ColorPicker`]'s `self.color.set_if_changed(...)`. The write marks the subscribing
//! subtree paint-dirty through the existing bidirectional subscription index
//! — the same `Signal write → repaint` seam the single-value [`crate::Slider`]
//! rides; there is no `Cell<T>` + repaint bandage.
//! The bound `Signal<Color>` receives the recomposed `Color` — the Signal
//! write IS the change notification (observe the Signal with an
//! `effect`).
//!
//! ## Why ONE `Signal<Color>`, not per-channel signals
//!
//! A single color signal is the source of truth. It makes the
//! channel-preserving recompose **atomic** and the round-trip trivially
//! observable via one `color.peek()`: the distinguishing invariant — an
//! SV-field drag preserves the hue + alpha — is only meaningful with one
//! combined `Color` (separate channel signals would make "preserve the
//! other channels" a non-event).
//!
//! # Accessibility — the one net-new role `AxRole::ColorWell`
//!
//! `ColorPicker` publishes ONE [`openapp_a11y::AxRole::ColorWell`]
//! `AccessibilityNode` (the single net-new a11y vocabulary symbol of phase
//! 6.3 — the additive `#[non_exhaustive]` variant + its
//! `AxRole::ColorWell => accesskit::Role::ColorWell` translation arm, the
//! upstream role already present in pinned `accesskit-0.24.1`) whose value
//! string is read LIVE from `color.get()` (the `#RRGGBB(AA)` hex), so after
//! `color.set(new)` a re-query reflects the new color — NOT a frozen
//! literal.
//!
//! # Self-managing leaf — NOT a reactive node (react-gap P0)
//!
//! `ColorPicker` reads its `color` Signal directly in its own `paint`/
//! `layout`/`accessibility` and writes it in `handle` — the `Slider` /
//! `RangeSlider` idiom. It mounts via the self-managing prod path
//! (`Runtime::new` / `arena.insert_dyn` / `set_root` / `layout` / `paint`)
//! — NO `finalize()`, NO `dynamic()`/`show` reactive node, NO arena child
//! registration (it is a leaf). The SV field is painted in place (inline),
//! so NO `mount_popup` overlay is needed.
//!
//! ```ignore
//! use openapp_widgets::{color_picker, ColorPicker};
//! use openapp_signals::Signal;
//! use openapp_paint::Color;
//!
//! let color = Signal::new(Color::rgb(0x20, 0x80, 0xC0));
//! color_picker(color).alpha(true);
//! ```

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point as SpacePoint, Rect as SpaceRect};
type Point = SpacePoint<Committed>;
type Rect = SpaceRect<Committed>;
use openapp_geo::{Alignment, Size};
use openapp_paint::{
    Color, LinearGradient, Paint, ParagraphPlacement as _, PathBuilder, Stroke, TextBox,
};
use openapp_platform::{Key, MouseButton};
use openapp_text::LaidOutParagraph;

// Phase 6.3 (p63-07) — ColorPicker's color lives in a caller-owned
// `Signal<Color>` per ARCH §3.2 (state in signals, not widget fields).
use openapp_signals::{EffectHandle, Signal, SignalBinding};

use openapp_widget::{
    EventCtx, EventResult, MaybeSignal, PaintCtx, Popup, PopupAnchor, Renderable, UiEvent, Widget,
};

/// Which sub-control a pointer drag currently owns. Set on a `MouseDown`
/// inside one of the cached sub-rects; cleared on `MouseUp`. While `Some(_)`,
/// `MouseMove` re-maps the cursor against THAT sub-rect and writes the
/// recomposed color (so a drag that wanders outside the field keeps editing
/// the grabbed channel — the standard picker drag-capture behaviour).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DragTarget {
    /// The 2-D saturation/value field (writes saturation + value).
    Sv,
    /// The 1-D hue strip (writes hue).
    Hue,
    /// The optional alpha strip (writes alpha).
    Alpha,
}

/// Default intrinsic SV-field side, in logical pixels — clamped to the
/// available extent by the constraints.
const SV_SIDE: f32 = 160.0;
/// The hue (and alpha) strip thickness, in logical pixels.
const STRIP_THICKNESS: f32 = 16.0;
// Card `padding-defaults`: the vertical gap between the SV field and the
// strips below it (retired `GAP`, 8) is `defaults::color_picker_gap`.
/// The draggable thumb radius, in logical pixels.
const THUMB_RADIUS: f32 = 6.0;
/// Half-open upper bound for a hue-strip drag (CP-1). `Color::from_hsv` wraps
/// `360 % 360 == 0` (red), so a drag to the exact right edge (`frac == 1.0`,
/// hue `360`) would snap the thumb back to the LEFT and flip the color to red.
/// Capping at `359.5` keeps the far-right of the strip in the violet band —
/// chosen materially below `360` because `359.999` still u8-quantizes back to
/// red after the recompose → decompose round-trip (the channel rounds collapse
/// to red's value at the violet/red boundary). At `359.5` the color decodes
/// back to ~359.6° (thumb at ~0.999 of the strip — no visible snap-back).
const HUE_MAX: f32 = 359.5;
/// Per-keypress nudge for the SV field (saturation/value), normalized `[0, 1]`
/// (CP-3 keyboard operability). One arrow press steps a channel by this amount;
/// `Home`/`End` jump it to its bounds. Mirrors the `Slider`'s arrow-step idiom.
const SV_KEY_STEP: f32 = 0.02;
#[derive(Clone, Copy, Debug, PartialEq)]
struct ColorPickerRegions {
    sv: SpaceRect<Local>,
    hue: SpaceRect<Local>,
    alpha: SpaceRect<Local>,
    direction: openapp_geo::LayoutDirection,
}

/// A self-managing HSV color picker driven by drag.
///
/// The color is signal-backed (caller-owned [`Signal<Color>`], bound via
/// [`Self::new`]); the widget holds the signal
/// handle, not a `Color` field, and all trait methods take `&self`. See the
/// module docs for the state model, the two-overlaid-`LinearGradient` SV
/// render, the channel-preserving drag recompose, and the `AxRole::ColorWell`
/// a11y publish.
///
/// Construct via [`ColorPicker::new`] or the [`color_picker`] free fn:
///
/// ```ignore
/// use openapp_widgets::ColorPicker;
/// use openapp_signals::Signal;
/// use openapp_paint::Color;
///
/// let c = Signal::new(Color::rgb(0x20, 0x80, 0xC0));
/// let picker = ColorPicker::new(c).alpha(true);
/// ```
pub struct ColorPicker {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// focus-outline — the retained outline reach `paint_overflow` reads.
    effects: openapp_widget::SurfacePaintState,
    /// The color source of truth. State lives in a
    /// caller-owned `Signal<Color>`, NOT a `Color` widget field. `paint()`
    /// reads it (decomposed to seed the SV/hue/alpha fields + thumbs) and
    /// `handle()` writes the recomposed color back, so any other reader of
    /// the same signal observes each change. A binding, so a field of a larger
    /// value binds too ([`Signal::project`]).
    color: SignalBinding<Color>,
    /// The hue, saturation and value the user last picked, which the color
    /// itself cannot always say: a gray has no hue, black no saturation, and
    /// a dark color only rounded ones. [`hsv_of`] is the one reader.
    picked: Signal<Option<[f32; 3]>>,

    /// Whether the optional alpha strip is shown (`.alpha(true)`). Default
    /// `false`.
    alpha: bool,
    /// The picker's style declaration. Its field and strips are content (the
    /// colour being edited), never a styleable box, so it supports no box
    /// target or state slot; a declared `color` inks the thumbs, and the
    /// runtime reads its cursor and composition properties (opacity, ...).
    slots: openapp_style::StyleSlots<openapp_style::StyleProps>,

    geometry_bounds: openapp_widget::GeometryBounds,
    regions: Rc<openapp_widget::PreparedGeometry<ColorPickerRegions>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,

    /// Which sub-control a pointer drag currently owns. `Cell<Option<..>>`
    /// (interior-mutable; `handle` is `&self`), mirroring
    /// `Slider::is_dragging`.
    drag: crate::adjustment_gesture::AdjustmentGesture<DragTarget, Color>,
}

/// The hue, saturation and value `color` is shown and edited at: the `picked`
/// ones while they make this color, else its own — with the picked hue for a
/// gray, which has none.
fn hsv_of(color: Color, picked: Option<[f32; 3]>) -> [f32; 3] {
    let own = [color.hue(), color.saturation(), color.value()];
    let Some([hue, sat, val]) = picked else {
        return own;
    };
    if Color::from_hsv(hue, sat, val, alpha_f32(color)) == color {
        [hue, sat, val]
    } else if own[1] == 0.0 {
        [hue, own[1], own[2]]
    } else {
        own
    }
}

fn picker_regions(
    bounds: SpaceRect<Local>,
    style: &openapp_style::ComputedStyle,
    direction: openapp_geo::LayoutDirection,
    alpha: bool,
) -> ColorPickerRegions {
    let gap = openapp_style::defaults::color_picker_gap(&style.spacing);
    let (sv, hue, alpha) = color_picker_regions(bounds, gap, alpha);
    ColorPickerRegions {
        sv,
        hue,
        alpha,
        direction,
    }
}

impl ColorPicker {
    fn paint_to_local_rect(
        &self,
        ctx: &PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        if self.regions.is_reactive() {
            self.geometry_bounds.to_local_rect(rect)
        } else {
            ctx.detached_frame()
                .expect("transient widget paint requires a detached frame")
                .to_local_rect(rect)
        }
    }

    fn paint_visual(
        &self,
        ctx: &PaintCtx<'_>,
        region: openapp_geo::space::Rect<openapp_geo::space::Local>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Visual> {
        if self.regions.is_reactive() {
            self.geometry_bounds.visual(region, rect)
        } else {
            ctx.direction.visual(region, rect)
        }
    }

    fn paint_to_committed_visual_rect(
        &self,
        ctx: &PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Visual>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        if self.regions.is_reactive() {
            self.geometry_bounds.to_committed_visual_rect(rect)
        } else {
            ctx.detached_frame()
                .expect("transient widget paint requires a detached frame")
                .to_committed_visual_rect(rect)
        }
    }

    fn paint_to_committed_rect_with_offset(
        &self,
        ctx: &PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
        dx: f32,
        dy: f32,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        if self.regions.is_reactive() {
            self.geometry_bounds
                .to_committed_rect_with_offset(rect, dx, dy)
        } else {
            ctx.detached_frame()
                .expect("transient widget paint requires a detached frame")
                .to_committed_rect_with_offset(rect, dx, dy)
        }
    }

    /// Test-only: actual evaluations of the bound geometry derivation.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }

    /// Construct a `ColorPicker` bound to the caller-owned `color` signal.
    ///
    /// The supplied signal IS the source of truth: `paint()` reads it
    /// (decomposed to seed the field) and `handle()` writes the recomposed
    /// color back to it. The alpha strip is hidden by default; enable it via
    /// [`Self::alpha`].
    pub fn new(color: impl Into<SignalBinding<Color>>) -> Self {
        let color = color.into();
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            effects: openapp_widget::SurfacePaintState::default(),
            color,
            picked: Signal::new(None),
            alpha: false,
            slots: openapp_style::StyleSlots::default(),
            regions: Rc::new(Default::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            drag: Default::default(),
        }
    }

    /// Opt into the alpha strip (a fourth draggable channel below the hue
    /// strip). When enabled, the hex read-out renders `#RRGGBBAA`; otherwise
    /// `#RRGGBB`.
    pub fn alpha(self, enabled: bool) -> Self {
        Self {
            alpha: enabled,
            ..self
        }
    }

    /// Recompose + write the bound `Signal<Color>` for an SV-field drag at
    /// the window-local `pos`: read the CURRENT color, map the cursor against
    /// the cached `sv_rect` to `(saturation, value)`, and recompose via
    /// [`Color::from_hsv`] **preserving the current hue + alpha**.
    ///
    /// **Load-bearing.** Reverting the `self.color.set_if_changed(recomposed)`
    /// write below drives the drag behavioral tests RED (the bound signal
    /// stays at its seed). Reverting the `from_hsv` recompose (so the dragged
    /// `(s, v)` never re-enter a `Color`) drives the round-trip RED. Reverting
    /// the current-color read of hue/alpha (so an SV drag clobbers them)
    /// drives the channel-preservation assert RED.
    fn drag_sv(&self, pos: SpacePoint<Local>) {
        let cur = self.color.peek();
        let regions = self
            .regions
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let r = regions.sv;
        let (sat, val) = sv_fraction(r, pos);
        let sat = regions.direction.fraction(sat);
        // PRESERVE the non-dragged channels: SV drag keeps hue + alpha.
        let [hue, ..] = hsv_of(cur, self.picked.peek());
        self.pick(cur, [hue, sat, val], alpha_f32(cur));
    }

    /// Recompose + write for a hue-strip drag: map the cursor against
    /// `hue_rect` → hue in the HALF-OPEN `[0, 360)`, preserving the current
    /// `(s, v, a)`.
    ///
    /// **CP-1 (P1) — the far-right of the hue strip must NOT wrap to red.**
    /// `horizontal_fraction` clamps `frac` to the CLOSED `[0, 1]`, so a
    /// drag-captured cursor at/past the right edge yields `frac == 1.0` →
    /// `hue == 360.0`. `Color::from_hsv` wraps `360 % 360 == 0` (red), and
    /// `paint()` re-derives the thumb from the round-tripped color, so the
    /// thumb the user dragged to the RIGHT end visibly snaps back to the LEFT
    /// (and the color flips violet→red). Cap the hue strictly below 360 with a
    /// margin that survives the 8-bit channel round-trip: a `359.999` cap
    /// still u8-quantizes back to red, so use `HUE_MAX = 359.5` (verified to
    /// decode back to ~359.6 — the far-right stays in the violet band and the
    /// thumb stays at ~0.999, no wrap-back). Reverting this `.min(..)`
    /// fails the hue right-edge witness (color.peek().hue() collapses to 0).
    fn drag_hue(&self, pos: SpacePoint<Local>) {
        let cur = self.color.peek();
        let regions = self
            .regions
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let r = regions.hue;
        let frac = regions.direction.fraction(horizontal_fraction(r, pos));
        let hue = (frac * 360.0).min(HUE_MAX);
        let [_, sat, val] = hsv_of(cur, self.picked.peek());
        self.pick(cur, [hue, sat, val], alpha_f32(cur));
    }

    /// Recompose + write for an alpha-strip drag: map the cursor against
    /// `alpha_rect` → alpha in `[0, 1]`, preserving the current `(h, s, v)`.
    fn drag_alpha(&self, pos: SpacePoint<Local>) {
        let cur = self.color.peek();
        let regions = self
            .regions
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let r = regions.alpha;
        let a = regions.direction.fraction(horizontal_fraction(r, pos));
        self.pick(cur, hsv_of(cur, self.picked.peek()), a);
    }

    /// Recompose the color from `hsv` and commit it: remember the pick, skip a
    /// no-op, write the bound signal.
    /// The genuine `Signal<Color>` write — the SAME
    /// `Signal::set` seam Slider's `write_value` rides — so `color.peek()`
    /// genuinely changes and any other observer of the same signal sees it.
    fn pick(&self, prev: Color, hsv: [f32; 3], alpha: f32) {
        let [hue, sat, val] = hsv;
        let recomposed = Color::from_hsv(hue, sat, val, alpha);
        self.picked.set_if_changed(Some(hsv));
        if prev == recomposed {
            return;
        }
        self.drag.write(&self.color, recomposed);
    }

    /// Keyboard nudge of the SV field (CP-3 keyboard operability): step the
    /// current `(saturation, value)` by `(ds, dv)`, clamp each to `[0, 1]`, and
    /// recompose via the SAME channel-preserving `from_hsv` path a drag uses —
    /// PRESERVING the current hue + alpha. Writes the bound `Signal<Color>`,
    /// exactly like a drag step.
    ///
    /// **Load-bearing.** Reverting the `KeyDown` arm in `handle` (so this
    /// never runs) drives the keyboard witness RED — a focused ColorPicker
    /// stops responding to arrow keys and `color.peek()` stays at the seed.
    fn nudge_sv(&self, ds: f32, dv: f32) {
        let cur = self.color.peek();
        let [hue, sat, val] = hsv_of(cur, self.picked.peek());
        let sat = (sat + ds).clamp(0.0, 1.0);
        let val = (val + dv).clamp(0.0, 1.0);
        self.pick(cur, [hue, sat, val], alpha_f32(cur));
    }

    /// Dispatch a drag-to-position to whichever sub-control is currently
    /// owned. Shared by the `MouseDown` press + the `MouseMove` drag arms.
    fn drag_to(&self, target: DragTarget, pos: SpacePoint<Local>) {
        match target {
            DragTarget::Sv => self.drag_sv(pos),
            DragTarget::Hue => self.drag_hue(pos),
            DragTarget::Alpha => self.drag_alpha(pos),
        }
    }

    /// The sub-control whose cached rect contains `pos`, if any. Used by the
    /// `MouseDown` press to begin a drag on the pressed sub-control.
    fn hit_target(&self, pos: SpacePoint<Local>) -> Option<DragTarget> {
        let regions = self
            .regions
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        if regions.sv.contains(pos) {
            Some(DragTarget::Sv)
        } else if regions.hue.contains(pos) {
            Some(DragTarget::Hue)
        } else if self.alpha && regions.alpha.contains(pos) {
            Some(DragTarget::Alpha)
        } else {
            None
        }
    }

    /// Test-only: the cached SV-field rect from the current prepared geometry. Lets
    /// the drag behavioral test compute an in-field click point without
    /// standing up the full layout pipeline twice. Mirrors
    /// `Slider::cached_bounds_for_test`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn sv_rect_for_test(&self) -> SpaceRect<Local> {
        self.regions
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
            .sv
    }

    /// Test-only: the cached hue-strip rect from the current prepared geometry.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn hue_rect_for_test(&self) -> SpaceRect<Local> {
        self.regions
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
            .hue
    }

    /// Test-only: the cached alpha-strip rect from the current prepared geometry
    /// (zero-sized when `!alpha`). Lets the CP-2 wide-short witness assert the
    /// alpha strip stays inside the painted bounds.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn alpha_rect_for_test(&self) -> SpaceRect<Local> {
        self.regions
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
            .alpha
    }

    /// Test-only: drive a hue-strip drag-to-position through the SAME
    /// production path the `MouseDown`/`MouseMove` arms use (the CP-1
    /// right-edge witness needs `drag_hue` directly to avoid the runtime hit
    /// gate that would clamp a cursor past the committed bounds). The caller
    /// must paint first so `hue_rect` is populated.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn drag_hue_to_for_test(&self, pos: SpacePoint<Local>) {
        self.drag_hue(pos);
    }

    /// Test-only: drive an SV-field drag-to-position through the SAME
    /// production path the `MouseDown`/`MouseMove` arms use (reads the
    /// current color, maps the cursor against `sv_rect`, recomposes via
    /// `from_hsv` preserving hue/alpha, writes the signal).
    /// The caller must paint first so `sv_rect` is populated.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn drag_sv_to_for_test(&self, pos: SpacePoint<Local>) {
        self.drag_sv(pos);
    }
}

impl Renderable for ColorPicker {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // §3.2 read-tracking — read the bound color via the subscribing
        // `get()` so the widget auto-subscribes; a write (in `handle`, or a
        // caller-driven two-way binding) marks this widget paint-dirty. THIS
        // is the load-bearing controlled-binding read: the SV/hue/alpha thumb
        // positions + the field's hue all reflect `color.get()`.
        let cur = self.color.get();
        let [hue, sat, val] = hsv_of(cur, self.picked.get());
        let alpha = alpha_f32(cur);

        let regions = self
            .regions
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let sv_rect = self.paint_to_committed_rect_with_offset(ctx, regions.sv, 0.0, 0.0);
        let hue_rect = self.paint_to_committed_rect_with_offset(ctx, regions.hue, 0.0, 0.0);
        let alpha_rect = self.paint_to_committed_rect_with_offset(ctx, regions.alpha, 0.0, 0.0);
        // ── (1) SV field — TWO overlaid `fill_rect(LinearGradient)` passes
        //    so the field reads white→hue→black across the corners. NOT a
        //    flat `Paint::Solid` fill. AP#18: replacing either pass with a
        //    Solid fill re-REDs the SV-gradient golden + the pixel corner
        //    probe. ──
        let pure_hue = Color::from_hsv(hue, 1.0, 1.0, 1.0);
        // PALETTE-EXEMPT: HSV-field gradient anchors — the white/black/
        // transparent corners are algorithmic (color-space poles), not theme.
        let white = Color::rgba(0xFF, 0xFF, 0xFF, 0xFF);
        let transparent = Color::rgba(0, 0, 0, 0);
        let black = Color::rgba(0, 0, 0, 0xFF);

        // Pass A — horizontal saturation ramp: white (s=0, left) → pure hue
        // (s=1, right).
        let sat_ramp = Paint::LinearGradient(LinearGradient::new(
            self.paint_to_committed_visual_rect(
                ctx,
                self.paint_visual(
                    ctx,
                    self.paint_to_local_rect(ctx, sv_rect),
                    self.paint_to_local_rect(
                        ctx,
                        Rect {
                            origin: Point::new(sv_rect.origin.x, sv_rect.origin.y),
                            size: Size::default(),
                        },
                    ),
                ),
            )
            .origin,
            self.paint_to_committed_visual_rect(
                ctx,
                self.paint_visual(
                    ctx,
                    self.paint_to_local_rect(ctx, sv_rect),
                    self.paint_to_local_rect(
                        ctx,
                        Rect {
                            origin: Point::new(
                                sv_rect.origin.x + sv_rect.size.width,
                                sv_rect.origin.y,
                            ),
                            size: Size::default(),
                        },
                    ),
                ),
            )
            .origin,
            vec![(0.0, white), (1.0, pure_hue)],
        ));
        ctx.painter.fill_rect(sv_rect, &sat_ramp);

        // Pass B — vertical value ramp: transparent (v=1, top) → black (v=0,
        // bottom), overlaid on pass A so the bottom edge darkens to black.
        let val_ramp = Paint::LinearGradient(LinearGradient::new(
            self.paint_to_committed_visual_rect(
                ctx,
                self.paint_visual(
                    ctx,
                    self.paint_to_local_rect(ctx, sv_rect),
                    self.paint_to_local_rect(
                        ctx,
                        Rect {
                            origin: Point::new(sv_rect.origin.x, sv_rect.origin.y),
                            size: Size::default(),
                        },
                    ),
                ),
            )
            .origin,
            self.paint_to_committed_visual_rect(
                ctx,
                self.paint_visual(
                    ctx,
                    self.paint_to_local_rect(ctx, sv_rect),
                    self.paint_to_local_rect(
                        ctx,
                        Rect {
                            origin: Point::new(
                                sv_rect.origin.x,
                                sv_rect.origin.y + sv_rect.size.height,
                            ),
                            size: Size::default(),
                        },
                    ),
                ),
            )
            .origin,
            vec![(0.0, transparent), (1.0, black)],
        ));
        ctx.painter.fill_rect(sv_rect, &val_ramp);

        // ── (2) Hue strip — one 6-stop `LinearGradient` through the six pure
        //    hue endpoints (0°/60°/…/300°, plus a closing 360° == 0° stop). ──
        let hue_stops: Vec<(f32, Color)> = (0..=6)
            .map(|i| {
                let t = i as f32 / 6.0;
                (t, Color::from_hsv(t * 360.0, 1.0, 1.0, 1.0))
            })
            .collect();
        let hue_grad = Paint::LinearGradient(LinearGradient::new(
            self.paint_to_committed_visual_rect(
                ctx,
                self.paint_visual(
                    ctx,
                    self.paint_to_local_rect(ctx, hue_rect),
                    self.paint_to_local_rect(
                        ctx,
                        Rect {
                            origin: Point::new(hue_rect.origin.x, hue_rect.origin.y),
                            size: Size::default(),
                        },
                    ),
                ),
            )
            .origin,
            self.paint_to_committed_visual_rect(
                ctx,
                self.paint_visual(
                    ctx,
                    self.paint_to_local_rect(ctx, hue_rect),
                    self.paint_to_local_rect(
                        ctx,
                        Rect {
                            origin: Point::new(
                                hue_rect.origin.x + hue_rect.size.width,
                                hue_rect.origin.y,
                            ),
                            size: Size::default(),
                        },
                    ),
                ),
            )
            .origin,
            hue_stops,
        ));
        ctx.painter.fill_rect(hue_rect, &hue_grad);

        // ── (3) Optional alpha strip — a `LinearGradient` from the current
        //    color at α=0 → α=255. ──
        if self.alpha {
            let alpha_grad = Paint::LinearGradient(LinearGradient::new(
                self.paint_to_committed_visual_rect(
                    ctx,
                    self.paint_visual(
                        ctx,
                        self.paint_to_local_rect(ctx, alpha_rect),
                        self.paint_to_local_rect(
                            ctx,
                            Rect {
                                origin: Point::new(alpha_rect.origin.x, alpha_rect.origin.y),
                                size: Size::default(),
                            },
                        ),
                    ),
                )
                .origin,
                self.paint_to_committed_visual_rect(
                    ctx,
                    self.paint_visual(
                        ctx,
                        self.paint_to_local_rect(ctx, alpha_rect),
                        self.paint_to_local_rect(
                            ctx,
                            Rect {
                                origin: Point::new(
                                    alpha_rect.origin.x + alpha_rect.size.width,
                                    alpha_rect.origin.y,
                                ),
                                size: Size::default(),
                            },
                        ),
                    ),
                )
                .origin,
                vec![
                    (0.0, Color::rgba(cur.r(), cur.g(), cur.b(), 0)),
                    (1.0, Color::rgba(cur.r(), cur.g(), cur.b(), 0xFF)),
                ],
            ));
            ctx.painter.fill_rect(alpha_rect, &alpha_grad);
        }

        // ── (4) Thumbs — composed from EXISTING `fill_circle` (SV thumb) +
        //    `fill_circle` (hue / alpha strip thumbs). Each thumb position is
        //    a pure function of the decomposed `color.get()`. ──
        // The thumbs' ink: the picker's own declared `.color(..)` through the
        // one resolver (subscribing, so a bound signal repaints) over the
        // stock pack's white — a parent's inherited ink does not recolour the
        // thumbs.
        // PALETTE-EXEMPT: thumb outline — pure white ring per the picker spec.
        let stock = openapp_style::StyleSlots::default().with_base(
            openapp_style::Style::default().with_color(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)),
        );
        let thumb_outline = Paint::Solid(
            openapp_style::resolve_style_slots(
                &ctx.theme,
                &self.slots,
                &stock,
                openapp_style::AccessibilityPreferences::signal().get(),
                openapp_style::PseudoStates::default(),
            )
            .ink(ctx.app_theme()),
        );
        let sv_thumb = self
            .paint_to_committed_visual_rect(
                ctx,
                self.paint_visual(
                    ctx,
                    self.paint_to_local_rect(ctx, sv_rect),
                    self.paint_to_local_rect(
                        ctx,
                        Rect {
                            origin: Point::new(
                                sv_rect.origin.x + sat * sv_rect.size.width,
                                sv_rect.origin.y + (1.0 - val) * sv_rect.size.height,
                            ),
                            size: Size::default(),
                        },
                    ),
                ),
            )
            .origin;
        ctx.painter
            .fill_circle(sv_thumb, THUMB_RADIUS, &thumb_outline);

        let hue_thumb = self
            .paint_to_committed_visual_rect(
                ctx,
                self.paint_visual(
                    ctx,
                    self.paint_to_local_rect(ctx, hue_rect),
                    self.paint_to_local_rect(
                        ctx,
                        Rect {
                            origin: Point::new(
                                hue_rect.origin.x + (hue / 360.0) * hue_rect.size.width,
                                hue_rect.origin.y + hue_rect.size.height * 0.5,
                            ),
                            size: Size::default(),
                        },
                    ),
                ),
            )
            .origin;
        ctx.painter
            .fill_circle(hue_thumb, THUMB_RADIUS, &thumb_outline);

        if self.alpha {
            let alpha_thumb = self
                .paint_to_committed_visual_rect(
                    ctx,
                    self.paint_visual(
                        ctx,
                        self.paint_to_local_rect(ctx, alpha_rect),
                        self.paint_to_local_rect(
                            ctx,
                            Rect {
                                origin: Point::new(
                                    alpha_rect.origin.x + alpha * alpha_rect.size.width,
                                    alpha_rect.origin.y + alpha_rect.size.height * 0.5,
                                ),
                                size: Size::default(),
                            },
                        ),
                    ),
                )
                .origin;
            ctx.painter
                .fill_circle(alpha_thumb, THUMB_RADIUS, &thumb_outline);
        }

        // focus-outline (T3) — the picker has no arrow-key target part, so the
        // stock keyboard focus ring goes around the WHOLE picker, through the
        // one painter.
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let (ring, armed) = crate::pseudo_state_paint::default_focus_ring(psr, ctx.app_theme());
        self.effects.paint_outline(ctx, bounds, 0.0, ring, armed);
    }
}

impl openapp_widget::Sizable for ColorPicker {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl ColorPicker {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for ColorPicker {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl ColorPicker {
    /// Intrinsic: the SV-field side × (SV side + gap + hue strip + the
    /// optional alpha strip + gap) — the one formula `Renderable::layout`
    /// constrains and the leaf-size door answers with.
    fn natural_size(&self, theme: &openapp_style::ComputedStyle) -> Size {
        let gap = openapp_style::defaults::color_picker_gap(&theme.spacing);
        let strips = if self.alpha {
            2.0 * (gap + STRIP_THICKNESS)
        } else {
            gap + STRIP_THICKNESS
        };
        Size {
            width: SV_SIDE,
            height: SV_SIDE + strips,
        }
    }
}

/// The picker paints content (the colour being edited) under its thumbs, so
/// every box target and state slot is refused at the builder; a declared
/// `color` inks the thumbs, and its cursor and composition declarations are
/// read by the runtime.
impl openapp_style::Styleable for ColorPicker {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        &mut self.slots
    }

    fn supports(&self, _target: openapp_style::StyleTarget) -> bool {
        false
    }
}

impl Widget for ColorPicker {
    // U5-1 a3 (found during a1) — a built-in leaf that declared no size and
    // rode the no-hook leaf fallback through `Renderable::layout`.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(self.natural_size(ctx.theme()).into())
    }

    /// focus-outline — the keyboard focus ring sits outside the picker.
    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.effects.outline_reach()
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.effects.painted_outline_reach()
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if ctx.detached_frame().is_some() {
            if self.regions.is_reactive() {
                return;
            }
            let local = ctx
                .detached_frame()
                .expect("transient color picker preparation requires a detached frame")
                .local();
            self.regions
                .set_detached(picker_regions(local, ctx.theme, ctx.direction, self.alpha));
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let alpha = self.alpha;
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = self.geometry_evaluations.clone();
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.regions, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a, b| a == b,
                        move || {
                            #[cfg(any(test, feature = "__test-support"))]
                            evaluations.set(evaluations.get() + 1);
                            let bounds = bounds.get()?;
                            let style = inputs.style()?;
                            let direction = inputs.direction()?;
                            Some(picker_regions(
                                SpaceRect::new(0.0, 0.0, bounds.size.width, bounds.size.height),
                                &style,
                                direction,
                                alpha,
                            ))
                        },
                    )
                }),
            ),
        )
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// A cancelled held press releases the grabbed channel without a
    /// color write.
    fn cancel_pointer_gesture(&self) {
        self.drag.cancel();
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let Some(result) = self.drag.pointer(
            ctx,
            event,
            &self.color,
            |pos| self.geometry_bounds.to_local(pos),
            |pos| self.hit_target(pos),
            |target, pos| self.drag_to(target, pos),
        ) {
            return result;
        }
        match event {
            // CP-3 — keyboard operability on the focused picker. The widget is
            // `is_focusable() == true`, so it joins the Tab focus ring; without
            // this arm a keyboard user could focus the control but never edit
            // any channel (a WCAG operability gap). Mirrors the `Slider` arrow
            // idiom (slider.rs): ArrowRight/Up raise saturation/value,
            // ArrowLeft/Down lower them, Home/End jump the SV field to its
            // corners — each recomposing via the channel-preserving `from_hsv`
            // path so hue + alpha survive. A held key steps once per repeat.
            UiEvent::KeyDown { key, .. } => {
                match ctx.direction().horizontal_key(key) {
                    Key::ArrowRight => {
                        self.nudge_sv(SV_KEY_STEP, 0.0);
                        EventResult::Handled
                    }
                    Key::ArrowLeft => {
                        self.nudge_sv(-SV_KEY_STEP, 0.0);
                        EventResult::Handled
                    }
                    Key::ArrowUp => {
                        self.nudge_sv(0.0, SV_KEY_STEP);
                        EventResult::Handled
                    }
                    Key::ArrowDown => {
                        self.nudge_sv(0.0, -SV_KEY_STEP);
                        EventResult::Handled
                    }
                    // Home → top-left of the SV field (white: s=0, v=1);
                    // End → top-right (the pure hue: s=1, v=1).
                    Key::Home => {
                        self.nudge_sv(-1.0, 1.0);
                        EventResult::Handled
                    }
                    Key::End => {
                        self.nudge_sv(1.0, 1.0);
                        EventResult::Handled
                    }
                    _ => EventResult::Ignored,
                }
            }
            _ => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "ColorPicker"
    }

    /// AccessKit accessibility node. Publishes the
    /// [`openapp_a11y::AxRole::ColorWell`] role, whose value string is read LIVE from
    /// `color.get()` — so after `color.set(new)` a re-queried node reflects
    /// the new color (NOT a frozen literal).
    ///
    /// Subscribing read (`get`) — re-querying `accessibility()` after a
    /// `color.set(new)` must observe the change, so the value tracks the
    /// bound signal; the paint-side `color.get()` already registers the
    /// repaint edge. Reverting the `color.get()` read makes the value
    /// stop tracking the bound signal; switching the role to `AxRole::Generic`
    /// fails the role publish.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        let cur = self.color.get();
        let value_str = if self.alpha {
            format!(
                "#{:02X}{:02X}{:02X}{:02X}",
                cur.r(),
                cur.g(),
                cur.b(),
                cur.a()
            )
        } else {
            format!("#{:02X}{:02X}{:02X}", cur.r(), cur.g(), cur.b())
        };
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::ColorWell)
                .with_value(Some(value_str)),
        )
    }
}

/// Free-function constructor — equivalent to [`ColorPicker::new`]. Binds the
/// caller's color (a `Signal<Color>` or another [`SignalBinding`] source).
pub fn color_picker(color: impl Into<SignalBinding<Color>>) -> ColorPicker {
    ColorPicker::new(color)
}

// ─────────────────────────────────────────────────────────────────────────
// `ColorWell` — G9/G6 (UI-parity): the compact swatch + popup variant.
// ─────────────────────────────────────────────────────────────────────────

/// The DEFAULT swatch width in logical pixels — compact enough to sit in a
/// formatting toolbar. this is the fallback for an un-sized well: a
/// declared [`Sizable::width`](openapp_widget::Sizable) (`.width(28)`) WINS
/// (honored in [`ColorWell`]'s `layout`), the toolbar's `fmt_w` box the widget
/// used to override with this constant.
const SWATCH_WIDTH: f32 = 40.0;
/// The default swatch height in logical pixels — sized to fit a ~28px toolbar
/// band with a little vertical breathing room.
const SWATCH_HEIGHT: f32 = 24.0;

/// The color-underline bar height (glyph/icon presentations) — the thin
/// live-color strip under the affordance, the Docs-toolbar "A with a colored
/// underline" idiom.
const UNDERLINE_HEIGHT: f32 = 3.0;
/// Horizontal inset of the underline bar from the trigger edges.
const UNDERLINE_INSET: f32 = 4.0;
/// Vertical gap between the glyph/icon content region and the underline bar.
const UNDERLINE_GAP: f32 = 1.0;

/// The neutral colour the `bridge` (HSV working handle) starts at when
/// the bound model is `None` — a mid grey, so opening the panel over a cleared
/// attribute lands the thumb in a sensible place rather than at black/white.
/// It lives in the palette: widgets reach colour only through
/// `openapp_style::palette`.
const NONE_BRIDGE_SEED: Color = openapp_style::palette::COLOR_PICKER_NONE_SEED;
/// The accessible name + label of the panel's "No colour" row (and
/// the well's a11y value when the model is `None`): the catalog's
/// `color-picker-no-color`, read where it is shown, so a locale
/// change reaches it.
fn none_label() -> String {
    crate::bundled_i18n::tr!("color-picker-no-color").into_owned()
}
/// Horizontal inset of the "no colour" diagonal slash from the swatch
/// edges — the classic empty-well "none" glyph.
const NONE_SLASH_INSET: f32 = 3.0;
// **G114** + card `padding-defaults`: the vertical gap between the panel's
// preset strip / none row / HSV panel (retired `PANEL_GAP`, 6) is the token
// `SpacingStep::Lg.half()`, and the gap between preset swatches (retired
// `PRESET_GAP`, 4) is `SpacingStep::Sm` — both follow the cascade's ramp.
/// The side length (square) of one preset swatch in the strip.
const PRESET_SWATCH_SIDE: f32 = 20.0;

/// How the closed [`ColorWell`] trigger renders (the popup/panel behavior is
/// identical across presentations — only the closed-trigger paint differs).
///
/// - [`Swatch`](Self::Swatch): the default look — a rounded rect filled
///   with the current color + a thin theme-foreground border.
/// - [`GlyphUnderline`](Self::GlyphUnderline): FLAT — a text glyph (e.g.
///   `"A"`) inked in the theme foreground over a thin bar filled with the
///   LIVE color (the Google-Docs text-color affordance). No swatch fill, no
///   border.
/// - [`IconUnderline`](Self::IconUnderline): FLAT — an
///   [`openapp_paint::Icon`] resource (e.g. a highlighter pen) blitted over
///   the same live-color bar (the Docs highlight affordance). The icon's
///   tint is the caller's job (`resource.tint(color)` before construction —
///   the `Icon` widget's explicit-tint contract).
enum ColorWellPresentation {
    /// The shipped compact swatch (default).
    Swatch,
    /// A glyph over a live-color underline bar — set via [`ColorWell::glyph`].
    GlyphUnderline {
        /// The glyph text (typically a single char, e.g. `"A"`).
        glyph: String,
    },
    /// A vector icon over a live-color underline bar — set via
    /// [`ColorWell::icon`].
    IconUnderline {
        /// The retained vector resource (pre-tinted by the caller). Boxed —
        /// the resource (parsed tree + raster cache) dwarfs the other
        /// variants (clippy `large_enum_variant`).
        icon: Box<openapp_paint::Icon>,
    },
}

/// A compact color **swatch** that opens the full
/// [`ColorPicker`] HSV panel in a live popup on click — the macOS `NSColorWell`
/// idiom, for toolbars where the ~160×184 inline panel does not fit.
///
/// `ColorWell` is the trigger-hosting-panel sibling of [`DatePicker`](crate::DatePicker)
/// (trigger→`CalendarView`) and [`crate::Dropdown`] (trigger→list): a small
/// swatch painted with the current color over a **caller-owned**
/// [`Signal<Color>`] that, on a primary-button MouseDown, opens a
/// [`Popup<ColorPicker>`] bound to the SAME signal. A drag in the hosted panel
/// writes that shared signal, so the closed swatch re-paints to the new color
/// (it subscribes via `color.get()`); the popup stays open (color-popover
/// semantics) until an outside-click or Escape dismisses it.
///
/// The bound color is signal-backed (the widget holds
/// the signal handle, not a `Color` field; all trait methods take `&self`).
/// `ColorWell` is [`openapp_widget::Sizable`], so its compact intrinsic can be
/// declaratively constrained (`.width(..)`/`.height(..)`).
///
/// # SELF-MANAGING (REACTIVE-SWAP P0)
///
/// `ColorWell` reads its `color` / `is_open` signals in its OWN `paint`/`handle`
/// and opens its panel through the LIVE `PopupWhen` overlay path — the
/// Combobox/DatePicker idiom — never a `dynamic()`/`show` reactive node.
///
/// ```ignore
/// use openapp_widgets::color_well;
/// use openapp_signals::Signal;
/// use openapp_paint::Color;
///
/// // The model attribute a highlight picker drives is `Option<Color>`: `None`
/// // is "no colour", which the well renders + the panel's "No colour" row sets.
/// let color = Signal::new(Some(Color::rgb(0x20, 0x80, 0xC0)));
/// color_well(color).presets(vec![
///     Color::rgb(0xFF, 0xF1, 0x76),
///     Color::rgb(0xB6, 0xF3, 0xC0),
/// ]);
/// ```
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct ColorWell {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// focus-outline — the retained outline reach `paint_overflow` reads.
    effects: openapp_widget::SurfacePaintState,
    /// This node's pseudo-state bits as a signal (the arena's
    /// `pseudo_state_source`, taken at mount). Paint reads through it so a
    /// `FOCUS_WITHIN` flip — the popup's content gaining / losing focus, which
    /// the runtime marks nothing dirty for — repaints the trigger's ring
    /// (family 3). `None` until mounted.
    node_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    /// **The closed trigger's style slots**: the swatch's border, radius,
    /// shadow and its focus / disabled rungs
    /// over [`openapp_style::defaults::trigger_slots`]. The swatch FILL is the
    /// bound colour — content, never style — so `Background` and the hover /
    /// press wash are rejected; a flat glyph / icon trigger has no box, so it
    /// takes only the ring and the disabled rung.
    slots: openapp_style::StyleSlots<openapp_style::StyleProps>,
    /// The color source of truth — a caller-owned `Signal<Option<Color>>`
    /// (the model attribute a word-processor picker drives is
    /// `Option<Color>`, so the well must express the absence — `None` is "no
    /// colour"). Shared (by value; `Signal` is `Copy`) into the hosted panel's
    /// "No colour" row + preset swatches, which write it directly.
    /// A binding, so a field of a larger value binds too ([`Signal::project`]).
    color: SignalBinding<Option<Color>>,
    /// **Bridge.** The hosted `ColorPicker` binds a `Signal<Color>` (it
    /// always edits SOME colour), so the well threads its `Option<Color>` model
    /// through this working handle: a drag on the HSV panel writes `bridge`, and
    /// [`Self::bridge_effect`] mirrors that into `color` as `Some(_)`. Seeded
    /// from the model on each open (`handle`), so the panel starts at the
    /// current colour (or the neutral seed when the model is `None`).
    bridge: Signal<Color>,
    /// **Bridge carry.** Owner slot for the `root_effect` that mirrors an
    /// HSV-panel drag (`bridge`) into the model (`color = Some(bridge)`).
    /// Installed ONCE in [`Self::new`] on the well's own signals; stored here so
    /// it lives for the well's lifetime yet dies with the widget on `Drop`
    /// (never handed to the scope — that would multiply across rebuilds). Never
    /// read — load-bearing purely for its `Drop` + its reactive subscription.
    #[allow(dead_code)]
    bridge_effect: EffectHandle,
    /// **Preset strip.** The optional row of one-click preset swatches the
    /// hosted panel renders above the "No colour" row (`.presets(..)`). Empty by
    /// default (no strip). Each preset writes `color = Some(that colour)`.
    presets: MaybeSignal<Vec<Color>>,
    /// **SELF-MANAGED open state.** A widget-local `is_open: Signal<bool>`
    /// (default `false`) the well reads in its own paint/handle/accessibility —
    /// NOT a reactive-swap node. `handle` flips it true + mounts the popup;
    /// outside-click / Escape flip it back false (the popup's dismiss handler).
    is_open: Signal<bool>,
    popup_host: crate::owner_popup::OwnerPopup,
    /// Whether the hosted panel shows the alpha strip (`.alpha(true)`), threaded
    /// into the popup's `ColorPicker`. Default `false`.
    alpha: bool,
    /// The popup panel's override (`.panel_style(..)`): the panel
    /// always paints; this sets its background, border, radius, shadow and
    /// padding over the popup panel's defaults.
    panel_style: openapp_widget::SurfaceChrome,
    /// Whether the well is disabled (`.disabled(..)`). A disabled well never
    /// opens. Default `MaybeSignal::value(false)`.
    disabled: MaybeSignal<bool>,
    /// Read-only binding to the runtime's committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,

    /// How the closed trigger renders — the shipped swatch (default) or a
    /// flat glyph/icon over a live-color underline bar (the Docs-toolbar
    /// affordances). Set via [`Self::glyph`] / [`Self::icon`]; ONLY the
    /// closed-trigger paint differs — hit area, popup mount/dismiss, and
    /// a11y are presentation-independent.
    presentation: ColorWellPresentation,
}

impl ColorWell {
    /// Construct a `ColorWell` bound to the caller-owned `color` signal. The
    /// supplied `Signal<Option<Color>>` IS the source of truth: `paint()` reads
    /// it (the swatch fill, or the "no colour" glyph when `None`), the hosted
    /// panel's "No colour" row writes `None`, its preset swatches write
    /// `Some(preset)`, and an HSV drag writes `Some(_)` through the bridge.
    pub fn new(color: impl Into<SignalBinding<Option<Color>>>) -> Self {
        let color = color.into();
        // The bridge starts at the model's current colour, or the neutral seed
        // when the model is `None` (the HSV panel always edits SOME colour).
        let bridge = Signal::new(color.peek().unwrap_or(NONE_BRIDGE_SEED));
        // bridge → color carry: an HSV-panel drag writes `bridge`; mirror it
        // into the model as `Some(_)`. A closure-local `last` skips the
        // registration run and guards no-op churn (the cadence bridge idiom);
        // `set_if_changed` keeps a drag that lands the model's current value
        // from re-emitting. `.peek()`-free read of `bridge` is the sole dep, so
        // the `color.set_if_changed` write cannot self-trigger the effect.
        let bridge_effect = {
            let color = color.clone();
            let bridge = bridge.clone();
            let last = Cell::new(bridge.peek());
            openapp_signals::guarded_root_effect(move || {
                let c = bridge.get();
                if last.replace(c) == c {
                    return;
                }
                color.set_if_changed(Some(c));
            })
        };
        Self {
            ax: openapp_widget::AxDecl::default(),
            effects: openapp_widget::SurfacePaintState::default(),
            node_states: openapp_widget::MountBound::new(),
            slots: openapp_style::StyleSlots::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            color,
            bridge,
            bridge_effect,
            presets: MaybeSignal::value(Vec::new()),
            is_open: Signal::new(false),
            popup_host: Default::default(),
            alpha: false,
            panel_style: openapp_widget::SurfaceChrome::default(),
            disabled: MaybeSignal::value(false),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            presentation: ColorWellPresentation::Swatch,
        }
    }

    /// **the optional preset strip.** Supply a row of one-click preset
    /// colours the hosted panel renders above the "No colour" row. Accepts an
    /// `impl Into<MaybeSignal<Vec<Color>>>`, so a static palette or a reactive
    /// one both work. Selecting a preset writes `Some(that colour)` to the bound
    /// signal. Empty by default (no strip).
    pub fn presets(mut self, presets: impl Into<MaybeSignal<Vec<Color>>>) -> Self {
        self.presets = presets.into();
        self
    }

    /// Render the closed trigger as a FLAT text glyph (e.g. `"A"`) inked in
    /// the theme foreground over a thin bar filled with the LIVE bound color
    /// — the Google-Docs text-color affordance. Replaces the swatch fill +
    /// border entirely (no chrome); the popup/panel behavior is unchanged.
    /// Mount refuses a border, corner radius or shadow declaration combined
    /// with this presentation, naming both builders regardless of call order.
    pub fn glyph(mut self, glyph: impl Into<String>) -> Self {
        self.presentation = ColorWellPresentation::GlyphUnderline {
            glyph: glyph.into(),
        };
        self
    }

    /// Render the closed trigger as a FLAT vector icon (e.g. a highlighter
    /// pen) over the same live-color underline bar — the Docs highlight
    /// affordance. The icon's tint is the caller's job
    /// (`resource.tint(color)` before construction — the `Icon` widget's
    /// explicit-tint contract); the bar alone tracks the bound signal.
    /// Mount refuses a border, corner radius or shadow declaration combined
    /// with this presentation (see [`Self::glyph`]).
    pub fn icon(mut self, icon: impl Into<openapp_paint::Icon>) -> Self {
        self.presentation = ColorWellPresentation::IconUnderline {
            icon: Box::new(icon.into()),
        };
        self
    }

    /// Refuse a declaration the final presentation cannot paint, once all
    /// builders have run. The same pair refuses in either order.
    fn validate_presentation(&self) {
        use openapp_style::StyleTarget as T;
        let builder = match &self.presentation {
            ColorWellPresentation::Swatch => return,
            ColorWellPresentation::GlyphUnderline { .. } => "glyph",
            ColorWellPresentation::IconUnderline { .. } => "icon",
        };
        for target in [T::Border, T::CornerRadius, T::Shadow] {
            assert!(!self.slots.declares_any(&[target]),
                "ColorWell::{builder} with `{}` cannot mount: a flat trigger has no box to paint it on", target.name());
        }
    }

    /// Show the alpha strip in the hosted HSV panel (threaded into the popup's
    /// [`ColorPicker::alpha`]). Also widens the swatch's a11y hex read-out to
    /// `#RRGGBBAA`. Default `false`.
    pub fn alpha(mut self, enabled: bool) -> Self {
        self.alpha = enabled;
        self
    }

    /// Override the picker popup's panel: its background, border, radius,
    /// shadow and padding. The panel always paints; unset fields keep
    /// the popup panel's defaults — the opaque surface floor, the rule-ink
    /// frame, `radius.lg`, the popup padding. Supplied fields can be reactive.
    /// The same builder name as `Dropdown::panel_style` /
    /// `DatePicker::calendar_panel_style`.
    pub fn panel_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.panel_style = openapp_widget::SurfaceChrome::new(style);
        self
    }

    /// Set the disabled state (`impl Into<MaybeSignal<bool>>`, static or
    /// reactive). A disabled well never opens its panel.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.disabled = disabled.into();
        self
    }
    /// Capture final builder data once; PopupWhen builds fresh content on each open.
    /// The host child supplies the live parent target and runtime-owned dismissal.
    fn build_picker_popup(&self) -> impl Fn() -> Popup + 'static + use<> {
        let alpha = self.alpha;
        let bridge = self.bridge.clone();
        let color = self.color.clone();
        let panel_style = self.panel_style.style.clone();
        let presets = self.presets.clone();
        move || {
            let seed = color.peek().unwrap_or_else(|| bridge.peek());
            bridge.set_if_changed(seed);
            let picker = ColorPicker::new(bridge.clone()).alpha(alpha);

            let mut panel = crate::column().gap(openapp_style::SpacingStep::Lg.half());

            // Preset strip (only when non-empty): a row of one-click swatches.
            let presets = presets.peek();
            if !presets.is_empty() {
                let mut strip = crate::row().gap(openapp_style::SpacingStep::Sm);
                for preset in presets {
                    strip = strip.child(PresetSwatch::new(color.clone(), bridge.clone(), preset));
                }
                panel = panel.child(strip);
            }

            // The "No colour" row — writes `None` (G114's whole point).
            panel = panel.child(NoneRow::new(color.clone()));

            // The HSV panel, bound to the working `bridge`.
            panel = panel.child(picker);

            // w3-38 — the popup body is the panel wrapped around the composite,
            // `panel_style` its override.
            let panel = crate::popup_panel::PopupPanel::new(
                panel,
                openapp_widget::SurfaceChrome::new(panel_style.clone()),
            );

            // The `Below` anchor auto-targets the swatch: `PopupWhen`
            // defaults a directional popup's `anchor_target` to the mounting widget
            // (this well), so the panel drops below the LIVE swatch rect with no
            // per-widget id plumbing.
            Popup::new(panel)
                .anchor(PopupAnchor::below())
                .dismiss_on_outside_click(true)
                .dismiss_on_escape(true)
                // Family 3 — focus moves INTO the popup (the trapping scope blurs
                // the trigger behind it); the trigger keeps its ring through
                // FOCUS_WITHIN, with the opening modality (a click-opened popup
                // shows no trigger ring, a keyboard-opened one does).
                .autofocus()
            // SELF-MANAGED dismiss: bind the well's `is_open` so the runtime's
            // per-frame reconcile tears the popup down when an outside-click /
            // Escape flips it false via `on_dismiss`.
        }
    }

    fn swatch_intrinsic(&self) -> Size {
        let width = self
            .sizing
            .width
            .and_then(openapp_style::Dimension::px)
            .unwrap_or(SWATCH_WIDTH);
        Size {
            width,
            height: SWATCH_HEIGHT,
        }
    }

    /// The `#RRGGBB(AA)` hex read-out for the current color — the a11y value
    /// string (mirrors `ColorPicker::accessibility`). `None` model ⇒ the "no
    /// colour" label, so AT announces the cleared attribute.
    fn hex_value(&self) -> String {
        let Some(c) = self.color.peek() else {
            return none_label();
        };
        if self.alpha {
            format!("#{:02X}{:02X}{:02X}{:02X}", c.r(), c.g(), c.b(), c.a())
        } else {
            format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
        }
    }

    /// Test-only: the cached swatch hit rect from the current prepared geometry.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn trigger_bounds_for_test(&self) -> Option<Rect> {
        self.geometry_bounds.get()
    }
}

impl Renderable for ColorWell {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // **Disabled.** The runtime's DISABLED bit (card w3-05: the own
        // `.disabled(..)` input OR a disabled ancestor). A disabled well —
        // swatch fill + border + glyph + the live-color underline bar — dims as
        // ONE unit in the runtime's layer at the theme's `disabled_opacity`
        // (card w3-03), not per colour here.
        // Family 3 — focus inside (the open panel) counts as focus.
        let psr = crate::pseudo_state_paint::read_pseudo_state_source(ctx, &self.node_states)
            .with_focus_within();
        // Family 3 — THE trigger chrome: the slots over the one trigger pack;
        // the ring is keyboard-only (the focus-visible discipline).
        let (computed, fallback) =
            crate::field_chrome::resolve(ctx, &self.slots, WELL_PACK, Self::states(psr));

        // §3.2 read-tracking — read the bound `Option<Color>` via the
        // subscribing `get()` so the trigger auto-subscribes; a write (a drag in
        // the hosted panel, a preset / none-row pick, or a caller-driven
        // binding) re-paints. `None` is "no colour" (G114): the swatch renders
        // the empty-well "none" glyph instead of a colour fill.
        let value = self.color.get();
        // The "no colour" ink — the theme ERROR red as a thin GRAPHIC on the
        // well's surface (the classic red "none" slash).
        let none_ink =
            openapp_style::defaults::error_graphic(ctx.app_theme(), ctx.app_theme().surface);

        // Hit area = the full allotted bounds (a click anywhere on the trigger
        // opens the panel — the DatePicker root-filling trigger convention).
        // Presentation-independent.

        match &self.presentation {
            ColorWellPresentation::Swatch => {
                // The swatch is the one trigger box (the pack's radius, border
                // band following it, state wash, ring) whose FILL is the bound
                // colour — content, not style. `None` fills the neutral surface
                // (an empty well) and strokes the diagonal "none" slash over it.
                let fill = match value {
                    Some(c) => Paint::Solid(c),
                    None => crate::surface_fallback::surface_paint(ctx.app_theme()),
                };
                crate::field_chrome::paint_with_fill(
                    ctx,
                    &self.effects,
                    bounds,
                    &self.slots,
                    &computed,
                    &fallback,
                    fill,
                );
                if value.is_none() {
                    Self::paint_none_slash(ctx, bounds, none_ink);
                }
            }
            ColorWellPresentation::GlyphUnderline { glyph } => {
                // FLAT (no swatch fill, no border): the glyph inked in the
                // theme foreground, centered in the region above the bar.
                let fg = computed.ink(ctx.app_theme());
                // GAPS G70 — the glyph shapes at the cascaded `ctx.theme.font_size`
                // (a `with_theme` scope's band size, or the framework 14.0 default
                // — the value the retired `GLYPH_FONT_SIZE` pinned), never a
                // private constant, so a band can size the well's glyph.
                let para = LaidOutParagraph::from_simple_string(
                    glyph,
                    ctx.theme.font_size,
                    fg,
                    ctx.direction,
                );
                let content = Self::underline_regions(bounds).0;
                // A lone glyph used as a graphic: its INK is what the eye
                // centres on, not the line box around it.
                ctx.painter.draw_paragraph(
                    &para,
                    para.origin_in(content, TextBox::Ink, Alignment::Center),
                );
                // The underline bar tracks the live colour; `None` replaces it
                // with the "none" slash (G114).
                match value {
                    Some(c) => Self::paint_underline_bar(ctx, bounds, c),
                    None => Self::paint_none_slash(ctx, bounds, none_ink),
                }
            }
            ColorWellPresentation::IconUnderline { icon } => {
                // FLAT: the vector resource blitted square, centered above the
                // bar — the `Icon` widget's rasterize-and-blit consumption
                // (per-`(size, scale_factor, tint)` cache; `draw_image`, no new
                // Painter primitive). A degenerate raster is a no-op blit.
                let content = Self::underline_regions(bounds).0;
                let dest = openapp_geo::ContentInsets::new(openapp_geo::Insets::symmetric(
                    0.0,
                    UNDERLINE_INSET,
                ))
                .content_rect(content)
                .centered_square(f32::MAX);
                let side = dest.size.width;
                if side > 0.0 {
                    if let Some(image) = icon.rasterized_image(side, side, ctx.scale_factor) {
                        ctx.painter.draw_image(&image, dest);
                    }
                }
                match value {
                    Some(c) => Self::paint_underline_bar(ctx, bounds, c),
                    None => Self::paint_none_slash(ctx, bounds, none_ink),
                }
            }
        }
        // The flat presentations paint no box: only the trigger's ring.
        if !matches!(self.presentation, ColorWellPresentation::Swatch) {
            crate::field_chrome::paint_ring(
                ctx,
                &self.effects,
                bounds,
                &self.slots,
                &computed,
                &fallback,
            );
        }
    }
}

impl ColorWell {
    /// The states the trigger resolves — paint and `state_opacity` both read
    /// here. The trigger pack's keyboard-only ring and disabled rung, and NO
    /// pointer rung: the swatch reads out the bound colour unwashed (see
    /// `supports`).
    fn states(psr: crate::pseudo_state_paint::PseudoStateRead) -> openapp_style::PseudoStates {
        crate::pseudo_state_paint::trigger_states(
            psr,
            crate::pseudo_state_paint::FocusRingOn::Keyboard,
        )
        .with_hover(false)
        .with_active(false)
        .with_pressed(false)
    }

    /// The live-color underline bar shared by the glyph/icon presentations: a
    /// thin `fill_rect` strip at the trigger's bottom edge, inset
    /// horizontally, filled with the CURRENT bound color (the subscribing
    /// read happens in `paint` — this helper takes the already-read value).
    fn underline_regions(bounds: Rect) -> (Rect, Rect) {
        let (bar, content) = bounds.split_edge(
            openapp_geo::RectEdge::Bottom,
            UNDERLINE_HEIGHT,
            UNDERLINE_GAP,
        );
        let bar =
            openapp_geo::ContentInsets::new(openapp_geo::Insets::symmetric(0.0, UNDERLINE_INSET))
                .content_rect(bar);
        (content, bar)
    }

    fn paint_underline_bar(ctx: &mut PaintCtx<'_>, bounds: Rect, cur: Color) {
        ctx.painter
            .fill_rect(Self::underline_regions(bounds).1, &Paint::Solid(cur));
    }

    /// **the "no colour" glyph.** A diagonal slash from the bottom-left
    /// to the top-right of the trigger, stroked in `ink` (the theme error token
    /// — the classic empty-well "none" indicator). Recorded as a first-class
    /// `stroke_path`, so a painter-record witness discriminates `None` (a slash
    /// is present) from `Some` (a colour fill, no slash) without pinning any
    /// literal RGB.
    fn paint_none_slash(ctx: &mut PaintCtx<'_>, bounds: Rect, ink: Color) {
        let content =
            openapp_geo::ContentInsets::new(openapp_geo::Insets::uniform(NONE_SLASH_INSET))
                .content_rect(bounds);
        if content.size.width <= 0.0 || content.size.height <= 0.0 {
            return;
        }
        let path = PathBuilder::new()
            .move_to(Point::new(
                content.origin.x,
                content.origin.y + content.size.height,
            ))
            .line_to(Point::new(
                content.origin.x + content.size.width,
                content.origin.y,
            ))
            .build();
        ctx.painter
            .stroke_path(&path, &Paint::Solid(ink), &Stroke::default());
    }
}

impl openapp_widget::Sizable for ColorWell {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl ColorWell {}

/// Family 3 — the closed trigger, styled through its slots over
/// [`openapp_style::defaults::trigger_slots`]. What it resolves depends on the
/// presentation: the swatch is a box (all but its content fill and the pointer
/// rungs that would wash it), a flat glyph / icon trigger is not (only its ring
/// and the disabled rung).
impl openapp_style::Styleable for ColorWell {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        &mut self.slots
    }

    fn can_declare(&self, target: openapp_style::StyleTarget) -> bool {
        use openapp_style::StyleTarget as T;
        self.supports(target) || matches!(target, T::Border | T::CornerRadius | T::Shadow)
    }

    fn supports(&self, target: openapp_style::StyleTarget) -> bool {
        use openapp_style::StyleTarget as T;
        // The swatch fill is the bound colour (content), and a hover / press
        // wash over it would read out a colour that is not the value (owner
        // veto on family 3): pointer feedback is the click that opens the
        // panel. No trigger has a persistent ON state; the swatch has no
        // content inset. So Background, Hover, Active, Selected and Padding
        // are unsupported, as is any target added after this widget.
        matches!(target, T::Outline | T::Focus | T::Disabled)
            || (matches!(target, T::Border | T::CornerRadius | T::Shadow)
                && matches!(self.presentation, ColorWellPresentation::Swatch))
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for ColorWell {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

/// The well's stock box pack — ONE value for its paint and its geometry
/// preparation (the armed ring both compute must not drift).
const WELL_PACK: crate::field_chrome::Pack = openapp_style::defaults::trigger_slots;

impl ColorWell {
    fn open_popup(&self, _ctx: &mut EventCtx<'_>) {
        if !self.is_open.peek() {
            self.is_open.set(true);
        }
    }
}

impl Widget for ColorWell {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(self.swatch_intrinsic().into())
    }

    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        self.popup_host.children(out);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if !self.popup_host.registered() {
            let factory = self.build_picker_popup();
            self.popup_host.register(
                arena,
                openapp_widget::PopupWhen::from_popup(self.is_open.clone(), factory),
            );
        }
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.popup_host.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.popup_host.contribution()
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own: Size,
        _children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.popup_host.placement(own.width)
    }

    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target != openapp_widget::AxActionTarget::Node {
            return openapp_widget::AxActionTable::default();
        }
        let Some(expanded) = self.accessibility().and_then(|node| node.state.expanded) else {
            return openapp_widget::AxActionTable::default();
        };
        let table =
            openapp_widget::AxActionTable::default().expansion(
                expanded,
                |action, ctx| match action {
                    openapp_a11y::AxExpandAction::Expand => self.open_popup(ctx),
                    openapp_a11y::AxExpandAction::Collapse => self.is_open.set(false),
                },
            );
        if !expanded {
            table.click(|ctx| {
                self.open_popup(ctx);
            })
        } else {
            table
        }
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.disabled.clone())
    }
    /// The trigger's shadow and focus ring reach outside it (the one field
    /// chrome's damage reach).
    fn paint_overflow(&self) -> openapp_geo::Insets {
        crate::field_chrome::overflow(&self.effects, &self.slots)
    }

    /// The ink outside the bounds RIGHT NOW (the painted ring / shadow), the
    /// skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        crate::field_chrome::ink_overflow(&self.effects)
    }

    /// The panel anchors past the ring the well is ARMED with under
    /// this frame's theme (prepared below), not past the damage union.
    fn anchor_reach(&self) -> openapp_geo::Insets {
        crate::field_chrome::anchor_reach(&self.effects, &self.slots)
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    /// Record the armed ring under the frame's theme before the panel
    /// anchors (the same slots over the same pack the paint resolves).
    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, _bounds: Rect) {
        crate::field_chrome::prepare_ring(&self.effects, &self.slots, WELL_PACK, ctx.app_theme);
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    // Card `w3-03` / family 3: this node's state-rung opacity — its
    // declaration over the SAME pack and states its paint resolves.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        let psr = state.with_focus_within();
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::trigger_slots(theme),
            Self::states(psr),
        )
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        let hover_armed = ctx.menu_bar_slide_armed();
        crate::control_activation::popup_trigger(
            event,
            self.disabled.peek(),
            self.is_open.peek(),
            || self.geometry_bounds.get(),
            hover_armed,
            || self.open_popup(ctx),
        )
        .unwrap_or(EventResult::Ignored)
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
        self.validate_presentation();
        // Family 3: paint reads this node's PRODUCED bits through their
        // source, so a FOCUS_WITHIN flip repaints the ring.
        if let Some(source) = mount.arena().pseudo_state_source(mount.widget_id()) {
            mount.bind(&self.node_states, source);
        }
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "ColorWell"
    }

    /// ColorWell consents to keyboard activation (the runtime's PRESSED
    /// activation arm) — same contract as [`DatePicker`](crate::DatePicker) / [`crate::Dropdown`].
    fn activates_on_space_enter(&self) -> bool {
        true
    }

    /// AccessKit node — publishes [`openapp_a11y::AxRole::ColorWell`] (the same
    /// role the inline `ColorPicker` publishes) with the live `#RRGGBB(AA)` hex
    /// value and `expanded = is_open` (the self-managed panel state).
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        let state = openapp_widget::AxState::default().with_expanded(Some(self.is_open.peek()));
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::ColorWell)
                .with_value(Some(self.hex_value()))
                .with_state(state),
        )
    }
}

impl openapp_widget::__private::WidgetProbes for ColorWell {
    /// **a popup-trigger capability.** A `ColorWell` opens its HSV
    /// panel on a primary press, so it is a menu-bar session PARTICIPANT when
    /// enrolled in a [`menu_bar_group`](crate::menu_bar_group) scope. A
    /// lone/ungrouped well is NOT a member — unchanged.
    fn opens_popup_on_press(&self) -> bool {
        true
    }
}

/// House free fn — equivalent to [`ColorWell::new`]. The documented constructor
/// surface, shipped per the house free-fn convention alongside `color_picker()`
/// / `date_picker()` (every shipped `openapp-widgets` widget ships a lowercase
/// free fn next to `Type::new`).
pub fn color_well(color: impl Into<SignalBinding<Option<Color>>>) -> ColorWell {
    ColorWell::new(color)
}

/// The `#RRGGBB` hex string for a preset colour — its a11y name, so
/// AT announces which preset a swatch is.
fn preset_hex(c: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

// ─────────────────────────────────────────────────────────────────────────
// `PresetSwatch` — G114: one one-click preset in the panel's preset strip.
// ─────────────────────────────────────────────────────────────────────────

/// A single preset colour in the [`ColorWell`] panel's preset strip. On a
/// primary press (or `Space`/`Enter` while focused) it writes `Some(value)` to
/// the well's bound `Signal<Option<Color>>` AND seeds the HSV `bridge` to the
/// same colour, so the open panel jumps to the preset. Reactive — no callback:
/// the swatch writes the bound signal directly (the `ColorPicker` drag idiom).
struct PresetSwatch {
    sizing: openapp_widget::LayoutStyle,
    /// The well's model — written `Some(value)` on activation.
    color: SignalBinding<Option<Color>>,
    /// The HSV working handle — seeded to `value` so the panel jumps here.
    bridge: Signal<Color>,
    /// The preset colour this swatch offers.
    value: Color,
    geometry_bounds: openapp_widget::GeometryBounds,
}

impl PresetSwatch {
    fn new(color: SignalBinding<Option<Color>>, bridge: Signal<Color>, value: Color) -> Self {
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            color,
            bridge,
            value,
            geometry_bounds: openapp_widget::GeometryBounds::default(),
        }
    }

    /// The single write both the pointer + keyboard activation arms share:
    /// `Some(value)` into the model (one guarded write), + the bridge seed so
    /// the open HSV panel follows. `set_if_changed` keeps the pick to ONE model
    /// write (the bridge seed's `bridge_effect` echo is deduped against the
    /// value just written). See [`ColorWell::bridge_effect`].
    fn activate(&self) {
        self.color.set_if_changed(Some(self.value));
        self.bridge.set_if_changed(self.value);
    }
}

impl Renderable for PresetSwatch {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let swatch_radius = ctx.app_theme().radius.md;
        ctx.painter
            .fill_rrect(bounds, swatch_radius, &Paint::Solid(self.value));
        let border = openapp_style::defaults::border(ctx.app_theme());
        let border_rect = self.geometry_bounds.to_committed_visual_rect(
            self.geometry_bounds.visual(
                self.geometry_bounds.to_local_rect(bounds),
                self.geometry_bounds
                    .to_local_rect(ctx.snap_stroke_rect(bounds)),
            ),
        );
        ctx.painter
            .stroke_rect(border_rect, &Paint::Solid(border), &Stroke::default());
    }
}

impl openapp_widget::Sizable for PresetSwatch {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for PresetSwatch {
    // Heat 3 / U5-1 c — the swatch square.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: PRESET_SWATCH_SIDE,
            height: PRESET_SWATCH_SIDE,
        }))
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target == openapp_widget::AxActionTarget::Node {
            openapp_widget::AxActionTable::default().click(|_ctx| {
                self.activate();
            })
        } else {
            openapp_widget::AxActionTable::default()
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn activates_on_space_enter(&self) -> bool {
        true
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn type_name(&self) -> &'static str {
        "ColorWellPreset"
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if self.geometry_bounds.get().is_some_and(|r| r.contains(*pos)) {
                    self.activate();
                    return EventResult::Handled;
                }
                EventResult::Ignored
            }
            UiEvent::KeyDown { key, repeat, .. }
                if !*repeat && matches!(key, Key::Space | Key::Enter) =>
            {
                self.activate();
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }

    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Button)
                .with_name(Some(preset_hex(self.value))),
        )
    }
}

// ─────────────────────────────────────────────────────────────────────────
// `NoneRow` — G114: the panel's "No colour" row (writes `None`).
// ─────────────────────────────────────────────────────────────────────────

/// The [`ColorWell`] panel's "No colour" row — the affordance that clears the
/// attribute.
/// On a primary press (or `Space`/`Enter` while focused) it writes `None` to the
/// well's bound `Signal<Option<Color>>`, taking the colour attribute back off.
/// Reactive — no callback. AT announces it as a `Button` named "No color".
struct NoneRow {
    sizing: openapp_widget::LayoutStyle,
    /// The well's model — written `None` on activation.
    color: SignalBinding<Option<Color>>,
    geometry_bounds: openapp_widget::GeometryBounds,
}

impl NoneRow {
    fn new(color: SignalBinding<Option<Color>>) -> Self {
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            color,
            geometry_bounds: openapp_widget::GeometryBounds::default(),
        }
    }
}

impl NoneRow {
    /// The row's type (the Small step, the menu-row type its
    /// label paints at) and its pitch under the density.
    fn row(theme: &openapp_style::ComputedStyle) -> crate::typography::RowMetrics {
        crate::typography::row(
            theme,
            theme.type_scale.small,
            crate::typography::RowType::Declared(None),
        )
    }
}

impl Renderable for NoneRow {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // A small empty "none" swatch (border + error slash) at the left, then
        // the "No color" label — the classic no-colour menu row.
        let logical_mini = Rect {
            origin: Point::new(
                bounds.origin.x,
                bounds.origin.y + ((bounds.size.height - PRESET_SWATCH_SIDE) * 0.5).max(0.0),
            ),
            size: Size {
                width: PRESET_SWATCH_SIDE.min(bounds.size.width),
                height: PRESET_SWATCH_SIDE.min(bounds.size.height),
            },
        };
        let mini = self
            .geometry_bounds
            .to_committed_visual_rect(self.geometry_bounds.visual(
                self.geometry_bounds.to_local_rect(bounds),
                self.geometry_bounds.to_local_rect(logical_mini),
            ));
        let surface = crate::surface_fallback::surface_paint(ctx.app_theme());
        let swatch_radius = ctx.app_theme().radius.md;
        ctx.painter.fill_rrect(mini, swatch_radius, &surface);
        let fg = ctx.theme.ink(ctx.app_theme());
        let border = openapp_style::defaults::border(ctx.app_theme());
        let border_rect = self.geometry_bounds.to_committed_visual_rect(
            self.geometry_bounds.visual(
                self.geometry_bounds.to_local_rect(bounds),
                self.geometry_bounds
                    .to_local_rect(ctx.snap_stroke_rect(logical_mini)),
            ),
        );
        ctx.painter
            .stroke_rect(border_rect, &Paint::Solid(border), &Stroke::default());
        let slash =
            openapp_style::defaults::error_graphic(ctx.app_theme(), ctx.app_theme().surface);
        ColorWell::paint_none_slash(ctx, mini, slash);

        let para = crate::typography::paragraph(
            &ctx.theme,
            ctx.direction,
            &none_label(),
            Self::row(&ctx.theme).font,
            fg,
        );
        let label_x = logical_mini.origin.x
            + logical_mini.size.width
            + UNDERLINE_INSET
            + openapp_style::SpacingStep::Sm.of(&ctx.theme.spacing);
        let band = Rect {
            origin: Point::new(label_x, bounds.origin.y),
            size: Size {
                width: (bounds.origin.x + bounds.size.width - label_x).max(0.0),
                height: bounds.size.height,
            },
        };
        let band = self
            .geometry_bounds
            .to_committed_visual_rect(self.geometry_bounds.visual(
                self.geometry_bounds.to_local_rect(bounds),
                self.geometry_bounds.to_local_rect(band),
            ));
        ctx.painter.draw_paragraph(
            &para,
            para.origin_in(
                band,
                TextBox::CapBand,
                if ctx.direction.is_rtl() {
                    Alignment::CenterRight
                } else {
                    Alignment::CenterLeft
                },
            ),
        );
    }
}

impl openapp_widget::Sizable for NoneRow {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for NoneRow {
    // Heat 3 / U5-1 c — one row pitch under the square.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: SV_SIDE,
            height: Self::row(ctx.theme()).pitch,
        }))
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target == openapp_widget::AxActionTarget::Node {
            openapp_widget::AxActionTable::default().click(|_ctx| {
                self.color.set_if_changed(None);
            })
        } else {
            openapp_widget::AxActionTable::default()
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn activates_on_space_enter(&self) -> bool {
        true
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn type_name(&self) -> &'static str {
        "ColorWellNoneRow"
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if self.geometry_bounds.get().is_some_and(|r| r.contains(*pos)) {
                    self.color.set_if_changed(None);
                    return EventResult::Handled;
                }
                EventResult::Ignored
            }
            UiEvent::KeyDown { key, repeat, .. }
                if !*repeat && matches!(key, Key::Space | Key::Enter) =>
            {
                self.color.set_if_changed(None);
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }

    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Button)
                .with_name(Some(none_label())),
        )
    }
}

/// The alpha channel of `c` normalized to `[0, 1]` — `from_hsv` takes alpha
/// as a normalized `f32`, so the channel-preserving recompose threads the
/// current alpha through this.
fn alpha_f32(c: Color) -> f32 {
    c.a() as f32 / 255.0
}

/// Map a window-local cursor against the SV-field rect `r` to a clamped
/// `(saturation, value)` pair in `[0, 1]²` — `saturation` grows left→right,
/// `value` grows bottom→top (so the top-left corner is white `s=0,v=1`, the
/// top-right is the pure hue `s=1,v=1`, the bottom is black `v=0`).
/// One region algorithm, preserving its input frame for hit geometry and paint.
fn color_picker_regions<S>(
    bounds: SpaceRect<S>,
    gap: f32,
    alpha: bool,
) -> (SpaceRect<S>, SpaceRect<S>, SpaceRect<S>) {
    let strips_budget = if alpha {
        2.0 * (gap + STRIP_THICKNESS)
    } else {
        gap + STRIP_THICKNESS
    };
    let sv_side = bounds
        .size
        .width
        .min(bounds.size.height - strips_budget)
        .max(0.0);
    let (sv, strips) = bounds.split_edge(openapp_geo::RectEdge::Top, sv_side, gap);
    let (hue, remaining) = strips.split_edge(openapp_geo::RectEdge::Top, STRIP_THICKNESS, gap);
    let alpha = if alpha {
        remaining
            .split_edge(openapp_geo::RectEdge::Top, STRIP_THICKNESS, 0.0)
            .0
    } else {
        SpaceRect::default()
    };
    (sv, hue, alpha)
}

fn sv_fraction<S>(r: SpaceRect<S>, pos: SpacePoint<S>) -> (f32, f32) {
    let w = r.size.width.max(f32::EPSILON);
    let h = r.size.height.max(f32::EPSILON);
    let sat = ((pos.x - r.origin.x) / w).clamp(0.0, 1.0);
    let val = (1.0 - (pos.y - r.origin.y) / h).clamp(0.0, 1.0);
    (sat, val)
}

/// Map a window-local cursor against a horizontal strip rect `r` to a clamped
/// fraction in `[0, 1]` along its width. Used by the hue + alpha strip drags.
fn horizontal_fraction<S>(r: SpaceRect<S>, pos: SpacePoint<S>) -> f32 {
    let w = r.size.width.max(f32::EPSILON);
    ((pos.x - r.origin.x) / w).clamp(0.0, 1.0)
}
