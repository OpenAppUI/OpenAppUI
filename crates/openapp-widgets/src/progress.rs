//! [`ProgressBar`] and [`ProgressSpinner`] — the two progress indicators.
//!
//! `ProgressBar` and `ProgressSpinner` are **decorative, non-interactive
//! leaf** widgets built on the same controls paint preamble
//! [`Button`](crate::Button) / [`Switch`](crate::Switch) /
//! [`Slider`](crate::Slider) use. Being non-interactive leaves, they consume only the **paint**
//! half of that preamble — their colours are theme ROLES (the
//! fill / arc `defaults::indicator`, the track `defaults::track`); they have no
//! pseudo-states of their own and only READ the runtime's DISABLED bit (set
//! when an ancestor container is disabled).
//!
//! # State model (state lives in signals)
//!
//! [`ProgressBar`] is a `Renderable`-only leaf (all
//! three trait methods take `&self`; state lives in signals, not widget
//! fields). Its ONE value — a [`Progress`] (a fraction, or indeterminate)
//! — is read from a **caller-owned** `Signal<f32>` or
//! `Signal<Progress>` bound via [`ProgressBar::new`] — NOT an
//! `f32`/`Cell<f32>` widget field. The builder-set parts / `bar_height`
//! are the only other state; the widget struct carries
//! no mutable runtime state of its own beyond the interior-mutable
//! animation handle (the indeterminate sweep / spinner rotation), which is
//! lazily constructed at paint time inside the runtime's animation scope.
//!
//! ## Determinate bind + the `0.0..=1.0` clamp
//!
//! [`ProgressBar::new(progress)`](ProgressBar::new) stores the
//! `Signal<f32>`. The paint body reads `progress.get()` (the subscribing
//! read), which auto-tracks a paint-dirty subscription edge (the bidirectional
//! subscription index): a write to the `progress` signal marks the bar
//! paint-dirty and the next frame re-paints the fill at the new fraction. The
//! read value is **clamped to `0.0..=1.0`**; out-of-range inputs saturate
//! (`< 0.0` → empty, `> 1.0` → full) rather than overflowing the track. The
//! fill width is `clamp(progress, 0.0, 1.0) * track_width`.
//!
//! ## Indeterminate sweep + the spinner rotation — the shared tick driver
//!
//! A bar reading [`Progress::Indeterminate`] renders an animated sweep instead
//! of a fill, and returns to the fill when its signal reads a fraction again. Both the indeterminate sweep and the
//! [`ProgressSpinner`] rotation consume the existing **`Animated<T>` tick
//! driver** (`crates/openapp-widget/src/animation.rs:448`
//! `pub struct Animated<T: Lerp>`, driven by `Runtime::advance_animations`,
//! `crates/openapp-widget/src/runtime.rs:1124`) — the SAME tick driver, not
//! a per-widget ad-hoc clock. Each primitive owns a `phase` `Animated<f32>`
//! that loops `0.0 → 1.0`; the paint body re-arms the loop (via
//! `animate_to(1.0)` after the cycle completes) so the sweep / rotation runs
//! continuously, and reads the current phase to compute the sweep x-offset /
//! rotation angle. Transforms are permitted on leaf widgets (spinners,
//! decorative rotations), so the indeterminate sweep and the spinner
//! rotation are within the leaf-transform rules.
//!
//! Pause-on-occluded / pause-on-power inherit transparently: the phase is a
//! vanilla `Animated<f32>` ticked ONLY by `Runtime::advance_animations`,
//! which short-circuits while occluded / power-paused (`runtime.rs:1124`).
//!
//! # Keyboard / pointer interaction — NONE
//!
//! A progress indicator is a non-interactive status display: it neither
//! takes focus nor responds to pointer or keyboard events. Both primitives
//! rely on the default [`Widget::handle`](openapp_widget::Widget::handle)
//! (returns [`EventResult::Ignored`]) and `is_focusable() == false` (the same
//! decorative-leaf shape [`Divider`](crate::Divider) / [`Spacer`](crate::Spacer)
//! use). Contrast
//! with [`Slider`](crate::Slider) — the sibling numeric-drag primitive in
//! this family — which IS interactive; ProgressBar deliberately is not.
//!
//! # Accessibility — `AxRole::ProgressIndicator`
//!
//! [`ProgressBar`] publishes an accessibility node carrying the
//! [`openapp_a11y::AxRole::ProgressIndicator`] role. The determinate bar
//! publishes the fraction as the navigable numeric range
//! (`value`/`min=0.0`/`max=1.0`, continuous
//! `step: None`) plus a human-readable `"NN%"` readout string, so VoiceOver
//! announces e.g. "42%"; the indeterminate bar publishes a busy indicator
//! (role only, `numeric: None`, `value` = the catalog's busy word). UNCONDITIONAL — the Slider
//! pattern, no opt-in builder — so a bare `ProgressBar::new(..)` is AT-visible.
//! The override reads the fraction via `self.progress.peek()` (the
//! non-subscribing read; the paint-side `progress.get()` already owns the
//! repaint edge, and the framework's `accessibility_dirty` propagation
//! republishes on change — mirrors `Slider::accessibility`). [`ProgressSpinner`]
//! publishes no accessibility node; the bar is the accessible progress
//! surface.
//!
//! # Construct
//!
//! Via [`ProgressBar::new`] (or the `progress_bar` free fn) /
//! [`ProgressSpinner::new`] (or `progress_spinner`).
//!
//! ```ignore
//! use openapp_widgets::{Progress, ProgressBar, ProgressSpinner};
//! use openapp_widget::{RingStyle, SurfaceStyle};
//! use openapp_paint::{Color, Paint};
//! use openapp_signals::{ReadSignal, Signal};
//!
//! let pct = Signal::new(0.4);
//! let green = Color::rgb(0x2E, 0x7D, 0x32);
//! ProgressBar::new(pct)
//!     .fill_style(SurfaceStyle::new().background(Paint::Solid(green)))
//!     .bar_height(6.0);
//! ProgressBar::new(Signal::new(Progress::Indeterminate));
//! ProgressSpinner::new().size(24.0).arc_style(RingStyle::new().color(green));
//! ```

