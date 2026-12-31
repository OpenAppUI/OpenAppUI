//! [`Menu`] — the in-canvas menu-body widget. The `W` in
//! [`Popup<Menu>`](openapp_widget::Popup).
//!
//! # `Popup<Menu>` is the canonical menu-dropdown shape
//!
//! Every popup-shaped surface instantiates `Popup<W>`. Two consumer
//! instantiations:
//!
//! - `Popup<openapp_widgets::Menu>` — the dropdown opened from a
//!   [`MenuBar`] top-level click OR from a right-click ContextMenu.
//! - `Popup<openapp_widgets::MenuBar>` — the in-canvas menu-bar fallback
//!   when `MenuPolicy::Drawn` is active.
//!
//! # Context-menu integration
//!
//! A [`crate::WidgetContextMenu`] policy returns this canonical Menu. The shared
//! presenter routes its rows through native realization or [`context_popup`],
//! the in-canvas Popup primitive anchored at the receiving-window press.
//!
//! The framework wires submenu cascading: hovering or clicking a
//! [`MenuItem::Submenu`] row (and ArrowRight / Enter on a highlighted
//! one) opens the child menu as a nested `Popup<Menu>` anchored at the
//! row's right edge — see [`Menu::open_submenu`] for the stack
//! management contract (dedup, swap, whole-chain cascade dismissal,
//! ArrowLeft close).

mod menu_width;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Alignment, Insets, Point, Size};
use openapp_paint::{
    Color, Paint, ParagraphPlacement as _, PathBuilder, Stroke, StrokeCap, StrokeJoin, TextBox,
};
use openapp_platform::{EventResult, Key, Modifiers, Shortcut, UiEvent};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{EffectHandle, ReadSignal, Signal};
use openapp_style::{StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_widget::{
    EventCtx, HairlineStyle, InkSurfaceStyle, PaintCtx, Popup, Renderable, Widget,
};

/// In-canvas menu-body widget. The `W` in
/// [`Popup<Menu>`](openapp_widget::Popup).
///
/// Renders items vertically inside the popup's bounds; clicking an
/// [`MenuItem::Action`](openapp_platform_services::MenuItem::Action)
/// invokes its callback.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct Menu {
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    length_context: crate::typography::BoxCascade,
    sizing: openapp_widget::LayoutStyle,
    /// **The drop shadow the panel LAST cast.** `paint_overflow` runs
    /// before the next paint and must reserve the damage margin for the shadow
    /// this menu really draws (the theme's `elevation.menu`, or a consumer's
    /// `panel_style.shadow(..)`), not for the palette default a retired const
    /// was derived from. Written once per paint from the resolved chrome.
    painted_panel_shadow: Cell<openapp_paint::Shadow>,
    /// The panel's vertical padding, stamped from the covering cascade's
    /// spacing ramp (`defaults::menu_panel_padding_y`)
    /// by `layout_style_resolved`, layout, geometry preparation and paint, so
    /// every geometry path — including the cascade-less hit-test, taffy
    /// contribution, mapping and the MenuButton anchor bridge — reads ONE value.
    panel_pad_y: Rc<Cell<f32>>,
    /// The items rendered inside the menu body, in display order.
    items: Vec<MenuItem>,
    /// **The menu's ONE highlight** — the row index Enter activates and the
    /// `selected` slot paints, or `None` before the first arrow / hover. Two
    /// producers move it: the KEYS through [`Self::cursor`]
    /// (a `RowCursor` over the selectable rows), and the POINTER through
    /// the runtime — the menu's item host declares it as the cursor the pointer
    /// moves (`ItemHost::moves_cursor`), so hovering a row highlights it and a
    /// pointer that leaves the rows takes back the highlight it set (NSMenu).
    ///
    /// **bughunt-58 (#11) — REACTIVE.** `Menu::paint` reads it via `.get()`,
    /// so a write repaints the menu (and republishes its AX items).
    cursor_row: Signal<Option<usize>>,
    /// The keyboard half of the highlight: the row controller over the
    /// selectable rows, publishing into [`Self::cursor_row`] (no wrap — NSMenu
    /// clamps).
    cursor: crate::row_cursor::RowCursor<'static, usize>,
    /// The rows' pointer state — written by the RUNTIME through the menu's item
    /// host (`MountCtx::item_host`): the selectable row under
    /// the pointer and the row a held press is on.
    item_pointer: openapp_widget::ItemPointerState<usize>,
    /// Read-only framework layout bounds shared by interaction and rendering.
    layout_bounds: Rc<openapp_widget::GeometryBounds>,
    /// Prepared label-row pitch; a single signal keeps submenu
    /// anchors reactive.
    row_pitch: Signal<f32>,

    /// **The PARTS axis.** Per-part overrides for the four menu parts,
    /// each defaulting to the all-unset identity so an un-styled menu paints
    /// exactly its token defaults.
    /// `row_style` is the resting row INK SURFACE; `separator_style` is the
    /// separator HAIRLINE (the panel and the highlighted row are the slots
    /// below). Resolution is `override > token default` (base-only).
    ///
    /// **Reachability.** The panel override flows through
    /// `Menu::paint` (which always paints the panel). The row/separator
    /// overrides flow through BOTH row-paint paths: the DETACHED fallback (a
    /// constructed-but-not-arena-inserted menu — the direct-drive harness) AND
    /// the arena `MenuRow` production path (the menu threads them into each
    /// mounted row via [`Widget::register_children`], and `MenuRow::paint`
    /// resolves through the SAME `MenuRowStyle::resolve_with`). So an override
    /// reaches the real mounted-menu paint. Application code reaches these
    /// builders through `Menu::row_style` / `Menu::separator_style` and
    /// `MenuButton`'s `menu_row_style` / `menu_separator_style` forwards.
    ///
    /// The PANEL and the HIGHLIGHTED row are not
    /// parts — they are the menu's ONE style storage (`slots`, over
    /// [`crate::menu_chrome::menu_slots`]): the base slot is the panel, the
    /// `selected` slot the highlighted row. The resting row and the separator
    /// stay kind-typed parts.
    slots: StyleSlots<StyleProps>,
    /// The storage `.disabled(..)` writes, handed to the
    /// runtime's DISABLED producer.
    is_disabled: openapp_widget::MaybeSignal<bool>,
    /// Resting row INK SURFACE (a part).
    row_style: InkSurfaceStyle,
    /// Separator HAIRLINE (a part).
    separator_style: HairlineStyle,
    /// **Submenu cascade — which row's child submenu is open.**
    /// `None` when no child is mounted. The dedup for hover/click
    /// re-entry (activating the same row while its child is open is a
    /// consumed no-op) AND the swap detector (activating a *different*
    /// submenu row closes the old child before mounting the new one).
    /// Cloned into each mounted child popup's dismiss handler (a
    /// `Signal` is an OWNING handle — a clone shares the SAME cell, it does not
    /// fork it), which clears it ROW-GUARDED (only if it
    /// still names that child's row) when the child dismisses via Esc /
    /// outside-click / programmatic swap — the guard keeps a swap's
    /// fresh marker from being clobbered by the stale child's late
    /// dismissal callback.
    ///
    /// **a11y-menu-rows — REACTIVE (`Signal`, not `Cell`).** Each
    /// [`MenuRow`] arena child's `paint` READS this via `.get()`
    /// (registering a `(row_id, PaintOnly)` edge), so opening/closing a
    /// child submenu repaints the trigger row with the NSMenu
    /// "parent row stays highlighted while its child is open" fill AND —
    /// because the PaintOnly drain also inserts published widgets into
    /// the per-window `ax_dirty_set` — republishes the trigger row's
    /// AX node with a fresh `expanded` state.
    open_child_row: Signal<Option<usize>>,
    /// Submenu hosts are ordinary children; these are identities and open inputs,
    /// not a second popup lifecycle map. Content is materialised by each binding.
    submenu_hosts: Vec<(usize, openapp_geo::WidgetId, Rc<SubmenuBinding>)>,
    /// The active row's stable open binding, shared with the action context.
    /// Sibling replacement closes that binding before opening the next row;
    /// the same controller's within guard ends its descendants.
    open_child_signal: Rc<RefCell<Option<Signal<bool>>>>,
    /// **Submenu cascade — this menu's OWN dismiss signal** when it
    /// is a submenu body (`None` for root menus). ArrowLeft flags it
    /// `false` (the NSMenu "close this level" key) and the runtime's
    /// binding controller dismisses the popup on the next frame.
    /// Set only by [`Self::submenu_body`].
    self_open: Option<Signal<bool>>,
    /// **Close-on-activate binding (the MenuButton contract).** When set
    /// (via [`Self::with_activation_dismiss`]), a SUCCESSFUL item
    /// activation — an enabled `Action` firing (pointer, Enter, or
    /// accelerator), a `Predefined` role dispatch, or a `Command` that
    /// `run_action` actually ran — flags this signal `false`; the popup
    /// bound to it via [`openapp_widget::PopupWhen`] is then
    /// dismissed by the shared binding controller (NSMenu semantics:
    /// selecting an item closes the menu). Opening a `Submenu` row is NOT
    /// an activation and never flips it. INHERITED by submenu bodies
    /// ([`Self::open_submenu`]) so an activation at ANY depth closes the
    /// ROOT popup — the anchor-liveness reconcile then collapses the
    /// orphaned child chain (each child is anchored to its dead parent
    /// menu). Bound by [`crate::MenuButton`] and by
    /// [`context_popup`] (a right-click menu closes after the
    /// command runs); `None` (the default) keeps fire-without-dismiss for
    /// direct `Menu` embedders.
    activation_dismiss: Option<openapp_signals::SignalBinding<bool>>,

    /// **the `MenuButton` highlighted-row-anchor bridge.**
    /// `None` for a plain / hand-built / submenu-body menu; `Some(handle)` only
    /// on the body a `MenuButton` mounts, where
    /// [`crate::MenuButton::build_menu_popup`] wires a `root_effect` that reads
    /// THIS menu's [`Self::cursor_signal`] + [`Self::anchor_geometry_handles`]
    /// and publishes `(row, window-local rect)` into the button's stable
    /// [`highlighted_row_anchor_signal`](crate::MenuButton::highlighted_row_anchor_signal)
    /// surface. The handle is OWNED here so the effect lives exactly as long as
    /// the open menu: dismissing the popup drops the menu, which drops this
    /// handle, which disposes the effect — no per-open leak, no dependence on
    /// the ambient scope at open time (it homes in the never-swept root scope).
    /// Not a `Cell` (no interior mutation) — set once by [`Self::with_anchor_bridge`].
    anchor_bridge: Option<EffectHandle>,

    /// **the pending submenu close-grace one-shot.** When the highlight
    /// leaves a submenu trigger row for a plain sibling while a child is open,
    /// the hover arm arms a [`openapp_widget::timeout`] of the close grace
    /// (the cascade's `dwell.submenu_grace`) whose action flags the live child's
    /// open Signal (the SAME teardown [`Self::open_submenu`]'s
    /// swap uses). The [`openapp_widget::TimerHandle`] is HELD here so the
    /// one-shot stays armed (dropping it cancels): moving back onto the trigger
    /// row, into the child panel, or onto another submenu row drops/replaces it,
    /// so a diagonal move toward the child does not close it (the safe-triangle
    /// grace). A pure timer HANDLE — never read in paint; the child's teardown
    /// (and the trigger row's repaint) rides the `open_child_signal` /
    /// `open_child_row` Signals the action writes. `RefCell` for take/replace of
    /// the non-`Clone` handle.
    close_grace: Rc<RefCell<Option<openapp_widget::TimerHandle>>>,
    /// The dwell scale of the cascade this menu sits
    /// in, stamped by `prepare_geometry`; the submenu close grace is its
    /// `submenu_grace`. A dwell, not motion: reduce motion leaves it alone.
    dwell: Cell<openapp_style::DwellScale>,
}

/// The theme-blind label-row pitch: `type` (the row part over
/// the default row face) at the regular density — the cascade-independent
/// readers' value until a cascade resolves the real one.
fn theme_blind_row_pitch(row_type: f32) -> f32 {
    openapp_style::defaults::row_pitch(row_type, &openapp_style::Density::regular())
}

