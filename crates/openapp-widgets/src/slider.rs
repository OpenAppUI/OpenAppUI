//! [`Slider`] — a numeric value-selection control driven by drag.
//!
//! Shared styling targets the thumb: background, border, shadow and outline.
//! Padding changes the content reservation. Circular primary surfaces reject
//! corner-radius declarations, and ranges reject persistent selected styling.
//! Stock pointer slots add a Primary-ground wash; focus uses the shared outline.
//! Explicit primary-part fields override the shared property/state defaults.
//!
//! `Slider` is a signal-backed interactive leaf control built on the same
//! controls paint preamble [`Button`](crate::Button) /
//! [`Checkbox`](crate::Checkbox) / [`RadioGroup`](crate::RadioGroup) /
//! [`Switch`](crate::Switch) use.
//!
//! # State model (state lives in signals)
//!
//! The numeric position is held in a **caller-owned** [`SignalBinding<f32>`]
//! handle, **not** an `f32`/`Cell<f32>` widget field — all three trait
//! methods take `&self` and the widget never mutates its own position
//! field: state lives in signals, not widget fields. [`Slider::new`] stores
//! that handle; the rendered thumb position is a **pure function** of
//! `value.get()` mapped onto the current [`range`](Slider::range) (default
//! `0.0..=1.0` until `.range(min, max)` sets it).
//!
//! A drag or keyboard step does NOT mutate the widget; it writes the bound
//! `Signal<f32>` (a copy signal). The
//! write marks the subscribing subtree paint-dirty through the existing
//! bidirectional subscription index — the same `Signal write → repaint`
//! seam the Switch / RadioGroup siblings ride; there is no `Cell<T>` +
//! repaint bandage. The bound Signal receives the **post-clamp,
//! post-quantize** value — the Signal write IS the change notification
//! (observe the Signal with an `effect`).
//!
//! ## `range` / `step` / `ticks` quantization
//!
//! - [`range(min, max)`](Slider::range) defines the value domain;
//!   every write lands inside `[min, max]`.
//! - [`step(step)`](Slider::step) quantizes drag/keyboard deltas
//!   to multiples of `step` measured from `min`. A non-positive step (or no
//!   `.step()` call) leaves the value continuous (drag) / uses a default
//!   minor step (keyboard).
//! - [`ticks(Vec<f32>)`](Slider::ticks) marks discrete reference
//!   positions painted along the track.
//! - [`show_value(bool)`](Slider::show_value) toggles the rendered
//!   numeric readout.
//! - [`orientation(Orientation)`](Slider::orientation) selects the
//!   Horizontal (default) vs Vertical track layout — the shared, crate-root
//!   [`Orientation`], NOT a slider-private copy.
//!
//! # Interaction
//!
//! - **Pointer (numeric drag).** A `MouseDown` inside the track begins a
//!   drag and immediately jumps the value to the pressed position (the
//!   standard slider track-click). `MouseMove` while the drag is owned maps
//!   the cursor's position along the track to a value in `[min, max]`,
//!   quantizes by `step`, and writes the bound signal;
//!   `MouseUp` ends the drag. The handler returns
//!   [`EventResult::Handled`](openapp_widget::EventResult) while the drag is
//!   owned so the event does not bubble.
//! - **Keyboard.** When focused ([`Widget::is_focusable`] is `true`),
//!   Arrow keys step the value by `step` (Right/Up increase, Left/Down
//!   decrease); Home/End jump to `min`/`max`. Focus is acquired via the
//!   standard left-click `request_focus` path. A
//!   keyboard adjustment writes the same bound signal as a drag.
//!
//! # Accessibility — reuses the existing `AxRole::Slider`
//!
//! `Slider` publishes [`openapp_a11y::AxRole::Slider`] (which already
//! exists — `openapp-a11y/src/lib.rs:105`, doc-commented "Slider control
//! over a numeric range" — and already maps to `accesskit::Role::Slider` at
//! `openapp-a11y/src/lib.rs:264`); it needs no role of its own.
//! The node's `value` field carries the current numeric value (plus its
//! `min`/`max` bounds) as a human-readable string so VoiceOver announces
//! the position.
//!
//! # Construct
//!
//! Via [`Slider::new`], or the `slider()` free fn that wraps it.
//!
//! ```ignore
//! use openapp_widgets::{Slider, Orientation};
//! use openapp_signals::Signal;
//!
//! let volume = Signal::new(0.5);
//! Slider::new(volume)
//!     .range(0.0, 1.0)
//!     .step(0.1)
//!     .ticks(vec![0.0, 0.25, 0.5, 0.75, 1.0])
//!     .show_value(true)
//!     .orientation(Orientation::Horizontal);
//! ```

use crate::control_geometry::LinearTrack as SliderGeometry;
use openapp_signals::SignalBinding;
#[cfg(any(test, feature = "__test-support"))]
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Alignment, Insets, Size};
use openapp_paint::{Paint, Paragraph, ParagraphPlacement as _, TextBox};
use openapp_platform::Key;

// Phase 4.6 (P4.6.5) — Slider's numeric position lives in a caller-owned
// `Signal<f32>` per ARCH §3.2 (state in signals, not widget fields).
#[cfg(test)]
use openapp_signals::Signal;

use openapp_widget::{
    DiscStyle, EventCtx, EventResult, FillStyle, MaybeSignal, PaintCtx, Renderable, SurfaceStyle,
    UiEvent, Widget,
};

// Phase 4.6 (D6 BINDING) — consume the single shared, crate-root
// `Orientation` enum (exported by P4.6.0); NOT a slider-private copy
// (avoids a divergent per-widget enum — AC#9).
use crate::Orientation;

