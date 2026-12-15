//! [`RangeSlider`] — a two-handle min/max range selector over one combined
//! `Signal<(f32, f32)>` holding the low and high values.
//!
//! Shared styling targets both thumbs: background, border, shadow and outline.
//! Padding changes the content reservation. Circular primary surfaces reject
//! corner-radius declarations, and ranges reject persistent selected styling.
//! Stock pointer slots add a Primary-ground wash; focus uses the shared outline.
//! Explicit primary-part fields override the shared property/state defaults.
//! Hover, active and focus slots affect only the engaged handle; the public
//! handle accessors expose that transient identity.
//!
//! `RangeSlider` is a self-managing catalog leaf beside the existing
//! single-value [`Slider`](crate::Slider): one slider track carrying TWO
//! thumbs (a lower + an upper), a BETWEEN-fill (the accent track fill spans
//! `[frac(lo)..frac(hi)]`, NOT left-anchored at the track start as the
//! single-value `Slider` paints it), a per-thumb nearest hit-test, and a
//! `min_distance` cross-clamp so the two thumbs can never cross.
//!
//! # State model (state lives in signals)
//!
//! The low/high pair is held in a **caller-owned** [`SignalBinding<(f32, f32)>`]
//! handle (`.0` = lower, `.1` = upper), **not** an `(f32, f32)`/`Cell`
//! widget field — all three trait methods take `&self` and the widget never
//! mutates its own position field (state lives in signals, not widget fields).
//! [`RangeSlider::new`] stores that handle; the rendered thumb positions are
//! a **pure function** of `value.get()` mapped onto the current
//! [`range`](RangeSlider::range) (default `0.0..=1.0` until `.range(min,
//! max)` sets it).
//!
//! A drag does NOT mutate the widget; it reads the CURRENT combined
//! `(lo, hi)`, swaps ONLY the dragged half, cross-clamps it against the
//! other half by `min_distance`, recomposes the WHOLE tuple (preserving the
//! un-dragged half byte-for-byte), and writes the bound `Signal<(f32, f32)>`
//! via [`RangeSlider`]'s `self.value.set_if_changed(...)`. The write marks the
//! subscribing subtree paint-dirty through the existing bidirectional
//! subscription index — the same `Signal write → repaint` seam the
//! single-value `Slider` rides; there is no `Cell<T>` + repaint bandage.
//! The bound Signal receives the recomposed `(f32, f32)` tuple; that write IS
//! the change notification.
//!
//! ## Why ONE combined `SignalBinding<(f32, f32)>`, not two `Signal<f32>`
//!
//! A single tuple signal is the source of truth. It makes the half-tuple
//! write-back **atomic** and the cross-clamp trivially observable via one
//! `value.peek()`: the distinguishing dual-thumb invariant — a lower-thumb
//! drag preserves the upper half byte-for-byte — is only meaningful with a
//! combined tuple (two separate signals would make "preserve the other
//! half" a non-event).
//!
//! # Geometry
//! Numeric-domain operations and prepared linear-track geometry are shared
//! with Slider. RangeSlider retains two-thumb selection and crossing policy.
//!
//! # Accessibility — reuses the existing `AxRole::Slider`
//!
//! `RangeSlider` publishes ONE [`openapp_a11y::AxRole::Slider`]
//! `AccessibilityNode` (which already exists — `openapp-a11y/src/lib.rs:106`,
//! "Slider control over a numeric range" — and already maps to
//! `accesskit::Role::Slider`) whose value string carries BOTH halves (e.g.
//! `"20 – 80"`). **NO new `AxRole` variant + NO `openapp-a11y` edit** —
//! consistent with the single-value `Slider`'s own single-node a11y publish.
//! Each thumb's value is carried in the value string.
//!
//! # Self-managing leaf — NOT a reactive node (react-gap P0)
//!
//! `RangeSlider` reads its `value` Signal directly in its own `paint`/
//! `layout` and writes it in `handle` — the `Slider`/`SegmentedControl`
//! idiom. It mounts via the self-managing prod path (`Runtime::new` /
//! `arena.insert_dyn` / `set_root` / `layout` / `paint`) — NO `finalize()`,
//! NO `dynamic()`/`show` reactive node, NO arena child registration (it is a
//! leaf).
//!
//! ```ignore
//! use openapp_widgets::{range_slider, RangeSlider};
//! use openapp_signals::Signal;
//!
//! let bounds = Signal::new((20.0, 80.0));
//! range_slider(bounds)
//!     .range(0.0, 100.0)
//!     .step(5.0)
//!     .min_distance(10.0);
//! ```

use openapp_signals::SignalBinding;
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Insets, Size};

use openapp_platform::Key;

// Phase 6.3 (p63-08) — RangeSlider's low/high pair lives in a caller-owned
// `Signal<(f32, f32)>` per ARCH §3.2 (state in signals, not widget fields).
use openapp_signals::Signal;

use openapp_widget::{
    EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, SurfaceStyle, UiEvent, Widget,
};

/// One end of a range control. Pointer, keyboard and hover selectors report
/// this identity so an application can observe which value handle is engaged.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RangeHandle {
    /// The lower thumb (writes `.0`).
    Lower,
    /// The upper thumb (writes `.1`).
    Upper,
}

/// The track's thickness (the short axis), in logical pixels. Pure geometry
/// — no inlined color. Matches the single-value `Slider`'s `TRACK_THICKNESS`.
const TRACK_THICKNESS: f32 = 4.0;

/// The thumb's diameter, in logical pixels. Matches `Slider`'s
/// `THUMB_DIAMETER`.
const THUMB_DIAMETER: f32 = 16.0;