/// Separator row height in logical pixels — the native compact metric
/// (roughly half an item row; a native NSMenu separator carries only a
/// hairline plus a few px of breathing room, NOT a full item slot). The
/// rule paints centered in this band (`paint_item`), so the dead space
/// above and below the hairline is `(H - 1) / 2 ≈ 5.5px` per side instead
/// of the `~11.5px` a full 24px slot wasted.
const MENU_SEPARATOR_ROW_HEIGHT: f32 = 12.0;

/// **The drawn framework empty state for a dynamic submenu.** When a
/// [`MenuItem::SubmenuDynamic`] row's source signal materialises to zero rows,
/// the cascade shows a single disabled row carrying this label rather than an
/// empty (zero-row) panel: the catalog's `menu-empty-submenu`,
/// resolved when the submenu opens. An app that wants its own wording (e.g.
/// `"No Recent Documents"`) publishes that row in the signal itself — a
/// non-empty vec never reaches this placeholder.
fn menu_dynamic_submenu_empty_label() -> String {
    crate::bundled_i18n::tr!("menu-empty-submenu").into_owned()
}

/// The laid-out height of one menu row, per item type, at a given RESOLVED
/// label-row pitch (`row_pitch` = [`crate::menu_chrome::menu_row_pitch`] of the
/// covering cascade — the row type the label shapes at × the density).
/// A [`MenuItem::Separator`] gets the compact, type-independent
/// [`MENU_SEPARATOR_ROW_HEIGHT`] (a hairline plus fixed breathing room); every
/// label-bearing variant gets `row_pitch`, so the band grows with the type
/// instead of clipping it (CARD A4).
///
/// This is the SINGLE source of truth for per-row extent — the leaf layout, the
/// paint loop, the hit resolution (`row_at`), the submenu cascade anchor, and
/// the registered `MenuRow` layout all resolve their geometry through it at ONE
/// `row_pitch`, so no two paths can disagree about where a row's band begins.
/// The cascade-carrying paths (layout, paint) pass their resolved `row_pitch`;
/// the cascade-less paths (the public `row_anchor_rect`, the pointer hit-test)
/// pass the pitch the last paint recorded (`Menu::row_pitch`), the
/// `layout_bounds` idiom.
fn menu_row_height(item: &MenuItem, row_pitch: f32) -> f32 {
    if item.is_separator() {
        MENU_SEPARATOR_ROW_HEIGHT
    } else {
        row_pitch
    }
}

/// The live geometry handles [`Menu::anchor_geometry_handles`] hands the
/// MenuButton anchor bridge — named, so no caller can take one cell for another.
#[derive(Clone)]
pub(crate) struct MenuAnchorGeometry {
    /// The runtime-committed bounds of the menu (`layout_bounds`).
    pub(crate) paint_bounds: Rc<openapp_widget::GeometryBounds>,
    /// The label-row pitch the last paint recorded.
    pub(crate) row_pitch: Signal<f32>,
    /// The menu's own style slots (the panel's insets resolve from them).
    pub(crate) panel_slots: StyleSlots<StyleProps>,
    /// The panel's vertical padding the last preparation committed.
    pub(crate) panel_pad_y: Rc<Cell<f32>>,
    /// The cascade the panel's box insets resolve against.
    pub(crate) length_context: crate::typography::BoxCascade,
}

pub(crate) fn menu_row_region(
    items: Rc<Vec<MenuItem>>,
    geometry: MenuAnchorGeometry,
    idx: usize,
) -> openapp_widget::PopupRegion {
    let MenuAnchorGeometry {
        paint_bounds,
        row_pitch,
        panel_slots,
        panel_pad_y,
        length_context,
    } = geometry;
    openapp_widget::PopupRegion::new((*paint_bounds).clone(), move |bounds| {
        menu_row_anchor(
            &items,
            bounds,
            row_pitch.get(),
            idx,
            crate::menu_chrome::menu_panel_box_insets(
                &length_context,
                &panel_slots,
                panel_pad_y.get(),
            )
            .combined(),
        )
    })
}

/// **the SSOT row-anchor geometry, cascade-less.**
///
/// Row `idx`'s WINDOW-LOCAL band from a recorded paint (`pb` = the menu's
/// `layout_bounds`) at the recorded label-row pitch (`row_pitch`): `origin =
/// (menu_left, menu_top + panel_inset + Σ heights above idx)`, `size =
/// (menu_width, this row's per-type height)` — the accumulated (post-F3
/// NON-uniform) tops, so a compact separator above the row does not shift it by
/// a full item slot. `None` when `idx` is out of range OR the menu has not
/// painted yet (zero-area recorded bounds — no anchor space to report).
///
/// BOTH the pinned public [`Menu::row_anchor_rect`] (the accessor) AND the
/// [`MenuButton`](crate::MenuButton) highlighted-row-anchor bridge resolve
/// through THIS one function, so the public accessor and the reactive signal
/// can never disagree about a row's band (the SSOT the geometry paths
/// share, reachable off a live-but-moved menu via cloned `Rc<Cell>`
/// geometry handles).
pub(crate) fn menu_row_anchor<S>(
    items: &[MenuItem],
    pb: SpaceRect<S>,
    row_pitch: f32,
    idx: usize,
    insets: openapp_geo::ContentInsets,
) -> Option<SpaceRect<S>> {
    let item = items.get(idx)?;
    // A never-painted menu records a zero-area rect — no anchor space.
    if pb.size.width <= 0.0 || pb.size.height <= 0.0 {
        return None;
    }
    let row_top: f32 = items
        .iter()
        .take(idx)
        .map(|it| menu_row_height(it, row_pitch))
        .sum();
    let content = insets.content_rect(pb);
    let row = SpaceRect {
        origin: SpacePoint::new(
            content.origin.x,
            // GAPS G83 — `row_top` is CONTENT-local; the panel's top content
            // inset converts it to panel/window space, matching the committed
            // `MenuRow` bounds the AT layer reads.
            content.origin.y + row_top,
        ),
        size: Size {
            width: content.size.width,
            height: menu_row_height(item, row_pitch),
        },
    }
    .intersection(content)?;
    // Attachment bands reach the panel edge so a peer popup opens outside
    // the border; visible row placement still uses the inner content band.
    Some(SpaceRect::new(
        pb.origin.x,
        row.origin.y,
        pb.size.width,
        row.size.height,
    ))
}

// Card `padding-defaults`: the leading horizontal padding before the reserved
// check gutter (also the x at which a checked row draws its `✓` glyph) and the
// trailing padding after the right-aligned accelerator column (the retired
// `MENU_ROW_PAD_X` / `MENU_ROW_TRAIL_PAD_X`, both 12) are the row style's
// `row_pad_x` — the stock pack `defaults::menu_row_padding_x` over the cascade.

/// Minimum leading check gutter at the stock row type. Every row reserves
/// the same gutter, whether checked or not, so labels remain column-aligned.
const MENU_CHECK_GUTTER_W: f32 = 14.0;

/// Preserve the stock gutter and reserve each additional logical pixel of
/// the canonical glyph box as the resolved row type grows. This keeps the
/// stock placement exact while retaining check-to-label clearance at larger
/// type sizes; the image itself still uses the shared glyph sizing rule.
fn menu_check_gutter(font_size: f32) -> f32 {
    let extra = crate::glyph_icon::glyph_side(font_size)
        - crate::glyph_icon::glyph_side(openapp_style::MENU_ROW_FONT_SIZE);
    MENU_CHECK_GUTTER_W + openapp_geo::finitize_length(extra)
}

/// Label x-inset: the leading row padding plus the reserved check gutter.
/// Every label-bearing row (Action / Command / Submenu / Disabled /
/// Predefined) draws its label here so the whole menu shares one text
/// column at its resolved row type.
fn menu_label_inset_x(row_pad_x: f32, font_size: f32) -> f32 {
    row_pad_x + menu_check_gutter(font_size)
}

const MENU_CHECK_STROKE_W: f32 = 1.1;
const MENU_CHECK_W_FRAC: f32 = 0.72;
const MENU_CHECK_H_FRAC: f32 = 0.52;
const MENU_CHECK_VERTEX_FRAC: f32 = 0.30;
const MENU_CHECK_LEFT_RISE_FRAC: f32 = 0.16;
const SUBMENU_CHEVRON: openapp_icons::OpenIcon = openapp_icons::OpenIcon::ChevronRight;

/// Draw the canonical check in the reserved leading gutter. Its placement
/// follows direction, but the artwork keeps its orientation. The row supplies
/// its resolved type size and ink, including disabled and selected states.
fn paint_check_gutter(
    owner: &openapp_widget::GeometryBounds,
    ctx: &mut PaintCtx<'_>,
    bounds: SpaceRect<Committed>,
    checked: bool,
    color: Color,
    font_size: f32,
    row_pad_x: f32,
) {
    if !checked {
        return;
    }
    let cx = crate::prepared_paint::place_committed(
        ctx,
        owner,
        owner.is_bound(),
        bounds,
        SpaceRect::new(
            bounds.origin.x + row_pad_x + menu_check_gutter(font_size) / 2.0,
            bounds.origin.y,
            0.0,
            0.0,
        ),
    )
    .origin
    .x;
    // Card `w3-24` — the row pitch is the type × the density, so a pitch can
    // be odd (23 at the stock Small row) and its centre a half pixel. The
    // tick's thin-stroke tuning (above) is for a whole-pixel centre, so snap
    // it: at a half-pixel centre the vertex scanline anti-aliases ~5 px wide.
    let cy = (bounds.origin.y + bounds.size.height / 2.0).round();
    let w = font_size * MENU_CHECK_W_FRAC;
    let h = font_size * MENU_CHECK_H_FRAC;
    let left_x = cx - w / 2.0;
    let right_x = cx + w / 2.0;
    let vertex_x = left_x + w * MENU_CHECK_VERTEX_FRAC;
    let top_y = cy - h / 2.0;
    let bottom_y = cy + h / 2.0;
    let left_y = cy - h * MENU_CHECK_LEFT_RISE_FRAC;
    // Two segments: the short arm from the left tip DOWN to the low vertex,
    // then the long arm UP to the right tip (higher than the left tip). Round
    // cap + join so the arms meet cleanly at the vertex and terminate softly
    // at menu-glyph size — the `paint_submenu_chevron` treatment.
    let check = PathBuilder::new()
        .move_to(SpacePoint::new(left_x, left_y))
        .line_to(SpacePoint::new(vertex_x, bottom_y))
        .line_to(SpacePoint::new(right_x, top_y))
        .build();
    let stroke = Stroke::default()
        .with_width(MENU_CHECK_STROKE_W)
        .with_cap(StrokeCap::Round)
        .with_join(StrokeJoin::Round);
    // w5-74 — a glyph: ink, not a rule.
    ctx.painter
        .stroke_glyph(&check, &Paint::Solid(color), &stroke);
}

/// The existing submenu indicator's center remains 3 px inside the row's
/// trailing padding: the retired path's 1 px clearance + half its 4 px width.
const MENU_CHEVRON_CENTER_INSET: f32 = 3.0;

/// Draw the canonical submenu indicator in the row's resolved ink and type
/// size. Both its placement and its horizontal direction reflect under RTL.
fn paint_submenu_chevron(
    owner: &openapp_widget::GeometryBounds,
    ctx: &mut PaintCtx<'_>,
    bounds: SpaceRect<Committed>,
    color: Color,
    font_size: f32,
    row_pad_x: f32,
) {
    let cx = bounds.origin.x + bounds.size.width - row_pad_x - MENU_CHEVRON_CENTER_INSET;
    let cx = crate::prepared_paint::place_committed(
        ctx,
        owner,
        owner.is_bound(),
        bounds,
        SpaceRect::new(cx, bounds.origin.y, 0.0, 0.0),
    )
    .origin
    .x;
    // Card `w3-24` — snapped to a whole pixel like the check tick: an odd row
    // pitch (the type × the density) would centre the chevron on a half pixel.
    let cy = (bounds.origin.y + bounds.size.height / 2.0).round();
    crate::glyph_icon::draw_glyph_icon(
        ctx.painter,
        ctx.scale_factor,
        SUBMENU_CHEVRON,
        SpacePoint::new(cx, cy),
        crate::glyph_icon::glyph_side(font_size),
        color,
        ctx.direction.is_rtl(),
    );
}