use std::cell::RefCell;
use std::time::Duration;

use openapp_geo::Size;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint, Path, PathBuilder, Stroke, StrokeCap, StrokeJoin};
use openapp_widget::animation::{animated, Animated, Easing};

// Phase 4.6 (P4.6.6) — ProgressBar's determinate fraction lives in a
// caller-owned `Signal<f32>` per ARCH §3.2 (state in signals, not widget
// fields).
use openapp_signals::{ReadSignal, Signal};

use openapp_widget::{HairlineStyle, PaintCtx, Renderable, RingStyle, SurfaceStyle, Widget};

// ── Shared geometry constants (pure geometry — no inlined color) ──

/// Default ProgressBar track height (the short axis), in logical pixels,
/// when `.height()` is not called. A slim macOS-HIG-style bar.
const DEFAULT_BAR_HEIGHT: f32 = 4.0;

/// Default ProgressBar intrinsic track length (the main axis), in logical
/// pixels: the length when the parent gives none, clamped to a narrower
/// available width; a stretching parent fills the bar (a default,
/// not a cap).
const DEFAULT_BAR_LENGTH: f32 = 200.0;

/// **Width-dependent intrinsic.** The ProgressBar's
/// width-DEPENDENT intrinsic: the configured `height` × a track width that
/// is the `DEFAULT_BAR_LENGTH` default CLAMPED to the proposed width
/// (`Some(w) ⇒ w.min(DEFAULT)`; `None`/max-content ⇒ the un-clamped
/// `DEFAULT`). This reproduces `c.constrain(Size{DEFAULT, height})` —
/// `c.constrain` clamps the 200-px default DOWN to a narrower content box,
/// exactly what the connected solve's resolved-width measure does. Shared by
/// `Renderable::layout` and the `measure_context` closure so the live
/// measure and the first-class style source never drift.
fn progressbar_intrinsic(height: f32, width: Option<f32>) -> Size {
    Size {
        width: match width {
            Some(w) => w.min(DEFAULT_BAR_LENGTH),
            None => DEFAULT_BAR_LENGTH,
        },
        height,
    }
}

/// Default ProgressSpinner diameter, in logical pixels, when `.size()` is
/// not called.
const DEFAULT_SPINNER_SIZE: f32 = 20.0;

/// The fraction of the track the indeterminate sweep segment occupies.
const INDETERMINATE_SWEEP_FRAC: f32 = 0.3;

/// One full cycle of the indeterminate sweep / the spinner rotation. A
/// single `phase` lap `0.0 → 1.0` over this duration; the paint body
/// re-arms the lap so the animation loops continuously.
const ANIMATION_PERIOD: Duration = Duration::from_millis(1200);

/// The fraction of the ring the spinner's rotating head arc spans (270° —
/// the classic stroked-arc spinner; the remaining quarter shows the faint
/// track through the gap).
const SPINNER_HEAD_SWEEP_FRAC: f32 = 0.75;

/// Build a circular-arc [`Path`] centered at `center`: `sweep` radians
/// starting from `start` (standard math angles, radians, y-down screen
/// space), as cubic Béziers — one segment per quarter turn, control points
/// at the `k = 4/3·tan(θ/4)` tangent constant (the standard arc
/// approximation, max radial error ≈ 0.03% per quarter). A full `TAU`
/// sweep yields the track circle; the rotating head passes its
/// phase-derived `start`.
fn arc_path(center: Point, radius: f32, start: f32, sweep: f32) -> Path {
    let segments = ((sweep.abs() / std::f32::consts::FRAC_PI_2).ceil() as usize).max(1);
    let seg = sweep / segments as f32;
    let k = 4.0 / 3.0 * (seg / 4.0).tan();
    let point_at = |a: f32| Point::new(center.x + radius * a.cos(), center.y + radius * a.sin());
    let mut builder = PathBuilder::new().move_to(point_at(start));
    let mut a0 = start;
    for _ in 0..segments {
        let a1 = a0 + seg;
        let p0 = point_at(a0);
        let p1 = point_at(a1);
        // Unit tangents at the endpoints, scaled by k·radius. The sign of
        // `k` follows `seg`, so a negative sweep bends the right way too.
        let c1 = Point::new(p0.x - k * radius * a0.sin(), p0.y + k * radius * a0.cos());
        let c2 = Point::new(p1.x + k * radius * a1.sin(), p1.y - k * radius * a1.cos());
        builder = builder.cubic_to(c1, c2, p1);
        a0 = a1;
    }
    builder.build()
}

// ─────────────────────────────────────────────────────────────────────────
// ProgressBar
// ─────────────────────────────────────────────────────────────────────────

