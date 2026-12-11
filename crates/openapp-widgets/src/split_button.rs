//! [`SplitButton`] — a two-action toolbar control: a primary region that
//! toggles a latch, and a trailing disclosure caret that opens a command menu.
//!
//! The missing widget between [`ToggleButton`](crate::ToggleButton) (a latch
//! with ONE action) and [`MenuButton`](crate::MenuButton) (a trigger whose
//! WHOLE surface opens a menu): the split control every toolbar carries — click
//! the icon/label to toggle the primary state (e.g. "list on/off for the
//! current paragraph"), click the caret to open a `MenuDef` of variants (e.g.
//! "Bulleted / Numbered"). The two regions are INDEPENDENT hit targets: a
//! primary click never opens the menu, and a caret click never toggles.
//!
//! # Composite by construction (why two child widgets)
//!
//! `SplitButton` is a horizontal flex container hosting three real arena
//! children — a chromeless [`ToggleButton`](crate::ToggleButton) (the primary),
//! a 1px [`Divider`](crate::Divider) (the separator, a11y-transparent), and a
//! chromeless [`MenuButton`](crate::MenuButton) whose icon is a bundled down chevron
//! (the disclosure) — with the wrapper painting the unifying surface pill
//! BEHIND them. The two INTERACTIVE children are what a11y sees. This is a
//! accident of convenience: OpenApp's [`AccessibilityNode`](openapp_widget::AccessibilityNode)
//! is one-node-per-widget, and a split button must let assistive tech reach
//! BOTH actions — so it needs TWO nodes, which means two widgets. The composite
//! gets both for one price: the click-split falls out of ordinary per-child
//! event routing (each half owns its bounds — the wrapper hit-tests nothing),
//! and the two a11y nodes come for free (the primary announces as a checkable
//! `Button` with its latch as `checked`; the disclosure as a `Button` with
//! `expanded`/has-popup). The wrapper itself is a11y-transparent
//! ([`accessibility`](Widget::accessibility) returns `None` — the
//! [`FontPicker`](crate::FontPicker) / [`BadgedWidget`](crate::BadgedWidget)
//! precedent), so the two children ARE the accessible surface.
//!
//! # What it reuses
//!
//! Everything below the wrapper is the existing substrate: the primary is a
//! [`ToggleButton`](crate::ToggleButton) (its controlled `state`,
//! `selected_style`, and leading `icon`), and the disclosure is a
//! [`MenuButton`](crate::MenuButton) (its `Popup<Menu>` mount, `PopupAnchor::below()`
//! auto-anchored to the caret's own rect, keyboard open, and close-on-activate).
//! `SplitButton` adds only the flex row + the pill/divider chrome + the shared
//! disabled state.
//!
//! # Styling
//!
//! The two children are painted CHROMELESS (a transparent `background` slot) so
//! the wrapper's single pill shows through as one unit. [`SplitButton::style`]
//! (the shared [`Styleable`] surface) drives the pill: a `.style(..)`-set
//! `background`/`corner_radius` opts the wrapper out of the built-in
//! surface-pill + border and paints the flat chrome instead (the in-chrome
//! toolbar case). The primary's selected ("on") affordance is
//! [`SplitButton::primary_selected_style`], forwarded verbatim to the inner
//! `ToggleButton`.
//!
//! # Construct
//!
//! ```ignore
//! use openapp_widgets::split_button;
//! use openapp_platform_services::{MenuDef, MenuItem};
//! use openapp_signals::{Event, Signal};
//!
//! let list_on = Signal::new(false); // reflects the current paragraph
//! let activated = Event::new();
//! let _subscription = activated.subscribe(|id: &openapp_platform_services::ActionId| { /* app dispatch */ });
//! split_button(
//!     list_on,
//!     MenuDef::new("List style", vec![
//!         MenuItem::item("Bulleted", None, "app.list.bulleted", activated.clone()),
//!         MenuItem::item("Numbered", None, "app.list.numbered", activated),
//!     ]),
//! )
//! .icon(list_glyph)                 // icon-only primary (no label)
//! .accessibility_label("List")      // names the primary (the shared `Accessible` builder)
//! .menu_accessibility_label("List style");
//! ```

