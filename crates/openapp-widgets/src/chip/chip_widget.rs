//! [`Chip`] — a stateless label token that can be clickable, removable or both.
//!
//! `Chip` owns no state: an app (or a [`super::ChipGroup`]) reacts to its
//! [`Chip::clicked`] and [`Chip::removed`] events, and an optional selected
//! bit lives in the app's own signal ([`Chip::value`]).
//!
//! ## Theme
//!
//! `paint()` reads the resolved ink (`ComputedStyle::ink`) for the label
//! text and takes its fill from the resolved slot — the per-variant look
//! (Filled / Outlined / Soft) is `defaults::chip_slots`. The dismiss `×`
//! glyph color matches the label color.

use openapp_signals::SignalBinding;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_geo::{Alignment, Insets, Size, WidgetId};
use openapp_paint::{Paint, Paragraph, ParagraphPlacement as _, TextBox};
use openapp_platform::{Key, MouseButton};
use openapp_signals::Event;
use openapp_style::{
    defaults, resolve_style_slots, AccessibilityPreferences, ControlSize, PseudoStates, StyleProps,
    StyleSlots, StyleTarget, Styleable,
};
use openapp_widget::{EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, UiEvent, Widget};

/// The dismiss glyph: the one place to swap it.
const REMOVE_GLYPH: openapp_icons::OpenIcon = openapp_icons::OpenIcon::CloseX;

/// Visual variant of a [`Chip`]. `#[non_exhaustive]` per the
/// workspace's enum-stability convention.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChipVariant {
    /// Solid fill — high visual weight.
    #[default]
    Filled,
    /// Outlined — transparent fill, border.
    Outlined,
    /// Soft — subtle muted fill.
    Soft,
}

impl ChipVariant {
    /// The style-local kind this variant's stock pack is keyed by.
    fn kind(self) -> defaults::ChipVariantKind {
        match self {
            ChipVariant::Filled => defaults::ChipVariantKind::Filled,
            ChipVariant::Outlined => defaults::ChipVariantKind::Outlined,
            ChipVariant::Soft => defaults::ChipVariantKind::Soft,
        }
    }
}

/// A chip's base height (at the stock type scale) for one size step.
fn chip_height(size: ControlSize) -> f32 {
    size.select(24.0, 28.0, 32.0)
}

/// B#27: cloneable declaration handles for wrap measurement. The actual Chip
/// stays exclusively in ItemRows; no builder, paint or input path is copied.
#[derive(Clone)]
pub(crate) struct ChipMeasurement {
    label: MaybeSignal<String>,
    declared: Option<StyleProps>,
    has_icon: bool,
    removable: bool,
    size: f32,
    sizing: openapp_widget::LayoutStyle,
}
impl ChipMeasurement {
    fn insets(&self, spacing: &openapp_style::SpacingScale) -> openapp_geo::ContentInsets {
        openapp_geo::ContentInsets::new(
            self.declared
                .as_ref()
                .and_then(|p| p.padding.as_ref())
                .map_or_else(
                    || defaults::chip_padding(spacing),
                    |value| value.get().resolve(spacing),
                ),
        )
    }
    fn width(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        // Shared declaration handles make the wrap estimate and the actual
        // chip use the same typography/padding formula.
        let theme = &match self.declared.as_ref() {
            // A measure: the layout-affecting declarations subscribe, the
            // paint-only ones are peeked (a label ink never re-measures).
            Some(declared) => declared.overlay_inherited(theme, true),
            None => theme.clone(),
        };
        let font_size = crate::typography::font_size(theme, theme.type_scale.body, None);
        let label = self.label.get();
        // Estimate per-char width = 0.6 * font_size; works for
        // typical proportional fonts. The cost of a real shaped
        // measurement per chip is overkill for the wrap pass.
        let label_w = (label.chars().count() as f32 * font_size * 0.6)
            .max(crate::typography::label_size(theme, &label, font_size).width);
        let dismiss_w = if self.removable { 16.0 } else { 0.0 };
        // Phase 6.2 icon-sweep (card p62-08) — reserve the leading icon box +
        // gap when an icon is present (mirror of `Button::layout`'s reservation)
        // so the wrap pass allocates slack for `icon + gap + label` and the
        // glyph does not eat label width. `None` ⇒ no contribution
        // (byte-identical pre-icon-sweep width).
        let icon_w = if self.has_icon {
            crate::button::button_icon_box(font_size) + crate::button::icon_label_gap(theme)
        } else {
            0.0
        };
        self.insets(&theme.spacing)
            .expand(Size {
                width: label_w + dismiss_w + icon_w,
                height: 0.0,
            })
            .width
    }
    fn height(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        let theme = self
            .declared
            .as_ref()
            .map_or_else(|| theme.clone(), |p| p.overlay_inherited(theme, true));
        let font = crate::typography::font_size(&theme, theme.type_scale.body, None);
        self.size
            + (crate::field_chrome::row_height(crate::typography::line_box_at(font, None))
                - openapp_style::stock_literals::CLOSED_FIELD_ROW)
    }
    pub(crate) fn size(&self, theme: &openapp_style::ComputedStyle, available: Size) -> Size {
        // Preferred pixel/percent dimensions and clamps are declarations, so
        // the parent does not silently discard a configured chip's allocation.
        // A percentage of an indefinite extent is `None` (`Dimension::resolve`).
        let resolve = |value: Option<openapp_style::Dimension>, extent: f32| {
            value
                .and_then(|d| d.resolve(extent))
                .map(openapp_geo::finitize_length)
        };
        let clamp = |natural: f32, preferred, min, max, extent| {
            let value = resolve(preferred, extent).unwrap_or(natural);
            value
                .min(resolve(max, extent).unwrap_or(f32::INFINITY))
                .max(resolve(min, extent).unwrap_or(0.0))
        };
        Size {
            width: clamp(
                self.width(theme),
                self.sizing.width,
                self.sizing.min_width,
                self.sizing.max_width,
                available.width,
            ),
            height: clamp(
                self.height(theme),
                self.sizing.height,
                self.sizing.min_height,
                self.sizing.max_height,
                available.height,
            ),
        }
    }
}

