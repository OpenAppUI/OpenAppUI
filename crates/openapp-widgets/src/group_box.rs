//! [`GroupBox`] — a titled, bordered container that groups related controls.
//!
//! A visible box FRAME with an inset TITLE rendered OVER the top border edge.
//! The single inline child is laid out inset by `padding` below the title band.
//!
//! # Compose, do NOT wrap (D-GROUPBOX)
//!
//! `GroupBox` COMPOSES [`crate::Container`]'s discrete-field shape (the
//! `border`/`corner_radius`/`padding`/inline-child fields + the paint/layout +
//! `register_children` code) rather than embedding an inner `Container`. This
//! is required because the title must render OVER the top border — GroupBox's
//! OWN paint body controls the `stroke_rrect` (frame) → `draw_paragraph`
//! (title) ordering and reserves the title band in layout. A literal inner
//! `Container` would paint its border in its own bounds with no seam for the
//! title. This mirrors [`crate::DisclosureGroup`], which composes (not wraps)
//! its header. (See `crates/openapp-widgets/src/container.rs` /
//! `disclosure_group.rs` for the borrowed idioms.)
//!
//! # Visible default border (D-GROUPBOX)
//!
//! UNLIKE `Container` (whose default is [`Border::NONE`]), `GroupBox` defaults
//! to a VISIBLE 1px hairline — a GroupBox with no frame is meaningless. The
//! `.border(...)` builder overrides it.
//!
//! # Reactive title (D-GROUPBOX)
//!
//! The title is a [`MaybeSignal<String>`] read at paint time via
//! `self.title.get()` (an auto-tracked read — a `title.set(...)` repaints).
//! This is the plain Container/DisclosureGroup reactive-field idiom, NEVER a
//! `dynamic()`/`show` reactive-swap node (the REACTIVE-SWAP P0 fence — the swap
//! queue is dead on the prod mount path).
//!
//! # A11y (the `Group` role, named by its title)
//!
//! [`Widget::accessibility`] (the SAME method the runtime publish path
//! invokes) publishes BY DEFAULT for a titled box (name-from-content —
//! `group_box("Network Settings")` names itself with zero a11y calls, like
//! `<fieldset><legend>` on the web): role [`openapp_a11y::AxRole::Group`]
//! with the title published as the accessible NAME. A declared role /
//! [`GroupBox::accessibility_label`](openapp_widget::Accessible::accessibility_label) override always wins; an UNTITLED box
//! with no a11y builder publishes `None`. Mirrors
//! [`crate::DisclosureGroup::accessibility`] + the Avatar title-as-name
//! fallback.
//!
//! # No notched border
//!
//! [`openapp_paint::Painter::stroke_rrect`] takes no dash / gap pattern, so a
//! true notched frame (the stroke interrupted behind the title) is not
//! expressible. The title is painted OVER a continuous stroked frame, which
//! looks right on an opaque background.
use openapp_a11y::AxRole;
use openapp_geo::{Alignment, Insets, WidgetId};
use openapp_paint::{Color, Paint, Paragraph, ParagraphPlacement as _, TextBox};
use openapp_style::{
    resolve_style_slots, resolve_style_slots_for_layout, AccessibilityPreferences, Border,
    BorderStyle, ComputedStyle, PseudoStates, Style, StyleProps, StyleSlots, StyleTarget,
    Styleable,
};
use openapp_text::LaidOutParagraph;
use openapp_widget::{MaybeSignal, PaintCtx, Renderable, Widget, WidgetArena};
use std::cell::Cell;

use openapp_widget::ChildSlot;

// Card `padding-defaults`: the horizontal inset of the title from the left
// frame edge (retired `TITLE_INSET_X`, 8 — the macOS inset-title style sits a
// short distance in from the corner) is `defaults::group_box_title_inset`.
// The reserved in-frame TITLE BAND is RETIRED: the legend is drawn fully
// ABOVE the frame's top edge (paint step (4)), so reserving an extra band
// INSIDE the frame only produced a dead ~18px strip stacked on top of the
// content padding (the Support-Desk "redundant vertical padding at the top
// of the settings widgets" finding). The content box now starts at plain
// `padding.top`, symmetric with the bottom.
/// Default hairline frame width (logical px) — the visible 1px box border.
const DEFAULT_BORDER_WIDTH: f32 = 1.0;
// Default inner content padding (uniform). The BARE widget is the finished
// article: with zero default padding every `group_box(..)` call site had its
// content kissing the frame stroke (the Support-Desk settings finding),
// forcing bespoke `.padding(..)` at each site. Card `padding-defaults`: the
// retired `DEFAULT_CONTENT_PADDING` (12, the macOS `NSBox` content-inset feel)
// is `defaults::group_box_padding` over the covering cascade's spacing ramp,
// stamped into `GroupBox::stock_padding`; `.padding(..)` still overrides.

