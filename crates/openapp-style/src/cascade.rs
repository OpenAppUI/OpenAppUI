//! [`cascade`] — the inherited-vs-reset style resolver.
//!
//! Plus [`apply_pseudo_states`] — the pure-function pseudo-state
//! additive cascade. The runtime-state half (where
//! `is_hovered` / `is_focused` / `is_pressed` signals drive the
//! [`PseudoStates`] flag set) lives in the widgets; this crate ships
//! the pure function and unit tests it against synthetic overlays.

use crate::accessibility::AccessibilityPreferences;
#[cfg(test)]
use crate::background::Background;
use crate::computed::ComputedStyle;
use crate::style::Style;
#[cfg(any(test, doc))]
use crate::Border;
#[cfg(doc)]
use crate::ShadowStyle;

// Resolution remains explicit for the two token-valued declarations. The
// schema chooses the hook; ramps and derived companions stay at the call site.
macro_rules! resolved_style_option {
    ($local:ident, $base:ident, $field:ident, copy) => {
        $local.$field
    };
    ($local:ident, $base:ident, $field:ident, clone) => {
        $local.$field.clone()
    };
    ($local:ident, $base:ident, $field:ident, font_size) => {
        $local.$field.map(|value| value.raw(&$base.type_scale))
    };
    ($local:ident, $base:ident, $field:ident, padding) => {
        $local.$field.map(|value| value.resolve(&$base.spacing))
    };
    ($local:ident, $base:ident, $field:ident, radius) => {
        $local.$field.map(|value| value.resolve(&$base.radius))
    };
}
macro_rules! cascaded_style_value {
    ($local:ident, $parent:ident, $field:ident, clone, [inherit]) => {
        $local
            .$field
            .clone()
            .unwrap_or_else(|| $parent.$field.clone())
    };
    ($local:ident, $parent:ident, $field:ident, $resolve:ident, [inherit]) => {
        resolved_style_option!($local, $parent, $field, $resolve).unwrap_or($parent.$field)
    };
    ($local:ident, $parent:ident, $field:ident, $resolve:ident, [reset $default:expr]) => {
        resolved_style_option!($local, $parent, $field, $resolve).unwrap_or($default)
    };
}
macro_rules! cascade_fields {
    (context { $parent:ident, $local:ident; $($derived:tt)* }
     fields { $(($field:ident: $decl:ty => $computed:ty;
         tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
         read $read:ident; painted $painted:ident;
         style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
     computed_companions $companions:tt props_only $props_only:tt) => {
        ComputedStyle {
            $($field: cascaded_style_value!($local, $parent, $field, $resolve, $cascade),)*
            $($derived)*
        }
    };
}
macro_rules! overlay_fields {
    (context { $base:ident, $overlay:ident; $($derived:tt)* }
     fields { $(($field:ident: $decl:ty => $computed:ty;
         tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
         read $read:ident; painted $painted:ident;
         style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
     computed_companions $companions:tt props_only $props_only:tt) => {
        ComputedStyle {
            $($field: resolved_style_option!($overlay, $base, $field, $resolve).unwrap_or($base.$field),)*
            $($derived)*
        }
    };
}
macro_rules! assign_inherited_style_field {
    ($out:ident, $text:ident, $field:ident, [inherit]) => {
        $out.$field = $text.$field;
    };
    ($out:ident, $text:ident, $field:ident, [reset $default:expr]) => {};
}
macro_rules! inherited_fields {
    (context { $out:ident, $text:ident }
     fields { $(($field:ident: $decl:ty => $computed:ty;
         tag $tag:ident; cascade $cascade:tt; resolve $resolve:ident;
         read $read:ident; painted $painted:ident;
         style_docs [$($style_docs:tt)*]; props_docs [$($props_docs:tt)*]))* }
     computed_companions $companions:tt props_only $props_only:tt) => {{
        $(assign_inherited_style_field!($out, $text, $field, $cascade);)*
    }};
}

/// Compute a child's [`ComputedStyle`] from its parent's resolved style
/// and the child's own [`Style`] overlay.
///
/// Fields split into:
///
/// - **Inherited** — fall through from `parent` when `local` is `None`:
///   `color`, `font_family`, `font_size`, `font_weight`, `font_style`,
/// `text_align`, `line_height`, `letter_spacing`,
///   `word_spacing`, `text_decoration`, `text_transform`. No colour ROLE
/// rides the cascade: a role is read from
///   the resolved `Theme`.
/// - **Reset** — use the per-widget cascade-reset default when `local`
///   is `None`: `background` →
///   [`openapp_paint::Paint::TRANSPARENT`], `padding` →
///   [`openapp_geo::Insets::default`], `border` → [`Border::NONE`],
///   `corner_radius` → `0.0`, `shadow` →
///   [`ShadowStyle::NONE`], `opacity` → `1.0`.
///
/// Box-sizing (`width` / `height` / `min` / `max` / `margin`) is NOT a
/// cascade field — it is sourced per-widget through
/// [`crate::Style`]'s sibling `Widget::layout_style()` path in
/// `openapp-widget`, never inherited or reset here.
///
/// The cascade runs top-down in the runtime paint walk (`paint_subtree` in
/// `crates/openapp-widget/src/runtime.rs`), NOT during layout. Each node
/// receives its parent's `ComputedStyle` (carried via
/// `paint_subtree`'s `parent_computed`), applies its own `Style` overlay
/// through [`cascade_with_accessibility`], installs the result into the owned
/// `PaintCtx::theme` for its paint body + child recursion, and passes that
/// value down as the children's parent. This `paint_subtree` per-node cascade
/// is the SINGLE runtime style resolver (the documented top-down
/// cascade, made a runtime reality).
pub fn cascade(parent: &ComputedStyle, local: &Style) -> ComputedStyle {
    let mut out = crate::style_fields::with_style_fields!(cascade_fields; parent, local;
        // Ramps are theme-level inputs, inherited without a Style overlay.
        type_scale: parent.type_scale.clone(),
        spacing: parent.spacing.clone(),
        radius: parent.radius.clone(),
        // Card `w3-25` — the motion scale inherits the same way.
        motion: parent.motion,
        // Card api-tuning-consts — the dwell scale inherits the same way.
        dwell: parent.dwell,
        // Card `w3-24` — the density inherits the same way.
        density: parent.density,
        line_height_declared: local.line_height.is_some_and(|v| v.is_finite() && v > 0.0)
            || parent.line_height_declared,
    );
    // fix[3] — finiteness SSOT. A hostile `Style` overlay (NaN/±Inf or an
    // out-of-range `f32` for `font_size`/`line_height`/`corner_radius`/
    // `opacity`) is normalized here before it can reach layout/paint, and
    // the documented `opacity ∈ [0,1]` invariant is enforced at the SSOT.
    // Touches ONLY the `f32` fields.
    out.finitize();
    out
}

/// [`cascade`] extended with [`AccessibilityPreferences`] post-processing
/// — multiplies the resolved [`ComputedStyle::font_size`] by
/// `prefs.text_scale`.
///
/// Multiplying at cascade time (NOT paint time) ensures layout AND
/// paint both see the scaled font-size — multiplying only at paint
/// would cause `text_scale = 1.5` to render larger text but lay out
/// for the unscaled text (overflow / clipping).
///
/// # Binding contract
///
/// `AccessibilityPreferences::text_scale = 1.5` applied via this
/// function produces a `ComputedStyle::font_size` that is exactly
/// `1.5×` the [`cascade`]-resolved size. The test in
/// `crates/openapp-style/tests/misc_4/seam_text_scale_font_cascade.rs`
/// asserts this empirically across three scale settings (1.0 / 1.5 /
/// 2.0). Mutation-resistance: reverting the
/// `out.font_size *= prefs.text_scale` line below causes the boundary
/// test to fail.
///
/// # Production caller
///
/// The runtime paint pass
/// reads the current [`AccessibilityPreferences`] from the per-window
/// signal (the `WidgetApp::accessibility_preferences` builder /
/// OS-following default of the `WidgetApp` constructors) and forwards it via
/// `openapp-widget::PaintCtx::accessibility_prefs`; widgets that
/// participate in the cascade then call this function instead of
/// [`cascade`].
pub fn cascade_with_accessibility(
    parent: &ComputedStyle,
    local: &Style,
    prefs: AccessibilityPreferences,
) -> ComputedStyle {
    let mut out = cascade(parent, local);
    apply_accessibility_scale(&mut out, prefs);
    out
}

/// Apply the reading scale after all active font declarations have resolved.
/// Both the plain cascade and the shared slot ladder use this one multiplier.
pub(crate) fn apply_accessibility_scale(out: &mut ComputedStyle, prefs: AccessibilityPreferences) {
    // fix[2] — `text_scale` is a bare, unvalidated public `f32`. A
    // NaN / ±Inf / `0.0` / negative value would multiply the resolved
    // `font_size` into garbage (and feed the unguarded `openapp-text`
    // font-size setter downstream). Guard the multiplier: a non-finite or
    // non-positive scale falls back to `1.0` (a no-op), so the resolved
    // size stays the unscaled cascade value. This is a NO-OP for finite,
    // positive scales (1.0/1.5/2.0 — `seam_text_scale_font_cascade.rs`
    // stays green) and is defense-in-depth even when a hostile scale
    // arrives off-signal (the seed boundary also sanitizes it).
    let scale = if prefs.text_scale.is_finite() && prefs.text_scale > 0.0 {
        prefs.text_scale
    } else {
        1.0
    };
    // PLAN §8.4 #10 binding line: multiply resolved font_size by
    // text_scale. Reverting this line fails
    // `seam_text_scale_multiplier_applies_to_font_size_cascade`.
    out.font_size *= scale;
    // fix[3] — re-finitize after the multiply. `cascade` already
    // finitized, but the (now-guarded) scale could in principle push a
    // finite size to ±Inf via f32::MAX × a large finite size; the tail
    // finitize keeps the SSOT contract (finite, positive font_size).
    out.finitize();
}

/// Apply ONLY the INHERITED properties of `local` onto an already-resolved
/// `node`, preserving the node's reset properties (`background`, `padding`,
/// `border`, `corner_radius`, `shadow`, `outline`, `opacity`) and its ramps.
///
/// The step for a property carrier that adds inherited text overrides to a
/// node whose own box is already resolved (`openapp-widget`'s `Styled`
/// properties): a second [`cascade`] would reset the node's box to the
/// per-widget defaults, even for an empty carrier.
pub fn cascade_inherited(node: &ComputedStyle, local: &Style) -> ComputedStyle {
    let text = cascade(node, local);
    let mut out = node.clone();
    crate::style_fields::with_style_fields!(inherited_fields; out, text);
    out.line_height_declared = text.line_height_declared;
    out
}

/// Apply zero-or-more pseudo-state overlays to a base [`ComputedStyle`]
/// in the canonical order.
///
/// Each active state's [`Style`] is layered
/// additively on top of the accumulated result: fields set to `Some(_)`
/// override, fields left `None` **preserve the underlying value**. The
/// canonical order is:
///
/// ```text
/// base → selected → hover → focus → active → disabled
/// ```
///
/// `disabled` is applied last so a disabled widget's appearance
/// overrides interactive states.
///
/// # Why `selected` is FIRST
///
/// It used to sit above `:active`, because a state look was an opaque
/// REPLACEMENT and a selected fill resolved below the press would simply have
/// hidden it. That ordering cost a real bug: a caller's own
/// `.selected_style(background)` then covered the stock press wash, so a
/// styled control stopped answering the pointer while it was ON — and the
/// stock packs could only dodge it by compositing the live wash into their
/// selected slot by hand, per paint, with maths a caller could not reproduce.
///
/// A pointer state is now a translucent LAYER ([`Style::wash`]) that composes
/// over whatever is beneath it, so the persistent ON state belongs UNDER the
/// transient ones: the ON look is the surface, and hover / focus / press are
/// laid on it. A caller who declares BOTH `.selected_style(..)` and
/// `.active_style(..)` gets the press on top — the ordinary per-field overlay,
/// and their own stated intent for "while pressed, look like this".
///
/// Stock packs cannot collide at all, because each rung declares exactly one
/// field: pointer states declare only `wash`, `focus` only `outline`,
/// `disabled` only `opacity`, and `selected` the ON identity
/// (`conf_style_composing_washes`).
///
/// The `focus` overlay's [`Style::outline`] (the focus ring) applies only
/// when [`PseudoStates::focus_visible`] is ALSO set; its other fields apply
/// on any focus. This is the one place the keyboard-only ring rule lives.
///
/// This is a **pure function** — no runtime state, no signals. Widgets
/// (Button, etc.) build the [`PseudoStates`] set from their own
/// `is_hovered` / `is_focused` / `is_pressed` / `is_disabled` signals
/// before calling.
///
/// # Overlay-merge vs parent-cascade semantics
///
/// Pseudo-state overlays compose with **override-or-preserve** semantics
/// (a `None` field on the overlay leaves the base value intact). This is
/// distinct from [`cascade`]'s parent→child semantics, which **reset**
/// `background` / `padding` / `border` / `corner_radius` / etc. to their
/// per-widget defaults when the child supplies no value.
///
/// [`apply_pseudo_states`] does not reuse [`cascade`] for overlay
/// merging: that would silently zero `background` (and the other RESET
/// fields) whenever an overlay omitted them — a button's hover / active /
/// focus / disabled overlays set only `opacity` and leave `background`
/// `None`, so the cascaded background would reset to `Paint::TRANSPARENT`
/// and the platform clear color would show through (a button turning
/// completely white on hover).
///
/// [`cascade`]'s parent→child reset semantics are right for the
/// inheritance cascade (children should not inherit a `Container`'s
/// padding or background); overlays merge through `merge_overlay` below.
pub fn apply_pseudo_states(
    base: &ComputedStyle,
    hover: Option<&Style>,
    focus: Option<&Style>,
    active: Option<&Style>,
    selected: Option<&Style>,
    disabled: Option<&Style>,
    states: PseudoStates,
) -> ComputedStyle {
    // Cloning the base is cheap (most fields are Copy; font_family is the
    // single allocation). The cascade order is fixed: selected → hover →
    // focus → active → disabled (ARCH §8.4, Pseudo-States).
    let mut out = base.clone();
    // The PERSISTENT ON state first: it is the surface the transient states
    // are laid ON, not a look that outranks them (card `w3-13`).
    if states.selected {
        if let Some(s) = selected {
            out = merge_overlay(out, s);
        }
    }
    if states.hover {
        if let Some(s) = hover {
            out = merge_overlay(out, s);
        }
    }
    if states.focus {
        if let Some(s) = focus {
            // The ring is keyboard-only: without focus-visible the overlay's
            // outline is dropped and every other field still applies.
            if states.focus_visible || s.outline.is_none() {
                out = merge_overlay(out, s);
            } else {
                let without_ring = Style {
                    outline: None,
                    ..s.clone()
                };
                out = merge_overlay(out, &without_ring);
            }
        }
    }
    // P3.3 D5: the `:active` overlay applies when EITHER `active` (mouse
    // held down on the widget) OR `pressed` (Space/Enter keyboard
    // actuation on a focused widget) is set. v0.1 collapses both into
    // one visual overlay because the two states are visually
    // indistinguishable; v0.2 may add a separate `:pressed`-specific
    // overlay surface (e.g., touch-haptic-feedback color).
    if states.active || states.pressed {
        if let Some(s) = active {
            out = merge_overlay(out, s);
        }
    }
    if states.disabled {
        if let Some(s) = disabled {
            out = merge_overlay(out, s);
        }
    }
    out
}

/// Merge a pseudo-state [`Style`] overlay onto a previously-resolved
/// [`ComputedStyle`] with **override-or-preserve** semantics: a field set
/// to `Some(_)` on `overlay` overrides; a `None` field leaves the base
/// value intact for every field (both inherited AND reset).
///
/// This is the right merge shape for pseudo-state overlay composition
/// because pseudo states are **additive modifications** to an existing
/// resolved style — a hover overlay that bumps `opacity` should NOT
/// also erase `background` / `padding` / `corner_radius` / etc.
///
/// Distinct from [`cascade`] (parent→child) which RESETS reset-mode
/// fields to per-widget defaults when the child supplies no value (CSS
/// `inherit` vs `initial`). See [`apply_pseudo_states`] for the
/// motivating defect.
fn merge_overlay(base: ComputedStyle, overlay: &Style) -> ComputedStyle {
    // Every Some declaration wins; None preserves base, including wash.
    // Wash composition with fill still belongs to paint, not this projection.
    let mut out = crate::style_fields::with_style_fields!(overlay_fields; base, overlay;
        type_scale: base.type_scale,
        spacing: base.spacing.clone(),
        radius: base.radius.clone(),
        motion: base.motion,
        dwell: base.dwell,
        density: base.density,
        line_height_declared: overlay.line_height.is_some_and(|v| v.is_finite() && v > 0.0)
            || base.line_height_declared,
    );
    // fix[3] — finiteness SSOT, same as `cascade`. A pseudo-state overlay
    // (`:active`/`:hover`/etc.) can carry a hostile `f32` (e.g. an
    // out-of-range `opacity` or a NaN `corner_radius`); normalize the
    // merged result so `apply_pseudo_states` never emits a garbage
    // `ComputedStyle`. `f32` fields only — the inherited Paint/Color arms
    // are untouched.
    out.finitize();
    out
}

/// Bit-flags for currently-active pseudo-states. Cheap to copy.
///
/// The runtime-state assembly (Button reads `is_hovered`/`is_pressed`
/// signals and constructs a [`PseudoStates`]) lives in the widgets — this
/// crate only ships the pure-function half;
/// the runtime-side bitmask that drives all five flags from real
/// input events lives in `openapp-widget`.
///
/// One representation: the fields are
/// private and the type is `#[non_exhaustive]`, so a future pseudo-state is
/// one more `with_*` / accessor pair and never a breaking change. Build one
/// from [`Self::new`] (every state off, the same value as `default()`) and the
/// chainable `with_*` setters; read it through the accessors. A widget's paint
/// gets its runtime states composed for it by `PseudoStateRead::states()`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PseudoStates {
    // Crate-visible so the resolver reads them directly; app code reads the
    // accessors below (each carries the state's documentation).
    pub(crate) hover: bool,
    pub(crate) focus: bool,
    pub(crate) focus_visible: bool,
    pub(crate) active: bool,
    pub(crate) selected: bool,
    pub(crate) disabled: bool,
    pub(crate) pressed: bool,
}

impl PseudoStates {
    /// No state set — the resting widget. The same value as `default()`.
    pub const fn new() -> Self {
        Self {
            hover: false,
            focus: false,
            focus_visible: false,
            active: false,
            selected: false,
            disabled: false,
            pressed: false,
        }
    }

    /// Pointer is over the widget.
    pub const fn hover(self) -> bool {
        self.hover
    }
    /// Widget has focus, from ANY source (keyboard or pointer). Gates every
    /// field of the `:focus` overlay except its `outline`.
    pub const fn focus(self) -> bool {
        self.focus
    }
    /// The focus is VISIBLE-worthy (the CSS `:focus-visible`): gates the
    /// `:focus` overlay's [`Style::outline`] — the focus ring. Controls pass
    /// keyboard-only focus here (a clicked button shows no ring); text
    /// editors, which style on any focus source, pass their plain focus. Only
    /// read while [`Self::focus`] is set.
    pub const fn focus_visible(self) -> bool {
        self.focus_visible
    }
    /// Widget is being activated (e.g., mouse down on a button).
    pub const fn active(self) -> bool {
        self.active
    }
    /// The widget's PERSISTENT ON state — checked, on, latched, the chosen
    /// segment, the current tab.
    ///
    /// Unlike every other bit here it is NOT an input state: no pointer and no
    /// key produces it, and the runtime never sets it. The WIDGET reports it
    /// from its own bound model when it resolves its style, and the resolver
    /// applies the `selected` slot first, under `:hover`, `:focus` and
    /// `:active` — the ON look is the surface the transient states are laid
    /// on — and below `:disabled`.
    pub const fn selected(self) -> bool {
        self.selected
    }
    /// Widget is disabled (overrides interactive states).
    pub const fn disabled(self) -> bool {
        self.disabled
    }
    /// Keyboard-actuation state (Space/Enter on focused widget) or
    /// touch-press. Distinct from [`Self::active`] (mouse-held). Both
    /// can coexist; the cascade applies the `:active` overlay if
    /// EITHER is set (the two are visually indistinguishable — see
    /// [`apply_pseudo_states`]).
    pub const fn pressed(self) -> bool {
        self.pressed
    }

    /// This value with [`Self::hover`] set to `on`.
    #[must_use]
    pub const fn with_hover(mut self, on: bool) -> Self {
        self.hover = on;
        self
    }
    /// This value with [`Self::focus`] set to `on`.
    #[must_use]
    pub const fn with_focus(mut self, on: bool) -> Self {
        self.focus = on;
        self
    }
    /// This value with [`Self::focus_visible`] set to `on`.
    #[must_use]
    pub const fn with_focus_visible(mut self, on: bool) -> Self {
        self.focus_visible = on;
        self
    }
    /// This value with [`Self::active`] set to `on`.
    #[must_use]
    pub const fn with_active(mut self, on: bool) -> Self {
        self.active = on;
        self
    }
    /// This value with [`Self::selected`] set to `on`.
    #[must_use]
    pub const fn with_selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    /// This value with [`Self::disabled`] set to `on`.
    #[must_use]
    pub const fn with_disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// This value with [`Self::pressed`] set to `on`.
    #[must_use]
    pub const fn with_pressed(mut self, on: bool) -> Self {
        self.pressed = on;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{FontStyle, FontWeight, TextAlign, TextDecoration, TextTransform};
    use crate::{ColorRole, Theme, ThemeColor};
    use openapp_geo::Insets;
    use openapp_paint::Color;

    fn root() -> ComputedStyle {
        ComputedStyle::root_default()
    }

    #[test]
    fn cascade_inherits_color_when_local_is_none() {
        let mut parent = root();
        parent.color = Color::rgb(0xFF, 0x00, 0x00).into();
        let local = Style::default();
        let computed = cascade(&parent, &local);
        assert_eq!(computed.ink(&Theme::light()), Color::rgb(0xFF, 0x00, 0x00));
    }

    #[test]
    fn cascade_overrides_color_when_local_is_some() {
        let parent = root();
        let local = Style {
            color: Some(Color::rgb(0x00, 0xFF, 0x00).into()),
            ..Default::default()
        };
        let computed = cascade(&parent, &local);
        assert_eq!(computed.ink(&Theme::light()), Color::rgb(0x00, 0xFF, 0x00));
    }

    /// The cascade carries an ink UNRESOLVED.
    /// A declared ROLE inherits like any other ink, and the value it
    /// stands for is decided by the theme of whoever READS it, not by the one
    /// in scope where it was declared.
    #[test]
    fn a_declared_role_survives_the_cascade_unresolved() {
        let parent = root();
        let local = Style {
            color: Some(ColorRole::OnBackground.into()),
            ..Default::default()
        };
        let computed = cascade(&parent, &local);
        assert_eq!(
            computed.color,
            ThemeColor::Role(ColorRole::OnBackground),
            "the cascade stored a resolved colour — a role declared outside a \
             `with_theme` scope would then paint the OUTER theme's ink inside it"
        );
        assert_eq!(computed.ink(&Theme::light()), Theme::light().on_background);
        assert_eq!(computed.ink(&Theme::dark()), Theme::dark().on_background);
    }

    #[test]
    fn cascade_resets_padding_to_zero_when_local_is_none() {
        let mut parent = root();
        parent.padding = Insets {
            top: 10.0,
            right: 10.0,
            bottom: 10.0,
            left: 10.0,
        };
        let local = Style::default();
        let computed = cascade(&parent, &local);
        // Reset, NOT inherited — child gets the default zero insets.
        assert_eq!(computed.padding, Insets::default());
    }

    #[test]
    fn cascade_resets_border_to_none_when_local_is_none() {
        let mut parent = root();
        parent.border = Border {
            color: Color::rgb(0xFF, 0xFF, 0xFF).into(),
            width: 4.0,
            style: crate::BorderStyle::Solid,
        };
        let local = Style::default();
        let computed = cascade(&parent, &local);
        assert_eq!(computed.border, Border::NONE);
    }

    #[test]
    fn cascade_inherits_typography_fields_when_local_is_none() {
        let mut parent = root();
        parent.font_family = "Helvetica".to_string();
        parent.font_size = 18.0;
        parent.font_weight = FontWeight::Bold;
        parent.font_style = FontStyle::Italic;
        parent.text_align = TextAlign::Center;
        parent.line_height = 1.5;
        let local = Style::default();
        let computed = cascade(&parent, &local);
        assert_eq!(computed.font_family, "Helvetica");
        assert_eq!(computed.font_size, 18.0);
        assert_eq!(computed.font_weight, FontWeight::Bold);
        assert_eq!(computed.font_style, FontStyle::Italic);
        assert_eq!(computed.text_align, TextAlign::Center);
        assert_eq!(computed.line_height, 1.5);
    }

    /// The four typography fields cascade (inherit) from the
    /// parent when the child overlay omits them. Reverting any one of the
    /// four `cascade()` inherit arms (e.g. hardcoding `letter_spacing: 0.0`)
    /// flips the matching assertion RED.
    #[test]
    fn cascade_inherits_new_typography_fields_when_local_is_none() {
        let mut parent = root();
        parent.letter_spacing = 2.5;
        parent.word_spacing = 4.0;
        parent.text_decoration = TextDecoration::Underline;
        parent.text_transform = TextTransform::Uppercase;
        let local = Style::default();
        let computed = cascade(&parent, &local);
        assert_eq!(computed.letter_spacing, 2.5);
        assert_eq!(computed.word_spacing, 4.0);
        assert_eq!(computed.text_decoration, TextDecoration::Underline);
        assert_eq!(computed.text_transform, TextTransform::Uppercase);
    }

    /// An explicit `Style` override for each typography field
    /// wins over the inherited parent value.
    #[test]
    fn cascade_overrides_new_typography_fields_when_local_is_some() {
        let mut parent = root();
        parent.letter_spacing = 2.5;
        parent.word_spacing = 4.0;
        parent.text_decoration = TextDecoration::Underline;
        parent.text_transform = TextTransform::Uppercase;
        let local = Style {
            letter_spacing: Some(-1.0),
            word_spacing: Some(0.0),
            text_decoration: Some(TextDecoration::Strikethrough),
            text_transform: Some(TextTransform::Lowercase),
            ..Default::default()
        };
        let computed = cascade(&parent, &local);
        // Negative letter_spacing survives finitize (tighter tracking is legit).
        assert_eq!(computed.letter_spacing, -1.0);
        assert_eq!(computed.word_spacing, 0.0);
        assert_eq!(computed.text_decoration, TextDecoration::Strikethrough);
        assert_eq!(computed.text_transform, TextTransform::Lowercase);
    }

    /// A non-finite `letter_spacing` / `word_spacing` overlay is
    /// normalized to the inert `0.0` at the finiteness SSOT (guards the
    /// unvalidated `openapp-text` spacing setters downstream).
    #[test]
    fn cascade_normalizes_nonfinite_spacing_to_zero() {
        let parent = root();
        let local = Style {
            letter_spacing: Some(f32::NAN),
            word_spacing: Some(f32::INFINITY),
            ..Default::default()
        };
        let computed = cascade(&parent, &local);
        assert_eq!(computed.letter_spacing, 0.0);
        assert_eq!(computed.word_spacing, 0.0);
    }

    #[test]
    fn pseudo_states_default_is_all_false() {
        let s = PseudoStates::default();
        assert!(!s.hover);
        assert!(!s.focus);
        assert!(!s.active);
        assert!(!s.disabled);
    }

    #[test]
    fn apply_pseudo_states_no_active_states_returns_base_clone() {
        let base = root();
        let hover_style = Style {
            opacity: Some(0.5),
            ..Default::default()
        };
        let out = apply_pseudo_states(
            &base,
            Some(&hover_style),
            None,
            None,
            None,
            None,
            PseudoStates::default(),
        );
        assert_eq!(out.opacity, base.opacity);
    }

    #[test]
    fn apply_pseudo_states_disabled_applied_last_wins_over_hover() {
        let base = root();
        let hover_style = Style {
            opacity: Some(0.7),
            ..Default::default()
        };
        let disabled_style = Style {
            opacity: Some(0.3),
            ..Default::default()
        };
        let out = apply_pseudo_states(
            &base,
            Some(&hover_style),
            None,
            None,
            None,
            Some(&disabled_style),
            PseudoStates {
                hover: true,
                focus: false,
                focus_visible: false,
                active: false,
                disabled: true,
                pressed: false,
                selected: false,
            },
        );
        // Disabled is applied last → overrides hover.
        assert_eq!(out.opacity, 0.3);
    }

    /// Mechanism witness — pseudo-state overlays MUST
    /// preserve base `background` when the overlay omits it.
    ///
    /// This is the regression test for the user-reported "buttons turn
    /// completely white on hover" defect: routed through `cascade(&out, s)`,
    /// an overlay would get parent→child RESET semantics — when `s.background`
    /// is `None` the cascade resets `out.background` to `Paint::TRANSPARENT`.
    /// `merge_overlay` preserves the base value; re-routing through `cascade`
    /// flips this test RED.
    #[test]
    fn apply_pseudo_states_overlay_preserves_base_background_when_overlay_omits_it() {
        // Construct a base with an explicit, recognizable background —
        // mirrors `ButtonTheme::primary_light().base.background` =
        // `palette::SYSTEM_BLUE_PRIMARY_LIGHT`.
        let mut base = root();
        let system_blue = openapp_paint::Paint::Solid(Color::rgb(0x00, 0x7A, 0xFF));
        base.background = Background::Paint(system_blue.clone());

        // Hover overlay sets ONLY opacity — mirrors
        // `ButtonTheme::primary_light().hover` literal at theme.rs:253-256.
        let hover_style = Style {
            opacity: Some(0.85),
            ..Default::default()
        };

        let out = apply_pseudo_states(
            &base,
            Some(&hover_style),
            None,
            None,
            None,
            None,
            PseudoStates {
                hover: true,
                focus: false,
                focus_visible: false,
                active: false,
                disabled: false,
                pressed: false,
                selected: false,
            },
        );

        // The overlay applied opacity 0.85 — that part WAS working pre-F1.
        assert_eq!(out.opacity, 0.85);

        // The defect-fingerprint pin: post-F1 the overlay MUST NOT erase
        // the base background. Pre-F1 this assertion trips RED because
        // `out.background` becomes `Paint::TRANSPARENT`. `Paint` does
        // not implement `PartialEq` (Skia-side types nested inside),
        // so the comparison is via the solid fill's color tuple.
        match (
            out.background.resolve(&crate::Theme::light()).solid_color(),
            system_blue.solid_color(),
        ) {
            (Some(actual), Some(expected)) => {
                assert_eq!(
                    (actual.r(), actual.g(), actual.b(), actual.a()),
                    (expected.r(), expected.g(), expected.b(), expected.a()),
                    "apply_pseudo_states must preserve base.background when \
                     the overlay omits it (P3.7.21 F1 — pre-F1 cascade-as-\
                     merger reset this to Paint::TRANSPARENT, breaking \
                     Button hover paint)",
                );
            }
            _ => panic!(
                "expected base background preserved as Paint::Solid; got \
                 a different variant — P3.7.21 F1 regression (overlay-\
                 merge collapsed background to TRANSPARENT)"
            ),
        }
    }

    /// Overlay merging preserves base `corner_radius`
    /// when the overlay omits it. Companion to the background-preservation
    /// pin above; pins the same override-or-preserve semantic across the
    /// other RESET-mode fields that pseudo-state overlays routinely omit.
    #[test]
    fn apply_pseudo_states_overlay_preserves_base_corner_radius_when_overlay_omits_it() {
        let mut base = root();
        base.corner_radius = 6.0;
        let hover_style = Style {
            opacity: Some(0.85),
            ..Default::default()
        };
        let out = apply_pseudo_states(
            &base,
            Some(&hover_style),
            None,
            None,
            None,
            None,
            PseudoStates {
                hover: true,
                ..Default::default()
            },
        );
        assert_eq!(
            out.corner_radius, 6.0,
            "Overlay merging must preserve base.corner_radius (RESET-mode \
             field) when the overlay omits it — pre-F1 it was reset to 0.0",
        );
    }

    /// Pseudo-state overlays preserve the base's typography
    /// fields when the overlay omits them (override-or-preserve). Reverting
    /// a `merge_overlay` arm to a hardcoded default flips this RED.
    #[test]
    fn apply_pseudo_states_overlay_preserves_new_typography_fields_when_overlay_omits() {
        let mut base = root();
        base.letter_spacing = 3.0;
        base.word_spacing = 5.0;
        base.text_decoration = TextDecoration::Underline;
        base.text_transform = TextTransform::Capitalize;
        // A hover overlay that touches ONLY opacity must not erase the new
        // inherited typography fields.
        let hover_style = Style {
            opacity: Some(0.85),
            ..Default::default()
        };
        let out = apply_pseudo_states(
            &base,
            Some(&hover_style),
            None,
            None,
            None,
            None,
            PseudoStates {
                hover: true,
                ..Default::default()
            },
        );
        assert_eq!(out.opacity, 0.85);
        assert_eq!(out.letter_spacing, 3.0);
        assert_eq!(out.word_spacing, 5.0);
        assert_eq!(out.text_decoration, TextDecoration::Underline);
        assert_eq!(out.text_transform, TextTransform::Capitalize);
    }
}
