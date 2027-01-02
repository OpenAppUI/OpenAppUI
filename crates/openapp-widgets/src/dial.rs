//! [`Dial`] — a rotary value-selection control: a [`Slider`](crate::Slider)
//! in polar coordinates.
//!
//! The knob's indicator angle is a pure function of a caller-owned
//! [`SignalBinding<f32>`] mapped over a fixed arc sweep; an angular drag writes the
//! bound signal proportionally, and the accessibility node is an
//! [`AxRole::Slider`](openapp_a11y::AxRole::Slider) carrying the navigable
//! numeric value, minimum, maximum and step.
//!
//! Shared styling targets the value indicator: background, border, shadow and outline.
//! Padding changes the content reservation. Circular primary surfaces reject
//! corner-radius declarations, and ranges reject persistent selected styling.
//! Stock pointer slots add a Primary-ground wash; focus uses the shared outline.
//! Explicit primary-part fields override the shared property/state defaults.
//!
//! `Dial` sits beside the linear [`Slider`](crate::Slider). It is a
//! self-managing leaf (state lives in a caller-owned signal): it reads
//! `self.value` in its OWN [`Renderable::paint`] / [`Widget::handle`] and
//! writes `self.value.set_if_changed(...)` directly. It is NOT a `dynamic()`/`show()`
//! reactive subtree-swap node (the prod-dead `finalize(queue)` path), so a
//! green is a green on the real prod mount path.
//!
//! # State model (state lives in signals)
//!
//! The rotary position is held in a **caller-owned** [`SignalBinding<f32>`] handle,
//! **not** an `f32`/`Cell<f32>` widget field — all three trait methods take
//! `&self`. [`Dial::new`] stores that handle; the rendered indicator angle is a
//! **pure function** of `value.get()` mapped onto the current
//! [`range`](Dial::range) (default `0.0..=1.0` until `.range(min, max)` sets it).
//!
//! # Polar render (NO new Painter primitive)
//!
//! The [`Painter`](openapp_paint) exposes no arc/sweep primitive and [`Path`] is
//! opaque, so the arc track + indicator are composed from `fill_rrect` blades in
//! polar coordinates — the [`ProgressSpinner`](crate::ProgressSpinner) blade-ring
//! idiom (`progress.rs:807-824`: `center.x + r * angle.cos()` /
//! `center.y + r * angle.sin()` → `fill_rrect`). `paint()` reads
//! `self.value.get()` (the subscribing repaint edge), maps it to a fraction over
//! `[min, max]`, maps that fraction to an angle θ over the documented
//! gap-bottom arc sweep, and draws the indicator with `fill_rrect` at the polar
//! position `center + (r·cosθ, r·sinθ)`. The `value.get()` read, the `cos`/`sin`
//! polar placement, and the `fill_rrect` indicator co-occur in this module — a
//! "paints at a constant angle" band-aid omits the value-fed `cos`/`sin` and the
//! indicator would not MOVE between values.
//!
//! # Angular drag (pointer → atan2 → fraction → write-back)
//!
//! [`Widget::handle`], gated by `is_dragging` (set on a `MouseDown` over the
//! cached bounds, cleared on `MouseUp` — the [`Slider`](crate::Slider) drag
//! shape), maps the pointer relative to the dial center via `atan2(dy, dx)` to an
//! angle within the sweep → a fraction → [`Self::clamp_quantize`] (the
//! shared numeric-domain arithmetic) → `self.value.set_if_changed(value)`
//! (the Signal write IS the change notification).
//!
//! # a11y — REUSE `AxRole::Slider` + `AxNumeric` (NO a11y edit)
//!
//! A `Dial` is a "value over a numeric range" control = the Slider role exactly.
//! [`Widget::accessibility`] publishes the EXISTING
//! [`AxRole::Slider`](openapp_a11y::AxRole::Slider) carrying the navigable
//! [`AxNumeric`](openapp_widget::AxNumeric) `{ value, min, max, step }` on
//! `AxState.numeric`, mirroring `Slider::accessibility` (`slider.rs:969-1013`):
//! the non-subscribing `self.value.peek()` read, `value: Some(current as f64)`,
//! `min`/`max: Some(...)`, `step:` with the `> 0.0 ? Some : None` continuous-dial
//! sentinel, `role: openapp_a11y::AxRole::Slider`. NO new `AxRole` variant, NO
//! `openapp-a11y` edit.

use openapp_signals::SignalBinding;
#[cfg(any(test, feature = "__test-support"))]
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point as SpacePoint, Rect as SpaceRect};
#[cfg(test)]
use openapp_geo::Point;
use openapp_geo::{Insets, Size};
use openapp_paint::solid_of;
use openapp_paint::Paint;
use openapp_platform::Key;

// Phase 6.3 (p63-12) — Dial's rotary position lives in a caller-owned
// `Signal<f32>` per ARCH §3.2 (state in signals, not widget fields).
#[cfg(test)]
use openapp_signals::Signal;

use openapp_widget::{
    EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, SurfaceStyle, UiEvent, Widget,
};

/// The default intrinsic diameter of the dial, in logical pixels.
const DEFAULT_DIAMETER: f32 = 64.0;

/// The track/indicator thickness, in logical pixels.
const TRACK_THICKNESS: f32 = 6.0;

/// The indicator mark's edge length, in logical pixels — the lit knob mark is a
/// `INDICATOR_LEN`-square rounded rect (twice the track thickness so it reads as
/// the value pointer, not another track blade). SSOT shared by
/// [`Dial::geometry`] (which insets the ring by the indicator's HALF-extent so
/// the mark stays inside the box) and [`Renderable::paint`] (which sizes the
/// `fill_rrect`).
const INDICATOR_LEN: f32 = TRACK_THICKNESS * 2.0;

/// A small positive gap (logical px) reserved between the indicator's outer edge
/// and the dial's box edge (finding **S5**). Without it the ring radius inset
/// exactly equals the indicator half-extent, so the mark's outer edge lands ON
/// the centered-square (== layout-bounds) edge — a 0px margin whose
/// anti-aliased / rounded corner then bleeds past the box and is clipped by the
/// parent/window. One logical pixel keeps the whole mark strictly inside.
const INDICATOR_MARGIN: f32 = 1.0;