/// A numeric value-selection control driven by drag.
///
/// The numeric position is signal-backed (caller-owned [`SignalBinding<f32>`],
/// bound via [`Self::new`]); the widget holds the
/// signal handle, not an `f32` field, and all trait methods take `&self`.
/// See the module docs for the state model, the `range`/`step`/
/// `ticks` quantization, the pointer/keyboard interaction, the shared
/// [`Orientation`] layout, and the `AxRole::Slider` a11y publish.
///
/// Construct via [`Slider::new`]:
///
/// ```ignore
/// use openapp_widgets::Slider;
/// use openapp_signals::Signal;
///
/// let v = Signal::new(0.5);
/// let s = Slider::new(v).range(0.0, 10.0).step(0.5).show_value(true);
/// ```
pub struct Slider {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    slots: openapp_style::StyleSlots<openapp_style::StyleProps>,
    sizing: openapp_widget::LayoutStyle,
    /// focus-outline — the retained outline reach (armed + last painted
    /// ring) `paint_overflow` reads, so partial repaint draws AND erases it.
    effects: openapp_widget::SurfacePaintState,
    /// The numeric position. State lives in a
    /// caller-owned `Signal<f32>`, NOT an `f32`/`Cell<f32>` widget field.
    /// This is the single source of truth — `paint()` reads it (the thumb
    /// position) and `handle()` writes the dragged/stepped value back to it,
    /// so any other reader of the same signal observes each change.
    value: SignalBinding<f32>,

    /// Inclusive value domain `[min, max]` (set by
    /// `.range(min, max)`). Default `0.0..=1.0` until `.range()` overrides
    /// it. Every drag/keyboard write is clamped into this domain.
    min: f32,
    /// See [`Self::min`]. Default `1.0`.
    max: f32,

    /// Quantization step (`.step(step)`). Drag /
    /// keyboard deltas snap to multiples of `step` measured from `min`. A
    /// non-positive value (the `0.0` default — no `.step()` call) means the
    /// drag value is continuous; the keyboard arm then uses a default minor
    /// step ([`DEFAULT_KEYBOARD_STEP_FRAC`] of the range).
    step: f32,

    /// Discrete reference positions painted as tick marks along the track
    /// (`.ticks(Vec<f32>)`). Empty by default
    /// (no ticks painted). Pure paint metadata.
    ticks: Vec<f32>,

    /// Whether to paint the numeric readout beside the track
    /// (`.show_value(bool)`). Default `false`.
    show_value: bool,

    /// The track axis (`.orientation(..)`,
    /// `// Horizontal, Vertical`). The shared, crate-root [`Orientation`]
    /// NOT a slider-private copy. Default [`Orientation::Horizontal`]
    /// (the shared enum's own default; horizontal sliders are the common
    /// case).
    orientation: Orientation,

    // ── Per-paint scratch — interior-mutable so the `&self` `paint`/
    //    `handle` bodies can read/write it (ARCH §3.2). ──
    /// Read-only access to the runtime-owned committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,

    /// Whether a pointer drag is currently owned by this slider. Set on a
    /// `MouseDown` inside the track, cleared on `MouseUp`. While `true`,
    /// `MouseMove` maps the cursor to a value and writes the signal.
    /// The shared adjustment gesture keeps the held target until release or cancellation.
    drag: crate::adjustment_gesture::AdjustmentGesture<(), f32>,

    /// The numeric-readout reserve (logical px) the MOST RECENT paint
    /// subtracted from the main axis before laying out the track — i.e.
    /// `computed.font_size * 3.5` when `show_value` is set (the
    /// accessibility-cascaded font size, so this tracks any text-scale pref),
    /// else `0.0`. Cached here at paint time alongside [`Self::geometry_bounds`]
    /// so the drag-position mapping ([`Self::drag_to`], an `&self` `handle`
    /// path with no `PaintCtx`/`ComputedStyle`) reconstructs the SAME track
    /// rectangle paint drew — the single source of truth for the track
    /// geometry, via [`crate::control_geometry::LinearTrack::horizontal`]. Default `0.0` (no paint yet).
    prepared_track: Rc<openapp_widget::PreparedGeometry<SliderGeometry>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,

    /// Whether the slider is disabled (`.disabled(..)`), the
    /// `impl Into<MaybeSignal<bool>>` builder mirroring `Checkbox::is_disabled`
    /// (checkbox.rs:153) / `Switch`. Default `MaybeSignal::value(false)`.
    ///
    /// Consumed by all three disabled-state paths, mirroring the
    /// Checkbox/Switch contract:
    ///   (C1, paint) the runtime produces the arena DISABLED bit from it
    ///       so the disabled dim reaches the accent pixel;
    ///   (C2, handle) `Slider::handle` gates on `self.is_disabled.get()` (an
    ///       `if self.is_disabled.get() { return EventResult::Ignored; }`
    ///       early-return) so a disabled slider ignores drag + keyboard; and
    ///   (a11y) `Slider::accessibility` sets `AxState.disabled =
    ///       self.is_disabled.get()` so AT clients announce "unavailable".
    is_disabled: MaybeSignal<bool>,

    /// An explicit format locale (`.locale(..)`, static), else the
    /// app's format locale, live — the readout and the spoken value.
    locale: Option<crate::Locale>,

    /// **CARD B6 — the PARTS axis.** Per-part SURFACE overrides for the three
    /// filled-box parts a slider paints. Each defaults to an all-unset
    /// [`SurfaceStyle`] (the identity), so a slider with no part override
    /// resolves every field to its token-driven default and paints
    /// byte-identically to pre-B6. Set via [`Self::track_style`] /
    /// [`Self::track_fill_style`] / [`Self::thumb_style`]. Resolution per part
    /// is `override > default` (base-only; state-within-part is deferred).
    track: SurfaceStyle,
    /// The FILLED ("value so far") track segment. SURFACE. See [`Self::track`].
    track_fill: SurfaceStyle,
    /// The draggable thumb. SURFACE. See [`Self::track`].
    thumb: SurfaceStyle,
}

/// The fraction of the track length one Arrow keypress advances the value
/// when no explicit `.step()` is set (a default "minor step"). Matches the
/// common 1/100-of-range convention for a continuous slider.
const DEFAULT_KEYBOARD_STEP_FRAC: f32 = 0.01;

/// The track's thickness (the short axis), in logical pixels. Pure geometry
/// — no inlined color.
const TRACK_THICKNESS: f32 = 4.0;

/// The thumb's diameter, in logical pixels.
const THUMB_DIAMETER: f32 = 16.0;

/// Padding around the track so the thumb does not clip the widget edge, in
/// logical pixels. Equal to half the thumb so a thumb at `min`/`max` stays
/// fully inside the bounds.
const TRACK_PAD: f32 = THUMB_DIAMETER * 0.5;