use openapp_geo::{Insets, WidgetId};
use openapp_layout::{AlignItems, FlexDirection, JustifyContent};
use openapp_paint::{Color, Paint};
use openapp_platform_services::MenuDef;
use openapp_signals::derived;
use openapp_style::{
    resolve_style_slots, resolve_style_slots_for_layout, AccessibilityPreferences, Border,
    BorderStyle, Style, StyleProps, StyleSlots, StyleTarget, Styleable,
};
use openapp_widget::{
    Accessible, HairlineStyle, InkStateStyle, InkSurfaceStyle, LayoutStyle, MaybeSignal, PaintCtx,
    Renderable, Sizable, SurfaceStyle, TaffyStyleContribution, Widget, WidgetArena,
};

use crate::{divider_vertical, menu_button, toggle_button, MenuButton, ToggleButton};

/// The disclosure uses the same bundled vector vocabulary as
/// [`crate::DisclosureGroup`] and [`crate::Dropdown`], independent of font fallback.
const CARET_GLYPH: openapp_icons::OpenIcon = openapp_icons::OpenIcon::ChevronDown;
/// Vertical inset of the divider line from the pill's top/bottom edges.
const DIVIDER_INSET: f32 = 5.0;

/// A two-action toolbar control: a latching primary + a caret that opens a
/// command menu. See the module docs; construct via [`split_button`] or
/// [`SplitButton::new`].
pub struct SplitButton {
    /// The accessibility declaration (`Accessible`): written onto the primary
    /// half when the halves are adopted (the wrapper publishes no node of its
    /// own); `accessibility_hidden()` silences both halves.
    ax: openapp_widget::AxDecl,
    sizing: LayoutStyle,
    /// Shared disabled state — forwarded into BOTH children (so each dims +
    /// gates itself) AND read by the wrapper's pill paint (so the surface dims
    /// as one unit). Static `false` by default.
    is_disabled: MaybeSignal<bool>,
    /// The pill's [`Styleable`] carrier. A `Some(base)` slot opts the wrapper
    /// out of the built-in surface-pill + border and paints the flat styled
    /// chrome; empty keeps the bespoke `ctx.app_theme().surface` pill.
    slots: StyleSlots<StyleProps>,
    state_sources:
        std::cell::OnceCell<Vec<openapp_signals::ReadSignal<openapp_widget::PseudoBits>>>,

    /// **The primary child, PENDING adoption.** Built in [`Self::new`] (so its
    /// controlled-state subscription mints under the caller's build scope, the
    /// [`FontPicker`](crate::FontPicker) discipline) and reconfigured in place
    /// by the builders via re-take; moved into the arena in
    /// [`register_children`](Widget::register_children), after which this is
    /// `None` and [`Self::primary_id`] carries the canonical reference.
    primary: Option<ToggleButton>,
    /// **The disclosure (caret) child, PENDING adoption.** Same lifecycle as
    /// [`Self::primary`].
    disclosure: Option<MenuButton>,
    /// Primary child's arena id (post-registration) — the LEFT flex slot.
    primary_id: Option<WidgetId>,
    /// The 1px separator child's arena id — the MIDDLE flex slot (built at
    /// registration; a11y-transparent).
    divider_id: Option<WidgetId>,
    /// Disclosure child's arena id (post-registration) — the RIGHT flex slot.
    disclosure_id: Option<WidgetId>,
}