/// Titled, bordered container that groups related controls.
///
/// The title paragraph straddles the top border edge; the single inline child
/// is laid out inset by `padding` below the title band. COMPOSES
/// [`crate::Container`]'s field set + paint sequence (does NOT subclass it) so
/// the paint body controls the `stroke_rrect` frame → `draw_paragraph` title
/// ordering.
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::{group_box, container};
///
/// let _settings = group_box("Network Settings").body(container());
/// ```
pub struct GroupBox {
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    length_context: crate::typography::LengthContext,
    /// Disables this whole SUBTREE (`.disabled(..)`). `None` =
    /// never set: the runtime's DISABLED producer has nothing to read.
    disabled: Option<openapp_widget::MaybeSignal<bool>>,
    /// The stock uniform content padding, stamped from the covering cascade
    /// by `layout_style_resolved`, layout, geometry preparation and paint, so
    /// the cascade-less taffy contribution and hit-test mapping read it too.
    stock_padding: std::rc::Rc<Cell<f32>>,
    prepared_title_overflow: Cell<Insets>,
    painted_title_overflow: Cell<Insets>,
    sizing: openapp_widget::LayoutStyle,
    /// Reactive box title (rendered OVER the top border). House idiom —
    /// DisclosureGroup::label / Container::background's `impl Into<MaybeSignal<_>>`
    /// coercion. Read at paint time via `self.title.get()` (auto-tracked),
    /// NEVER a reactive node (REACTIVE-SWAP P0 fence).
    title: MaybeSignal<String>,
    /// Child ownership and mounted references in declaration order.
    child: ChildSlot,
    /// Post-registration arena id for the single child. `None` until
    /// `register_children` runs (or the GroupBox has no child).

    /// **The ONE style storage** (there are no discrete `border` /
    /// `corner_radius` / `padding` / `background` fields). Everything resolves
    /// through the one resolver over GroupBox's
    /// stock pack ([`Self::stock`]: a VISIBLE 1px hairline frame, a `4.0`
    /// corner radius, the stock content padding), so an undeclared field is
    /// that baseline and a declared one (static or `Signal`) wins — `background`
    /// / `border` / `corner_radius` subscribing the paint edge, `padding` the
    /// measure edge.
    slots: StyleSlots<StyleProps>,
    chrome: openapp_widget::SurfacePaintState,
}

impl GroupBox {
    /// Disable this container's whole SUBTREE: every
    /// descendant leaves the Tab ring and gives up focus, stops receiving
    /// activation input (clicks, keys, IME — wheel and pointer motion still
    /// pass, so a parent scrolls and a tooltip still explains why), shows the
    /// default cursor, reports `disabled` to assistive technology, and paints
    /// its disabled look. The same shape as every control's `.disabled(..)`;
    /// a bound signal re-enables the subtree when it flips back.
    pub fn disabled(mut self, disabled: impl Into<openapp_widget::MaybeSignal<bool>>) -> Self {
        self.disabled = Some(disabled.into());
        self
    }

    fn title_paragraph(
        &self,
        theme: &openapp_style::ComputedStyle,
        ink: Color,
        direction: openapp_geo::LayoutDirection,
    ) -> LaidOutParagraph {
        // The title is body text: its size is the resolved font size (a
        // declared `.font_size(..)` or the cascade's, scaled once). The INK is
        // the caller's, resolved against the theme this node paints under
        // (`ComputedStyle::ink`); a declared `.color(..)` is already in it,
        // because a node's own inherited declarations cascade onto its
        // `ctx.theme` before it paints.
        let size = crate::pseudo_state_paint::resolve_declared(theme, &self.slots).font_size;
        crate::typography::paragraph(theme, direction, &self.title.get(), size, ink)
    }