// ── Verbatim `docs/WIDGETS.md` §8 Public API (L350-356) ──
//
// The builder surface reproduced here character-for-character (modulo
// whitespace) — the contract the c47 source-presence guard
// (`spec_red_widgets-catalog-controls_4.rs:c47_slider_builder_api_present`)
// pins. Every signature below is implemented verbatim by the `impl Slider`
// block that follows:
//
//   pub fn new (value : Signal<f32>) -> Self;
//   pub fn range (self , min : f32 , max : f32) -> Self;
//   pub fn step (self , step : f32) -> Self;
//   (on_change deleted — owner ruling #1: the bound Signal IS the change channel)
//   pub fn ticks (self , ticks : Vec < f32 >) -> Self;
//   pub fn show_value (self , show : bool) -> Self;
//   pub fn orientation (self , orientation : Orientation) -> Self;
/// Default Slider intrinsic track length (the main axis), in logical
/// pixels: the length when the parent gives none, clamped to a narrower
/// available extent; a stretching parent fills the track (a default,
/// not a cap).
const DEFAULT_TRACK_LEN: f32 = 160.0;

/// **The intrinsic size (shared free fn).** The slider's
/// intrinsic: the `DEFAULT_TRACK_LEN` (+ optional readout reserve) main axis
/// CLAMPED to the proposed main extent, × the thumb-or-line-box cross axis.
/// Theme-derived (cross axis + readout reserve scale with
/// `font_size`/`line_height`). The main axis tracks the available extent
/// like a fill (`c.constrain` clamps the default DOWN), so `main_proposed`
/// is the proposed MAIN extent (`None` ⇒ the un-clamped default). Used by
/// both `Renderable::layout` (which passes `None`, then `c.constrain`s) and
/// the `measure_context` closure (which passes the resolved main extent),
/// so the live measure and the first-class style source never drift — no
/// duplicated geometry.
fn slider_intrinsic(
    orientation: Orientation,
    readout: f32,
    font_size: f32,
    line_height: f32,
    main_proposed: Option<f32>,
) -> Size {
    let line_h = font_size * line_height;

    let cross = THUMB_DIAMETER.max(line_h);
    match orientation {
        Orientation::Horizontal => {
            let main = DEFAULT_TRACK_LEN + readout;
            Size {
                width: main_proposed.map_or(main, |w| w.min(main)),
                height: cross,
            }
        }
        Orientation::Vertical => {
            let main = DEFAULT_TRACK_LEN;
            Size {
                width: cross + readout,
                height: main_proposed.map_or(main, |h| h.min(main)),
            }
        }
    }
}

/// House free fn — equivalent to [`Slider::new`]. Shipped per the house
/// free-fn convention (every shipped `openapp-widgets` widget ships a lowercase
/// free fn next to `Type::new`).
pub fn slider(value: impl Into<SignalBinding<f32>>) -> Slider {
    let value: SignalBinding<f32> = value.into();
    Slider::new(value)
}

