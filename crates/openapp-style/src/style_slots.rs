//! [`StyleSlots`] + [`Styleable`] + [`resolve_style_slots`] — the ONE style
//! substrate: one storage for everything a widget declares, and the one
//! resolver that turns it into the [`ComputedStyle`] a widget paints and lays
//! out with.
//!
//! # The storage
//!
//! A widget stores ONE [`StyleSlots<StyleProps>`](StyleSlots): a reactive
//! declaration per pseudo-state (base / hover / focus / active / disabled).
//! The property builders (`.background(..)`, `.font_size(..)`, … —
//! `openapp_widget::Styled`) and `.style(..)` write the SAME base slot; the
//! state builders (`.hover_style(..)`, …) write their state's slot. A stock
//! pack is a static [`StyleSlots<Style>`](StyleSlots).
//!
//! # The resolver
//!
//! [`resolve_style_slots`] is THE composition, and the ONE place a slot's
//! fields are read. Its precedence ladder is stated once, on that function.

use std::borrow::Cow;

use openapp_geo::Insets;

use crate::accessibility::AccessibilityPreferences;
use crate::cascade::{apply_accessibility_scale, apply_pseudo_states, cascade, PseudoStates};
use crate::computed::ComputedStyle;
use crate::style::Style;
use crate::style_props::{Read, StyleProps};

/// One overlay per pseudo-state — the single styling carrier a widget stores
/// instead of five parallel `Style` fields + a `theme_default_styles` gate.
///
/// Generic over what a slot holds: a stock PACK is
/// `StyleSlots<Style>` (static values — themes, `theme_diff` and value
/// equality read it), a widget's own declaration is
/// `StyleSlots<`[`StyleProps`]`>` (reactive per field).
///
/// `None` on a slot means "no explicit override — the frame palette's slot for
/// this state" (the fallback resolved by [`resolve_style_slots`]). `Some(s)`
/// OVERLAYS the palette slot PER FIELD: the fields `s` sets win, the fields it
/// leaves `None` keep the palette's values. A stock field is removed with that
/// field's explicit none (`outline: Some(Outline::NONE)` removes the focus
/// ring); a slot that sets nothing is a no-op overlay.
///
/// Build a pack from [`StyleSlots::default`] and the `with_*` slot setters
/// ([`Self::with_base`], [`Self::with_hover`], …); the slots stay public for
/// reading.
///
/// [`Outline::NONE`]: crate::Outline::NONE
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct StyleSlots<S = Style> {
    /// Default (resting) overlay.
    pub base: Option<S>,
    /// `:hover` overlay.
    pub hover: Option<S>,
    /// `:focus` overlay.
    pub focus: Option<S>,
    /// `:active` (press) overlay.
    pub active: Option<S>,
    /// The SELECTED overlay — the widget's persistent ON state: a checked
    /// box, an ON switch, a latched toggle, the chosen segment, the current
    /// tab.
    ///
    /// Unlike the four above it is NOT an input state the runtime observes:
    /// no pointer and no key puts a widget in it. The WIDGET reports it, from
    /// its own bound model, through [`crate::PseudoStates::selected`]. It
    /// applies FIRST, under `:hover`, `:focus` and `:active` — the ON look is
    /// the surface the transient states are laid on — and below `:disabled`.
    pub selected: Option<S>,
    /// `:disabled` overlay — applied LAST.
    pub disabled: Option<S>,
}

impl<S> StyleSlots<S> {
    /// Whether ANY slot carries an explicit override.
    ///
    /// The successor to the per-widget `theme_default_styles` gate: the gate
    /// was `true` (paint the themed default) exactly when NO user style was
    /// set. A widget with a bespoke built-in surface branches on
    /// [`Self::declares_painted_style`] instead — the narrower question, now that
    /// property builders write these same slots: an `.opacity(..)` or a
    /// `.font_size(..)` must not opt it out of its built-in look.
    pub fn any_explicit(&self) -> bool {
        self.base.is_some()
            || self.hover.is_some()
            || self.focus.is_some()
            || self.active.is_some()
            || self.selected.is_some()
            || self.disabled.is_some()
    }

    /// This pack with `style` as its resting overlay ([`Self::base`]).
    pub fn with_base(mut self, style: S) -> Self {
        self.base = Some(style);
        self
    }

