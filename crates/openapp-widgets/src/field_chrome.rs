//! **THE field-family box chrome**.
//!
//! Every control of the field family whose primary surface is a box styles
//! that box through its own [`StyleSlots`] over ONE stock pack, resolved by
//! the one resolver and painted by the one resolved-surface sequence:
//!
//! * the popup triggers — `Combobox` (and `FontPicker` through it),
//!   `Dropdown`, `DatePicker`, `TimePicker`, `ColorWell` — over
//!   [`openapp_style::defaults::trigger_slots`]. Before this module each
//!   hand-rolled its trigger and they disagreed (hover wash on two of five, a
//!   square border under a rounded fill on two of five);
//! * `NumberField`'s field box over [`openapp_style::defaults::text_field_slots`]
//!   (the text family: no pointer rungs).
//!
//! This module holds the steps they share so none re-derives one: resolving
//! (`resolve`), painting the box and its ring (`paint`), the box's layout bands
//! (`box_insets`), the clip its content paints under (`content_clip` /
//! `geometry_clip`), and the damage reach (`overflow` / `ink_overflow`). What
//! a control draws INSIDE the box — a label, a swatch, segments, steppers —
//! stays its own.

#![forbid(unsafe_code)]

use openapp_geo::space::{Committed, Rect as SpaceRect};
use openapp_geo::{BoxInsets, Insets};
type Rect = SpaceRect<Committed>;
use openapp_style::{
    AccessibilityPreferences, ComputedStyle, PseudoStates, SpacingScale, Style, StyleProps,
    StyleSlots,
};
use openapp_widget::{union_overflow, PaintCtx, SurfacePaintState};

/// A stock box pack: [`openapp_style::defaults::trigger_slots`] or
/// [`openapp_style::defaults::text_field_slots`].
pub(crate) type Pack = fn(&openapp_style::Theme) -> StyleSlots;

/// The box's resolved style for `states` over `pack`, and the pack instance it
/// resolved over (`paint` needs it for the armed ring reach).
pub(crate) fn resolve(
    ctx: &PaintCtx<'_>,
    slots: &StyleSlots<StyleProps>,
    pack: Pack,
    states: PseudoStates,
) -> (ComputedStyle, StyleSlots) {
    let fallback = pack(ctx.app_theme());
    let computed = openapp_style::resolve_style_slots(
        &ctx.theme,
        slots,
        &fallback,
        AccessibilityPreferences::default(),
        states,
    );
    (computed, fallback)
}

/// Paint the box on `rect` — shadow, fill, the state wash, the border
/// band (following the fill's radius) — then its focus ring, retaining the
/// shadow and ring reach in `effects` for the damage of the next frame.
pub(crate) fn paint(
    ctx: &mut PaintCtx<'_>,
    effects: &SurfacePaintState,
    rect: Rect,
    slots: &StyleSlots<StyleProps>,
    computed: &ComputedStyle,
    fallback: &StyleSlots,
) {
    let radius = computed.corner_radius;
    effects.paint_styled_surface(
        ctx,
        rect,
        radius,
        &openapp_widget::ResolvedSurface::of(computed, ctx.app_theme()),
    );
    let armed = openapp_style::armed_outline_reach(slots, fallback);
    effects.paint_outline(ctx, rect, radius, computed.outline(ctx.app_theme()), armed);
}

/// [`paint`] for a box whose FILL is content, not style (ColorWell's swatch:
/// the bound colour): the resolved shadow, the given `fill`, the resolved
/// state wash over it, the resolved border band, then the ring.
pub(crate) fn paint_with_fill(
    ctx: &mut PaintCtx<'_>,
    effects: &SurfacePaintState,
    rect: Rect,
    slots: &StyleSlots<StyleProps>,
    computed: &ComputedStyle,
    fallback: &StyleSlots,
    fill: openapp_paint::Paint,
) {
    let radius = computed.corner_radius;
    let mut surface = openapp_widget::ResolvedSurface::of(computed, ctx.app_theme());
    surface.fill = fill;
    effects.paint_styled_surface(ctx, rect, radius, &surface);
    let armed = openapp_style::armed_outline_reach(slots, fallback);
    effects.paint_outline(ctx, rect, radius, computed.outline(ctx.app_theme()), armed);
}

/// Only the focus ring of the box on `rect` — for a presentation that paints
/// no box (ColorWell's flat glyph / icon triggers).
pub(crate) fn paint_ring(
    ctx: &mut PaintCtx<'_>,
    effects: &SurfacePaintState,
    rect: Rect,
    slots: &StyleSlots<StyleProps>,
    computed: &ComputedStyle,
    fallback: &StyleSlots,
) {
    let armed = openapp_style::armed_outline_reach(slots, fallback);
    effects.paint_outline(
        ctx,
        rect,
        computed.corner_radius,
        computed.outline(ctx.app_theme()),
        armed,
    );
}

/// **The one closed-field row**:
/// [`openapp_style::stock_literals::CLOSED_FIELD_ROW`] at Body, grown by
/// a taller text line — the text's line box plus the stock row's room around
/// the Body LINE BOX (`row(Body) − line(Body)`, under R15's normalised box),
/// never under the stock row. Every closed field computes its row HERE; a
/// field's own stock insets only distribute inside it ([`row_room`]).
pub(crate) fn row_height(text_height: f32) -> f32 {
    let stock_row = openapp_style::stock_literals::CLOSED_FIELD_ROW;
    let body_line_box = crate::typography::line_box_at(openapp_style::DEFAULT_FONT_SIZE_BODY, None);
    (text_height + (stock_row - body_line_box)).max(stock_row)
}

