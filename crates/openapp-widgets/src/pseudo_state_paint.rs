//! Shared helpers that read a widget's pseudo-state bits (hover, pressed,
//! focus, disabled) at paint time.
//!
//! Every widget paint body reads
//! `ctx.arena.pseudo_state_bits(ctx.widget_id)` and differentiates paint
//! output by HOVER / PRESSED / FOCUS / DISABLED. The canonical pattern
//! mirrors `crates/openapp-widgets/src/button.rs:585-590`.
//!
//! This helper module exposes the canonical [`PseudoStateRead`] struct
//! and the [`read_pseudo_state`] entry point that every pseudo-state-aware
//! widget calls at the top of its `paint` body. Centralising the read
//! in one place lets the V-22 mechanism-witness audit
//! (`audit-mechanism-witness --strict`) cite a single `pseudo_state_bits`
//! call per widget and lets the maker fold-back any future bit-layout
//! change in one location.

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_style::defaults::WashState;
use openapp_style::Theme;
use openapp_widget::GeometryCtx;
use openapp_widget::PaintCtx;
use openapp_widget::WidgetId;

// ── Dark-mode discrimination: ERADICATED (Phase 5.7 Color Wiring, D6/D8/p57-12)
//
// The former `pub fn is_dark_cascade(&ComputedStyle) -> bool` luminance GUESS
// (plus its private helpers `is_color_dark` / `relative_luminance` /
// `representative_stop` and the `OPAQUE_FLOOR_ALPHA` / `DARK_LUMINANCE_THRESHOLD`
// consts) lived here. It reconstructed the light/dark mode from the cascaded
// `ComputedStyle.background` because the real `Theme` never reached paint —
// fragile (a custom dark-ish background under a light theme mis-fired to the
// dark palette) and a SECOND, competing source of theme truth (the "dual path"
// the user rejected, DECISIONS.md D1). With the resolved `Theme` now threaded to
// paint (`PaintCtx.app_theme`, p57-04), the AUTHORITATIVE mode bit
// `ctx.app_theme().is_dark()` (p57-09) replaces the guess everywhere: every
// widget reads the fact, not a reconstruction. The whole guess class — this fn,
// the copy-pasted `is_dark_theme` local helpers, and the inline
// `== Theme::dark().background` chip branch — has been eradicated crate-wide
// (D8, "like smallpox"). The `chrome_overlay` / `focus_ring_color` consumers
// below take the resolved `is_dark: bool` directly from the caller.

pub use openapp_widget::PseudoStateRead;

/// An item host's read with the pointer bits taken from its
/// ITEMS (the runtime's [`openapp_widget::ItemPointer`]), not from the host
/// node: the pointer surface is the hovered item's, and active only while a
/// held press is over the item it started on. DISABLED still dominates.
pub(crate) fn over_items<K: PartialEq>(
    psr: PseudoStateRead,
    pointer: &openapp_widget::ItemPointer<K>,
) -> PseudoStateRead {
    psr.with_pointer(pointer.hovered.is_some(), pointer.active.is_some(), false)
}

/// Convenience free function — `let psr = read_pseudo_state(ctx);` at
/// the top of paint bodies that prefer free-function over UFCS.
#[inline]
pub fn read_pseudo_state(ctx: &PaintCtx<'_>) -> PseudoStateRead {
    PseudoStateRead::read(ctx)
}

/// **When a trigger's focus ring shows**.
///
/// A named choice, not a `bool`: a call site reads as the rule it picks, and
/// the focus-visual arm derives the text family from the `AnyFocus` sites.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FocusRingOn {
    /// Keyboard focus only (the focus-visible discipline): a click-focused
    /// trigger shows no ring.
    Keyboard,
    /// Any focus: the text family's rule (owner's variant D). A text-entry
    /// trigger rings however it was focused.
    AnyFocus,
}

