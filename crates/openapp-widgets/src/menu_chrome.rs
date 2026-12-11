//! The menu family's shared type and chrome resolution point.
//!
//! Three surfaces render menu-shaped chrome: [`Menu`](crate::Menu) (the
//! `Popup<Menu>` body), [`MenuBar`](crate::MenuBar) (the top strip) and
//! [`CommandPalette`](crate::CommandPalette) (the ⌘K overlay). Before this
//! module each of them shaped its text runs at a LITERAL font size — nine
//! copies of `13.0` in `menu_widget.rs`, three of `16.0`/`14.0` in
//! `command_palette.rs`, one `14.0` in `menu_bar.rs` — and `Menu` read the
//! landed `MenuTheme` sub-theme ZERO times. Threading the same magic number
//! through seven call sites is not an SSOT: this module is the ONE place that
//! decides, and every paint site resolves through it.
//!
//! # The type ladder — one RATIO per surface
//!
//! Type size is an INHERITED property, so it reaches every menu surface
//! through the cascade, whose root is built from the app `Theme`
//! ([`openapp_style::ComputedStyle::from_theme`]). Theme intent has therefore
//! already arrived before this module runs. A sub-theme slot carrying an
//! absolute `font_size` would be a SECOND, competing path whose only distinct
//! power is to override an ancestor that deliberately restyled its subtree —
//! see THE SUB-THEME RULE on [`Theme`]. So no menu surface reads an absolute
//! type slot. Each one binds to a NAMED TYPE-SCALE STEP carried on the cascade
//! ([`openapp_style::ComputedStyle::type_scale`]):
//!
//! | surface | named step | at the default cascade |
//! |---|---|---|
//! | `Menu` rows | [`openapp_style::TypeScale::small`] | `13.0`, exactly |
//! | `MenuBar` titles, palette rows | [`openapp_style::TypeScale::body`] (the cascaded band) | `14.0` |
//! | palette search input | [`openapp_style::TypeScale::title`] | `16.0`, exactly |
//!
//! **CARD A5 — the widget-intrinsic RATIO rule (01e5d3267) is SUPERSEDED.**
//! 01e5d3267 retired the `Theme::menu.item.font_size` sub-theme slot and
//! expressed the menu row's smaller ramp as a widget-intrinsic `13/14` RATIO of
//! the cascade — but a ratio hard-codes a design decision in widget code, so
//! *the theme could no longer say menu rows are body-sized* (review flaw #1).
//! A5 replaces the ratio with a read of a NAMED step off the cascade: the STEP
//! VALUE lives in the theme's `type_scale`, and an app rebinds it — bind
//! `small = body` in a `ThemeSpec` and menu rows render body-sized; bind a
//! larger `small` and they grow. The two rules do not both stand: a menu
//! surface binds to a token step, it does not carry an intrinsic ratio.
//!
//! [`type_step`] resolves a named step as
//! `cascaded_body × step / type_scale.body`, multiply-before-divide, so the
//! default reproduces the historic absolute EXACTLY — the nine `13.0` literals
//! `menu_widget.rs` restated, the `14.0` in `menu_bar.rs`, the three `16.0`s in
//! `command_palette.rs`. A RAW cascade-font scale (an ancestor
//! `Style { font_size }` overlay, a scaled subtree) moves the numerator without
//! the `body` denominator, so every surface scales PROPORTIONALLY — CARD A4's
//! pitch seam relies on exactly this: the row's laid PITCH follows the same
//! resolved step its painted INK does. Dividing by the cascade's own
//! `type_scale.body` is what lets `small == body` land the row on the body face
//! exactly, at ANY body face — and, as a corollary, a themed `body` step ALONE
//! leaves the `small`/`title` surfaces put (numerator and denominator cancel):
//! the row is the INDEPENDENT `small` token, enlarged by moving `small` (or the
//! whole ramp), not `body`.
//!
//! **Why the ramp must ride the cascade.** The LAYOUT pass sees only the
//! cascade — `Widget::layout_style_resolved` gets a `&ComputedStyle`, never the
//! app `Theme` (CARD A4). Carrying the whole ramp on the cascade is what lets a
//! menu row's PITCH (laid from the cascade) and its INK (painted from the
//! cascade) resolve the SAME named step, so a themed row size cannot lay one
//! band while painting another.
//!
//! The menu-bar titles and the palette's result rows are the BODY step —
//! TRIGGER-band type, the exact face `MenuButton::trigger_font_size` already
//! resolves from the cascade — so binding them to the row's `small` step would
//! silently shrink every app's menu bar.
//!
//! The one thing still ABOVE the cascade is a per-instance **widget
//! property**: `MenuButton`'s own `Style` slot (the ladder). `Menu`
//! has no such builder, so its rows bind to the `small` step, full stop.
//!
//! # What the sub-theme slots govern
//!
//! Like [`openapp_style::DialogTheme`]'s `base` slot (which honours
//! `background` + `shadow` and nothing else), each `MenuTheme` slot honours a
//! DOCUMENTED subset:
//!
//! - `item` — `color` (row foreground), `background` (an opt-in resting row
//!   fill; `None`, the default, leaves rows transparent over the panel
//!   surface). NOT `font_size` — see the ladder above.
//! - `item_highlighted` — `background` (the highlight wash), `color` (the
//!   highlighted row's foreground; `None` inherits `item`'s) and
//!   `corner_radius` (the radius of BOTH row-band fills — one radius, so a
//!   row does not change shape on hover).
//! - `separator` — `background` (the hairline ink).
//! - `panel` — `background` (the panel surface; `None` routes through the
//!   opaque-surface legibility floor), `border`, `corner_radius`, `shadow`.
//!
//! Panel padding and border reservations share `panel_box_insets` across layout,
//! row placement, picking, clipping and submenu anchors. Defaults remain vertical
//! breathing room plus the token pack's border; explicit padding is supported.