/// Padding around the track so a thumb does not clip the widget edge, in
/// logical pixels. Equal to half the thumb so a thumb at `min`/`max` stays
/// fully inside the bounds. Matches `Slider`'s `TRACK_PAD`.
const TRACK_PAD: f32 = THUMB_DIAMETER * 0.5;

/// Default intrinsic track length (the main axis), in logical pixels: the
/// length when the parent gives none, clamped to a narrower available extent
/// (in the connected tree too — see `measure_context`); a
/// stretching parent fills the track. Matches `Slider`'s `DEFAULT_TRACK_LEN`.
const DEFAULT_TRACK_LEN: f32 = 160.0;

/// The track's intrinsic size: the `DEFAULT_TRACK_LEN` default CLAMPED to the
/// proposed width (`None` ⇒ the default) × the thumb box — the one formula
/// `Renderable::layout` and `measure_context` share.
fn range_slider_intrinsic(width_proposed: Option<f32>) -> Size {
    Size {
        width: width_proposed.map_or(DEFAULT_TRACK_LEN, |w| w.min(DEFAULT_TRACK_LEN)),
        height: THUMB_DIAMETER,
    }
}

/// The fraction of the domain one Arrow keypress advances the focused thumb
/// when no explicit `.step()` is set (a default "minor step"). Matches
/// `Slider`'s `DEFAULT_KEYBOARD_STEP_FRAC` (slider.rs:229).
const DEFAULT_KEYBOARD_STEP_FRAC: f32 = 0.01;

/// A two-handle min/max range selector driven by
/// drag.
///
/// The low/high pair is signal-backed (caller-owned [`SignalBinding<(f32, f32)>`],
/// bound via [`Self::new`]); the widget holds the
/// signal handle, not an `(f32, f32)` field, and all trait methods take
/// `&self`. See the module docs for the state model, the `range`/`step`/
/// `min_distance` quantization, the per-thumb drag interaction, the
/// between-fill paint, and the `AxRole::Slider` a11y publish.
///
/// Construct via [`RangeSlider::new`] or the [`range_slider`] free fn:
///
/// ```ignore
/// use openapp_widgets::RangeSlider;
/// use openapp_signals::Signal;
///
/// let v = Signal::new((20.0, 80.0));
/// let rs = RangeSlider::new(v).range(0.0, 100.0).step(5.0).min_distance(10.0);
/// ```
pub struct RangeSlider {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    slots: openapp_style::StyleSlots<openapp_style::StyleProps>,
    sizing: openapp_widget::LayoutStyle,
    /// focus-outline — the retained outline reach (armed + last painted
    /// ring) `paint_overflow` reads, so partial repaint draws AND erases it.
    effects: [openapp_widget::SurfacePaintState; 2],
    /// The combined low/high source of truth. State
    /// lives in a caller-owned `Signal<(f32, f32)>`, NOT an `(f32, f32)`
    /// widget field. `paint()` reads it (both thumb positions) and `handle()`
    /// writes the dragged half back into the recomposed tuple, so any other
    /// reader of the same signal observes each change.
    value: SignalBinding<(f32, f32)>,

    /// Inclusive value domain `[min, max]` (`.range(min, max)`). Default
    /// `0.0..=1.0` until `.range()` overrides it. Every drag write is clamped
    /// into this domain.
    min: f32,
    /// See [`Self::min`]. Default `1.0`.
    max: f32,

    /// Quantization step (`.step(step)`). Drag deltas snap to multiples of
    /// `step` measured from `min`. A non-positive value (the `0.0` default —
    /// no `.step()` call) means the drag value is continuous.
    step: f32,

    /// The minimum low↔high separation (`.min_distance(d)`). The dragged
    /// thumb is cross-clamped against the other so the two thumbs can never
    /// cross within this gap: the lower thumb pins at `hi - min_distance`, the
    /// upper at `lo + min_distance`. Default `0.0` (the thumbs may touch).
    min_distance: f32,

    // ── Per-paint scratch — interior-mutable so the `&self` `paint`/
    //    `handle` bodies can read/write it (ARCH §3.2). ──
    /// Read-only access to the runtime-owned committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,
    prepared_track: Rc<openapp_widget::PreparedGeometry<crate::control_geometry::LinearTrack>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,

    /// Which thumb a pointer drag currently owns. Set on a `MouseDown` inside
    /// the track to the thumb whose painted center is nearer the cursor;
    /// cleared on `MouseUp`. While `Some(_)`, `MouseMove` re-maps the cursor
    /// and writes that half through the shared adjustment gesture.
    drag: crate::adjustment_gesture::AdjustmentGesture<RangeHandle, (f32, f32)>,
    hovered_thumb: Signal<Option<RangeHandle>>,

    /// Which thumb the KEYBOARD arrow/Home/End keys drive (rs-01). The
    /// RangeSlider is `is_focusable()`, so the runtime tab-focuses it and
    /// delivers `KeyDown` to `handle`; without a per-thumb selector neither
    /// thumb could be stepped. `ArrowUp` selects the Upper thumb, `ArrowDown`
    /// the Lower; a `MouseDown` also syncs this to the just-grabbed thumb so
    /// the keyboard follows the most recent pointer interaction. Defaults to
    /// `Lower`. `Cell<RangeHandle>` (interior-mutable; `handle` is `&self`).
    focused_thumb: Cell<RangeHandle>,

    /// **The disabled-state channel.** `impl Into<MaybeSignal<bool>>`
    /// builder mirroring `Slider::disabled` (`slider.rs`). Default
    /// `MaybeSignal::value(false)`. Three consumers, exactly as `Slider`:
    /// (paint) the runtime produces the arena DISABLED bit from it
    /// so the disabled dim reaches the accent; (handle) a
    /// top-of-`handle` gate ignores every pointer drag / keyboard step; (a11y)
    /// `AxState.disabled` carries the flag so AT announces "unavailable".
    is_disabled: MaybeSignal<bool>,

