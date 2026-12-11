//! [`Switch`] — an on/off toggle switch, visually distinct from a checkbox.
//!
//! # State model — the caller's `Signal<bool>`
//!
//! The caller passes its own `Signal<bool>` to [`Switch::new`] / [`switch`];
//! that signal IS the source of truth, and the switch holds no state of its
//! own. `paint()` reads it with `Signal::get()` (subscribing, so a write
//! slides the thumb on the next frame) and `handle()` writes the flipped value
//! back to it, so every reader of the same signal observes each flip.
//!
//! # Interaction
//!
//! - **Pointer.** A primary-button click anywhere on the track or thumb
//!   writes the flipped value to the bound signal — the only change channel;
//!   observe the signal with an `effect`. While [`Switch::disabled`] reads
//!   `true` the click is ignored.
//! - **Keyboard.** The switch is focusable, and Space (and Return) toggle it.
//!   Disabled suppresses keyboard activation too.
//!
//! # Accessibility
//!
//! `Switch` publishes [`openapp_a11y::AxRole::Switch`] with its on / off state
//! as the two-state `checked` value, so a screen reader announces it as on or
//! off and re-announces each toggle; the disabled flag rides along, and the
//! optional [`Switch::label`] supplies the accessible name.
//!
//! # Construct
//!
//! Via [`switch`] (free-fn shorthand) or [`Switch::new`]; both take the
//! app's `Signal<bool>`:
//!
//! ```ignore
//! use openapp_widgets::{switch, Switch};
//! use openapp_signals::Signal;
//!
//! let on = Signal::new(false);
//! switch(on.clone()).label("Wi-Fi");
//! // React to changes by observing the Signal (there is no callback):
//! let _watch = openapp_signals::effect(move || println!("now {}", on.get()));
//! ```

use openapp_signals::SignalBinding;
use std::cell::RefCell;