/// styleable-adoption family 4 — THE resolve of a menu's one slot stack over
/// its stock pack, through the one item resolver: `base` is the panel,
/// `selected` the highlighted row. Both row-paint paths call it.
fn menu_looks(
    ctx: &PaintCtx<'_>,
    slots: &StyleSlots<StyleProps>,
    pad_y: f32,
) -> openapp_widget::ItemSurfaces {
    let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
    openapp_widget::ItemSurfaces::resolve(
        &ctx.theme,
        slots,
        &crate::menu_chrome::menu_slots(ctx.app_theme(), pad_y),
        openapp_style::AccessibilityPreferences::default(),
        openapp_style::PseudoStates::new().with_disabled(psr.disabled()),
    )
}

/// styleable-adoption family 4 — the menu's one style storage: the base slot
/// is the PANEL (fill, border, radius, shadow, padding; as `color` the resting
/// row ink), the `selected` slot the HIGHLIGHTED row (fill, ink, the row
/// radius), `disabled` the one dim. The resting row and the separator are the
/// [`Menu::row_style`] / [`Menu::separator_style`] parts. Rejected: `hover`,
/// `active`, `focus` and `outline` — a menu is not focusable, and its
/// highlighted row IS the pointer and keyboard target (the press activates).
impl Styleable for Menu {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        !matches!(
            target,
            StyleTarget::Hover | StyleTarget::Active | StyleTarget::Focus | StyleTarget::Outline
        )
    }
}

/// House free fn — equivalent to [`Menu::new`]. Shipped per the house
/// free-fn convention.
pub fn menu(items: Vec<MenuItem>) -> Menu {
    Menu::new(items)
}

impl Menu {
    fn action_context(&self) -> MenuActionContext {
        MenuActionContext {
            items: Rc::new(self.items.clone()),
            submenus: self
                .submenu_hosts
                .iter()
                .map(|(row, _, binding)| (*row, Rc::clone(binding)))
                .collect(),
            open_child_row: self.open_child_row.clone(),
            open_child_signal: Rc::clone(&self.open_child_signal),
            activation_dismiss: self.activation_dismiss.clone(),
            close_grace: Rc::clone(&self.close_grace),
        }
    }

    fn panel_insets(&self) -> openapp_geo::ContentInsets {
        crate::menu_chrome::menu_panel_box_insets(
            &self.length_context,
            &self.slots,
            self.panel_pad_y.get(),
        )
        .combined()
    }

    /// The panel and the highlighted row, resolved ONCE through the one item
    /// resolver over the stock pack — the ONE decision both row-paint paths
    /// (the detached fallback here, the mounted `MenuRow`) read.
    fn panel_looks(&self, ctx: &PaintCtx<'_>) -> openapp_widget::ItemSurfaces {
        menu_looks(ctx, &self.slots, self.panel_pad_y.get())
    }

    /// Stamp the panel's vertical padding from the covering cascade's ramp.
    fn stamp_panel_pad_y(&self, style: &openapp_style::ComputedStyle) {
        self.panel_pad_y
            .set(openapp_style::defaults::menu_panel_padding_y(
                &style.spacing,
            ));
    }

    /// Construct a [`Menu`] from a vector of [`MenuItem`]s.
    ///
    /// An action row emits its stable identity through its typed event after
    /// checking the current gates. Context defaults use the host's event and
    /// host-owned one-shot edit table; application rows can use a local event.
    pub fn new(items: Vec<MenuItem>) -> Self {
        let cursor_row = Signal::new(None);
        Self {
            ax: openapp_widget::AxDecl::default(),
            length_context: crate::typography::BoxCascade::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            items,
            cursor: crate::row_cursor::RowCursor::from_signal(cursor_row.clone(), false),
            cursor_row,
            item_pointer: openapp_widget::ItemPointerState::new(),
            layout_bounds: Rc::new(openapp_widget::GeometryBounds::default()),
            row_pitch: Signal::new(theme_blind_row_pitch(openapp_style::MENU_ROW_FONT_SIZE)),
            open_child_row: Signal::new(None),
            submenu_hosts: Vec::new(),
            open_child_signal: Rc::new(RefCell::new(None)),
            self_open: None,
            activation_dismiss: None,
            slots: StyleSlots::default(),
            is_disabled: openapp_widget::MaybeSignal::value(false),
            painted_panel_shadow: Cell::new(openapp_paint::Shadow::NONE),
            panel_pad_y: Rc::new(Cell::new(openapp_style::defaults::menu_panel_padding_y(
                &openapp_style::SpacingScale::baseline(),
            ))),
            row_style: InkSurfaceStyle::new(),
            separator_style: HairlineStyle::new(),
            anchor_bridge: None,
            close_grace: Rc::new(RefCell::new(None)),
            dwell: Cell::new(openapp_style::DwellScale::baseline()),
        }
    }

    /// Disable the whole menu: it takes no input and the
    /// runtime dims it in one layer. A single ROW is disabled by its item.
    /// Accepts a static value or a signal.
    pub fn disabled(mut self, disabled: impl Into<openapp_widget::MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// **CARD B6 — style the resting menu ROW.** Takes an [`InkSurfaceStyle`]
    /// (INK SURFACE — a filled box that carries text): `background` (opt-in
    /// resting fill), `color` (row ink), `font_size` (row type). The
    /// HIGHLIGHTED row is the `selected` slot (`.selected_style(..)`).
    pub fn row_style(mut self, style: InkSurfaceStyle) -> Self {
        self.row_style = style;
        self
    }

    /// **CARD B6 — style the menu SEPARATOR.** Takes a [`HairlineStyle`]
    /// (HAIRLINE — `color` / `thickness` / `inset`); a separator is a rule, not
    /// a box, so it cannot be handed a fill or a font.
    pub fn separator_style(mut self, style: HairlineStyle) -> Self {
        self.separator_style = style;
        self
    }

    /// **Submenu cascade — construct the child-menu body for a
    /// [`MenuItem::Submenu`] row.** Identical to [`Self::new`] except the
    /// menu carries its OWN open Signal (`self_open`), the
    /// same signal the parent binds on the child's `Popup<Menu>` — so
    /// ArrowLeft inside the child can flag itself closed through the
    /// shared PopupWhen binding controller.
    fn submenu_body(items: Vec<MenuItem>, self_open: Signal<bool>) -> Self {
        let mut menu = Self::new(items);
        menu.self_open = Some(self_open);
        menu
    }

    /// Is the row at `idx` selectable (an *enabled* `MenuItem::Action`,
    /// a framework `MenuItem::Predefined`, a resolvable-enabled
    /// `MenuItem::Command`, or — cascade — a `MenuItem::Submenu`
    /// trigger)? Separators and disabled rows are skipped by Arrow nav
    /// and hover-highlight.
    ///
    /// Action enablement folds in the reactive `enabled_when`
    /// signal via [`MenuItem::is_enabled`] (`.peek`-free — this runs in
    /// the event path where a stray subscription edge is harmless
    /// because no widget-tracking scope is active).
    fn is_selectable(&self, idx: usize) -> bool {
        // One per-variant rule with the AX items' enablement (card `w6-05b1`):
        // an enabled Action / Command, a Predefined role, a (dynamic) submenu
        // trigger — never a separator or a disabled label.
        self.items.get(idx).is_some_and(menu_item_enabled)
    }

    /// Next selectable row index after `from` (exclusive), or the
    /// first selectable row when `from` is `None`. Returns `None` if no
    /// selectable row exists. Does NOT wrap (macOS NSMenu Arrow nav
    /// clamps at the last item).
    fn next_selectable(&self, from: Option<usize>) -> Option<usize> {
        let start = match from {
            Some(i) => i + 1,
            None => 0,
        };
        (start..self.items.len()).find(|&i| self.is_selectable(i))
    }

    /// **__test-support read of the keyboard-highlight
    /// model state.** Returns the currently highlighted row index (the
    /// observable state the through-runtime witness asserts on after
    /// Arrow nav). `None` before the first Arrow key.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn highlighted_for_test(&self) -> Option<usize> {
        // `.peek()` — a __test-support model read must NOT register a
        // widget-tracking subscription edge (it runs outside paint).
        self.cursor_row.peek()
    }