    /// This pack with `style` as its `:hover` overlay ([`Self::hover`]).
    pub fn with_hover(mut self, style: S) -> Self {
        self.hover = Some(style);
        self
    }

    /// This pack with `style` as its `:focus` overlay ([`Self::focus`]).
    pub fn with_focus(mut self, style: S) -> Self {
        self.focus = Some(style);
        self
    }

    /// This pack with `style` as its `:active` overlay ([`Self::active`]).
    pub fn with_active(mut self, style: S) -> Self {
        self.active = Some(style);
        self
    }

    /// This pack with `style` as its SELECTED overlay ([`Self::selected`]).
    pub fn with_selected(mut self, style: S) -> Self {
        self.selected = Some(style);
        self
    }

    /// This pack with `style` as its `:disabled` overlay ([`Self::disabled`]).
    pub fn with_disabled(mut self, style: S) -> Self {
        self.disabled = Some(style);
        self
    }
}

impl StyleSlots<Style> {
    /// This pack with `defaults` UNDER its base slot: every field the pack's
    /// base leaves unset takes `defaults`' value (the pack still wins where it
    /// sets one). For a stock value that lives outside the theme pack — a
    /// padding from the cascade's spacing ramp — so it enters the one resolver
    /// as part of the stock layer.
    pub fn with_base_fallback(mut self, defaults: &Style) -> Self {
        self.base = Some(match self.base.take() {
            Some(base) => overlay_style(defaults, &base),
            None => defaults.clone(),
        });
        self
    }
}

impl StyleSlots<StyleProps> {
    /// Project locally declared text colour, transform and decoration, preserving
    /// every state rung and reactive source. Picker value children use this
    /// declaration transport before normal slot resolution; no state is selected
    /// here and no signal is read or copied into a resolved value.
    pub fn text_declarations(&self) -> Self {
        let text = |slot: &Option<StyleProps>| {
            slot.as_ref().map(|props| StyleProps {
                color: props.color.clone(),
                text_transform: props.text_transform.clone(),
                text_decoration: props.text_decoration.clone(),
                ..Default::default()
            })
        };
        Self {
            base: text(&self.base),
            hover: text(&self.hover),
            focus: text(&self.focus),
            active: text(&self.active),
            selected: text(&self.selected),
            disabled: text(&self.disabled),
        }
    }

    /// The declaration of state slot `state` (`None` for a box target).
    fn state_slot(&self, state: StyleTarget) -> Option<&StyleProps> {
        match state {
            StyleTarget::Hover => self.hover.as_ref(),
            StyleTarget::Focus => self.focus.as_ref(),
            StyleTarget::Active => self.active.as_ref(),
            StyleTarget::Selected => self.selected.as_ref(),
            StyleTarget::Disabled => self.disabled.as_ref(),
            _ => None,
        }
    }

    /// Whether the widget declares anything in state slot `state` (a box
    /// target declares no state: `false`). A widget whose state is costly to
    /// observe (a hover-within reporter) observes it only when declared.
    pub fn declares(&self, state: StyleTarget) -> bool {
        self.state_slot(state).is_some_and(|d| !d.is_empty())
    }

    /// Whether state slot `state` declares a LAYOUT-affecting field (padding,
    /// border, typography — `crate::classify`). A measure pass needs the live
    /// state only then; a state that only recolours never re-measures.
    pub fn declares_layout_in(&self, state: StyleTarget) -> bool {
        self.state_slot(state)
            .is_some_and(|d| d.declares_layout_affecting())
    }

    /// Whether any slot DECLARES a field the WIDGET ITSELF paints — its box
    /// (fill, padding, border, radius, shadow, outline) or its typography
    /// (font, ink, alignment) — as opposed to the two the RUNTIME owns:
    /// `opacity` (the node's group layer) and `cursor` (the hit-test path).
    ///
    /// This is the gate a widget with a bespoke built-in look branches on (a
    /// Combobox trigger, a MenuButton pill, a SegmentedControl band): a
    /// declaration it would have to paint differently opts it into the resolved
    /// styled path, while an `.opacity(..)` or a `.cursor(..)` — which the
    /// runtime applies without the widget's help — leaves its built-in look
    /// alone.
    pub fn declares_painted_style(&self) -> bool {
        [
            &self.base,
            &self.hover,
            &self.focus,
            &self.active,
            &self.selected,
            &self.disabled,
        ]
        .into_iter()
        .flatten()
        .any(StyleProps::declares_painted_style)
    }

