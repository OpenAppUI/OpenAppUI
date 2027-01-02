//! Animation primitives — `Lerp`, `Animated<T>`, `Easing`, `animated()`,
//! `spring()`.
//!
//! # Surface
//!
//! - [`Lerp`] — linear interpolation trait, implemented here for `f32`, `f64`,
//!   [`openapp_paint::Color`], points, [`openapp_geo::Size`], rects and
//!   [`openapp_geo::Insets`].
//!
//! - [`Easing`] — `#[non_exhaustive]` enum with the four monotone-curve
//!   variants (`Linear`, `EaseIn`, `EaseOut`, `EaseInOut`) plus the physics
//!   `Spring(SpringConfig)` variant. Because `Spring` carries an `f32`-bearing
//!   [`SpringConfig`], `Easing` derives `PartialEq` but not `Eq`.
//!
//! - [`Animated<T>`] — wraps a [`Signal<T>`] with current/target/start +
//!   `Easing` + per-instance `Duration`. The runtime's animation
//!   registry ticks each `Animated<T>` once per frame; on each tick the
//!   interpolated value is written back through the wrapped signal so
//!   subscribers re-paint normally.
//!
//! - [`animated()`] — builder. Constructs an `Animated<T>` initialized
//!   to `initial` (target = start = initial; `elapsed = duration` so
//!   `is_animating()` returns `false` until the first
//!   [`Animated::animate_to`] call), wires the wrapped signal into the
//!   currently-active [`openapp_signals::SignalScope`], and registers the
//!   `Animated<T>` instance with the [`crate::Runtime`]'s animation
//!   list via the TLS-bound animation scope.
//!
//! # Pause-on-Occluded
//!
//! When the owning window is occluded ([`crate::Runtime::set_occluded`] is
//! called with `true`), the runtime's
//! [`crate::Runtime::advance_animations`] short-circuits without advancing
//! any animations. The `WidgetApp::about_to_wait` extension
//! shifts the captured `last_animation_tick` baseline forward by the
//! occluded duration on unocclusion so animations resume at the same
//! `t` value, not at "wall-clock-elapsed-during-sleep."
//!
//! # Animation initiation
//!
//! [`Animated::animate_to`] resets the animation's interpolation baseline and
//! needs no redraw request: while any animation is active the window keeps
//! scheduling frames, and each tick writes the interpolated value through the
//! wrapped signal, which repaints its subscribers.
//!
//! # Reduce-motion gate
//!
//! [`Animated::animate_to`] honors the process-global
//! [`openapp_style::AccessibilityPreferences::reduce_motion`] flag
//! ([`openapp_style::AccessibilityPreferences::signal`]): when
//! set, the call snaps to the target on the same frame instead of
//! scheduling interpolation.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Duration;

use openapp_geo::{Insets, Size};
use openapp_paint::Color;

// `SignalSetFallback` is the P4.7.3 fallback `set` for the generic
// `Animated<T: Lerp>`'s `Signal<T>` writes (`T: Lerp` is not `Debug`): a
// generic-`T` call site resolves to this trait method rather than the
// value-payload inherent `Signal::<T: Debug>::set`.
use openapp_signals::{ReadSignal, Signal, SignalSetFallback};

use crate::late_bind::{self, Binding, LateBind, PendingQueue};

// ─────────────────────────────────────────────────────────────────────
// Reduce-motion read seam — the openapp-style accessibility signal
// ─────────────────────────────────────────────────────────────────────

/// Read the current `reduce_motion` flag from the process-global
/// [`openapp_style::AccessibilityPreferences::signal`].
///
/// **No-backend baseline.** When no platform backend has been installed
/// (no `WidgetApp` constructed, or the app opted out), the signal is seeded with
/// [`openapp_style::AccessibilityPreferences::default`] (all-off);
/// `reduce_motion` reads as `false` and animations interpolate
/// normally.
pub(crate) fn current_reduce_motion() -> bool {
    openapp_style::AccessibilityPreferences::signal()
        .peek()
        .reduce_motion
}

// ─────────────────────────────────────────────────────────────────────
// Test-support: install a fixed mock backend for reduce_motion
// ─────────────────────────────────────────────────────────────────────

/// Test-support — install a fixed mock backend on
/// [`openapp_style::AccessibilityPreferences::signal`] that
/// reports the given `reduce_motion` value (all other fields default).
/// Used by this crate's integration tests.
///
/// This helper exists so tests can flip `reduce_motion` without each constructing their own
/// `AccessibilityBackend` impl. The helper goes through
/// [`openapp_style::__install_backend`] (the public-but-`#[doc(hidden)]`
/// production entry point) so the test exercises the same wiring path
/// as production startup.
#[cfg(any(test, feature = "__test-support"))]
pub fn set_reduce_motion_for_test(value: bool) {
    struct FixedBackend(openapp_style::AccessibilityPreferences);
    impl openapp_style::AccessibilityBackend for FixedBackend {
        fn current(&self) -> openapp_style::AccessibilityPreferences {
            self.0
        }
        fn install_change_callback(
            &self,
            _callback: Box<dyn Fn(openapp_style::AccessibilityPreferences)>,
        ) {
            // The fixed backend is a one-shot snapshot; no live updates.
        }
    }
    // `AccessibilityPreferences` is `#[non_exhaustive]` per ARCH §8.5
    // so cross-crate consumers cannot use struct-update syntax; build
    // from `default()` and mutate the one field we care about.
    let mut prefs = openapp_style::AccessibilityPreferences::default();
    prefs.reduce_motion = value;

    // The cached preferences Signal is an owning handle, so a live
    // preference change must update it without replacing the handle the
    // runtime's subscriptions observe.
    openapp_style::__install_backend(Box::new(FixedBackend(prefs)));
    openapp_style::__set_preferences_override(None);
}

// ─────────────────────────────────────────────────────────────────────
// Lerp trait + seven impls
// ─────────────────────────────────────────────────────────────────────

/// Linear interpolation trait. Implemented for `f32`, `f64`,
/// [`openapp_paint::Color`], [`openapp_geo::Point`],
/// [`openapp_geo::Size`], [`openapp_geo::Rect`],
/// [`openapp_geo::Insets`] in this crate.
///
/// User code implements `Lerp` on custom animatable types in the
/// crate that defines the type (orphan rule applies — the trait is
/// local to `openapp-widget`).
///
/// Implementations should be branch-free where possible for
/// hot-path use; `t` is expected in `[0.0, 1.0]` but is not clamped
/// (callers are responsible for the interpolation domain).
///
/// User-implementable: required `lerp`; every other item has a default.
pub trait Lerp: Clone + Send + 'static {
    /// Linearly interpolate between `self` (`t = 0`) and `other`
    /// (`t = 1`).
    fn lerp(&self, other: &Self, t: f32) -> Self;
}

impl Lerp for f32 {
    #[inline]
    fn lerp(&self, other: &Self, t: f32) -> Self {
        *self + (*other - *self) * t
    }
}

impl Lerp for f64 {
    #[inline]
    fn lerp(&self, other: &Self, t: f32) -> Self {
        *self + (*other - *self) * (t as f64)
    }
}

impl Lerp for Color {
    /// Channel-wise lerp on the four u8 components (R, G, B, A).
    /// No gamma correction — a straight linear blend. Output channels are
    /// rounded to the nearest u8.
    #[inline]
    fn lerp(&self, other: &Self, t: f32) -> Self {
        (*self).mix(*other, t)
    }
}

impl<S: 'static> Lerp for openapp_geo::space::Point<S> {
    #[inline]
    fn lerp(&self, other: &Self, t: f32) -> Self {
        openapp_geo::space::Point::new(self.x.lerp(&other.x, t), self.y.lerp(&other.y, t))
    }
}

impl Lerp for Size {
    #[inline]
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Size {
            width: self.width.lerp(&other.width, t),
            height: self.height.lerp(&other.height, t),
        }
    }
}

impl<S: 'static> Lerp for openapp_geo::space::Rect<S> {
    #[inline]
    fn lerp(&self, other: &Self, t: f32) -> Self {
        openapp_geo::space::Rect {
            origin: self.origin.lerp(&other.origin, t),
            size: self.size.lerp(&other.size, t),
        }
    }
}