impl Slider {
    fn track_geometry(&self) -> SliderGeometry {
        self.prepared_track
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
    }

    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }

    fn readout_reserve(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        Self::readout_for(
            self.show_value,
            crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step),
            theme,
            &crate::numeric_domain::format_locale(&self.locale),
        )
    }
    fn readout_for(
        show_value: bool,
        domain: crate::numeric_domain::NumericDomain,
        theme: &openapp_style::ComputedStyle,
        locale: &crate::Locale,
    ) -> f32 {
        if show_value {
            domain
                .ends()
                .into_iter()
                .map(|v| {
                    crate::typography::label_size(
                        theme,
                        &domain.readout(v, locale),
                        theme.font_size,
                    )
                    .width
                        + 8.0
                })
                .fold(theme.font_size * 3.5, f32::max)
        } else {
            0.0
        }
    }

    /// Construct a `Slider` bound to the caller-owned `value` signal.
    ///
    /// The supplied signal IS the source of truth: `paint()` reads it (the
    /// thumb position) and `handle()` writes the dragged/stepped value back
    /// to it. The default domain is `0.0..=1.0`; set it via [`Self::range`].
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
            ticks: Vec::new(),
            show_value: false,
            orientation: Orientation::Horizontal,
            geometry_bounds: Default::default(),
            drag: Default::default(),
            prepared_track: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            is_disabled: MaybeSignal::value(false),
            locale: None,
            // GAPS G14 — no AT-name override by default (slider announces value).
            // CARD B6 — no part overrides by default (identity → token defaults).
            track: SurfaceStyle::new(),
            track_fill: SurfaceStyle::new(),
            thumb: SurfaceStyle::new(),
        }
    }

    /// **CARD B6 — style the UNFILLED track segment (the strip right of / above
    /// the thumb, and the tick notches).** Takes a [`FillStyle`] (the FILL
    /// kind — a filled box with no content inset: `background`,
    /// `corner_radius`, `border`, `shadow`). A slider track carries no text, so
    /// it cannot be handed a font size, and a fixed-thickness strip has no
    /// inner content box, so it cannot be handed a padding (insetting it would
    /// drift paint from the drag hit-test — the `menu_chrome` `panel.padding`
    /// precedent): both are compile errors, by kind. Only the fields you set
    /// deviate from the token default. Consuming-self builder.
    pub fn track_style(mut self, style: FillStyle) -> Self {
        self.track = style.into();
        self
    }

    /// **CARD B6 — style the FILLED track segment** (the "value so far" fill,
    /// left of / below the thumb). [`FillStyle`] (FILL). See
    /// [`Self::track_style`].
    pub fn track_fill_style(mut self, style: FillStyle) -> Self {
        self.track_fill = style.into();
        self
    }

    /// **CARD B6 — style the draggable thumb.** [`DiscStyle`] (DISC: the thumb
    /// is a fixed disk with no content box, so it has no `corner_radius` and no
    /// `padding`). `background` recolors the knob; `shadow` casts a drop shadow
    /// under it; `border` strokes its silhouette. See [`Self::track_style`].
    pub fn thumb_style(mut self, style: DiscStyle) -> Self {
        self.thumb = style.into();
        self
    }

    /// Set the disabled state (`impl Into<MaybeSignal<bool>>`,
    /// static or reactive), mirroring `Checkbox::disabled` (checkbox.rs:235) /
    /// `Switch::disabled`. A disabled slider paints dimmed (the runtime composites it at the theme's `disabled_opacity`) and
    /// ignores pointer drag + keyboard adjustment.
    ///
    /// Three consumers read it (paint poll, `handle` gate, and
    /// `AxState.disabled` carry) — see the `is_disabled` field doc.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Set the inclusive value domain `[min, max]`. Every drag /
    /// keyboard write is clamped into this domain. If
    /// `min > max` the two are swapped so the domain is always well-ordered.
    ///
    /// **Finiteness-SSOT (rs-03 slider-family sweep).** A non-finite bound
    /// (`NaN`/`±Inf`) would poison `fraction_of`'s `span = max - min` and
    /// paint NaN thumb-center coordinates into the painter (the same class the
    /// `RangeSlider::range` builder guards). Mirroring the finiteness hardening
    /// in openapp-style/openapp-layout, when EITHER bound is non-finite the
    /// call falls back to the default `0.0..=1.0` domain.
    pub fn range(self, min: f32, max: f32) -> Self {
        let (lo, hi) = crate::numeric_domain::ordered_range(min, max);
        Self {
            min: lo,
            max: hi,
            ..self
        }
    }

    /// Pin an EXPLICIT, STATIC locale for the readout and the spoken value
    /// (NumberField's rule): it wins over the format locale and does
    /// not track it. Without it the slider follows the app's format locale live.
    pub fn locale(mut self, locale: crate::Locale) -> Self {
        self.locale = Some(locale);
        self
    }

    /// Set the quantization step. Drag /
    /// keyboard deltas snap to multiples of `step` measured from `min`. A
    /// non-positive `step` leaves the drag value continuous (and the
    /// keyboard arm uses a default minor step).
    pub fn step(self, step: f32) -> Self {
        Self { step, ..self }
    }

    /// Set the discrete tick-mark reference positions painted along the
    /// track. Pure paint metadata; does not by
    /// itself change the snap policy (that is [`Self::step`]).
    pub fn ticks(self, ticks: Vec<f32>) -> Self {
        Self { ticks, ..self }
    }

    /// Toggle the rendered numeric readout beside the track. Default `false`.
    pub fn show_value(self, show: bool) -> Self {
        Self {
            show_value: show,
            ..self
        }
    }

    /// Set the track axis. The shared,
    /// crate-root [`Orientation`] — `Horizontal` (the default) lays the
    /// track left-to-right; `Vertical` lays it top-to-bottom.
    pub fn orientation(self, orientation: Orientation) -> Self {
        Self {
            orientation,
            ..self
        }
    }

    /// Resolve a raw value through the shared finite-domain quantization policy.
    fn clamp_quantize(&self, raw: f32) -> f32 {
        crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step).quantize(raw)
    }

    /// Write `value` (already clamped/quantized via [`Self::clamp_quantize`]
    /// by the caller) to the bound signal — but only
    /// when it actually differs from the current value (avoids a spurious
    /// signal write on a no-op drag/key). Shared by the drag
    /// and keyboard arms of [`Widget::handle`].
    ///
    /// **Load-bearing.** The `self.value.set_if_changed(value)` write below is the real
    /// mechanism the drag-write + keyboard-step behavioral tests assert
    /// (mirroring the Switch / RadioGroup precedent).
    fn write_value(&self, value: f32) {
        // `peek` (non-subscribing) for the current-value compare — paint
        // already registers the repaint edge via `value.get()`; the write
        // path must not register a spurious subscription. A no-op write is
        // skipped so observers only see a real change.
        if self.value.peek() == value {
            return;
        }
        self.drag.write(&self.value, value);
    }

    /// Map a window-local pointer position to a clamped+quantized value
    /// using the cached track geometry, then [`Self::write_value`] it. The
    /// fraction along the track (0 at `min`, 1 at `max`) is read off the
    /// orientation axis; Vertical inverts (top = `max`, bottom = `min`) per
    /// the screen-coordinate convention. Shared by the `MouseDown`
    /// track-click and the `MouseMove` drag arms.
    ///
    /// **`show_value` geometry parity (latent-bug fix).** The Horizontal arm
    /// reconstructs the track via [`crate::control_geometry::LinearTrack::horizontal`] using the
    /// prepared track geometry preparation recorded — so the travel it maps against
    /// is the SAME shortened track paint drew (`bounds.width - readout_reserve
    /// - 2*TRACK_PAD`), NOT the full width. Previously `drag_to` omitted the
    /// readout reserve, so with `.show_value(true)` a click on the painted
    /// thumb landed on a different value than the thumb depicted.
    fn drag_to(&self, pos: SpacePoint<Local>) {
        let geometry = self.track_geometry();
        let frac = geometry.fraction(self.orientation, pos);
        let raw =
            crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step).value_at(frac);
        let resolved = self.clamp_quantize(raw);
        self.write_value(resolved);
    }

    /// Step the value by `delta_steps` quantization steps (the keyboard
    /// Arrow arm). Uses `.step` when set, else a default minor step
    /// ([`DEFAULT_KEYBOARD_STEP_FRAC`] of the range). The result is clamped
    /// then quantized via [`Self::clamp_quantize`] and written via
    /// [`Self::write_value`]. `delta_steps` is `+1` (increase) / `-1`
    /// (decrease).
    fn step_by(&self, delta_steps: i32) {
        let step = crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step)
            .key_step(DEFAULT_KEYBOARD_STEP_FRAC);
        let current = self.value.peek();
        let raw = current + (delta_steps as f32) * step;
        let resolved = self.clamp_quantize(raw);
        self.write_value(resolved);
    }

    /// Jump directly to an absolute value (Home → `min`, End → `max`),
    /// clamped+quantized and written via the shared path.
    fn jump_to(&self, raw: f32) {
        let resolved = self.clamp_quantize(raw);
        self.write_value(resolved);
    }

    /// Resolve the painted fraction through the shared finite-domain policy.
    fn fraction_of(&self, value: f32) -> f32 {
        crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step).fraction(value)
    }

    /// Test-only: the cached bounds from the most recent paint pass. Lets
    /// the drag behavioral test compute an in-track click point without
    /// standing up the full layout pipeline twice.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn cached_bounds_for_test(&self) -> SpaceRect<Committed> {
        self.geometry_bounds.peek().unwrap_or_default()
    }

    /// Test-only: drive a pointer drag-to-position through the SAME
    /// production `drag_to` path the `MouseDown`/`MouseMove` arms use
    /// (maps the position → clamp+quantize → writes the signal + fires
    /// the value). Lets the round-trip tests assert the
    /// mapping without the dispatch pipeline (mirrors
    /// `RadioGroup::select_for_test`). The caller must paint first so the
    /// cached bounds are populated.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn drag_to_for_test(&self, pos: SpacePoint<Committed>) {
        self.drag_to(self.geometry_bounds.to_local(pos));
    }

    /// Test-only: drive a keyboard step through the production `step_by`
    /// path. `delta_steps` is `+1` (increase) / `-1` (decrease).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn step_by_for_test(&self, delta_steps: i32) {
        self.step_by(delta_steps);
    }
}