use openapp_geo::space::{Committed, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::Size;
type Point = SpacePoint<Committed>;
type Rect = SpaceRect<Committed>;
use openapp_paint::Paint;
// Phase 4.6 (P4.6.4) — Switch's on/off bit lives in a `Signal<bool>` per
// ARCH §3.2 (state in signals, not widget fields).

use openapp_style::{AccessibilityPreferences, StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_widget::{
    spring, Animated, EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, SpringConfig,
    UiEvent, Widget,
};

/// A macOS-style on/off toggle switch — visually
/// distinct from [`Checkbox`](crate::Checkbox).
///
/// The on/off state is signal-backed (the app's [`SignalBinding<bool>`], passed to
/// [`Self::new`]); the widget holds the signal
/// handle, not a `bool` field, and all trait methods take `&self`. See the
/// module docs for the binding model, the
/// pointer/keyboard interaction, and the `AxRole::Switch` a11y publish.
///
/// Construct via [`switch`] (free-fn shorthand) or [`Switch::new`]:
///
/// ```ignore
/// use openapp_widgets::{switch, Switch};
/// use openapp_signals::Signal;
///
/// let wifi = Signal::new(true);
/// let sw = switch(wifi).label("Wi-Fi");
/// let plain = Switch::new(Signal::new(false)).disabled(true);
/// ```
pub struct Switch {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// The two-state on/off bit. State lives in a
    /// `Signal<bool>`, NOT a `bool`/`Cell<bool>` widget field: the
    /// caller's signal, passed to [`Self::new`].
    value: SignalBinding<bool>,

    /// Optional adjacent label text. `impl Into<MaybeSignal<String>>` — static or
    /// reactive. Default the empty string (no label painted, no AT name).
    /// When non-empty, supplies the accessible name.
    label: MaybeSignal<String>,

    /// Reactive disabled flag. Default
    /// `MaybeSignal::value(false)`. When `true`, pointer/keyboard
    /// activation is suppressed and the switch paints at reduced opacity;
    /// the AT node publishes `disabled = true`. The runtime produces the
    /// arena DISABLED bit from it.
    is_disabled: MaybeSignal<bool>,

    /// Per-paint paragraph cache for the label (mirrors
    /// [`crate::Checkbox`]'s `cached_label`). `RefCell` per the framework's
    /// interior-mutability discipline — `paint` is `&self`.
    /// Rebuilt only on a (text, font_size, color) signature change so
    /// steady-state paint allocates nothing. `None` until the first paint
    /// shapes a non-empty label.
    cached_label: crate::typography::LabelCache,

    /// Thumb-slide animation: the fraction of the thumb's travel, `0.0`
    /// (off, left) → `1.0` (on, right), driven by a physics [`spring`]
    /// ([`SpringConfig::default`]'s underdamped preset), so the thumb
    /// OVERSHOOTS its resting spot and settles back — the fraction briefly
    /// exceeds `[0, 1]` by design (paint bounds the excursion). Lazily
    /// minted on the first user activation (the `RadioGroup::select_pop` /
    /// `DisclosureGroup::ensure_animated` idiom — `spring()` needs the
    /// active animation scope, which exists on the event/paint paths but
    /// not necessarily at construction). `None` until then; `paint` treats
    /// `None` — and a settled animation — as the side `value` dictates, so
    /// the initial render and external two-way-binding writes (which never
    /// run [`Self::activate`]) stay in sync without sliding. The spring is
    /// the `Feedback` motion role's curve; when that role's length is zero
    /// (the `instant` scale reduce motion installs) the thumb
    /// snaps instead.
    slide: RefCell<Option<Animated<f32>>>,
    /// The motion scale of the cascade this widget sits in,
    /// stamped on the layout pass; its transitions read their role from it
    /// (`openapp_style::defaults::motion`). Reduce motion arrives as the
    /// `instant` scale.
    motion: std::cell::Cell<openapp_style::MotionScale>,

    /// **CARD B5 — the STATES axis.** The ONE [`StyleSlots`] carrier written by
    /// the [`Styleable`] builders (`style` / `hover_style` / `focus_style` /
    /// `active_style` / `disabled_style`). Composed over the default pack
    /// ([`crate::pseudo_state_paint::control_state_fallback`]) at paint time by
    /// [`openapp_style::resolve_style_slots`] — the SAME resolver Button /
    /// TextField / Checkbox use. An unset slot falls back to the default (byte-
    /// identical to pre-B5); a set slot restyling `background` / `color` /
    /// `opacity` reaches the OFF track surface / label ink / disabled dim.
    slots: StyleSlots<StyleProps>,
    /// focus-outline — the retained outline reach `paint_overflow` reads.
    effects: openapp_widget::SurfacePaintState,
}

impl Switch {
    /// Construct an on/off switch bound to the app's `value`.
    ///
    /// The supplied signal is the source of truth: `paint()` reads it and a
    /// user activation writes the negated value back to it, so every other
    /// reader of the same signal observes each flip. The switch mints no cell
    /// of its own.
    pub fn new(value: impl Into<SignalBinding<bool>>) -> Self {
        let value: SignalBinding<bool> = value.into();
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            value,
            label: MaybeSignal::value(String::new()),
            is_disabled: MaybeSignal::value(false),
            // GAPS G14 — no AT-name override by default.
            cached_label: crate::typography::LabelCache::default(),
            // Lazily minted on first user activation (needs the animation scope).
            slide: RefCell::new(None),
            motion: std::cell::Cell::new(openapp_style::MotionScale::baseline()),
            // CARD B5 — empty STATES carrier; unset slots fall back to the
            // default pack (byte-identical to a switch with no `Styleable`).
            slots: StyleSlots::default(),
            effects: openapp_widget::SurfacePaintState::default(),
        }
    }

    /// Set the optional adjacent label. `impl
    /// Into<MaybeSignal<String>>` — pass a `&str`, `String`,
    /// `Signal<String>`, or `MaybeSignal<String>`. The label supplies the
    /// AT accessible name and is painted to the right of the track. Default
    /// (no call): no label.
    pub fn label(mut self, label: impl Into<MaybeSignal<String>>) -> Self {
        self.label = label.into();
        self
    }

    /// Disable the switch — pointer/keyboard activation is suppressed (no
    /// toggle, no Signal write); the switch paints at reduced opacity; the AT
    /// node publishes `disabled = true`. Default `MaybeSignal::value(false)`.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Internal: perform one user activation — flip the bound signal to its
    /// negation (the Signal write IS the change notification). Shared by
    /// the pointer (`MouseUp`) and keyboard (Space/Return `KeyDown`) arms of
    /// [`Widget::handle`].
    ///
    /// **Load-bearing.** The `self.value.set_if_changed(next)` write below is the real
    /// mechanism the controlled-binding (round-trip) and uncontrolled-default
    /// behavioral tests assert.
    fn activate(&self) {
        // `peek` (non-subscribing) for the activation read — paint already
        // registers the repaint edge via `value.get()`; the activation path
        // must not register a spurious subscription.
        let next = !self.value.peek();
        self.value.set_if_changed(next);
        // Spring the thumb toward its new side — the underdamped default
        // preset overshoots the resting spot and settles back. `animate_to`
        // continues from the current fraction, so a rapid re-toggle
        // reverses mid-flight instead of jumping; the first activation
        // seeds the spring at the PRE-toggle side so the slide visibly
        // crosses. Card `w3-25`: a zero-length `Feedback` role (the
        // `instant` scale — reduce motion) snaps the thumb instead.
        let snap = openapp_style::defaults::motion(
            &self.motion.get(),
            openapp_style::defaults::MotionRole::Feedback,
        )
        .0
        .is_zero();
        {
            let mut slide = self.slide.borrow_mut();
            let anim = slide.get_or_insert_with(|| {
                let pre_toggle = if next { 0.0 } else { 1.0 };
                spring(pre_toggle, SpringConfig::default())
            });
            let target = if next { 1.0 } else { 0.0 };
            if snap {
                anim.snap_to(target);
            } else {
                anim.animate_to(target);
            }
        }
    }

    /// Test-only: whether the thumb-slide animation is currently running
    /// (launched by a user activation through `activate`, not yet settled).
    /// `false` before any user activation — the animation is lazily minted
    /// by the first real toggle.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn slide_animating_for_test(&self) -> bool {
        self.slide
            .borrow()
            .as_ref()
            .is_some_and(|a| a.is_animating())
    }

    /// Test-only: drive one user activation through the SAME production
    /// `activate` path the pointer/keyboard arms use (flips the bound
    /// signal, launches the thumb slide). Mirrors
    /// `RadioGroup::select_for_test`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn activate_for_test(&self) {
        self.activate();
    }
}