impl Lerp for Insets {
    #[inline]
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Insets {
            top: self.top.lerp(&other.top, t),
            right: self.right.lerp(&other.right, t),
            bottom: self.bottom.lerp(&other.bottom, t),
            left: self.left.lerp(&other.left, t),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────
// Easing
// ─────────────────────────────────────────────────────────────────────

/// Physical parameters of a [`spring`]-driven animation.
///
/// A spring integrates a restoring force toward the target proportional
/// to `stiffness` and a velocity-decay (friction) proportional to
/// `damping`, so — unlike the monotone duration easings — the value can
/// OVERSHOOT the target and then settle back. `initial_velocity` seeds the
/// integrator's momentum at construction.
///
/// The [`Default`] is `{ stiffness: 170, damping: 26, initial_velocity: 0 }`
/// — underdamped enough to overshoot, damped enough to settle.
///
/// Carries `f32` fields, so it derives `PartialEq` (not `Eq`); this is why
/// [`Easing`] dropped `Eq` from its derive when `Spring(SpringConfig)`
/// landed.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SpringConfig {
    /// Restoring-force coefficient (how hard the spring pulls toward the
    /// target). Larger → faster, more aggressive overshoot.
    pub stiffness: f32,
    /// Velocity-decay (friction) coefficient. Larger → settles sooner with
    /// less overshoot; `0.0` oscillates forever and never settles.
    pub damping: f32,
    /// Momentum seeded into the integrator at construction. `0.0` for a
    /// spring released from rest.
    pub initial_velocity: f32,
}

impl SpringConfig {
    /// A spring released from rest with this `stiffness` and `damping`
    /// (`initial_velocity` `0.0`).
    pub const fn new(stiffness: f32, damping: f32) -> Self {
        Self {
            stiffness,
            damping,
            initial_velocity: 0.0,
        }
    }
    /// This spring with `initial_velocity` seeded into the integrator.
    #[must_use]
    pub const fn with_initial_velocity(mut self, initial_velocity: f32) -> Self {
        self.initial_velocity = initial_velocity;
        self
    }
}

impl Default for SpringConfig {
    fn default() -> Self {
        // react-spring "default" preset — docs/PLAN_V0_2.md §8.3.
        // Underdamped-but-settling, so the default itself exercises the
        // overshoot path the behavioral gate asserts.
        SpringConfig {
            stiffness: 170.0,
            damping: 26.0,
            initial_velocity: 0.0,
        }
    }
}

impl SpringConfig {
    /// Return a copy of this config sanitized into the integrator's
    /// physically-valid domain (SPRING-2 / SPRING-3 / PP-2 fix). The public
    /// fields are `pub f32`, so a hostile or deserialized config can carry
    /// `stiffness <= 0`, `damping < 0`, a non-finite field, or a non-finite
    /// `initial_velocity`. Any of those produces a non-settling /
    /// energy-injecting / NaN integration (the [`spring`] doc even admits
    /// `damping: 0.0` "oscillates forever and never settles"). Mirroring the
    /// `openapp-layout` finiteness-SSOT (`is_finite ? v : sane-default`), this
    /// coerces every out-of-domain value to a sane default BEFORE the
    /// integrator ever sees it, so a hostile config can never make the spring
    /// diverge or fail to settle.
    ///
    /// Domain:
    /// - `stiffness` — must be finite and `> 0` (a restoring force). A
    ///   non-positive or non-finite stiffness has no pull toward the target, so
    ///   it falls back to the [`Default`] preset's `170.0`.
    /// - `damping` — must be finite and `>= 0` (friction removes energy).
    ///   Negative damping INJECTS energy (diverges); `0.0` is a frictionless
    ///   oscillator that never settles. Both — and any non-finite — fall back
    ///   to the [`Default`] preset's `26.0` (a value that genuinely settles).
    /// - `initial_velocity` — any finite value is allowed (it only seeds the
    ///   first frame's momentum); a non-finite seed falls back to `0.0`.
    #[inline]
    fn sanitized(self) -> SpringConfig {
        let default = SpringConfig::default();
        let stiffness = if self.stiffness.is_finite() && self.stiffness > 0.0 {
            self.stiffness
        } else {
            default.stiffness
        };
        // `damping == 0.0` is admitted-undamped (never settles) and negative
        // damping injects energy — both are coerced to the settling default.
        let damping = if self.damping.is_finite() && self.damping > 0.0 {
            self.damping
        } else {
            default.damping
        };
        let initial_velocity = if self.initial_velocity.is_finite() {
            self.initial_velocity
        } else {
            0.0
        };
        SpringConfig {
            stiffness,
            damping,
            initial_velocity,
        }
    }
}

/// Sanitize a spring's EMITTED value (SPRING-5 fix). The Spring builder only
/// ever produces an `Animated<f32>`, but [`AnimatedTickable::tick`] is generic
/// over `T: Lerp`. A non-finite `target` (e.g. `animate_to(f32::NAN)`) lerps to
/// `NaN`/`Inf` even when the integrator's scalar `progress` stays finite, which
/// would write garbage geometry through the bound signal every frame. Because
/// `Lerp: 'static`, we can downcast the `f32` monomorphization and reject a
/// non-finite result, falling back to the (sanitized) `target` and then the
/// `start`. Any other `T` (which `spring` cannot construct) passes through
/// unchanged — this is a no-op for the duration-easing types and `Color`/geo
/// values, none of which the spring path emits.
#[inline]
fn finite_or<T: Lerp>(value: T, target: T, start: T) -> T {
    use std::any::Any;
    // Only the `f32` spring monomorphization can carry a non-finite scalar.
    if let Some(v) = (&value as &dyn Any).downcast_ref::<f32>() {
        if v.is_finite() {
            return value;
        }
        // Prefer the target (a finite target is the intended destination);
        // if the target itself is non-finite (a NaN/Inf `animate_to`), settle
        // on the finite start instead of propagating garbage.
        if let Some(t) = (&target as &dyn Any).downcast_ref::<f32>() {
            if t.is_finite() {
                return target;
            }
        }
        if let Some(s) = (&start as &dyn Any).downcast_ref::<f32>() {
            if s.is_finite() {
                return start;
            }
        }
        // Last resort: a fully non-finite f32 spring collapses to 0.0.
        if let Some(zero) = (&0.0f32 as &dyn Any).downcast_ref::<T>() {
            return zero.clone();
        }
    }
    value
}

/// Settle threshold for a [`Easing::Spring`]: the integration is "done" once
/// the scalar progress is within this of `1.0` AND the `velocity` magnitude is
/// below it. Replaces the `elapsed >= duration` completion test the duration
/// easings use (a spring has no bounded duration). Small enough that the
/// settled value is visually indistinguishable from the target.
const SPRING_SETTLE_EPSILON: f32 = 1.0e-3;

/// Fixed integration sub-step (PP-1 / SPRING-1 stability fix). The Spring
/// branch sub-steps the (possibly large) frame `dt` into chunks of AT MOST
/// this size before each semi-implicit Euler update, so a stiff config or a
/// clamped-but-large production delta (`FRAME_BUDGET * 4 ≈ 66.668ms`) can never
/// exceed the integrator's stability bound `dt < 2/√stiffness`.
///
/// `2ms` keeps the per-step bound `2/√stiffness > 0.002` ⇒ stable up to
/// `stiffness < 1_000_000` — far above any UI preset (snappy springs top out
/// around `stiffness ≈ 2000`). It also bounds the sub-step count: the largest
/// production `dt` (`66.668ms`) is at most `34` sub-steps, the `spring_settled`
/// time-cap below caps the total, so the cost stays trivial.
const SPRING_MAX_SUBSTEP_SECS: f32 = 0.002;

/// Hard wall-clock cap on a single spring integration (SPRING-4 deadlock /
/// SPRING-2 never-settle backstop). Once a spring has integrated this much
/// accumulated time without reaching [`SPRING_SETTLE_EPSILON`], it is FORCED to
/// settle on its target. No physically-valid (sanitized) config takes anywhere
/// near this long to settle — the default settles in well under a second — so
/// this only ever fires for a pathological residual (e.g. a `dt == 0` loop that
/// can never advance, or a numerical edge the substep guard did not fully tame).
/// It guarantees `is_animating()` ALWAYS reaches `false` in bounded real time.
const SPRING_MAX_INTEGRATION_SECS: f32 = 10.0;

/// Hard cap on the number of ticks a single spring integration may take before
/// it is FORCED to settle (SPRING-4 deadlock / point-3 bounded-step guarantee).
/// Unlike the wall-clock [`SPRING_MAX_INTEGRATION_SECS`] cap, this counts TICKS
/// not elapsed time, so it fires even for a `dt == 0` stream where no time ever
/// accrues. `100_000` is far more than any valid config needs (the default
/// settles in well under 100 ticks at 16ms) — it exists purely as a
/// non-termination backstop so `is_animating()` is guaranteed to reach `false`
/// in a bounded number of steps for ANY config × dt sequence.
const SPRING_MAX_TICKS: u32 = 100_000;

/// `true` when a spring at scalar `progress`/`velocity` has come to rest on its
/// target (within [`SPRING_SETTLE_EPSILON`] of `p = 1.0` and zero velocity).
///
/// **Non-finite is settled (SPRING-2 fix).** A NaN/Inf `progress` or `velocity`
/// can never satisfy the epsilon comparisons (every NaN comparison is `false`,
/// and `Inf.abs()` exceeds the epsilon), so without this guard a single
/// non-finite value would pin the spring "active forever" — a permanent wake /
/// repaint pump (the grid `Fr(NaN)` hang analogue). Treating non-finite as
/// "settled now" lets [`AnimatedTickable::tick`] snap to a finite target and
/// quiesce instead of busy-looping on garbage.
#[inline]
fn spring_settled(progress: f32, velocity: f32) -> bool {
    if !progress.is_finite() || !velocity.is_finite() {
        return true;
    }
    (progress - 1.0).abs() <= SPRING_SETTLE_EPSILON && velocity.abs() <= SPRING_SETTLE_EPSILON
}

/// Easing curves for animations.
///
/// `#[non_exhaustive]` so additive variants are
/// non-breaking; foreign-crate `match` expressions require a `_` arm.
///
/// The four duration easings (`Linear`/`EaseIn`/`EaseOut`/`EaseInOut`) are
/// monotone in `t ∈ [0, 1]` — `start.lerp(&target, apply(t))` stays within
/// `[start, target]`. `Spring(SpringConfig)` is a PHYSICS curve driven by a
/// velocity-carry integrator (see [`spring`]) and can overshoot the target,
/// so it does NOT route through [`Easing::apply`].
///
/// Because `Spring` carries an `f32`-bearing [`SpringConfig`], `Easing` can
/// no longer derive `Eq` (only `PartialEq`). This is grep-proven inert: no
/// consumer compares `Easing` for equality or keys a `HashSet`/`HashMap` on
/// it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Easing {
    /// `t` — no easing.
    Linear,
    /// `t * t` — quadratic acceleration from rest.
    EaseIn,
    /// `1 - (1 - t)^2` — quadratic deceleration to rest.
    EaseOut,
    /// Piecewise: `2 * t * t` for `t < 0.5`, `1 - (2 * (1 - t))^2 / 2`
    /// for `t >= 0.5`. Continuous at the midpoint.
    EaseInOut,
    /// A physics spring carrying its [`SpringConfig`]. Unlike the monotone
    /// curves above it does NOT use [`Easing::apply`]; [`spring`] builds it
    /// and [`AnimatedTickable::tick`] integrates it with velocity carry, so
    /// the value overshoots the target and settles back by epsilon.
    Spring(SpringConfig),
}

