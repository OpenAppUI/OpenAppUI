//! [`Checkbox`] — a two-state (or tri-state) toggle control with a label.
//!
//! `Checkbox` is a signal-backed interactive leaf control built on the same
//! controls paint preamble [`Button`](crate::Button) /
//! [`ToggleButton`](crate::ToggleButton) use.
//!
//! # State model (state lives in signals)
//!
//! The checked state is held in a [`Signal<bool>`] handle, **not** a
//! `bool`/`Cell<bool>` widget field — all three trait methods take
//! `&self` and the widget never mutates its own fields. There is ONE
//! binding mode, mirroring [`ToggleButton`](crate::ToggleButton): the caller
//! passes its own signal to [`Checkbox::new`] / [`checkbox`]; that signal IS
//! the source of truth. `paint()` reads it via `Signal::get()`
//! (auto-subscribing through the read-tracking model) and `handle()` writes
//! the toggled value back to it, so an external reader of the same signal
//! observes each flip.
//!
//! Paint invalidation flows through the signal write itself
//! (a handler that writes a `Signal` enqueues on `SignalRuntime`'s dirty
//! queue; there is no explicit repaint call); there is no `Cell<T>` +
//! repaint bandage.
//!
//! # Tri-state — ONE value
//!
//! `Checkbox` is a two-state (or tri-state) toggle. The box holds ONE
//! [`TriState`] read:
//! [`Checkbox::value`] binds either a two-state `Signal<bool>` (Off / On) or
//! a tri-state `Signal<TriState>` ([`CheckValue`]). `Indeterminate` paints
//! the dash (distinct from the checked tick and the empty box) and publishes
//! `checked = None` (`AxState`'s tri-state encoding). A user toggle walks the
//! total transitions [`TriState::toggled`]: `Indeterminate → On → Off → On`,
//! so an indeterminate box is always left by its first activation and every
//! state stays reachable.
//!
//! # Interaction
//!
//! - **Pointer.** A primary-button click inside the widget bounds toggles
//!   the state ([`TriState::toggled`]) — the post-toggle value is written
//!   to the bound Signal, which is the ONLY change channel (observe it with
//!   an `effect`) — unless
//!   [`Checkbox::disabled`] reads `true`, in which case the click is
//!   ignored (no toggle, no write).
//! - **Keyboard.** The widget is focusable
//!   ([`Widget::is_focusable`] returns `true`) and Space activates it
//!   (toggle = Signal write) — the platform checkbox idiom. Disabled
//!   suppresses keyboard activation too.
//!
//! # Accessibility — reuses the existing `AxRole::Checkbox`
//!
//! `Checkbox` publishes [`openapp_a11y::AxRole::Checkbox`] (which already
//! exists — `openapp-a11y/src/lib.rs:95`, doc-commented "Tri-state
//! checkbox (also covers two-state)" — and already maps to
//! `accesskit::Role::CheckBox`). The toggle state is published as the
//! `AxState.checked` tri-state value (`Some(true)` / `Some(false)` /
//! `None` for indeterminate) and the disabled flag via `AxState.disabled`.
//!
//! # Construct
//!
//! Via [`checkbox`] (free-fn shorthand) or [`Checkbox::new`]; both take the
//! label and the app's binding ([`CheckValue`]: a `Signal<bool>` or a
//! `Signal<TriState>`) — the box holds no state of its own:
//!
//! ```ignore
//! use openapp_widgets::{checkbox, Checkbox};
//! use openapp_signals::Signal;
//!
//! let checked = Signal::new(false);
//! checkbox("Notify me", checked.clone());
//! // React to changes by observing the Signal (there is no callback):
//! let _watch = openapp_signals::effect(move || println!("now {}", checked.get()));
//! ```

use openapp_geo::space::{Committed, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Alignment, Size};
use openapp_signals::SignalBinding;
type Point = SpacePoint<Committed>;
type Rect = SpaceRect<Committed>;
use openapp_paint::{Paint, PathBuilder, Stroke, StrokeCap, StrokeJoin, TextBox};
// Phase 4.6 (P4.6.2) — Checkbox's checked bit lives in a `Signal<bool>`
// per ARCH §3.2 (state in signals, not widget fields).