impl Renderable for Slider {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: SpaceRect<Committed>) {
        // Cache the painted bounds so `handle`'s drag-position mapping can
        // translate a window-local cursor into a value (the
        // `ScrollArea::last_bounds` pattern).

        let style = self.paint_style(ctx);

        // Geometry: the track runs along the orientation axis, inset by
        // TRACK_PAD at each end so the thumb stays fully inside the bounds.
        // The readout (when shown) sits past the track on the cross axis.
        let geometry = self.track_geometry();
        if geometry.radius <= 0.0 {
            return;
        }
        let thumb_diameter = geometry.radius * 2.0;
        let track_thickness = TRACK_THICKNESS.min(thumb_diameter);
        let readout_reserve = geometry.readout;
        let thumb_center = crate::prepared_paint::point(
            ctx,
            &self.geometry_bounds,
            self.prepared_track.is_reactive(),
            geometry.point(self.orientation, style.frac),
        );
        let track_cross_center = match self.orientation {
            Orientation::Horizontal => thumb_center.y,
            Orientation::Vertical => thumb_center.x,
        };
        let track = SliderTrack {
            geometry,
            cross_center: track_cross_center,
            thickness: track_thickness,
            thumb_center,
            thumb_diameter,
            radius: geometry.radius,
            readout_reserve,
        };
        self.paint_fill(ctx, &track, &style);
        self.paint_mark(ctx, &track, &style);
        self.paint_ring(ctx, &track, &style);
        if self.show_value {
            self.paint_label(ctx, bounds, &track, &style);
        }
    }
}

/// The slider paint body's resolved cascade (one per paint).
struct SliderPaintStyle {
    /// The bound value (read once, subscribing) and its track fraction.
    current: f32,
    frac: f32,
    /// The stock pack (the ring's armed reach reads it).
    fallback: openapp_style::StyleSlots,
    computed: openapp_style::ComputedStyle,
    fill_paint: Paint,
    surface_paint: Paint,
    /// The readout's ink (the cascaded foreground).
    accent: openapp_paint::Color,
}

/// The slider's placed track for one paint.
#[derive(Clone, Copy)]
struct SliderTrack {
    geometry: SliderGeometry,
    cross_center: f32,
    thickness: f32,
    thumb_center: SpacePoint<Committed>,
    thumb_diameter: f32,
    radius: f32,
    readout_reserve: f32,
}

// Card `w3-28c` — the layers `Renderable::paint` runs, in order (the
// paint-body convention: style → fill → mark → ring → label).
impl Slider {
    /// The paint body's cascade (the paint-body convention's
    /// `paint_style`). OWNS the paint SUBSCRIPTIONS (the pseudo bits, the
    /// prefs through the resolver, `value`, the two track parts'
    /// backgrounds) and the ONE slot resolution.
    fn paint_style(&self, ctx: &PaintCtx<'_>) -> SliderPaintStyle {
        // ── Paint-body preamble (ARCH §8.4.1) ── the runtime produces
        // `pseudo::DISABLED` before paint (card w3-05: the own `.disabled(..)`
        // input OR a disabled ancestor), so this body only READS the bits.
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);

        // P3.7b M1 — read accessibility prefs through P3.6's auto-tracking
        // pipeline. `.get()` (NOT `.peek()`) registers the paint-only edge
        // so a prefs write re-cascades this widget on the next frame.

        // §3.2 read-tracking — read the numeric position via the subscribing
        // `get()` so the widget auto-subscribes; a write (in `handle`, or
        // caller-driven two-way binding) marks this widget paint-dirty. THIS
        // is the load-bearing controlled-binding read: the thumb position
        // reflects `value.get()`.
        let current = self.value.get();
        let frac = self.fraction_of(current);

        // Colors read the cascaded theme (ARCH §8.4.1) — NEVER inlined
        // literals. `cascade_with_accessibility` so the track/readout sizes
        // scale with the user's accessibility text-scale pref (the same M1
        // contract Button/Switch honor).
        let fallback = openapp_style::defaults::slider_slots(ctx.app_theme());
        let computed = crate::range_style::resolve(
            &ctx.theme,
            &self.slots,
            &fallback,
            crate::range_style::states(psr),
        );