use openapp_geo::space::{Committed, Rect as SpaceRect};
type Rect = SpaceRect<Committed>;
use openapp_paint::{solid_of, Color, Paint, Shadow, Stroke};
use openapp_style::{Border, BorderStyle, ComputedStyle, Theme};
use openapp_widget::PaintCtx;

// ─── Chrome metrics ────────────────────────────────────────────────────

/// The menu panel's vertical content inset in logical pixels — the breathing
/// room a native NSMenu leaves above its first row and below its last.
///
/// **Vertical only, by design.** A menu row's highlight is full-bleed (it
/// spans the panel width, NSMenu convention), so the label column, the
/// trailing accelerator column and [`crate::Menu::row_anchor_rect`]'s
/// full-width band contract are all untouched by this inset.
///
/// The stock value is `defaults::menu_panel_padding_y` over the covering
/// cascade's spacing ramp; a panel `padding` override replaces it. The owning `Menu`
/// stamps it (`Menu::panel_pad_y`) and threads the SAME value through EVERY
/// geometry path (`Renderable::layout`, `Widget::layout_style`'s `min_height`,
/// `taffy_style_contribution`'s padding, the inline paint loop, `row_at`,
/// `row_anchor_rect` and the submenu cascade anchor), so layout, paint,
/// hit-testing and the AT row bounds cannot disagree about it.
pub(crate) fn panel_insets(pad_y: f32) -> openapp_geo::ContentInsets {
    openapp_geo::ContentInsets::new(openapp_geo::Insets::symmetric(pad_y, 0.0))
}

// ─── The Menu's one style storage (styleable-adoption family 4) ───────────

/// **The `Menu`'s stock pack** — the token defaults its one slot stack
/// resolves over: the base slot is the
/// PANEL — `defaults::menu_panel` with the fallbacks the panel always had (the
/// opaque-surface legibility floor, the rule hairline, `radius.lg`,
/// `elevation.menu`), the vertical breathing room as its padding, and the
/// resting row ink as its `color`; `selected` is the HIGHLIGHTED row
/// (`defaults::menu_row(theme, true)` — the selection pair),
/// its row radius stated so the panel's radius never leaks into a row band;
/// `disabled` is the one dim. A menu row is the pointer AND keyboard target, so
/// the highlight IS the pointer rung: there is no separate hover / active one.
pub(crate) fn menu_slots(app: &Theme, pad_y: f32) -> openapp_style::StyleSlots {
    let panel = openapp_style::defaults::menu_panel(app);
    let row = openapp_style::defaults::menu_row(app, false);
    let highlighted = openapp_style::defaults::menu_row(app, true);
    let mut base = openapp_style::Style::default()
        .with_background(panel.background.unwrap_or_else(|| {
            openapp_style::Background::from(crate::surface_fallback::opaque_surface_or_floor(app))
        }))
        .with_border(panel.border.unwrap_or(Border::new(
            Stroke::default().width,
            BorderStyle::Solid,
            openapp_style::defaults::rule(app),
        )))
        .with_corner_radius(
            panel
                .corner_radius
                .map(|r| r.resolve(&app.radius))
                .unwrap_or(app.radius.lg),
        )
        .with_shadow(panel.shadow.unwrap_or_else(|| app.elevation.menu.into()))
        .with_padding(panel_insets(pad_y).edges());
    base.color = row.color;
    let row_radius = highlighted
        .corner_radius
        .map_or(0.0, |r| r.resolve(&app.radius));
    openapp_style::StyleSlots::default()
        .with_base(base)
        .with_selected(highlighted.with_corner_radius(row_radius))
        .with_disabled(openapp_style::defaults::disabled_slot(app))
}