/// **CARD B5 — the STATES axis.** `Switch` gets the shared [`Styleable`] surface
/// (`.style()` / `.hover_style()` / `.focus_style()` / `.active_style()` /
/// `.disabled_style()`) over its ONE [`StyleSlots`] carrier — the SAME trait
/// (and resolution precedence) `Button` / `TextField` / `Checkbox` carry.
impl Styleable for Switch {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        // Its surface fill and its focus ring, in every pseudo-state — the
        // persistent ON state included, which is this control's ON track
        // (card `styleable-adoption`); no padding, border band, radius or
        // shadow of its own.
        matches!(
            target,
            StyleTarget::Background
                | StyleTarget::Outline
                | StyleTarget::Hover
                | StyleTarget::Focus
                | StyleTarget::Active
                | StyleTarget::Selected
                | StyleTarget::Disabled
        )
    }
}

/// Shorthand free fn — equivalent to [`Switch::new`]: `switch(on).label("Wi-Fi")`
/// binds the switch to the caller's `Signal<bool>`. Every catalog widget
/// ships a lowercase free fn next to `Type::new` (`button()`, `checkbox()`,
/// `radio_group()`, `toggle_button()`, …).
pub fn switch(value: impl Into<SignalBinding<bool>>) -> Switch {
    let value: SignalBinding<bool> = value.into();
    Switch::new(value)
}