    /// **__test-support** — bind the committed panel bounds the mounted
    /// runtime publishes at mount, so a direct-drive `handle` dispatch resolves
    /// rows through `layout_bounds` the way the runtime does. Needed because a
    /// popup-owned menu is reached only as `&Menu` (via `Popup::content_as`),
    /// so the `&mut`-taking `bind_geometry` / the testkit's
    /// `prepare_widget_geometry` cannot bind it — `layout_bounds` is a
    /// `Rc<GeometryBounds>` whose `bind` is `&self`. `row_at` needs only the
    /// committed origin/size (the pitch rides the default `row_pitch`), so no
    /// prepared cache is required. The R4 origin-zero `row_at` fallback that
    /// papered over an unprepared menu was removed; this is its detached-fixture
    /// remedy (docs/geometry-implementation-report.md:66-68). The caller
    /// owns `source` (its writable cell) — hold it for the dispatch.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn bind_committed_bounds_for_test(
        &self,
        source: impl Into<openapp_signals::ReadSignal<Option<SpaceRect<Committed>>>>,
    ) {
        self.layout_bounds.bind(source.into());
    }

    /// Activate the highlighted enabled row through the canonical keyed or
    /// registered-command route, mirroring pointer activation.
    fn activate_highlighted(&self, ctx: &mut EventCtx<'_>) -> bool {
        self.cursor_row
            .peek()
            .is_some_and(|row| self.action_context().activate(ctx, row))
    }

    /// **In-menu accelerator-key routing.** A `cmd`/`ctrl`-
    /// modified `KeyDown` whose chord equals an ENABLED row's accelerator
    /// fires that row's action and consumes the event; a non-matching (or
    /// unmodified) chord returns `false` so `Menu::handle` falls through to
    /// the Arrow/Enter model unchanged.
    ///
    /// Mirrors the runtime-level accelerator dispatcher
    /// (`Runtime::try_menu_accelerator`, `runtime.rs`): the same
    /// accelerator-class gate (`cmd || ctrl` only — a bare-key or shift-only
    /// chord must never steal plain typing from a focused editor) and the
    /// same NORMALIZED chord equality (a portable `Shortcut` authored with
    /// only the virtual `accelerator` bit resolves to the platform's primary
    /// modifier before comparison, matching the native NSMenu translation).
    ///
    /// An `Action` emits its id through its typed event; a `Command` invokes
    /// the registry action. Both recheck current gates at activation time.
    /// Host edits run once in the event router before application observers.
    ///
    /// `Predefined` roles are deliberately SKIPPED: their chords (⌘C/⌘V/…)
    /// must keep flowing to the focused widget's own keyboard handling —
    /// consuming them here would break the very editing shortcuts they
    /// represent. (A `Submenu` row carries no accelerator of its own, so it
    /// is likewise not a match target.)
    ///
    /// Returns `true` iff a matching enabled row was found and fired.
    fn try_accelerator<S>(&self, event: &UiEvent<S>) -> bool {
        let UiEvent::KeyDown { key, modifiers, .. } = event else {
            return false;
        };
        // Accelerator-class chords only — never steal plain typing.
        if !modifiers.accelerator_class() {
            return false;
        }
        for item in self.items.iter() {
            // `Predefined` roles are SKIPPED (their ⌘C/⌘V must keep flowing
            // to the focused editor).
            if item.predefined_role().is_some() {
                continue;
            }
            // An `Action` row's own shortcut, a Tier 3a `Command` row's
            // REGISTERED shortcut; every other row carries no accelerator.
            let Some(sc) = item.accelerator() else {
                continue;
            };
            if chord_matches(&sc, key, modifiers) && item.is_enabled() {
                // Fire through the SAME activation the MouseDown / Enter
                // arms use (`MenuItem::activate`, which re-checks the gate
                // at fire time); a fired row dismisses the menu.
                if item.activate() {
                    self.flag_activation_dismiss();
                }
                return true;
            }
        }
        false
    }

    /// The rows' ITEM GEOMETRY at the committed `bounds`:
    /// each row's per-type band (a separator is compact, a label row the
    /// pitch) stacked from the top of the rows region, at the pitch the last
    /// preparation recorded (a hit test holds no cascade) — the ONE recipe the
    /// runtime's pointer resolution, the paint loop and the AX items read.
    fn item_geometry(&self, bounds: SpaceRect<Committed>) -> openapp_widget::ItemGeometry {
        let row_pitch = self.row_pitch.peek();
        let ends: Rc<[f32]> = self
            .items
            .iter()
            .scan(0.0_f32, |bottom, item| {
                *bottom += menu_row_height(item, row_pitch);
                Some(*bottom)
            })
            .collect();
        openapp_widget::ItemGeometry::extents(self.rows_region(bounds).origin.y, ends)
    }

    /// The rows' region in `bounds`' frame: the panel's content rect — inside
    /// its border and its vertical padding (the breathing band above
    /// row 0 belongs to no row).
    fn rows_region<S>(&self, bounds: SpaceRect<S>) -> SpaceRect<S> {
        self.panel_insets().content_rect(bounds)
    }

    /// Whether the window point `pos` lies over the rows region — any row,
    /// enabled or not (the cascade's close grace: a pointer on a plain or
    /// disabled sibling is still inside the menu; one past the rows reached
    /// the child panel). Loud in debug if the menu was never prepared.
    fn over_rows(&self, pos: &SpacePoint<Committed>) -> bool {
        let pb = self.layout_bounds.require_prepared();
        let local = self.layout_bounds.to_local(*pos);
        let panel = SpaceRect::<Local> {
            origin: SpacePoint::ZERO,
            size: pb.size,
        };
        pb.size.width > 0.0 && pb.size.height > 0.0 && self.rows_region(panel).contains(local)
    }

    /// CONTENT-local `y` of row `idx`'s TOP edge = Σ the heights of the rows
    /// above it (per item type). "Content-local" = relative to the first
    /// row's top, i.e. the panel's top edge PLUS
    /// the panel's vertical padding (`Menu::panel_pad_y`); every caller adds the inset
    /// at the point it converts to panel/window space.
    /// Total laid-out height of the menu body = Σ every row's per-type
    /// height at the RESOLVED label-row pitch (`row_pitch`), so the leaf `layout` extent
    /// grows with the cascaded type (CARD A4). Drives the leaf `layout` extent.
    fn total_row_height(&self, row_pitch: f32) -> f32 {
        self.items
            .iter()
            .map(|it| menu_row_height(it, row_pitch))
            .sum()
    }

    fn preferred_width(&self, cascade: &openapp_style::ComputedStyle) -> f32 {
        self.content_width(cascade)
    }

    /// Declare the stock 200px floor and one-row height without shaping text.
    /// The existing native measure callback owns content-dependent dimensions;
    /// Taffy applies these declarations and caller-supplied constraints. A caller-supplied
    /// `LayoutStyle` wins (the `Some`-gated fields below only fill `None` slots).
    fn menu_layout_style(&self, row_pitch: f32) -> openapp_widget::LayoutStyle {
        let mut style = openapp_widget::Sizable::into_layout_style(self);
        // The stock width is a floor; the leaf measures its actual labels.
        if style.width.is_none() && style.min_width.is_none() {
            style.min_width = Some(openapp_style::Dimension::Px(200.0));
        }
        if style.min_height.is_none() {
            // GAPS G83 — one row PLUS the panel's content inset on both
            // vertical edges (the `Renderable::layout` floor, mirrored).
            style.min_height = Some(openapp_style::Dimension::Px(
                row_pitch + self.panel_insets().vertical(),
            ));
        }
        style
    }

    /// **Submenu cascade — open `def` as a child `Popup<Menu>`
    /// anchored at row `row`'s right edge.**
    ///
    /// The child is a fresh [`Menu`] over `def.items`, mounted DETACHED on
    /// the runtime popup stack via [`openapp_widget::PopupWhen`] (the
    /// `Popup<Menu>` shape — the same canonical mount the
    /// ContextMenu / find-bar / command-palette consumers use). Anchoring
    /// is pixel-exact from the parent's recorded paint geometry:
    /// `AtPoint(parent.right, parent.top + row_top(row))` — where `row_top`
    /// accumulates the per-type heights of the rows above the trigger, so a
    /// compact separator above it does not shift the child —
    /// the child's top edge aligns with its trigger row's top, its left
    /// edge with the parent menu's right edge (NSMenu cascade placement;
    /// `resolve_anchor` clamps into the viewport at the window edge).
    ///
    /// # Stack management
    ///
    /// - **Dedup** — activating the row whose child is already open is a
    ///   consumed no-op (`open_child_row` guard).
    /// - **Swap** — activating a different submenu row closes the stale open
    ///   Signal. The controller ends that popup by id, while its descendants
    ///   follow their real parent guard. The replacement has its own binding.
    /// - **Cascade** — every ending resets this level's open Signal. Descendant
    ///   within guards close with it; the row-guarded ending callback preserves
    ///   the marker of any newer sibling replacement.
    /// - **Keyboard** — `via_keyboard` pre-seeds the child's highlight on
    ///   its first selectable row (NSMenu selects the first item when a
    ///   submenu opens from Right/Enter; a hover/click open starts
    ///   unhighlighted).
    ///
    /// Esc / outside-click dismissal of each level is owned by the
    /// `Popup<Menu>` primitive's dispatch arm, exactly as for the root
    /// menu (one dismiss path) — one level per gesture, with the
    /// cascade collapsing that level's descendants in the same frame.
    ///
    /// **a [`MenuItem::SubmenuDynamic`] row** materialises
    /// the CURRENT rows through the ONE shared reader
    /// [`MenuItem::submenu_dynamic_items`](openapp_platform_services::MenuItem::submenu_dynamic_items)
    /// — the same function the native NSMenu rebuild effect reads — so the
    /// drawn strip's cascade reflects the live signal rather than a snapshot
    /// baked at menu-construction time. An EMPTY row source cascades the
    /// framework's own disabled placeholder (so the trigger opens a legible
    /// "nothing here" panel rather than a zero-height cascade).
    ///
    /// # Materialised at cascade-open
    ///
    /// The rows are read when the submenu OPENS. A `set()` while this submenu is
    /// already open does not re-materialise the OPEN drawn panel in place (an
    /// open popup body is not rebuilt in place, and the `dynamic`/`for_each`
    /// wrappers cannot serve as the popup-body keyboard-route target). Because a menu is a transient popup
    /// rebuilt per open, the next open reflects the latest `set()`.
    fn open_submenu(&self, _ctx: &mut EventCtx<'_>, row: usize, via_keyboard: bool) {
        self.action_context().open_submenu_row(row, via_keyboard);
    }

    /// **arm the submenu close-grace one-shot.** Schedules the live
    /// child's teardown one close grace — the cascade's
    /// [`openapp_style::DwellScale::submenu_grace`] — from now on the framework
    /// timer registry ([`openapp_widget::timeout`], so it fast-forwards under
    /// `HeadlessHarness::advance` and never reads wall time). The action flags
    /// the live child's open Signal (the SAME teardown
    /// [`Self::open_submenu`]'s swap uses) and clears the trigger-row marker so
    /// the parent row repaints without the "child open" fill. The returned
    /// handle is HELD in [`Self::close_grace`] so the
    /// one-shot stays armed until it fires or is cancelled; re-arming while one
    /// is pending replaces it (drop cancels the previous). No-op when no child
    /// is open. Reactive by design — the action writes Signals; it is not a
    /// close callback.
    fn arm_child_close_grace(&self) {
        if self.child_open_row().is_none() {
            return;
        }
        // Owning handles into the action: the child's dismiss slot (Rc-shared)
        // and the trigger-row marker (a Signal clone is an owning handle).
        let open_child_signal = self.open_child_signal.clone();
        let open_child_row = self.open_child_row.clone();
        let dwell = self.dwell.get();
        let grace = dwell.submenu_grace;
        let handle = openapp_widget::timeout(grace, move || {
            if let Some(stale) = open_child_signal.borrow_mut().take() {
                stale.set(false);
            }
            open_child_row.set_if_changed(None);
        });
        *self.close_grace.borrow_mut() = Some(handle);
    }

    /// **cancel a pending submenu close-grace one-shot** (dropping the
    /// handle disarms it). Called when the reach toward the child succeeds
    /// (moving into the child panel) or is abandoned in favour of another
    /// submenu (see [`Self::open_submenu`]). Idempotent.
    fn cancel_child_close_grace(&self) {
        self.close_grace.borrow_mut().take();
    }

    /// Construct a [`Menu`] from a [`MenuDef`] (reads `def.items`).
    // AP#11: convenience constructor for MenuDef→Menu rehydration; consumed by the menu-button dropdown body (menu_button.rs).
    pub fn from_def(def: MenuDef) -> Self {
        // Trigger-derived a11y name: the `MenuDef` label is the SAME string the
        // `MenuButton` / `MenuBar` trigger announces, so the open menu's
        // container node is identified to AT with the menu it belongs to (an
        // constant empty label leaves it unnamed — the historic structural
        // shape). The name is the label itself, live (w5-160): the menu's node
        // follows a live language change with its trigger.
        let unnamed = def.label.as_static().is_some_and(|label| label.is_empty());
        let menu = Self::new(def.items);
        if unnamed {
            menu
        } else {
            openapp_widget::Accessible::accessibility_label(menu, def.label)
        }
    }

    /// Bind the close-on-activate signal (see the `activation_dismiss`
    /// field doc): a successful item activation flags `open` false, and a
    /// popup bound to the SAME signal via
    /// [`openapp_widget::PopupWhen`] dismisses on the
    /// shared binding controller. The [`crate::MenuButton`]
    /// consumer; the context presenter uses the same activation channel.
    pub fn with_activation_dismiss(
        mut self,
        open: impl Into<openapp_signals::SignalBinding<bool>>,
    ) -> Self {
        self.activation_dismiss = Some(open.into());
        self
    }

    /// Flag the close-on-activate binding after a successful activation
    /// (no-op when unbound). One flip site funnel so the pointer, Enter,
    /// and accelerator activation arms cannot drift.
    /// Whether row `row`'s child submenu is open (NSMenu: its trigger row
    /// stays lit, its AX node reads expanded). `tracked` reads through
    /// `.get()` — paint's subscription, so the row repaints on close — or
    /// `.peek()` (the AX items, published outside any tracking scope).
    fn child_open_at(&self, row: usize, tracked: bool) -> bool {
        let read = |s: &Signal<Option<usize>>| if tracked { s.get() } else { s.peek() };
        read(&self.open_child_row) == Some(row)
            && self
                .open_child_signal
                .borrow()
                .as_ref()
                .is_some_and(|open| if tracked { open.get() } else { open.peek() })
    }

    /// The row whose submenu is CURRENTLY open — derived liveness:
    /// `open_child_row` names the row that last opened a child, and
    /// the child's own two-way open flag says whether it is still mounted
    /// (the runtime writes it `false` synchronously on every dismissal path),
    /// so no dismiss closure has to reset the row.
    fn child_open_row(&self) -> Option<usize> {
        let live = self
            .open_child_signal
            .borrow()
            .as_ref()
            .is_some_and(|open| open.peek());
        if live {
            self.open_child_row.peek()
        } else {
            None
        }
    }

    fn flag_activation_dismiss(&self) {
        if let Some(open) = &self.activation_dismiss {
            open.set(false);
        }
    }

    /// Read the menu's item slice.
    pub fn items(&self) -> &[MenuItem] {
        &self.items
    }

    /// The menu's cursor — the live highlighted row, which the keys and the
    /// pointer both move. Attach a peer popup through
    /// row_anchor_region(index).
    pub fn cursor_signal(&self) -> ReadSignal<Option<usize>> {
        self.cursor_row.read_only()
    }

    /// **Test-support writer** (owned state goes out read-only).
    /// Production moves the highlight through arrow keys and hover.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_highlighted_for_test(&self, index: Option<usize>) {
        self.cursor_row.set(index);
    }

    /// The row's actual owner-local attachment band, without a native-space claim.
    pub fn row_anchor_rect(&self, idx: usize) -> Option<SpaceRect<Local>> {
        menu_row_anchor(
            &self.items,
            self.layout_bounds.local()?,
            self.row_pitch.get(),
            idx,
            self.panel_insets(),
        )
    }

    /// A live owner-bound region for attaching a peer popup to this row.
    pub fn row_anchor_region(&self, idx: usize) -> Option<openapp_widget::PopupRegion> {
        self.items.get(idx)?;
        Some(menu_row_region(
            Rc::new(self.items.clone()),
            self.anchor_geometry_handles(),
            idx,
        ))
    }

    /// Live prepared-geometry handles for the MenuButton
    /// anchor bridge.** Returns owning clones of the `Rc<Cell>` cells the menu's
    /// the runtime commits bounds and preparation commits row metrics into, so a
    /// bridge effect can compute [`menu_row_anchor`] off a live menu AFTER it is
    /// moved into its `Popup<Menu>`. `pub(crate)`: the app-facing surface is
    /// [`crate::MenuButton::highlighted_row_anchor_signal`], not these raw cells.
    pub(crate) fn anchor_geometry_handles(&self) -> MenuAnchorGeometry {
        MenuAnchorGeometry {
            paint_bounds: self.layout_bounds.clone(),
            row_pitch: self.row_pitch.clone(),
            panel_slots: self.slots.clone(),
            panel_pad_y: Rc::clone(&self.panel_pad_y),
            length_context: self.length_context.clone(),
        }
    }

    /// **own the MenuButton highlighted-row-anchor bridge
    /// effect.** [`crate::MenuButton::build_menu_popup`] mints a `root_effect`
    /// that mirrors this menu's hovered row + its anchor into the button's stable
    /// signal, then hands the handle here so it is disposed when this menu drops
    /// (popup dismissal) — the effect's lifetime is exactly the open menu's, with
    /// no dependence on the ambient scope at open time. `pub(crate)`.
    pub(crate) fn with_anchor_bridge(mut self, bridge: EffectHandle) -> Self {
        self.anchor_bridge = Some(bridge);
        self
    }

    /// A menu opened from the KEYBOARD comes up on its first selectable row
    /// (native: NSMenu / a pop-up button opened with ArrowDown, Space or
    /// Enter), so the next Enter activates it and the next arrow moves from
    /// there; a pointer-opened menu starts with nothing highlighted. The
    /// opener ([`crate::MenuButton`]) calls this for a keyboard open only.
    /// `pub(crate)`.
    pub(crate) fn with_first_row_highlighted(self) -> Self {
        if let Some(first) = self.next_selectable(None) {
            self.cursor_row.set_if_changed(Some(first));
        }
        self
    }
}