/// A popup PANEL part (`MenuButton::menu_panel_style`) as the menu's base-slot
/// declaration — field for field.
pub(crate) fn panel_props(part: &openapp_widget::SurfaceStyle) -> openapp_style::StyleProps {
    let mut props = openapp_style::StyleProps::default();
    props.background = part.background.clone();
    props.border = part.border.clone();
    props.corner_radius = part
        .corner_radius
        .clone()
        .map(|radius| radius.map(Into::into));
    props.shadow = part.shadow.clone();
    props.padding = part.padding.clone();
    props
}

/// A HIGHLIGHTED-row part (`MenuButton::menu_row_highlighted_style`) as the
/// menu's `selected`-slot declaration — its fill, ink and row radius.
pub(crate) fn highlight_props(part: &openapp_widget::InkStateStyle) -> openapp_style::StyleProps {
    let mut props = openapp_style::StyleProps::default();
    props.background = part.surface.background.clone();
    props.color = part.color.clone();
    props.corner_radius = part
        .surface
        .corner_radius
        .clone()
        .map(|radius| radius.map(Into::into));
    props
}

/// The GEOMETRY half of [`menu_slots`] — the panel's border band and padding,
/// with no theme in hand (the layout pass sees only the cascade). The border
/// width and padding here are the SAME values `menu_slots` states.
pub(crate) fn menu_layout_slots(pad_y: f32) -> openapp_style::StyleSlots {
    openapp_style::StyleSlots::default().with_base(
        openapp_style::Style::default()
            .with_border(Border::new(
                openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH,
                BorderStyle::Solid,
                Color::default(),
            ))
            .with_padding(panel_insets(pad_y).edges()),
    )
}

/// **The panel's box insets from the menu's one slot stack** — its declared
/// border band and padding over [`menu_layout_slots`], through the resolver
/// (never a slot field). Layout, row placement, picking, clipping and the
/// submenu / MenuButton anchors all read this ONE value.
pub(crate) fn menu_panel_box_insets(
    cascade: &crate::typography::BoxCascade,
    slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
    pad_y: f32,
) -> openapp_geo::BoxInsets {
    cascade.box_insets(slots, &menu_layout_slots(pad_y))
}

/// **A disabled row's ink**: `ink` multiplied by THE disabled
/// token, `defaults::disabled_opacity`. A menu row has no arena node, so the
/// runtime's disabled layer never sees it; the SAME token reaches its ink
/// here. At the stock `0.5` an opaque ink lands on alpha 128 — the retired
/// constant, byte for byte.
pub(crate) fn disabled_ink(theme: &openapp_style::Theme, ink: Color) -> Color {
    openapp_paint::with_opacity(ink, openapp_style::defaults::disabled_opacity(theme))
}

#[cfg(test)]
use crate::typography::{type_step, TYPE_SIZE_FLOOR};

// ─── The type ladder ───────────────────────────────────────────────────