    /// All declared shadow values, including dormant states, for conservative
    /// damage reservation. This read does not subscribe: painting subscribes
    /// through `resolve_style_slots`, and a damage query must not create a
    /// layout dependency on a paint-only field. Stock shadows remain the
    /// caller's responsibility when its default pack declares any.
    pub fn declared_shadows(&self) -> impl Iterator<Item = crate::ShadowStyle> + '_ {
        [
            &self.base,
            &self.hover,
            &self.focus,
            &self.active,
            &self.selected,
            &self.disabled,
        ]
        .into_iter()
        .flatten()
        .filter_map(|slot| slot.shadow.as_ref())
        .map(|shadow| shadow.peek())
    }

    /// Whether any slot DECLARES a field that reserves layout space or paints
    /// outside the box — `padding`, `border`, `shadow`, `outline` — static or
    /// reactive, whatever its current value. A widget that prepares box
    /// geometry only when it has to asks this once (a bound signal can grow a
    /// zero border later, so presence, not value, is the question).
    pub fn declares_box_geometry(&self) -> bool {
        [
            &self.base,
            &self.hover,
            &self.focus,
            &self.active,
            &self.selected,
            &self.disabled,
        ]
        .into_iter()
        .flatten()
        .any(|d| {
            d.padding.is_some() || d.border.is_some() || d.shadow.is_some() || d.outline.is_some()
        })
    }

    /// Whether any slot DECLARES any of `targets` — a box target in any slot
    /// (a `wash` counts as `Background`, the permission it asks), a state
    /// target as [`Self::declares`]. A presentation-dependent widget uses this
    /// at mount to refuse declarations its final `supports` answer excludes;
    /// an unpainted declaration never silently survives the final check.
    pub fn declares_any(&self, targets: &[StyleTarget]) -> bool {
        let slots = [
            &self.base,
            &self.hover,
            &self.focus,
            &self.active,
            &self.selected,
            &self.disabled,
        ];
        targets.iter().any(|target| match target {
            StyleTarget::Hover
            | StyleTarget::Focus
            | StyleTarget::Active
            | StyleTarget::Selected
            | StyleTarget::Disabled => self.declares(*target),
            box_target => slots.iter().copied().flatten().any(|d| match box_target {
                StyleTarget::Background => d.background.is_some() || d.wash.is_some(),
                StyleTarget::Padding => d.padding.is_some(),
                StyleTarget::Border => d.border.is_some(),
                StyleTarget::CornerRadius => d.corner_radius.is_some(),
                StyleTarget::Shadow => d.shadow.is_some(),
                _ => d.outline.is_some(),
            }),
        })
    }
}

/// A static slot set as a declaration (each slot through
/// [`From<Style> for StyleProps`](StyleProps)).
impl From<StyleSlots<Style>> for StyleSlots<StyleProps> {
    fn from(slots: StyleSlots<Style>) -> Self {
        let StyleSlots {
            base,
            hover,
            focus,
            active,
            selected,
            disabled,
        } = slots;
        Self {
            base: base.map(Into::into),
            hover: hover.map(Into::into),
            focus: focus.map(Into::into),
            active: active.map(Into::into),
            selected: selected.map(Into::into),
            disabled: disabled.map(Into::into),
        }
    }
}

/// What a style write targets — the unit a [`Styleable`] widget accepts or
/// rejects through [`Styleable::can_declare`], with final capabilities reported
/// through [`Styleable::supports`].
///
/// The box properties a widget may not paint (a text leaf has no box to fill)
/// and the pseudo-states it may not resolve (a leaf with no pointer state has
/// no hover). Inherited typography, `opacity` (the runtime's group layer) and
/// `cursor` (the runtime's hit-test path) are honoured for every widget and
/// have no target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum StyleTarget {
    /// The `background` fill.
    Background,
    /// The `padding` reservation.
    Padding,
    /// The `border` band and its ink.
    Border,
    /// The `corner_radius` of the box silhouette.
    CornerRadius,
    /// The `shadow` outside the box.
    Shadow,
    /// The `outline` ring outside the box.
    Outline,
    /// The `:hover` slot.
    Hover,
    /// The `:focus` slot.
    Focus,
    /// The `:active` (press) slot.
    Active,
    /// The SELECTED slot — the widget's persistent ON state.
    Selected,
    /// The `:disabled` slot.
    Disabled,
}