// The thumb sits inset from the track edge by this fraction of the track
// height so it reads as a sliding pill rather than touching the rim. Pure
// geometry — no inlined color.
const THUMB_INSET_FRAC: f32 = 0.12;
// Mid-flight squash-and-stretch: the thumb widens into a pill by up to this
// fraction of its diameter at mid-travel (zero at the settled endpoints).
const THUMB_STRETCH_FRAC: f32 = 0.25;
// The spring's travel fraction deliberately overshoots [0, 1]; bound the
// excursion so a pathological frame can never fling the thumb off-track.
const SLIDE_OVERSHOOT_BAND: f32 = 0.25;

/// **The intrinsic size (pure arithmetic half).** The
/// switch's track-pill + optional label + 3/3/3/6 padding box from the
/// PRE-SHAPED label `intrinsic_size()` (`None` ⇒ empty label) + the theme
/// `font_size`/`line_height`. Shared by `Renderable::layout` and
/// [`switch_intrinsic`] so the live measure and the first-class style source
/// never drift.
fn switch_intrinsic_from_label(
    label_size: Option<Size>,
    font_size: f32,
    line_height: f32,
    spacing: &openapp_style::SpacingScale,
) -> Size {
    let line_h = match label_size {
        None => font_size * line_height,
        Some(s) => s.height.max(font_size * line_height),
    };
    let track_h = line_h;
    let track_w = track_h * 1.75;
    let (label_width, gap) = match label_size {
        None => (0.0, 0.0),
        Some(s) => (s.width, font_size * 0.4),
    };
    crate::control_geometry::intrinsic(
        Size {
            width: track_w,
            height: track_h,
        },
        Size {
            width: label_width,
            height: line_h,
        },
        gap,
        spacing,
    )
}

/// **The intrinsic size (the closure source).** The
/// switch's theme-derived, width-INDEPENDENT intrinsic — shapes the label
/// (if any) against the theme then applies
/// [`switch_intrinsic_from_label`]. The `measure_context` closure ignores
/// its width arg and returns this constant `Size`. No cache write (the lift
/// stays in `layout`/`paint`).
fn switch_intrinsic(label: &str, theme: &openapp_style::ComputedStyle) -> Size {
    let label_size = if label.is_empty() {
        None
    } else {
        Some(crate::typography::label_size(theme, label, theme.font_size))
    };
    switch_intrinsic_from_label(
        label_size,
        theme.font_size,
        theme.line_height,
        &theme.spacing,
    )
}

impl Renderable for Switch {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let style = self.paint_style(ctx);
        let line_h = style.computed.font_size * ctx.theme.line_height;
        let (track_rect, label_bounds) = crate::control_geometry::regions(
            bounds,
            Size {
                width: line_h * 1.75,
                height: line_h,
            },
            style.computed.font_size * 0.4,
            ctx.direction.is_rtl(),
            &ctx.theme.spacing,
        );
        if track_rect.size.height <= 0.0 || track_rect.size.width <= 0.0 {
            return;
        }

        // Fully-rounded pill — corner radius == half the track height.
        let track_radius = track_rect.size.height / 2.0;
        self.paint_fill(ctx, track_rect, track_radius, &style);
        self.paint_mark(ctx, track_rect, &style);
        self.paint_ring(ctx, track_rect, track_radius, &style);
        self.paint_label(ctx, label_bounds, &style);
    }
}

/// The switch paint body's resolved cascade (one per paint).
struct SwitchPaintStyle {
    /// The resting reading: the label ink and the OFF track.
    computed: openapp_style::ComputedStyle,
    /// The lit reading (the `selected` slot applied): the ON track.
    lit: openapp_style::ComputedStyle,
    /// The resting fallback pack (the ring's armed reach reads it).
    resting_pack: openapp_style::StyleSlots,
    /// The thumb-slide fraction, 0.0 (off) → 1.0 (on), with the bounce.
    slide_t: f32,
    ink: openapp_paint::Color,
}