/// A horizontal progress bar.
///
/// A **decorative / non-interactive leaf**: it renders the current progress
/// fraction (determinate) or an animated sweep (indeterminate) and takes no
/// pointer / keyboard input. The determinate fraction is signal-backed
/// (caller-owned [`Signal<f32>`], bound via [`Self::new`]);
/// the widget holds the signal handle, not an `f32`
/// field, and all trait methods take `&self`. See the module docs
/// for the state model, the `0.0..=1.0` clamp, the indeterminate sweep on
/// the shared tick driver, and the accessibility node.
///
/// Construct via [`ProgressBar::new`]:
///
/// ```ignore
/// use openapp_widgets::{Progress, ProgressBar};
/// use openapp_signals::Signal;
///
/// let pct = Signal::new(0.5);
/// let bar = ProgressBar::new(pct).bar_height(6.0);
/// let busy = ProgressBar::new(Signal::new(Progress::Indeterminate));
/// ```
pub struct ProgressBar {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// The bar's ONE value: [`Progress::Fraction`] in
    /// `0.0..=1.0` or [`Progress::Indeterminate`], read from a caller-owned
    /// signal (not an `f32` widget field). `paint()`
    /// reads it (the subscribing `get()`): a fraction is clamped and filled,
    /// indeterminate runs the sweep. Bound to a `Signal<f32>` the bar is
    /// always determinate; bound to a `Signal<Progress>` it switches live.
    progress: ProgressValue,

    /// **progress-parts — the unfilled TRACK part** ([`SurfaceStyle`]). Unset
    /// (the default) = the track derives from the resolved FILL at a whisper
    /// of its alpha (legible on any surface), a pill of the bar's height.
    track: SurfaceStyle,
    /// **progress-parts — the FILL part** ([`SurfaceStyle`]): the determinate
    /// fill and the indeterminate sweep. Unset = the derived progress indicator, a pill of the bar's height.
    fill: SurfaceStyle,

    /// Track height (the short axis) in logical pixels
    /// (`.height(f32)`). Default [`DEFAULT_BAR_HEIGHT`].
    height: f32,

    /// Interior-mutable indeterminate-sweep phase — a `phase` `Animated<f32>`
    /// looping `0.0 → 1.0` over [`ANIMATION_PERIOD`], lazily constructed at
    /// the first indeterminate paint inside the runtime's animation scope,
    /// then re-armed each completed lap so the sweep
    /// runs continuously. `RefCell` per the framework's interior-mutability
    /// discipline (`paint` is `&self`). `None` until the first
    /// indeterminate paint (a determinate bar never constructs it). The
    /// rotation rides `Runtime::advance_animations` — NOT a custom
    /// clock.
    sweep: RefCell<Option<Animated<f32>>>,
}

// ── Verbatim `docs/WIDGETS.md` §9 ProgressBar Public API (L375-380) ──
//
// The builder surface reproduced here character-for-character (modulo
// whitespace) — the contract the c48 source-presence guard
// (`spec_red_widgets-catalog-controls_4.rs:c48_progress_bar_struct_exists`)
// pins. Card `w7-11`: the bar's value is ONE `Progress` (the static
// `indeterminate()` builder is gone), so c48 pins `pub enum Progress {`.
//
//   pub fn new (progress : impl Into<ProgressValue>) -> Self;  // Signal<f32> | Signal<Progress>
//   pub enum Progress { Indeterminate, Fraction(f32) }
//   pub fn bar_height (self , height : f32) -> Self;  // A5: renamed from `height`
//                                                     // to free `.height()` for
//                                                     // the Sizable trait default
/// House free fn — equivalent to [`ProgressBar::new`]. Shipped per the house
/// free-fn convention.
pub fn progress_bar(progress: impl Into<ProgressValue>) -> ProgressBar {
    ProgressBar::new(progress)
}

/// The value a [`ProgressBar`] shows: a fraction of the work
/// done, or "busy, amount unknown". ONE value — the bar never holds a
/// fraction beside a separate indeterminate flag.
///
/// (A bar has no on/off, so its third state is a sum with the fraction,
/// not a `TriState`.)
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Progress {
    /// Busy with no known amount — the animated sweep.
    Indeterminate,
    /// The fraction done, read in `0.0..=1.0` (out-of-range and non-finite
    /// values saturate at paint / publish time).
    Fraction(f32),
}

impl From<f32> for Progress {
    fn from(fraction: f32) -> Self {
        Progress::Fraction(fraction)
    }
}

/// What a [`ProgressBar`] is bound to: a plain fraction signal (always
/// determinate — every existing `Signal<f32>` site) or a [`Progress`] signal
/// (switches between determinate and indeterminate live).
#[derive(Clone)]
#[non_exhaustive]
pub enum ProgressValue {
    /// A fraction signal: the bar is always [`Progress::Fraction`].
    Fraction(ReadSignal<f32>),
    /// A [`Progress`] signal.
    Progress(ReadSignal<Progress>),
}

impl ProgressValue {
    /// The subscribing read (paint).
    fn get(&self) -> Progress {
        match self {
            ProgressValue::Fraction(f) => Progress::Fraction(f.get()),
            ProgressValue::Progress(p) => p.get(),
        }
    }

    /// The non-subscribing read (accessibility).
    fn peek(&self) -> Progress {
        match self {
            ProgressValue::Fraction(f) => Progress::Fraction(f.peek()),
            ProgressValue::Progress(p) => p.peek(),
        }
    }
}

impl From<ReadSignal<f32>> for ProgressValue {
    fn from(s: ReadSignal<f32>) -> Self {
        ProgressValue::Fraction(s)
    }
}

impl From<&ReadSignal<f32>> for ProgressValue {
    fn from(s: &ReadSignal<f32>) -> Self {
        ProgressValue::Fraction(s.clone())
    }
}

