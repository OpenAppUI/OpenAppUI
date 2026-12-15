//! **A node's pseudo-state, read** (`openapp-widgets::pseudo_state_paint`
//! re-exports it).
//!
//! The arena stores one runtime bitset per node ([`crate::PseudoBits`],
//! framework-internal). [`PseudoStateRead`] is its ONE decoder — DISABLED
//! dominating every interactive bit — and the read every public door carries:
//! a widget's paint (`PseudoStateRead::read`), its geometry pass
//! ([`crate::GeometryBounds::pseudo_state`]) and its state opacity
//! ([`crate::Widget::state_opacity`]). It composes into the style resolver's
//! [`PseudoStates`] through [`PseudoStateRead::states`], never by literal.

use openapp_style::PseudoStates;

use crate::{PaintCtx, WidgetArena, WidgetId};

/// Per-widget pseudo-state read. Mirrors the disabled-suppression rule
/// in `button.rs:585-590` — DISABLED dominates HOVER/PRESSED/FOCUS.
///
/// One shape, the same as its pair `PseudoStates`:
/// `#[non_exhaustive]` with private fields, so a new runtime fact is one more
/// accessor and never a breaking change, and no caller can build a read the
/// runtime never produces (disabled AND hovered, say). It comes from the
/// runtime's reader ([`Self::read`] / [`Self::read_id`] / [`Self::read_arena`]),
/// is narrowed only by the combinators that keep its invariants
/// (`with_disabled`, `with_*_within`, `with_item_pointer`), and is read through
/// the accessors below, named after the former fields.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct PseudoStateRead {
    disabled: bool,
    hovered: bool,
    pressed: bool,
    active: bool,
    focused: bool,
    pointer_focus: bool,
    focus_within: bool,
    hover_within: bool,
    active_within: bool,
}

impl PseudoStateRead {
    /// `(bits & DISABLED) != 0`.
    #[inline]
    pub fn disabled(self) -> bool {
        self.disabled
    }
    /// `!disabled && (bits & HOVER) != 0`.
    ///
    /// This is how a widget learns the pointer left it: the runtime clears the
    /// bit and repaints the widget (no event is delivered for a per-widget
    /// leave). Per-part hover state (a hovered segment) is shown only while
    /// this is `true`.
    #[inline]
    pub fn hovered(self) -> bool {
        self.hovered
    }
    /// `!disabled && (bits & PRESSED) != 0`.
    #[inline]
    pub fn pressed(self) -> bool {
        self.pressed
    }
    /// `!disabled && (bits & ACTIVE) != 0` — the pointer-down "held"
    /// axis the [`openapp_style::PseudoStates`] style resolver consumes
    /// (Checkbox / Switch / Button state slots).
    #[inline]
    pub fn active(self) -> bool {
        self.active
    }
    /// `!disabled && (bits & FOCUS) != 0`.
    #[inline]
    pub fn focused(self) -> bool {
        self.focused
    }
    /// `(focused || focus_within) && (bits & FOCUS_POINTER) != 0` — the focus
    /// (the node's own, or the focus inside it: the runtime mirrors the
    /// focused node's modality onto the focus-within chain) was acquired by a
    /// pointer click (see `arena.rs::pseudo::FOCUS_POINTER`). Ring sites use
    /// [`Self::focus_ring`] instead of `focused` directly.
    #[inline]
    pub fn pointer_focus(self) -> bool {
        self.pointer_focus
    }
    /// `!disabled && (bits & FOCUS_WITHIN) != 0` — keyboard focus is on a
    /// strict descendant along the declaring chain (an embedded part, or the
    /// content of a popup this node declared). Produced by the runtime
    /// (`arena.rs::pseudo::FOCUS_WITHIN`); nothing maps it automatically — a
    /// composite whose focus holder is internal folds it into its own focus
    /// look.
    #[inline]
    pub fn focus_within(self) -> bool {
        self.focus_within
    }
    /// `!disabled && (bits & HOVER_WITHIN) != 0` — the pointer is over a
    /// strict descendant along the declaring chain (a
    /// container's content child, or a popup this node declared). Produced by
    /// the runtime (`arena.rs::pseudo::HOVER_WITHIN`); a node whose hover look
    /// covers its subtree folds it in with [`Self::with_hover_within`].
    #[inline]
    pub fn hover_within(self) -> bool {
        self.hover_within
    }
    /// Runtime primary-press fact on strict declaring ancestors.
    /// Composites opt in with [`Self::with_active_within`].
    #[inline]
    pub fn active_within(self) -> bool {
        self.active_within
    }