    fn title_overflow<S>(
        paragraph: &LaidOutParagraph,
        bounds: openapp_geo::space::Rect<S>,
        title_inset: f32,
        direction: openapp_geo::LayoutDirection,
    ) -> Insets {
        let size = paragraph.intrinsic_size();
        let mut overflow = Insets::uniform(size.height + 6.0);
        // A title longer than the box overflows at its END side (w5-105a).
        let past_end = title_inset + size.width - bounds.size.width + 4.0;
        if crate::mirror::start_is_left(direction) {
            overflow.right = overflow.right.max(past_end);
        } else {
            overflow.left = overflow.left.max(past_end);
        }
        overflow
    }

    /// Stamp the stock content padding from the covering cascade's ramp.
    fn stamp_stock_padding(&self, style: &openapp_style::ComputedStyle) {
        self.stock_padding
            .set(openapp_style::defaults::group_box_padding(&style.spacing));
    }

    /// New titled group box with a VISIBLE default 1px hairline frame, no child,
    /// no background, and opt-in a11y off.
    pub fn new(title: impl Into<MaybeSignal<String>>) -> Self {
        Self {
            ax: openapp_widget::AxDecl::default(),
            length_context: Default::default(),
            disabled: None,
            stock_padding: std::rc::Rc::new(Cell::new(openapp_style::defaults::group_box_padding(
                &openapp_style::SpacingScale::baseline(),
            ))),
            prepared_title_overflow: Cell::new(Insets::ZERO),
            painted_title_overflow: Cell::new(Insets::ZERO),
            sizing: openapp_widget::LayoutStyle::default(),
            title: title.into(),
            child: ChildSlot::default(),

            // Nothing declared; the GroupBox baselines (visible hairline frame,
            // `theme.radius.md`, stock padding, no fill) are its stock pack, so an
            // undeclared field resolves to that baseline and subscribes nothing.
            slots: StyleSlots::default(),
            chrome: Default::default(),
        }
    }

    /// GroupBox's stock pack: the DEFAULT frame — a VISIBLE 1px solid hairline
    /// (unlike Container's [`Border::NONE`]; a frameless GroupBox is
    /// meaningless) in `ink` — the `corner_radius` ramp step and the stock content
    /// padding from the covering cascade's ramp. A declared `.border(..)`
    /// replaces the frame whole. `ink` is THE derived rule colour of the theme
    /// in scope when painting ([`openapp_style::defaults::rule`] — a group
    /// frame is decorative); a layout read only needs the frame's geometry.
    fn stock(&self, ink: Color, corner_radius: f32) -> StyleSlots {
        StyleSlots::default().with_base(
            Style::default()
                .with_border(Border::new(DEFAULT_BORDER_WIDTH, BorderStyle::Solid, ink))
                .with_corner_radius(corner_radius)
                .with_padding(Insets::uniform(self.stock_padding.get())),
        )
    }

    /// The PAINT read of the box through the one resolver, over the stock pack
    /// inked for `theme`.
    fn resolved(&self, theme: &openapp_style::Theme) -> ComputedStyle {
        resolve_style_slots(
            &self.length_context.cascade(),
            &self.slots,
            &self.stock(openapp_style::defaults::rule(theme), theme.radius.md),
            AccessibilityPreferences::default(),
            PseudoStates::default(),
        )
    }

    /// The LAYOUT read of the box (frame geometry and padding).
    ///
    /// Layout consumes the resolved `border` and `padding` and nothing else,
    /// so the stock pack it resolves over carries no theme: the corner radius
    /// is as decorative here as the `Color(0)` frame ink beside it.
    fn resolved_for_layout(&self) -> ComputedStyle {
        resolve_style_slots_for_layout(
            &self.length_context.cascade(),
            &self.slots,
            &self.stock(Color::default(), 0.0),
            AccessibilityPreferences::default(),
            PseudoStates::default(),
        )
    }

    /// **Set the body** — the grouped content, the box's ONE slot (a
    /// single-child decorator has no `.child()`). Replaces any prior
    /// body. Multiple children are the caller's job (pass a `Column`/`Form`).
    ///
    /// **Dual-mode adoption.** The child
    /// routes through [`openapp_widget::ChildSlot::new`]: when an
    /// ambient build cx is live (a build session), the child is inserted
    /// through the `insert_dyn` funnel AT CONSTRUCTION and only its arena id
    /// is stored (`child_id`); otherwise (the value-box fallback) it is held
    /// inline until this GroupBox is itself inserted into a [`WidgetArena`],
    /// at which point the retained [`Widget::register_children`] compat drain
    /// inserts it and stores the resulting [`WidgetId`] in `child_id`. The
    /// user-facing API surface (builder + post-mount paint/layout) is
    /// unchanged. Verbatim the `Container::child` dual-mode shape.
    ///
    /// Replace semantics: a prior PENDING body is dropped; a prior
    /// cx-live-adopted body is queued for the arena's deferred drop
    /// ([`ChildSlot::replace`]) — it never stays in the arena without a parent.
    pub fn body(mut self, body: impl Widget + 'static) -> Self {
        self.child.replace(body.into_boxed_widget());
        self
    }