    /// An explicit format locale (`.locale(..)`, static), else the
    /// app's format locale, live — the spoken value.
    locale: Option<crate::Locale>,
    /// **progress-parts — the three SURFACE parts**, Slider's names and kinds:
    /// the unfilled `track`, the `track_fill` between the thumbs, and the
    /// `thumb` (both thumbs share one part). Unset = the default look.
    track: SurfaceStyle,
    track_fill: SurfaceStyle,
    thumb: SurfaceStyle,
}

impl RangeSlider {
    fn track_geometry(&self) -> crate::control_geometry::LinearTrack {
        self.prepared_track
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
    }

    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }

    /// The handle currently under the pointer, if the pointer is in the control.
    pub fn hovered_handle(&self) -> Option<RangeHandle> {
        self.hovered_thumb.get()
    }
    /// The handle currently owned by a pointer drag, if a drag is active.
    pub fn active_handle(&self) -> Option<RangeHandle> {
        self.drag.target()
    }
    /// The handle keyboard input addresses when this control has focus.
    pub fn focused_handle(&self) -> RangeHandle {
        self.focused_thumb.get()
    }
    fn handle_states(
        &self,
        read: crate::pseudo_state_paint::PseudoStateRead,
        handle: RangeHandle,
    ) -> openapp_style::PseudoStates {
        let hovered = self.hovered_thumb.get();
        let states = crate::range_style::states(read);
        let focused = self.focused_thumb.get() == handle;
        states
            .with_hover(states.hover() && hovered == Some(handle))
            .with_active(states.active() && self.drag.target() == Some(handle))
            .with_pressed(states.pressed() && focused)
            .with_focus(states.focus() && focused)
            .with_focus_visible(states.focus_visible() && focused)
    }

    /// Construct a `RangeSlider` bound to the caller-owned `value` signal.
    ///
    /// The supplied signal IS the source of truth: `paint()` reads it (both
    /// thumb positions) and `handle()` writes the recomposed tuple back to
    /// it. The default domain is `0.0..=1.0`; set it via [`Self::range`]. The
    /// default `min_distance` is `0.0` (the thumbs may touch).
    pub fn new(value: impl Into<SignalBinding<(f32, f32)>>) -> Self {
        let value: SignalBinding<(f32, f32)> = value.into();
        Self {
            ax: openapp_widget::AxDecl::default(),
            slots: Default::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            effects: Default::default(),
            value,
            min: 0.0,
            max: 1.0,
            step: 0.0,
            min_distance: 0.0,
            geometry_bounds: Default::default(),
            prepared_track: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            drag: Default::default(),
            hovered_thumb: Signal::new(None),
            focused_thumb: Cell::new(RangeHandle::Lower),
            // GAPS G14 — no AT-name override by default (announces the range).
            // A3-05 — enabled by default.
            is_disabled: MaybeSignal::value(false),
            locale: None,
            track: SurfaceStyle::new(),
            track_fill: SurfaceStyle::new(),
            thumb: SurfaceStyle::new(),
        }
    }

    /// **Style the unfilled TRACK** (the full rail). A [`SurfaceStyle`] part,
    /// like [`crate::Dial::track_style`] (the single-value
    /// [`crate::Slider::track_style`] takes a `FillStyle` instead):
    /// `background` recolors it (a bound `Signal<Paint>` repaints),
    /// `corner_radius` replaces the half-thickness rounding, `border` /
    /// `shadow` add chrome. An unset part keeps today's look.
    pub fn track_style(mut self, style: SurfaceStyle) -> Self {
        self.track = style;
        self
    }

    /// **progress-parts — style the filled span between the two thumbs.** A
    /// [`SurfaceStyle`] part; see [`Self::track_style`].
    pub fn track_fill_style(mut self, style: SurfaceStyle) -> Self {
        self.track_fill = style;
        self
    }

    /// **progress-parts — style the thumbs** (both share this part: they are
    /// the same control in two positions). A [`SurfaceStyle`] part:
    /// `background` recolors the knobs, `shadow` / `border` add chrome; a knob
    /// is round, so `corner_radius` does not apply.
    pub fn thumb_style(mut self, style: SurfaceStyle) -> Self {
        self.thumb = style;
        self
    }

    /// **Set the disabled state** (`impl Into<MaybeSignal<bool>>`,
    /// static or reactive), mirroring `Slider::disabled` (`slider.rs`). A
    /// disabled range slider paints dimmed (the runtime composites it at the theme's `disabled_opacity`), ignores pointer drag +
    /// keyboard adjustment (and the AT-adjust gesture), and publishes
    /// `AxState.disabled` so screen readers announce it "unavailable".
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Set the inclusive value domain `[min, max]`. Every drag write is
    /// clamped into this domain. If `min > max` the two are swapped so the
    /// domain is always well-ordered. Mirrors `Slider::range`.
    ///
    /// **Finiteness-SSOT (rs-03).** A non-finite bound (`NaN`/`±Inf`) would
    /// poison `fraction_of`'s `span = max - min` and paint NaN thumb-center /
    /// between-fill coordinates into the painter. Mirroring the finiteness
    /// hardening in openapp-style/openapp-layout, when EITHER bound is
    /// non-finite the call falls back to the default `0.0..=1.0` domain so no
    /// non-finite value can ever reach the geometry.
    pub fn range(self, min: f32, max: f32) -> Self {
        let (lo, hi) = crate::numeric_domain::ordered_range(min, max);
        Self {
            min: lo,
            max: hi,
            ..self
        }
    }

    /// Pin an EXPLICIT, STATIC locale for the spoken value (
    /// NumberField's rule): it wins over the format locale and does not track
    /// it. Without it the range slider follows the app's format locale live.
    pub fn locale(mut self, locale: crate::Locale) -> Self {
        self.locale = Some(locale);
        self
    }

    /// Set the quantization step. Drag deltas snap to multiples of `step`
    /// measured from `min`. A non-positive `step` leaves the drag value
    /// continuous. Mirrors `Slider::step`.
    pub fn step(self, step: f32) -> Self {
        Self { step, ..self }
    }

    /// Set the minimum low↔high separation — the cross-clamp gap so the two
    /// thumbs can never cross. The dragged lower thumb pins at
    /// `hi - min_distance`, the dragged upper thumb at `lo + min_distance`. A
    /// negative value is treated as `0.0`.
    pub fn min_distance(self, min_distance: f32) -> Self {
        Self {
            min_distance: min_distance.max(0.0),
            ..self
        }
    }

    /// Resolve a raw value through the shared finite-domain quantization policy.
    fn clamp_quantize(&self, raw: f32) -> f32 {
        crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step).quantize(raw)
    }

    /// Order + clamp an observed `(a, b)` tuple into a well-formed
    /// `(lo, hi)` with `lo <= hi` and both inside `[min, max]`.
    ///
    /// **rs-04.** The caller owns the bound `Signal<(f32, f32)>`, so it may
    /// seed an INVERTED (`low > high`) or OUT-OF-DOMAIN tuple. The widget's own
    /// `low<=high` visual invariant (the between-fill, the nearest-thumb
    /// hit-test, the cross-clamp pins) all assume a well-formed tuple, so every
    /// read site normalizes through this single helper: order the pair
    /// (`a.min(b)` / `a.max(b)`) and clamp each into the domain. `range()`
    /// already orders the DOMAIN side; this restores the same guarantee on the
    /// VALUE side. (A NaN component flows through unchanged here — but
    /// `range()` finitizes the domain, so the clamp bounds are always finite.)
    fn ordered_clamped(&self, a: f32, b: f32) -> (f32, f32) {
        // Finitize a NaN component to the domain low so an all-NaN value tuple
        // from the caller's bound signal can never produce NaN paint geometry
        // (a ONE-NaN tuple already recovers via f32::min, and ±Inf clamp
        // correctly — only the all-NaN case slips through). The finiteness-SSOT
        // pattern; `self.min`/`self.max` are already finitized by `range()`.
        let a = if a.is_nan() { self.min } else { a };
        let b = if b.is_nan() { self.min } else { b };
        let lo = a.min(b).clamp(self.min, self.max);
        let hi = a.max(b).clamp(self.min, self.max);
        (lo, hi)
    }

    /// Resolve the painted fraction through the shared finite-domain policy.
    fn fraction_of(&self, value: f32) -> f32 {
        crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step).fraction(value)
    }

    // `handle` converts once through `GeometryBounds::to_local`, and every
    // helper below takes the LOCAL position.

    /// The LOCAL x of a thumb's painted center for the given fraction
    /// along the cached track. Used by the per-thumb nearest hit-test.
    fn thumb_center_x(&self, frac: f32) -> f32 {
        let geometry = self.track_geometry();
        geometry.position(openapp_geo::Orientation::Horizontal, frac)
    }

    /// Pick the thumb whose painted center is nearer the cursor x. A press
    /// near the lower thumb drags the lower half; near the upper, the upper.
    /// Ties (equal distance, e.g. the two thumbs coincident) resolve to the
    /// thumb that still has room to move toward the cursor, so a coincident
    /// pair at `min`/`max` is never stuck.
    fn nearest_thumb(&self, pos: SpacePoint<Local>) -> RangeHandle {
        // `pos` is LOCAL (converted once in `handle`).
        let (a, b) = self.value.peek();
        // rs-04: normalize a possibly-inverted/out-of-domain seed so the
        // nearest-thumb geometry matches what `paint` renders.
        let (lo, hi) = self.ordered_clamped(a, b);
        let lo_x = self.thumb_center_x(self.fraction_of(lo));
        let hi_x = self.thumb_center_x(self.fraction_of(hi));
        let d_lo = (pos.x - lo_x).abs();
        let d_hi = (pos.x - hi_x).abs();
        if d_lo < d_hi {
            RangeHandle::Lower
        } else if d_hi < d_lo {
            RangeHandle::Upper
        } else {
            // Tie-break: drag whichever thumb the cursor is "past" so a
            // coincident pair can still be split apart.
            if self.track_geometry().direction.delta(pos.x - lo_x) <= 0.0 {
                RangeHandle::Lower
            } else {
                RangeHandle::Upper
            }
        }
    }

    /// Map a LOCAL pointer position to a clamped+quantized raw value
    /// using the cached track geometry. Shared by the `MouseDown` press and
    /// the `MouseMove` drag arms.
    fn raw_value_at(&self, pos: SpacePoint<Local>) -> f32 {
        let geometry = self.track_geometry();
        let frac = geometry.fraction(openapp_geo::Orientation::Horizontal, pos);
        let raw =
            crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step).value_at(frac);
        self.clamp_quantize(raw)
    }

    /// Drive `thumb` to the value under `pos`: read the CURRENT combined
    /// `(lo, hi)`, map cursor → raw → clamp+quantize, CROSS-CLAMP the dragged
    /// half against the other by `min_distance`, recompose the WHOLE tuple
    /// PRESERVING the un-dragged half, and write it back via
    /// `self.value.set_if_changed(...)`.
    ///
    /// **Load-bearing.** Reverting the `self.value.set_if_changed((lo, hi))` write
    /// below drives the drag behavioral tests RED (the bound signal stays at
    /// its seed). Reverting the `min_distance` cross-clamp lets the dragged
    /// thumb cross the other (the clamp assert fires). Reverting the
    /// current-tuple read (so a half-edit clobbers the other component)
    /// drives the half-preservation assert RED.
    fn drag_to(&self, thumb: RangeHandle, pos: SpacePoint<Local>) {
        self.write_thumb_raw(thumb, self.raw_value_at(pos));
    }

    /// The single write path BOTH the pointer drag (`drag_to`) and the
    /// keyboard arm (`step_focused_thumb_by` / `jump_focused_thumb_to`) route
    /// through. `raw` is the desired NEW value of `thumb` (already mapped from
    /// the cursor for a drag, or stepped/jumped for a key) BEFORE the
    /// cross-clamp; it is clamp+quantized here. Reads the CURRENT combined
    /// `(lo, hi)`, cross-clamps the dragged half against the other by
    /// `min_distance`, recomposes the WHOLE tuple PRESERVING the un-dragged
    /// half, and writes it back via `self.value.set_if_changed(...)`.
    ///
    /// **Load-bearing.** Reverting the `self.value.set_if_changed((lo, hi))` write
    /// below drives the drag + keyboard behavioral tests RED (the bound signal
    /// stays at its seed). Reverting the `min_distance` cross-clamp lets the
    /// dragged thumb cross the other (the clamp assert fires). Reverting the
    /// current-tuple read (so a half-edit clobbers the other component) drives
    /// the half-preservation assert RED.
    fn write_thumb_raw(&self, thumb: RangeHandle, raw: f32) {
        // Read the CURRENT combined tuple — the un-dragged half is preserved
        // byte-for-byte. `peek` (non-subscribing): paint already registers the
        // repaint edge via `value.get()`; the write path must not register a
        // spurious subscription.
        let (raw_lo, raw_hi) = self.value.peek();
        // rs-04: order + clamp the observed tuple before it feeds the
        // cross-clamp pins, so a stale out-of-domain / inverted other half
        // cannot poison the dragged half and the recomposed tuple converges
        // into a well-formed `[min, max]`-bounded, lo<=hi state. `clamp` is
        // identity on an already-valid half, so the byte-preservation contract
        // (witnessed by the GREEN drags that seed valid tuples) is unaffected.
        let (cur_lo, cur_hi) = self.ordered_clamped(raw_lo, raw_hi);
        let domain = crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step);
        let (lo, hi) = match thumb {
            RangeHandle::Lower => {
                // The lower thumb pins at `hi - min_distance` so it never
                // crosses the upper.
                let new_lo = domain.quantize_between(raw, self.min, cur_hi - self.min_distance);
                (new_lo, cur_hi)
            }
            RangeHandle::Upper => {
                // The upper thumb pins at `lo + min_distance` so it never
                // crosses the lower.
                let new_hi = domain.quantize_between(raw, cur_lo + self.min_distance, self.max);
                (cur_lo, new_hi)
            }
        };
        // No-op skip so observers only see a real change. Compared
        // against the RAW current tuple — a drag that normalizes a degenerate
        // seed (raw != ordered_clamped) is a REAL change and must write.
        if (raw_lo, raw_hi) == (lo, hi) {
            return;
        }
        self.drag.write(&self.value, (lo, hi));
    }

    /// The per-keypress increment for the focused thumb (rs-01). Uses `.step`
    /// when set, else a default minor step (`DEFAULT_KEYBOARD_STEP_FRAC` of the
    /// domain). Mirrors `Slider::step_by`'s effective step.
    fn effective_key_step(&self) -> f32 {
        crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step)
            .key_step(DEFAULT_KEYBOARD_STEP_FRAC)
    }

    /// Step the FOCUSED thumb by `delta_steps` quantization steps (the
    /// keyboard Arrow-Left/Right arm, rs-01). Reads the CURRENT (ordered,
    /// in-domain) value of the focused thumb, advances it by
    /// `delta_steps * effective_key_step`, and routes it through the SAME
    /// `write_thumb_raw` cross-clamp+recompose+write path the drag uses — so
    /// the `lo <= hi` and `min_distance` invariants hold for keyboard edits
    /// too. `delta_steps` is `+1` (increase) / `-1` (decrease).
    fn step_focused_thumb_by(&self, delta_steps: i32) {
        let thumb = self.focused_thumb.get();
        let (a, b) = self.value.peek();
        let (lo, hi) = self.ordered_clamped(a, b);
        let current = match thumb {
            RangeHandle::Lower => lo,
            RangeHandle::Upper => hi,
        };
        let raw = current + (delta_steps as f32) * self.effective_key_step();
        self.write_thumb_raw(thumb, raw);
    }

    /// Jump the FOCUSED thumb to an absolute value (Home → `min`, End →
    /// `max`), routed through the shared cross-clamp+write path (rs-01). The
    /// cross-clamp keeps the focused thumb on its side of `min_distance`, so
    /// `Home` on the upper thumb pins at `lo + min_distance`, not below it.
    fn jump_focused_thumb_to(&self, raw: f32) {
        self.write_thumb_raw(self.focused_thumb.get(), raw);
    }

    /// Step the LOW thumb by `delta_steps` quantization steps — the INBOUND
    /// AT-adjust arm (`Widget::set_accessibility_value_action`). Distinct from
    /// [`Self::step_focused_thumb_by`]: the AT path has no notion of which thumb
    /// the keyboard last focused, and the published single-thumb `AxNumeric`
    /// value is the LOW bound (`accessibility()`), so an AT-adjust gesture
    /// always drives the LOW thumb — and does NOT hijack `focused_thumb` (the
    /// keyboard follows the pointer, not a screen-reader adjust). Reads the
    /// CURRENT (ordered, in-domain) low value, advances it, and routes through
    /// the SAME [`Self::write_thumb_raw`] cross-clamp+recompose+write path, so
    /// the `lo <= hi` and `min_distance` invariants hold. `delta_steps` is `+1`
    /// (Increment) / `-1` (Decrement).
    fn step_low_thumb_by(&self, delta_steps: i32) {
        let (a, b) = self.value.peek();
        let (lo, _hi) = self.ordered_clamped(a, b);
        let raw = lo + (delta_steps as f32) * self.effective_key_step();
        self.write_thumb_raw(RangeHandle::Lower, raw);
    }

    /// Test-only: the cached bounds from the most recent paint pass. Lets the
    /// drag behavioral test compute an in-track click point without standing
    /// up the full layout pipeline twice. Mirrors `Slider::cached_bounds_for_test`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn cached_bounds_for_test(&self) -> SpaceRect<Committed> {
        self.geometry_bounds.peek().unwrap_or_default()
    }

    /// Test-only: drive a per-thumb drag-to-position through the SAME
    /// production `drag_to` path the `MouseDown`/`MouseMove` arms use (reads
    /// the current tuple, swaps the dragged half, cross-clamps by
    /// `min_distance`, recomposes, writes the signal).
    /// `lower` selects the lower thumb (else the upper). Mirrors
    /// `Slider::drag_to_for_test`. The caller must paint first so the cached
    /// bounds are populated.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn drag_thumb_to_for_test(&self, lower: bool, pos: SpacePoint<Local>) {
        let thumb = if lower {
            RangeHandle::Lower
        } else {
            RangeHandle::Upper
        };
        self.drag_to(thumb, pos);
    }

    /// Test-only: select which thumb the keyboard arrow/Home/End keys drive
    /// (rs-01), the same selection the `ArrowUp`/`ArrowDown` keys set live.
    /// `lower` selects the lower thumb (else the upper).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn focus_thumb_for_test(&self, lower: bool) {
        self.focused_thumb.set(if lower {
            RangeHandle::Lower
        } else {
            RangeHandle::Upper
        });
    }

    /// Test-only: step the FOCUSED thumb through the production
    /// `step_focused_thumb_by` keyboard path (rs-01). `delta_steps` is `+1`
    /// (increase) / `-1` (decrease). Mirrors `Slider::step_by_for_test`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn key_step_for_test(&self, delta_steps: i32) {
        self.step_focused_thumb_by(delta_steps);
    }

    /// Test-only: resolve `raw` through the private `clamp_quantize` SSOT
    /// directly, so the internal totality of that helper (finite output for
    /// EVERY step, including a non-finite `+Inf`/`NaN` step) can be pinned
    /// without relying on the downstream `min_distance` cross-clamp — whose
    /// `f32::min`/`f32::max` pins silently absorb a `NaN` and thereby MASK a
    /// non-total `clamp_quantize` from every public drag/keyboard path.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn clamp_quantize_for_test(&self, raw: f32) -> f32 {
        self.clamp_quantize(raw)
    }
}