/// **The `Menu` body's type size — the ONE decision every menu row's text run
/// resolves through** (label, accelerator, `✓` gutter, submenu title,
/// disabled label, registry-resolved `Command` title), for measure AND paint
/// (a typed part is read by measure and paint alike). The row
/// PART's size when it sets one, else the NAMED [`openapp_style::TypeScale::small`]
/// step (the NSMenu ramp, `13.0` by default) over the cascade, resolved through
/// [`type_step`], under the reading scale — resolved ONCE through the one part
/// door ([`crate::typography::part_font_size`]). The leaf layout, the
/// paint band pitch, the geometry preparation, every `MenuRow` sizing path and
/// [`MenuRowStyle`] read it, so the band a row is laid out in and the face it
/// paints can never disagree.
///
/// The step: a raw cascade-font scale (an ancestor `Style { font_size }`
/// overlay, a scaled subtree) moves it proportionally, while the THEME owns its
/// VALUE — an app that binds `small = body` makes menu rows body-sized (CARD
/// A5); a themed `body` step ALONE does not move the row. No `Theme` argument
/// and no widget-intrinsic ratio (/ 01e5d3267 / A5 — see the module
/// docs). A menu panel is a typographic root (rule 2), so the cascade it reads
/// here starts from the body of the theme in scope, not the trigger's size.
///
/// At the stock cascade, with no part and the reading scale at 1, this is
/// byte-identically the historic `13`.
pub(crate) fn menu_row_type(row: &openapp_widget::InkSurfaceStyle, cascade: &ComputedStyle) -> f32 {
    crate::typography::part_font_size(cascade, cascade.type_scale.small, |step| {
        row.resolve_font_size(step, &cascade.type_scale)
    })
}

/// **A label-bearing menu row's pitch**: the one row type
/// ([`menu_row_type`], through the same part door) × the cascade's density
/// (`openapp_style::defaults::row_pitch`; Small 13 → 23 at regular). The leaf
/// layout, the paint bands, the geometry preparation and every `MenuRow`
/// sizing path read it, so the band and the face move together.
pub(crate) fn menu_row_pitch(
    row: &openapp_widget::InkSurfaceStyle,
    cascade: &ComputedStyle,
) -> f32 {
    crate::typography::row(
        cascade,
        cascade.type_scale.small,
        crate::typography::RowType::Part(row),
    )
    .pitch
}

/// **The menu-family BAND type size** — menu-bar titles and command-palette
/// result rows: the cascaded [`ComputedStyle::font_size`] (`14.0` by default,
/// byte-identical to the retired literals), i.e. the BODY step, so a
/// `with_theme` scope or a themed body face moves them. It is also the
/// SANITIZED cascaded body every named step in this module scales (see
/// [`crate::typography::TYPE_SIZE_FLOOR`] / [`crate::typography::type_step`]).
pub(crate) fn menu_band_font_size(cascade: &ComputedStyle) -> f32 {
    crate::typography::font_size(cascade, cascade.type_scale.body, None)
}

/// **The command palette's search-input type size** — the NAMED
/// [`openapp_style::TypeScale::title`] step (`16.0` by default: the exact value
/// the three retired `16.0` literals — query draw, caret measure, caret rule
/// height — each restated independently), resolved through [`crate::typography::font_size`] so it
/// tracks the cascade and the theme owns its value.
pub(crate) fn palette_search_font_size(cascade: &ComputedStyle) -> f32 {
    crate::typography::font_size(cascade, cascade.type_scale.title, None)
}

// ─── Resolved row appearance ───────────────────────────────────────────

/// Every appearance value one menu row needs, resolved ONCE per paint from
/// the resolved app [`Theme`]'s `menu` sub-theme over the cascade.
///
/// Built by the `Menu` body's inline (detached) row loop AND by each
/// `MenuRow` arena child, so the two paint paths cannot drift.
pub(crate) struct MenuRowStyle {
    /// The type size every run in this row shapes at.
    pub(crate) font_size: f32,
    /// Resting row foreground — `menu.item.color`, else the cascade's.
    pub(crate) fg: Color,
    /// Highlighted row foreground — `menu.item_highlighted.color`, else
    /// [`Self::fg`] (today's behaviour: the highlight tints the fill only).
    pub(crate) highlighted_fg: Color,
    /// Opt-in resting row fill — `menu.item.background`. `None` (the
    /// shipped default) leaves rows transparent over the panel surface.
    pub(crate) resting_fill: Option<Paint>,
    /// Corner radius of BOTH row-band fills — the resting fill AND the
    /// highlight wash — sourced from `menu.item_highlighted.corner_radius`,
    /// else `0.0` (the square fill the earlier body drew).
    ///
    /// **One radius on purpose.** A row must not change SHAPE when the
    /// pointer enters it, exactly as it must not change SIZE (which is why
    /// the type ramp is read from `item` and never from `item_highlighted`).
    /// Reading the radius from the HIGHLIGHT slot rather than the resting one
    /// is deliberate: the wash is the fill a rounded row is actually visible
    /// as, so that is where a consumer reaches for it.
    pub(crate) row_fill_radius: f32,
    /// The separator hairline ink — `menu.separator.background`, else the
    /// derived `fg @ 64`.
    pub(crate) separator_ink: Color,
    /// The separator hairline THICKNESS in logical px. Default `1.0`; a
    /// `separator_style.thickness` override replaces it. Consumed by the
    /// separator paint (`menu_widget.rs`).
    pub(crate) separator_thickness: f32,
    /// The separator hairline INSET from each row edge in logical px.
    /// Default: the stock pack `defaults::menu_separator_inset` over the
    /// cascade's spacing ramp (`8.0` at the stock
    /// ramp — the rule spans `width - 16`); a `separator_style.inset` override
    /// replaces it.
    pub(crate) separator_inset: f32,
    /// The row's horizontal padding — before the check gutter on the leading
    /// edge, after the accelerator column on the trailing edge — the stock pack
    /// `defaults::menu_row_padding_x` over the cascade's ramp.
    pub(crate) row_pad_x: f32,
}