impl StyleTarget {
    /// Every target, for rosters that sweep them. A slice: its length is not
    /// API (A13).
    pub const fn all() -> &'static [StyleTarget] {
        const ALL: &[StyleTarget] = &[
            StyleTarget::Background,
            StyleTarget::Padding,
            StyleTarget::Border,
            StyleTarget::CornerRadius,
            StyleTarget::Shadow,
            StyleTarget::Outline,
            StyleTarget::Hover,
            StyleTarget::Focus,
            StyleTarget::Active,
            StyleTarget::Selected,
            StyleTarget::Disabled,
        ];
        ALL
    }

    /// The builder / field name, for diagnostics.
    pub fn name(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Padding => "padding",
            Self::Border => "border",
            Self::CornerRadius => "corner_radius",
            Self::Shadow => "shadow",
            Self::Outline => "outline",
            Self::Hover => "hover_style",
            Self::Focus => "focus_style",
            Self::Active => "active_style",
            Self::Selected => "selected_style",
            Self::Disabled => "disabled_style",
        }
    }
}

/// Panic unless `widget` can declare `target`. Fixed capabilities reject here;
/// presentation-dependent capabilities validate the final configuration at mount.
pub fn require_style_target<W: Styleable + ?Sized>(widget: &W, target: StyleTarget) {
    assert!(
        widget.can_declare(target),
        "{} does not support `{}` (it would never be painted); style an enclosing \
         container instead",
        std::any::type_name::<W>(),
        target.name()
    );
}

/// Panic unless `widget` can declare every box target `decl` declares — the check
/// a write of a whole declaration makes before it stores anything.
///
/// `overlay` is `true` for every slot but the base: the runtime reads `cursor`
/// from the base only, so an overlay's cursor would never be read and panics.
pub fn require_style_declaration<W: Styleable + ?Sized>(
    widget: &W,
    decl: &StyleProps,
    overlay: bool,
) {
    assert!(
        !(overlay && decl.cursor.is_some()),
        "{}: `cursor` is a base property (`.cursor(..)`); a state slot's cursor would \
         never be read",
        std::any::type_name::<W>()
    );
    for (set, target) in [
        (decl.background.is_some(), StyleTarget::Background),
        (decl.padding.is_some(), StyleTarget::Padding),
        (decl.border.is_some(), StyleTarget::Border),
        (decl.corner_radius.is_some(), StyleTarget::CornerRadius),
        (decl.shadow.is_some(), StyleTarget::Shadow),
        (decl.outline.is_some(), StyleTarget::Outline),
        // A wash is a FILL of the same silhouette, so it asks the same
        // permission the fill does — there is no twelfth target (card `w3-13`).
        (decl.wash.is_some(), StyleTarget::Background),
    ] {
        if set {
            require_style_target(widget, target);
        }
    }
}

/// **The one write path** of a declaration into a widget's slots: asserts
/// support — the `state` (`None` = the base slot) and every box target `decl`
/// declares — then overlays `decl` on that slot (a later write's declared
/// fields win over an earlier one's). Every [`Styleable`] builder is this
/// call; a widget that overrides one (to install what resolving its state
/// needs) calls it too.
pub fn write_style_slot<W: Styleable + ?Sized>(
    widget: &mut W,
    state: Option<StyleTarget>,
    decl: StyleProps,
) {
    if let Some(state) = state {
        require_style_target(widget, state);
    }
    require_style_declaration(widget, &decl, state.is_some());
    let slots = widget.style_slots_mut();
    let slot = match state {
        None => &mut slots.base,
        Some(StyleTarget::Hover) => &mut slots.hover,
        Some(StyleTarget::Focus) => &mut slots.focus,
        Some(StyleTarget::Active) => &mut slots.active,
        Some(StyleTarget::Selected) => &mut slots.selected,
        Some(StyleTarget::Disabled) => &mut slots.disabled,
        Some(box_target) => panic!(
            "`{}` is a box property, not a state slot",
            box_target.name()
        ),
    };
    match slot {
        Some(existing) => existing.overlay(decl),
        None => *slot = Some(decl),
    }
}