// Card `w3-28c` — the layers `Renderable::paint` runs, in order (the
// paint-body convention: style → fill → mark → ring → label).
impl Switch {
    /// The paint body's cascade (the paint-body convention's
    /// `paint_style`). OWNS the paint SUBSCRIPTIONS (the pseudo bits, the
    /// prefs, `value`, the slide fraction) and ONE slot resolution per reading
    /// (resting and lit), plus the inks every layer takes from them.
    fn paint_style(&self, ctx: &PaintCtx<'_>) -> SwitchPaintStyle {
        // ── Paint-body preamble (ARCH §8.4.1) ── the runtime produces
        // `pseudo::DISABLED` before paint (card w3-05: the own `.disabled(..)`
        // input OR a disabled ancestor), so this body only READS the bits.

        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let prefs = AccessibilityPreferences::signal().get();

        // §3.2 read-tracking — read the on/off bit via the subscribing
        // `get()` so the widget auto-subscribes; a write (in `handle`, or
        // caller-driven two-way binding) marks this widget paint-dirty.
        // THIS is the load-bearing controlled-binding read: painting
        // reflects `value.get()`.
        let is_on = self.value.get();

        // Thumb-slide fraction, 0.0 (off/left) → 1.0 (on/right): the
        // animated value while a user toggle is in flight (subscribing
        // `get()` so each tick repaints), else the side `is_on` dictates.
        // The spring overshoots [0, 1] by design (the visible bounce);
        // only the pathological excursion is bounded. The settled
        // fallback — rather than the animation's last value — keeps
        // external two-way-binding writes (which never run `activate`)
        // in sync: they draw the new side directly, no slide.
        let slide_t = match self.slide.borrow().as_ref() {
            Some(a) => {
                let t = a
                    .value_signal()
                    .get()
                    .clamp(-SLIDE_OVERSHOOT_BAND, 1.0 + SLIDE_OVERSHOOT_BAND);
                if a.is_animating() {
                    t
                } else if is_on {
                    1.0
                } else {
                    0.0
                }
            }
            None => {
                if is_on {
                    1.0
                } else {
                    0.0
                }
            }
        };

        // Resolve both materials through the same transient-state policy.
        let crate::pseudo_state_paint::TwoStateStyle {
            computed,
            lit,
            resting_pack,
        } = crate::pseudo_state_paint::resolve_two_state_style(
            &ctx.theme,
            ctx.app_theme(),
            &self.slots,
            prefs,
            psr,
        );
        // Disabled dims the whole control per ARCH §8.4 — the runtime's ONE
        // state layer (`state_opacity` below, card w3-03), never a per-colour
        // alpha here.

        // Heat 1 / U6-10 — the ON track is the resolved `selected` slot's fill
        // (stock: the brand accent); Heat 1 / U5-5 — the OFF track is the
        // resting reading's resolved surface (stock: `surface`). Both are read
        // as PAINTS in `paint_fill`.
        // The label keeps the cascaded foreground — it is TEXT, not chrome.
        let ink = computed.ink(ctx.app_theme());
        SwitchPaintStyle {
            computed,
            lit,
            resting_pack,
            slide_t,
            ink,
        }
    }