/// A motion role's curve (`openapp_style::MotionEasing`, the
/// theme's token) as the engine's curve.
/// The match lives in `openapp-style` (the enum's home); a new curve there is
/// a missing table field here.
impl From<openapp_style::MotionEasing> for Easing {
    fn from(easing: openapp_style::MotionEasing) -> Self {
        openapp_style::__private::MotionEasingTable {
            linear: Easing::Linear,
            ease_in: Easing::EaseIn,
            ease_out: Easing::EaseOut,
            ease_in_out: Easing::EaseInOut,
        }
        .pick(easing)
    }
}

impl Easing {
    /// Apply the curve to `t ∈ [0.0, 1.0]`. Output is in `[0.0, 1.0]`
    /// for in-range input. Values outside the range pass through the
    /// formulas unclamped (callers responsible for the input domain).
    #[inline]
    pub(crate) fn apply(self, t: f32) -> f32 {
        match self {
            Easing::Linear => t,
            Easing::EaseIn => t * t,
            Easing::EaseOut => 1.0 - (1.0 - t).powi(2),
            Easing::EaseInOut => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (2.0 * (1.0 - t)).powi(2) / 2.0
                }
            }
            // A `Spring` is integrated by velocity carry in
            // `AnimatedTickable::tick`, NOT by a monotone curve — `tick`
            // never routes a `Spring` through `apply`. This arm exists only
            // for `match` exhaustiveness; if ever reached it degrades to a
            // linear pass-through (it cannot produce overshoot, by design).
            Easing::Spring(_) => t,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────
// Animation registry — TLS-bound, owned by `Runtime`
// ─────────────────────────────────────────────────────────────────────

/// What one `tick` advance produced — for the runtime's still-active
/// bookkeeping AND the `animation::tick` trace emit, captured from the
/// single inner borrow `tick` already holds.
pub(crate) struct TickOutcome {
    pub(crate) still_active: bool,
    /// Key of the signal this tick WROTE (== `signal::set`'s `signal`).
    /// `None` iff this tick wrote nothing (dead Weak / settled spring /
    /// already-complete duration easing / frozen active duration tween).
    pub(crate) signal_key: Option<u64>,
    /// Interpolation fraction applied this frame: `easing.apply(elapsed/
    /// duration)` for duration easings; raw spring scalar (MAY exceed 1.0)
    /// for springs. `None` exactly when `signal_key` is `None`.
    pub(crate) t: Option<f64>,
    /// **Deferred-removal ZOMBIE self-heal.** `true` iff this tick
    /// detected that the wrapped signal's owning reactive scope was already
    /// torn down (a `for_each`/`dynamic` per-item scope disposed while the
    /// `Animated`'s widget lingers one frame as a deferred-removal zombie).
    /// The tick SKIPPED the write (which would have panicked via
    /// `Graph::dropped_signal_panic`), and [`crate::Runtime::advance_animations`]
    /// must DROP this entry so it stops ticking. Mutually exclusive with
    /// `signal_key`/`still_active` (a removed entry wrote nothing + is inactive).
    pub(crate) remove: bool,
}

/// Internal trait the registry uses to dispatch ticks to
/// type-erased `Animated<T>` instances + the caret blink driver.
pub(crate) trait AnimationTickable: 'static {
    /// Advance by `delta`. Returns a [`TickOutcome`] describing whether
    /// the tickable is still active after the advance and — when this
    /// tick actually WROTE its signal — the driven-signal key + the
    /// interpolation fraction applied this frame, both for the
    /// `animation::tick` trace emit. Captured from the single inner
    /// borrow `tick` holds, BEFORE `signal.set` (so a re-entrant
    /// subscriber cannot skew the reported `t`).
    fn tick(&mut self, delta: Duration) -> TickOutcome;

    /// Returns true if the tickable is still considered active
    /// (`elapsed < duration` for `Animated<T>`; always `true` for the
    /// blink driver which is periodic).
    fn is_active(&self) -> bool;
}

/// Per-runtime animation registry. Shared via `Rc<RefCell<...>>` so
/// `Animated<T>` instances (which need to write back to their signal
/// on tick) and the runtime's `advance_animations` method both reach
/// the same vec.
pub(crate) struct AnimationRegistryInner {
    /// Type-erased tickables. Each entry is a tuple of `(id,
    /// boxed-tickable)` so [`Animated::drop`] can deregister by id.
    pub(crate) entries: Vec<(u64, Box<dyn AnimationTickable>)>,
    /// Monotonic id counter for new registrations.
    pub(crate) next_id: u64,
    /// Re-entrancy guard. Set during [`Runtime::advance_animations`]
    /// so a signal-write that fires paint subscribers + re-enters
    /// the tick path bails out cleanly per Pitfall 5.
    pub(crate) advancing: bool,
}

impl crate::registry_tick::TickRegistry for AnimationRegistryInner {
    type Entry = dyn AnimationTickable;
    fn entries_mut(&mut self) -> &mut Vec<(u64, Box<Self::Entry>)> {
        &mut self.entries
    }
    fn advancing_mut(&mut self) -> &mut bool {
        &mut self.advancing
    }
}

impl AnimationRegistryInner {
    pub(crate) fn new() -> Self {
        Self {
            entries: Vec::new(),
            next_id: 0,
            advancing: false,
        }
    }

    pub(crate) fn register(&mut self, tickable: Box<dyn AnimationTickable>) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.entries.push((id, tickable));
        id
    }

    pub(crate) fn unregister(&mut self, id: u64) {
        self.entries.retain(|(i, _)| *i != id);
    }

    /// Returns `true` if any tickable is still active.
    pub(crate) fn has_active(&self) -> bool {
        self.entries.iter().any(|(_, t)| t.is_active())
    }

    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Shared handle to the animation registry. `Rc<RefCell<...>>` so
/// the runtime and its registered `Animated<T>` instances all converge
/// on the same vec.
pub(crate) type AnimationRegistry = Rc<RefCell<AnimationRegistryInner>>;

thread_local! {
    /// Per-thread stack of animation registries. `Runtime::scope_run`
    /// pushes its registry on entry and pops on exit (RAII guard).
    /// `animated()` reads the top of this stack to find the registry to
    /// register into.
    static ANIMATION_SCOPE_STACK: crate::scope_stack::ScopeStack<AnimationRegistry> = const { crate::scope_stack::ScopeStack::new() };
}

// Keep the TLS accessor in the framework even when app types monomorphize scope entry.
#[cfg_attr(debug_assertions, inline(never))]
fn with_animation_stack(f: &mut dyn FnMut(&crate::scope_stack::ScopeStack<AnimationRegistry>)) {
    ANIMATION_SCOPE_STACK.with(f);
}

/// Push `registry` onto the per-thread animation scope stack and run
/// `f`. Pops on return (or panic).
///
/// **Pre-registry queue drain (the animation twin of the timer's queue).** BEFORE the
/// push and before `f` runs, every `animated()` / `spring()` that was built
/// while NO registry existed (queued in [`PENDING_ANIMATIONS`]) is drained
/// into `registry` and armed. This is the seam that makes an animation
/// constructed outside any scope WORK instead of silently no-op'ing:
/// `Runtime::scope_run` / `insert_dyn_scoped` / the per-frame rebuild drain
/// are all `with_animation_scope`, so the first of them to run on the thread
/// arms it against that window's per-runtime registry. Draining here (rather
/// than only at runtime install) also arms an animation built between windows
/// against the next scope to open. The drain is idempotent: once the queue is
/// empty (every later frame's `with_animation_scope`), it is a no-op.
pub(crate) fn with_animation_scope<R>(registry: &AnimationRegistry, f: impl FnOnce() -> R) -> R {
    drain_pending_into(registry);
    crate::scope_stack::ScopeStack::run_with(with_animation_stack, Rc::clone(registry), f)
}

/// Read the topmost animation registry on this thread's stack, if
/// any. Returns `None` outside any `Runtime::scope_run` (or
/// equivalent) context.
///
/// **`None` is a REACHABLE production state, not a test-only curiosity.**
/// Besides "before the first window exists", an effect body that RE-RUNS
/// inside frame step-4 [`crate::Runtime::flush_signals`] sees NEITHER the
/// animation nor the timer scope: that flush is wrapped only in
/// `with_window_size_scope_self`, and the frame's first `with_animation_scope`
/// wrap comes later. The queue-and-arm on both registries (this one via
/// [`arm_or_queue`], the timer's via `timer::arm_or_queue`) makes that a
/// non-issue rather than a footgun — a builder call made here is QUEUED and
/// armed by the next scope, instead of silently registering with nothing.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn current_animation_registry() -> Option<AnimationRegistry> {
    ANIMATION_SCOPE_STACK.with(|stack| stack.top())
}