/// A widget whose styling is stored in ONE [`StyleSlots<StyleProps>`]
/// carrier — the consuming-builder trait authored ONCE (the `Sizable`
/// precedent), so every styleable widget shares one `.style()` /
/// `.hover_style()` / `.focus_style()` / `.active_style()` /
/// `.disabled_style()` surface. `openapp_widget::Styled` (the property
/// builders) is a blanket over this trait writing the same base slot.
///
/// A widget provides the two accessors and [`Self::supports`]; every builder
/// asserts support before it stores (never a silent ignore). Each builder
/// OVERLAYS its slot: a later call's declared fields win over an earlier
/// call's, whichever builder made either. The persistent ON state is one of
/// the slots ([`Self::selected_style`]), not a domain-named builder per
/// widget.
///
/// User-implementable: required `style_slots`, `style_slots_mut`, `supports`; every other item has a default.
pub trait Styleable {
    /// Borrow the widget's style slots.
    fn style_slots(&self) -> &StyleSlots<StyleProps>;
    /// Mutably borrow the widget's style slots (the builders write here).
    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps>;

    /// Whether this widget honours `target`: paints that box property, or
    /// resolves that pseudo-state. REQUIRED — every widget answers for itself.
    fn supports(&self, target: StyleTarget) -> bool;

    /// Whether a builder may store this declaration. Usually identical to
    /// [`Self::supports`]. A widget with a presentation-dependent capability
    /// may defer that check until mount, when its full configuration is known.
    /// Such a widget MUST reject unpainted declarations at mount; `supports`
    /// still reports its actual final paint/state capabilities.
    fn can_declare(&self, target: StyleTarget) -> bool {
        self.supports(target)
    }

    /// Declare the resting (`base`) overlay — the same slot the property
    /// builders write, so between `.style(..)` and a property the later call
    /// wins per field.
    fn style(mut self, s: impl Into<StyleProps>) -> Self
    where
        Self: Sized,
    {
        write_style_slot(&mut self, None, s.into());
        self
    }

    /// Declare the `:hover` overlay.
    fn hover_style(mut self, s: impl Into<StyleProps>) -> Self
    where
        Self: Sized,
    {
        write_style_slot(&mut self, Some(StyleTarget::Hover), s.into());
        self
    }

    /// Declare the `:focus` overlay (applied on any focus; its `outline` only
    /// on keyboard focus — see [`crate::PseudoStates::focus_visible`]).
    ///
    /// Per field over the stock slot, like every state: leaving `outline`
    /// unset KEEPS the stock focus ring, so styling focus never silently
    /// removes the keyboard focus indicator; `outline: Some(Outline::NONE)`
    /// removes it.
    ///
    /// [`Outline::NONE`]: crate::Outline::NONE
    fn focus_style(mut self, s: impl Into<StyleProps>) -> Self
    where
        Self: Sized,
    {
        write_style_slot(&mut self, Some(StyleTarget::Focus), s.into());
        self
    }

    /// Declare the `:active` (press) overlay.
    fn active_style(mut self, s: impl Into<StyleProps>) -> Self
    where
        Self: Sized,
    {
        write_style_slot(&mut self, Some(StyleTarget::Active), s.into());
        self
    }

    /// Declare the SELECTED overlay — the look of this widget's persistent ON
    /// state (checked, on, latched, the chosen segment, the current tab).
    ///
    /// Applied first of the live states — over the base, under `:hover`,
    /// `:focus`, `:active` and `:disabled` — so a selected widget still shows
    /// hover, focus and press feedback, and a disabled one reads disabled. A
    /// widget with no persistent ON
    /// state REJECTS it (`supports(StyleTarget::Selected)`), so the builder
    /// says so instead of storing a look nothing reads.
    ///
    /// Per field over the stock slot like every state: a pack's selected look
    /// keeps every field this declaration leaves unset.
    fn selected_style(mut self, s: impl Into<StyleProps>) -> Self
    where
        Self: Sized,
    {
        write_style_slot(&mut self, Some(StyleTarget::Selected), s.into());
        self
    }

    /// Declare the `:disabled` overlay (applied last).
    fn disabled_style(mut self, s: impl Into<StyleProps>) -> Self
    where
        Self: Sized,
    {
        write_style_slot(&mut self, Some(StyleTarget::Disabled), s.into());
        self
    }
}