use openapp_signals::Signal;
use openapp_style::{AccessibilityPreferences, StyleProps, StyleSlots, StyleTarget, Styleable};

use openapp_widget::{EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, UiEvent, Widget};

/// A checkbox's value — ONE spelling of the three states:
/// unchecked, checked, or mixed. Bind a `Signal<TriState>` with
/// [`Checkbox::new`] (or [`checkbox`]) for a tri-state box (a "select all" over a partial
/// selection); a plain `Signal<bool>` binds a two-state box. Activation is
/// total: Off and Indeterminate go to On, On goes to Off.
///
/// ```ignore
/// let all = Signal::new(TriState::Indeterminate);
/// checkbox("Select all", all.clone());
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TriState {
    /// Unchecked — the empty box.
    #[default]
    Off,
    /// Checked — the tick.
    On,
    /// Neither — the dash (a "some of these" summary of child boxes).
    Indeterminate,
}

impl TriState {
    /// The state one user activation leaves: `Indeterminate → On`,
    /// `On → Off`, `Off → On` (total — every state is left).
    pub fn toggled(self) -> Self {
        match self {
            TriState::Off | TriState::Indeterminate => TriState::On,
            TriState::On => TriState::Off,
        }
    }
}

impl From<bool> for TriState {
    fn from(on: bool) -> Self {
        if on {
            TriState::On
        } else {
            TriState::Off
        }
    }
}

/// What a [`Checkbox`] binds: a two-state `SignalBinding<bool>` (`false` = Off,
/// `true` = On) or a tri-state `SignalBinding<TriState>`. Both whole signals and
/// projected fields convert directly into this input. Either way the widget
/// reads ONE [`TriState`] and writes the toggled value back.
#[derive(Clone)]
#[non_exhaustive]
pub enum CheckValue {
    /// A two-state box.
    TwoState(SignalBinding<bool>),
    /// A tri-state box.
    TriState(SignalBinding<TriState>),
}

impl From<Signal<bool>> for CheckValue {
    fn from(value: Signal<bool>) -> Self {
        CheckValue::TwoState(value.into())
    }
}

impl From<Signal<TriState>> for CheckValue {
    fn from(value: Signal<TriState>) -> Self {
        CheckValue::TriState(value.into())
    }
}

impl From<SignalBinding<bool>> for CheckValue {
    fn from(value: SignalBinding<bool>) -> Self {
        Self::TwoState(value)
    }
}
impl From<SignalBinding<TriState>> for CheckValue {
    fn from(value: SignalBinding<TriState>) -> Self {
        Self::TriState(value)
    }
}

impl CheckValue {
    /// The state, subscribing (a paint read).
    fn get(&self) -> TriState {
        match self {
            CheckValue::TwoState(on) => on.get().into(),
            CheckValue::TriState(state) => state.get(),
        }
    }
    /// The state, without subscribing.
    fn peek(&self) -> TriState {
        match self {
            CheckValue::TwoState(on) => on.peek().into(),
            CheckValue::TriState(state) => state.peek(),
        }
    }
    /// Write one activation's result back to the bound signal.
    fn toggle(&self) {
        match self {
            CheckValue::TwoState(on) => on.set_if_changed(self.peek().toggled() == TriState::On),
            CheckValue::TriState(state) => state.set_if_changed(state.peek().toggled()),
        };
    }
}

/// A two-state (or tri-state) toggle control with
/// a text label.
///
/// The checked state is signal-backed (the app's [`CheckValue`], passed to
/// [`Self::new`]); the widget holds the
/// signal handle, not a `bool` field, and all trait methods take `&self`.
/// See the module docs for the binding
/// model, the tri-state ([`TriState`]) value, the pointer/keyboard
/// interaction, and the `AxRole::Checkbox` a11y publish.
///
/// Construct via [`checkbox`] (free-fn shorthand) or [`Checkbox::new`]:
///
/// ```ignore
/// use openapp_widgets::{checkbox, Checkbox};
/// use openapp_signals::Signal;
///
/// let agree = Signal::new(false);
/// let cb = checkbox("I agree", agree);
/// let static_cb = Checkbox::new("Static label", Signal::new(false)).disabled(true);
/// ```
pub struct Checkbox {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    // ── Immutable config — set in `Checkbox::new()`, never changed. ──
    /// Reactive label text (`impl Into<MaybeSignal<String>>`).
    label: MaybeSignal<String>,