impl Renderable for Menu {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        self.stamp_panel_pad_y(&ctx.theme);
        // Stamp the per-row pitch from THIS paint's cascade (the c36542dca
        // `last_row_type.set(..)` idiom). b46801d00 moved the `row_pitch` write
        // into `prepare_geometry` only and made `paint` read the cache, so a
        // themed paint that never ran the geometry pass (direct-drive `paint`
        // tests) left `row_pitch` at its default and `row_anchor_rect` /
        // `row_at_local_y` reported the WRONG pitch (behav_a4_menu_pitch,
        // behav_menu_family). Idempotent with the geometry pass under the
        // mounted runtime (same cascade); restores the paint-owns-pitch invariant.
        // CHANGE-GUARDED: `row_pitch` is a `Signal` (never equate-skips), so an
        // unconditional `set` every paint would self-dirty the menu. Under the
        // mounted runtime `prepare_geometry` already set the same value, so this
        // is a no-op there; a direct-drive themed paint updates it once.
        let row_pitch = crate::menu_chrome::menu_row_pitch(&self.row_style, &ctx.theme);
        self.row_pitch.set_if_changed(row_pitch);
        // GAPS G83 — the panel chrome (drop shadow → rounded surface fill →
        // hairline border) resolved ONCE from `Theme::menu.panel` over the
        // cascade. D9 BINDING is intact inside the resolver: an absent
        // `panel.background` still routes the theme's `surface` role through
        // the shared `opaque_surface_or_floor` guard, so an alpha-0 `surface`
        // token keeps the opaque legibility floor instead of rendering
        // see-through (the `seam_menu_panel_opaque_under_default_theme`
        // ship-gate).
        let looks = self.panel_looks(ctx);
        let panel_chrome =
            crate::menu_chrome::MenuPanelStyle::of_look(&looks.base, ctx.app_theme());
        // w3-02 — remember what was actually cast so the next frame's damage
        // rect reserves for THIS shadow (theme `elevation.menu`, or the
        // consumer's declared `shadow`), not for the palette default.
        self.painted_panel_shadow
            .set(panel_chrome.shadow.unwrap_or(openapp_paint::Shadow::NONE));
        panel_chrome.paint(ctx, bounds);

        // bughunt-58 (#11) — read the highlight via `.get()` so this paint
        // registers a `(menu_id, PaintOnly)` edge: a key or the pointer moving
        // it repaints the menu (and republishes its AX items).
        let highlighted = self.cursor_row.get();

        // GAPS G83 / CARD B6 — every row appearance value (type ramp, ink,
        // resting fill, separator hairline) resolved ONCE from `Theme::menu`
        // over the cascade PLUS this menu's PART overrides; the highlighted row
        // is the menu's `selected` slot (`looks.selected`), painted through the
        // one item paint door.
        let row_style = crate::menu_chrome::MenuRowStyle::resolve_with(
            ctx,
            &self.row_style,
            &looks.selected,
            &self.separator_style,
        );

        // Card `w6-05b1` — the rows ARE the menu's items: their bands come
        // from the ONE item geometry the runtime resolves the pointer through
        // (GAPS G83: below the panel's top content inset), and each row's
        // surface through `paint_item`.
        let content = self.rows_region(bounds);
        let rows = self.item_geometry(bounds);
        ctx.painter.save();
        ctx.painter.clip_rect(content);
        for (idx, item) in self.items.iter().enumerate() {
            let row_bounds = rows.rect_of(idx, content);
            // NSMenu: the highlighted row AND the trigger row of an open child
            // submenu both render highlighted (the child's flag read
            // reactively, so the row repaints on close).
            let lit = highlighted == Some(idx) || self.child_open_at(idx, true);
            // The opt-in resting fill (the row PART) under the item surface.
            row_style.paint_resting_fill(ctx, row_bounds);
            let state = openapp_widget::ItemState::default().with_selected(lit);
            openapp_widget::paint_item(
                ctx,
                row_bounds,
                row_style.row_fill_radius,
                state,
                &looks,
                |ctx| {
                    paint_row_content(
                        &self.layout_bounds,
                        ctx,
                        item,
                        row_bounds,
                        &row_style,
                        row_style.ink(lit),
                    );
                },
            );
        }
        ctx.painter.restore();
    }
}

// A row's widest actual text box plus the same leading/trailing reservations
// its paint spends. The default 200px panel is a floor, never a label clip.
fn menu_item_width(
    item: &MenuItem,
    cascade: &openapp_style::ComputedStyle,
    font: f32,
    pad: f32,
) -> f32 {
    // The row's own answers (api-h2 lane E2): no label (a separator) spends no width.
    let Some(label) = item.label() else {
        return 0.0;
    };
    let (shortcut, side) = (
        item.accelerator(),
        item.is_submenu() || item.is_side_opening(),
    );
    let measure = |text: &str| {
        let paragraph = crate::typography::paragraph(
            cascade,
            crate::typography::MEASURE_FALLBACK,
            text,
            font,
            crate::typography::MEASURE_INK,
        );
        let ink = openapp_paint::Paragraph::ink_bounds(&paragraph);
        measured_width(&paragraph).max(ink.origin.x + ink.size.width)
    };
    let trailing = shortcut.map_or(0.0, |key| measure(&key.to_string()) + pad)
        + if side { font + pad } else { 0.0 };
    menu_label_inset_x(pad, font) + measure(&label) + pad + trailing
}

/// Measured advance width of a laid-out single-line paragraph — its
/// intrinsic width, trailing whitespace included. Replaces the earlier
/// `chars × 8px` approximation so the right-aligned shortcut column is
/// pixel-exact (multi-char keys like `⌘⇧S` and non-8px glyphs measure
/// true instead of drifting with the estimate).
///
/// NOT the end caret's x. That equals the width only for
/// left-to-right text; a right-to-left shortcut ("⌘ح") ends at its LEFT end.
fn measured_width(para: &openapp_text::LaidOutParagraph) -> f32 {
    openapp_paint::Paragraph::intrinsic_size(para).width
}

/// Paint a single menu-item row.
///
/// **one type decision.** `style` carries the ONE resolved type
/// size + separator ink for this menu (`MenuRowStyle`, resolved from
/// `Theme::menu` over the cascade by the caller); `fg_color` is this row's
/// already-resolved ink (resting vs highlighted). Every text run below shapes
/// at `style.font_size` — the nine `13.0` literals this body used to restate
/// are retired.
fn paint_row_content(
    owner: &openapp_widget::GeometryBounds,
    ctx: &mut PaintCtx<'_>,
    item: &MenuItem,
    bounds: SpaceRect<Committed>,
    style: &crate::menu_chrome::MenuRowStyle,
    fg_color: Color,
) {
    // The row's content band. Its vertical insets are ZERO: the row's text is
    // centred in the band by its cap band (w3-06), which is what the retired
    // asymmetric `top: 4.0` fudge was approximating by hand.
    let content = openapp_geo::ContentInsets::new(openapp_geo::Insets {
        left: menu_label_inset_x(style.row_pad_x, style.font_size),
        right: style.row_pad_x,
        top: 0.0,
        bottom: 0.0,
    })
    .content_rect(bounds);

    let content =
        crate::prepared_paint::place_committed(ctx, owner, owner.is_bound(), bounds, content);
    let alignment = if ctx.direction.is_rtl() {
        Alignment::CenterRight
    } else {
        Alignment::CenterLeft
    };

    // api-h2 lane E2 — ONE row painter over `MenuItem`'s own accessors (the
    // variant is read only at home, P1). A separator draws its rule; every
    // other row draws the same parts, each answered by the row itself.
    if item.is_separator() {
        // Horizontal rule centered in the row. The ink is the menu
        // separator pack — THE derived rule color (`defaults::rule`,
        // `on_background` @ the rule token) — not a literal alpha over the
        // row foreground.
        let sep = style.separator_ink;
        // CARD B6 / hairline-parts — thickness + inset come from the
        // resolved HAIRLINE (`separator_style`, defaulting to `1.0` / `8.0`)
        // and the geometry is the kind's ONE rule geometry: trimmed by the
        // inset at both ends, centred in the row, never inverted.
        let sep_rect = HairlineStyle::rule_rect(
            bounds,
            crate::Orientation::Horizontal,
            style.separator_thickness,
            style.separator_inset,
        );
        // Round-to-pixel SNAP (ARCH §7.2 step 4; v0.1 polish): the
        // menu separator is a 1-logical-pixel FILLED hairline whose
        // `y` is offset by `-0.5` and so lands at a fractional device
        // row on most scales. Rule A snapping aligns its near edge to
        // a whole device pixel (live `ctx.scale_factor`) so the rule
        // reads crisp instead of AA-blurred; an empty rule (thickness
        // 0, fully trimmed) paints nothing.
        HairlineStyle::fill_rule(ctx, sep_rect, sep);
        return;
    }
    // A row the drawn strip has no label for paints nothing.
    let Some(label) = item.display_label() else {
        return;
    };
    // Tier-2: `is_enabled()`/`is_checked()` READ the reactive signals HERE —
    // paint runs under `paint_subtree`'s widget-tracking scope, so the reads
    // subscribe this menu and a signal flip repaints the row live. A Tier 3a
    // `Command` row's title, shortcut, enabled AND checkmark come from its
    // registration, read here the same way (an unresolved id is a dimmed
    // `⟨id⟩` diagnostic, never checked). A submenu trigger and a framework
    // role are always enabled; a `Disabled` heading never is.
    let color = if item.is_enabled() {
        fg_color
    } else {
        crate::menu_chrome::disabled_ink(ctx.app_theme(), fg_color)
    };
    // The check icon lives in the reserved leading gutter; the label ALWAYS
    // starts at `menu_label_inset_x`, so a checked row's text stays
    // column-aligned with its unchecked siblings (native NSMenu behaviour)
    // instead of shifting right.
    paint_check_gutter(
        owner,
        ctx,
        bounds,
        item.is_checked(),
        color,
        style.font_size,
        style.row_pad_x,
    );
    let label_para =
        crate::typography::paragraph(&ctx.theme, ctx.direction, &label, style.font_size, color);
    ctx.painter.draw_paragraph(
        &label_para,
        label_para.origin_in(content, TextBox::CapBand, alignment),
    );
    if let Some(sc) = item.accelerator() {
        let sc_text = sc.to_string();
        let sc_para = crate::typography::paragraph(
            &ctx.theme,
            ctx.direction,
            &sc_text,
            style.font_size,
            color,
        );
        // Right-aligned shortcut label — pixel-exact: the laid-out
        // paragraph's measured advance width positions the trailing column
        // flush against the trailing inset. The trailing column is
        // right-aligned on the MEASURED advance (the after-last-glyph caret),
        // which is finer than the reported box; the band gives it its y.
        let sc_w = measured_width(&sc_para);
        let mut sc_origin = sc_para.origin_in(content, TextBox::CapBand, alignment);
        sc_origin.x = crate::prepared_paint::place_committed(
            ctx,
            owner,
            owner.is_bound(),
            content,
            SpaceRect::new(
                content.origin.x + content.size.width
                    - sc_w
                    - if item.is_side_opening() {
                        style.font_size + style.row_pad_x
                    } else {
                        0.0
                    },
                sc_origin.y,
                sc_w,
                0.0,
            ),
        )
        .origin
        .x;
        ctx.painter.draw_paragraph(&sc_para, sc_origin);
    }
    // The cascade chevron: a (dynamic) submenu trigger, and a G92
    // SIDE-OPENING row that cascades an app-owned peer surface (a `Popup<W>`
    // anchored via `MenuButton::highlighted_row_anchor_signal`). The icon is drawn
    // in the row's live `color` (it dims with a disabled row and never
    // shapes a color-emoji glyph — the G66 property). The hover/click/
    // ArrowRight → child Popup<Menu> instantiation (D4 BINDING) is wired in
    // `Menu::handle` / `Menu::open_submenu` (the cascade).
    if item.is_submenu() || item.is_side_opening() {
        paint_submenu_chevron(owner, ctx, bounds, color, style.font_size, style.row_pad_x);
    }
}