/// **THE style resolver** — a widget's final [`ComputedStyle`] from its
/// declaration (`slots`), its stock pack (`fallback`), the accessibility
/// prefs and the live pseudo-states — the widget's own `selected` bit
/// included. Reads every declared field through `MaybeSignal::get`, so this is
/// the PAINT read; a measure / layout pass calls
/// [`resolve_style_slots_for_layout`] (the same body, a narrower
/// subscription).
///
/// # The precedence ladder (the ONE statement of it)
///
/// **cascade (only where nothing declares) < stock pack < declared base
/// (properties and `.style`, last call wins) < live state overlays, in the
/// order selected < hover < focus < active < disabled**
///
/// * An inherited field (colour, typography) comes from the `parent` cascade
///   only where neither the stock pack nor the widget declares it; a reset
///   field (fill, padding, border, radius, shadow, outline) falls to its
///   cascade-reset default instead.
/// * The widget's declared base overlays the stock pack's base PER FIELD. A
///   property builder (`.background(x)`) and `.style(Style::default().with_background(x))`
///   write the same field of that declaration, so the later call wins (CSS
///   same-layer order).
/// * Each live state's slot — the widget's declaration over the pack's, per
///   field — overlays the base: selected → hover → focus → active, with
///   `:disabled` LAST. A focus slot's `outline` applies only while
///   [`PseudoStates::focus_visible`] is set. `selected` is the widget's
///   PERSISTENT ON state (checked, on, latched, the chosen segment, the
///   current tab), reported by the widget from its own model through
///   [`PseudoStates::selected`] — no input event produces it. It resolves
///   UNDER the transient states because a pointer state is a translucent
///   [`Style::wash`] laid over whatever is beneath: the ON look is the
///   surface, and hover / focus / press are laid on it.
/// * `text_scale` multiplies the resolved font size exactly ONCE, in the base
///   cascade (the declared font size included), whatever the scope nesting.
///
/// **Opacity is never painted by the widget.** The declared BASE `opacity` is
/// the node's GROUP layer and every STATE rung's opacity (the pack's and the
/// widget's, e.g. the disabled dim) is the node's STATE layer: the runtime
/// composites the whole subtree once at `group × state`
/// (`openapp_widget`'s paint walk; the state value comes from
/// [`resolve_state_opacity`]). So this resolver leaves BOTH out of
/// [`ComputedStyle::opacity`], which it always resolves to `1.0` — a widget
/// that multiplied it into its colours would dim twice. A base `0.5` on a
/// disabled widget whose dim is `0.5` shows at `0.25`.
///
/// A declared value that cannot be honoured (a non-finite or non-positive
/// font size, a non-finite spacing) declares nothing (see
/// [`StyleProps::get`]).
///
/// # Per-field overlay
///
/// A field a slot declares wins, a field it leaves `None` keeps the value
/// below it; an unset or empty slot is the pack's slot unchanged, so unset
/// states stay scope-coherent. A stock field is
/// removed only by its explicit none (`Paint::TRANSPARENT`, `Border::NONE`,
/// `Outline::NONE`, …).
///
/// # The selected slot replaced the engaged parameter
///
/// `[AMEND-2]`'s engaged fallback rule — a widget passing its own latched
/// overlay, which then fell back to the pack's `:active` slot — is gone with
/// the parameter that needed it. A selected look is a SLOT now, so the
/// ordinary per-field rule above applies: the widget's `selected_style` over
/// the pack's `selected` slot, and an un-customized widget keeps the pack's ON
/// visual because that is what the pack declares.
pub fn resolve_style_slots(
    parent: &ComputedStyle,
    slots: &StyleSlots<StyleProps>,
    fallback: &StyleSlots,
    prefs: AccessibilityPreferences,
    states: PseudoStates,
) -> ComputedStyle {
    resolve(parent, slots, fallback, prefs, states, Read::Paint)
}

/// [`resolve_style_slots`] for a measure / layout pass: the same ladder and
/// value, but a declared PAINT-ONLY field (colour, fill, radius, shadow,
/// outline, opacity, decoration — `crate::classify`) is read without
/// subscribing, so writing it repaints and never re-measures; a
/// layout-affecting field (font, padding, border, …) subscribes the measure.
pub fn resolve_style_slots_for_layout(
    parent: &ComputedStyle,
    slots: &StyleSlots<StyleProps>,
    fallback: &StyleSlots,
    prefs: AccessibilityPreferences,
    states: PseudoStates,
) -> ComputedStyle {
    resolve(parent, slots, fallback, prefs, states, Read::Layout)
}