/// A chromeless [`Style`]: a transparent `background` (+ square corners) so a
/// child's own trigger chrome is suppressed and the wrapper's pill shows
/// through. The child still paints its content (icon/label/caret) and its
/// selected overlays.
fn chromeless() -> Style {
    Style::default()
        .with_background(Paint::TRANSPARENT)
        .with_corner_radius(0.0)
}

/// The stock PILL — the control's only silhouette (its fill is the surface it
/// usually sits on): THE derived border ink, never the inherited text ink. A
/// `.style(..)` base slot overlays it per field. Its disabled rung is THE
/// token like every stock pack's: the whole split button —
/// pill and both halves — dims once, in the runtime's layer.
fn pill_pack(theme: &openapp_style::Theme) -> StyleSlots {
    StyleSlots::default()
        .with_base(
            Style::default()
                .with_background(crate::surface_fallback::surface_paint(theme))
                .with_corner_radius(theme.radius.md)
                .with_border(Border::new(
                    1.0,
                    BorderStyle::Solid,
                    openapp_style::defaults::border(theme),
                )),
        )
        .with_disabled(openapp_style::defaults::disabled_slot(theme))
}

impl SplitButton {
    fn resolved_states(&self) -> crate::pseudo_state_paint::PseudoStateRead {
        let bits = self.state_sources.get().map_or(0, |sources| {
            sources.iter().fold(0, |bits, source| bits | source.get())
        });
        // The wrapper's own source carries the runtime's DISABLED bit (card
        // w3-05: the shared `.disabled(..)` OR a disabled ancestor).
        crate::pseudo_state_paint::PseudoStateRead::from_bits(bits)
    }
    fn content_insets(&self) -> openapp_geo::ContentInsets {
        let state = self.resolved_states();
        // The stock pill border's width; a declared slot overlays it per field
        // (`border: Some(Border::NONE)` removes it). The pill has no padding.
        let stock = StyleSlots::default().with_base(Style::default().with_border(Border::new(
            1.0,
            BorderStyle::Solid,
            Color::default(),
        )));
        let computed = resolve_style_slots_for_layout(
            &openapp_style::ComputedStyle::root_default(),
            &self.slots,
            &stock,
            AccessibilityPreferences::default(),
            state.states(), // A SplitButton has no persistent ON state of its own.
        );
        openapp_geo::BoxInsets::new(computed.declared_border().insets(), Insets::ZERO).combined()
    }