/// **The states a popup trigger resolves**
/// — the one mapping every picker trigger feeds `defaults::trigger_slots`
/// with, so paint and `Widget::state_opacity` cannot disagree. `psr` is the
/// view AFTER [`PseudoStateRead::with_focus_within`] (an open popup is focus
/// inside). `ring` picks when the focus ring shows.
pub(crate) fn trigger_states(
    psr: PseudoStateRead,
    ring: FocusRingOn,
) -> openapp_style::PseudoStates {
    match ring {
        FocusRingOn::Keyboard => psr.states(),
        FocusRingOn::AnyFocus => psr.states().with_focus_visible(psr.focused()),
    }
}

/// **The paint reader that SUBSCRIBES**:
/// the node's pseudo-state read through its state `source` — the arena's
/// `WidgetArena::pseudo_state_source`, taken at mount — so the paint repaints
/// when a bit flips that the runtime does not mark dirty itself
/// (`FOCUS_WITHIN`). Before mount (unbound) it is the plain arena read.
///
/// Every reader of [`PseudoStateRead::focus_within`] goes through here.
pub fn read_pseudo_state_source(
    ctx: &PaintCtx<'_>,
    source: &openapp_widget::MountBound<openapp_widget::PseudoBits>,
) -> PseudoStateRead {
    source
        .get()
        .map_or_else(|| PseudoStateRead::read(ctx), PseudoStateRead::from_bits)
}

/// Convenience free function reading a FOREIGN node's pseudo-state (a child /
/// embedded field), for hosts that gate on another widget's FOCUS bit. See
/// [`PseudoStateRead::read_id`].
#[inline]
pub fn read_pseudo_state_id(ctx: &PaintCtx<'_>, id: WidgetId) -> PseudoStateRead {
    PseudoStateRead::read_id(ctx, id)
}

/// Convenience free function for the GEOMETRY pass — `prepare_geometry`
/// bodies receive a [`GeometryCtx`] (arena + widget id, no painter) and gate
/// caret / focus geometry on the FOCUS bit before paint. Same single reader
/// ([`PseudoStateRead::read_arena`]) as the paint-time [`read_pseudo_state`].
#[inline]
pub fn read_pseudo_state_geometry(ctx: &GeometryCtx<'_>) -> PseudoStateRead {
    PseudoStateRead::read_arena(ctx.arena, ctx.widget_id())
}

// ─── Tint helpers ─────────────────────────────────────────────────────

/// The item looks of an open popup list — Dropdown, Combobox: its
/// highlighted row is its `selected` item, the focused
/// selection pair (an open list's highlight is always the live
/// keyboard / pointer target), resolved through the one item resolver and
/// painted through `openapp_widget::paint_item`.
pub(crate) fn popup_list_looks(
    parent: &openapp_style::ComputedStyle,
    theme: &Theme,
) -> openapp_widget::ItemSurfaces {
    openapp_widget::ItemSurfaces::resolve(
        parent,
        &openapp_style::StyleSlots::default(),
        &openapp_style::StyleSlots::default()
            .with_selected(openapp_style::defaults::selected_row(theme, true)),
        openapp_style::AccessibilityPreferences::default(),
        openapp_style::PseudoStates::default(),
    )
}

/// styleable-adoption family 4 — whether a collection's pointer rungs change
/// the text ink: the resolver's answer with a pointer rung on, compared with
/// its answer at rest (never a slot field read). Only then does the row under
/// the pointer re-ink its content, so a host whose hover look is a wash never
/// re-prepares its rows as the pointer moves between them.
pub(crate) fn pointer_rungs_ink(
    parent: &openapp_style::ComputedStyle,
    theme: &Theme,
    slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
    fallback: &openapp_style::StyleSlots,
) -> bool {
    let ink = |states| {
        openapp_style::resolve_style_slots(
            parent,
            slots,
            fallback,
            openapp_style::AccessibilityPreferences::default(),
            states,
        )
        .ink(theme)
    };
    let rest = ink(openapp_style::PseudoStates::default());
    [
        openapp_style::PseudoStates::new().with_hover(true),
        openapp_style::PseudoStates::new().with_active(true),
    ]
    .into_iter()
    .any(|states| ink(states) != rest)
}