impl From<Signal<f32>> for ProgressValue {
    fn from(s: Signal<f32>) -> Self {
        ProgressValue::Fraction(s.into())
    }
}

impl From<&Signal<f32>> for ProgressValue {
    fn from(s: &Signal<f32>) -> Self {
        ProgressValue::Fraction(s.into())
    }
}

impl From<ReadSignal<Progress>> for ProgressValue {
    fn from(s: ReadSignal<Progress>) -> Self {
        ProgressValue::Progress(s)
    }
}

impl From<&ReadSignal<Progress>> for ProgressValue {
    fn from(s: &ReadSignal<Progress>) -> Self {
        ProgressValue::Progress(s.clone())
    }
}

impl From<Signal<Progress>> for ProgressValue {
    fn from(s: Signal<Progress>) -> Self {
        ProgressValue::Progress(s.into())
    }
}

impl From<&Signal<Progress>> for ProgressValue {
    fn from(s: &Signal<Progress>) -> Self {
        ProgressValue::Progress(s.into())
    }
}

impl ProgressBar {
    /// Construct a `ProgressBar` bound to the caller-owned `progress` — a
    /// `Signal<f32>` fraction in `0.0..=1.0` (always determinate) or a
    /// `Signal<`[`Progress`]`>` (determinate or indeterminate, live).
    ///
    /// The supplied signal IS the source of truth: `paint()` reads it and
    /// renders the fill at `clamp(fraction, 0.0, 1.0) * track_width`, or the
    /// sweep when it reads [`Progress::Indeterminate`]. Out-of-range values
    /// saturate (empty / full) rather than overflowing the track.
    pub fn new(progress: impl Into<ProgressValue>) -> Self {
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            progress: progress.into(),
            track: SurfaceStyle::new(),
            fill: SurfaceStyle::new(),
            height: DEFAULT_BAR_HEIGHT,
            sweep: RefCell::new(None),
            // GAPS G14 — no AT-name override by default (announces the readout).
        }
    }

    /// **progress-parts — style the unfilled TRACK.** A [`SurfaceStyle`]
    /// part: `background` recolors the rail (a bound `Signal<Paint>` repaints
    /// the bar), `corner_radius` replaces the pill, `border` / `shadow` add
    /// chrome. Unset parts keep the default look: the track derives from the
    /// resolved fill. Padding is layout, not a part property.
    pub fn track_style(mut self, style: SurfaceStyle) -> Self {
        self.track = style;
        self
    }

    /// **progress-parts — style the FILL** (the determinate fill and the
    /// indeterminate sweep). A [`SurfaceStyle`] part; unset `background` = the
    /// [`openapp_style::defaults::indicator`] role. See [`Self::track_style`].
    pub fn fill_style(mut self, style: SurfaceStyle) -> Self {
        self.fill = style;
        self
    }

    /// Set the track height (the short axis) in logical pixels.
    /// Default `DEFAULT_BAR_HEIGHT`.
    ///
    /// `bar_height` is the INK's height: the box follows the parent
    /// (a stretching row makes it taller), and the bar paints centred in it at
    /// this height.
    pub fn bar_height(self, height: f32) -> Self {
        Self { height, ..self }
    }

    /// The current indeterminate sweep offset in `0.0..=1.0` (the fraction
    /// of a full lap completed). Reads the lazily-constructed phase signal;
    /// `0.0` before the first indeterminate paint constructs it. Used by
    /// `paint` to place the sweep segment and (in tests) to witness the
    /// advancing animation.
    fn sweep_offset(&self) -> f32 {
        match self.sweep.borrow().as_ref() {
            Some(anim) => wrap_phase(anim.value_signal().get()),
            None => 0.0,
        }
    }

    /// Lazily construct + re-arm the indeterminate sweep phase. Mirrors the
    /// `SegmentedControl` / `DisclosureGroup` lazy-`Animated` pattern:
    /// `animated()` requires the active animation scope (present at
    /// layout/paint time — the runtime drives those inside its animation
    /// scope). On the first call it constructs the phase at `0.0` and
    /// kicks `animate_to(1.0)`; on each subsequent call, once the lap has
    /// completed (`!is_animating()`), it snaps back to `0.0` and re-kicks —
    /// so the sweep loops continuously on the shared tick driver.
    fn ensure_sweep(&self) {
        let mut slot = self.sweep.borrow_mut();
        match slot.as_ref() {
            None => {
                let anim = animated::<f32>(0.0, ANIMATION_PERIOD, Easing::Linear);
                anim.animate_to(1.0);
                *slot = Some(anim);
            }
            Some(anim) => {
                if !anim.is_animating() {
                    // Lap complete — restart from 0.0 for the next lap.
                    anim.snap_to(0.0);
                    anim.animate_to(1.0);
                }
            }
        }
    }

    // ── Test-support accessors (mirror Slider/SegmentedControl `_for_test`) ──

    /// Test-only: the current indeterminate sweep offset (`0.0..=1.0`).
    /// Lets the indeterminate-tick behavioral test witness the advancing
    /// sweep without standing up the full paint geometry.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn sweep_offset_for_test(&self) -> f32 {
        self.sweep_offset()
    }

    /// Test-only: whether the indeterminate phase is currently animating.
    /// `false` before the first indeterminate paint (no phase yet).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn is_animating_for_test(&self) -> bool {
        self.sweep
            .borrow()
            .as_ref()
            .map(|a| a.is_animating())
            .unwrap_or(false)
    }

    /// Test-only: whether the bar is in indeterminate mode.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn is_indeterminate_for_test(&self) -> bool {
        self.progress.peek() == Progress::Indeterminate
    }
}