    /// **This read with its pointer facts replaced** — for a host whose
    /// pointer surface is not its own node: an item host (the
    /// runtime's `ItemPointer`: hovered is the hovered item's, active only
    /// while a held press is over the item it started on) or a composite
    /// relaying a part's press. DISABLED still dominates all three.
    #[inline]
    pub fn with_pointer(self, hovered: bool, active: bool, pressed: bool) -> Self {
        let on = !self.disabled;
        Self {
            hovered: on && hovered,
            active: on && active,
            pressed: on && pressed,
            ..self
        }
    }

    /// **This read with its focus taken from `other`** — a composite whose
    /// focus holder is a different node it reads (a disclosure group's toggle,
    /// a column body's owning view): `focused` and the pointer modality come
    /// from `other`, DISABLED (this node's) still dominates, and the modality
    /// is kept only alongside a focus it can qualify.
    #[inline]
    pub fn with_focus_from(self, other: Self) -> Self {
        let focused = !self.disabled && other.focused;
        Self {
            focused,
            pointer_focus: (focused || self.focus_within) && other.pointer_focus,
            ..self
        }
    }
}

impl PseudoStateRead {
    /// Reads the arena pseudo-state sidecar for `ctx.widget_id` and
    /// returns the canonical view (mirrors `button.rs:585-590`).
    ///
    /// This is THE single reader entry point: no
    /// widget calls `ctx.arena.pseudo_state_bits(..)` itself — every paint
    /// body routes through `read_pseudo_state` / `read_pseudo_state_id` (openapp-widgets),
    /// so the raw arena accessor is cited exactly once (here).
    #[inline]
    pub fn read(ctx: &PaintCtx<'_>) -> Self {
        Self::read_id(ctx, ctx.widget_id())
    }

    /// Reads the pseudo-state sidecar for an ARBITRARY `id` (a child /
    /// embedded node) rather than `ctx.widget_id`. The FocusManager-owned
    /// search fields inside `FindBar` / `CommandPalette` are 0×0 headless
    /// nodes whose FOCUS bit their host reads to gate a caret / ring — this
    /// is the sanctioned foreign-node read.
    pub fn read_id(ctx: &PaintCtx<'_>, id: WidgetId) -> Self {
        Self::read_arena(ctx.arena, id)
    }

    /// Reads the pseudo-state sidecar for `id` straight from the ARENA — the
    /// one place the raw `pseudo_state_bits` accessor is cited. Both the paint
    /// reader ([`Self::read_id`]) and the geometry-pass reader
    /// (`read_pseudo_state_geometry`) route through here, so a text widget
    /// that prepares its caret / focus geometry in `prepare_geometry` (a
    /// [`crate::GeometryCtx`], which carries no painter) reads the SAME resolved view
    /// its paint body does (exactly one reader).
    pub fn read_arena(arena: &WidgetArena, id: WidgetId) -> Self {
        Self::decode(arena.pseudo_state_bits(id))
    }

    /// Resolve raw runtime bits (a mounted read-only state source) with the same
    /// suppression policy. Framework-internal: the bits are `__runtime-internal`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support", feature = "__runtime-internal"))]
    pub fn from_bits(bits: crate::PseudoBits) -> Self {
        Self::decode(bits)
    }

    /// The decoder behind [`Self::from_bits`], crate-visible in every build.
    pub(crate) fn decode(bits: crate::PseudoBits) -> Self {
        let disabled = (bits & crate::pseudo::DISABLED) != 0;
        let focused = !disabled && (bits & crate::pseudo::FOCUS) != 0;
        let focus_within = !disabled && (bits & crate::pseudo::FOCUS_WITHIN) != 0;
        Self {
            disabled,
            hovered: !disabled && (bits & crate::pseudo::HOVER) != 0,
            pressed: !disabled && (bits & crate::pseudo::PRESSED) != 0,
            active: !disabled && (bits & crate::pseudo::ACTIVE) != 0,
            focused,
            pointer_focus: (focused || focus_within) && (bits & crate::pseudo::FOCUS_POINTER) != 0,
            focus_within,
            hover_within: !disabled && (bits & crate::pseudo::HOVER_WITHIN) != 0,
            active_within: !disabled && (bits & crate::pseudo::ACTIVE_WITHIN) != 0,
        }
    }