/// The number of dim track blades composing the arc ring (the
/// ProgressSpinner-style ring; pure paint metadata).
const TRACK_BLADES: usize = 24;

/// The keyboard Arrow minor-step fraction of the range, used when no explicit
/// `.step()` is set (the continuous-dial default). Mirrors
/// `Slider::DEFAULT_KEYBOARD_STEP_FRAC` so a focused dial is keyboard-adjustable
/// at parity with the linear `Slider`.
const DEFAULT_KEYBOARD_STEP_FRAC: f32 = 0.01;

/// The arc sweep START angle, in radians. A 270° gap-bottom dial (the
/// macOS/audio convention): the arc runs from the lower-left, up over the top,
/// to the lower-right, leaving a 90° gap centered at the bottom. In screen
/// coordinates (Y grows downward, angles measured clockwise from +X), the sweep
/// starts at `135°` (lower-left) and extends `270°` clockwise. `min` maps to
/// `SWEEP_START`, `max` maps to `SWEEP_START + SWEEP_EXTENT`.
const SWEEP_START: f32 = 0.75 * std::f32::consts::PI; // 135°

/// The arc sweep EXTENT (the total angular travel from `min` to `max`), in
/// radians — `270°` (a three-quarter turn; the gap-bottom dial).
const SWEEP_EXTENT: f32 = 1.5 * std::f32::consts::PI; // 270°

/// A rotary value control — a [`Slider`](crate::Slider)
/// re-expressed in polar coordinates.
///
/// The rotary position is signal-backed (caller-owned [`SignalBinding<f32>`], bound via
/// [`Self::new`]); the widget holds the signal handle,
/// not an `f32` field, and all trait methods take `&self`. See the module docs
/// for the state model, the polar render strategy, the angular drag, and the
/// `AxRole::Slider` a11y publish.
///
/// Construct via [`Dial::new`] or the [`dial`] free fn:
///
/// ```ignore
/// use openapp_widgets::Dial;
/// use openapp_signals::Signal;
///
/// let v = Signal::new(0.5);
/// let d = Dial::new(v).range(0.0, 10.0).step(0.5);
/// ```
pub struct Dial {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    slots: openapp_style::StyleSlots<openapp_style::StyleProps>,
    sizing: openapp_widget::LayoutStyle,
    /// focus-outline — the retained outline reach (armed + last painted
    /// ring) `paint_overflow` reads, so partial repaint draws AND erases it.
    effects: openapp_widget::SurfacePaintState,
    /// The rotary position. State lives in a caller-owned
    /// `Signal<f32>`, NOT an `f32`/`Cell<f32>` widget field. This is the single
    /// source of truth — `paint()` reads it (the indicator angle) and `handle()`
    /// writes the dragged value back to it, so any other reader of the same
    /// signal observes each change.
    value: SignalBinding<f32>,

    /// Inclusive value domain `[min, max]` (`.range(min, max)`). Default
    /// `0.0..=1.0` until `.range()` overrides it. Every drag write is clamped
    /// into this domain.
    min: f32,
    /// See [`Self::min`]. Default `1.0`.
    max: f32,

    /// Quantization step (`.step(step)`). Drag deltas snap to multiples of
    /// `step` measured from `min`. A non-positive value (the `0.0` default — no
    /// `.step()` call) means the drag value is continuous.
    step: f32,

    // ── Per-paint scratch — interior-mutable so the `&self` `paint`/`handle`
    //    bodies can read/write it (ARCH §3.2). ──
    /// Read-only access to the runtime-owned committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,
    prepared_dial: Rc<openapp_widget::PreparedGeometry<(SpacePoint<Local>, f32)>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,

    /// Whether a pointer drag is currently owned by this dial. Set on a
    /// `MouseDown` inside the bounds, cleared on `MouseUp`. While `true`,
    /// `MouseMove` maps the cursor angle to a value and writes the signal.
    /// The shared adjustment gesture keeps the held target until release or cancellation.
    drag: crate::adjustment_gesture::AdjustmentGesture<(), f32>,

    /// **The disabled-state channel.** `impl Into<MaybeSignal<bool>>`
    /// builder mirroring `Slider::disabled` (`slider.rs`). Default
    /// `MaybeSignal::value(false)`. Three consumers, exactly as `Slider`:
    /// (paint) the runtime produces the arena DISABLED bit from it
    /// so the disabled dim reaches the accent; (handle) a
    /// top-of-`handle` gate ignores every pointer/keyboard adjustment; (a11y)
    /// `AxState.disabled` carries the flag so AT announces "unavailable".
    is_disabled: MaybeSignal<bool>,

    /// An explicit format locale (`.locale(..)`, static), else the
    /// app's format locale, live — the spoken value.
    locale: Option<crate::Locale>,
    /// **progress-parts — the dotted arc TRACK** (every blade dot) and the lit
    /// value INDICATOR dot: two SURFACE parts. Unset = the default look.
    track: SurfaceStyle,
    indicator: SurfaceStyle,
}