    /// Track fill: OFF paints the resting reading's surface, ON the lit
    /// reading's `selected` fill, each as a PAINT (a declared gradient paints
    /// as one; a declared transparent lit fill paints nothing). While a toggle
    /// is in flight the lit paint fades in OVER the surface under
    /// `push_layer(slide_t)`; at the settled endpoints the track is ONE op of
    /// one reading, so settled frames are exact.
    ///
    /// `paint_fill`: the track with its pointer layer, then
    /// the unconditional track frame.
    fn paint_fill(
        &self,
        ctx: &mut PaintCtx<'_>,
        track_rect: Rect,
        track_radius: f32,
        style: &SwitchPaintStyle,
    ) {
        let SwitchPaintStyle {
            ref computed,
            ref lit,
            slide_t,
            ..
        } = *style;
        let theme = ctx.app_theme();
        let surface = crate::pseudo_state_paint::resting_surface_fill(computed, theme);
        let lit_fill = lit.fill(theme);
        // The TRACK carries the pointer layer (card `w3-13`) — the same
        // surface the ON fill lands on, so a caller's `.selected_style(..)`
        // keeps answering the pointer. The layer is the last op over the
        // track, so it composes over whichever reading shows.
        let wash = lit.wash_ink(theme);
        let frame = computed.border(theme);
        let t = slide_t.clamp(0.0, 1.0);
        if t <= 0.0 || t >= 1.0 {
            let fill = if t >= 1.0 { lit_fill } else { surface };
            openapp_widget::paint_resolved_surface(
                ctx,
                track_rect,
                track_radius,
                &openapp_widget::ResolvedSurface::new(
                    fill,
                    wash,
                    openapp_style::ResolvedBorder::NONE,
                    openapp_paint::Shadow::NONE,
                ),
            );
        } else {
            ctx.painter.fill_rrect(track_rect, track_radius, &surface);
            ctx.painter.push_layer(t);
            ctx.painter.fill_rrect(track_rect, track_radius, &lit_fill);
            ctx.painter.pop_layer();
            openapp_widget::paint_resolved_surface(
                ctx,
                track_rect,
                track_radius,
                &openapp_widget::ResolvedSurface::new(
                    // The layer alone: the two fills are already down.
                    Paint::Solid(openapp_style::palette::NEUTRAL_TRANSPARENT),
                    wash,
                    openapp_style::ResolvedBorder::NONE,
                    openapp_paint::Shadow::NONE,
                ),
            );
        }

        // Track frame — UNCONDITIONAL, for BOTH states and every mid-slide
        // `t` (a state-gated outline would pop in/out during the toggle, and
        // the switch family reads consistently with one silhouette). The
        // focus ring stays a SEPARATE, heavier stroke laid on top. It is the
        // OFF track's only silhouette, so it is the resting reading's resolved
        // border — stock THE derived border ink (`defaults::border`, ≥ 3:1,
        // the resting pack's base; heat 1 / U5-5) — a role, never the
        // inherited text ink. It dims with the rest of the control in the
        // runtime's one disabled layer.
        if frame.is_visible() {
            ctx.painter.stroke_rrect(
                track_rect,
                track_radius,
                &Paint::Solid(frame.color),
                &openapp_paint::Stroke::default().with_width(frame.width),
            );
        }
    }