/// The menu-separator thickness, the default the
/// HAIRLINE `separator_style` resolves over (a hairline: geometry, not
/// spacing). The separator INSET default is the spacing pack
/// `defaults::menu_separator_inset`.
pub(crate) const MENU_SEPARATOR_THICKNESS: f32 = 1.0;

impl MenuRowStyle {
    /// The pure token-default resolution (no PART overrides), split out so it is
    /// exercisable without a `PaintCtx` and so [`Self::resolve_with`] — the
    /// SINGLE construction site both menu paint paths call — layers the
    /// overrides over ONE base.
    fn from_parts(app: &Theme, cascade: &ComputedStyle) -> Self {
        // CARD B1 — the menu's resting-row / highlighted-row / separator styles
        // are the token-driven default packs, resolved on read from the app
        // theme's tokens by `openapp_style::defaults` (byte-identical to the
        // retired `MenuTheme` slots at the stock token sets).
        let item = openapp_style::defaults::menu_row(app, false);
        let item_highlighted = openapp_style::defaults::menu_row(app, true);
        let separator = openapp_style::defaults::menu_separator(app);
        // The pack's ink is a DECLARATION; the chrome holds resolved colours,
        // so it resolves here against the app theme it was handed.
        let fg = item
            .color
            .map_or_else(|| cascade.ink(app), |c| c.resolve(app));
        Self {
            font_size: menu_row_type(&openapp_widget::InkSurfaceStyle::new(), cascade),
            fg,
            highlighted_fg: item_highlighted.color.map_or(fg, |c| c.resolve(app)),
            resting_fill: item.background.as_ref().map(|b| b.resolve(app)),
            row_fill_radius: item_highlighted
                .corner_radius
                .map_or(0.0, |r| r.resolve(&app.radius)),
            // hairline-parts — the separator is a RULE: its stock ink is THE
            // derived rule color (`on_background` @ the rule token), reached
            // through the menu's separator pack.
            separator_ink: separator
                .background
                .as_ref()
                .and_then(|b| solid_of(&b.resolve(app)))
                .unwrap_or_else(|| openapp_style::defaults::rule(app)),
            separator_thickness: MENU_SEPARATOR_THICKNESS,
            separator_inset: openapp_style::defaults::menu_separator_inset(&cascade.spacing),
            row_pad_x: openapp_style::defaults::menu_row_padding_x(&cascade.spacing),
        }
    }