    /// The ONE state. State lives in a
    /// `Signal`, NOT a widget field: the caller's signal, passed to
    /// [`Self::new`].
    state: CheckValue,

    /// Reactive disabled flag. Default
    /// `MaybeSignal::value(false)`. When `true`, pointer/keyboard
    /// activation is suppressed and the box paints at reduced opacity;
    /// the AT node publishes `disabled = true`. The runtime produces the
    /// arena DISABLED bit from it.
    is_disabled: MaybeSignal<bool>,

    /// Per-paint paragraph cache for the label (mirrors
    /// [`crate::Button`]'s `cached_label`). `RefCell` per the framework's
    /// interior-mutability discipline — `paint` is
    /// `&self`. Rebuilt only on a (text, font_size, color) signature
    /// change so steady-state paint allocates nothing.
    cached_label: crate::typography::LabelCache,

    /// **CARD B5 — the STATES axis.** The ONE [`StyleSlots`] carrier written by
    /// the [`Styleable`] builders (`style` / `hover_style` / `focus_style` /
    /// `active_style` / `disabled_style`). Composed over the token default pack
    /// ([`control_state_fallback`]) at paint time by
    /// [`openapp_style::resolve_style_slots`]: an unset slot falls back to the
    /// default (byte-identical to pre-B5), a set slot overlays its pseudo-state.
    /// The checkbox's role-driven colors (`accent` / foreground) read the
    /// resolved [`openapp_style::ComputedStyle`], so a slot restyling
    /// `background` / `color` / `opacity` reaches the box surface / ink / dim.
    slots: StyleSlots<StyleProps>,
    /// focus-outline — the retained outline reach `paint_overflow` reads.
    effects: openapp_widget::SurfacePaintState,
}

/// **Mechanism B intrinsic (pure arithmetic half).** The
/// checkbox box-side + gap + label + 3/6 padding box from a PRE-SHAPED label
/// `intrinsic_size()` + the theme `font_size`/`line_height`. Shared by
/// `Renderable::layout` (which passes its already-shaped `label_size`) and
/// `checkbox_intrinsic_from_label_size` so the live measure and the first-class
/// style source never drift.
fn checkbox_intrinsic_from_label_size(
    label_size: Size,
    font_size: f32,
    line_height: f32,
    spacing: &openapp_style::SpacingScale,
) -> Size {
    let line_h = label_size.height.max(font_size * line_height);
    let box_side = line_h;
    let gap = font_size * 0.4;
    crate::control_geometry::intrinsic(
        Size {
            width: box_side,
            height: box_side,
        },
        label_size,
        gap,
        spacing,
    )
}

impl Checkbox {
    /// Construct a checkbox with the given label, bound to the app's `value`:
    /// a two-state `Signal<bool>` or a tri-state `Signal<TriState>`
    /// ([`CheckValue`]). The supplied signal is the source of truth: `paint()`
    /// reads it and a user activation writes the toggled value back to it.
    /// The box mints no cell of its own.
    pub fn new(label: impl Into<MaybeSignal<String>>, value: impl Into<CheckValue>) -> Self {
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            label: label.into(),
            state: value.into(),
            is_disabled: MaybeSignal::value(false),
            // GAPS G14 — no AT-name override by default (label drives the name).
            cached_label: crate::typography::LabelCache::default(),
            // CARD B5 — empty STATES carrier; unset slots fall back to the
            // default pack (byte-identical to a checkbox with no `Styleable`).
            slots: StyleSlots::default(),
            effects: openapp_widget::SurfacePaintState::default(),
        }
    }

    /// Disable the checkbox — pointer/keyboard activation is suppressed
    /// (no toggle, no Signal write); the box paints at reduced opacity; the
    /// AT node publishes `disabled = true`. Default
    /// `MaybeSignal::value(false)`.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Internal: perform one user activation — write the toggled state
    /// ([`TriState::toggled`]: `Indeterminate → On → Off → On`) to the bound
    /// signal (the Signal write IS the change notification). Shared by the
    /// pointer (`MouseUp`) and keyboard (Space `KeyDown`) arms of
    /// [`Widget::handle`].
    ///
    /// **Load-bearing.** Reverting the write drives the
    /// controlled-binding + uncontrolled-default behavioral tests RED — the
    /// signal flip is the real mechanism the tests assert.
    fn activate(&self) {
        // Non-subscribing read inside the toggle — paint already registers
        // the repaint edge; the activation path must not subscribe.
        self.state.toggle();
    }
}