    /// Construct a `SplitButton` whose primary toggles `state` and whose
    /// disclosure caret opens `menu`. The primary starts icon-less (give it a
    /// glyph via [`Self::icon`]); the disclosure caret is fixed.
    pub fn new(state: impl Into<openapp_signals::SignalBinding<bool>>, menu: MenuDef) -> Self {
        let state = state.into();

        // Build both children CHROMELESS up front (under the caller's build
        // scope). The primary is a controlled ToggleButton (no internal state
        // signal minted); the disclosure is an icon-only MenuButton using the
        // bundled down chevron, with its own localized accessible name.
        //
        // **Never-unnamed a11y (the forgotten-label safety):** the primary is
        // icon-only (empty visible label), so without a default it would
        // announce an EMPTY name whenever the caller both forgets
        // `.accessibility_label(..)` AND uses a raw SVG icon (no baked
        // `semantic_name`). We DEFAULT the primary's accessible name to the
        // `MenuDef` label — the control's own name (e.g. "List style") — so the
        // primary is ALWAYS named. A declared
        // `Accessible::accessibility_label` overrides it; a caller who wants the in-house icon's baked
        // `semantic_name` instead passes that name explicitly. The disclosure
        // is independently pre-named `split-button-show-options` so the caret half is
        // likewise never unnamed. (Both defaults are inert only when the caller
        // ALSO passes an empty `MenuDef` label — a genuinely contentless
        // control the `a11y_audit` still flags.)
        // Both default names are LIVE (w5-160): the primary's is the menu's
        // label itself (it follows a live label), the caret's the catalog word
        // read at every publish (it follows a live language change).
        let unnamed = menu.label.as_static().is_some_and(|label| label.is_empty());
        let menu_label = menu.label.clone();
        let mut primary = toggle_button("", state).style(chromeless());
        if !unnamed {
            primary = primary.accessibility_label(menu_label);
        }
        let disclosure = menu_button(menu)
            .icon_only(openapp_icons::owned_icon(CARET_GLYPH))
            .accessibility_label(derived(|| {
                crate::bundled_i18n::tr!("split-button-show-options").into_owned()
            }))
            .style(chromeless());
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: LayoutStyle::default(),
            is_disabled: MaybeSignal::value(false),
            slots: StyleSlots::default(),
            state_sources: std::cell::OnceCell::new(),
            primary: Some(primary),
            disclosure: Some(disclosure),
            primary_id: None,
            divider_id: None,
            disclosure_id: None,
        }
    }

    /// Give the primary a LEADING icon glyph. Forwarded verbatim to the inner
    /// [`ToggleButton::icon`](crate::ToggleButton::icon) — pre-tint the glyph
    /// via the resource's own `.tint(Color)` for a themed monochrome icon.
    /// (The primary is icon-only: a text-labelled primary — the "Save +
    /// menu" case — is not supported, since `ToggleButton`'s label is
    /// fixed at construction.) Consuming-self builder.
    pub fn icon(mut self, icon: impl Into<openapp_paint::Icon>) -> Self {
        let icon = icon.into();
        self.primary = self.primary.map(|p| p.icon(icon));
        self
    }

    /// Style only the primary toggle's selected ("on") state through its shared
    /// [`selected_style`](openapp_style::Styleable::selected_style) slot.
    pub fn primary_selected_style(mut self, style: InkStateStyle) -> Self {
        self.primary = self
            .primary
            .map(|p| openapp_style::Styleable::selected_style(p, style));
        self
    }

    /// Style the dropdown panel, as on [`MenuButton::menu_panel_style`].
    pub fn menu_panel_style(mut self, style: SurfaceStyle) -> Self {
        self.disclosure = self.disclosure.map(|menu| menu.menu_panel_style(style));
        self
    }

    /// Style resting dropdown rows, as on [`MenuButton::menu_row_style`].
    pub fn menu_row_style(mut self, style: InkSurfaceStyle) -> Self {
        self.disclosure = self.disclosure.map(|menu| menu.menu_row_style(style));
        self
    }

    /// Style highlighted dropdown rows, as on [`MenuButton::menu_row_highlighted_style`].
    /// Takes an [`InkStateStyle`](openapp_widget::InkStateStyle) — no type
    /// size.
    pub fn menu_row_highlighted_style(mut self, style: openapp_widget::InkStateStyle) -> Self {
        self.disclosure = self
            .disclosure
            .map(|menu| menu.menu_row_highlighted_style(style));
        self
    }

    /// Style dropdown separators, as on [`MenuButton::menu_separator_style`].
    pub fn menu_separator_style(mut self, style: HairlineStyle) -> Self {
        self.disclosure = self.disclosure.map(|menu| menu.menu_separator_style(style));
        self
    }

    /// Set the shared disabled state (static or reactive). A disabled
    /// SplitButton dims its pill AND both halves refuse their action. Consuming
    /// -self builder.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        let disabled = disabled.into();
        self.primary = self.primary.map(|p| p.disabled(disabled.clone()));
        self.disclosure = self.disclosure.map(|m| m.disabled(disabled.clone()));
        self.is_disabled = disabled;
        self
    }

    /// Name the DISCLOSURE (caret) half for assistive tech. Defaults to the
    /// catalog's `split-button-show-options` ("Show options"), live. A live
    /// string is read at every publish. Forwarded to the caret's
    /// `Accessible::accessibility_label`. Consuming-self builder.
    pub fn menu_accessibility_label(mut self, name: impl Into<MaybeSignal<String>>) -> Self {
        let name = name.into();
        self.disclosure = self.disclosure.map(|m| m.accessibility_label(name));
        self
    }

    /// The registered child ids in flex order (`[primary?, divider?,
    /// disclosure?]`), filtering the pre-registration `None`s.
    fn child_ids(&self) -> Vec<WidgetId> {
        [self.primary_id, self.divider_id, self.disclosure_id]
            .into_iter()
            .flatten()
            .collect()
    }
}