/// styleable-adoption family 4 — THE inks a collection row's content is
/// shaped AND painted in, resolved once from the host's per-surface looks: the
/// row under the pointer takes the `pointer` look's ink when the pointer rungs
/// declare one ([`pointer_rungs_ink`]), a selected row the `selected` look's
/// ink, every other row the cascaded ink (`None`). The
/// host's paint and its geometry preparation both build this from the same
/// looks, so the ink a label is shaped in and the ink it is painted in are
/// one decision.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RowInks {
    selected: Color,
    pointer: Option<Color>,
}

impl RowInks {
    /// `pointer_inks`: [`pointer_rungs_ink`] for the host's slots and pack.
    pub(crate) fn of(
        looks: &openapp_widget::ItemSurfaces,
        theme: &Theme,
        pointer_inks: bool,
    ) -> Self {
        Self {
            selected: looks.selected.ink(theme),
            pointer: pointer_inks
                .then(|| looks.pointer.as_ref().map(|look| look.ink(theme)))
                .flatten(),
        }
    }

    /// These inks for a host's MOUNTED rows, with its
    /// disabled token: each row picks by its own state
    /// (`openapp_widget::ItemInks::ink_for`: a declared pointer ink on the row
    /// under the pointer, then the selected ink, then none).
    pub(crate) fn item_inks(self, disabled_opacity: f32) -> openapp_widget::ItemInks {
        openapp_widget::ItemInks {
            selected: Some(self.selected),
            pointer: self.pointer,
            disabled_opacity,
        }
    }

    /// The ink of one row, in the ladder's order: a declared pointer ink on
    /// the row under the pointer, then the selected ink, then none.
    pub(crate) fn for_row(self, selected: bool, pointed: bool) -> Option<Color> {
        match (pointed.then_some(self.pointer).flatten(), selected) {
            (Some(pointer), _) => Some(pointer),
            (None, true) => Some(self.selected),
            (None, false) => None,
        }
    }
}