impl Renderable for ProgressBar {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // ── P3.7b canonical paint-body preamble (ARCH §8.4.1 / L2634) ──
        // ProgressBar is a NON-INTERACTIVE leaf with no `.disabled()`
        // builder. Inside a disabled container it dims in the runtime's state
        // layer at the subtree root (card w3-03), so the body paints undimmed;
        // it neither writes nor reads the DISABLED bit (the
        // `poll_disabled(id, false)` that stood here cleared an inherited
        // disable every frame — card w3-05).

        // Colors read the theme's roles (ARCH §8.4.1) — NEVER inlined
        // literals.

        // The FILL part (the filled portion / the indeterminate sweep): its
        // background override, else the derived progress indicator ink.
        let accent = openapp_style::defaults::indicator(ctx.app_theme());
        let fill = self
            .fill
            .resolve_background(Paint::Solid(accent), ctx.app_theme());
        // The TRACK part over its stock, which derives from the RESOLVED fill
        // One track derivation preserves indicator contrast across the
        // ring's ground set; an explicit track override replaces it.
        let track = self.track.resolve_background(
            Paint::Solid(openapp_style::defaults::track(
                openapp_paint::solid_of(&fill).unwrap_or(accent),
                ctx.app_theme(),
            )),
            ctx.app_theme(),
        );

        // Track geometry: a full-width rounded strip `self.height` px tall,
        // vertically centered in the bounds.
        let mut track_rect = bounds
            .split_edge(openapp_geo::RectEdge::Top, self.height, 0.0)
            .0;
        let offset = openapp_geo::Alignment::Center.resolve_clamped(bounds.size, track_rect.size);
        track_rect.origin.y += offset.y;
        let track_h = track_rect.size.height;
        let track_w = track_rect.size.width;
        let track_y = track_rect.origin.y;
        if track_h <= 0.0 || track_w <= 0.0 {
            return;
        }
        let radius = track_rect.capsule_radius();
        // Unfilled track (the full strip) through the shared part painter: an
        // unset part is one `fill_rrect` (the height/color test witness).
        self.track.paint_box(ctx, track_rect, &track, radius);

        let value = self.progress.get();
        if let Progress::Fraction(p) = value {
            // ── Determinate fill — width = clamp(progress, 0, 1) ×
            // track_width. The subscribing `progress.get()` above registers
            // the paint-dirty edge; the clamp saturates out-of-range inputs. ──
            // RTP-2 (phase6.6 airtight): finitize NaN/±Inf BEFORE the clamp so
            // the paint read saturates a non-finite fraction to 0.0, symmetric
            // with the accessibility read above (a bare `.clamp` is a no-op on
            // NaN). Not strictly required for correctness here (the `fill_w >
            // 0.0` gate already suppresses the draw for a NaN width), but it
            // restores the documented saturate contract and keeps the two reads
            // in lockstep.
            let frac = if p.is_finite() {
                p.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let fill_w = frac * track_w;
            if fill_w > 0.0 {
                let edge = if ctx.direction.is_rtl() {
                    openapp_geo::RectEdge::Right
                } else {
                    openapp_geo::RectEdge::Left
                };
                let fill_rect = track_rect.split_edge(edge, fill_w, 0.0).0;
                self.fill.paint_box(ctx, fill_rect, &fill, radius);
            }
        } else {
            // ── Indeterminate sweep — an animated segment that slides
            // left→right on the P3.5 `Animated<T>` tick driver. ──
            self.ensure_sweep();
            let offset = self.sweep_offset();
            let seg_w = (track_w * INDETERMINATE_SWEEP_FRAC).max(1.0);
            // Slide the segment from fully off-left to fully off-right as
            // `offset` runs 0→1, so the whole travel is `track_w + seg_w`.
            let travel = track_w + seg_w;
            let seg_x = bounds.origin.x - seg_w + offset * travel;
            // Clip the segment to the track so it does not paint past the
            // bar ends.
            let seg_left = seg_x.max(bounds.origin.x);
            let seg_right = (seg_x + seg_w).min(bounds.origin.x + track_w);
            let seg_visible_w = (seg_right - seg_left).max(0.0);
            if seg_visible_w > 0.0 {
                let seg_rect = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(
                        if ctx.direction.is_rtl() {
                            bounds.origin.x + track_w - (seg_left - bounds.origin.x) - seg_visible_w
                        } else {
                            seg_left
                        },
                        track_y,
                    ),
                    size: Size {
                        width: seg_visible_w,
                        height: track_h,
                    },
                };
                self.fill.paint_box(ctx, seg_rect, &fill, radius);
            }
        }
    }
}

impl openapp_widget::Sizable for ProgressBar {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl ProgressBar {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for ProgressBar {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for ProgressBar {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "ProgressBar"
    }