    /// **CARD B6 — resolve with the menu's PART overrides layered on top.**
    /// Builds the token defaults ([`Self::from_parts`]) then applies the
    /// resting-row / highlighted-row [`InkSurfaceStyle`] and separator
    /// [`HairlineStyle`] overrides, each `override > default`. With all-unset
    /// overrides this is byte-identical to the bare [`Self::from_parts`] token
    /// default — the identity the B6 witnesses pin. The row
    /// `background`/`color`/`font_size` and the
    /// separator `color`/`thickness`/`inset` are the honoured fields (the ones
    /// the menu row + separator paint actually consume today).
    pub(crate) fn resolve_with(
        ctx: &PaintCtx<'_>,
        row: &openapp_widget::InkSurfaceStyle,
        highlighted: &ComputedStyle,
        separator: &openapp_widget::HairlineStyle,
    ) -> Self {
        let mut s = Self::from_parts(ctx.app_theme(), &ctx.theme);
        // Resting row (INK SURFACE).
        s.fg = row.resolve_color(s.fg, ctx.app_theme());
        s.font_size = menu_row_type(row, &ctx.theme);
        if let Some(bg) = row.surface.background.as_ref() {
            s.resting_fill = Some(bg.get().resolve(ctx.app_theme()));
        }
        // The highlighted row — the menu's `selected` slot over the stock
        // pack, resolved by the one resolver (styleable-adoption family 4).
        s.highlighted_fg = highlighted.ink(ctx.app_theme());
        s.row_fill_radius = Some(highlighted.corner_radius)
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(0.0);
        // Separator (HAIRLINE).
        s.separator_ink = separator.resolve_color(s.separator_ink, ctx.app_theme());
        s.separator_thickness = separator.resolve_thickness(s.separator_thickness);
        s.separator_inset = separator.resolve_inset(s.separator_inset);
        s
    }

    /// This row's ink, given whether it is the highlighted row.
    pub(crate) fn ink(&self, highlighted: bool) -> Color {
        if highlighted {
            self.highlighted_fg
        } else {
            self.fg
        }
    }

    /// Paint the row's opt-in resting fill at `bounds` — a no-op under the
    /// shipped default (`item.background == None`). The highlight is the
    /// item paint door's, over it.
    pub(crate) fn paint_resting_fill(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        if let Some(fill) = &self.resting_fill {
            let fill = fill.clone();
            self.fill(ctx, bounds, &fill);
        }
    }

    /// Rounded or square fill, per [`Self::row_fill_radius`]. Square goes
    /// through `fill_rect` so the DEFAULT op stream is byte-identical to the
    /// earlier body (a `fill_rrect` with radius 0 is a different recorded op).
    fn fill(&self, ctx: &mut PaintCtx<'_>, bounds: Rect, paint: &Paint) {
        if self.row_fill_radius > 0.0 {
            ctx.painter.fill_rrect(bounds, self.row_fill_radius, paint);
        } else {
            ctx.painter.fill_rect(bounds, paint);
        }
    }
}

// ─── Resolved panel chrome ─────────────────────────────────────────────

/// The menu panel's own chrome, resolved ONCE per paint from
/// `Theme::menu.panel` over the cascade.
pub(crate) struct MenuPanelStyle {
    /// The panel surface fill — `panel.background`, else the cascaded
    /// surface routed through the opaque legibility floor (the earlier
    /// behaviour, preserved for the `.no_theme()` / unseeded-cascade world).
    pub(crate) fill: Paint,
    /// Corner radius — `panel.corner_radius`, else the theme's `radius.lg`
    /// (the step the built-in themes carry, so a hand-built theme rounds
    /// identically and a moved ramp moves the panel).
    pub(crate) corner_radius: f32,
    /// The hairline border — `panel.border`, else the derived `fg @ 64`
    /// 1px hairline the earlier body stroked. `Border::NONE` (or any
    /// zero-width / zero-alpha border) suppresses it.
    pub(crate) border: openapp_style::ResolvedBorder,
    /// The drop shadow — `panel.shadow`, else [`openapp_style::palette::MENU_PANEL_SHADOW`]
    /// (parity with `DialogTheme`'s absent-slot fallback). `None` here means
    /// "nothing to draw": a zero-alpha themed shadow is normalized away at
    /// resolve time so the paint path has no second visibility branch.
    pub(crate) shadow: Option<Shadow>,
}

impl MenuPanelStyle {
    /// **The panel chrome of a resolved look** (styleable-adoption family 4) —
    /// the menu's base slot over [`menu_slots`], through the one resolver. A
    /// zero-alpha / non-finite shadow normalizes to "nothing to draw", so the
    /// paint body keeps its single visibility branch.
    pub(crate) fn of_look(look: &ComputedStyle, app: &Theme) -> Self {
        Self {
            fill: look.fill(app),
            corner_radius: look.corner_radius,
            border: look.border(app),
            shadow: Some(look.shadow(app))
                .filter(|s: &Shadow| s.color.a() != 0 && s.blur.is_finite() && s.blur >= 0.0),
        }
    }