/// Run an INLINE part's draw `body` inside ONE `push_layer(opacity)` /
/// `pop_layer()` bracket when `opacity < 1.0` — the opacity of content a
/// widget paints WITHOUT an arena node of its own (a badge stamped over its
/// host, a chip inside a ChipGroup), which the runtime's per-node layer
/// therefore never sees. A node's own state dim is the runtime's layer, never
/// this.
///
/// `opacity` is clamped to `[0.0, 1.0]`; `>= 1.0` runs `body` with no layer.
/// Panic-safe: a drop guard pops the layer on every exit path.
pub(crate) fn with_inline_opacity_layer(
    ctx: &mut PaintCtx<'_>,
    opacity: f32,
    body: impl FnOnce(&mut PaintCtx<'_>),
) {
    let alpha = opacity.clamp(0.0, 1.0);
    if alpha >= 1.0 {
        body(ctx);
        return;
    }
    ctx.painter.push_layer(alpha);
    struct PopOnDrop<'a, 'p>(&'a mut PaintCtx<'p>);
    impl Drop for PopOnDrop<'_, '_> {
        fn drop(&mut self) {
            self.0.painter.pop_layer();
        }
    }
    let guard = PopOnDrop(ctx);
    body(guard.0);
    drop(guard);
}

/// **The PseudoStates a node's read describes** — its
/// [`PseudoStateRead::states`] with the widget's own persistent ON state
/// `selected` (DISABLED dominating it too).
pub(crate) fn selected_states(psr: PseudoStateRead, selected: bool) -> openapp_style::PseudoStates {
    psr.states().with_selected(selected && !psr.disabled())
}

/// The states a node that resolves only FOCUS and DISABLED paints with — the
/// text family (no hover / press look).
pub(crate) fn text_family_states(psr: PseudoStateRead) -> openapp_style::PseudoStates {
    openapp_style::PseudoStates::new()
        .with_focus(psr.focused())
        .with_focus_visible(psr.focused())
        .with_disabled(psr.disabled())
}

/// **A widget's answer to `Widget::state_opacity`**: its
/// declared slots over `pack`, resolved for `states` — the SAME pack and the
/// SAME states its paint resolves with (a widget whose paint ignores an axis,
/// e.g. the text family's hover, ignores it here too).
pub(crate) fn state_opacity_of(
    slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
    pack: &openapp_style::StyleSlots,
    states: openapp_style::PseudoStates,
) -> Option<f32> {
    openapp_style::resolve_state_opacity(slots, pack, states)
}

/// **THE default focus ring for a widget that is not (yet) `Styleable`** —
/// `(ring, armed)` for [`openapp_widget::SurfacePaintState::paint_outline`]:
/// the stock [`openapp_style::defaults::focus_outline`] while the widget has
/// KEYBOARD focus ([`PseudoStateRead::focus_ring`] — a click-focused control
/// shows no ring), [`openapp_style::ResolvedOutline::NONE`] otherwise; `armed` is the
/// stock ring's reach either way, so the frame that gains focus already
/// repaints the band the ring lands in. The one place the focus-visible gate
/// lives for these widgets.
pub fn default_focus_ring(
    psr: PseudoStateRead,
    theme: &Theme,
) -> (openapp_style::ResolvedOutline, openapp_geo::Insets) {
    // Resolved against the painting theme: this is a paint read, and the ring
    // it returns goes straight to the painter.
    let stock = openapp_style::defaults::focus_outline(theme).resolve(theme);
    let ring = if psr.focus_ring() {
        stock
    } else {
        openapp_style::ResolvedOutline::NONE
    };
    (ring, stock_ring_armed_reach(theme))
}

/// The reach the stock keyboard ring is ARMED with under `theme`: the
/// `armed` [`default_focus_ring`] hands `paint_outline`, and what a widget
/// records at geometry preparation (`SurfacePaintState::prepare_outline`) so a
/// popup anchored to it clears the ring of THIS frame's theme. One computation
/// for both, so the anchor and the paint cannot drift.
pub fn stock_ring_armed_reach(theme: &Theme) -> openapp_geo::Insets {
    openapp_style::defaults::focus_outline(theme)
        .resolve(theme)
        .reach()
}

/// The text family's focus visual for a widget that paints its own field
/// chrome (NumberField, the Combobox default chrome, CommandPalette, the
/// Date/Time pickers): read from THE text pack's `focus` slot
/// ([`openapp_style::defaults::text_field_slots`]) — the one place the family's
/// focus visual is decided.
#[derive(Clone, Copy, Debug)]
pub struct TextFamilyFocus {
    /// The border color the focus slot swaps in while focused (`None`: keep
    /// the resting border).
    pub border: Option<Color>,
    /// The ring to paint now ([`openapp_style::ResolvedOutline::NONE`] unless
    /// focused), resolved against the theme [`text_family_focus`] was given.
    pub ring: openapp_style::ResolvedOutline,
    /// The slot ring's reach, armed every frame (see
    /// `SurfacePaintState::paint_outline`).
    pub armed: openapp_geo::Insets,
}

/// Resolve [`TextFamilyFocus`] for `psr`. The text family styles on ANY focus
/// source (a clicked field shows its focus visual), so this reads
/// [`PseudoStateRead::focused`], not the keyboard-only ring gate.
pub fn text_family_focus(psr: PseudoStateRead, theme: &Theme) -> TextFamilyFocus {
    // Through the ONE resolver: the stock text pack, resting and focused.
    let pack = openapp_style::defaults::text_field_slots(theme);
    let resolve = |focus: bool| {
        openapp_style::resolve_style_slots(
            &openapp_style::ComputedStyle::root_default(),
            &openapp_style::StyleSlots::default(),
            &pack,
            openapp_style::AccessibilityPreferences::default(),
            openapp_style::PseudoStates::new()
                .with_focus(focus)
                .with_focus_visible(focus),
        )
    };
    let (rest, focused) = (resolve(false), resolve(true));
    TextFamilyFocus {
        border: (psr.focused() && focused.declared_border() != rest.declared_border())
            .then(|| focused.border(theme).color),
        ring: if psr.focused() {
            focused.outline(theme)
        } else {
            openapp_style::ResolvedOutline::NONE
        },
        armed: openapp_style::armed_outline_reach(&openapp_style::StyleSlots::default(), &pack),
    }
}

/// Which reading of a two-state control (Checkbox / Switch) a fallback pack is
/// for — the two are painted on different materials.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TwoStateReading {
    /// The resting box / OFF track: it sits on the PAGE.
    Resting,
    /// The checked box / ON track: it IS the accent fill.
    Lit,
}