impl Dial {
    fn dial_geometry(&self) -> (SpacePoint<Local>, f32) {
        self.prepared_dial
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
    }

    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }

    /// Construct a `Dial` bound to the caller-owned `value` signal.
    ///
    /// The supplied signal IS the source of truth: `paint()` reads it (the
    /// indicator angle) and `handle()` writes the dragged value back to it. The
    /// default domain is `0.0..=1.0`; set it via [`Self::range`].
    pub fn new(value: impl Into<SignalBinding<f32>>) -> Self {
        let value: SignalBinding<f32> = value.into();
        Self {
            ax: openapp_widget::AxDecl::default(),
            slots: Default::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            effects: openapp_widget::SurfacePaintState::default(),
            value,
            min: 0.0,
            max: 1.0,
            step: 0.0,
            geometry_bounds: Default::default(),
            prepared_dial: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            drag: Default::default(),
            // GAPS G14 — no AT-name override by default (dial announces value).
            // A3-05 — enabled by default.
            is_disabled: MaybeSignal::value(false),
            locale: None,
            track: SurfaceStyle::new(),
            indicator: SurfaceStyle::new(),
        }
    }

    /// **progress-parts — style the dotted arc TRACK** (every blade dot). A
    /// [`SurfaceStyle`] part (the slider family's `track_style` name):
    /// `background` recolors the dots (a bound `Signal<Paint>` repaints),
    /// `corner_radius` replaces their round shape, `border` / `shadow` add
    /// chrome. An unset part keeps today's look.
    pub fn track_style(mut self, style: SurfaceStyle) -> Self {
        self.track = style;
        self
    }

    /// **progress-parts — style the lit value INDICATOR dot.** A
    /// [`SurfaceStyle`] part; unset `background` = the cascaded brand accent.
    /// See [`Self::track_style`].
    pub fn indicator_style(mut self, style: SurfaceStyle) -> Self {
        self.indicator = style;
        self
    }

    /// **Set the disabled state** (`impl Into<MaybeSignal<bool>>`,
    /// static or reactive), mirroring `Slider::disabled` (`slider.rs`). A
    /// disabled dial paints dimmed (the runtime composites it at the theme's `disabled_opacity`), ignores pointer drag +
    /// keyboard adjustment (and the AT-adjust gesture), and publishes
    /// `AxState.disabled` so screen readers announce it "unavailable".
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Set the inclusive value domain `[min, max]`. Every drag write is clamped
    /// into this domain. If `min > max` the two are swapped so the domain is
    /// always well-ordered. Mirrors `Slider::range`.
    ///
    /// If either bound is non-finite, the entire domain becomes `0.0..=1.0`,
    /// consistently with Slider and RangeSlider.
    pub fn range(self, min: f32, max: f32) -> Self {
        let (lo, hi) = crate::numeric_domain::ordered_range(min, max);
        Self {
            min: lo,
            max: hi,
            ..self
        }
    }

    /// Pin an EXPLICIT, STATIC locale for the spoken value
    /// (NumberField's rule): it wins over the format locale and does not track
    /// it. Without it the dial follows the app's format locale live.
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

    /// Resolve a raw value through the shared finite-domain quantization policy.
    fn clamp_quantize(&self, raw: f32) -> f32 {
        crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step).quantize(raw)
    }

    /// Resolve the painted fraction through the shared finite-domain policy.
    fn fraction_of(&self, value: f32) -> f32 {
        crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step).fraction(value)
    }

    /// Map a fraction `[0, 1]` along the domain to the indicator angle θ (in
    /// radians) over the documented gap-bottom sweep: `frac == 0` → `SWEEP_START`
    /// (`min`, lower-left), `frac == 1` → `SWEEP_START + SWEEP_EXTENT` (`max`,
    /// lower-right). Both `paint` (which places the indicator at
    /// `center + (r·cosθ, r·sinθ)`) and the inverse in `angular_value_at`
    /// consume this mapping so a click resolves to the value the indicator
    /// depicts.
    fn angle_for_fraction(frac: f32) -> f32 {
        SWEEP_START + frac.clamp(0.0, 1.0) * SWEEP_EXTENT
    }

    /// The painted center + indicator radius for the given bounds. The dial
    /// occupies a centered square; the indicator sits on a ring inset from the
    /// edge (so the rounded-rect indicator stays inside the bounds).
    fn geometry<S>(bounds: SpaceRect<S>) -> (SpacePoint<S>, f32) {
        // The drawing region is bounded by the allocation. Layout reports the
        // preferred diameter; a tiny box does not manufacture an oversized ring.
        let square = bounds.centered_square(DEFAULT_DIAMETER);
        let diameter = square.size.width;
        let center = SpacePoint::new(
            square.origin.x + diameter * 0.5,
            square.origin.y + diameter * 0.5,
        );
        // The ring radius: inset by the INDICATOR's half-extent PLUS a small
        // positive `INDICATOR_MARGIN` so the indicator mark's outer edge — the
        // largest thing on the ring — stays STRICTLY inside the centered square
        // (== the layout bounds when the dial fills its allocation). Insetting by
        // only `TRACK_THICKNESS` (== the indicator half-extent, since
        // `INDICATOR_LEN == TRACK_THICKNESS * 2`) left the outer edge exactly on
        // the box edge (a 0px margin) and its anti-aliased/rounded corner bled
        // past and got clipped — finding S5. The track blades (half-extent
        // `TRACK_THICKNESS * 0.5`, smaller than the indicator's) inset further
        // still, so they remain comfortably inside.
        let radius = (diameter * 0.5 - INDICATOR_LEN * 0.5 - INDICATOR_MARGIN).max(0.0);
        (center, radius)
    }

    /// Map a window-local pointer position to a clamped+quantized value via the
    /// pointer's ANGLE about the dial center. The inverse of the paint mapping:
    /// `atan2(dy, dx)` → the angle within the sweep → a fraction → the domain →
    /// [`Self::clamp_quantize`]. A pointer in the bottom gap (outside the sweep)
    /// pins to the nearer endpoint. Shared by the `MouseDown` press and the
    /// `MouseMove` drag arms.
    fn angular_value_at(&self, pos: SpacePoint<Local>) -> f32 {
        let (center, radius) = self.dial_geometry();
        // Pointer relative to center; `atan2` measures the angle clockwise from
        // +X in screen coords (Y grows downward).
        let dx = pos.x - center.x;
        let dy = pos.y - center.y;
        // Dead-zone: a press at (or very near) the EXACT center has no
        // meaningful angle — `atan2(0.0, 0.0) == 0.0` would otherwise resolve to
        // an arbitrary mid-sweep fraction (~0.833) and snap the value there. A
        // press inside the dead-zone radius is a no-op (keep the current value),
        // mirroring a typical rotary-knob center dead-zone.
        let dead_zone = (radius * 0.2).max(f32::EPSILON);
        if dx * dx + dy * dy <= dead_zone * dead_zone {
            // Finitize a poisoned current value before echoing it back: a
            // caller-owned bound signal may hold NaN/±Inf, and `write_value`'s
            // no-op guard (`peek() == value`) does NOT short-circuit on a NaN
            // (`NaN == NaN` is false), so a raw echo would perform a SPURIOUS
            // `set(NaN)` and leave the signal non-finite —
            // unlike the sibling `Slider`/`RangeSlider`, whose every
            // interaction routes through `clamp_quantize` and can never write
            // non-finite. A FINITE value is returned unchanged (exact
            // dead-zone no-op, no quantize snap); only a non-finite value is
            // healed to the domain via the same finiteness-SSOT `clamp_quantize`
            // every other arm uses. Mirrors `fraction_of`'s `is_finite` guard.
            let cur = self.value.peek();
            return if cur.is_finite() {
                cur
            } else {
                self.clamp_quantize(cur)
            };
        }
        let raw_angle = dy.atan2(dx); // (-π, π]
                                      // Re-base the angle to the offset past `SWEEP_START`, wrapped into
                                      // `[0, 2π)`, so the gap-bottom sweep maps monotonically.
        let two_pi = std::f32::consts::TAU;
        let mut offset = raw_angle - SWEEP_START;
        offset = offset.rem_euclid(two_pi); // [0, 2π)
        let frac = if offset <= SWEEP_EXTENT {
            offset / SWEEP_EXTENT
        } else {
            // In the bottom gap (between the sweep end and start): snap to the
            // nearer endpoint so the value never jumps across the gap.
            let past_end = offset - SWEEP_EXTENT;
            let gap = two_pi - SWEEP_EXTENT;
            if past_end < gap * 0.5 {
                1.0
            } else {
                0.0
            }
        };
        let raw =
            crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step).value_at(frac);
        self.clamp_quantize(raw)
    }

    /// Drive the dial to the value under `pos` (the angular mapping), then write
    /// the bound signal via `self.value.set_if_changed(...)` — but only
    /// when it actually differs from the current value (avoids a spurious signal
    /// write on a no-op drag). Shared by the `MouseDown` press and
    /// the `MouseMove` drag arms.
    ///
    /// **Load-bearing.** Reverting the `self.value.set_if_changed(value)` write below
    /// drives the angular-drag behavioral test RED — the signal write is the
    /// real mechanism the test asserts (mirrors the Slider / RangeSlider
    /// precedent).
    fn drag_to(&self, pos: SpacePoint<Local>) {
        let value = self.angular_value_at(pos);
        self.write_value(value);
    }

    /// Write a (clamped+quantized) value to the bound signal,
    /// but only when it actually differs from the current value (avoids a
    /// spurious signal write on a no-op). The shared write path
    /// for the angular drag AND the keyboard arms.
    ///
    /// **Load-bearing.** Reverting the `self.value.set_if_changed(value)` write below
    /// drives the angular-drag + keyboard behavioral tests RED — the signal
    /// write is the real mechanism the tests assert (mirrors the Slider /
    /// RangeSlider precedent).
    fn write_value(&self, value: f32) {
        // `peek` (non-subscribing) for the current-value compare — paint already
        // registers the repaint edge via `value.get()`; the write path must not
        // register a spurious subscription. A no-op write is skipped so
        // observers only see a real change.
        if self.value.peek() == value {
            return;
        }
        self.drag.write(&self.value, value);
    }

    /// Step the value by `delta_steps` quantization steps (the keyboard Arrow /
    /// PageUp-Down arm). Uses `.step` when set, else a default minor step
    /// ([`DEFAULT_KEYBOARD_STEP_FRAC`] of the range). The result is
    /// clamp+quantized via [`Self::clamp_quantize`] and written via
    /// [`Self::write_value`]. `delta_steps` is `+1`/`-1` (Arrow) or `±10`
    /// (Page). Mirrors `Slider::step_by`.
    fn step_by(&self, delta_steps: i32) {
        let step = crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step)
            .key_step(DEFAULT_KEYBOARD_STEP_FRAC);
        let current = self.value.peek();
        let raw = current + (delta_steps as f32) * step;
        let resolved = self.clamp_quantize(raw);
        self.write_value(resolved);
    }

    /// Jump directly to an absolute value (Home → `min`, End → `max`),
    /// clamp+quantized and written via the shared path. Mirrors
    /// `Slider::jump_to`.
    fn jump_to(&self, raw: f32) {
        let resolved = self.clamp_quantize(raw);
        self.write_value(resolved);
    }

    /// Test-only: the cached bounds from the most recent paint pass. Lets the
    /// drag behavioral test compute an in-bounds click point without standing up
    /// the full layout pipeline twice. Mirrors `Slider::cached_bounds_for_test`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn cached_bounds_for_test(&self) -> SpaceRect<Committed> {
        self.geometry_bounds.peek().unwrap_or_default()
    }

    /// Test-only: drive an angular drag-to-position through the SAME production
    /// `drag_to` path the `MouseDown`/`MouseMove` arms use (maps the pointer
    /// angle → clamp+quantize → writes the signal). Lets the
    /// round-trip tests assert the mapping without the dispatch
    /// pipeline (mirrors `Slider::drag_to_for_test` / `RangeSlider`'s test seam).
    /// The caller must paint first so the cached bounds are populated.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn drag_to_for_test(&self, pos: SpacePoint<Local>) {
        self.drag_to(pos);
    }

    /// Test-only: drive a keyboard step through the production `step_by` path.
    /// `delta_steps` is `+1` (increase) / `-1` (decrease). Mirrors
    /// `Slider::step_by_for_test`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn step_by_for_test(&self, delta_steps: i32) {
        self.step_by(delta_steps);
    }

    /// Test-only: the computed indicator-center position `(cx + r·cosθ,
    /// cy + r·sinθ)` for `value` over the cached bounds — the EXPECTED screen
    /// position the indicator `fill_rrect` is centered on. Lets the pixel/op
    /// behavioral golden assert the indicator MOVED between two values without
    /// duplicating the polar arithmetic.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn indicator_center_for_test(&self, value: f32) -> SpacePoint<Local> {
        let (center, radius) = self.dial_geometry();
        let theta = Self::angle_for_fraction(self.fraction_of(value));
        SpacePoint::new(
            center.x + radius * theta.cos(),
            center.y + radius * theta.sin(),
        )
    }
}