    // CARD A8 — the inherent `border` / `corner_radius` / `padding` /
    // `background` builders are REPLACED by the [`Styled`] trait defaults (A6),
    // each `impl Into<MaybeSignal<T>>`. Static call sites compile unchanged (a
    // plain `Border` / `f32` / `Insets` / `Paint` coerces via
    // `From<T> for MaybeSignal<T>`); a `Signal<_>` is accepted for all four, so
    // `border` / `corner_radius` / `background` keep their reactive-repaint
    // capability and `padding` GAINS reactive re-measure. GroupBox's non-default
    // baselines are its stock pack ([`Self::stock`]), not here. See
    // `impl Styleable for GroupBox` below.
}

/// Shorthand free fn — equivalent to [`GroupBox::new`] (house builder idiom,
/// mirrors `pub fn container() -> Container`).
pub fn group_box(title: impl Into<MaybeSignal<String>>) -> GroupBox {
    GroupBox::new(title)
}

/// `true` when `border` would produce a visible stroke — non-zero width AND
/// non-zero stroke alpha. Mirrors `container.rs::is_border_visible`.
fn is_border_visible(border: &openapp_style::ResolvedBorder) -> bool {
    border.is_visible()
}

/// `true` when `paint` is a [`Paint::Solid`] with zero alpha (the transparent
/// sentinel). Mirrors `container.rs::is_fully_transparent`.
fn is_fully_transparent(paint: &Paint) -> bool {
    matches!(paint, Paint::Solid(c) if c.a() == 0)
}

impl Renderable for GroupBox {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        self.stamp_stock_padding(&ctx.theme);
        // Reactive pure-paint reads — SUBSCRIBING `.get()` (P3.6 auto-track, NOT
        // `.peek()`) so a `border.set(..)` / `corner_radius.set(..)` on a bound
        // signal repaints. Mirrors `Container::border`/`corner_radius`.
        let resolved = self.resolved(ctx.app_theme());
        let border = resolved.border(ctx.app_theme());
        let corner_radius = resolved.corner_radius;

        // (1) Optional background fill UNDER the frame (Container idiom). The
        //     resolved background is `Paint::TRANSPARENT` when unset (the A8
        //     default), so the `is_fully_transparent` gate is what preserves the
        //     "no fill unless a background was set" contract byte-identically.
        let bg = resolved.fill(ctx.app_theme());
        if !is_fully_transparent(&bg) {
            ctx.painter.fill_rrect(bounds, corner_radius, &bg);
        }

        // (2) Stroke the FRAME — GroupBox's whole point: a visible macOS box
        //     frame (recorded as PaintCall::StrokeRrect). Observable (1).
        if is_border_visible(&border) {
            let stroke_paint = Paint::Solid(border.color);
            openapp_paint::paint_box_border(
                ctx.painter,
                bounds,
                corner_radius,
                &stroke_paint,
                &border.stroke(),
            );
        }

        // (3) Read + shape the TITLE. The P3.6 auto-track paint-time read so a
        //     `title.set(...)` repaints (Container Pitfall 4 — `.get()`, NOT
        //     `.peek()`). A non-empty title shapes to a NON-ZERO intrinsic_size;
        //     an empty title reports zero.
        let title_para =
            self.title_paragraph(&ctx.theme, ctx.theme.ink(ctx.app_theme()), ctx.direction);
        let title_inset = openapp_style::defaults::group_box_title_inset(&ctx.theme.spacing);
        let overflow = Self::title_overflow(&title_para, bounds, title_inset, ctx.direction);
        self.prepared_title_overflow.set(overflow);
        self.painted_title_overflow.set(overflow);