// ─────────────────────────────────────────────────────────────────────
// Pre-registry pending queue + handle binding (C1 twin, primitive since L4)
// ─────────────────────────────────────────────────────────────────────

/// The animation adopter of the shared late-bind primitive
/// ([`crate::late_bind`]), shared with the timer queue. The generic `T` is
/// erased by BOXING the
/// [`arm_or_queue`] closure (which captures `Weak<RefCell<AnimatedInner<T>>>`),
/// so no bespoke erasure trait is needed. A handle dropped before the drain
/// leaves a dead upgrade the primitive skips — the "dropped-before-registry
/// never ticks" load-bearer.
pub(crate) struct AnimationBind;

thread_local! {
    /// Per-thread queue of animations built before any registry existed.
    /// Drained (and armed) by the next [`with_animation_scope`]. Per-thread
    /// like the scope stack; nextest's process-per-test isolates it across
    /// tests.
    static PENDING_ANIMATIONS: RefCell<PendingQueue<AnimationBind>> =
        const { RefCell::new(PendingQueue::new()) };
}

impl LateBind for AnimationBind {
    type Reg = AnimationRegistry;
    /// `(registry, id)` — the live registry entry to unregister on `Drop`.
    type Live = (AnimationRegistry, u64);
    const REHOMES: bool = true;

    fn is_in(live: &Self::Live, reg: &Self::Reg) -> bool {
        Rc::ptr_eq(&live.0, reg)
    }

    fn try_with_queue<R>(f: impl FnOnce(&mut PendingQueue<Self>) -> R) -> Option<R> {
        // The thread-local is named only in the non-generic fn below
        // (tests/misc_12/conf_tls_outside_hot_patches.rs).
        #[cfg_attr(debug_assertions, inline(never))]
        fn with_queue(f: &mut dyn FnMut(&mut PendingQueue<AnimationBind>)) {
            let _ = PENDING_ANIMATIONS.try_with(|q| f(&mut q.borrow_mut()));
        }
        let mut f = Some(f);
        let mut out = None;
        with_queue(&mut |q| {
            out = Some((Option::take(&mut f)
                .expect("with_queue runs its closure once"))(
                q
            ))
        });
        out
    }

    fn teardown(live: Self::Live) {
        let (registry, id) = live;
        // The registry may be mid-tick during this drop (rare — requires user
        // code dropping an `Animated<T>` from inside a signal subscriber that
        // fired during the tick). Use `try_borrow_mut` to avoid panicking; the
        // re-entrancy guard inside `advance_animations` rolls a post-tick
        // cleanup if any entry vanished. VERBATIM the pre-card behavior.
        if let Ok(mut reg) = registry.try_borrow_mut() {
            reg.unregister(id);
        }
    }
}

/// Arm `inner` against the current animation registry if one exists, else
/// QUEUE it so the next `with_animation_scope` arms it. Returns the shared
/// binding the handle stores. Used by BOTH [`animated`] and [`spring`].
///
/// The arm closure captures `Weak<RefCell<AnimatedInner<T>>>` (never a strong
/// `Rc`) — the handle is the sole strong owner, so a handle dropped before the
/// drain leaves a dead upgrade the primitive skips (cancelled). Boxing this
/// closure is where the generic `T` is erased into the non-generic queue.
fn arm_or_queue<T: Lerp>(
    inner: &Rc<RefCell<AnimatedInner<T>>>,
) -> Rc<RefCell<Binding<AnimationBind>>> {
    let weak = Rc::downgrade(inner);
    late_bind::arm_or_queue::<AnimationBind>(current_animation_registry(), move |registry| {
        // Dropped before the drain → dead Weak → skip (cancelled cleanly).
        weak.upgrade()?;
        let tickable: Box<dyn AnimationTickable> = Box::new(AnimatedTickable::<T> {
            inner: Weak::clone(&weak),
        });
        let id = registry.borrow_mut().register(tickable);
        Some((Rc::clone(registry), id))
    })
}

/// Drain every queued pre-registry animation into `registry`, arming it and
/// promoting its handle binding to `Live`. A handle dropped before this runs
/// leaves a dead `Weak`, which is skipped (the animation is cancelled).
/// Idempotent once the queue is empty. Called at the top of
/// [`with_animation_scope`] AND — once per frame, as the SYMMETRIC twin of
/// `timer::drain_pending_into`'s second caller — from `Runtime::tick`'s
/// `drain_pending_timers_and_animations`, immediately after step-4
/// `flush_signals`.
///
/// For animations that per-frame call is BELT-AND-BRACES rather than the
/// load-bearing seam the timer's is: `tick` already wraps its reactive-rebuild
/// drain (and again its layout+paint passes) in [`with_animation_scope`], both
/// unconditional and both AFTER `flush_signals`, so a flush-minted animation
/// already arms inside the same tick. The explicit call keeps the two queues
/// on ONE drain policy, so the animation side cannot silently acquire the
/// timer's idle-frame residual if either of those wraps ever moves or becomes
/// conditional.
pub(crate) fn drain_pending_into(registry: &AnimationRegistry) {
    late_bind::drain_pending_into::<AnimationBind>(registry);
}

/// Keep every animation made outside all windows running when the window that
/// took it closes: `next` takes it, or the next window to open.
pub(crate) fn rehome(closing: &AnimationRegistry, next: Option<&AnimationRegistry>) {
    late_bind::rehome::<AnimationBind>(closing, next);
}

// ─────────────────────────────────────────────────────────────────────
// Animated<T>
// ─────────────────────────────────────────────────────────────────────

/// Reactive animated value. Wraps a [`Signal<T>`] and drives it
/// toward a target value over a duration with an [`Easing`] curve.
///
/// Construct via [`animated`] or [`spring`].
///
/// # Public methods
///
/// - [`Animated::value_signal`] — read-only handle to the wrapped signal;
///   subscribers re-paint when the interpolated value updates.
/// - [`Animated::animate_to`] — set a new target and begin
///   interpolation from the current value.
/// - [`Animated::snap_to`] — set the value immediately, completing
///   any in-flight animation.
/// - [`Animated::is_animating`] — `true` while `elapsed < duration`.
///
/// # Internal state
///
/// `current` is the last-emitted interpolated value (may lag the
/// target by up to one frame, intentionally — animation starts from
/// "where the user currently sees the value"). `start` captures the
/// current value at `animate_to` time. `elapsed` resets to zero on
/// each `animate_to` and accumulates on each
/// [`crate::Runtime::advance_animations`] tick.
#[must_use = "Dropping this owner stops its animation; retain it for the animation lifetime"]
pub struct Animated<T: Lerp> {
    inner: Rc<RefCell<AnimatedInner<T>>>,
    /// Where this animation is registered — `Live` (a registry id to
    /// deregister on drop) or `Pending` (a queued slot to remove on drop,
    /// promoted to `Live` by the next `with_animation_scope` drain). Shared
    /// with the queue entry so that promotion is visible here. There is no
    /// "registered with nothing" state: see [`arm_or_queue`].
    binding: Rc<RefCell<Binding<AnimationBind>>>,
}

struct AnimatedInner<T: Lerp> {
    signal: Signal<T>,
    current: T,
    target: T,
    start: T,
    /// The timing of the CURRENT launch: the configured timing below, or the
    /// motion role [`Animated::animate_to_with`] passed for this one launch.
    duration: Duration,
    elapsed: Duration,
    easing: Easing,
    /// The animation's own timing, fixed at construction ([`animated`] /
    /// [`spring`]). Every plain [`Animated::animate_to`] launches with it, so
    /// a role launch never outlives its transition.
    configured: (Duration, Easing),
    /// Scalar momentum the semi-implicit Euler integrator carries when
    /// `easing` is [`Easing::Spring`]. It accumulates over ticks and is what
    /// pushes the scalar progress `p` PAST `1.0` (= overshoot past `target`,
    /// since `f32::lerp` is unclamped). Seeded from
    /// [`SpringConfig::initial_velocity`] by [`spring`]; `0.0` and UNUSED for
    /// the four monotone duration easings (which interpolate via
    /// [`Easing::apply`]).
    velocity: f32,
    /// Scalar progress `p` of a [`Easing::Spring`] integration: `0.0` at the
    /// `start` value, `1.0` at the `target`, and EXCEEDING `1.0` on overshoot
    /// (the unclamped `start.lerp(&target, p)` extrapolates past `target`).
    /// Reset to `0.0` (with `velocity` re-seeded) on each
    /// [`Animated::animate_to`]. UNUSED for the duration easings.
    progress: f32,
    /// Number of [`Easing::Spring`] ticks since the current launch. Bounds the
    /// integration to [`SPRING_MAX_TICKS`] ticks REGARDLESS of `dt`, so a
    /// pathological `dt == 0` stream (SPRING-4) — which the wall-clock
    /// [`SPRING_MAX_INTEGRATION_SECS`] cap can never reach because no time
    /// accrues — still FORCES a settle in a bounded number of steps. Reset to
    /// `0` on each [`Animated::animate_to`]/[`Animated::snap_to`]. UNUSED for
    /// the duration easings.
    spring_ticks: u32,
}