impl Renderable for Dial {
    fn paint(&self, ctx: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {
        // ── Paint-body preamble (ARCH §8.4.1) ── the runtime produces
        // `pseudo::DISABLED` before paint (card w3-05: the own `.disabled(..)`
        // input OR a disabled ancestor), so this body only READS the bits.
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);

        // P3.7b M1 — read accessibility prefs through the auto-tracking pipeline.
        // `.get()` (NOT `.peek()`) registers the paint-only edge.

        // §3.2 read-tracking — read the rotary position via the SUBSCRIBING
        // `get()` so the widget auto-subscribes; a write (in `handle`, or
        // caller-driven two-way binding) marks this widget paint-dirty. THIS is
        // the load-bearing controlled-binding read: the indicator angle is a
        // pure function of `value.get()`.
        let current = self.value.get();
        let frac = self.fraction_of(current);

        // Colors read the cascaded theme (ARCH §8.4.1) — NEVER inlined literals.
        // Mirrors `Slider::paint`.
        let fallback = openapp_style::defaults::dial_slots(ctx.app_theme());
        let computed = crate::range_style::resolve(
            &ctx.theme,
            &self.slots,
            &fallback,
            crate::range_style::states(psr),
        );

        // The accent (the lit indicator) reads the theme's BRAND-ACCENT role
        // (`ctx.app_theme().primary`). The lit knob mark is a VALUE ACCENT, so
        // it tints with the brand hue, not the plain foreground text color.
        //
        // The unfilled arc TRACK reads the resolved per-slider sub-theme's
        // `track` (`ctx.app_theme().slider.track`, the S6 `Slider::paint`
        // precedent — the Dial is the slider family's rotary sibling). The old
        // derivation — cascaded background fill (a RESET property, transparent
        // at the dial's local style) else the luminance-contrast of the
        // foreground — stays as the FALLBACK, but on every built-in theme it
        // resolved to contrast_of(fg): BLACK on any dark theme, an invisible
        // ring (Sonata finding). `SliderTheme::track` is a real neutral fill
        // on light AND dark, so the ring reads on both.

        // CARD B1 — the arc track's token default is the neutral secondary fill
        // for the mode (the retired `SliderTheme::track` baked this palette
        // CONSTANT; byte-identity keeps it here rather than following a role).
        let track_style_color =
            Some(openapp_style::defaults::neutral_fill(ctx.app_theme())).filter(|c| c.a() != 0);
        let surface_color = track_style_color
            .or_else(|| solid_of(&computed.fill(ctx.app_theme())).filter(|c| c.a() != 0))
            // Heat 1 / U5-5: the last resort is the opaque surface floor, never
            // the text ink's luminance pole.
            .unwrap_or_else(|| crate::surface_fallback::surface_floor(ctx.app_theme()));
        let track_paint = self
            .track
            .resolve_background(Paint::Solid(surface_color), ctx.app_theme());

        let (center, radius) = self.dial_geometry();
        if radius <= 0.0 {
            return;
        }
        let center = crate::prepared_paint::point(
            ctx,
            &self.geometry_bounds,
            self.prepared_dial.is_reactive(),
            center,
        );

        // ── The arc TRACK — a ring of dim `fill_rrect` blades along the
        // documented gap-bottom sweep (the ProgressSpinner blade-ring idiom,
        // progress.rs:807-824, in polar coords). Each blade is a small rounded
        // rect centered at `center + (r·cosθ, r·sinθ)`. ──
        for i in 0..TRACK_BLADES {
            let blade_frac = i as f32 / (TRACK_BLADES.saturating_sub(1)).max(1) as f32;
            let theta = Self::angle_for_fraction(blade_frac);
            let bx = center.x + radius * theta.cos();
            let by = center.y + radius * theta.sin();
            let blade_rect = SpaceRect::<Committed> {
                origin: SpacePoint::<Committed>::new(
                    bx - TRACK_THICKNESS * 0.5,
                    by - TRACK_THICKNESS * 0.5,
                ),
                size: Size {
                    width: TRACK_THICKNESS,
                    height: TRACK_THICKNESS,
                },
            };
            self.track
                .paint_box(ctx, blade_rect, &track_paint, TRACK_THICKNESS * 0.5);
        }

        // ── The INDICATOR — the lit knob mark at the value's angle. `paint`
        // reads `self.value.get()` (above) → fraction → θ → the polar position
        // `center + (r·cosθ, r·sinθ)`, drawn as a `fill_rrect` so MockPainter
        // records its MOVING geometry between two values (progress.rs:811-824
        // rationale). The `value.get()` read, the `cos`/`sin` polar placement,
        // and the `fill_rrect` indicator CO-OCCUR — a constant-angle band-aid
        // (no value-fed `cos`/`sin`) makes the indicator stationary and re-REDs
        // the polar guard + the two-value pixel/op golden. AP#18. ──
        let theta = Self::angle_for_fraction(frac);
        let ix = center.x + radius * theta.cos();
        let iy = center.y + radius * theta.sin();
        let indicator_len = INDICATOR_LEN;
        let indicator_rect = SpaceRect::<Committed> {
            origin: SpacePoint::<Committed>::new(
                ix - indicator_len * 0.5,
                iy - indicator_len * 0.5,
            ),
            size: Size {
                width: indicator_len,
                height: indicator_len,
            },
        };
        let indicator_radius = self
            .indicator
            .resolve_corner_radius(indicator_len * 0.5, &ctx.theme.radius);
        self.effects.paint_styled_surface(
            ctx,
            indicator_rect,
            indicator_radius,
            &crate::range_style::surface(&computed, &self.indicator, ctx.app_theme()),
        );
        self.effects.paint_outline(
            ctx,
            indicator_rect,
            indicator_radius,
            computed.outline(ctx.app_theme()),
            openapp_style::armed_outline_reach(&self.slots, &fallback),
        );
    }
}