/// Stored shortcuts delegate to the one platform-owned matcher.
fn chord_matches(sc: &Shortcut, key: &Key, m: &Modifiers) -> bool {
    sc.matches(
        key,
        *m,
        openapp_geo::Platform::current(),
        openapp_platform::ModifierMatch::Exact,
    )
}

impl openapp_widget::Sizable for Menu {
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
impl openapp_widget::Accessible for Menu {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Menu {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn mapping(&self) -> openapp_widget::Mapping {
        // The clip reads the SAME resolved panel box the layout and paint do
        // (one resolver, over cheap handle clones of the declaration).
        let slots = self.slots.clone();
        let pad_y = Rc::clone(&self.panel_pad_y);
        let length_context = self.length_context.clone();
        openapp_widget::Mapping::new().clip(openapp_widget::MappingValue::computed(move |bounds| {
            let insets =
                crate::menu_chrome::menu_panel_box_insets(&length_context, &slots, pad_y.get());
            Some(openapp_widget::ChildClip::square(
                insets.content_rect(bounds),
            ))
        }))
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.layout_bounds))
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(ctx.theme);
        self.stamp_panel_pad_y(ctx.theme);
        self.dwell.set(ctx.theme.dwell);
        let row_pitch = crate::menu_chrome::menu_row_pitch(&self.row_style, ctx.theme);
        if self.row_pitch.peek() != row_pitch {
            self.row_pitch.set(row_pitch);
        }
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }

    // Card `w3-03`: this node's state-rung opacity over the SAME pack the menu
    // paints with, for the runtime's layer.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &crate::menu_chrome::menu_slots(theme, self.panel_pad_y.get()),
            crate::pseudo_state_paint::selected_states(state, false),
        )
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // A disabled menu takes no input (the Radio / Checkbox gate).
        if self.is_disabled.get() {
            return EventResult::Ignored;
        }
        // v0.1 — Action items invoke their callback on `MouseDown`.
        // The Popup<W> primitive handles dismiss-on-outside-click +
        // dismiss-on-Escape; this body only fires the action.
        //
        // bughunt-58 (#4) — `Menu` is mounted as `Popup<Menu>` at a
        // non-zero anchor and `Popup<W>` forwards events with NO
        // coordinate translation: `pos` is in WINDOW-local space. Map it
        // back into menu-local row space by subtracting the painted
        // `origin` (recorded by `paint` in `layout_bounds`), guarding
        // that the click actually lands inside the painted bounds. Before
        // this fix the body divided the window-local `pos.y` by the row
        // height directly, mis-resolving the row whenever `origin.y != 0`.
        if let UiEvent::MouseDown {
            button: openapp_platform::MouseButton::Left,
            ..
        } = event
        {
            // The pressed row is the ITEM under the press — the runtime
            // resolved it through this menu's item host before this dispatch
            // (card `w6-05b1`; a separator or a disabled row is never an item,
            // so a press on it activates nothing and bubbles).
            let row = self.item_pointer.peek().hovered.unwrap_or(usize::MAX);
            match self.items.get(row) {
                // Cascade — clicking a (dynamic) submenu row opens (or
                // dedup-keeps / swaps to) its child Popup<Menu>, a dynamic
                // one materialising its current rows (G108-W). The gesture is
                // menu-internal: CONSUMED, never passed through to a
                // background widget (ARCH §3.8).
                Some(item) if item.is_submenu() => {
                    self.open_submenu(ctx, row, false);
                    return EventResult::Handled;
                }
                Some(item) if item.is_item() => {
                    // Tier-2: fold in the reactive `enabled_when` signal.
                    if item.is_enabled() {
                        // P4.8.3 — entry-carrier path: if this row carries a
                        // Phase-2 `ContextMenuEntry.action` FnOnce on the
                        // parallel channel, INVOKE it with the live
                        // `&mut EventCtx` (the spec-mandated §3.8/INV3 sink)
                        // instead of the `Fn()` no-op. One-shot: the first
                        // select across any clone of this `Menu` takes the
                        // FnOnce out and runs it; later selects find `None` and
                        // fall through to the `Fn()` fallback (a no-op for
                        // carrier rows).
                        // `from_actions` / raw-`MenuItem` rows: the zero-arg
                        // `Fn()` sink is the canonical path, unchanged.
                        item.activate();
                        self.flag_activation_dismiss();
                        return EventResult::Handled;
                    }
                }
                // Framework-defined rows converge on the shared role queue
                // (drained by `WidgetApp::about_to_wait`), the same sink the
                // native NSMenu target-action uses. Tier 3a registry rows fire
                // `run_action`; a click on an unresolved/disabled registry
                // row is consumed but no-ops (the row renders disabled —
                // and, not having activated, does not close a
                // close-on-activate menu). Both go through
                // `MenuItem::activate`.
                Some(item) if item.predefined_role().is_some() || item.command_id().is_some() => {
                    if item.activate() {
                        self.flag_activation_dismiss();
                    }
                    return EventResult::Handled;
                }
                _ => {}
            }
        }
        // ──────────────────────────────────────────────────────────
        // Submenu cascade — hover semantics (NSMenu-style, minus
        // the open-delay): moving the pointer over a selectable row
        // highlights it (the same reactive `highlighted` signal the
        // keyboard model writes — paint subscribes via `.get()`, so the
        // row repaints live), and hovering a Submenu row opens its
        // child popup (dedup'd per row; hovering a DIFFERENT submenu
        // row swaps — the stale child chain is flagged closed and the
        // runtime's by-id reconcile collapses it next frame). MouseMove
        // is never claimed (`Ignored`): hover is a side-effect, and the
        // event keeps flowing to the runtime's own hover/cursor
        // plumbing (T1 pre-pass) and any sibling consumers.
        //
        // G96 — the child does not stay behind the pointer. Hovering a
        // submenu row opens/swaps to its child immediately (and cancels a
        // pending close, in `open_submenu`); hovering a PLAIN sibling (a
        // command, disabled or separator row) while a child is open arms the
        // close-grace one-shot (the cascade's `dwell.submenu_grace`); a pointer that
        // leaves the parent's rows entirely (into the child panel to the right,
        // the successful reach) cancels a pending close so a diagonal move does
        // not read as leaving. The close is grace-delayed, never same-tick, so
        // the safe-triangle sweep across the siblings below the trigger keeps
        // the child while the reach is in flight.
        // Card `w6-05b1`: the row under the pointer is the runtime's item (it
        // also moved the highlight — `ItemHost::moves_cursor`); this arm only
        // drives the cascade from it.
        if let UiEvent::MouseMove { pos, .. } = event {
            if let Some(row) = self.item_pointer.peek().hovered {
                // A (dynamic, G108-W) submenu row opens/swaps to its cascade,
                // dedup'd per row. A plain sibling row (a command): if a child
                // cascade is open for a DIFFERENT row, the highlight has left
                // the trigger — arm the close grace. Re-arming while one is
                // already pending is harmless (drop cancels the superseded
                // handle); the grace is the single knob.
                if self.items.get(row).is_some_and(MenuItem::is_submenu) {
                    self.open_submenu(ctx, row, false);
                } else {
                    self.arm_child_close_grace();
                }
            } else if self.over_rows(pos) {
                // Over a row that is no item (a disabled row or a separator):
                // still a plain sibling of the trigger — arm the grace.
                self.arm_child_close_grace();
            } else {
                // The pointer left every row of THIS menu — most importantly it
                // moved into the open child panel (anchored at the parent's
                // right edge, outside the rows region). That is the reach
                // succeeding: cancel any pending close so the child is kept.
                self.cancel_child_close_grace();
            }
            return EventResult::Ignored;
        }
        // ──────────────────────────────────────────────────────────
        // **P4.9.7 / menu-5 (D2 Tier-B, GREENLIT fix-with-witness).**
        // Keyboard navigation arms. Pre-P4.9.7 the menu files carried
        // ZERO KeyDown arms (verified grep) — Arrow/Enter did nothing
        // through `Runtime::dispatch_event` even after pal-4 routes the
        // key to the popup body. Reached via the popup-stack
        // non-spatial route (the pal-4 fix) when the menu is mounted as
        // a `Popup<Menu>`.
        //
        //   - ArrowDown: highlight the next *selectable* (enabled
        //     Action) row, clamping at the last (NSMenu semantics).
        //   - ArrowUp: highlight the previous selectable row, clamping
        //     at the first.
        //   - Enter / Space: activate the highlighted row's action (the same
        //     sink the MouseDown arm fires).
        //
        // Esc-close is owned by the `Popup<Menu>` primitive's
        // dispatch arm (`dismiss_on_escape`) — the menu body does NOT
        // claim Esc, so the popup-stack Esc arm dismisses the (sub)menu
        // uniformly with outside-click. This keeps a single dismiss
        // path (D4 BINDING — no parallel dismiss).
        if let UiEvent::KeyDown {
            key,
            modifiers,
            repeat,
            ..
        } = event
        {
            // ARCH §3.8 — in-menu accelerator routing (FIRST, before the
            // Arrow/Enter nav model). A cmd/ctrl-modified chord matching an
            // ENABLED Action/Command row's accelerator fires that row and
            // consumes the event; a non-matching or unmodified chord returns
            // `false` here and falls through to the Arrow/Enter arms below
            // unchanged. `Predefined` roles are skipped inside
            // `try_accelerator` so their ⌘C/⌘V keep flowing to the focused
            // editor. Mirrors `Runtime::try_menu_accelerator` (runtime.rs).
            if self.try_accelerator(event) {
                return EventResult::Handled;
            }
            // Card `w6-05b1` — the keyboard half of the highlight is w3-07's
            // row controller over the selectable rows: arrows by one (NSMenu
            // clamps, no wrap), Page Up / Down and Home / End to the ends.
            // Menu's rule kept: ArrowUp with nothing highlighted seeds the
            // FIRST selectable row (symmetric with ArrowDown). Consumed even
            // at the clamp (the key is not passed on to a background widget
            // while the menu is open).
            // The RowCursor's from-none rule governs (one cursor, one rule).
            if let Some(step) = crate::row_cursor::RowStep::for_key(key, *modifiers, false) {
                let rows = crate::row_cursor::IndexRows(self.items.len());
                let _ = self
                    .cursor
                    .step(&rows, step, self.items.len().max(1), |row| {
                        self.is_selectable(row)
                    });
                return EventResult::Handled;
            }
            match ctx.direction().horizontal_key(key) {
                // The key that opened the menu may still be held: only a fresh
                // press chooses.
                Key::Enter | Key::Space if *repeat => return EventResult::Handled,
                Key::Enter | Key::Space => {
                    if self.activate_highlighted(ctx) {
                        return EventResult::Handled;
                    }
                    // Enter with nothing highlighted is inert; do not
                    // claim it.
                    return EventResult::Ignored;
                }
                // Cascade — ArrowRight opens the highlighted row's
                // submenu (NSMenu). On any other row the key is left
                // un-claimed (the unrelated-key fall-through contract).
                Key::ArrowRight => {
                    // A dynamic submenu (G108-W) materialises its current rows.
                    if let Some(row) = self.cursor_row.peek() {
                        if self.items.get(row).is_some_and(MenuItem::is_submenu) {
                            self.open_submenu(ctx, row, true);
                            return EventResult::Handled;
                        }
                    }
                }
                // Cascade — ArrowLeft closes THIS level when it is
                // a submenu body: flag the own open Signal;
                // the shared binding controller dismisses the
                // popup (the trapping focus scope pops with it, so key
                // routing returns to the parent menu). A ROOT menu
                // leaves the key un-claimed (NSMenu: Left in a context
                // menu's root is inert).
                Key::ArrowLeft => {
                    if let Some(self_open) = &self.self_open {
                        self_open.set(false);
                        return EventResult::Handled;
                    }
                }
                _ => {}
            }
        }
        EventResult::Ignored
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        self.stamp_panel_pad_y(cascade);
        self.menu_layout_style(crate::menu_chrome::menu_row_pitch(&self.row_style, cascade))
            .resolve_spacing(&cascade.spacing)
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.menu_layout_style(theme_blind_row_pitch(self.row_style.resolve_font_size(
            openapp_style::MENU_ROW_FONT_SIZE,
            &openapp_style::TypeScale::baseline(),
        )))
    }

    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        out.extend(self.submenu_hosts.iter().map(|(_, id, _)| *id));
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if !self.submenu_hosts.is_empty() {
            return;
        }
        let parent = self
            .self_open
            .clone()
            .map(openapp_signals::SignalBinding::from)
            .or_else(|| self.activation_dismiss.clone());
        for (row, item) in self.items.iter().enumerate() {
            if !item.is_submenu() {
                continue;
            }
            let binding = Rc::new(SubmenuBinding {
                open: Signal::new(false),
                keyboard: Signal::new(false),
            });
            let build_binding = Rc::clone(&binding);
            let item = item.clone();
            let activation = self.activation_dismiss.clone();
            let slots = self.slots.clone();
            let row_style = self.row_style.clone();
            let separator_style = self.separator_style.clone();
            let region = self
                .row_anchor_region(row)
                .expect("registered submenu row")
                .trailing_point();
            let mut host = openapp_widget::PopupWhen::from_popup(binding.open.clone(), move || {
                let mut rows = item.submenu_items().expect("only submenu rows have a host");
                // An EMPTY dynamic source (G108-W) cascades the framework's
                // disabled placeholder; a static submenu is shown as built.
                if item.submenu_def().is_none() && rows.is_empty() {
                    rows.push(MenuItem::disabled(menu_dynamic_submenu_empty_label()));
                }
                let mut child = Menu::submenu_body(rows, build_binding.open.clone());
                // Submenus are continuations of this menu's explicit parts,
                // including state declarations. Resolve them in the child's own
                // state/theme; never capture a resolved row colour.
                child.slots = slots.clone();
                child.row_style = row_style.clone();
                child.separator_style = separator_style.clone();
                child.activation_dismiss = activation.clone();
                if build_binding.keyboard.peek() {
                    child.cursor_row.set_if_changed(child.next_selectable(None));
                }
                Popup::new(child)
                    .anchor_region(region.clone())
                    .dismiss_on_outside_click(true)
                    .dismiss_on_escape(true)
            });
            if let Some(parent) = &parent {
                host = host.within_read(parent.read_only());
            }
            let id = arena.insert_dyn(Box::new(host)).0;
            self.submenu_hosts.push((row, id, binding));
        }
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.submenu_hosts.retain(|(_, child, _)| *child != id);
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        // Rows are intrinsic content measured by measure_context. Submenu hosts
        // own overlays; their popup bodies do not enlarge this menu's panel.
        Some(openapp_widget::ContentFloor::overlay(std::iter::empty()))
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        (!self.submenu_hosts.is_empty()).then(|| {
            openapp_widget::TaffyStyleContribution::structural(
                openapp_widget::OwnSize::Measured,
                Vec::new(),
            )
        })
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        own: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        (!self.submenu_hosts.is_empty()).then(|| {
            openapp_widget::StructuralPlacement::new(
                self.submenu_hosts
                    .iter()
                    .map(|(_, id, _)| {
                        openapp_widget::StructuralChildPlacement::new(
                            *id,
                            SpaceRect::new(0.0, 0.0, own.width, 0.0),
                        )
                    })
                    .collect(),
            )
        })
    }

    /// a11y-menu-rows — the menu body publishes the `AxRole::Menu`
    /// container node its `MenuRow` children parent under (the publish
    /// walk derives the AX topology from [`Self::children`]). The container
    /// carries an OPTIONAL accessible name (the declared name — explicit via
    /// [`Self::accessibility_label`](openapp_widget::Accessible::accessibility_label) or trigger-derived by [`Self::from_def`]),
    /// so an AT user hears WHICH menu the row list belongs to; `None` (the
    /// historic default) keeps the unnamed structural shape — the rows still
    /// carry the announced item names.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(openapp_widget::AccessibilityNode::new(
            openapp_a11y::AxRole::Menu,
        ))
    }

    /// **the panel's drop shadow paints OUTSIDE `bounds`.**
    ///
    /// `Runtime::compute_damage_set` contributes a dirty widget's RAW bounds
    /// into the partial-repaint multi-clip, so a halo drawn past the border
    /// box would be excluded from the damage clip and left as a stale ghost
    /// (menu opens/closes → an un-erased shadow band). Declare the symmetric
    /// outset that covers the blurred footprint — the same opt-in the
    /// `Dialog` chrome makes for `DIALOG_SHADOW_SOFT`.
    fn paint_overflow(&self) -> Insets {
        // The stock cast is the floor (nothing has painted yet on the frame a
        // menu opens); the shadow the last paint actually cast is unioned on
        // top, so a bigger themed / overridden shadow reserves the room it
        // needs. `shadow_overflow` is the same conservative Gaussian footprint
        // every other surface reserves with.
        openapp_widget::union_overflow(
            openapp_widget::shadow_overflow(openapp_style::palette::MENU_PANEL_SHADOW),
            openapp_widget::shadow_overflow(self.painted_panel_shadow.get()),
        )
    }

    fn type_name(&self) -> &'static str {
        "Menu"
    }

    // w5-82 (rule 2) — an in-canvas menu panel is its own typographic root:
    // its rows start from the body of the theme in scope, so the type size of
    // the control that opened it (a MenuButton / SplitButton trigger, a context
    // menu's field) does not reach them. A row part still sizes them. Declared
    // at mount (the house direction: declarations, not trait hooks).
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.typographic_root();
        // Card `w6-05b1` — the menu is its rows' item host: the runtime
        // resolves the selectable row under the pointer (inside the rows
        // region, through the one item geometry), writes `item_pointer`, and
        // moves the highlight with it (`moves_cursor`: the pointer and the keys
        // share ONE highlight; a pointer that leaves the rows takes back the
        // highlight it set).
        mount.item_host(
            openapp_widget::ItemHost::new(
                &self.item_pointer,
                |menu: &Self| {
                    Rc::new(crate::row_keys::PositionKeys(menu.items.len()))
                        as Rc<dyn openapp_widget::RowKeys<usize>>
                },
                |menu: &Self, bounds| menu.item_geometry(bounds),
            )
            .enabled(|menu: &Self, row: &usize| menu.is_selectable(*row))
            .moves_cursor(&self.cursor_row),
        );
    }

    /// The menu measures its rows: the 200px NSMenu default width (a declared
    /// width wins) and the rows' per-type heights plus the panel chrome, at
    /// least one label row tall — the `Renderable::layout` metrics.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.length_context.capture(theme);
        self.stamp_panel_pad_y(theme);
        let row_pitch = crate::menu_chrome::menu_row_pitch(&self.row_style, theme);
        let chrome_v = self.panel_insets().vertical();
        let height = (self.total_row_height(row_pitch) + chrome_v).max(row_pitch + chrome_v);
        let preferred = self.preferred_width(theme);
        Some(Box::new(move |_input: openapp_widget::MeasureInput| {
            openapp_widget::Measured::new(Size {
                width: preferred,
                height,
            })
            .with_first_baseline(None)
        }))
    }

    /// The menu's rows as accessibility ITEMS under its
    /// `AxRole::Menu` node, through the one door (`items::ax_item`): one per
    /// row, in its place of the set (`position_in_set` / `size_of_set`), a
    /// `MenuItem` (name, live enablement, checkmark, the highlight as
    /// `selected`, a submenu's `expanded`) or a `Separator`. Each item's frame
    /// is its band from the item geometry, in the menu's own box.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        let keys = crate::row_keys::PositionKeys(self.items.len());
        let highlighted = self.cursor_row.peek();
        // The menu's own box at the origin: the item frames are widget-local.
        let own = self
            .layout_bounds
            .local()
            .filter(|b| b.size.width > 0.0 && b.size.height > 0.0)
            .map(|b| SpaceRect::<Committed>::new(0.0, 0.0, b.size.width, b.size.height));
        let rows = own.map(|b| (self.item_geometry(b), self.rows_region(b)));
        let items = self.items.iter().enumerate().filter_map(|(row, item)| {
            let node = menu_row_node(
                item,
                highlighted == Some(row),
                self.child_open_at(row, false),
            )?;
            let rect = rows.as_ref().map(|(geometry, region)| {
                let r = geometry.rect_of(row, *region);
                [r.origin.x, r.origin.y, r.size.width, r.size.height]
            });
            openapp_widget::ax_item(&keys, &row, node, rect)
        });
        Some(openapp_widget::ax_items(&keys, items))
    }

    /// An assistive press on a row item activates it through the menu's ONE
    /// activation path (`MenuActionContext::activate`, the Enter / pointer
    /// sink); a submenu trigger expands (opens its child) and collapses it.
    /// A separator or a disabled row takes no action.
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(key) = target else {
            return openapp_widget::AxActionTable::default();
        };
        let keys = crate::row_keys::PositionKeys(self.items.len());
        let Some((row, _)) = openapp_widget::row_of_ax_key(&keys, key) else {
            return openapp_widget::AxActionTable::default();
        };
        let Some(item) = self.items.get(row) else {
            return openapp_widget::AxActionTable::default();
        };
        if !menu_item_enabled(item) || item.is_separator() {
            return openapp_widget::AxActionTable::default();
        }
        let expanded = menu_row_node(item, false, self.child_open_at(row, false))
            .and_then(|node| node.state.expanded);
        let table = if expanded == Some(true) {
            openapp_widget::AxActionTable::default()
        } else {
            openapp_widget::AxActionTable::default().click(move |ctx| {
                self.action_context().activate(ctx, row);
            })
        };
        match expanded {
            Some(expanded) => table.expansion(expanded, move |action, ctx| match action {
                openapp_a11y::AxExpandAction::Expand => {
                    self.action_context().activate(ctx, row);
                }
                openapp_a11y::AxExpandAction::Collapse => {
                    if let Some(open) = self.open_child_signal.borrow().as_ref() {
                        open.set(false);
                    }
                }
            }),
            None => table,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// MenuActionContext — the menu's one activation path (keys, pointer, AX)
// ─────────────────────────────────────────────────────────────────────────

/// Per-open dispatch data shared by the menu's key/pointer path and its AX rows.
/// Every field is the owner's live handle; geometry and cascade are never frozen.
struct SubmenuBinding {
    open: Signal<bool>,
    keyboard: Signal<bool>,
}
struct MenuActionContext {
    items: Rc<Vec<MenuItem>>,
    submenus: Vec<(usize, Rc<SubmenuBinding>)>,
    open_child_row: Signal<Option<usize>>,
    open_child_signal: Rc<RefCell<Option<Signal<bool>>>>,
    activation_dismiss: Option<openapp_signals::SignalBinding<bool>>,
    close_grace: Rc<RefCell<Option<openapp_widget::TimerHandle>>>,
}
impl MenuActionContext {
    fn cancel_child_close_grace(&self) {
        self.close_grace.borrow_mut().take();
    }
    fn child_open_row(&self) -> Option<usize> {
        self.open_child_signal
            .borrow()
            .as_ref()
            .is_some_and(|open| open.peek())
            .then(|| self.open_child_row.peek())
            .flatten()
    }
    fn flag_activation_dismiss(&self) {
        if let Some(open) = &self.activation_dismiss {
            open.set(false);
        }
    }
    fn activate(&self, _ctx: &mut EventCtx<'_>, row: usize) -> bool {
        // `.peek()` — read in the (non-paint) event-handling path; no
        // subscription edge (mirrors command_palette's `selected_index`).
        let Some(item) = self.items.get(row) else {
            return false;
        };
        // Cascade — Enter on a highlighted (dynamic) submenu row opens the
        // child menu (the same gesture NSMenu maps to Enter and ArrowRight on
        // a submenu item); a dynamic one materialises its current rows.
        if item.is_submenu() {
            self.open_submenu_row(row, true);
            return true;
        }
        // An enabled `Action` row, a framework role (converging on the shared
        // role queue drained by `WidgetApp::about_to_wait`, the sink the
        // native NSMenu target-action uses) and a Tier 3a registry row
        // (`run_action`, which re-checks the gate at fire time) all fire
        // through `MenuItem::activate`.
        let fired = item.activate();
        if fired {
            self.flag_activation_dismiss();
        }
        fired
    }
    fn open_submenu_row(&self, row: usize, via_keyboard: bool) {
        self.cancel_child_close_grace();
        if self.child_open_row() == Some(row) {
            return;
        }
        let Some((_, binding)) = self.submenus.iter().find(|(index, _)| *index == row) else {
            return;
        };
        if let Some(stale) = self.open_child_signal.borrow_mut().take() {
            stale.set(false);
        }
        binding.keyboard.set_if_changed(via_keyboard);
        *self.open_child_signal.borrow_mut() = Some(binding.open.clone());
        self.open_child_row.set(Some(row));
        binding.open.set(true);
    }
}

/// Whether a menu row takes input — the per-variant enablement the menu's
/// selectable walk and its AX items fold in.
fn menu_item_enabled(item: &MenuItem) -> bool {
    // The row's own effective enablement (`MenuItem::is_enabled`): an enabled
    // Action / Command, a Predefined role, a (dynamic, G108-W) submenu
    // trigger — never a separator or a disabled label.
    item.is_enabled()
}

/// One row's accessibility node (published as an ITEM of
/// the menu):
///
/// - `Action` / `Disabled` / `Command` / `Predefined` / `Submenu` →
///   `AxRole::MenuItem`, name = the row's rendered label, with `disabled`
///   mirroring the live enablement, `checked` the reactive checkmark (an
///   [`openapp_widget::AxToggle`], `None` for an uncheckable row), and
///   `selected` the menu's highlight (so VoiceOver tracks arrow navigation).
/// - `Submenu` triggers additionally carry `expanded`: `Some(true)` exactly
///   while their child popup is open (`child_open`).
/// - `Separator` → structural `AxRole::Separator` (as `Divider` publishes)
///   so AT clients skip it by role.
/// - Future `#[non_exhaustive]` variants publish nothing until the widget
///   explicitly opts in (mirrors the paint wildcard).
///
/// `.peek()` where a peek exists; `MenuItem::is_enabled`'s `.get()` reads are
/// non-subscribing here (the publish walk runs outside any tracking scope).
fn menu_row_node(
    item: &MenuItem,
    selected: bool,
    child_open: bool,
) -> Option<openapp_widget::AccessibilityNode> {
    if item.is_separator() {
        return Some(openapp_widget::AccessibilityNode::new(
            openapp_a11y::AxRole::Separator,
        ));
    }
    // The name is the row's shown text (main, PR #154: the mnemonic marker
    // stripped, as paint does); a row with no label publishes nothing.
    let name = item.display_label()?;
    // The checkmark tri-state: `None` for an uncheckable row.
    let checked = item.check_state();
    // `Submenu` / `SubmenuDynamic` triggers carry `expanded` exactly while
    // their child popup is open. G92 — a SIDE-OPENING row is a disclosure
    // trigger too: it publishes the collapsed state (the framework does not
    // own the app's peer popup), never `None` (which would hide the cascade
    // from AT).
    let expanded = if item.is_submenu() {
        Some(child_open)
    } else {
        item.is_side_opening().then_some(false)
    };
    Some(
        openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::MenuItem)
            .with_name(Some(name))
            .with_state(
                openapp_widget::AxState::default()
                    .with_selected(selected)
                    .with_disabled(!menu_item_enabled(item))
                    // Heat 1 / U6-2 — the row's tri-state (`None` = uncheckable) is
                    // the one "is this on" carry, emitted as `toggled` on MenuItem.
                    .with_checked(checked.map(openapp_widget::AxToggle::from))
                    .with_expanded(expanded),
            ),
    )
}