        // Card A (finding S6) — the filled ("played") track, the unfilled
        // track/ticks, and the thumb adopt the RESOLVED per-slider sub-theme
        // the runtime threads onto `ctx.app_theme().slider` — the SAME
        // first-class channel `Button::paint` reads via
        // `ctx.app_theme().buttons.<variant>` (`SliderTheme` was a
        // landed-but-dead public type until this card revived it). Cloned out
        // of the resolved `Theme` (mirroring `button_palette_for`) so the
        // borrow ends before the `&mut ctx.painter` fills below.
        //
        // Each `SliderTheme` field is a `Style` whose `.background` is a
        // `Paint`; [`slider_style_color`] extracts its solid `Color`. A
        // non-solid (gradient/image) or absent sub-theme background FALLS BACK
        // to today's cascade-derived color (never panics):
        //   * filled track + thumb → the cascaded FOREGROUND `computed.color`
        //     (the pre-S6 `accent`);
        //   * unfilled track + ticks → the cascaded background if it is an
        //     opaque solid, else the luminance-contrast of the foreground (so
        //     the track reads against the fill regardless of the cascade-root's
        //     transparent default).
        // CARD B1 — the slider's three token-default colors are computed inline
        // (the retired `SliderTheme` baked these palette CONSTANTS, so byte-
        // identity keeps them here rather than following a role): filled track +
        // thumb = system-blue for the mode, unfilled track = the neutral
        // secondary fill. `derived_surface` stays the cascade-derived halo color
        // the knob lays under itself (used below, S6).
        // CARD B2 — token reads, zero mode logic: the filled track + thumb are
        // the brand accent (the `primary` role — byte-identical to the retired
        // `SYSTEM_BLUE_PRIMARY_{LIGHT,DARK}` branch), the unfilled track is the
        // neutral control fill (`defaults::neutral_fill` — the `secondary`
        // role).
        let slider_fill_default = ctx.app_theme().primary;
        let slider_track_default = openapp_style::defaults::neutral_fill(ctx.app_theme());
        // ── CARD B6 — PARTS axis resolution: token default → part override. ──
        // The TOKEN DEFAULT for each part's fill is the exact pre-B6 color
        // (the SliderTheme projection, else the cascade fallback). The part
        // override (`SurfaceStyle::background`) layers on top through
        // `resolve_background`, a subscribing read: a bound background signal
        // repaints THIS slider. With no override each `resolve_*` yields the
        // default byte-for-byte, so an un-styled slider is pixel-identical to
        // pre-B6. The disabled dim is not painted here: the runtime composites
        // the whole node at the theme's `disabled_opacity` (card w3-03), so
        // every override — solid, gradient or image — dims by the same factor.
        let fill_default = slider_fill_default;
        let fill_paint = self
            .track_fill
            .resolve_background(Paint::Solid(fill_default), ctx.app_theme());
        let surface_default = slider_track_default;
        let surface_paint = self
            .track
            .resolve_background(Paint::Solid(surface_default), ctx.app_theme());

        // The two track strips are CAPSULES by default (w3-02: one spelling,
        // `Rect::capsule_radius`); `SurfaceStyle::corner_radius` on the
        // corresponding part overrides it. Each part's optional shadow / border
        // chrome is painted by the shared `SurfaceStyle::paint_box` /
        // `paint_disc_*` (an unset part adds no op). Reading the capsule off the
        // track rect rather than off `TRACK_THICKNESS` also keeps the strip a
        // capsule when a small thumb thins it (`track_thickness` below).
        // The numeric readout is TEXT (the accessible value label), not track
        // chrome — it keeps the cascaded foreground so it stays legible on the
        // themed background (unchanged from pre-S6). NEVER an inlined literal.
        let accent = computed.ink(ctx.app_theme());
        SliderPaintStyle {
            current,
            frac,
            fallback,
            computed,
            fill_paint,
            surface_paint,
            accent,
        }
    }

    /// `paint_fill`: the unfilled strip, the filled portion up
    /// to the thumb (the load-bearing `frac`), then the tick notches.
    fn paint_fill(&self, ctx: &mut PaintCtx<'_>, track: &SliderTrack, style: &SliderPaintStyle) {
        let SliderPaintStyle {
            frac,
            ref fill_paint,
            ref surface_paint,
            ..
        } = *style;
        let geometry = track.geometry;
        let track_thickness = track.thickness;
        let rail = crate::prepared_paint::visual_rect(
            ctx,
            &self.geometry_bounds,
            self.prepared_track.is_reactive(),
            geometry.interval(self.orientation, 0.0, 1.0, track_thickness),
        );
        let filled = crate::prepared_paint::visual_rect(
            ctx,
            &self.geometry_bounds,
            self.prepared_track.is_reactive(),
            geometry.interval(self.orientation, 0.0, frac, track_thickness),
        );
        let radius = rail.capsule_radius();
        self.track.paint_box(ctx, rail, surface_paint, radius);
        self.track_fill.paint_box(ctx, filled, fill_paint, radius);

        // Tick marks — small surface-colored notches at each documented tick
        // position. Pure paint metadata (`docs/WIDGETS.md` §8 L354).
        for &t in &self.ticks {
            let tf = self.fraction_of(t);
            let center = crate::prepared_paint::point(
                ctx,
                &self.geometry_bounds,
                self.prepared_track.is_reactive(),
                geometry.point(self.orientation, tf),
            );
            ctx.painter.fill_circle(
                center,
                (track_thickness * 0.6).min(track.radius),
                surface_paint,
            );
        }
    }

    /// The thumb is the primary surface; the old separation halo is its
    /// stock border, overridden through the same axis as every other border.
    ///
    /// `paint_mark`: the thumb disc (its styled surface).
    fn paint_mark(&self, ctx: &mut PaintCtx<'_>, track: &SliderTrack, style: &SliderPaintStyle) {
        let computed = &style.computed;
        let thumb_center = track.thumb_center;
        let thumb_diameter = track.thumb_diameter;
        let thumb_r = thumb_diameter * 0.5;
        let thumb_box = crate::range_style::disc(thumb_center, thumb_r);
        self.effects.paint_styled_surface(
            ctx,
            thumb_box,
            thumb_r,
            &crate::range_style::surface(computed, &self.thumb, ctx.app_theme()),
        );
    }

    /// `paint_ring`: the resolved outline around the thumb.
    fn paint_ring(&self, ctx: &mut PaintCtx<'_>, track: &SliderTrack, style: &SliderPaintStyle) {
        let computed = &style.computed;
        let fallback = &style.fallback;
        let thumb_r = track.thumb_diameter * 0.5;
        let thumb_box = crate::range_style::disc(track.thumb_center, thumb_r);
        self.effects.paint_outline(
            ctx,
            thumb_box,
            thumb_r,
            computed.outline(ctx.app_theme()),
            openapp_style::armed_outline_reach(&self.slots, fallback),
        );
    }

    /// Numeric readout (when enabled) — painted past the track on the
    /// cross axis. Subscribing to nothing new; the value was read above.
    ///
    /// `paint_label`: the numeric readout beside the track.
    fn paint_label(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: SpaceRect<Committed>,
        track: &SliderTrack,
        style: &SliderPaintStyle,
    ) {
        let SliderPaintStyle {
            current,
            ref computed,
            accent,
            ..
        } = *style;
        let SliderTrack {
            cross_center: track_cross_center,
            thumb_diameter,
            readout_reserve,
            ..
        } = *track;
        let domain = crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step);
        let label = domain.readout(current, &crate::numeric_domain::format_locale(&self.locale));
        let paragraph = crate::typography::paragraph(
            computed,
            ctx.direction,
            &label,
            computed.font_size,
            accent,
        );
        let intr = paragraph.intrinsic_size();
        // The readout's line box matches the layout pass's reserved row
        // (`ctx.theme.font_size * ctx.theme.line_height`): center the
        // glyph run inside that themed line box so the text sits on the
        // same baseline grid the cascade dictates (the Switch sibling's
        // `computed.font_size * ctx.theme.line_height` precedent). This is
        // the load-bearing `ctx.theme.*` read for this themed-text paint
        // body — the readout is real user-facing UI colored from the
        // cascaded `accent`, not theme-blind decoration.
        let line_box = computed.font_size * ctx.theme.line_height;
        // The readout's band: the reserve beside the track (horizontal)
        // or the widget's own height beside the thumb (vertical). The
        // paragraph centres its cap band in it.
        let content = crate::range_style::padding(&ctx.theme, &self.slots).content_rect(bounds);
        let band = match self.orientation {
            Orientation::Horizontal => SpaceRect::<Committed> {
                origin: SpacePoint::<Committed>::new(
                    content.origin.x + content.size.width - readout_reserve,
                    track_cross_center - line_box * 0.5,
                ),
                size: Size {
                    width: readout_reserve,
                    height: line_box,
                },
            },
            Orientation::Vertical => SpaceRect::<Committed> {
                origin: SpacePoint::<Committed>::new(
                    content.origin.x + thumb_diameter + 2.0,
                    bounds.origin.y,
                ),
                size: Size {
                    width: intr.width,
                    height: bounds.size.height,
                },
            },
        };
        let band = crate::prepared_paint::visual_rect(
            ctx,
            &self.geometry_bounds,
            self.prepared_track.is_reactive(),
            crate::prepared_paint::visual(
                ctx,
                &self.geometry_bounds,
                self.prepared_track.is_reactive(),
                crate::prepared_paint::to_local_rect(
                    ctx,
                    &self.geometry_bounds,
                    self.prepared_track.is_reactive(),
                    content,
                ),
                crate::prepared_paint::to_local_rect(
                    ctx,
                    &self.geometry_bounds,
                    self.prepared_track.is_reactive(),
                    band,
                ),
            ),
        );
        let origin = paragraph.origin_in(
            band,
            TextBox::CapBand,
            match self.orientation {
                Orientation::Horizontal => Alignment::Center,
                Orientation::Vertical if ctx.direction.is_rtl() => Alignment::CenterRight,
                Orientation::Vertical => Alignment::CenterLeft,
            },
        );
        ctx.painter.draw_paragraph(&paragraph, origin);
    }
}