    pub(crate) fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        let surface = openapp_widget::ResolvedSurface::new(
            self.fill.clone(),
            openapp_widget::ResolvedSurface::NO_WASH,
            self.border.clone(),
            self.shadow.unwrap_or(Shadow::NONE),
        );
        openapp_widget::paint_resolved_surface(ctx, bounds, self.corner_radius, &surface);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **Every ratio reproduces its historic absolute EXACTLY** at the default
    /// cascade — the nine `13.0` row literals, the `14.0` band literal and the
    /// three `16.0` search literals the SSOT retired.
    ///
    /// `f32` equality is deliberate, not sloppy: the whole point of the
    /// multiply-before-divide integer form is that these are exact, so an
    /// epsilon comparison would hide the very defect the arm exists to catch
    /// (writing `x * (13.0/14.0)` instead of `(x * 13.0)/14.0`).
    #[test]
    fn default_cascade_resolves_the_historic_type_sizes_exactly() {
        let cascade = ComputedStyle::root_default();
        assert_eq!(type_step(&cascade, cascade.type_scale.small), 13.0);
        assert_eq!(menu_band_font_size(&cascade), 14.0);
        assert_eq!(palette_search_font_size(&cascade), 16.0);
    }

    /// **The named steps SCALE with a raw cascade-font scale** — a doubled
    /// cascaded font (an ancestor `Style { font_size }` overlay / a scaled
    /// subtree, the numerator with no matching `body`-denominator move) resolves
    /// every surface at `2×`, so the family's type relationships survive it (CARD
    /// A4's pitch seam depends on this). A themed `body` token ALONE is a
    /// different channel — it moves numerator AND denominator together and so
    /// leaves the `small`/`title` steps put (pinned in the sibling
    /// `behav_subtheme_rule_inherited_type_is_a_cascade_ratio`).
    #[test]
    fn every_surface_scales_with_the_cascade() {
        let mut doubled = ComputedStyle::root_default();
        doubled.font_size *= 2.0;
        assert_eq!(type_step(&doubled, doubled.type_scale.small), 26.0);
        assert_eq!(menu_band_font_size(&doubled), 28.0);
        assert_eq!(palette_search_font_size(&doubled), 32.0);
    }