    /// **Width-dependent.** The ProgressBar's track width tracks
    /// the available width (the `DEFAULT_BAR_LENGTH` default clamped to the
    /// proposed width), so it is width-DEPENDENT and sources its first-class
    /// connected-tree size from a `width→Size` closure
    /// that returns `progressbar_intrinsic` at the RESOLVED width. The height is the
    /// theme-independent configured `self.height`.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let height = self.height;
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = { progressbar_intrinsic(height, width) };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    /// AccessKit accessibility node. Publishes the
    /// net-new [`openapp_a11y::AxRole::ProgressIndicator`] role with the
    /// determinate fraction as the navigable numeric range
    /// (`value`/`min=0.0`/`max=1.0`, `step: None` — continuous) plus a
    /// human-readable percent readout string, so VoiceOver announces e.g.
    /// "42%". UNCONDITIONAL (the Slider pattern — no opt-in builder); the
    /// indeterminate branch publishes a busy indicator (role only,
    /// `numeric: None`, value = the catalog's `progress-busy-readout`).
    ///
    /// Non-subscribing read (`peek`) — the paint-side `progress.get()` already
    /// registers the repaint edge; the framework's `accessibility_dirty`
    /// propagation republishes the node when the fraction changes (mirrors
    /// `Slider::accessibility`, `slider.rs:855-893`).
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        let p = match self.progress.peek() {
            Progress::Fraction(p) => p,
            // Busy indicator — AT-meaningful, but no determinate fraction;
            // `numeric: None` so AT never announces a
            // misleading determinate value for a busy bar.
            Progress::Indeterminate => {
                return Some(
                    openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::ProgressIndicator)
                        // GAPS G14 — an explicit `.accessibility_label(..)` names the
                        // bar; else unnamed (it announces via `value`), unchanged.
                        .with_name(None)
                        // Heat 1 / U6-9 — the catalog's word.
                        .with_value(Some(crate::collection_a11y::ax_readout(
                            crate::bundled_i18n::tr!("progress-busy-readout"),
                        ))),
                );
            }
        };
        // RTP-2 (phase6.6 airtight): a bare `.clamp(0.0, 1.0)` is a NO-OP on a
        // NaN fraction (`f32::clamp` compares, and every NaN comparison is
        // false), so a non-finite value would round-trip into the AccessKit
        // numeric value (`fraction_as_f64(NaN) == f64::NAN`) while the percent
        // readout collapses NaN to "0%" (`(NaN * 100.0).round() as i32 == 0`) —
        // a divergent AT announcement plus an unguarded non-finite f64 reaching
        // `accesskit::Node::set_numeric_value`. Finitize-then-clamp at the
        // producer (the house finiteness-SSOT idiom: the `is_finite` fallback at
        // `text.rs:576` line_height, the RangeSlider `ordered_clamped` NaN guard)
        // so the numeric value is finite (0.0) AND consistent with the "0%"
        // readout.
        let frac = if p.is_finite() {
            p.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let numeric = openapp_widget::AxNumeric::default()
            // continuous (the WIDGETS.md §9 0.0..=1.0 range)
            // Publish the determinate fraction as the navigable numeric value.
            // Convert through the f32 shortest-decimal round-trip
            // (`fraction_as_f64`) rather than a raw `as f64` widening: the raw
            // cast carries the f32 quantization error into f64 (e.g.
            // `0.42_f32 as f64 == 0.41999998688697815_f64`), which would
            // publish a value an AT client reads as 0.4199…, NOT the fraction
            // the developer set. The shortest-decimal conversion preserves the
            // intended fraction (`0.42`), which is the genuine semantic value a
            // progress indicator announces. The percent string below is a
            // separate human-readable readout.
            .with_value(Some(fraction_as_f64(frac)))
            .with_min(Some(0.0))
            .with_max(Some(1.0));
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::ProgressIndicator)
                // GAPS G14 — an explicit `.accessibility_label(..)` names the bar;
                // else unnamed (it announces via `value`/`numeric`), unchanged.
                .with_name(None)
                .with_value(Some(format_percent(frac)))
                .with_state(openapp_widget::AxState::default().with_numeric(Some(numeric))),
        )
    }
}

// ─────────────────────────────────────────────────────────────────────────
// ProgressSpinner
// ─────────────────────────────────────────────────────────────────────────

/// A spinning indeterminate progress primitive. A loading `Button` shows it
/// in place of its label (the `:loading` hook "shows spinner").
///
/// A **decorative / non-interactive leaf** (no concrete value): it paints a
/// ring of blades that rotates continuously. Its rotation rides the SAME
/// shared `Animated<T>` tick driver (`Runtime::advance_animations`) as
/// [`ProgressBar`]'s indeterminate sweep — not a per-widget clock. See the
/// module docs for the tick-driver wiring; the spinner publishes no
/// accessibility node.
///
/// Construct via [`ProgressSpinner::new`]:
///
/// ```ignore
/// use openapp_widgets::ProgressSpinner;
/// use openapp_paint::Color;
///
/// let s = ProgressSpinner::new()
///     .size(24.0)
///     .arc_style(RingStyle::new().color(Color::rgb(0x2E, 0x7D, 0x32)));
/// ```
pub struct ProgressSpinner {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// Spinner diameter in logical pixels
    /// (`.size(f32)`). Default [`DEFAULT_SPINNER_SIZE`].
    size: f32,

    /// **progress-parts — the faint full-circle TRACK ring** ([`HairlineStyle`]:
    /// color + thickness). Unset = the ARC color at a whisper of its alpha,
    /// at the arc's thickness.
    track: HairlineStyle,
    /// **progress-parts — the rotating ARC** ([`HairlineStyle`]: color +
    /// thickness). Unset = the cascaded accent, a stroke of 12 % of the
    /// diameter (at least 1.5 px).
    arc: HairlineStyle,

    /// Interior-mutable rotation phase — a `phase` `Animated<f32>` looping
    /// `0.0 → 1.0` over [`ANIMATION_PERIOD`], lazily constructed at the first
    /// paint inside the runtime's animation scope, then re-armed each
    /// completed lap so the rotation runs continuously on the shared tick
    /// driver. `RefCell` per the framework's interior-mutability discipline
    /// (`paint` is `&self`). `None` until the first paint.
    rotation: RefCell<Option<Animated<f32>>>,
}