/// **A trigger's row**: the one closed-field row
/// ([`row_height`]) around the trigger LABEL's line box — its declared
/// typography over the node's `cascade`, resolved as the paint body resolves
/// it (`pseudo_state_paint::resolve_declared`), under the one line-height rule.
/// Dropdown, Combobox and MenuButton stamp it at layout; paint, hit-test and
/// the popup anchor read the stamp.
pub(crate) fn trigger_row(cascade: &ComputedStyle, slots: &StyleSlots<StyleProps>) -> f32 {
    let label = crate::pseudo_state_paint::resolve_declared_for_layout(cascade, slots);
    row_height(crate::typography::line_box(
        &label,
        openapp_style::defaults::LineBoxRole::Text,
        label.font_size,
    ))
}

/// **The row's room around a line**: how a closed field of
/// `line_box` text DISTRIBUTES its [`row_height`] — what the row holds beyond
/// the line and the field's STOCK content insets (`stock_insets_vertical`, top
/// + bottom — see [`stock_padding_vertical`]); the room sits evenly above and
/// below the line. At the stock insets the field IS the row; a declared
/// padding then adds exactly itself (the content-insets contract), never
/// swallowed by the row. Non-negative by construction: the row holds at least
/// the Body room (`row(Body) − line(Body)`) beyond any line, and the stock
/// insets fit inside it.
pub(crate) fn row_room(line_box: f32, stock_insets_vertical: f32) -> f32 {
    let room = row_height(line_box) - (line_box + stock_insets_vertical);
    debug_assert!(
        room >= 0.0,
        "the stock insets ({stock_insets_vertical}) overfill the closed-field row"
    );
    room
}

/// The stock field padding's vertical sum ([`openapp_style::defaults::field_padding`])
/// over the ROOT spacing ramp — the reference [`row_room`] measures the row
/// against, so the room is a function of the line alone (a themed ramp then
/// grows a field by exactly its padding delta, as a declared padding does).
pub(crate) fn stock_padding_vertical() -> f32 {
    let stock = openapp_style::defaults::field_padding(&ComputedStyle::root_default().spacing);
    stock.top + stock.bottom
}

/// The box's layout bands: the resolved border width and the declared padding
/// (stock: none — a control insets its content with its own stock inset
/// inside these bands). Both packs carry the same
/// [`openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH`] band. A layout read: a
/// declared border or padding re-measures, a colour never does.
pub(crate) fn box_insets(slots: &StyleSlots<StyleProps>, spacing: &SpacingScale) -> BoxInsets {
    let stock = StyleSlots::<Style>::default().with_base_fallback(&Style::default().with_border(
        openapp_style::Border::new(
            openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH,
            openapp_style::BorderStyle::Solid,
            openapp_paint::Color::default(),
        ),
    ));
    let resolved = openapp_style::resolve_style_slots_for_layout(
        &crate::typography::padding_cascade(spacing),
        slots,
        &stock,
        AccessibilityPreferences::default(),
        PseudoStates::default(),
    );
    BoxInsets::new(resolved.declared_border().insets(), resolved.padding)
}

/// The rounded inner border edge the box's content paints and clips under.
pub(crate) fn content_clip(rect: Rect, computed: &ComputedStyle) -> openapp_widget::ChildClip {
    openapp_widget::inner_border_clip(rect, computed.corner_radius, computed.declared_border())
}

/// The damage reach outside the bounds: every DECLARED shadow, dormant
/// states included (conservative, theme-free), the shadows prepared /
/// painted, the armed + last ring, and one antialiasing margin — the reach
/// `SurfaceChrome::overflow` reported for the retired frame parts.
pub(crate) fn overflow(effects: &SurfacePaintState, slots: &StyleSlots<StyleProps>) -> Insets {
    let mut reach = union_overflow(
        effects.shadow_reach(&openapp_style::ShadowStyle::default()),
        effects.outline_reach(),
    );
    for shadow in slots.declared_shadows() {
        reach = union_overflow(reach, effects.shadow_reach(&shadow));
    }
    union_overflow(reach, Insets::uniform(2.0))
}

/// The ink outside the bounds right now: the painted shadow and ring, plus the
/// same antialiasing margin (`⊆` [`overflow`]).
/// Record the ARMED ring reach [`paint`] hands `paint_outline` (the
/// same `slots` over the same `pack`), under the frame's `theme`, at geometry
/// preparation — before popups anchor and before the frame's paint.
pub(crate) fn prepare_ring(
    effects: &SurfacePaintState,
    slots: &StyleSlots<StyleProps>,
    pack: Pack,
    theme: &openapp_style::Theme,
) {
    effects.prepare_outline(openapp_style::armed_outline_reach(slots, &pack(theme)));
}

/// The anchor twin of [`overflow`] (`Widget::anchor_reach`): the ring
/// the box is ARMED with under this frame's theme instead of the damage union.
pub(crate) fn anchor_reach(effects: &SurfacePaintState, slots: &StyleSlots<StyleProps>) -> Insets {
    let mut reach = union_overflow(
        effects.shadow_reach(&openapp_style::ShadowStyle::default()),
        effects.armed_reach(),
    );
    for shadow in slots.declared_shadows() {
        reach = union_overflow(reach, effects.shadow_reach(&shadow));
    }
    union_overflow(reach, Insets::uniform(2.0))
}

pub(crate) fn ink_overflow(effects: &SurfacePaintState) -> Insets {
    openapp_widget::union_overflow(effects.ink_reach(), Insets::uniform(2.0))
}