/// Shorthand free fn — equivalent to [`SplitButton::new`] (the house free-fn
/// constructor convention beside `menu_button` / `toggle_button`).
pub fn split_button(
    state: impl Into<openapp_signals::SignalBinding<bool>>,
    menu: MenuDef,
) -> SplitButton {
    let state = state.into();

    SplitButton::new(state, menu)
}

impl Renderable for SplitButton {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The wrapper paints ONLY the unifying pill (background + optional
        // border); the two buttons AND the middle `Divider` child are painted
        // OVER it by the runtime's `paint_subtree` recursion (the buttons'
        // chromeless transparent base lets the pill show through, and the
        // Divider child self-paints the 1px separator at its own committed
        // bounds — the wrapper can NOT read child bounds during paint, so the
        // divider is a real flex child, not hand-drawn here). The OR'd state
        // sources include the wrapper's DISABLED bit, so a disabled flip
        // re-dims the pill.
        let states = self.resolved_states();
        // The stock pill. It is the control's only silhouette (its fill is the
        // surface it usually sits on): THE derived border ink, never the
        // inherited text ink. A `.style(..)` base slot overlays it per field —
        // a flat split button spells `border: Some(Border::NONE)`.
        let fallback = pill_pack(ctx.app_theme());
        let computed = resolve_style_slots(
            &ctx.theme,
            &self.slots,
            &fallback,
            AccessibilityPreferences::default(),
            states.states(), // A SplitButton has no persistent ON state of its own.
        );
        {
            // THE resolved-surface sequence: fill, the state wash over it, then
            // the border band — the same three ops this body spelled by hand
            // (card `w3-13`).
            openapp_widget::paint_resolved_surface(
                ctx,
                bounds,
                computed.corner_radius,
                &openapp_widget::ResolvedSurface::of(&computed, ctx.app_theme()),
            );
        }
    }
}

/// `SplitButton` adopts the shared [`Styleable`] surface for its PILL chrome —
/// `.style()` / `.hover_style()` / … write the wrapper's one [`StyleSlots`]
/// carrier. (The primary's selected affordance is the domain-named
/// [`SplitButton::primary_selected_style`], forwarded to the inner `ToggleButton`.)
impl Styleable for SplitButton {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        // Its pill fill, border band and corner radius, in every
        // pseudo-state; no padding, shadow or ring of its own (its halves
        // carry the focus rings).
        matches!(
            target,
            StyleTarget::Background
                | StyleTarget::Border
                | StyleTarget::CornerRadius
                | StyleTarget::Hover
                | StyleTarget::Focus
                | StyleTarget::Active
                | StyleTarget::Disabled
        )
    }
}