/// Removable label-token widget.
///
/// `Chip` is STATELESS — it carries no signal of its own; the parent
/// (typically [`super::ChipGroup`]) owns the backing
/// `Signal<Vec<T>>` and reacts to the [`Chip::removed`] /
/// [`Chip::clicked`] callbacks. Three visual variants ship per
/// [`ChipVariant`]: `Filled` (high visual weight), `Outlined`
/// (transparent fill + border), `Soft` (subtle muted fill).
///
/// # Examples
///
/// ```ignore
/// use openapp::{chip, ChipVariant};
///
/// let urgent = chip("urgent")
///     .removable(true)
///     .variant(ChipVariant::Soft);
/// let _sub = urgent.removed().subscribe(|_| { /* parent vector mutation */ });
/// ```
pub struct Chip {
    identity: openapp_widget::IdPublication,
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// focus-outline — the retained outline reach (armed + last painted
    /// ring) `paint_overflow` reads, so partial repaint draws AND erases it.
    effects: openapp_widget::SurfacePaintState,
    /// Reactive label text.
    label: MaybeSignal<String>,
    /// Visual variant — which stock pack (`defaults::chip_slots`) the chip
    /// composes its own slots over.
    variant: ChipVariant,
    /// **The ONE style storage**: the declared BASE
    /// — `.background` (fill), `.color` (label ink), `.border`, `.padding`,
    /// `.corner_radius`, typography — and the per-state overlays (hover /
    /// focus / active / SELECTED / disabled) over the stock
    /// `defaults::chip_slots` pack.
    slots: StyleSlots<StyleProps>,
    /// The size step ([`Self::size`]); `Medium` by default.
    size: ControlSize,
    /// Whether the dismiss `×` is rendered + hit-tested.
    removable: bool,
    /// The dismiss disc part ([`Self::dismiss_style`]).
    dismiss_style: openapp_widget::SurfaceStyle,
    /// The app's two-way selected bit ([`Self::value`]); unbound, the chip
    /// is never selected and an activation flips nothing.
    selected: ChipValue,
    /// Disable state — blocks `clicked` and `removed`.
    is_disabled: MaybeSignal<bool>,
    /// **ONE-SHOT: the dismiss affordance was activated** (the `×` click, or
    /// Delete/Backspace / the primary key on a removable chip): an
    /// `Event<()>` minted lazily by [`Self::removed`].
    removed: crate::lazy_event::LazyEvent<()>,
    /// **ONE-SHOT: the chip body was activated** (click / Space / Enter):
    /// an `Event<()>` minted lazily by [`Self::clicked`];
    /// arming it is what makes a non-removable chip focusable.
    clicked: crate::lazy_event::LazyEvent<()>,
    /// Read-only access to the runtime-owned committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,
    prepared_dismiss: Rc<openapp_widget::PreparedGeometry<Rect<Local>>>,
    /// Whether the press in progress began on the `×`; `None` when no press is.
    pressed_dismiss: std::cell::Cell<Option<bool>>,
    /// Optional LEADING glyph painted to
    /// the LEFT of the label (the label shifts right by `icon_box + gap`),
    /// mirroring [`crate::Button`]'s leading icon arm. Default `None` ⇒
    /// label-only (the paint arm + the
    /// `intrinsic_width` reservation are fully short-circuited when `None`). Set
    /// via [`Self::icon`]. Holds the [`openapp_paint::Icon`] resource by value
    /// (Debug-not-Clone — it owns its `usvg::Tree` + per-`(size, scale_factor,
    /// tint)` raster cache), read through its `&self` rasterize entry in
    /// `paint_body`.
    icon: Option<openapp_paint::Icon>,
}

/// Free-function constructor for a [`Chip`] — equivalent to
/// [`Chip::new`].
///
/// The short free-function name is the canonical user-facing
/// constructor; the `Chip::new` shape is preserved for API parity
/// with the rest of `openapp-widgets`.
///
/// # Examples
///
/// ```ignore
/// use openapp::chip;
///
/// let _ = chip("work").removable(true);
/// ```
pub fn chip(label: impl Into<MaybeSignal<String>>) -> Chip {
    Chip::new(label)
}