/// **CARD B5 — the STATES axis.** `Checkbox` gets the shared [`Styleable`]
/// surface (`.style()` / `.hover_style()` / `.focus_style()` / `.active_style()`
/// / `.disabled_style()`) over its ONE [`StyleSlots`] carrier — the SAME trait
/// (and therefore the SAME resolution precedence) `Button` / `TextField` carry.
impl Styleable for Checkbox {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        // Its surface fill and its focus ring, in every pseudo-state — the
        // persistent ON state included, which is this control's checked box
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

/// Shorthand free fn — equivalent to [`Checkbox::new`]:
/// `checkbox("Notify me", value)`. Every catalog widget ships a lowercase
/// free fn next to `Type::new`.
pub fn checkbox(label: impl Into<MaybeSignal<String>>, value: impl Into<CheckValue>) -> Checkbox {
    Checkbox::new(label, value)
}

// The indeterminate dash remains inset from the box edges.
const GLYPH_INSET_FRAC: f32 = 0.22;
// Checked artwork is the invariant stroked polyline (w5-116/C1).

impl Renderable for Checkbox {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let style = self.paint_style(ctx);
        let line_h = style.computed.font_size * ctx.theme.line_height;
        let (box_rect, label_bounds) = crate::control_geometry::regions(
            bounds,
            Size {
                width: line_h,
                height: line_h,
            },
            style.computed.font_size * 0.4,
            ctx.direction.is_rtl(),
            &ctx.theme.spacing,
        );
        let box_side = box_rect.size.width;
        if box_side <= 0.0 {
            return;
        }

        // Card `radius-tokens` — the box's silhouette is a RAMP STEP. It used
        // to be `(box_side * 0.18).max(1.0)`, a radius proportional to its own
        // box: at the stock 14pt/1.2 line box that is 3.02px, a value no ramp
        // step names and nothing a brand sets can move. A rounded rect is a
        // token or a capsule, nothing third — and a checkbox is not a capsule,
        // so it is a step. `md` is the step it sat between (3.02 lies almost
        // exactly between `sm` 2.0 and `md` 4.0) and the one that keeps the
        // shipped reading: framedumped side by side, `sm` squares the hollow
        // box's INNER rect (`corner - border` falls to 0.32) so the frame
        // reads as a sharp square inside a soft one, while `md` keeps the
        // inner and outer corners concentric at every text scale.
        let corner = ctx.app_theme().radius.md;
        self.paint_fill(ctx, box_rect, corner, &style);
        if style.is_indeterminate || style.is_checked {
            self.paint_mark(ctx, box_rect, &style);
        }
        self.paint_ring(ctx, box_rect, corner, &style);
        self.paint_label(ctx, label_bounds, &style);
    }
}

/// The checkbox paint body's resolved cascade (one per paint).
struct CheckboxPaintStyle {
    /// The resting reading: the label ink and the page surface come from it.
    computed: openapp_style::ComputedStyle,
    /// The lit reading (the `selected` slot applied): the box fill and glyph.
    lit: openapp_style::ComputedStyle,
    /// The resting fallback pack (the ring's armed reach reads it).
    resting_pack: openapp_style::StyleSlots,
    is_checked: bool,
    is_indeterminate: bool,
    on_accent: openapp_paint::Color,
    ink: openapp_paint::Color,
}