/// The resting frame's width: the hairline every control
/// silhouette of the family declares (`radio_slots`' ring, the switch track).
const TWO_STATE_FRAME_WIDTH: f32 = 1.0;

/// **CARD B5** — the default STATE-slot fallback pack for the checkbox / switch
/// family, one per [`TwoStateReading`]: the stock pointer washes on the
/// reading's ground, the stock focus ring in the `focus` slot (focus-outline),
/// the stock `disabled` rung (`defaults::disabled_slot` — THE disabled dim) and
/// the stock LIT look in the `selected` slot. A per-instance
/// [`openapp_style::Styleable`] slot overrides its state; an unset state keeps
/// this default.
///
/// The RESTING reading carries the `radio_slots` base: the
/// `surface` role the hollow / OFF track is filled with and THE derived border
/// ink (`defaults::border`, ≥ 3:1, following `Theme::lines` and
/// increase-contrast) as its frame. The LIT reading has no base, so the checked
/// box / ON track never inherits the resting frame.
pub(crate) fn control_state_fallback(
    theme: &Theme,
    reading: TwoStateReading,
) -> openapp_style::StyleSlots {
    use openapp_style::defaults::wash_slot;
    // The GROUND is per reading because the two readings are different
    // materials: the resting box sits on the page, the lit box IS the accent
    // fill. A single pack would have to pick one ink for both, and picking the
    // page's would wash a blue checked box with BLACK while the blue Primary
    // button beside it washes with white (card `w3-13`).
    let ground = match reading {
        TwoStateReading::Resting => openapp_style::GroundRole::Background,
        TwoStateReading::Lit => openapp_style::GroundRole::Primary,
    };
    let slots = openapp_style::StyleSlots::default()
        // NEW PIXELS, deliberately (card `w3-13`): a checkbox and a switch had
        // no pointer rungs at all, so they were the only controls in the
        // framework that did not acknowledge a pointer resting on them.
        .with_hover(wash_slot(theme, ground, WashState::Hover))
        .with_active(wash_slot(theme, ground, WashState::Pressed))
        .with_focus(openapp_style::defaults::focus_slot(theme))
        // The stock LIT look of a two-state control — a checked box, an ON
        // switch (card `styleable-adoption`): the BRAND ACCENT fill with its
        // paired ink, the role pair Button and Dial paint their lit state
        // with. Heat 1 / U6-10: this slot is the ONLY source of the lit fill and
        // ink — the paint bodies read no `theme.primary` fallback.
        .with_selected(
            openapp_style::Style::default()
                .with_background(theme.primary)
                .with_color(theme.on_primary),
        )
        .with_disabled(openapp_style::defaults::disabled_slot(theme));
    match reading {
        TwoStateReading::Resting => slots.with_base(
            openapp_style::Style::default()
                .with_background(theme.surface)
                .with_border(openapp_style::Border::new(
                    TWO_STATE_FRAME_WIDTH,
                    openapp_style::BorderStyle::Solid,
                    openapp_style::defaults::border(theme),
                )),
        ),
        TwoStateReading::Lit => slots,
    }
}

/// The resting surface of a two-state control as a fill: the
/// resolved background, or — when it is a fully transparent solid (a caller's
/// declaration) — the opaque surface floor, never the text ink's pole.
pub(crate) fn resting_surface_fill(
    resting: &openapp_style::ComputedStyle,
    theme: &Theme,
) -> openapp_paint::Paint {
    let fill = resting.fill(theme);
    if fill.solid_color().is_some_and(|c| c.a() == 0) {
        openapp_paint::Paint::Solid(crate::surface_fallback::surface_floor(theme))
    } else {
        fill
    }
}