impl Chip {
    /// Whether the committed-space point `pos` is on the `×`.
    fn on_dismiss(&self, pos: Point<openapp_geo::space::Committed>) -> bool {
        if !self.removable {
            return false;
        }
        let region = self
            .geometry_bounds
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let dismiss = self
            .geometry_bounds
            .to_committed_visual_rect(self.geometry_bounds.visual(region, self.dismiss_geometry()));
        pos.x >= dismiss.origin.x
            && pos.x <= dismiss.origin.x + dismiss.size.width
            && pos.y >= dismiss.origin.y
            && pos.y <= dismiss.origin.y + dismiss.size.height
    }

    fn dismiss_geometry(&self) -> Rect<Local> {
        self.prepared_dismiss
            .get()
            .expect("Chip geometry must be bound or explicitly prepared before use")
    }

    /// The chip's content inset: `.padding` if set, else the stock pack over
    /// the cascade's spacing ramp.
    fn insets(&self, spacing: &openapp_style::SpacingScale) -> openapp_geo::ContentInsets {
        openapp_geo::ContentInsets::new(
            self.style_properties()
                .and_then(|declared| declared.padding.as_ref())
                .map_or_else(
                    || openapp_style::defaults::chip_padding(spacing),
                    |value| value.get().resolve(spacing),
                ),
        )
    }

    pub(crate) fn dismiss_rect_in(&self, bounds: Rect<Local>) -> Rect<Local> {
        Self::dismiss_rect(bounds, self.removable)
    }

    fn dismiss_rect(bounds: Rect<Local>, removable: bool) -> Rect<Local> {
        if !removable {
            return empty_rect();
        }
        let band = openapp_geo::ContentInsets::new(openapp_geo::Insets {
            right: 8.0,
            ..openapp_geo::Insets::ZERO
        })
        .content_rect(bounds);
        let mut dismiss = band.split_edge(openapp_geo::RectEdge::Right, 14.0, 0.0).0;
        let height = dismiss.size.height.min(14.0);
        dismiss.origin.y += (dismiss.size.height - height) * 0.5;
        dismiss.size.height = height;
        dismiss
    }

    /// Construct a new Chip with the given label.
    pub fn new(label: impl Into<MaybeSignal<String>>) -> Self {
        Self {
            identity: openapp_widget::IdPublication::new(),
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            effects: openapp_widget::SurfacePaintState::default(),
            label: label.into(),
            variant: ChipVariant::default(),
            slots: StyleSlots::default(),
            size: ControlSize::Medium,
            removable: false,
            dismiss_style: openapp_widget::SurfaceStyle::new(),
            selected: ChipValue(None),
            is_disabled: MaybeSignal::value(false),
            removed: crate::lazy_event::LazyEvent::new(),
            clicked: crate::lazy_event::LazyEvent::new(),
            geometry_bounds: Default::default(),
            prepared_dismiss: Rc::new(openapp_widget::PreparedGeometry::default()),
            pressed_dismiss: std::cell::Cell::new(None),
            // Phase 6.2 icon-sweep (card p62-08) — no leading glyph by default;
            // `None` short-circuits the paint arm + intrinsic_width reservation
            // so a label-only Chip is byte-identical to pre-icon-sweep.
            icon: None,
        }
    }

    pub(crate) fn focus_target(
        &self,
    ) -> (
        openapp_signals::ReadSignal<Option<openapp_geo::WidgetId>>,
        MaybeSignal<bool>,
    ) {
        let disabled = self.is_disabled.clone();
        let operable = self.is_operable();
        (
            self.identity.read_only(),
            MaybeSignal::computed(move || operable && !disabled.get()),
        )
    }