// Card `w3-28c` — the layers `Renderable::paint` runs, in order (the
// paint-body convention: style → fill → mark → ring → label).
impl Checkbox {
    /// The paint body's cascade (the paint-body convention's
    /// `paint_style`). OWNS the paint SUBSCRIPTIONS (the pseudo bits, the
    /// prefs, `checked`, `indeterminate`) and ONE slot resolution per reading
    /// (resting and lit), plus the inks every layer takes from them.
    fn paint_style(&self, ctx: &PaintCtx<'_>) -> CheckboxPaintStyle {
        // ── Paint-body preamble (ARCH §8.4.1) ── the runtime produces
        // `pseudo::DISABLED` before paint (card w3-05: the own `.disabled(..)`
        // input OR a disabled ancestor), so this body only READS the bits.

        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let prefs = AccessibilityPreferences::signal().get();

        // §3.2 read-tracking — read the ONE state via the subscribing `get()`
        // so the widget auto-subscribes; a write (in `handle`) marks this
        // widget paint-dirty. THIS is the load-bearing controlled-binding read.
        let state = self.state.get();
        let is_checked = state == TriState::On;
        let is_indeterminate = state == TriState::Indeterminate;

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

        // The LIT box: the resolved `selected` slot's fill and its paired ink
        // (stock: the brand accent + `on_primary`; a `.selected_style(..)`
        // replaces either, a gradient or a transparent fill included — heat 1 /
        // U6-10).
        let on_accent = lit.ink(ctx.app_theme());
        // The label keeps the cascaded foreground — it is TEXT, not chrome.
        let ink = computed.ink(ctx.app_theme());
        // Heat 1 / U5-5 — the hollow box is the resting reading's resolved
        // surface + border (stock: `surface` framed by `defaults::border`).
        CheckboxPaintStyle {
            computed,
            lit,
            resting_pack,
            is_checked,
            is_indeterminate,
            on_accent,
            ink,
        }
    }

    /// Box background — the lit box (the resolved `selected` fill) or the
    /// hollow box (the resting reading's surface and frame), each through THE
    /// resolved-surface sequence with its pointer layer. All colours come from
    /// the resolved slots — no inlined literals, no inherited text ink.
    ///
    /// `paint_fill`: the lit box (fill + lit wash) or the
    /// hollow box (surface + frame + resting wash).
    fn paint_fill(
        &self,
        ctx: &mut PaintCtx<'_>,
        box_rect: Rect,
        corner: f32,
        style: &CheckboxPaintStyle,
    ) {
        let CheckboxPaintStyle {
            ref computed,
            ref lit,
            is_checked,
            is_indeterminate,
            ..
        } = *style;
        // The BOX carries the pointer layer: it is the surface a pointer is
        // over, and the label beside it is text (card `w3-13`). Painted
        // through THE resolved-surface sequence so the wash composes on the
        // fill in one place — including over a caller's own
        // `.selected_style(..)`.
        let theme = ctx.app_theme();
        let surface = if is_indeterminate || is_checked {
            // Heat 1 / U6-10 — the declared lit fill as a PAINT: a gradient
            // paints as one, a transparent fill paints nothing. The lit
            // reading has no resting frame (its pack has no base).
            openapp_widget::ResolvedSurface::new(
                lit.fill(theme),
                lit.wash_ink(theme),
                lit.border(theme),
                openapp_paint::Shadow::NONE,
            )
        } else {
            // Heat 1 / U5-5 — the hollow box: the resolved surface (a fully
            // transparent declaration falls back to the opaque surface floor)
            // framed by the resolved border.
            openapp_widget::ResolvedSurface::new(
                crate::pseudo_state_paint::resting_surface_fill(computed, theme),
                computed.wash_ink(theme),
                computed.border(theme),
                openapp_paint::Shadow::NONE,
            )
        };
        openapp_widget::paint_resolved_surface(ctx, box_rect, corner, &surface);
    }