impl openapp_widget::Sizable for Dial {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Dial {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for Dial {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Dial {
    fn apply_ax_value(&self, action: openapp_a11y::AxValueAction) {
        // A3-05 — a disabled dial ignores the AT-adjust gesture too (mirroring
        // the `handle` gate + `Slider::set_accessibility_value_action`).
        if self.is_disabled.get() {
            return;
        }
        match action {
            openapp_a11y::AxValueAction::Increment => self.step_by(1),
            openapp_a11y::AxValueAction::Decrement => self.step_by(-1),
            openapp_a11y::AxValueAction::SetValue(v) => self.jump_to(v as f32),
        }
    }
}

impl Widget for Dial {
    // Heat 3 / U5-1 c — the padded default diameter.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(
            crate::range_style::padding(ctx.theme(), &self.slots).expand(Size {
                width: DEFAULT_DIAMETER,
                height: DEFAULT_DIAMETER,
            }),
        ))
    }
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
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::dial_slots(theme),
            crate::pseudo_state_paint::selected_states(state, false),
        )
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if ctx.detached_frame().is_some() {
            self.prepared_dial.set_detached(Self::geometry(
                crate::range_style::padding(ctx.theme, &self.slots).content_rect(SpaceRect::<
                    Local,
                > {
                    origin: SpacePoint::ZERO,
                    size: bounds.size,
                }),
            ));
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let slots = self.slots.clone();
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = Rc::clone(&self.geometry_evaluations);
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.prepared_dial, move |bounds| {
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
                            Some(Self::geometry(bounds))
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

    /// A cancelled held press ends the drag without a value write.
    fn cancel_pointer_gesture(&self) {
        self.drag.cancel();
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // A3-05 — a disabled dial never adjusts. A single early-return at the
        // TOP (before `match event`) covers MouseDown, the drag MouseMove,
        // MouseUp, AND every KeyDown arm, so a disabled dial ignores both
        // pointer drag and keyboard adjustment. Mirrors `Slider::handle`
        // (`slider.rs`). AP#18: reverting this gate lets a `.disabled(true)`
        // dial's ArrowUp move the bound signal → re-REDs the disabled witness.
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
                if self.dial_geometry().1 <= 0.0 {
                    return None;
                }
                self.geometry_bounds
                    .local_peek()
                    .unwrap_or_default()
                    .contains(pos)
                    .then_some(())
            },
            |(), pos| self.drag_to(pos),
        ) {
            return result;
        }
        match event {
            // Keyboard adjustment on the focused dial — the dial publishes a
            // focusable `AxRole::Slider` so a keyboard / screen-reader user MUST
            // be able to adjust it (WCAG 2.1.1). Arrow keys step by `.step`
            // (Up/Right increase, Down/Left decrease), PageUp/PageDown step by
            // ten, Home/End jump to min/max. Writes the same bound signal as a
            // drag. Mirrors `Slider::handle`'s KeyDown arm (`slider.rs`).
            UiEvent::KeyDown { key, .. } => match key {
                Key::ArrowRight | Key::ArrowUp => {
                    self.step_by(1);
                    EventResult::Handled
                }
                Key::ArrowLeft | Key::ArrowDown => {
                    self.step_by(-1);
                    EventResult::Handled
                }
                Key::PageUp => {
                    self.step_by(10);
                    EventResult::Handled
                }
                Key::PageDown => {
                    self.step_by(-10);
                    EventResult::Handled
                }
                Key::Home => {
                    self.jump_to(self.min);
                    EventResult::Handled
                }
                Key::End => {
                    self.jump_to(self.max);
                    EventResult::Handled
                }
                _ => EventResult::Ignored,
            },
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
    /// ring around the dial body may overhang the bounds; the retained outline
    /// reach (armed + last painted) re-covers the ring band on every focus
    /// change, so no stale ring fragment survives a focus-loss. Mirrors
    /// `Slider::paint_overflow`.
    fn paint_overflow(&self) -> Insets {
        crate::range_style::overflow(
            &[&self.effects],
            &self.slots,
            &[&self.indicator, &self.track],
        )
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> Insets {
        crate::range_style::overflow(
            &[&self.effects],
            &self.slots,
            &[&self.indicator, &self.track],
        )
    }

    /// Override the default `std::any::type_name::<Self>()` (a fully-qualified
    /// path) so the public-surface witness's `<Dial as Widget>::type_name() ==
    /// "Dial"` runtime pin holds. Slider precedent `slider.rs:906-908`.
    fn type_name(&self) -> &'static str {
        "Dial"
    }

    /// AccessKit accessibility node. Publishes the EXISTING
    /// [`openapp_a11y::AxRole::Slider`] (NO new role variant, NO `openapp-a11y`
    /// edit — a Dial is a "value over a numeric range" control, the Slider role
    /// exactly) carrying the current value as the node's `value` string PLUS the
    /// navigable `AxNumeric { value, min, max, step }` on `AxState.numeric` so
    /// the AT layer announces a navigable slider, not opaque text. Mirrors
    /// `Slider::accessibility` (`slider.rs:969`→`:1008`).
    ///
    /// Non-subscribing read (`peek`) — the paint-side `value.get()` already
    /// registers the repaint edge; the framework's `accessibility_dirty`
    /// propagation republishes the node when the value changes.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // rs-03 finiteness-SSOT: the value SIGNAL is caller-writable and is NOT
        // finitized by `range()` (which guards only the bounds), so a
        // programmatic `value.set_if_changed(NaN/±Inf)` would forward a non-finite `as f64`
        // into `AxNumeric` → `accesskit::Node::set_numeric_value` AND render
        // "NaN"/"inf" in the spoken readout. Clamp into the domain at the
        // producer edge with `.max(min).min(max)` (NOT `f32::clamp`, a NO-OP on
        // NaN) — the `RangeSlider::ordered_clamped` precedent: `self.min`/`max`
        // are finite + ordered by `range()`, so NaN/-Inf resolve to `min` and
        // +Inf to `max`, always finite.
        let current = self.value.peek().max(self.min).min(self.max);
        // The human-readable value string (the same numeric value the visual
        // paints), with its bounds so VoiceOver announces the position.
        let locale = crate::numeric_domain::format_locale(&self.locale);
        let domain = crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step);
        let value_str = crate::collection_a11y::ranged_readout(
            domain.readout(current, &locale),
            domain.readout(self.min, &locale),
            domain.readout(self.max, &locale),
        );
        // The navigable numeric range — the band-aid-immune carrier. A publish
        // that omits `AxNumeric` makes VoiceOver announce opaque text, not a
        // navigable slider. `step == 0.0` is the continuous-dial sentinel →
        // `step: None`. AP#18: removing this `numeric` population re-REDs the
        // a11y assertion.
        let numeric = crate::numeric_domain::numeric_ax(
            current as f64,
            self.min as f64,
            self.max as f64,
            self.step as f64,
        );
        let state = openapp_widget::AxState::default()
            .with_numeric(Some(numeric))
            // A3-05 a11y carry — publish the disabled flag so AT clients
            // announce a `.disabled(true)` dial as "unavailable". Mirrors
            // `Slider::accessibility`. AP#18: reverting this field set back to
            // the `..default()` rest re-REDs the disabled a11y-carry witness.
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

/// Free-function constructor — equivalent to [`Dial::new`], like
/// [`slider`](crate::slider), [`switch`](crate::switch) and
/// [`checkbox`](crate::checkbox) beside their types. Binds the caller-owned
/// `value` signal.
pub fn dial(value: impl Into<SignalBinding<f32>>) -> Dial {
    let value: SignalBinding<f32> = value.into();
    Dial::new(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    type Rect = SpaceRect<Committed>;
    use openapp_paint::Color;
    use std::num::NonZeroU64;

    use openapp_paint::test_support::mock::MockPainter;
    use openapp_paint::Painter;
    use openapp_signals::SignalScope;
    use openapp_style::ComputedStyle;
    use openapp_widget::{WidgetArena, WidgetId};

    use crate::test_worker::on_main;

    /// A sentinel BRAND-ACCENT color distinct from the foreground `color` — the
    /// theme value the lit indicator must tint with.
    fn accent_sentinel() -> Color {
        Color::rgb(0xFF, 0x00, 0xFF) // magenta
    }
    /// A sentinel FOREGROUND color — what the indicator used to (wrongly) read.
    fn color_sentinel() -> Color {
        Color::rgb(0x00, 0x00, 0x00) // black
    }

    /// Prime the process-global `AccessibilityPreferences::signal()`
    /// inside a deliberately-leaked `SignalScope` so its cached thread-local
    /// handle's owning scope never drops — `Dial::paint` reads
    /// `AccessibilityPreferences::signal().get()`. Mirrors the
    /// integration test's `with_primed_prefs`.
    fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
        let prime = SignalScope::new();
        prime.run(|| {
            let _ = openapp_style::AccessibilityPreferences::signal();
        });
        std::mem::forget(prime);
        f()
    }

    /// Paint `d` into a fresh `MockPainter` under a theme whose `primary`
    /// (on the app theme) and cascade `color` are DISTINCT sentinels, then
    /// return the recorded fills.
    fn paint_with_accent_theme(d: &Dial, bounds: Rect) -> MockPainter {
        let theme = openapp_style::cascade_inherited(
            &ComputedStyle::root_default(),
            &openapp_style::Style::default().with_color(color_sentinel()),
        );
        let mut app = openapp_style::Theme::light();
        app.primary = accent_sentinel();
        let mut painter = MockPainter::new();
        let arena = WidgetArena::new();
        // Fixture id: cfg(test) MockPainter fixture — the id is never
        // resolved against the (empty) arena; PaintCtx only carries it for
        // damage attribution (same shape as preedit_underline.rs's fixture).
        let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
        {
            let mut ctx = PaintCtx::new(&mut painter as &mut dyn Painter, theme, 1.0, id, &arena);
            ctx = ctx.with_app_theme(std::rc::Rc::new(app));
            let mut fixture = openapp_widgets_testkit::FixtureGeometry::default();
            fixture.publish_with_theme(
                d,
                bounds,
                ctx.theme.clone(),
                ctx.app_theme_handle(),
                ctx.direction,
                0,
            );
            openapp_widgets_testkit::refresh_widget_geometry(d, bounds);
            d.paint(&mut ctx, bounds);
        }
        painter
    }

    /// The largest recorded fill (by area) + its solid color — the dial's
    /// indicator (`indicator_len = 2*TRACK_THICKNESS`, larger than the dim
    /// `TRACK_THICKNESS` track blades).
    fn largest_fill_color(mock: &MockPainter) -> Color {
        let (_, paint) = mock
            .rect_fill_calls()
            .max_by(|(a, _), (b, _)| {
                (a.size.width * a.size.height)
                    .partial_cmp(&(b.size.width * b.size.height))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect("Dial paint records an indicator fill_rrect");
        paint
            .solid_color()
            .unwrap_or_else(|| panic!("indicator fill must be Paint::Solid, got {paint:?}"))
    }

    /// **The Dial indicator paints with the theme's
    /// BRAND-ACCENT role (`ctx.app_theme().primary`), NOT the foreground
    /// `color`.**
    ///
    /// Paint a dial under a theme whose `primary` (magenta) and `color` (black)
    /// are DISTINCT, then read the largest recorded `fill_rrect` (the
    /// indicator). Its color must be the accent sentinel, not the color
    /// sentinel. Reverting the paint body's `ctx.app_theme().primary`
    /// back to `computed.color` makes the indicator paint BLACK → this fails
    /// (the indicator would carry `color`, not the accent).
    #[test]
    fn dial_indicator_paints_theme_accent_not_foreground_color() {
        on_main(|| {
            with_primed_prefs(|| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let value = Signal::<f32>::new(0.5);
                    let d = dial(value).range(0.0, 1.0);
                    let bounds = Rect {
                        origin: SpacePoint::new(10.0, 10.0),
                        size: Size {
                            width: DEFAULT_DIAMETER,
                            height: DEFAULT_DIAMETER,
                        },
                    };
                    let mock = paint_with_accent_theme(&d, bounds);
                    let ind = largest_fill_color(&mock);

                    let a = accent_sentinel();
                    assert_eq!(
                        (ind.r(), ind.g(), ind.b()),
                        (a.r(), a.g(), a.b()),
                        "Card F: the lit indicator must tint with ctx.app_theme().primary \
                         (the brand role), not the foreground color. AP#18: \
                         reverting to computed.color paints it black (the color \
                         sentinel), tripping this."
                    );
                    let c = color_sentinel();
                    assert_ne!(
                        (ind.r(), ind.g(), ind.b()),
                        (c.r(), c.g(), c.b()),
                        "the indicator must NOT read the foreground color role"
                    );
                });
            });
        });
    }

    /// **Dark-ring witness — the unfilled arc TRACK reads
    /// `app_theme().slider.track`, not `contrast_of(fg)`.**
    ///
    /// Under any DARK app theme the old derivation was invisible: the dial's
    /// local style has no background (a RESET property → transparent), so the
    /// track fell through to `contrast_of(computed.color)` = BLACK against a
    /// near-black panel (the Sonata volume-dial finding). Paint a dial with
    /// `ctx.app_theme = Theme::dark()` and assert a `TRACK_THICKNESS`-sized
    /// blade fill carries the slider sub-theme's `track` solid — the same
    /// neutral fill the `Slider` track paints. Reverting
    /// the track source to the old background/contrast derivation paints the
    /// blades black and fails this.
    #[test]
    fn dial_track_reads_slider_subtheme_track_on_dark() {
        on_main(|| {
            with_primed_prefs(|| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let value = Signal::<f32>::new(0.5);
                    let d = dial(value).range(0.0, 1.0);
                    let bounds = Rect {
                        origin: SpacePoint::new(10.0, 10.0),
                        size: Size {
                            width: DEFAULT_DIAMETER,
                            height: DEFAULT_DIAMETER,
                        },
                    };

                    // CARD B1: the dial's arc-track token default is the neutral
                    // secondary fill for the mode (inline in `Dial::paint`, keyed
                    // off `ctx.app_theme().is_dark`; the retired `SliderTheme::track`
                    // baked this constant).
                    let dark = openapp_style::Theme::dark();
                    let expected = openapp_style::palette::NEUTRAL_FILL_DARK;

                    // light fg (dark app)
                    let theme = openapp_style::cascade_inherited(
                        &ComputedStyle::root_default(),
                        &openapp_style::Style::default().with_color(Color::rgb(0xF1, 0xF2, 0xF5)),
                    );
                    let mut painter = MockPainter::new();
                    let arena = WidgetArena::new();
                    // Fixture id: cfg(test) MockPainter fixture (same
                    // shape as `paint_with_accent_theme`).
                    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
                    {
                        let mut ctx =
                            PaintCtx::new(&mut painter as &mut dyn Painter, theme, 1.0, id, &arena);
                        ctx = ctx.with_app_theme(std::rc::Rc::new(dark));
                        let mut fixture = openapp_widgets_testkit::FixtureGeometry::default();
                        fixture.publish_with_theme(
                            &d,
                            bounds,
                            ctx.theme.clone(),
                            ctx.app_theme_handle(),
                            ctx.direction,
                            0,
                        );
                        openapp_widgets_testkit::refresh_widget_geometry(&d, bounds);
                        d.paint(&mut ctx, bounds);
                    }

                    // A track blade: the TRACK_THICKNESS-square fill (the
                    // indicator is 2x that size, so blades are unambiguous).
                    let blade = painter
                        .rect_fill_calls()
                        .find(|(r, _)| {
                            (r.size.width - TRACK_THICKNESS).abs() < 0.01
                                && (r.size.height - TRACK_THICKNESS).abs() < 0.01
                        })
                        .expect("Dial paint records TRACK_THICKNESS blade fills");
                    let got = blade.1.solid_color().unwrap_or_else(|| {
                        panic!("blade fill must be Paint::Solid, got {:?}", blade.1)
                    });
                    assert_eq!(
                        (got.r(), got.g(), got.b()),
                        (expected.r(), expected.g(), expected.b()),
                        "the unfilled track must paint the slider sub-theme's \
                         `track` fill on a dark app theme — the old \
                         background/contrast derivation lands on BLACK \
                         (invisible ring, the Sonata finding)"
                    );
                    assert_ne!(
                        (got.r(), got.g(), got.b()),
                        (0x00, 0x00, 0x00),
                        "the dark-theme ring must not be black"
                    );
                });
            });
        });
    }
}