// ── Verbatim `docs/WIDGETS.md` §9 ProgressSpinner Public API (L384-388) ──
//
// The builder surface reproduced here character-for-character (modulo
// whitespace) — the contract the c48b source-presence guard
// (`spec_red_widgets-catalog-controls_4.rs:c48b_progress_spinner_struct_exists`)
// pins. The `fn size (self , size : f32)` substring is unique to
// ProgressSpinner (ProgressBar has `height`, not `size`) so the guard
// cannot green off the sibling.
//
//   pub fn new () -> Self;
//   pub fn size (self , size : f32) -> Self;
/// House free fn — equivalent to [`ProgressSpinner::new`]. Shipped per the
/// house free-fn convention.
pub fn progress_spinner() -> ProgressSpinner {
    ProgressSpinner::new()
}

impl ProgressSpinner {
    /// The spinner's UNCONSTRAINED intrinsic size — a `self.size` square.
    /// Theme- and width-independent (the diameter is a configured field),
    /// so it is the pre-measure both [`Renderable::layout`] (then
    /// `c.constrain`'d) and the
    /// [`Widget::taffy_style_contribution`] read — one shared helper, so the
    /// first-class style source and the live measure never
    /// drift.
    fn natural_size(&self) -> Size {
        Size {
            width: self.size,
            height: self.size,
        }
    }

    /// Construct a spinning indeterminate progress spinner (no concrete
    /// value).
    pub fn new() -> Self {
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            size: DEFAULT_SPINNER_SIZE,
            track: HairlineStyle::new(),
            arc: HairlineStyle::new(),
            rotation: RefCell::new(None),
        }
    }

    /// Set the spinner diameter in logical pixels.
    /// Default `DEFAULT_SPINNER_SIZE`.
    pub fn size(self, size: f32) -> Self {
        Self { size, ..self }
    }

    /// **progress-parts — style the rotating ARC.** A [`RingStyle`] part:
    /// `color` recolors it (a bound `Signal<Color>` repaints the spinner),
    /// `thickness` sets the stroke width. A ring has no ends, so the kind has
    /// no `inset` (a compile error, by kind).
    pub fn arc_style(mut self, style: RingStyle) -> Self {
        self.arc = style.into();
        self
    }

    /// **progress-parts — style the faint full-circle TRACK ring.** A
    /// [`RingStyle`] part (`color`, `thickness`); unset = the arc color at
    /// a whisper of its alpha, at the arc's thickness.
    pub fn track_style(mut self, style: RingStyle) -> Self {
        self.track = style.into();
        self
    }

    /// The current rotation phase in `0.0..=1.0` (the fraction of a full
    /// revolution completed). `0.0` before the first paint constructs it.
    fn rotation_phase(&self) -> f32 {
        match self.rotation.borrow().as_ref() {
            Some(anim) => wrap_phase(anim.value_signal().get()),
            None => 0.0,
        }
    }

    /// Lazily construct + re-arm the rotation phase — the same loop-on-
    /// complete pattern [`ProgressBar::ensure_sweep`] uses, so the spinner
    /// rotates continuously on the shared `Animated<T>` tick driver.
    fn ensure_rotation(&self) {
        let mut slot = self.rotation.borrow_mut();
        match slot.as_ref() {
            None => {
                let anim = animated::<f32>(0.0, ANIMATION_PERIOD, Easing::Linear);
                anim.animate_to(1.0);
                *slot = Some(anim);
            }
            Some(anim) => {
                if !anim.is_animating() {
                    anim.snap_to(0.0);
                    anim.animate_to(1.0);
                }
            }
        }
    }

    // ── Test-support accessors ──

    /// Test-only: the current rotation phase (`0.0..=1.0`). Lets the
    /// spinner-rotation-tick behavioral test witness the advancing rotation.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn rotation_for_test(&self) -> f32 {
        self.rotation_phase()
    }

    /// Test-only: whether the rotation phase is currently animating.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn is_animating_for_test(&self) -> bool {
        self.rotation
            .borrow()
            .as_ref()
            .map(|a| a.is_animating())
            .unwrap_or(false)
    }

    /// Test-only: the configured diameter.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn size_for_test(&self) -> f32 {
        self.size
    }
}

impl Default for ProgressSpinner {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderable for ProgressSpinner {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // ProgressSpinner is non-interactive; a disabled ancestor dims it in
        // the runtime's state layer.

        // The ARC part: its color override, else the derived indicator role.
        // The inherited text ink is not a spinner's colour.
        let app = ctx.app_theme();
        let accent = self
            .arc
            .resolve_color(openapp_style::defaults::indicator(app), app);

        // Advance / re-arm the rotation on the P3.5 tick driver, then read
        // the current phase.
        self.ensure_rotation();
        let phase = self.rotation_phase();