/// Lower an internal context row into canonical keyed data. Native edits are
/// retained in the host's one-shot table; the row carries only its identity,
/// metadata and that host's event. The weak-observed router runs the edit
/// before application observers at the signal flush boundary.
pub(crate) fn lower_entry(
    entry: crate::ContextMenuEntry,
    binding: &Rc<crate::context_menu::ContextMenuBinding>,
) -> MenuItem {
    let crate::ContextMenuEntry {
        label,
        accelerator,
        action,
        enabled,
        kind,
    } = entry;
    let id = action.expect("every live context action carries its identity");
    if let crate::context_menu::ContextMenuEntryKind::Internal(run) = kind {
        binding.register_run(id.clone(), run);
    }
    MenuItem::item(label, accelerator, id, binding.observe_activated().get()).enabled(enabled)
}

// ─────────────────────────────────────────────────────────────────────────
// ContextMenuWidget — Popup<Menu> wrapper per Sub-deliverable E
// ─────────────────────────────────────────────────────────────────────────

/// One popup policy for row sources and context-menu policy closures alike.
pub(crate) fn context_popup(body: Menu, point: Point) -> openapp_widget::ContextPopup {
    openapp_widget::ContextPopup::new(point, move |guard| body.with_activation_dismiss(guard))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_widget::PopupAnchor;

    // ─── Singleton worker thread (P1.1 / P1.3 / P1.5 pattern) ──────────
    //
    // `openapp-signals` pins the runtime to the FIRST thread that touches
    // it (a process-global `OnceLock<ThreadId>`); `cargo test` runs each
    // `#[test]` on its own thread, so any inline test that constructs a
    // `Signal` — here `Menu::new`'s reactive `highlighted` field (bughunt-
    // 58 #11) and `Popup::new`'s `anchor` Signal — must run on ONE shared
    // thread or it trips `assert_main_thread`. `on_main` reroutes the body
    // onto a singleton worker (the only thread that ever touches the
    // runtime), mirroring the integration harness
    // `tests/common/mod.rs::on_main` verbatim. (task_7cb0d392.)

    /// Run `f` on the singleton worker thread and propagate panics back.
    use openapp_widgets_testkit::on_main;

    // SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=mechanism-witness; mechanism=Menu::new stores items + items() returns slice ref
    #[test]
    fn menu_new_stores_items() {
        on_main(|| {
            let items = vec![
                MenuItem::item(
                    "New",
                    None,
                    "u48.fixture.crates.openapp-widgets.src.menu_widget.rs:2319",
                    openapp_signals::Event::new(),
                ),
                MenuItem::separator(),
                MenuItem::item(
                    "Quit",
                    None,
                    "u48.fixture.crates.openapp-widgets.src.menu_widget.rs:2321",
                    openapp_signals::Event::new(),
                ),
            ];
            let menu = Menu::new(items);
            assert_eq!(menu.items().len(), 3);
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D4 × L1; kind=mechanism-witness; mechanism=ContextMenuWidget::from_actions wraps Menu in Popup<Menu> via Popup::new — D4 BINDING structural witness
    #[test]
    fn context_menu_widget_from_actions_wraps_in_popup() {
        on_main(|| {
            let request = context_popup(
                Menu::new(vec![
                    MenuItem::command("test.increment"),
                    MenuItem::command("test.reset"),
                ]),
                Point::new(0.0, 0.0),
            );
            let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
            let id = runtime.present_context_popup(request, openapp_widget::OverlayOrigin::Window);
            let arena = runtime.arena();
            let p = (arena.get(id.widget_id()).unwrap() as &dyn std::any::Any)
                .downcast_ref::<Popup>()
                .unwrap();
            // D4 BINDING — the wrapped Popup<Menu> is the canonical dismiss
            // primitive, not a bare type wrapper. Pin the dismiss contract
            // so a perturbation that drops/weakens the dismiss policies
            // (or a parallel struct that merely exposes a `content: Menu`
            // field without the dismiss semantics) is caught.
            assert!(
                p.dismiss_on_escape,
                "ARCH §3.11 D4 BINDING — ContextMenu's wrapped Popup must \
                 dismiss on Escape. The popup is the canonical dismiss \
                 primitive per the menu-dropdown shape."
            );
            assert!(
                p.dismiss_on_outside_click,
                "ARCH §3.11 D4 BINDING — ContextMenu's wrapped Popup must \
                 dismiss on outside click. The popup is the canonical \
                 dismiss primitive per the menu-dropdown shape."
            );
            // D4 witness — the inner popup's content is a Menu carrying the
            // two constructed actions (a parallel wrapper that drops the
            // entries fails the length check). phase7.3-popup-arena-migration —
            // the constructed-but-not-yet-mounted popup holds its content as a
            // pending value box, read via the typed downcast accessor.
            let mut children = Vec::new();
            p.children(&mut children);
            let menu = (arena.get(children[0]).unwrap() as &dyn std::any::Any)
                .downcast_ref::<Menu>()
                .expect("the actual context popup content is a Menu");
            assert_eq!(
                menu.items().len(),
                2,
                "ContextMenu Popup<Menu> must carry both `from_actions` \
                 entries (Increment + Reset). Got {} items.",
                menu.items().len(),
            );
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D4 × L1; kind=mechanism-witness; mechanism=ContextMenuWidget::anchored_at writes PopupAnchor::AtPoint into the popup's anchor Signal
    #[test]
    fn context_menu_widget_anchored_at_sets_anchor_signal() {
        on_main(|| {
            let request = context_popup(
                Menu::new(vec![MenuItem::command("test.increment")]),
                Point::new(100.0, 200.0),
            );
            let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
            let id = runtime.present_context_popup(request, openapp_widget::OverlayOrigin::Window);
            let arena = runtime.arena();
            let popup = (arena.get(id.widget_id()).unwrap() as &dyn std::any::Any)
                .downcast_ref::<Popup>()
                .unwrap();
            let anchor = popup.anchor_source().peek();
            match anchor {
                PopupAnchor::AtPoint(p) => {
                    assert_eq!(p.x, 100.0);
                    assert_eq!(p.y, 200.0);
                }
                other => panic!("expected PopupAnchor::AtPoint, got {other:?}"),
            }
        });
    }
}