impl<T: Lerp> Animated<T> {
    /// Read-only handle to the wrapped signal. Subscribers receive
    /// the interpolated value as the animation ticks.
    pub fn value_signal(&self) -> ReadSignal<T> {
        self.inner.borrow().signal.read_only()
    }

    /// The writable value cell — crate-internal test support (the
    /// public [`Self::value_signal`] is read-only): a composite seam moves a track's
    /// VALUE without touching its elapsed time.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn value_cell_for_test(&self) -> Signal<T> {
        self.inner.borrow().signal.clone()
    }

    /// **Move toward `target` over a motion role's `(duration, easing)`**
    /// (`openapp_style::defaults::motion(scale, role)`), for THIS launch only:
    /// the next plain [`Self::animate_to`] runs on the animation's own
    /// configured timing again, and a spring stays a spring. A zero duration —
    /// the `instant` step, reduce motion's scale — snaps: the transition ends
    /// in the frame it starts.
    pub fn animate_to_with(&self, target: T, motion: (Duration, openapp_style::MotionEasing)) {
        let (duration, easing) = motion;
        if duration.is_zero() {
            self.snap_to(target);
            return;
        }
        self.launch(target, (duration, easing.into()));
    }

    /// Begin an animation from the current value toward `target`,
    /// over the animation's configured duration with the configured
    /// easing curve.
    ///
    /// **Reduce-motion gate.** If the process-global
    /// [`openapp_style::AccessibilityPreferences::signal`]'s
    /// `reduce_motion` field is `true`, this method calls
    /// [`Self::snap_to`] instead and returns without scheduling
    /// animation work.
    ///
    /// No redraw request is needed: an active animation keeps the window
    /// scheduling frames, and the first tick writes the first interpolated
    /// value through the signal.
    pub fn animate_to(&self, target: T) {
        let configured = self.inner.borrow().configured;
        self.launch(target, configured);
    }

    /// Start one transition toward `target` with `timing` as its
    /// `(duration, easing)`; the reduce-motion gate snaps instead.
    fn launch(&self, target: T, timing: (Duration, Easing)) {
        if current_reduce_motion() {
            self.snap_to(target);
            return;
        }
        {
            let mut inner = self.inner.borrow_mut();
            (inner.duration, inner.easing) = timing;
            inner.start = inner.current.clone();
            inner.target = target;
            inner.elapsed = Duration::ZERO;
            // Re-arm the zero-duration "target already landed" sentinel (see the
            // duration-easing branch of `tick`). `progress` is otherwise UNUSED
            // by the four duration easings, and the spring re-launch below
            // re-seeds it to `0.0` anyway, so resetting it here is inert for
            // every non-zero-duration path while letting a *re-launched*
            // zero-duration animation land its new target.
            inner.progress = 0.0;
            // Spring re-launch: restart the scalar integration from `p = 0`
            // at the new `start`, re-seeding momentum from the config. (Inert
            // for the duration easings, which ignore `progress`/`velocity`.)
            if let Easing::Spring(config) = inner.easing {
                inner.progress = 0.0;
                // The stored config was sanitized at `spring()` construction, so
                // `initial_velocity` is finite. Guard defensively anyway (a
                // future direct-field-mutation path would otherwise re-seed a
                // non-finite momentum here).
                inner.velocity = if config.initial_velocity.is_finite() {
                    config.initial_velocity
                } else {
                    0.0
                };
                // Restart the bounded-step budget for this launch.
                inner.spring_ticks = 0;
            }
        }
        // Phase 4.2 P4.2.4 — the initiation kick that synchronously
        // fired the per-runtime repaint closure was deleted with the
        // closure itself. Animation ticks drive paint via
        // `Signal::set` on each tick, which registers on
        // `openapp_signals::SignalRuntime::has_pending()` (the
        // one-state wake path — ARCH §12.2); the first tick is
        // scheduled by the same pending-work channel.
    }

    /// Set the value immediately, completing any in-flight
    /// animation. Fires the wrapped signal with the new value.
    pub fn snap_to(&self, value: T) {
        {
            let mut inner = self.inner.borrow_mut();
            // SPRING-5: the reduce-motion gate routes `animate_to(target)` here,
            // so a non-finite spring target (`animate_to(f32::NAN)`) must not be
            // written through the signal. `finite_or` sanitizes the `f32`
            // monomorphization (no-op for any other `T`); with no prior finite
            // value to fall back to, both `target` and `start` are the same
            // snapped `value`, so a fully non-finite snap collapses to `0.0`.
            let value = finite_or(value.clone(), value.clone(), value);
            inner.current = value.clone();
            inner.target = value.clone();
            inner.start = value.clone();
            inner.elapsed = inner.duration;
            // Settle a spring at rest on its target (inert for the duration
            // easings, which key completion on `elapsed >= duration`).
            inner.progress = 1.0;
            inner.velocity = 0.0;
            inner.spring_ticks = 0;
            inner.signal.set(value);
        }
    }

    /// Returns `true` while the animation has not yet completed.
    ///
    /// For the four duration easings this is `elapsed < duration`. A
    /// [`Easing::Spring`] has NO bounded duration, so it is "still animating"
    /// while EITHER its scalar progress is more than [`SPRING_SETTLE_EPSILON`]
    /// from `1.0` OR its `velocity` exceeds the same epsilon (i.e. it has not
    /// yet come to rest on the target).
    pub fn is_animating(&self) -> bool {
        let inner = self.inner.borrow();
        match inner.easing {
            Easing::Spring(_) => !spring_settled(inner.progress, inner.velocity),
            _ => inner.elapsed < inner.duration,
        }
    }
}

impl<T: Lerp> Drop for Animated<T> {
    fn drop(&mut self) {
        // Unregister from the live registry (mid-tick-tolerant), or remove the
        // queued slot for an animation dropped before any registry armed it —
        // either way it never ticks again.
        late_bind::teardown_binding(&self.binding);
    }
}

/// Type-erased tickable for an `Animated<T>`. Holds a `Weak` to the
/// inner state so a dropped `Animated<T>` whose drop ran without
/// reaching the registry (rare) does not keep the inner state alive
/// for nothing.
struct AnimatedTickable<T: Lerp> {
    inner: std::rc::Weak<RefCell<AnimatedInner<T>>>,
}