    /// Thumb — a circle that slides from the left edge (off) to the
    /// right edge (on). The slide IS the macOS-style on/off affordance;
    /// its x-position is the second witness that `is_on` reached the
    /// visual.
    ///
    /// `paint_mark`: the thumb at the slide fraction, with
    /// the mid-travel stretch and the halfway ink flip.
    fn paint_mark(&self, ctx: &mut PaintCtx<'_>, track_rect: Rect, style: &SwitchPaintStyle) {
        let SwitchPaintStyle { slide_t, .. } = *style;
        let track_h = track_rect.size.height;
        let track_w = track_rect.size.width;
        let track_origin = track_rect.origin;
        let thumb_inset = track_h * THUMB_INSET_FRAC;
        let thumb_d = (track_h - 2.0 * thumb_inset).max(0.0);
        // Interpolate between the left (off) and right (on) resting
        // positions by the slide fraction — 0.0/1.0 when settled, so the
        // endpoints match the pre-animation binary placement exactly; the
        // spring's overshoot carries the thumb PAST its resting spot
        // toward the rim before it settles back.
        let thumb_left = track_origin.x + thumb_inset;
        let thumb_right = track_origin.x + track_w - thumb_inset - thumb_d;
        let (thumb_left, thumb_right) = if ctx.direction.is_rtl() {
            (thumb_right, thumb_left)
        } else {
            (thumb_left, thumb_right)
        };
        // Squash-and-stretch: widen the thumb into a pill by up to
        // THUMB_STRETCH_FRAC at mid-travel. The bump term `4t(1-t)` is
        // zero at BOTH settled endpoints (t == 0.0 / 1.0), so settled
        // paints keep the exact circular thumb the tests pin.
        let mid = slide_t.clamp(0.0, 1.0);
        let bump = 4.0 * mid * (1.0 - mid);
        let thumb_w = (thumb_d * (1.0 + THUMB_STRETCH_FRAC * bump))
            .min((track_w - 2.0 * thumb_inset).max(0.0));
        // Keep the stretched/overshooting pill inside the track: the rim
        // margin never exceeds the resting inset, so the clamp is inert
        // for every settled position. (`min`-then-`max`, NOT `f32::clamp`
        // — degenerate tiny tracks could invert the bounds and panic.)
        let rim = thumb_inset.min(1.0);
        let thumb_center = thumb_left + (thumb_right - thumb_left) * slide_t + thumb_d * 0.5;
        let thumb_x = (thumb_center - thumb_w * 0.5)
            .min(track_origin.x + track_w - thumb_w - rim)
            .max(track_origin.x + rim);
        let thumb_rect = Rect {
            origin: Point::new(thumb_x, track_origin.y + thumb_inset),
            size: Size {
                width: thumb_w,
                height: thumb_d,
            },
        };
        // Thumb color: the lit reading's paired ink (stock `on_primary`, the
        // role that exists to be readable on an accent fill) once the thumb is
        // riding the ON track, and THE derived silhouette ink
        // (`defaults::border`, ≥ 3:1, following `Theme::lines.border` and
        // increase-contrast) while it sits on the OFF track (heat 1 / U5-5). Not `defaults::handle` — the same
        // value, but w5-151 reserves that role for a part the user DRAGS (a
        // resize cursor on it); the knob is clicked, its fill is the control's
        // OFF silhouette.
        //
        // The OFF knob may NOT be `surface`: the OFF track is `surface` too
        // (card C7 keeps that fill and frames the track instead of darkening
        // it — `behav_switch_off_track_contrast.rs`), so a surface knob would
        // vanish.
        //
        // During the slide the thumb FLIPS at the halfway point rather than
        // cross-fading: a counter-fade would render it the exact same 50/50
        // mix as the track at `t == 0.5` (invisible thumb). The flip is exact
        // at the settled endpoints.
        let thumb_color = if slide_t < 0.5 {
            openapp_style::defaults::border(ctx.app_theme())
        } else {
            style.lit.ink(ctx.app_theme())
        };
        ctx.painter
            .fill_rrect(thumb_rect, thumb_d / 2.0, &Paint::Solid(thumb_color));
    }

    /// focus-outline — the resolved slot stack's ring around the TRACK (the
    /// stock `focus` slot carries `defaults::focus_outline`; keyboard-only
    /// via `focus_visible`). Painted BEFORE the empty-label early-return
    /// below so a label-less switch still shows it, and outside the track so
    /// it reads against the page even when the ON track shares its accent.
    fn paint_ring(
        &self,
        ctx: &mut PaintCtx<'_>,
        track_rect: Rect,
        track_radius: f32,
        style: &SwitchPaintStyle,
    ) {
        let computed = &style.computed;
        let resting_pack = &style.resting_pack;
        let armed = openapp_style::armed_outline_reach(&self.slots, resting_pack);
        self.effects.paint_outline(
            ctx,
            track_rect,
            track_radius,
            computed.outline(ctx.app_theme()),
            armed,
        );
    }

    /// Paint the optional label paragraph (signature-cached). An empty
    /// label paints nothing. Subscribing to the label signal keeps the
    /// widget re-painted on reactive label changes.
    ///
    /// `paint_label`: OWNS the `label` subscription; the
    /// paragraph comes from the signature-keyed label cache.
    fn paint_label(&self, ctx: &mut PaintCtx<'_>, label_bounds: Rect, style: &SwitchPaintStyle) {
        self.cached_label.paint(
            ctx,
            &self.label.get(),
            style.computed.font_size,
            style.ink,
            label_bounds,
            true,
        );
    }
}