    /// `paint_mark`: the dash (indeterminate) or the stroked
    /// tick (checked) on the lit box, in the accent's paired ink.
    fn paint_mark(&self, ctx: &mut PaintCtx<'_>, box_rect: Rect, style: &CheckboxPaintStyle) {
        let CheckboxPaintStyle {
            is_indeterminate,
            on_accent,
            ..
        } = *style;
        let box_side = box_rect.size.width;
        let box_origin = box_rect.origin;
        // Glyph color: the accent's paired ink (`on_accent`), the role
        // that exists precisely to be readable on an accent fill.
        let glyph = on_accent;
        let inset = box_side * GLYPH_INSET_FRAC;
        if is_indeterminate {
            // Dash glyph — a thin horizontal bar centered in the box.
            let bar_h = (box_side * 0.16).max(1.0).min(box_side);
            let dash = Rect {
                origin: Point::new(
                    box_origin.x + inset,
                    box_origin.y + (box_side - bar_h) / 2.0,
                ),
                size: Size {
                    width: box_side - 2.0 * inset,
                    height: bar_h,
                },
            };
            ctx.painter.fill_rect(dash, &Paint::Solid(glyph));
        } else {
            // Checked tick — a real STROKED CHECKMARK polyline.
            //
            // The glyph that ships here used to be a centered filled
            // rounded square, which is point-symmetric about the box
            // center and therefore carries NO checkmark reading: at
            // control sizes it is indistinguishable from a thicker
            // border, so a checked box "reads unchecked" (the Cadence
            // dogfood finding C1).
            //
            // A checkmark is ASYMMETRIC — a short arm descending into
            // the bottom-left, a vertex low in the box, then a long arm
            // RISING to the top-right, terminating HIGHER than the short
            // arm's start. That asymmetry is the whole visual signal;
            // `behav_checkbox_checkmark_is_asymmetric_glyph.rs` pins it
            // as a rendered-pixel quadrant property (plus a
            // stroke-not-fill coverage ceiling), NOT as exact coords —
            // the fractions below are free to be tuned for looks.
            //
            // Geometry is expressed as fractions of `box_side` so the
            // glyph scales with the accessibility text-scale-driven box.
            let pt = |fx: f32, fy: f32| {
                Point::new(box_origin.x + box_side * fx, box_origin.y + box_side * fy)
            };
            let check = PathBuilder::new()
                .move_to(pt(0.25, 0.55)) // short arm start (upper-left of the vertex)
                .line_to(pt(0.44, 0.71)) // the low vertex
                .line_to(pt(0.76, 0.29)) // the rising long arm — ends HIGH
                .build();
            // Round cap + join so the two arms meet cleanly and the
            // stroke terminates softly (a butt/miter checkmark reads as
            // a chevron with clipped tips at small sizes).
            let stroke = Stroke::default()
                .with_width((box_side * 0.14).max(1.5))
                .with_cap(StrokeCap::Round)
                .with_join(StrokeJoin::Round);
            // w5-74 — a glyph: ink, not a rule.
            ctx.painter
                .stroke_glyph(&check, &Paint::Solid(glyph), &stroke);
        }
    }

    /// focus-outline — the resolved slot stack's ring around the BOX (the
    /// stock `focus` slot carries `defaults::focus_outline`; keyboard-only
    /// via `focus_visible`). Outside the box, so it reads against the page
    /// even when the checked box is filled with the same accent.
    fn paint_ring(
        &self,
        ctx: &mut PaintCtx<'_>,
        box_rect: Rect,
        corner: f32,
        style: &CheckboxPaintStyle,
    ) {
        let computed = &style.computed;
        let resting_pack = &style.resting_pack;
        let armed = openapp_style::armed_outline_reach(&self.slots, resting_pack);
        self.effects.paint_outline(
            ctx,
            box_rect,
            corner,
            computed.outline(ctx.app_theme()),
            armed,
        );
    }