    /// Set a LEADING glyph painted to
    /// the LEFT of the label (the label shifts right by `icon_box + gap`),
    /// mirroring [`crate::Button::icon`]. Takes the [`openapp_paint::Icon`]
    /// resource by value (it is Debug-not-Clone — it owns its `usvg::Tree` +
    /// raster cache). Pre-tint the glyph via the resource's own `.tint(Color)`
    /// before passing it for a themed monochrome icon.
    pub fn icon(mut self, icon: impl Into<openapp_paint::Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Set the visual variant.
    pub fn variant(mut self, variant: ChipVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Set the chip's size step: its height is 24, 28 (the default,
    /// `Medium`) or 32 logical px at the stock type scale, growing with the
    /// label face. The shared [`ControlSize`] every sized control takes; a
    /// free height is the [`Sizable`](openapp_widget::Sizable) builders' job.
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }

    /// Show the dismiss `×` button.
    pub fn removable(mut self, removable: bool) -> Self {
        self.removable = removable;
        self
    }

    /// Style the DISMISS DISC — the resting tint behind a removable chip's `×`
    /// through the shared surface kind. Stock look:
    /// `defaults::chip_dismiss_fill` of the chip's ground (that ground's own
    /// ink at `openapp_style::stock_literals::CHIP_DISMISS_FILL_ALPHA`), a circle, no border, no
    /// shadow. Unset fields keep the stock values; every field is reactive.
    /// A [`FillStyle`](openapp_widget::FillStyle): the disc is the dismiss
    /// target, so the kind has no padding.
    pub fn dismiss_style(mut self, style: openapp_widget::FillStyle) -> Self {
        self.dismiss_style = style.into();
        self
    }

    /// The ground the chip paints on for its CURRENT look — the `primary`
    /// selection identity when it is on, the variant's own fill otherwise.
    fn ground(&self, selected: bool) -> openapp_style::GroundRole {
        if selected {
            openapp_style::GroundRole::Primary
        } else {
            defaults::chip_ground(self.variant.kind())
        }
    }

    /// Bind the chip's selected bit to the app's `Signal<bool>` — TWO-WAY:
    /// the chip paints it, and every activation (a primary
    /// click on the body, Space / Enter, an AX Click) flips it, with or
    /// without a [`Self::clicked`] subscriber. A bound chip is focusable.
    //
    // OWNER RULING #6 (A3-09): the single-payload binder is `value` across
    // every control, and it is two-way like every other control's.
    pub fn value(mut self, value: impl Into<SignalBinding<bool>>) -> Self {
        let value: SignalBinding<bool> = value.into();
        self.selected = ChipValue(Some(value));
        self
    }

    /// The bound selected bit, read-only (`None` when unbound).
    /// Test observer: the app holds the signal it passed in;
    /// gated like `NumberField::value_signal`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_signal(&self) -> Option<openapp_signals::ReadSignal<bool>> {
        self.selected.0.as_ref().map(SignalBinding::read_only)
    }

    /// Disable the chip.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// **ONE-SHOT event: the dismiss affordance was activated** — the `×`
    /// click, Delete/Backspace on the focused chip, or Space/Enter on a
    /// removable chip that has no click listener. An
    /// [`Event<()>`] the consumer hears with [`listen`](Event::listen)
    /// (delivered in the flush's effect phase, for as long as the scope that
    /// listened lives). The chip removes nothing itself — the listener
    /// mutates the model.
    pub fn removed(&self) -> Event<()> {
        self.removed.get()
    }

    /// **ONE-SHOT event: the chip body was activated** — a left release
    /// inside the body, or Space/Enter on the focused chip. An
    /// [`Event<()>`]; minting it (calling this) makes the chip focusable
    /// and lets it claim body clicks, exactly as installing a handler did.
    pub fn clicked(&self) -> Event<()> {
        self.clicked.get()
    }

    /// Whether the chip has an action: a minted [`Self::clicked`] or a
    /// dismiss (`removable`). The ONE predicate behind both the Tab stop
    /// (`is_focusable`) and the default AX role (`Button` vs `Generic`), so
    /// the two cannot disagree.
    fn is_operable(&self) -> bool {
        self.activates() || self.removable
    }

    /// Whether a body activation does anything: a minted [`Self::clicked`]
    /// or a bound [`Self::value`].
    fn activates(&self) -> bool {
        self.clicked.is_armed() || self.selected.0.is_some()
    }

    /// One body activation (pointer, Space / Enter, AX Click): flip the
    /// bound value, then fire [`Self::clicked`] if it is minted.
    fn activate(&self) {
        if let Some(value) = &self.selected.0 {
            value.set_if_changed(!value.peek());
        }
        if self.clicked.is_armed() {
            self.clicked.fire(());
        }
    }

    /// Returns the chip's current intrinsic width per its label +
    /// padding + optional dismiss button. Pure function — consumed
    /// by `ChipGroup`'s wrap-layout pass.
    pub(crate) fn intrinsic_width(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        self.measurement().width(theme)
    }
    pub(crate) fn intrinsic_height(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        self.measurement().height(theme)
    }
    pub(crate) fn measurement(&self) -> ChipMeasurement {
        ChipMeasurement {
            label: self.label.clone(),
            declared: self.style_properties().cloned(),
            has_icon: self.icon.is_some(),
            removable: self.removable,
            size: chip_height(self.size),
            sizing: self.sizing,
        }
    }

    /// The chip's stock pack for its CURRENT look. The pointer layer lands on
    /// whichever fill the chip is wearing — the `primary` selection identity
    /// when it is on, the variant's own fill otherwise — and the pack cannot
    /// know which of its rungs is live, so the chip names the ground.
    fn pack(&self, theme: &openapp_style::Theme, selected: bool) -> StyleSlots {
        defaults::chip_slots(theme, self.variant.kind(), self.ground(selected))
    }