impl<T: Lerp> AnimationTickable for AnimatedTickable<T> {
    fn tick(&mut self, delta: Duration) -> TickOutcome {
        const DEAD: TickOutcome = TickOutcome {
            still_active: false,
            signal_key: None,
            t: None,
            remove: false,
        };
        // Card D self-heal: the wrapped signal's owning reactive scope is gone
        // (a deferred-removal zombie row). Skip the write + request the registry
        // drop this entry so it stops ticking. Distinct from `DEAD` (a dead Weak
        // / settled tween that the registry KEEPS until the `Animated` drops).
        const REMOVE: TickOutcome = TickOutcome {
            still_active: false,
            signal_key: None,
            t: None,
            remove: true,
        };
        let Some(inner) = self.inner.upgrade() else {
            return DEAD;
        };
        let (current_value, signal, still_active, t) = {
            let mut inner_ref = inner.borrow_mut();
            // Clone the signal handle INSIDE this borrow so the
            // driven-signal key, `t`, and written value are all read from the
            // same snapshot — before the post-borrow `signal.set` can fire a
            // re-entrant subscriber that mutates `elapsed`/`progress`.
            let signal = inner_ref.signal.clone();
            if let Easing::Spring(config) = inner_ref.easing {
                // ── Physics-spring branch (NOT `apply()`) ───────────────────
                // Semi-implicit (symplectic) Euler on a SCALAR progress `p`
                // (0 at `start`, 1 at `target`), SUB-STEPPED for unconditional
                // stability. `f32::lerp` is UNCLAMPED, so when `p` overshoots
                // past `1.0` the value extrapolates PAST `target` = genuine
                // overshoot — impossible for any monotone curve.
                //
                //   force     = stiffness * (1 - p) - damping * velocity
                //   velocity += force * h            (per sub-step `h`)
                //   p        += velocity * h         (semi-implicit: new v)
                //
                // The frame `dt` is split into sub-steps of at most
                // `SPRING_MAX_SUBSTEP_SECS` so a stiff config or a large
                // production delta (clamped to `FRAME_BUDGET*4 ≈ 66.668ms`)
                // can never exceed the per-step stability bound
                // `h < 2/√stiffness` (PP-1 / SPRING-1). The config is
                // sanitized at construction (SPRING-2/3, PP-2), so
                // `stiffness > 0` and `damping > 0` always hold here.
                //
                // Completion is settle-epsilon (NOT `elapsed >= duration`): a
                // spring has no bounded duration. A spring already at rest (or
                // already non-finite — `spring_settled` treats that as settled)
                // does nothing and reports inactive.
                if spring_settled(inner_ref.progress, inner_ref.velocity) {
                    // A non-finite residual reports settled but may still be
                    // carrying garbage in `progress`/`velocity`; pin it to the
                    // target so a re-launch and the next read start clean.
                    if !inner_ref.progress.is_finite() || !inner_ref.velocity.is_finite() {
                        inner_ref.progress = 1.0;
                        inner_ref.velocity = 0.0;
                    }
                    return DEAD;
                }
                // Sub-step the (possibly large / possibly zero) frame dt.
                let dt = delta.as_secs_f32();
                let dt = if dt.is_finite() && dt >= 0.0 { dt } else { 0.0 };
                let substeps = (dt / SPRING_MAX_SUBSTEP_SECS).ceil() as u32;
                let substeps = substeps.clamp(1, 64);
                let h = dt / substeps as f32;
                let mut p = inner_ref.progress;
                let mut v = inner_ref.velocity;
                for _ in 0..substeps {
                    let force = config.stiffness * (1.0 - p) - config.damping * v;
                    v += force * h;
                    p += v * h;
                    if !p.is_finite() || !v.is_finite() {
                        // Numerical edge slipped past the stability bound (or a
                        // non-finite seed leaked in): snap to the target and
                        // stop integrating rather than propagating NaN/Inf.
                        p = 1.0;
                        v = 0.0;
                        break;
                    }
                }
                // SPRING-2 backstop: cap total integration TIME. Accrue the
                // (real) frame delta and FORCE a settle once the wall-clock
                // budget is spent.
                inner_ref.elapsed = inner_ref
                    .elapsed
                    .saturating_add(delta)
                    // `saturating_add` (NOT `+`) so a pathological `delta` near
                    // `Duration::MAX` (only reachable via an unclamped headless
                    // harness — production hard-clamps dt to ~66.7ms) can never
                    // panic "overflow when adding durations".
                    .min(
                        Duration::from_secs_f32(SPRING_MAX_INTEGRATION_SECS).saturating_add(delta),
                    );
                // SPRING-4 deadlock backstop: cap total TICK count. A `dt == 0`
                // stream advances neither `p`/`v` nor `elapsed`, so the
                // wall-clock cap above can never fire — the tick counter does,
                // guaranteeing termination in a bounded number of steps for
                // ANY dt sequence.
                inner_ref.spring_ticks = inner_ref.spring_ticks.saturating_add(1);
                if inner_ref.elapsed.as_secs_f32() >= SPRING_MAX_INTEGRATION_SECS
                    || inner_ref.spring_ticks >= SPRING_MAX_TICKS
                    // The last tick writes the target itself, not a value
                    // within the threshold of it.
                    || spring_settled(p, v)
                {
                    p = 1.0;
                    v = 0.0;
                }
                inner_ref.velocity = v;
                inner_ref.progress = p;
                // Unclamped lerp: `p > 1.0` extrapolates past `target`
                // (overshoot); the damping term later pulls it back. Guard the
                // EMITTED value finite (SPRING-5: a non-finite `target` would
                // lerp to NaN/Inf even with finite `p`) — never write garbage
                // through the signal.
                // At rest it is the target itself: `a + (b - a) * 1` is not
                // always `b` in floating point.
                let lerped = if p == 1.0 {
                    inner_ref.target.clone()
                } else {
                    inner_ref.start.lerp(&inner_ref.target, p)
                };
                let new_value =
                    finite_or(lerped, inner_ref.target.clone(), inner_ref.start.clone());
                inner_ref.current = new_value.clone();
                let active = !spring_settled(p, v);
                // The `p` fed to `lerp` above IS the honest geometry for this
                // frame — RAW + un-clamped (it MAY exceed 1.0 on overshoot;
                // that overshoot is the point, do NOT clamp it). Defensive:
                // `p` cannot be non-finite here (the substep guard + backstop
                // pin it), but fall back to `1.0` if that ever changed.
                let t = if p.is_finite() { p as f64 } else { 1.0 };
                (new_value, signal, active, t)
            } else {
                // ── Duration-easing branch ──────────────────────────────────
                // A zero-duration easing is instantaneously complete: the very
                // first tick after `animate_to` must LAND the target. Handle it
                // BEFORE the `elapsed >= duration` early-return, which would
                // otherwise fire on `0 >= 0` and skip the write entirely (the
                // `is_zero -> t = 1.0` guard below would be dead/unreachable).
                if inner_ref.duration.is_zero() {
                    // `progress` doubles as a "target already landed" sentinel
                    // here (it is unused by the four duration easings, and
                    // `animate_to` re-arms it to `0.0`). Once landed, subsequent
                    // ticks bail without re-writing the signal every frame —
                    // mirroring the `elapsed >= duration` settle-skip the
                    // non-zero path gets for free.
                    if inner_ref.progress >= 1.0 {
                        return DEAD;
                    }
                    // Ease at `t = 1.0` so a non-trivial `Easing::apply(1.0)` is
                    // still honored, then write the target through the signal
                    // tail and arm the sentinel.
                    let eased = inner_ref.easing.apply(1.0);
                    let new_value = inner_ref.start.lerp(&inner_ref.target, eased);
                    inner_ref.current = new_value.clone();
                    inner_ref.progress = 1.0;
                    // `elapsed == duration == 0` already, so `is_animating()`
                    // (elapsed < duration) reports complete. Inactive. `t` is
                    // the eased landing fraction `easing.apply(1.0)`.
                    (new_value, signal, false, eased as f64)
                } else {
                    if inner_ref.elapsed >= inner_ref.duration {
                        return DEAD;
                    }
                    if delta.is_zero() {
                        // Frozen time does not change this duration tween's
                        // value. Keep its scheduling demand without publishing
                        // the same signal and invalidating layout subscribers.
                        // is_alive only checks graph membership; it invokes no
                        // subscriber while the animation state is borrowed.
                        if !signal.is_alive() {
                            return REMOVE;
                        }
                        return TickOutcome {
                            still_active: true,
                            signal_key: None,
                            t: None,
                            remove: false,
                        };
                    }
                    inner_ref.elapsed = inner_ref.elapsed.saturating_add(delta);
                    if inner_ref.elapsed > inner_ref.duration {
                        inner_ref.elapsed = inner_ref.duration;
                    }
                    let t_f32 = inner_ref.elapsed.as_secs_f32() / inner_ref.duration.as_secs_f32();
                    let eased = inner_ref.easing.apply(t_f32);
                    let new_value = inner_ref.start.lerp(&inner_ref.target, eased);
                    inner_ref.current = new_value.clone();
                    let active = inner_ref.elapsed < inner_ref.duration;
                    // `t` is the EASED fraction actually fed to `lerp` this
                    // frame (in `[0,1]`), not the raw `elapsed/duration`.
                    (new_value, signal, active, eased as f64)
                }
            }
        };
        // Write back to the signal AFTER releasing the inner borrow
        // (signal::set may fire subscribers that reach back into the
        // registry on re-entrant paths). The driven-signal key + `t` were
        // captured from the borrow ABOVE — before this write — so a
        // re-entrant `set` cannot skew what the `animation::tick` emit
        // reports. `signal.id()` asserts main-thread, satisfied because
        // `tick` runs inside `advance_animations` on the main thread.
        let signal_key = signal.id().as_u64();
        // ── Card D self-heal (deferred-removal ZOMBIE, resource-lifetime) ──────
        // If this `Animated`'s wrapped signal was minted inside a `for_each` /
        // `dynamic` view closure and that row was torn down, its per-item scope
        // is disposed synchronously — but the `Animated` (owned by the widget)
        // lingers one frame as a deferred-removal zombie with a LIVE registry
        // entry and a mid-flight tween, and `Weak::upgrade` above still
        // succeeds. Writing here would trip `Graph::dropped_signal_panic`. Detect
        // the disposed target (the framework-internal, non-panicking
        // `Signal::is_alive` — the ONLY sanctioned use of that seam) and request
        // removal instead of panicking. Runs AFTER the inner borrow is released,
        // BEFORE `set` takes its own borrow. On a LIVE cell this is one
        // slotmap-membership probe on the tick hot path.
        if !signal.is_alive() {
            return REMOVE;
        }
        signal.set(current_value);
        TickOutcome {
            still_active,
            signal_key: Some(signal_key),
            t: Some(t),
            remove: false,
        }
    }

    fn is_active(&self) -> bool {
        let Some(inner) = self.inner.upgrade() else {
            return false;
        };
        let inner_ref = inner.borrow();
        match inner_ref.easing {
            Easing::Spring(_) => !spring_settled(inner_ref.progress, inner_ref.velocity),
            _ => inner_ref.elapsed < inner_ref.duration,
        }
    }
}

/// **An animation that takes its timing from a motion ROLE.**
/// Holds `initial` and has no duration of its own: every move is
/// [`Animated::animate_to_with`] the role's `(duration, easing)` from
/// `openapp_style::defaults::motion`. A widget never names a duration or a
/// curve.
pub fn motion_animated<T: Lerp>(initial: T) -> Animated<T> {
    animated(initial, Duration::ZERO, Easing::Linear)
}

/// Construct an [`Animated<T>`] initialized to `initial` and
/// register it with the current animation scope's runtime.
///
/// The new `Animated<T>` starts NOT animating
/// (`is_animating() == false`) — call
/// [`Animated::animate_to`] to begin interpolation.
///
/// An [`Easing::Spring`] config is sanitized exactly as [`spring`] sanitizes
/// it: a non-positive or non-finite stiffness or damping falls back to the
/// default preset, so every spring settles.
///
/// **Scope binding (queue-and-arm — no silent no-op).** Called inside a
/// [`crate::Runtime::scope_run`] (or equivalent) context — the production
/// path — the new `Animated` registers with the per-window runtime's
/// animation list immediately. Called where NO registry exists yet (before
/// the first window; from an effect body re-running inside frame step-4
/// [`crate::Runtime::flush_signals`], which pushes no animation scope; or in
/// a test that never opened a scope), it is QUEUED and armed by the next
/// `with_animation_scope` on the thread. The call therefore CANNOT silently
/// fail to register. Dropping the handle before that next scope cancels the
/// queued arm cleanly (the queue holds only a `Weak`).
pub fn animated<T: Lerp>(initial: T, duration: Duration, easing: Easing) -> Animated<T> {
    // One door for every spring: a spring easing is sanitized here exactly as
    // `spring()` sanitizes its config, so a hostile config cannot reach the
    // integrator through this constructor either.
    let easing = match easing {
        Easing::Spring(config) => Easing::Spring(config.sanitized()),
        other => other,
    };
    let signal = Signal::new(initial.clone());
    let inner = Rc::new(RefCell::new(AnimatedInner {
        signal,
        current: initial.clone(),
        target: initial.clone(),
        start: initial,
        duration,
        elapsed: duration, // is_animating() returns false initially
        easing,
        configured: (duration, easing),
        // At rest on `initial`: a spring is settled (`progress = 1.0`, no
        // velocity) and a zero-duration easing has nothing left to land, so
        // neither reports active nor writes on a tick. `animate_to` re-arms
        // `progress = 0.0` for both.
        velocity: 0.0,
        progress: 1.0,
        spring_ticks: 0,
    }));

    let binding = arm_or_queue(&inner);

    Animated { inner, binding }
}