impl openapp_widget::Sizable for Switch {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Switch {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for Switch {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Switch {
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

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }
    // Card `w3-03`: this node's state-rung opacity — its declaration over the
    // SAME pack and states its paint resolves — for the runtime's state layer.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &crate::pseudo_state_paint::control_state_fallback(
                theme,
                crate::pseudo_state_paint::TwoStateReading::Resting,
            ),
            crate::pseudo_state_paint::selected_states(state, false),
        )
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    /// focus-outline — the ring around the track may overhang the bounds.
    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.effects.outline_reach()
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.effects.painted_outline_reach()
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        crate::control_activation::dispatch(
            e,
            self.is_disabled.get(),
            ctx.press_released_outside(),
            crate::control_activation::ActivationKeys::SpaceEnter,
            || self.activate(),
        )
        .unwrap_or(EventResult::Ignored)
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// Stamp the cascade's motion scale for the transitions.
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.motion.set(cascade.motion);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn type_name(&self) -> &'static str {
        "Switch"
    }

    /// **Intrinsic-SSOT.**
    /// The switch's intrinsic (track pill + optional label + padding) is
    /// width-INDEPENDENT, so it declares `switch_intrinsic` — the same
    /// `switch_intrinsic_from_label` arithmetic `Renderable::layout`
    /// resolves — and lets the default `Widget::measure_context` derive the
    /// connected tree's measure closure (the intrinsic-SSOT law, widget.rs).
    /// (The ruling-table default was Mechanism A; MOVED to B because the
    /// intrinsic shapes a label against `theme.font_size`/`color`, which
    /// `taffy_style_contribution` is not handed.)
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let theme = ctx.theme();
        let label = self.label.get();
        Some(switch_intrinsic(&label, theme).into())
    }

    /// Switch consents to keyboard activation — Space/Return on a focused
    /// Switch drives the runtime's PRESSED transition arm (visual) AND
    /// reaches [`Widget::handle`]'s KeyDown arm (the toggle). Same
    /// activation-consent contract as [`crate::Button`] /
    /// [`crate::Checkbox`] / [`crate::ToggleButton`].
    fn activates_on_space_enter(&self) -> bool {
        true
    }

    /// AccessKit accessibility node. Publishes the
    /// existing [`openapp_a11y::AxRole::Switch`] (NO new role variant, NO
    /// `openapp-a11y` edit — `AxRole::Switch` already exists at
    /// `openapp-a11y/src/lib.rs:107` and maps to `accesskit::Role::Switch`
    /// at `:265`) with:
    /// - the on/off toggle exposed as `AxState.checked`
    ///   (`Some(true)` = on / `Some(false)` = off), tracking the bound
    ///   `Signal<bool>` so AT (VoiceOver) re-announces on each flip;
    /// - the disabled flag via `AxState.disabled`;
    /// - the optional label as the AT name (`None` when no label is set).
    ///
    /// Non-subscribing reads (`peek` / `MaybeSignal::get` at a non-paint
    /// call site) — the paint-side `value.get()` already registers the
    /// repaint edge; the framework's `accessibility_dirty` propagation
    /// republishes the node when the toggle/disabled state changes.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        let state = openapp_widget::AxState::default()
            // Two-state on/off published as the one "is this on" carry
            // (heat 1 / U6-2) — the `accesskit::Role::Switch` toggled property.
            .with_checked(Some(self.value.peek().into()))
            .with_disabled(self.is_disabled.get());
        let label = self.label.get();
        // GAPS G14 — explicit `.accessibility_label(..)` wins; else the
        // empty-aware label fallback (`None` when the label is empty).
        let label_name = if label.is_empty() { None } else { Some(label) };
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Switch)
                .with_name(label_name)
                .with_state(state),
        )
    }
}