    /// The ordinary Chip node's paint body. One resolved state drives its look;
    /// the runtime owns dimming. B#27 retires the second inline paint_at door.
    fn paint_body(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect<Committed>,
        dismiss: Rect<Committed>,
        psr: crate::pseudo_state_paint::PseudoStateRead,
        geometry: &openapp_widget::GeometryBounds,
        is_reactive: bool,
    ) {
        // Inline chips borrow the group's owner; standalone chips use their
        // own bound owner or explicit transient frame. Reflect allocation
        // slots only: paragraph glyphs and icon bytes remain unchanged.
        let visual_slot = |ctx: &PaintCtx<'_>, slot: Rect<Committed>| {
            if !crate::prepared_paint::direction(ctx, geometry, is_reactive).is_rtl() {
                return slot; // retain LTR arithmetic exactly
            }
            let region = crate::prepared_paint::to_local_rect(ctx, geometry, is_reactive, bounds);
            let logical = crate::prepared_paint::to_local_rect(ctx, geometry, is_reactive, slot);
            let visual = crate::prepared_paint::visual(ctx, geometry, is_reactive, region, logical);
            crate::prepared_paint::visual_rect(ctx, geometry, is_reactive, visual)
        };
        // SUBSCRIBING read: a selection flip repaints the chip.
        let selected = self.selected.get();
        // The chip's own inherited declarations over the cascade — an in-group
        // chip is painted INLINE (no arena node), so nothing applied them.
        let prefs = AccessibilityPreferences::signal().get();
        // CARD B5 / badge-chip-styled — the ONE shared resolution: the token
        // default pack for this variant (`defaults::chip_slots`, roles only),
        // the chip's `Styled` properties folded into its base, then its own
        // `Styleable` state slots on top. The stock hover / active slots carry
        // a translucent LAYER that composes over whatever is beneath, so a
        // chip's own `.selected_style(..)` keeps answering the pointer.
        // No wash is computed here any more (card `w3-13`). The pack's pointer
        // rungs carry the layer and the ONE resolver composes it over whatever
        // the `selected` rung resolved beneath — which is the same colour this
        // body used to work out by hand, now available to a caller's own
        // `.selected_style(..)` as well.
        // The pointer layer lands on whichever fill this chip is WEARING: the
        // `primary` selection identity when it is on, the variant's own fill
        // otherwise. The pack cannot know which of its rungs is live, so the
        // widget — which does — names the ground (card `w3-13`).
        let fallback = self.pack(ctx.app_theme(), selected);
        // The ONE resolver reads the chip's own declaration — including its
        // inherited half — over the variant's pack, so nothing has to be
        // folded in beforehand (card `style-one-storage`).
        let computed = resolve_style_slots(
            &ctx.theme,
            &self.slots,
            &fallback,
            prefs,
            view_states(psr, selected),
        );
        // P6.2 chip_widget-1 (guess→fact): the `:disabled` dim must reach the
        // LEADING icon glyph, not just the label — a pre-rasterized resource
        // blit cannot be recoloured per paint. So the dim is ONE layer around
        // the WHOLE chip (background + label + icon + dismiss): the runtime's
        // state layer for every actual Chip node, including mounted group chips.
        {
            // A pill unless `.corner_radius` says otherwise (a state slot does
            // not restyle the silhouette's shape).
            let radius = self
                .style_properties()
                .and_then(|declared| declared.corner_radius.as_ref())
                .map_or(bounds.size.height * 0.5, |radius| {
                    radius.get().resolve(&ctx.theme.radius)
                });
            // THE resolved-surface sequence for the pill's fill (card `w3-13`).
            // The BORDER is left below rather than folded in: this body paints
            // its focus ring BETWEEN the fill and the border, and a declared
            // ring with a negative offset rides INSIDE the box
            // (`Outline::ring_rect`), so transposing the two is not provably
            // pixel-identical. A routing commit carries no maybe.
            openapp_widget::paint_resolved_surface(
                ctx,
                bounds,
                radius,
                &openapp_widget::ResolvedSurface::of(&computed, ctx.app_theme()).without_border(),
            );
            // focus-outline — the stock keyboard focus ring around the pill,
            // through the one painter (concentric: the pill stays a pill).
            let armed = openapp_style::armed_outline_reach(&self.slots, &fallback);
            self.effects.paint_outline(
                ctx,
                bounds,
                radius,
                computed.outline(ctx.app_theme()),
                armed,
            );
            let stroke = computed.border(ctx.app_theme());
            if stroke.is_visible() {
                openapp_paint::paint_box_border(
                    ctx.painter,
                    bounds,
                    radius,
                    &Paint::Solid(stroke.color),
                    &stroke.stroke(),
                );
            }

            // Label — the resolved ink and typography.
            let label_text = self.label.get();
            let label_color = computed.ink(ctx.app_theme());
            let font_size = computed.font_size;
            let paragraph = crate::typography::paragraph(
                &computed,
                ctx.direction,
                &label_text,
                font_size,
                label_color,
            );

            // Leading-content cursor — the optional icon advances it before
            // the label. Without an icon it stays at the content-left padding.
            let mut content_x = self.insets(&computed.spacing).content_rect(bounds).origin.x;

            // Phase 6.2 icon-sweep (card p62-08) — leading icon arm. Place the
            // glyph at the running content cursor and advance it by `icon_box + gap`
            // (the SAME reservation `intrinsic_width` added). When `None`, this
            // arm is skipped. Mirror of `Button::icon`'s Leading arm; rasterize
            // via the resource's `(size, scale_factor, tint)` cache and blit
            // through the EXISTING `Painter::draw_image`. The `draw_image` lands
            // INSIDE the node's state layer (card `w3-03`) so the glyph dims as
            // one unit with the label (chip_widget-1).
            if let Some(icon) = self.icon.as_ref() {
                let icon_box = crate::button::button_icon_box(font_size);
                let icon_y = bounds.origin.y + (bounds.size.height - icon_box) * 0.5;
                let dest = Rect {
                    origin: Point::new(content_x, icon_y),
                    size: Size {
                        width: icon_box,
                        height: icon_box,
                    },
                };
                if let Some(image) = icon.rasterized_image_or_tinted(
                    icon_box,
                    icon_box,
                    ctx.scale_factor,
                    openapp_paint::IconInk::inherited(label_color),
                ) {
                    let dest = visual_slot(ctx, dest);
                    ctx.painter.draw_image(&image, dest);
                }
                content_x += icon_box + crate::button::icon_label_gap(&computed);
            }

            // Running text in a leading-aligned row: its advance box starts at
            // the content cursor and its CAP band sits on the pill's centre
            // (the line box rode a capital / digit label high) — the leading
            // icon centres on the same line.
            let label_slot = Rect {
                origin: Point::new(content_x, bounds.origin.y),
                size: Size {
                    width: paragraph.intrinsic_size().width,
                    height: bounds.size.height,
                },
            };
            let label_slot = visual_slot(ctx, label_slot);
            let label_origin = paragraph.origin_in(
                label_slot,
                TextBox::CapBand,
                crate::mirror::align(ctx.direction, Alignment::CenterLeft),
            );
            ctx.painter.draw_paragraph(&paragraph, label_origin);

            // Dismiss × hit region (top-right side of the chip).
            if self.removable {
                // Small circle background for the dismiss `×`.
                let center = Point::new(
                    dismiss.origin.x + dismiss.size.width * 0.5,
                    dismiss.origin.y + dismiss.size.height * 0.5,
                );
                // The dismiss disc: the DECLARED fill of the chip's ground on
                // the dismiss part (card `w3-03`; it was the label ink
                // re-alpha'd at paint). A circle: a capsule of its square.
                let r = dismiss.size.width * 0.5;
                let disc = Rect {
                    origin: Point::new(center.x - r, center.y - r),
                    size: Size {
                        width: 2.0 * r,
                        height: 2.0 * r,
                    },
                };
                let disc_fill = self.dismiss_style.resolve_background(
                    defaults::chip_dismiss_fill(self.ground(selected)),
                    ctx.app_theme(),
                );
                self.dismiss_style.paint_box_with_border(
                    ctx,
                    disc,
                    &disc_fill,
                    disc.capsule_radius(),
                    openapp_style::Border::NONE,
                );
                // The dismiss cross, centred in the circle — a template icon
                // on the icon ink ladder (card glyph-icons).
                crate::glyph_icon::draw_glyph_icon(
                    ctx.painter,
                    ctx.scale_factor,
                    REMOVE_GLYPH,
                    center,
                    font_size * 0.9,
                    label_color,
                    false,
                );
            }
        }
    }

    /// Test-only: synthesize a click on the dismiss `×`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn click_dismiss_for_test(&self) {
        if self.is_disabled.get() {
            return;
        }
        self.removed.fire(());
    }

    /// Test-only: synthesize a body click (NOT dismiss), as a pointer click
    /// on the chip's body would — `clicked` fires unless the chip is
    /// disabled.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn click_body_for_test(&self) {
        if self.is_disabled.get() {
            return;
        }
        self.activate();
    }
}