    /// **The focus-visible discipline** — `true` when a focus RING should
    /// paint: the widget is focused AND the focus was NOT acquired by a
    /// pointer click (native macOS: clicking a button-like control shows
    /// no ring; Tab / arrow-key focus does). Text-entry widgets keep
    /// gating on [`Self::focused`] — they style on any focus source.
    #[inline]
    pub fn focus_ring(&self) -> bool {
        self.focused && !self.pointer_focus
    }

    /// Return this view with the DISABLED axis REPLACED by `disabled`,
    /// re-applying the domination rule.
    ///
    /// For an INLINE-painted child that owns no arena node of its own — the
    /// chips a `ChipGroup` paints into the GROUP's node — whose
    /// effective disabled state its owner resolves, while HOVER / PRESSED /
    /// FOCUS still come from the node actually being painted.
    #[inline]
    pub fn with_disabled(self, disabled: bool) -> Self {
        if disabled {
            return Self {
                disabled: true,
                hovered: false,
                pressed: false,
                active: false,
                focused: false,
                pointer_focus: false,
                focus_within: false,
                hover_within: false,
                active_within: false,
            };
        }
        Self {
            disabled: false,
            ..self
        }
    }

    /// Returns `true` when at least one of HOVER / PRESSED / FOCUS is
    /// engaged on a non-disabled widget. Useful for short-circuiting
    /// the no-tint path in paint bodies whose idle state is the
    /// dominant render case.
    #[inline]
    pub fn any_active(&self) -> bool {
        self.hovered || self.pressed || self.focused
    }

    /// **Focus inside counts as focus** — for a composite whose keyboard focus
    /// holder is an internal part (NumberField's embedded field, a picker's
    /// popup field): `focused` becomes `focused || focus_within`, so the one
    /// resolver's `focus` rung lights while the part holds focus.
    /// `pointer_focus` already carries the modality of the focus inside (the
    /// runtime mirrors it), so [`Self::focus_ring`] stays keyboard-only: a
    /// click-opened picker shows no ring, a keyboard-opened one does.
    ///
    /// Read the view through `read_pseudo_state_source` (openapp-widgets) so the paint
    /// subscribes to the bit — the runtime marks nothing dirty when
    /// `FOCUS_WITHIN` flips.
    #[inline]
    pub fn with_focus_within(self) -> Self {
        Self {
            focused: self.focused || self.focus_within,
            ..self
        }
    }

    /// **Hover inside counts as hover** — for a node whose
    /// hover look covers its subtree (a `Container` with a `:hover` slot, a
    /// `SelectableRow` under its full-bleed content): `hovered` becomes
    /// `hovered || hover_within`.
    ///
    /// Read the view through `read_pseudo_state_source` (openapp-widgets) (or a mount-bound
    /// source) so the reader subscribes to the bit — the runtime marks nothing
    /// dirty when `HOVER_WITHIN` flips.
    #[inline]
    pub fn with_hover_within(self) -> Self {
        Self {
            hovered: self.hovered || self.hover_within,
            ..self
        }
    }
    /// A press inside counts as Active. Uses the same mount-bound state source
    /// as hover-within; the producer marks no ancestors dirty.
    #[inline]
    pub fn with_active_within(self) -> Self {
        Self {
            active: self.active || self.active_within,
            ..self
        }
    }

    /// **The style states this read resolves with** —
    /// the ONE composition of a runtime read into [`PseudoStates`]: hover,
    /// focus, the keyboard-only focus ring ([`Self::focus_ring`]) as
    /// `focus_visible`, active, disabled and pressed. `selected` is the
    /// widget's own model, never a runtime fact: chain
    /// [`PseudoStates::with_selected`] for an ON widget. A text-entry widget
    /// that rings on any focus overrides `focus_visible` with `focused`.
    #[inline]
    pub fn states(self) -> PseudoStates {
        PseudoStates::new()
            .with_hover(self.hovered)
            .with_focus(self.focused)
            .with_focus_visible(self.focus_ring())
            .with_active(self.active)
            .with_disabled(self.disabled)
            .with_pressed(self.pressed)
    }
}