impl openapp_widget::Sizable for Slider {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Slider {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for Slider {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Slider {
    fn apply_ax_value(&self, action: openapp_a11y::AxValueAction) {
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

impl Widget for Slider {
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
            &openapp_style::defaults::slider_slots(theme),
            crate::pseudo_state_paint::selected_states(state, false),
        )
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if ctx.detached_frame().is_some() {
            let fallback = openapp_style::defaults::slider_slots(ctx.app_theme);
            let computed = crate::range_style::resolve(
                ctx.theme,
                &self.slots,
                &fallback,
                crate::range_style::states(crate::pseudo_state_paint::read_pseudo_state_geometry(
                    ctx,
                )),
            );
            let readout = self.readout_reserve(&computed);
            let bounds =
                crate::range_style::padding(ctx.theme, &self.slots).content_rect(SpaceRect::<
                    Local,
                > {
                    origin: SpacePoint::ZERO,
                    size: bounds.size,
                });
            let geometry = match self.orientation {
                Orientation::Horizontal => SliderGeometry::horizontal_in_direction(
                    bounds,
                    readout,
                    2.0 * TRACK_PAD,
                    ctx.direction,
                ),
                Orientation::Vertical => SliderGeometry::vertical_in_direction(
                    bounds,
                    readout,
                    2.0 * TRACK_PAD,
                    ctx.direction,
                ),
            };
            self.prepared_track.set_detached(geometry);
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let slots = self.slots.clone();
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = Rc::clone(&self.geometry_evaluations);
        let (show_value, orientation) = (self.show_value, self.orientation);
        let domain = crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step);
        let locale = self.locale.clone();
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
                            let app_theme = inputs.app_theme()?;
                            inputs.direction()?;
                            let state = inputs.pseudo_state()?;
                            let fallback = openapp_style::defaults::slider_slots(&app_theme);
                            let computed = crate::range_style::resolve(
                                &style,
                                &slots,
                                &fallback,
                                crate::pseudo_state_paint::selected_states(state, false),
                            );
                            let readout = Self::readout_for(
                                show_value,
                                domain,
                                &computed,
                                &crate::numeric_domain::format_locale(&locale),
                            );
                            Some(match orientation {
                                Orientation::Horizontal => SliderGeometry::horizontal(
                                    bounds,
                                    readout,
                                    2.0 * TRACK_PAD,
                                    &inputs,
                                ),
                                Orientation::Vertical => SliderGeometry::vertical(
                                    bounds,
                                    readout,
                                    2.0 * TRACK_PAD,
                                    &inputs,
                                ),
                            })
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

    /// A cancelled held press (PointerCancelled, focus loss, a
    /// positionless release, …) ends the drag without a value write.
    fn cancel_pointer_gesture(&self) {
        self.drag.cancel();
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // ARCH §8.4 — a disabled slider never adjusts. P4.12 — the
        // `.disabled()` builder (§8 surface) now gates `handle`: a single
        // early-return at the TOP (before `match event`) covers MouseDown,
        // MouseMove-while-dragging, MouseUp, AND every KeyDown arm, so a
        // disabled slider ignores both pointer drag and keyboard adjustment.
        // Mirrors `Checkbox::handle` (checkbox.rs:537-538). The explicit
        // The shared gesture below owns an enabled drag.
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
                if self.track_geometry().radius <= 0.0 {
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
            // Keyboard adjustment on the focused slider — Arrow keys step by
            // `.step` (horizontal arrows follow visual direction; Up increases); Home/End jump
            // to min/max. Writes the same bound signal as a drag.
            UiEvent::KeyDown { key, .. } => {
                match (if matches!(self.orientation, Orientation::Horizontal) {
                    ctx.direction()
                } else {
                    openapp_geo::LayoutDirection::Ltr
                })
                .horizontal_key(key)
                {
                    Key::ArrowRight | Key::ArrowUp => {
                        self.step_by(1);
                        EventResult::Handled
                    }
                    Key::ArrowLeft | Key::ArrowDown => {
                        self.step_by(-1);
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
        "Slider"
    }

    /// **DAMAGE-COMPLETE (bug #16) — the focus-ring paint-overflow outset.**
    /// The keyboard focus ring traces the THUMB, which reaches the bounds edge
    /// at `frac = 0` / `1`, so the ring overhangs the committed bounds. The
    /// retained outline reach (armed with the stock ring every frame, unioned
    /// with the ring painted last frame — `SurfacePaintState::paint_outline`)
    /// re-covers the ring band on every focus change, so a blur never leaves
    /// a stale ring fragment under partial repaint.
    fn paint_overflow(&self) -> Insets {
        crate::range_style::overflow(
            &[&self.effects],
            &self.slots,
            &[&self.thumb, &self.track, &self.track_fill],
        )
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> Insets {
        crate::range_style::overflow(
            &[&self.effects],
            &self.slots,
            &[&self.thumb, &self.track, &self.track_fill],
        )
    }

    /// The slider's main-axis track tracks
    /// the available extent (the `DEFAULT_TRACK_LEN` default clamped), so it
    /// is width-DEPENDENT (for the default Horizontal orientation) and
    /// sources its first-class connected-tree size from a `width→Size`
    /// closure returning `Self::slider_intrinsic`.
    /// The closure's arg is the proposed WIDTH: for a Horizontal slider that
    /// IS the main axis (clamp the default to it); for a Vertical slider the
    /// width is the CROSS axis (the main is height, not exposed to the
    /// measure closure), so the main stays the un-clamped default — matching
    /// `c.constrain` when the parent is tall enough. Replaces the
    /// capture-from-bridge channel.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let padding = crate::range_style::padding(theme, &self.slots);
        // The value is drawn in the user's text size. A slider without one keeps
        // the height of its theme.
        let written = openapp_style::resolve_style_slots_for_layout(
            theme,
            &self.slots,
            &openapp_style::StyleSlots::default(),
            openapp_style::AccessibilityPreferences::signal().get(),
            openapp_style::PseudoStates::default(),
        );
        let theme = if self.show_value { &written } else { theme };
        let font_size = theme.font_size;
        let line_height = theme.line_height;
        let readout = self.readout_reserve(theme);
        let orientation = self.orientation;
        // The width arg is the proposed MAIN extent ONLY for a Horizontal
        // slider; for a Vertical slider the width is the CROSS axis (its main
        // is height, not exposed here), so pass `None` (un-clamped default).
        let horizontal = matches!(orientation, Orientation::Horizontal);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                {
                    let main_proposed = if horizontal {
                        width.map(|w| (w - padding.horizontal()).max(0.0))
                    } else {
                        None
                    };
                    padding.expand(slider_intrinsic(
                        orientation,
                        readout,
                        font_size,
                        line_height,
                        main_proposed,
                    ))
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    /// Slider consents to keyboard activation — Arrow/Home/End on a focused
    /// Slider drive the runtime's transition arm (visual) AND reach
    /// [`Widget::handle`]'s KeyDown arm (the numeric step). Same
    /// activation-consent contract as [`crate::Switch`] /
    /// [`crate::RadioGroup`].
    fn activates_on_space_enter(&self) -> bool {
        true
    }

    /// AccessKit accessibility node. Publishes the
    /// EXISTING [`openapp_a11y::AxRole::Slider`] (NO new role variant, NO
    /// `openapp-a11y` edit — `AxRole::Slider` already exists at
    /// `openapp-a11y/src/lib.rs:105` and maps to `accesskit::Role::Slider`
    /// at `:264`) with:
    /// - the current numeric value + its `min`/`max` bounds published as the
    ///   node's `value` string (so VoiceOver announces the position), and
    /// - the disabled flag via `AxState.disabled` (the arena DISABLED bit is
    ///   read in `paint`; the published flag mirrors any caller/ancestor
    ///   disable).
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
        // Publish the value with its bounds so the AT layer has the
        // value-now / value-min / value-max triple (announced as the slider
        // position). The string is a human-readable rendering of the same
        // numeric value the visual paints.
        let locale = crate::numeric_domain::format_locale(&self.locale);
        let domain = crate::numeric_domain::NumericDomain::new(self.min, self.max, self.step);
        let value_str = crate::collection_a11y::ranged_readout(
            domain.readout(current, &locale),
            domain.readout(self.min, &locale),
            domain.readout(self.max, &locale),
        );
        // P4.9.3 / ax-num-5 — publish the navigable numeric range in
        // ADDITION to the human-readable `value` string above, so VoiceOver
        // can announce increment/decrement + percent (not just opaque text).
        // `step == 0.0` is the "continuous slider" sentinel (no `.step()`
        // call) → `step: None`. AP#18: removing this `numeric` population (or
        // the translator's numeric branch) re-REDs the slider numeric witness.
        let numeric = crate::numeric_domain::numeric_ax(
            current as f64,
            self.min as f64,
            self.max as f64,
            self.step as f64,
        );
        let state = openapp_widget::AxState::default()
            .with_numeric(Some(numeric))
            // P4.12 a11y carry — publish the disabled flag so AT clients
            // announce a `.disabled(true)` slider as "unavailable". Mirrors
            // `Checkbox::accessibility` (checkbox.rs:612). AP#18: reverting
            // this field set back to the `..default()` rest (so `disabled`
            // defaults to false) re-REDs the slider ax-carry witness.
            .with_disabled(self.is_disabled.get());
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Slider)
                // Unnamed unless declared (`Accessible::accessibility_label`, folded
                // by the runtime) — it announces via `value`.
                .with_name(None)
                .with_value(Some(value_str))
                .with_state(state),
        )
    }
}

impl openapp_style::Styleable for Slider {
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
    crate::numeric_characterization::numeric_characterization!(|| Slider::new(Signal::new(0.0)));
}