impl Renderable for Chip {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // OWNER RULING #3 (A3-03) — ONE pseudo-state view for the whole paint
        // body: palette, dim layer and `chrome_overlay` wash suppression read
        // the same bits. DISABLED is the runtime's (card w3-05: the own
        // `.disabled(..)` input OR a disabled ancestor, produced before paint).
        //
        // Standalone and grouped chips are both actual nodes and read this
        // one state view. ItemRows owns grouped chip lifetime.
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let reactive = self.prepared_dismiss.is_reactive();
        let region = crate::prepared_paint::local(ctx, &self.geometry_bounds, reactive);
        let visual = crate::prepared_paint::visual(
            ctx,
            &self.geometry_bounds,
            reactive,
            region,
            self.dismiss_geometry(),
        );
        let dismiss =
            crate::prepared_paint::visual_rect(ctx, &self.geometry_bounds, reactive, visual);
        self.paint_body(ctx, bounds, dismiss, psr, &self.geometry_bounds, reactive);
    }
}

/// badge-chip-styled — the shared property vocabulary: `.background` is the
/// fill, `.color` the label ink, `.border` the pill's frame, `.padding` /
/// `.corner_radius` its geometry, `.font_*` the label. A chip is a flat pill:
/// `.shadow` is not one of its properties.
/// badge-chip-styled — a chip is a CONTROL (click / focus / disabled /
/// selection), so it carries BOTH axes out of the one storage: the declared
/// base is its property vocabulary, and its state slots overlay the stock
/// `defaults::chip_slots` pack per pseudo-state.
impl Styleable for Chip {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    /// Everything but `.shadow`: a chip is a flat pill, so a shadow would
    /// reach no pixel. Every state IS resolved (the paint body passes the live
    /// pseudo-states to the resolver), and `.outline` is the focus ring the
    /// pill paints concentrically.
    fn supports(&self, target: StyleTarget) -> bool {
        target != StyleTarget::Shadow
    }
}