/// Construct a SPRING-driven [`Animated<f32>`] initialized to `initial` and
/// register it with the current animation scope's runtime.
///
/// Unlike [`animated`], a spring has NO bounded duration: it integrates a
/// velocity-carry semi-implicit Euler step every tick (restoring force toward
/// the target scaled by [`SpringConfig::stiffness`], friction scaled by
/// [`SpringConfig::damping`]), so the value OVERSHOOTS its target and then
/// SETTLES back by epsilon — behavior no monotone duration easing can produce.
/// Seed momentum via [`SpringConfig::initial_velocity`].
///
/// The fresh spring starts NOT animating (`is_animating() == false`, settled at
/// `initial`); call [`Animated::animate_to`] to release it toward a new target.
///
/// The scalar progress the integrator carries is an `f32`, so the public spring
/// builder produces an `Animated<f32>` (the integrator itself is generic over
/// `T: Lerp` — see [`AnimatedTickable::tick`]'s `Spring` branch — but the
/// scalar momentum/progress is `f32`, so the public surface is the `f32`
/// monomorphization the value `0.0f32 → 100.0f32` examples drive).
///
/// Mirrors [`animated`]'s scope-binding contract exactly, queue-and-arm
/// included: inside a [`crate::Runtime::scope_run`] (or equivalent) the new
/// `Animated` registers with the per-window runtime's animation list; where no
/// registry exists yet it is QUEUED and armed by the next
/// `with_animation_scope`, so the call cannot silently fail to register.
pub fn spring(initial: f32, config: SpringConfig) -> Animated<f32> {
    // Validate/sanitize the config into the integrator's physically-valid
    // domain at construction (SPRING-2 / SPRING-3 / PP-2). The `pub f32` fields
    // can carry `stiffness <= 0`, `damping <= 0`, or any non-finite value — all
    // of which make the integrator diverge or never settle. Storing the
    // sanitized config means EVERY tick (and every `animate_to` re-seed of
    // `initial_velocity`) sees only domain-valid parameters.
    let config = config.sanitized();
    // A non-finite `initial` would seed `start`/`current`/`target` with garbage
    // and lerp to NaN regardless of the integrator; coerce it finite.
    let initial = if initial.is_finite() { initial } else { 0.0 };
    let signal = Signal::new(initial);
    let inner = Rc::new(RefCell::new(AnimatedInner {
        signal,
        current: initial,
        target: initial,
        start: initial,
        // `duration` is meaningless for a spring (completion is settle-epsilon)
        // — keep it zero. NOTE: `elapsed` is REPURPOSED for the spring path as
        // the accumulated-integration-time accumulator backing the
        // `SPRING_MAX_INTEGRATION_SECS` settle cap (it is not compared against
        // `duration` for springs). Start settled (`progress = 1.0`, no
        // velocity) so a fresh spring reports `is_animating() == false`;
        // `animate_to` resets `progress = 0.0`, `elapsed = 0`, and re-seeds
        // `velocity` to release it.
        duration: Duration::ZERO,
        elapsed: Duration::ZERO,
        easing: Easing::Spring(config),
        configured: (Duration::ZERO, Easing::Spring(config)),
        velocity: 0.0,
        progress: 1.0,
        spring_ticks: 0,
    }));

    let binding = arm_or_queue(&inner);

    Animated { inner, binding }
}

// ─────────────────────────────────────────────────────────────────────
// Test-support helpers
// ─────────────────────────────────────────────────────────────────────

/// Read the size of the current animation scope's registry (test-
/// support — used by the wire-up tests to assert the registry grows
/// when a Caret is installed and shrinks when it drops).
#[cfg(any(test, feature = "__test-support"))]
pub fn current_animation_registry_len_for_test() -> Option<usize> {
    current_animation_registry().map(|r| r.borrow().len())
}