#[cfg(test)]
mod numeric_domain_characterization {
    use super::*;
    crate::numeric_characterization::numeric_characterization!(|| Dial::new(Signal::new(0.0)));
}

#[cfg(test)]
mod specialized_wave_radial_contract {
    use super::*;
    use openapp_geo::Rect;
    #[test]
    fn specialized_wave_dial_tiny_ring_stays_in_allocation() {
        for n in [0.0, 1.0, 2.0, 4.0] {
            let b = Rect::new(17.0, 23.0, n, n);
            let (center, radius) = Dial::geometry(b);
            assert!(
                radius >= 0.0 && radius * 2.0 <= n,
                "ring radius {radius} exceeds {n}px box"
            );
            assert_eq!(center, Point::new(17.0 + n * 0.5, 23.0 + n * 0.5));
        }
    }
    #[test]
    fn specialized_wave_dial_normal_ring_translates() {
        let (a, ra) = Dial::geometry(Rect::new(0.0, 0.0, 80.0, 60.0));
        let (b, rb) = Dial::geometry(Rect::new(17.0, 23.0, 80.0, 60.0));
        assert_eq!(ra, rb);
        assert_eq!(b, Point::new(a.x + 17.0, a.y + 23.0));
        assert!(ra > 0.0 && ra < 30.0);
    }
}

impl openapp_style::Styleable for Dial {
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