fn resolve(
    parent: &ComputedStyle,
    slots: &StyleSlots<StyleProps>,
    fallback: &StyleSlots,
    prefs: AccessibilityPreferences,
    states: PseudoStates,
    read: Read,
) -> ComputedStyle {
    // The declared base, minus its opacity (the runtime's group layer).
    let declared_base = declared(slots.base.as_ref(), read).map(|mut s| {
        s.opacity = None;
        s
    });
    let base = layered_declared(declared_base, fallback.base.as_ref());
    let hover = layered_slot(slots.hover.as_ref(), fallback.hover.as_ref(), read);
    let focus = layered_slot(slots.focus.as_ref(), fallback.focus.as_ref(), read);
    let active = layered_slot(slots.active.as_ref(), fallback.active.as_ref(), read);
    let selected = layered_slot(slots.selected.as_ref(), fallback.selected.as_ref(), read);
    let disabled = layered_slot(slots.disabled.as_ref(), fallback.disabled.as_ref(), read);
    let (base, hover, focus, active, selected, disabled) = (
        base.as_deref(),
        hover.as_deref(),
        focus.as_deref(),
        active.as_deref(),
        selected.as_deref(),
        disabled.as_deref(),
    );

    // (1) Resolve the unscaled base. Accessibility scales the winning font
    // after state overlays below. An absent base slot cascades the bare
    // default overlay (parent inheritance / reset semantics).
    let default_base = Style::default();
    let base_resolved = cascade(parent, base.unwrap_or(&default_base));

    // (2) the state overlays in the ONE canonical order — selected → hover →
    // focus → active → disabled (ARCH §8.4). `selected` is the widget's
    // PERSISTENT ON state and resolves FIRST: it is the surface the transient
    // states wash over, not a look that outranks them (card `w3-13`).
    let mut computed = apply_pseudo_states(
        &base_resolved,
        hover,
        focus,
        active,
        selected,
        disabled,
        states,
    );
    // Accessibility scales the winning font after the state overlays.
    apply_accessibility_scale(&mut computed, prefs);
    // (3) a rung's opacity is the runtime's STATE layer, never the widget's
    // (card `w3-03`; see [`resolve_state_opacity`]).
    computed.opacity = 1.0;
    computed
}

/// **The STATE layer's opacity** — the alpha the runtime
/// composites a node's WHOLE subtree at for its live pseudo-state: the opacity
/// of the LAST applicable state rung that declares one, in the one canonical
/// order (selected → hover → focus → active / pressed → disabled, as
/// [`resolve_style_slots`] applies them), each rung the widget's declaration
/// over the pack's per field. The ladder starts at the PACK's base opacity (a
/// stock resting dim; no stock pack declares one) — the DECLARED base opacity
/// is not a state but the node's group layer, which the runtime multiplies in
/// separately. `None` when neither the pack's base nor an applicable rung
/// declares an opacity.
///
/// A widget answers `openapp_widget::Widget::state_opacity` with this, over
/// the same slots and pack it paints with, so `.disabled_style(Style::default()
/// .with_opacity(..))` replaces exactly its pack's disabled dim (one field per
/// rung). SUBSCRIBING read of a declared value (the runtime asks inside the
/// node's paint tracking scope).
pub fn resolve_state_opacity(
    slots: &StyleSlots<StyleProps>,
    fallback: &StyleSlots,
    states: PseudoStates,
) -> Option<f32> {
    let rung = |user: Option<&StyleProps>, stock: Option<&Style>| {
        layered_slot(user, stock, Read::Paint).and_then(|s| s.opacity)
    };
    let mut out = fallback.base.as_ref().and_then(|s| s.opacity);
    for (on, opacity) in [
        (
            states.selected,
            rung(slots.selected.as_ref(), fallback.selected.as_ref()),
        ),
        (
            states.hover,
            rung(slots.hover.as_ref(), fallback.hover.as_ref()),
        ),
        (
            states.focus,
            rung(slots.focus.as_ref(), fallback.focus.as_ref()),
        ),
        (
            states.active || states.pressed,
            rung(slots.active.as_ref(), fallback.active.as_ref()),
        ),
        (
            states.disabled,
            rung(slots.disabled.as_ref(), fallback.disabled.as_ref()),
        ),
    ] {
        if on && opacity.is_some() {
            out = opacity;
        }
    }
    out
}

/// A declared slot read into a static overlay; `None` when the slot is unset
/// or declares nothing (an empty declaration is a no-op overlay).
fn declared(slot: Option<&StyleProps>, read: Read) -> Option<Style> {
    slot.filter(|d| !d.is_empty()).map(|d| d.read(read))
}