// ─────────────────────────────────────────────────────────────────────
// Inline unit tests
// ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_apply_boundaries() {
        assert!((Easing::Linear.apply(0.0) - 0.0).abs() < 1e-6);
        assert!((Easing::Linear.apply(1.0) - 1.0).abs() < 1e-6);
        assert!((Easing::EaseIn.apply(0.0) - 0.0).abs() < 1e-6);
        assert!((Easing::EaseIn.apply(1.0) - 1.0).abs() < 1e-6);
        assert!((Easing::EaseOut.apply(0.0) - 0.0).abs() < 1e-6);
        assert!((Easing::EaseOut.apply(1.0) - 1.0).abs() < 1e-6);
        assert!((Easing::EaseInOut.apply(0.0) - 0.0).abs() < 1e-6);
        assert!((Easing::EaseInOut.apply(1.0) - 1.0).abs() < 1e-6);
        // Continuity at midpoint.
        assert!((Easing::EaseInOut.apply(0.5) - 0.5).abs() < 1e-6);

        // Off-midpoint SHAPE — the curve formula, not just the fixed
        // points, is the contract (ARCH §12.4 L4876-4884). Endpoints
        // alone pass for any monotone curve through (0,0)/(1,1), so an
        // EaseIn<->EaseOut swap would be invisible without these.
        // EaseIn(0.25) = 0.25^2 = 0.0625.
        assert!(
            (Easing::EaseIn.apply(0.25) - 0.0625).abs() < 1e-6,
            "EaseIn(0.25)=t^2=0.0625"
        );
        // EaseOut(0.25) = 1 - (0.75)^2 = 0.4375. Differs from EaseIn so
        // an EaseIn<->EaseOut swap flips both red.
        assert!(
            (Easing::EaseOut.apply(0.25) - 0.4375).abs() < 1e-6,
            "EaseOut(0.25)=1-(0.75)^2=0.4375"
        );
        // EaseInOut both branches: left piece 2*t^2 at t=0.25 = 0.125,
        // right piece at t=0.75 = 1-(2*0.25)^2/2 = 0.875. A
        // discontinuity at 0.5 fails one of these.
        assert!(
            (Easing::EaseInOut.apply(0.25) - 0.125).abs() < 1e-6,
            "EaseInOut(0.25)=2*0.25^2=0.125"
        );
        assert!(
            (Easing::EaseInOut.apply(0.75) - 0.875).abs() < 1e-6,
            "EaseInOut(0.75)=1-(2*0.25)^2/2=0.875"
        );

        // Unclamped extrapolation outside [0,1] (ARCH §12.4 +
        // animation.rs rustdoc: "values outside the range pass through
        // the formulas unclamped"). A `t.clamp(0,1)` inside apply()
        // would be a no-op in-range but breaks these.
        assert!(
            (Easing::EaseOut.apply(2.0) - 0.0).abs() < 1e-6,
            "unclamped: EaseOut(2.0)=1-(1-2)^2=0"
        );
        assert!(
            (Easing::EaseIn.apply(-1.0) - 1.0).abs() < 1e-6,
            "unclamped: EaseIn(-1)=(-1)^2=1"
        );
        assert!(
            (Easing::EaseInOut.apply(2.0)
                - (1.0_f32 - (2.0_f32 * (1.0_f32 - 2.0_f32)).powi(2) / 2.0))
                .abs()
                < 1e-6,
            "unclamped EaseInOut t>1 extrapolates"
        );
    }

    #[test]
    fn lerp_f32_midpoint() {
        assert!((0.0_f32.lerp(&10.0, 0.5) - 5.0).abs() < 1e-6);
    }

    #[test]
    fn lerp_color_blends_all_four_channels() {
        // ARCH §12.4 L4838-4848 / animation.rs:198-225: Color::lerp
        // blends ALL FOUR channels (R,G,B,A) straight-linear, round to
        // nearest u8 — alpha is NOT pinned to 255. The f32 midpoint
        // test above never touches Color, so this is the alpha-drop
        // guard.
        let c0 = Color::rgba(0, 0, 0, 0);
        let c1 = Color::rgba(255, 255, 255, 255);
        let m = c0.lerp(&c1, 0.5);
        assert_eq!((m.r(), m.g(), m.b()), (128, 128, 128));
        assert!(
            m.a() == 127 || m.a() == 128,
            "alpha MUST lerp channel-wise, not pin to 255 — got {}",
            m.a()
        );
        // Endpoint alpha lerps to the target.
        let m2 = c0.lerp(&c1, 1.0);
        assert_eq!(m2.a(), 255);
        // Opaque -> transparent midpoint: alpha-pin (=255) diverges
        // from the correct lerped value (=128), so this fails iff alpha
        // is pinned.
        let opaque = Color::rgba(0, 0, 0, 255);
        let trans = Color::rgba(0, 0, 0, 0);
        assert!(
            opaque.lerp(&trans, 0.5).a() <= 128,
            "opaque->transparent midpoint alpha must drop below 255"
        );
    }

    #[test]
    fn lerp_f64_midpoint() {
        assert!((0.0_f64.lerp(&10.0, 0.5) - 5.0).abs() < 1e-9);
    }

    #[test]
    fn lerp_point_midpoint() {
        use openapp_geo::Point;
        let a = Point::new(0.0, 0.0);
        let b = Point::new(10.0, 20.0);
        let m = a.lerp(&b, 0.5);
        assert!((m.x - 5.0).abs() < 1e-6 && (m.y - 10.0).abs() < 1e-6);
    }

    // ─────────────────────────────────────────────────────────────────
    // Queue-and-arm (the animation twin of card C1)
    //
    // These read the PRIVATE `PENDING_ANIMATIONS` queue, which the
    // integration witness `behav_animation_queued_before_registry.rs`
    // cannot reach — the no-LEAK half of the contract lives here.
    // ─────────────────────────────────────────────────────────────────

    fn pending_len() -> usize {
        PENDING_ANIMATIONS.with(|q| q.borrow().len())
    }

    fn fresh_registry() -> AnimationRegistry {
        Rc::new(RefCell::new(AnimationRegistryInner::new()))
    }

    /// An `animated()` built with NO registry on the stack is QUEUED (not
    /// silently dropped), and the FIRST `with_animation_scope` drains it into
    /// that registry and arms it.
    #[test]
    fn queued_before_scope_arms_on_first_scope() {
        assert!(
            current_animation_registry().is_none(),
            "precondition: no animation scope"
        );
        let before = pending_len();

        let handle = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
        assert_eq!(
            pending_len(),
            before + 1,
            "an animation built with no registry must be QUEUED, not dropped"
        );

        // A registry comes up. `with_animation_scope` drains + arms.
        let registry = fresh_registry();
        with_animation_scope(&registry, || {});

        assert_eq!(pending_len(), before, "the drain empties the pending slot");
        assert_eq!(
            registry.borrow().len(),
            1,
            "the queued animation is now armed against the registry"
        );

        // Dropping the (now Live) handle unregisters through the promoted
        // binding — the drain's `Pending` → `Live` promotion is what makes the
        // handle's own `Drop` find the registry it never saw at build time.
        drop(handle);
        assert_eq!(
            registry.borrow().len(),
            0,
            "the promoted binding tears down against the registry it was drained into"
        );
    }

    /// Dropping the handle BEFORE any registry drains the queue removes the
    /// pending slot (no leak) AND arms nothing when a registry later comes up
    /// (no tick). The queue holds a `Weak`, so even the slot removal aside, the
    /// drained upgrade is dead.
    #[test]
    fn dropped_before_scope_leaves_no_pending_and_never_arms() {
        assert!(
            current_animation_registry().is_none(),
            "precondition: no animation scope"
        );
        let before = pending_len();

        let handle = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
        assert_eq!(pending_len(), before + 1, "queued once");

        drop(handle);
        assert_eq!(
            pending_len(),
            before,
            "dropping the handle removes the queued slot — NO leak (AP#18: \
             reverting the Pending arm of `late_bind::teardown_binding` leaves this at before+1)"
        );

        // A registry comes up: nothing to arm.
        let registry = fresh_registry();
        with_animation_scope(&registry, || {});
        assert_eq!(
            registry.borrow().len(),
            0,
            "a dropped-before-registry animation arms NOTHING (a STRONG queue ref \
             would arm it here)"
        );
        assert!(!registry.borrow().has_active());
    }

    /// The live path is untouched: an animation built WITH a scope on the stack
    /// registers directly (`Live`), never touches the pending queue, and a
    /// handle drop unregisters it.
    #[test]
    fn live_path_bypasses_queue_and_drop_unregisters() {
        let before = pending_len();
        let registry = fresh_registry();
        let handle = with_animation_scope(&registry, || {
            animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear)
        });

        assert_eq!(
            pending_len(),
            before,
            "an animation built inside a scope does NOT enter the pending queue"
        );
        assert_eq!(registry.borrow().len(), 1, "registered live");

        drop(handle);
        assert_eq!(
            registry.borrow().len(),
            0,
            "dropping the live handle unregisters it from the registry"
        );
    }

    /// `spring()` shares the `arm_or_queue` seam with `animated()` — the twin
    /// call site that needs the same queue-before-scope guarantee.
    #[test]
    fn spring_is_queued_before_scope_too() {
        assert!(
            current_animation_registry().is_none(),
            "precondition: no animation scope"
        );
        let before = pending_len();

        let handle = spring(0.0, SpringConfig::default());
        assert_eq!(
            pending_len(),
            before + 1,
            "a spring built with no registry must be QUEUED too"
        );

        let registry = fresh_registry();
        with_animation_scope(&registry, || {});
        assert_eq!(pending_len(), before);
        assert_eq!(registry.borrow().len(), 1, "the queued spring is armed");
        drop(handle);
        assert_eq!(registry.borrow().len(), 0);
    }

    /// The drain is IDEMPOTENT: a second (and every later frame's) scope with
    /// an empty queue arms nothing, and does not re-arm what a prior scope
    /// already took.
    #[test]
    fn drain_is_idempotent_and_does_not_double_arm() {
        let before = pending_len();
        let handle = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
        assert_eq!(pending_len(), before + 1);

        let first = fresh_registry();
        with_animation_scope(&first, || {});
        assert_eq!(first.borrow().len(), 1);

        // A SECOND scope (the next frame, or another window's registry).
        let second = fresh_registry();
        with_animation_scope(&second, || {});
        assert_eq!(
            second.borrow().len(),
            0,
            "the queue was already drained — a later scope must not re-arm it \
             (a double-arm would tick the same animation twice per frame)"
        );
        assert_eq!(
            first.borrow().len(),
            1,
            "the first registry keeps its entry"
        );
        assert_eq!(pending_len(), before);
        drop(handle);
        assert_eq!(first.borrow().len(), 0);
    }
}

#[cfg(test)]
mod frozen_duration_publication_controls {
    use super::*;
    #[test]
    fn zero_delta_keeps_active_duration_demand_without_publishing_unchanged_value() {
        openapp_test_worker::on_main(|| {
            let animation = animated(0.0_f32, Duration::from_millis(200), Easing::Linear);
            animation.animate_to(14.0);
            let value = animation.value_signal();
            let runs = Rc::new(std::cell::Cell::new(0));
            let observed = runs.clone();
            let _effect = openapp_signals::guarded_root_effect(move || {
                let _ = value.get();
                observed.set(observed.get() + 1);
            });
            openapp_signals::SignalRuntime::flush();
            let initial = runs.get();
            let mut tickable = AnimatedTickable {
                inner: Rc::downgrade(&animation.inner),
            };
            for _ in 0..5 {
                let outcome = tickable.tick(Duration::ZERO);
                assert!(outcome.still_active && !outcome.remove);
                assert_eq!(outcome.signal_key, None);
                assert_eq!(outcome.t, None);
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    runs.get(),
                    initial,
                    "frozen tween must not invalidate its actual subscriber"
                );
                assert_eq!(animation.value_signal().peek(), 0.0);
            }
            let advanced = tickable.tick(Duration::from_millis(100));
            assert!(advanced.still_active && advanced.signal_key.is_some());
            assert_eq!(animation.value_signal().peek(), 7.0);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(runs.get(), initial + 1, "real time still publishes");
            let settled = tickable.tick(Duration::from_millis(100));
            assert!(!settled.still_active && settled.signal_key.is_some());
            assert_eq!(animation.value_signal().peek(), 14.0);
            assert!(!tickable.tick(Duration::ZERO).still_active);
        });
    }
    #[test]
    fn zero_delta_still_lands_instant_duration_and_dead_animation_owner_writes_nothing() {
        openapp_test_worker::on_main(|| {
            let instant = animated(1.0_f32, Duration::ZERO, Easing::Linear);
            instant.animate_to(9.0);
            let mut instant_tick = AnimatedTickable {
                inner: Rc::downgrade(&instant.inner),
            };
            let outcome = instant_tick.tick(Duration::ZERO);
            assert!(!outcome.still_active && outcome.signal_key.is_some());
            assert_eq!(instant.value_signal().peek(), 9.0);
            assert_eq!(instant_tick.tick(Duration::ZERO).signal_key, None);
            // V2 SignalScope owns computations, not signal cells. The actual
            // animation owner controls this tickable's Weak lifetime.
            let animation = animated(0.0_f32, Duration::from_millis(200), Easing::Linear);
            animation.animate_to(14.0);
            let retained_value = animation.value_signal();
            let weak = Rc::downgrade(&animation.inner);
            let mut dead_tick = AnimatedTickable {
                inner: weak.clone(),
            };
            drop(animation);
            assert!(
                weak.upgrade().is_none(),
                "dropping Animated retires its actual state owner"
            );
            let outcome = dead_tick.tick(Duration::ZERO);
            assert!(!outcome.remove && !outcome.still_active);
            assert_eq!(
                retained_value.peek(),
                0.0,
                "the independently retained signal is not written"
            );
            assert_eq!(outcome.signal_key, None);
            assert_eq!(outcome.t, None);
        });
    }
}