        let square = bounds.centered_square(self.size);
        let diameter = square.size.width;
        if diameter <= 0.0 {
            return;
        }
        let center = openapp_geo::space::Point::new(
            square.origin.x + diameter * 0.5,
            square.origin.y + diameter * 0.5,
        );
        // Stroked-arc spinner (2026-07-18 redesign — retires the 8-blade
        // tick ring, which rendered as unaligned pixel dashes at small
        // sizes): a faint full track circle under a rotating 270°
        // round-capped head arc. Both are `stroke_path` cubic-Bézier arcs
        // (`arc_path`), so the MockPainter records the geometry — the head's
        // start point advances with `phase` (the rotation witness reads the
        // recorded path's leading point moving between ticks).
        let stroke_w = self
            .arc
            .resolve_thickness((diameter * 0.12).max(1.5))
            .min(diameter);
        let ring_radius = ((diameter - stroke_w) * 0.5).max(0.0);
        let stroke = Stroke::default()
            .with_width(stroke_w)
            .with_cap(StrokeCap::Round)
            .with_join(StrokeJoin::Round);
        let tau = std::f32::consts::TAU;

        // Track — the full circle under the head. The TRACK part: its color
        // override, else the indicator-derived track (w5-205).
        let track_ink = self
            .track
            .resolve_color(openapp_style::defaults::track(accent, app), app);
        let track_stroke = stroke.with_width(self.track.resolve_thickness(stroke_w).min(diameter));
        let track = arc_path(center, ring_radius, 0.0, tau);
        ctx.painter
            .stroke_path(&track, &Paint::Solid(track_ink), &track_stroke);

        let head_alpha = accent.a();
        let head_start = phase * tau - std::f32::consts::FRAC_PI_2;
        let head = arc_path(
            center,
            ring_radius,
            head_start,
            SPINNER_HEAD_SWEEP_FRAC * tau,
        );
        // The rotating head's radius includes its own stroke width, so its
        // declared ink fits this square. Keep that boundary explicit: cubic
        // stroking otherwise rasterizes differently when a distant damage
        // clip changes. The separately styled track keeps its own footprint.
        ctx.painter.save();
        ctx.painter.clip_rect(square);
        ctx.painter.stroke_path(
            &head,
            &Paint::Solid(Color::rgba(accent.r(), accent.g(), accent.b(), head_alpha)),
            &stroke,
        );
        ctx.painter.restore();
    }
}

impl openapp_widget::Sizable for ProgressSpinner {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl ProgressSpinner {}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's
/// declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for ProgressSpinner {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for ProgressSpinner {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "ProgressSpinner"
    }

    /// **A rigid intrinsic.** The spinner
    /// is a `self.size` square, theme- and width-independent; its box is
    /// exactly that size — a stretching parent does not grow it — answered
    /// through the one leaf-size door. The `Size` is `Self::natural_size`,
    /// the SAME pre-measure `Renderable::layout` uses.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(self.natural_size()))
    }

    /// An indeterminate busy indicator: [`openapp_a11y::AxRole::ProgressIndicator`]
    /// with no numeric value, named by its declaration
    /// ([`Accessible::accessibility_label`](openapp_widget::Accessible::accessibility_label)),
    /// else the catalogue's "Loading", so an unlabelled spinner is still
    /// announced. Its value is the busy readout an indeterminate
    /// [`ProgressBar`] publishes. `accessibility_hidden()` silences it.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::ProgressIndicator)
                .with_name(Some(
                    crate::bundled_i18n::tr!("progress-spinner-name").into_owned(),
                ))
                .with_value(Some(crate::collection_a11y::ax_readout(
                    crate::bundled_i18n::tr!("progress-busy-readout"),
                ))),
        )
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Shared color helpers (mirror switch.rs / slider.rs)
// ─────────────────────────────────────────────────────────────────────────

/// Render the determinate fraction (`0.0..=1.0`) as a compact whole-percent
/// readout string for the AT `value` (e.g. `0.42 → "42%"`). Rounds to the
/// nearest integer percent. Mirrors Slider's `format_value` readout intent
/// (this string is the spoken readout, coexisting with the navigable numeric
/// range — see [`ProgressBar::accessibility`]).
fn format_percent(frac: f32) -> String {
    // Card `w5-116`: the locale's percent (catalog + the one number formatter).
    crate::collection_a11y::percent_readout(frac)
}

/// Widen a determinate `f32` fraction to the `f64` the AT numeric value
/// carries, **preserving the developer-set decimal fraction**.
///
/// A raw `frac as f64` widening carries the f32 quantization error into the
/// f64 mantissa (`0.42_f32 as f64 == 0.41999998688697815_f64`), so an AT
/// client would announce `0.4199…` instead of the `0.42` the developer set on
/// the `progress` signal. Routing through the f32 shortest-decimal `Display`
/// (which Rust guarantees round-trips back to the same f32) and re-parsing as
/// f64 yields the nearest f64 to that decimal — i.e. exactly `0.42_f64` for a
/// `0.42_f32` input. This is the genuine *semantic* fraction a progress
/// indicator announces, not a band-aid re-quantize: the value still derives
/// directly from `self.progress`, and reverting the population re-REDs the
/// ax-prog-9 numeric witness. Rust's default `f32` `Display` is the shortest
/// representation that round-trips back to the same `f32`; parsing it as f64
/// yields the nearest f64 to that decimal. Falls back to the raw widening for
/// the (unreachable here, already-clamped) non-parseable case.
fn fraction_as_f64(frac: f32) -> f64 {
    format!("{frac}").parse::<f64>().unwrap_or(frac as f64)
}

/// Wrap a raw phase value into `[0.0, 1.0)`. The `Animated<f32>` phase is
/// clamped to `[0, 1]` by the lerp, but a completed lap reads exactly `1.0`
/// — wrap it to `0.0` so the sweep/rotation is continuous.
fn wrap_phase(p: f32) -> f32 {
    let w = p - p.floor();
    if w.is_finite() {
        w
    } else {
        0.0
    }
}