impl Renderable for RangeSlider {
    fn paint(&self, ctx: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {
        let read = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let fallback = openapp_style::defaults::range_slider_slots(ctx.app_theme());
        let (raw_lo, raw_hi) = self.value.get();
        let (lo, hi) = self.ordered_clamped(raw_lo, raw_hi);
        let (frac_lo, frac_hi) = (self.fraction_of(lo), self.fraction_of(hi));
        let geometry = self.track_geometry();
        if geometry.radius <= 0.0 {
            return;
        }
        let thickness = TRACK_THICKNESS.min(geometry.radius * 2.0);
        let axis = openapp_geo::Orientation::Horizontal;
        let track = self.track.resolve_background(
            openapp_style::defaults::neutral_fill(ctx.app_theme()),
            ctx.app_theme(),
        );
        let fill = self
            .track_fill
            .resolve_background(ctx.app_theme().primary, ctx.app_theme());
        let rail = crate::prepared_paint::visual_rect(
            ctx,
            &self.geometry_bounds,
            self.prepared_track.is_reactive(),
            geometry.interval(axis, 0.0, 1.0, thickness),
        );
        let filled = crate::prepared_paint::visual_rect(
            ctx,
            &self.geometry_bounds,
            self.prepared_track.is_reactive(),
            geometry.interval(axis, frac_lo, frac_hi, thickness),
        );
        self.track.paint_box(ctx, rail, &track, thickness * 0.5);
        self.track_fill
            .paint_box(ctx, filled, &fill, thickness * 0.5);
        for (index, handle, fraction) in [
            (0, RangeHandle::Lower, frac_lo),
            (1, RangeHandle::Upper, frac_hi),
        ] {
            let style = crate::range_style::resolve(
                &ctx.theme,
                &self.slots,
                &fallback,
                self.handle_states(read, handle),
            );
            let center = crate::prepared_paint::point(
                ctx,
                &self.geometry_bounds,
                self.prepared_track.is_reactive(),
                geometry.point(axis, fraction),
            );
            let rect = crate::range_style::disc(center, geometry.radius);
            // A thumb has no node of its own: its hover / active rung is an
            // INLINE layer (card `w3-03`); the disabled dim is the node's, the
            // runtime's one layer (`Widget::state_opacity` below).
            let opacity = if read.disabled() {
                1.0
            } else {
                crate::pseudo_state_paint::state_opacity_of(
                    &self.slots,
                    &fallback,
                    self.handle_states(read, handle),
                )
                .unwrap_or(1.0)
            };
            crate::pseudo_state_paint::with_inline_opacity_layer(ctx, opacity, |ctx| {
                self.effects[index].paint_styled_surface(
                    ctx,
                    rect,
                    geometry.radius,
                    &crate::range_style::surface(&style, &self.thumb, ctx.app_theme()),
                );
                self.effects[index].paint_outline(
                    ctx,
                    rect,
                    geometry.radius,
                    style.outline(ctx.app_theme()),
                    openapp_style::armed_outline_reach(&self.slots, &fallback),
                );
            });
        }
    }
}

impl openapp_widget::Sizable for RangeSlider {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl RangeSlider {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for RangeSlider {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl RangeSlider {
    fn apply_ax_value(&self, action: openapp_a11y::AxValueAction) {
        // A3-05 — a disabled range slider ignores the AT-adjust gesture too
        // (mirroring the `handle` gate + `Slider::set_accessibility_value_action`).
        if self.is_disabled.get() {
            return;
        }
        match action {
            openapp_a11y::AxValueAction::Increment => self.step_low_thumb_by(1),
            openapp_a11y::AxValueAction::Decrement => self.step_low_thumb_by(-1),
            openapp_a11y::AxValueAction::SetValue(v) => {
                self.write_thumb_raw(RangeHandle::Lower, v as f32)
            }
        }
    }
}

impl Widget for RangeSlider {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target != openapp_widget::AxActionTarget::Node
            || self
                .accessibility()
                .is_none_or(|node| node.state.numeric.is_none())
        {
            return openapp_widget::AxActionTable::default();
        }
        openapp_widget::AxActionTable::default().values(|action, _ctx| self.apply_ax_value(action))
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }
    // Card `w3-03`: the runtime composites the node at its state rung — the
    // disabled dim included — answered from the SAME slots and pack the paint
    // resolves.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        // The node's rung is the RESTING one (the paint's track reading): a
        // thumb's own hover / active rung is its inline layer.
        let mut states = crate::pseudo_state_paint::selected_states(state, false);
        states = states.with_hover(false);
        states = states.with_focus(false);
        states = states.with_focus_visible(false);
        states = states.with_active(false);
        states = states.with_pressed(false);
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::range_slider_slots(theme),
            states,
        )
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if ctx.detached_frame().is_some() {
            self.prepared_track.set_detached(
                crate::control_geometry::LinearTrack::horizontal_in_direction(
                    crate::range_style::padding(ctx.theme, &self.slots).content_rect(SpaceRect::<
                        Local,
                    > {
                        origin: SpacePoint::ZERO,
                        size: bounds.size,
                    }),
                    0.0,
                    2.0 * TRACK_PAD,
                    ctx.direction,
                ),
            );
        }
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let slots = self.slots.clone();
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = Rc::clone(&self.geometry_evaluations);
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.prepared_track, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a, b| a == b,
                        move || {
                            #[cfg(any(test, feature = "__test-support"))]
                            evaluations.set(evaluations.get() + 1);
                            let committed = bounds.get()?;
                            let style = inputs.style()?;
                            let bounds = crate::range_style::padding(&style, &slots).content_rect(
                                SpaceRect::<Local>::new(
                                    0.0,
                                    0.0,
                                    committed.size.width,
                                    committed.size.height,
                                ),
                            );
                            Some(crate::control_geometry::LinearTrack::horizontal(
                                bounds,
                                0.0,
                                2.0 * TRACK_PAD,
                                &inputs,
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

    /// A cancelled held press releases the grabbed thumb without a
    /// value write.
    fn cancel_pointer_gesture(&self) {
        self.drag.cancel();
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // A3-05 — a disabled range slider never adjusts. A single early-return
        // at the TOP covers MouseDown, the drag MouseMove, MouseUp, AND every
        // KeyDown arm, so a disabled control ignores both pointer drag and
        // keyboard adjustment. Mirrors `Slider::handle`. AP#18: reverting this
        // gate lets a `.disabled(true)` range slider's ArrowRight move the bound
        // signal → re-REDs the disabled witness.
        if self.is_disabled.get() {
            self.drag.cancel();
            return EventResult::Ignored;
        }
        if let Some(result) = self.drag.pointer(
            ctx,
            event,
            &self.value,
            |pos| self.geometry_bounds.to_local(pos),
            |pos| {
                if self.track_geometry().radius <= 0.0
                    || !self
                        .geometry_bounds
                        .local_peek()
                        .unwrap_or_default()
                        .contains(pos)
                {
                    return None;
                }
                let thumb = self.nearest_thumb(pos);
                self.hovered_thumb.set_if_changed(Some(thumb));
                self.focused_thumb.set(thumb);
                Some(thumb)
            },
            |thumb, pos| self.drag_to(thumb, pos),
        ) {
            if result == EventResult::Handled {
                return result;
            }
        }
        match event {
            UiEvent::MouseMove { pos, .. } => {
                let pos = self.geometry_bounds.to_local(*pos);
                let hovered = self
                    .geometry_bounds
                    .local_peek()
                    .filter(|b| b.contains(pos))
                    .map(|_| self.nearest_thumb(pos));
                self.hovered_thumb.set_if_changed(hovered);
                EventResult::Ignored
            }
            UiEvent::MouseLeave => {
                self.hovered_thumb.set_if_changed(None);
                EventResult::Ignored
            }
            // Keyboard adjustment on the focused RangeSlider (rs-01). The
            // control is `is_focusable()`, so the runtime tab-focuses it and
            // delivers `KeyDown` here. `ArrowUp`/`ArrowDown` SELECT which thumb
            // the arrows drive (Up → upper, Down → lower); `ArrowRight`/
            // `ArrowLeft` STEP the focused thumb by `effective_key_step`;
            // `Home`/`End` jump it to the domain extreme. Every write routes
            // through the SAME cross-clamp+recompose+`value.set` path the drag
            // uses, so the `lo <= hi` / `min_distance` invariants hold.
            UiEvent::KeyDown { key, repeat, .. } if !*repeat => {
                match ctx.direction().horizontal_key(key) {
                    Key::ArrowUp => {
                        self.focused_thumb.set(RangeHandle::Upper);
                        EventResult::Handled
                    }
                    Key::ArrowDown => {
                        self.focused_thumb.set(RangeHandle::Lower);
                        EventResult::Handled
                    }
                    Key::ArrowRight => {
                        self.step_focused_thumb_by(1);
                        EventResult::Handled
                    }
                    Key::ArrowLeft => {
                        self.step_focused_thumb_by(-1);
                        EventResult::Handled
                    }
                    Key::Home => {
                        self.jump_focused_thumb_to(self.min);
                        EventResult::Handled
                    }
                    Key::End => {
                        self.jump_focused_thumb_to(self.max);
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

    /// **The focus-ring paint-overflow outset.** The keyboard focus
    /// ring around the focused thumb overhangs the bounds at the track ends;
    /// the retained outline reach (armed + last painted) re-covers the ring
    /// band on every focus change so no stale ring fragment survives a
    /// focus-loss. Mirrors `Slider::paint_overflow`.
    fn paint_overflow(&self) -> Insets {
        crate::range_style::overflow(
            &[&self.effects[0], &self.effects[1]],
            &self.slots,
            &[&self.thumb, &self.track, &self.track_fill],
        )
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> Insets {
        crate::range_style::overflow(
            &[&self.effects[0], &self.effects[1]],
            &self.slots,
            &[&self.thumb, &self.track, &self.track_fill],
        )
    }

    /// The track tracks the available width (the `DEFAULT_TRACK_LEN`
    /// default clamped DOWN), exactly [`Slider`](crate::Slider)'s measure: a
    /// tight or a declared width narrower than the default wins.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let padding = crate::range_style::padding(theme, &self.slots);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                {
                    padding.expand(range_slider_intrinsic(
                        width.map(|w| (w - padding.horizontal()).max(0.0)),
                    ))
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    fn type_name(&self) -> &'static str {
        "RangeSlider"
    }

    /// AccessKit accessibility node. Publishes ONE EXISTING
    /// [`openapp_a11y::AxRole::Slider`] (NO new role variant, NO
    /// `openapp-a11y` edit) carrying BOTH halves in its value string plus the
    /// navigable `min`/`max` bounds in an `AxNumeric`. Consistent with the
    /// single-value `Slider`'s own single-node a11y publish
    /// (`slider.rs:969`→`:1008`).
    ///
    /// Non-subscribing read (`peek`) — the paint-side `value.get()` already
    /// registers the repaint edge; the framework's `accessibility_dirty`
    /// propagation republishes the node when the value changes.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        let (a, b) = self.value.peek();
        // rs-04: announce the ordered + in-domain range so a degenerate seed
        // does not read back as e.g. "80 – 20" or an out-of-domain bound.
        let (lo, hi) = self.ordered_clamped(a, b);
        // Value string carries BOTH halves (e.g. "20 – 80") so VoiceOver
        // announces the selected range; the `AxNumeric` carries the navigable
        // domain bounds.
        let locale = crate::numeric_domain::format_locale(&self.locale);
        let value_str = crate::collection_a11y::ranged_readout(
            crate::collection_a11y::ranged_span_readout(
                crate::numeric_domain::readout(lo, &locale),
                crate::numeric_domain::readout(hi, &locale),
            ),
            crate::numeric_domain::readout(self.min, &locale),
            crate::numeric_domain::readout(self.max, &locale),
        );
        let numeric = crate::numeric_domain::numeric_ax(
            lo as f64,
            self.min as f64,
            self.max as f64,
            self.step as f64,
        );
        let state = openapp_widget::AxState::default()
            .with_numeric(Some(numeric))
            // A3-05 a11y carry — publish the disabled flag so AT clients
            // announce a `.disabled(true)` range slider as "unavailable".
            // Mirrors `Slider::accessibility`. AP#18: reverting this field set
            // back to the `..default()` rest re-REDs the disabled a11y-carry
            // witness.
            .with_disabled(self.is_disabled.get());
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Slider)
                // Unnamed unless declared (`Accessible::accessibility_label`, folded
                // by the runtime) — it announces via `value` / `numeric`.
                .with_name(None)
                .with_value(Some(value_str))
                .with_state(state),
        )
    }
}

/// Free-function constructor — equivalent to [`RangeSlider::new`], like
/// [`slider`](crate::slider) beside [`Slider`](crate::Slider). Binds the
/// caller-owned `(low, high)` signal.
pub fn range_slider(value: impl Into<SignalBinding<(f32, f32)>>) -> RangeSlider {
    let value: SignalBinding<(f32, f32)> = value.into();
    RangeSlider::new(value)
}

impl openapp_style::Styleable for RangeSlider {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        &self.slots
    }
    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        &mut self.slots
    }
    fn supports(&self, target: openapp_style::StyleTarget) -> bool {
        crate::range_style::supports(target)
    }
}

#[cfg(test)]
mod numeric_domain_characterization {
    use super::*;
    crate::numeric_characterization::numeric_characterization!(|| RangeSlider::new(Signal::new((
        0.0, 1.0
    ))));
}