/// The effective overlay of one state: the widget's declaration over the
/// pack's slot, per field.
fn layered_slot<'a>(
    user: Option<&StyleProps>,
    stock: Option<&'a Style>,
    read: Read,
) -> Option<Cow<'a, Style>> {
    layered_declared(declared(user, read), stock)
}

fn layered_declared(user: Option<Style>, stock: Option<&Style>) -> Option<Cow<'_, Style>> {
    match (user, stock) {
        (Some(user), Some(stock)) => Some(Cow::Owned(overlay_style(stock, &user))),
        (Some(user), None) => Some(Cow::Owned(user)),
        (None, stock) => stock.map(Cow::Borrowed),
    }
}

/// `user` over `stock`, PER FIELD — THE overlay rule of the states axis: every
/// field `user` sets wins, every field it leaves `None` keeps `stock`'s value.
/// Destructures `user` exhaustively, so a new [`Style`] field cannot be
/// silently dropped from the rule.
fn overlay_style(stock: &Style, user: &Style) -> Style {
    let Style {
        color,
        background,
        font_family,
        font_size,
        font_weight,
        font_style,
        text_align,
        line_height,
        letter_spacing,
        word_spacing,
        text_decoration,
        text_transform,
        text_kind,
        padding,
        border,
        corner_radius,
        shadow,
        outline,
        wash,
        opacity,
        backdrop_material,
        composition_isolation,
    } = user;
    Style {
        color: color.or(stock.color),
        background: background.clone().or_else(|| stock.background.clone()),
        font_family: font_family.clone().or_else(|| stock.font_family.clone()),
        font_size: font_size.or(stock.font_size),
        font_weight: font_weight.or(stock.font_weight),
        font_style: font_style.or(stock.font_style),
        text_align: text_align.or(stock.text_align),
        line_height: line_height.or(stock.line_height),
        letter_spacing: letter_spacing.or(stock.letter_spacing),
        word_spacing: word_spacing.or(stock.word_spacing),
        text_decoration: text_decoration.or(stock.text_decoration),
        text_transform: text_transform.or(stock.text_transform),
        text_kind: text_kind.or(stock.text_kind),
        padding: padding.or(stock.padding),
        border: border.clone().or_else(|| stock.border.clone()),
        corner_radius: corner_radius.or(stock.corner_radius),
        shadow: shadow.or(stock.shadow),
        outline: outline.or(stock.outline),
        wash: wash.or(stock.wash),
        opacity: opacity.or(stock.opacity),
        backdrop_material: backdrop_material.or(stock.backdrop_material),
        composition_isolation: composition_isolation.or(stock.composition_isolation),
    }
}

/// The widest ring any state of `slots` over `fallback` can paint — the reach a widget
/// ARMS its paint overflow with every frame, so the damage of the frame in
/// which a ring first appears already covers it (see
/// `openapp_widget::SurfacePaintState::paint_outline`). Follows the same
/// per-field overlay as [`resolve_style_slots`] (a paint read).
pub fn armed_outline_reach(slots: &StyleSlots<StyleProps>, fallback: &StyleSlots) -> Insets {
    let states = [
        layered_slot(slots.base.as_ref(), fallback.base.as_ref(), Read::Paint),
        layered_slot(slots.hover.as_ref(), fallback.hover.as_ref(), Read::Paint),
        layered_slot(slots.focus.as_ref(), fallback.focus.as_ref(), Read::Paint),
        layered_slot(slots.active.as_ref(), fallback.active.as_ref(), Read::Paint),
        layered_slot(
            slots.selected.as_ref(),
            fallback.selected.as_ref(),
            Read::Paint,
        ),
        layered_slot(
            slots.disabled.as_ref(),
            fallback.disabled.as_ref(),
            Read::Paint,
        ),
    ];
    states
        .iter()
        .flatten()
        .filter_map(|s| s.outline)
        // THEME-FREE by design: "armed" is the widest ring ANY state could
        // paint, so the conservative reach (a declared ring assumed to ink)
        // is the correct answer here, not a compromise — a ring whose role
        // resolves transparent under one theme may ink under the next.
        .map(|o| o.declared_reach())
        .fold(Insets::ZERO, |a, b| Insets {
            top: a.top.max(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
            left: a.left.max(b.left),
        })
}