    /// Paint the label paragraph (signature-cached, mirroring
    /// Button::paint). Subscribing to the label signal keeps the
    /// widget re-painted on reactive label changes.
    ///
    /// `paint_label`: OWNS the `label` subscription and the
    /// `cached_label` write (rebuilt only on a signature change).
    fn paint_label(&self, ctx: &mut PaintCtx<'_>, label_bounds: Rect, style: &CheckboxPaintStyle) {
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

impl openapp_widget::Sizable for Checkbox {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Checkbox {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for Checkbox {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Checkbox {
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

    /// focus-outline — the ring around the box may overhang the bounds.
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
            crate::control_activation::ActivationKeys::Space,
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

    fn type_name(&self) -> &'static str {
        "Checkbox"
    }

    /// **Intrinsic-SSOT.**
    /// Checkbox's intrinsic (box-side + gap + single-line label + 3/6
    /// padding) is width-INDEPENDENT, so it declares
    /// `checkbox_intrinsic_from_label_size` — the same shaping entry
    /// `Renderable::layout`'s arithmetic routes through — and lets the
    /// default `Widget::measure_context` derive the connected tree's
    /// measure closure (the intrinsic-SSOT law, widget.rs).
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let label = self.label.get();
        let font = crate::typography::font_size(theme, theme.type_scale.body, None);
        let paragraph = crate::typography::paragraph(
            theme,
            ctx.direction(),
            &label,
            font,
            crate::typography::MEASURE_INK,
        );
        let preferred = checkbox_intrinsic_from_label_size(
            openapp_paint::Paragraph::intrinsic_size(&paragraph),
            font,
            theme.line_height,
            &theme.spacing,
        );
        let spacing = theme.spacing.clone();
        let line_h = font * theme.line_height;
        Some(Box::new(move |input| {
            // U5-17: the baseline sits in the box the solve assigns (a known
            // height); the measured size stays the natural one.
            let placed_height = input.height.unwrap_or(preferred.height);
            let placed = Size {
                width: preferred.width,
                height: placed_height,
            };
            let (_, content) = crate::control_geometry::regions(
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    0.0,
                    0.0,
                    placed.width,
                    placed.height,
                ),
                Size {
                    width: line_h,
                    height: line_h,
                },
                font * 0.4,
                false,
                &spacing,
            );
            let origin = openapp_paint::ParagraphPlacement::origin_in(
                &paragraph,
                content,
                TextBox::CapBand,
                Alignment::CenterLeft,
            )
            .y;
            openapp_widget::Measured::new(preferred).with_first_baseline(
                openapp_paint::Paragraph::first_baseline(&paragraph)
                    .map(|baseline| origin + baseline),
            )
        }))
    }

    fn activates_on_space_enter(&self) -> bool {
        true
    }

    /// A checkbox is a Space control (its activation keys are
    /// `ActivationKeys::Space`): Enter neither shows the pressed look nor
    /// toggles it, it belongs to the form's default button.
    fn activates_on_enter(&self) -> bool {
        false
    }

    /// AccessKit accessibility node. Publishes the
    /// existing [`openapp_a11y::AxRole::Checkbox`] (NO new role variant,
    /// NO `openapp-a11y` edit) with:
    /// - the tri-state toggle exposed as `AxState.checked`
    ///   (`Some(AxToggle::Off / On / Mixed)` — `Mixed` is
    ///   said, never inferred from `None`);
    /// - the disabled flag via `AxState.disabled`;
    /// - the visible label as the AT name.
    ///
    /// Non-subscribing reads (`peek` / `MaybeSignal::get` at a non-paint
    /// call site) — the paint-side `checked.get()` already registers the
    /// repaint edge; the framework's `accessibility_dirty` propagation
    /// republishes the node when the toggle/disabled state changes.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // The one "is this on" carry (heat 1 / U6-2).
        let checked = Some(match self.state.peek() {
            TriState::Off => openapp_widget::AxToggle::Off,
            TriState::On => openapp_widget::AxToggle::On,
            TriState::Indeterminate => openapp_widget::AxToggle::Mixed,
        });
        let state = openapp_widget::AxState::default()
            .with_checked(checked)
            .with_disabled(self.is_disabled.get());
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Checkbox)
                // The label; a declared name wins in the runtime's fold (w5-160).
                .with_name(Some(self.label.get()))
                .with_state(state),
        )
    }
}