    /// A hand-built cascade carrying a hostile `font_size` cannot make a paint
    /// site shape at `NaN` / `0` (public surface hardened, not just
    /// documented) — and the fallback is the DEFAULT menu, because
    /// [`TYPE_SIZE_FLOOR`] substitutes for the broken CASCADE (the body face),
    /// never for an already-ratioed row size.
    #[test]
    fn a_hostile_cascade_renders_the_default_menu_instead_of_shaping_at_zero() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -12.0] {
            let mut hostile = ComputedStyle::root_default();
            hostile.font_size = bad;
            assert_eq!(menu_band_font_size(&hostile), TYPE_SIZE_FLOOR);
            assert_eq!(
                type_step(&hostile, hostile.type_scale.small),
                13.0,
                "a {bad} cascade must land on the DEFAULT row size, not on a \
                 ratio of the floor"
            );
            assert_eq!(palette_search_font_size(&hostile), 16.0);
        }
    }

    /// **CARD A5 — the menu row binds to the `small` TOKEN, the palette search
    /// to `title`.** The resolution point reads the NAMED step off the cascade's
    /// `type_scale`, so an app rebinds the step and the surface follows: binding
    /// `small = body` resolves the row at the body face EXACTLY (the capability
    /// review flaw #1 said the widget-intrinsic `13/14` ratio had lost), and a
    /// larger `small` grows it CONTINUOUSLY — proving a token read, not a
    /// `small == body` special case. Each surface reads its OWN step.
    ///
    /// Teeth: against the retired constant ratio, `small = body` resolved the
    /// row at `body × 13/14`, strictly under body.
    #[test]
    fn menu_surfaces_bind_to_named_type_scale_steps() {
        let body = ComputedStyle::root_default().type_scale.body;

        // small == body ⇒ row is body-sized, exactly.
        let mut small_is_body = ComputedStyle::root_default();
        small_is_body.type_scale.small = body;
        assert_eq!(
            type_step(&small_is_body, small_is_body.type_scale.small),
            body
        );

        // a larger small ⇒ the row grows continuously past body.
        let mut small_large = ComputedStyle::root_default();
        small_large.type_scale.small = body + 6.0;
        assert!(type_step(&small_large, small_large.type_scale.small) > body);

        // title == body ⇒ the palette search is body-sized, exactly.
        let mut title_is_body = ComputedStyle::root_default();
        title_is_body.type_scale.title = body;
        assert_eq!(palette_search_font_size(&title_is_body), body);

        // Cross-independence: rebinding `small` must NOT move the body band, and
        // rebinding `title` must NOT move the row — each surface reads its OWN
        // named step.
        assert_eq!(menu_band_font_size(&small_is_body), body);
        assert_eq!(
            type_step(&title_is_body, title_is_body.type_scale.small),
            13.0
        );
    }

    /// A hostile `type_scale` step / body reference cannot make a paint site
    /// shape at `NaN` / `0` — the ramp read is sanitized at its point of USE, so
    /// a hand-built theme lands on a body-sized (or default) surface rather than
    /// shaping at zero. The public surface is hardened, not merely documented.
    #[test]
    fn a_hostile_type_scale_falls_back_rather_than_shaping_at_zero() {
        let body = ComputedStyle::root_default().type_scale.body;
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -9.0] {
            // A hostile `small` step falls back to the body reference.
            let mut hostile_step = ComputedStyle::root_default();
            hostile_step.type_scale.small = bad;
            assert_eq!(
                type_step(&hostile_step, hostile_step.type_scale.small),
                body,
                "a {bad} small step must land on the body face, not shape at zero"
            );
            // A hostile body reference falls back to TYPE_SIZE_FLOOR (== body),
            // so the default `small` still resolves the historic 13.
            let mut hostile_body = ComputedStyle::root_default();
            hostile_body.type_scale.body = bad;
            assert_eq!(
                type_step(&hostile_body, hostile_body.type_scale.small),
                13.0,
                "a {bad} body reference must land on the DEFAULT row size"
            );
        }
    }

    /// **No menu surface reads a type size off a default pack.** CARD B1: the
    /// menu row style is the token-driven `defaults::menu_row` pack, which
    /// carries NO `font_size` (an INHERITED property is resolved as a named
    /// type-scale step off the cascade, never off a slot — THE SUB-THEME RULE).
    /// The resolved row `font_size` is therefore purely the cascade step (`type_step` over `small`)
    /// of the cascade, independent of the theme. A regression that reintroduced
    /// a slot-carried size (the second, cascade-overriding path) would trip this.
    #[test]
    fn the_default_pack_carries_no_type_size_and_the_row_reads_the_cascade() {
        let cascade = ComputedStyle::root_default();
        for base in [Theme::light(), Theme::dark()] {
            assert_eq!(
                openapp_style::defaults::menu_row(&base, false).font_size,
                None,
                "an INHERITED property does not belong in a default menu-row pack"
            );
            assert_eq!(
                openapp_style::defaults::menu_row(&base, true).font_size,
                None,
                "nor in the highlighted-row pack"
            );
            assert_eq!(
                MenuRowStyle::from_parts(&base, &cascade).font_size,
                type_step(&cascade, cascade.type_scale.small),
                "the row size is the cascade's named step, not a theme slot"
            );
        }
    }

    /// The shipped defaults reproduce the earlier row rendering — no resting
    /// fill, a square highlight, the derived hairline alphas — except the
    /// highlight itself, which is the SELECTION pair.
    #[test]
    fn shipped_defaults_preserve_the_historic_row_rendering() {
        let cascade = ComputedStyle::root_default();
        let s = MenuRowStyle::from_parts(&Theme::light(), &cascade);
        assert!(s.resting_fill.is_none(), "rows draw no resting fill today");
        assert_eq!(
            s.row_fill_radius, 0.0,
            "the row-band fills are square today"
        );
        assert_eq!(
            s.fg,
            cascade.ink(&Theme::light()),
            "the row ink is the cascade foreground"
        );
        assert_eq!(
            s.highlighted_fg,
            Theme::light().on_selection,
            "the highlighted row is the selection pair: its label inks `on_selection`"
        );
        let selected = menu_slots(&Theme::light(), 0.0)
            .selected
            .expect("a selected slot");
        assert!(
            matches!(selected.background.map(|b| b.resolve(&Theme::light())), Some(Paint::Solid(c)) if c == Theme::light().selection),
            "the highlighted row fills with the `selection` role"
        );
    }
}