        // (4) Draw the inset TITLE fully ABOVE the top border edge (recorded
        //     as PaintCall::DrawParagraph carrying the non-zero intrinsic_size
        //     + the inset origin) — the `NSBox` `.atTop` legend position. The
        //     v0.1 half-font straddle drew the CONTINUOUS frame stroke right
        //     through the title glyphs (a notched frame is not expressible
        //     with `stroke_rrect`), which read as an odd border/title overlap
        //     (the Support-Desk settings finding). Observable (2).
        // The legend sits in its own band ABOVE the frame edge, gapped by 2
        // — a box sized to the title, so the advance box takes the corner.
        let title_band = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(
                bounds.origin.x + title_inset,
                bounds.origin.y - title_para.intrinsic_size().height - 2.0,
            ),
            size: title_para.intrinsic_size(),
        };
        // w5-105a: the legend sits at the window's start.
        ctx.painter.draw_paragraph(
            &title_para,
            title_para.origin_in(
                {
                    let mut placed = title_band;
                    placed.origin.x = bounds.origin.x
                        + ctx.direction.leading_offset(
                            bounds.size.width - placed.size.width,
                            placed.origin.x - bounds.origin.x,
                        );
                    placed
                },
                TextBox::Advance,
                crate::mirror::align(ctx.direction, Alignment::TopLeft),
            ),
        );

        // The runtime paints the registered child below the reserved title band.
    }
}

impl openapp_widget::Sizable for GroupBox {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// **CARD A8 / `style-one-storage`** — GroupBox's one style storage; the
/// property builders come with it. It paints its box — fill, frame, corner
/// radius, content padding — over its own baselines (`Self::stock`). It
/// paints no shadow or outline and resolves no pseudo-state (no pointer or
/// focus state of its own), so those are rejected.
impl Styleable for GroupBox {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        matches!(
            target,
            StyleTarget::Background
                | StyleTarget::Padding
                | StyleTarget::Border
                | StyleTarget::CornerRadius
        )
    }
}

impl GroupBox {
    /// The frame DECLARATION (cascade-resolved, colour UNRESOLVED), read for
    /// layout (its geometry) and damage — the questions that have no theme.
    fn declared_border(&self) -> Border {
        self.resolved_for_layout().declared_border().clone()
    }

    fn box_insets(&self) -> openapp_geo::BoxInsets {
        let resolved = self.resolved_for_layout();
        openapp_geo::BoxInsets::new(resolved.declared_border().insets(), resolved.padding)
    }

    /// The resolved content padding (declared, else the stock padding), read
    /// at layout / measure time (`taffy_style_contribution` + pre-registration
    /// `Renderable::layout`), so a bound `Signal<Insets>` subscribes the
    /// `LayoutAffecting` edge and a `set()` RE-MEASURES.
    fn resolved_padding(&self) -> Insets {
        openapp_geo::ContentInsets::new(self.resolved_for_layout().padding).edges()
    }
}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's declaration;
/// the arena reads it once at insert.
impl openapp_widget::Accessible for GroupBox {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for GroupBox {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    // Card `w3-05`: the subtree-disable input, for the runtime producer.
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        self.disabled.clone()
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        let length_context = self.length_context.clone();
        // The clip reads the same resolved box the layout does (one resolver,
        // over cheap handle clones of the declaration and the live stock
        // padding cell).
        let slots = self.slots.clone();
        let stock_padding = std::rc::Rc::clone(&self.stock_padding);
        openapp_widget::Mapping::new().clip(openapp_widget::MappingValue::computed(move |bounds| {
            let stock = StyleSlots::default().with_base(
                Style::default()
                    .with_border(Border::new(
                        DEFAULT_BORDER_WIDTH,
                        BorderStyle::Solid,
                        Color::default(),
                    ))
                    .with_padding(Insets::uniform(stock_padding.get())),
            );
            let resolved = resolve_style_slots(
                &length_context.cascade(),
                &slots,
                &stock,
                AccessibilityPreferences::default(),
                PseudoStates::default(),
            );
            openapp_widget::box_overflow_clip(
                bounds,
                openapp_geo::BoxInsets::new(resolved.declared_border().insets(), resolved.padding),
            )
        }))
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(ctx.theme);
        self.stamp_stock_padding(ctx.theme);
        self.chrome
            .prepare_box(ctx, bounds, self.box_insets(), openapp_paint::Shadow::NONE);
        self.prepared_title_overflow.set(Self::title_overflow(
            &self.title_paragraph(ctx.theme, ctx.theme.ink(ctx.app_theme), ctx.direction),
            bounds,
            openapp_style::defaults::group_box_title_inset(&ctx.theme.spacing),
            ctx.direction,
        ));
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        self.stamp_stock_padding(cascade);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // Mirror Container: populate `out` with the registered arena id, if any.
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }

    /// Cover both the current measured title and its last painted footprint.
    /// Preparation resolves new theme/instance metrics before damage collection;
    /// retaining old extents clears ink when the title or font shrinks.
    fn paint_overflow(&self) -> Insets {
        openapp_widget::union_overflow(
            self.prepared_title_overflow.get(),
            openapp_widget::union_overflow(
                self.painted_title_overflow.get(),
                Insets::uniform(if self.declared_border().insets().left > 0.0 {
                    1.0
                } else {
                    0.0
                }),
            ),
        )
    }

    fn type_name(&self) -> &'static str {
        "GroupBox"
    }

    /// The box's accessibility node: a [`AxRole::Group`] named by its title
    /// (name-from-content, like a `<fieldset><legend>` on the web), so a
    /// titled `group_box("Network Settings")` is announced with no
    /// accessibility call. A declared role or name wins. An untitled box with
    /// nothing declared publishes no node.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // Publish when a role or a name was declared (the runtime folds them
        // in) or the box has a non-empty visible title; the role is Group. A
        // truly-empty group box (nothing declared, empty title) returns
        // `None` — nothing to name.
        if !self.ax.opted_in() && self.title.get().is_empty() {
            return None;
        }
        let role = AxRole::Group;
        Some(
            openapp_widget::AccessibilityNode::new(role)
                // Title-as-name fallback (mirror avatar.rs:720) — but an EMPTY title
                // must NOT publish an empty accessible NAME. `Some("")` is worse than
                // `None`: the a11y translator (`openapp-a11y/src/lib.rs:417`) calls
                // `set_label("")` on the GenericContainer (a named-but-blank group)
                // for `Some("")` and SKIPS `set_label` entirely for `None`. So an
                // empty title falls back to `None` (no name published), not `Some("")`.
                .with_name(Some(self.title.get()).filter(|title| !title.is_empty())),
        )
    }

    /// Contribute this GroupBox's single-child FILL style to its persistent
    /// shadow node — [`openapp_widget::TaffyStyleContribution::FillContainer`]
    /// with this GroupBox's `padding`. Mirrors `Container::taffy_style_contribution`
    /// (`container.rs:761`); GroupBox is a single-child fill container.
    ///
    /// The connected/arena mount drives child placement from THIS contribution
    /// (the runtime never calls a hooked widget's `Renderable::layout` — see the
    /// inline __test-support note on `Renderable::layout`), translating
    /// `FillContainer { padding }` into the Taffy content-box inset
    /// (`shadow.rs:1237-1336` → `insets_to_taffy(padding)`). The inset is plain
    /// `padding` — the in-frame title band is RETIRED, because the legend draws
    /// fully ABOVE the frame's top edge (paint step (4)) and so never collides
    /// with the content box. This matches the inline path's `padding.top`
    /// content origin, keeping connected and pre-registration layout identical.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(
            openapp_widget::TaffyStyleContribution::fill()
                .with_border(self.declared_border().insets())
                .with_padding(self.resolved_padding()), // sizing-ssot-22: classified FILL (`align: None` — the -21 stretch
                                                        // regime). Framedump evidence (card -22, `s22_group_box_*` +
                                                        // `s22_group_box_column_body_*`): a sole hug-natural `text_field`
                                                        // body spans the padded content box BELOW the title band (the C4
                                                        // full-width-form-field win), and a representative column-of-fields
                                                        // body reads full-width with the title band + padding respected —
                                                        // no regression (the above-frame legend keeps the
                                                        // title clear of the stretched child). Declared child opt-outs
                                                        // (`.hug()` / `.width(n)` / `.align_self(..)` / IntrinsicLeaf
                                                        // fixed cells) keep winning via the Some-gated W1b overlay + CSZ-1
                                                        // (`behav_s2_container_child_fill_opt_outs.rs`).
                                                        // sizing-ssot-33 (S3, D7): RE-CONFIRMED under the now-fully-flipped
                                                        // column/row tree. Framedump
                                                        // 08_group_box_emitter.png (session scratchpad/ssot33): the body
                                                        // `text_field` still spans the padded box below the title band,
                                                        // unchanged. Keep `None`.
                                                        // sizing-ssot-01 (S1): a DELIBERATE fill container, not a transparent
                                                        // reactive wrapper - grows unconditionally.
        )
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }
}