impl Sizable for SplitButton {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders. The SplitButton publishes no node of
/// its own, so its declaration is written onto the PRIMARY half when the
/// halves are adopted: `.accessibility_label("List")` names the primary
/// (overriding its default, the menu's label), `.accessibility_role(..)`
/// re-roles it, and `.accessibility_hidden()` silences BOTH halves. Name the
/// caret half with [`SplitButton::menu_accessibility_label`].
///
/// Hiding both halves is deliberate, and it is the one place where
/// [`accessibility_hidden`](Accessible::accessibility_hidden) reaches arena
/// children. Suppression does not cascade from a container to the controls
/// inside it; a split button is not a container but one control in two
/// parts, so hiding it hides the control, primary and caret alike.
impl Accessible for SplitButton {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for SplitButton {
    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }
    // Card `w3-03`: this node's state-rung opacity — its declaration over the
    // SAME pill pack and the SAME union of its halves' states its paint
    // resolves — for the runtime's state layer.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        _state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        let states = self.resolved_states();
        crate::pseudo_state_paint::state_opacity_of(&self.slots, &pill_pack(theme), states.states())
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_ids());
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        // Adopt the children into the arena IN FLEX ORDER (primary → divider →
        // disclosure) — each gets its OWN paint id + a11y node + event routing
        // (the click-split + two-node a11y come from here). Children-before-
        // parents: the drain fires during THIS SplitButton's own `insert_dyn`.
        if let Some(mut primary) = self.primary.take() {
            // The wrapper's declaration names, re-roles or hides the primary.
            self.ax.declare_onto(primary.ax_decl_mut());
            let (id, _handle) = arena.insert_dyn(Box::new(primary));
            self.primary_id = Some(id);
        }
        // The 1px separator between the halves is a REAL, self-painting flex
        // child (`Divider` — a11y-transparent by default, so it adds no AT
        // node). Built here (it holds no reactive state and needs no build
        // scope); its `measure_context` reports a 0-height max-content so it
        // never inflates the pill's intrinsic height, taking its height from the
        // `AlignItems::Center → Stretch` cross-stretch at solve time.
        // Stock rule ink (THE derived rule color of the theme in scope),
        // trimmed `DIVIDER_INSET` from the top and bottom of its vertical run.
        let divider = divider_vertical().rule_style(HairlineStyle::new().inset(DIVIDER_INSET));
        let (did, _handle) = arena.insert_dyn(Box::new(divider));
        self.divider_id = Some(did);
        if let Some(mut disclosure) = self.disclosure.take() {
            // A hidden SplitButton silences its caret half too.
            disclosure.ax_decl_mut().hidden |= self.ax.hidden;
            let (id, _handle) = arena.insert_dyn(Box::new(disclosure));
            self.disclosure_id = Some(id);
        }
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let arena = mount.arena();
        let my_id = mount.widget_id();
        let mut sources = Vec::new();
        for id in std::iter::once(my_id).chain(self.child_ids()) {
            if let Some(source) = arena.pseudo_state_source(id) {
                sources.push(source);
            }
        }
        let _ = self.state_sources.set(sources);

        // Child pseudo-state reads must invalidate the complete outer pill,
        // not just the half whose own hover/focus/press pixels changed.
        for child in self.child_ids() {
            arena.register_pseudo_state_paint_dependency(child, my_id);
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        // Symmetric removal (the `FontPicker::forget_child` mirror), guarded on
        // identity so a post-remove `children()` readback drops the stale id.
        if self.primary_id == Some(id) {
            self.primary_id = None;
        }
        if self.divider_id == Some(id) {
            self.divider_id = None;
        }
        if self.disclosure_id == Some(id) {
            self.disclosure_id = None;
        }
    }

    /// The flex-row contribution laying the children side by side (gap 0, no
    /// padding), STRETCHED on the cross axis so the middle `Divider` fills the
    /// pill height (its `measure_context` reports a 0-height max-content — the
    /// pill still hugs the buttons' natural height, and the divider takes that
    /// height via the stretch). `FlexDirection::Row` + `AlignItems::Stretch`.
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::flex(FlexDirection::Row)
                .with_padding(self.content_insets().edges())
                .with_align(AlignItems::Stretch)
                .with_justify(JustifyContent::Start),
        )
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "SplitButton"
    }

    /// **a11y-transparent** (the `FontPicker` / `BadgedWidget` precedent): the
    /// wrapper publishes NO node of its own, so the two children ARE the
    /// accessible surface — the primary announces as a checkable `Button` (its
    /// latch as `checked`), the disclosure as a `Button` with `expanded`.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        None
    }
}