/// The resolved style of a widget with NO stock
/// pack and NO pseudo-states (a pure layout container, a leaf that paints no
/// state), read for LAYOUT (`openapp_style::resolve_style_slots_for_layout`):
/// its declared box through the one resolver, over the root cascade. For its
/// reset box fields (padding, border, …) the parent is irrelevant; a caller
/// that needs inherited typography passes its own cascade to the resolver.
pub(crate) fn resolve_declared_for_layout(
    parent: &openapp_style::ComputedStyle,
    slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
) -> openapp_style::ComputedStyle {
    openapp_style::resolve_style_slots_for_layout(
        parent,
        slots,
        &openapp_style::StyleSlots::default(),
        openapp_style::AccessibilityPreferences::system_snapshot(),
        openapp_style::PseudoStates::default(),
    )
}

/// The PAINT read of a widget with no stock pack
/// and no pseudo-states: its declaration over `parent` (the node's cascade)
/// through the one resolver, with the process accessibility prefs (so a
/// declared font size scales once, like every font size).
pub(crate) fn resolve_declared(
    parent: &openapp_style::ComputedStyle,
    slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
) -> openapp_style::ComputedStyle {
    openapp_style::resolve_style_slots(
        parent,
        slots,
        &openapp_style::StyleSlots::default(),
        openapp_style::AccessibilityPreferences::signal().get(),
        openapp_style::PseudoStates::default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use openapp_widget::pseudo;

    // api-leftovers-5: the reads below come from the runtime's decoder, not a
    // literal — `PseudoStateRead` has private fields now, and a test that
    // builds a read the runtime never produces proves nothing about it.
    #[test]
    fn read_disabled_dominates_other_bits() {
        // The documented suppression rule (mirrors `button.rs:585-590`): a
        // disabled node with every interactive bit set reads as disabled only.
        let psr = PseudoStateRead::from_bits(
            pseudo::DISABLED
                | pseudo::HOVER
                | pseudo::PRESSED
                | pseudo::ACTIVE
                | pseudo::FOCUS
                | pseudo::FOCUS_WITHIN
                | pseudo::HOVER_WITHIN
                | pseudo::ACTIVE_WITHIN,
        );
        assert!(psr.disabled());
        assert!(!psr.any_active());
        assert!(!psr.hovered() && !psr.pressed() && !psr.active() && !psr.focused());
        assert!(!psr.focus_within() && !psr.hover_within() && !psr.active_within());
    }

    #[test]
    fn with_disabled_replaces_the_axis_for_an_inline_child() {
        // The ChipGroup seam: an inline-painted chip keeps the painted node's
        // HOVER/PRESSED/FOCUS but takes its OWN disabled state.
        let group = PseudoStateRead::from_bits(pseudo::HOVER | pseudo::FOCUS);
        let enabled_chip = group.with_disabled(false);
        assert_eq!(enabled_chip, group);
        let disabled_chip = group.with_disabled(true);
        assert!(disabled_chip.disabled());
        assert!(!disabled_chip.hovered());
        assert!(!disabled_chip.focused());
        // Replacing DOWN drops the axis without resurrecting suppressed bits.
        let group_disabled = PseudoStateRead::from_bits(pseudo::DISABLED | pseudo::HOVER);
        let re_enabled = group_disabled.with_disabled(false);
        assert!(!re_enabled.disabled());
        assert!(
            !re_enabled.hovered(),
            "the suppressed hover stays suppressed"
        );
    }

    #[test]
    fn the_splicing_doors_keep_disabled_dominant() {
        let host = PseudoStateRead::from_bits(pseudo::PRESSED);
        let over = host.with_pointer(true, true, false);
        assert!(
            over.hovered() && over.active() && !over.pressed(),
            "the item's pointer, not the host's press"
        );
        let disabled = PseudoStateRead::from_bits(pseudo::DISABLED);
        let spliced =
            disabled
                .with_pointer(true, true, true)
                .with_focus_from(PseudoStateRead::from_bits(
                    pseudo::FOCUS | pseudo::FOCUS_POINTER,
                ));
        assert!(
            !spliced.hovered() && !spliced.active() && !spliced.pressed(),
            "DISABLED dominates the pointer"
        );
        assert!(
            !spliced.focused() && !spliced.pointer_focus(),
            "and the borrowed focus"
        );
        let focused = PseudoStateRead::default().with_focus_from(PseudoStateRead::from_bits(
            pseudo::FOCUS | pseudo::FOCUS_POINTER,
        ));
        assert!(
            focused.focused() && focused.pointer_focus() && !focused.focus_ring(),
            "a click-focused part rings nothing"
        );
    }

    #[test]
    fn default_focus_ring_is_the_stock_outline_and_keyboard_only() {
        let stock =
            openapp_style::defaults::focus_outline(&Theme::light()).resolve(&Theme::light());
        let keyboard = PseudoStateRead::from_bits(pseudo::FOCUS);
        let pointer = PseudoStateRead::from_bits(pseudo::FOCUS | pseudo::FOCUS_POINTER);
        assert_eq!(
            default_focus_ring(keyboard, &Theme::light()),
            (stock, stock.reach())
        );
        let (ring, armed) = default_focus_ring(pointer, &Theme::light());
        assert_eq!(
            ring,
            openapp_style::ResolvedOutline::NONE,
            "a click-focused control shows no ring"
        );
        assert_eq!(armed, stock.reach(), "armed either way");
        let (unfocused, _) = default_focus_ring(PseudoStateRead::default(), &Theme::light());
        assert_eq!(unfocused, openapp_style::ResolvedOutline::NONE);
    }
}

/// Both materials of a checkbox/switch, resolved under the same transient state.
pub(crate) struct TwoStateStyle {
    pub(crate) computed: openapp_style::ComputedStyle,
    pub(crate) lit: openapp_style::ComputedStyle,
    pub(crate) resting_pack: openapp_style::StyleSlots,
}

pub(crate) fn resolve_two_state_style(
    parent: &openapp_style::ComputedStyle,
    theme: &Theme,
    slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
    prefs: openapp_style::AccessibilityPreferences,
    state: PseudoStateRead,
) -> TwoStateStyle {
    let resting_pack = control_state_fallback(theme, TwoStateReading::Resting);
    let lit_pack = control_state_fallback(theme, TwoStateReading::Lit);
    // The two readings exist even for a disabled control; the resolver and
    // runtime own disabled styling/opacity, not the selected-value producer.
    let states = state.states();
    TwoStateStyle {
        computed: openapp_style::resolve_style_slots(
            parent,
            slots,
            &resting_pack,
            prefs,
            states.with_selected(false),
        ),
        lit: openapp_style::resolve_style_slots(
            parent,
            slots,
            &lit_pack,
            prefs,
            states.with_selected(true),
        ),
        resting_pack,
    }
}

#[cfg(test)]
mod two_state_tests {
    use super::*;
    #[test]
    fn selected_material_and_disabled_precedence_share_one_resolution() {
        openapp_test_worker::on_main(|| {
            let theme = Theme::light();
            let parent = openapp_style::ComputedStyle::from_theme(&theme);
            let red = Color::rgb(200, 10, 20);
            let gray = Color::rgb(80, 80, 80);
            let slots = openapp_style::StyleSlots::default()
                .with_selected(
                    openapp_style::StyleProps::default()
                        .with_background(openapp_style::Background::from(red)),
                )
                .with_disabled(
                    openapp_style::StyleProps::default()
                        .with_background(openapp_style::Background::from(gray)),
                );
            let solid = |paint: openapp_paint::Paint| {
                paint.solid_color().expect("expected solid control surface")
            };
            let prefs = openapp_style::AccessibilityPreferences::default();
            let style = resolve_two_state_style(
                &parent,
                &theme,
                &slots,
                prefs,
                PseudoStateRead::from_bits(0),
            );
            assert_eq!(solid(style.lit.fill(&theme)), red);
            assert_ne!(
                solid(style.computed.fill(&theme)),
                solid(style.lit.fill(&theme))
            );
            let style = resolve_two_state_style(
                &parent,
                &theme,
                &slots,
                prefs,
                PseudoStateRead::from_bits(
                    openapp_widget::pseudo::DISABLED | openapp_widget::pseudo::HOVER,
                ),
            );
            assert_eq!(solid(style.lit.fill(&theme)), gray);
            assert_eq!(solid(style.computed.fill(&theme)), gray);
        });
    }
}