impl openapp_widget::Sizable for Chip {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's declaration;
/// the arena reads it once at insert.
impl openapp_widget::Accessible for Chip {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Chip {
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.identity);
    }

    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target == openapp_widget::AxActionTarget::Node && self.is_operable() {
            openapp_widget::AxActionTable::default().click(|_ctx| {
                if self.activates() {
                    self.activate();
                } else {
                    self.removed.fire(());
                }
            })
        } else {
            openapp_widget::AxActionTable::default()
        }
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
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
        let selected = self.selected.get();
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &self.pack(theme, selected),
            view_states(state, selected),
        )
    }
    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, bounds: Rect<Committed>) {
        if ctx.detached_frame().is_some() && !self.prepared_dismiss.is_reactive() {
            self.prepared_dismiss
                .set_detached(self.dismiss_rect_in(Rect {
                    origin: Point::ZERO,
                    size: bounds.size,
                }));
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let removable = self.removable;
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.prepared_dismiss, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a, b| a == b,
                        move || {
                            let committed = bounds.get()?;
                            Some(Self::dismiss_rect(
                                Rect {
                                    origin: Point::ZERO,
                                    size: committed.size,
                                },
                                removable,
                            ))
                        },
                    )
                }),
            ),
        )
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if self.is_disabled.get() {
            return EventResult::Ignored;
        }
        match event {
            UiEvent::MouseDown {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                self.pressed_dismiss.set(Some(self.on_dismiss(*pos)));
                EventResult::Ignored
            }
            // A3-01: only a LEFT release activates (mirrors `radio.rs`).
            UiEvent::MouseUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                // Dismiss `×` takes priority over body click per the
                // card § Sub-deliverable D-bis.
                let on_dismiss = self.on_dismiss(*pos);
                // The body and the `×` are two buttons: a press that slid from
                // one to the other clicks neither.
                if self
                    .pressed_dismiss
                    .take()
                    .is_some_and(|pressed| pressed != on_dismiss)
                {
                    return EventResult::Handled;
                }
                if on_dismiss {
                    self.removed.fire(());
                    return EventResult::Handled;
                }
                let pos = self.geometry_bounds.to_local(*pos);
                let body = self.geometry_bounds.local_peek().unwrap_or_default();
                if pos.x >= body.origin.x
                    && pos.x <= body.origin.x + body.size.width
                    && pos.y >= body.origin.y
                    && pos.y <= body.origin.y + body.size.height
                    && self.activates()
                {
                    self.activate();
                    return EventResult::Handled;
                }
                EventResult::Ignored
            }
            // Keyboard activation — a focused chip is a dismissible button
            // (is_focusable() is true for a clickable OR removable chip). The
            // disabled gate above already blocked a `.disabled(true)` chip.
            UiEvent::KeyDown { key, repeat, .. } if !*repeat => {
                match key {
                    // Space/Enter — PRIMARY activation. A clickable chip fires
                    // `on_click`; a removable, NON-clickable chip falls back to
                    // `on_remove` (a plain removable token has no other action,
                    // so its primary key IS remove). A chip with neither is not
                    // focusable and never receives this event.
                    Key::Space | Key::Enter => {
                        if self.activates() {
                            self.activate();
                            EventResult::Handled
                        } else if self.removable {
                            self.removed.fire(());
                            EventResult::Handled
                        } else {
                            EventResult::Ignored
                        }
                    }
                    // Delete/Backspace — the macOS token-field REMOVE gesture:
                    // fires `on_remove` on a removable chip IN ADDITION to
                    // `on_click` owning Space/Enter (a chip with BOTH gets click
                    // on Space/Enter, remove on Delete/Backspace).
                    Key::Delete | Key::Backspace if self.removable => {
                        self.removed.fire(());
                        EventResult::Handled
                    }
                    _ => EventResult::Ignored,
                }
            }
            _ => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        !self.is_disabled.get() && self.is_operable()
    }

    /// Chip consents to keyboard activation — Space/Enter on a focused chip
    /// drives the runtime's keyboard pressed state (visual) AND reaches the
    /// KeyDown arm (fire `clicked` / `removed`). Same contract as
    /// [`crate::Button`].
    fn activates_on_space_enter(&self) -> bool {
        true
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "Chip"
    }

    /// **Intrinsic-SSOT.**
    /// Chip's intrinsic (icon/dismiss-aware `Self::intrinsic_width`
    /// + the configured height) is width-INDEPENDENT (a single-line chip
    /// never reflows), so it declares the SAME per-type formula
    /// `Renderable::layout` `c.constrain`s and lets the default
    /// `Widget::measure_context` derive the connected tree's measure
    /// closure (the intrinsic-SSOT law, widget.rs).
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let theme = ctx.theme();
        Some(
            Size {
                width: self.intrinsic_width(theme),
                height: self.intrinsic_height(theme),
            }
            .into(),
        )
    }

    /// **fix61 #6 — DAMAGE-COMPLETE paint-overflow outset.** The chip's
    /// `Outlined`-variant border is a stroke CENTERED on `bounds`
    /// (`stroke_rrect(bounds, ..)` in `paint_body`), so half the stroke inks
    /// ~1 logical px OUTSIDE the box edge; the keyboard focus ring (focus-
    /// outline) sits further out and is covered by the retained outline reach. The default `paint_overflow()`
    /// of `0.0` (widget.rs:1343) makes `Runtime::compute_damage_set` contribute
    /// only the raw `bounds`, so the outer half of the ring / border is
    /// EXCLUDED from the partial-repaint damage clip and is left as a STALE
    /// GHOST on focus-loss / border recolor. Declaring a `1.0`-px outset (the
    /// runtime inflates the contributed damage rect by it in the widget's own
    /// logical frame, `runtime.rs:3034`) re-covers that band. Mirrors the
    /// large-outlier overrides in `avatar.rs:686` / `dialog.rs:443`.
    fn paint_overflow(&self) -> Insets {
        openapp_widget::union_overflow(Insets::uniform(1.0), self.effects.outline_reach())
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> Insets {
        openapp_widget::union_overflow(Insets::uniform(1.0), self.effects.painted_outline_reach())
    }

    /// **Accessibility node.** An `AxRole::Button` (unless a role was
    /// declared), named by an explicit label, else a named in-house icon,
    /// else the visible label — so a labelled chip publishes itself with no
    /// accessibility call. A chip with nothing to name it returns `None`. The
    /// chip's `state.checked` carries its bound `value` (emitted as
    /// `toggled`, so a pressed chip is announced pressed); `state.disabled`
    /// reflects the bound `is_disabled` signal.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // Name-from-content: a Chip's VISIBLE LABEL is its accessible name,
        // so a labelled chip names and publishes itself with no
        // accessibility call. The one name order of Button, ToggleButton and
        // Chip: an explicit `.accessibility_label` (folded by the runtime) >
        // the visible label > an in-house icon's baked-in name (WCAG 2.5.3
        // "label in name"). A truly-empty chip (no text, no named icon,
        // nothing declared) → `None`; a raw user SVG icon carries no name, so
        // an unlabelled raw-icon chip stays opaque (the app must name it, like
        // an `<svg>` on the web).
        let icon_name = self.icon.as_ref().and_then(|i| i.semantic_name());
        let label = self.label.get();
        let name = (!label.is_empty())
            .then(|| label.clone())
            .or_else(|| icon_name.map(str::to_owned));
        if !self.ax.opted_in() && name.is_none() {
            return None;
        }
        // w3-19 — the DEFAULT role follows operability, by the predicate
        // `is_focusable` uses: an operable chip (clickable or removable) is a
        // Tab stop and a Button; an inert tag is static content, published as
        // a named `Generic` like `Badge` (a Button nobody can focus or press
        // is a lie to AT). An explicit a declared role (`Accessible::accessibility_role`) wins.
        let role = if self.is_operable() {
            openapp_a11y::AxRole::Button
        } else {
            openapp_a11y::AxRole::Generic
        };
        let state = openapp_widget::AxState::default()
            // Heat 1 / U6-2 — the chip's bound `value` is its one "is this on"
            // carry, published whatever role it ends up with (a declared role
            // is folded by the runtime after this call).
            .with_checked(Some(self.selected.get().into()))
            .with_disabled(self.is_disabled.get());
        Some(
            openapp_widget::AccessibilityNode::new(role)
                .with_name(name)
                .with_state(state),
        )
    }
}

/// The states a chip resolves with for the pseudo-state view `psr` — ONE
/// mapping for its paint and its node's `state_opacity`, including a mounted
/// ChipGroup child, so the palette, wash and dimming cannot disagree.
fn view_states(psr: crate::pseudo_state_paint::PseudoStateRead, selected: bool) -> PseudoStates {
    psr.states()
        // The chip's persistent ON state — its bound selection.
        .with_selected(selected)
}

/// Helper — empty rect placeholder for un-painted cached bounds.
pub(crate) fn empty_rect() -> Rect<Local> {
    Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 0.0,
            height: 0.0,
        },
    }
}

/// The chip's optional two-way selected bit: `get` / `peek`
/// read `false` when unbound, so the paint and AX readers stay one call.
#[derive(Clone)]
struct ChipValue(Option<SignalBinding<bool>>);

impl ChipValue {
    fn get(&self) -> bool {
        self.0.as_ref().is_some_and(SignalBinding::get)
    }
}

// badge-chip-styled: `chip_insets` is `Chip::insets` — `.padding` overrides
// the stock pack (card `padding-defaults`) like every other `Styled` widget.
