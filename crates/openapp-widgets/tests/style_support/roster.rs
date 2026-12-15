//! ===========================================================================
//! **Style-consistency sniffers — the SHARED ROSTER (not a test module).**
//! ===========================================================================
//!
//! One home for everything the style sweeps share, so the mock lane
//! (`conf_style_token_matrix_sweep`) and the pixel lane
//! (`conf_style_state_overlay_pixel_sweep`) probe the SAME widgets under the
//! SAME themes and classify with the SAME oracle:
//!
//! * **the brands** — `brand_a` / `brand_b` (every color role a pairwise-
//!   distinct sentinel), `with_role_moved` (ONE role moved, for the per-role
//!   dependency matrix), `with_mode_flipped` (same roles, `is_dark` flipped),
//!   and the non-color token movers (`radius` / `elevation` / `type_scale` /
//!   `font_family` / `spacing`);
//! * **the oracle** — `Token` / `Pack` / `Palette` / `Content` / `Foreign`;
//! * **the roster** — one POPULATED, mountable instance per widget kind (rows,
//!   columns, a selection, children — so collection chrome actually paints),
//!   the caller-supplied CONTENT colors it carries, an optional disabled
//!   twin, and how to open its overlay.
//!
//! Construction is SESSION-ONLY (phase 7.3): every `build` runs INSIDE a
//! build scope (`Runtime::scope_run` / `WidgetApp::new`), never before it.

#![forbid(unsafe_code)]
#![allow(dead_code)]

use openapp_widgets::Accessible as _;
use openapp_widgets::Accessible as _;
use openapp_widgets::Accessible as _;
use openapp_widgets::Accessible as _;
use openapp_widgets::Accessible as _;
use openapp_widgets::Accessible as _;
use openapp_widgets::WidgetContextMenu as _;
use std::collections::BTreeSet;

use openapp_model::{MapTreeModel, RangeModel, Selection, SelectionMode, VecModel};
use openapp_paint::{Color, Paint};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::{defaults, palette, ButtonVariantKind, Style, StyleSlots, Theme, ThemeSpec};
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Sizable, Widget};
use openapp_widgets::{
    about_dialog, avatar, badge, breadcrumb, button, calendar_view, checkbox, chip, code_area,
    color_picker, color_well, column, column_view, combobox, container, date_picker,
    date_time_picker, dial, dialog, disclosure_group, divider, dropdown, font_picker, form,
    group_box, icon, lcd_display, list_view, menu, menu_button, modal_dialog, notification_banner,
    number_field, progress_bar, progress_spinner, radio_group, range_slider, reorderable_column,
    rich_text_area, rich_text_field, row, scroll_area, segmented_control, selectable_row, sidebar,
    slider, spacer_of, split_button, splitter, switch, tab_panel, table_view, text, text_area,
    text_field, time_picker, toggle_button, toolbar, virtual_list, wizard, Avatar, AvatarStatus,
    ButtonVariant, CalendarDate, DateTime, Severity, Time, Toast, ToastQueue, Tree,
};

/// A real selected family keeps FontPicker's initial filter nonempty on every
/// host. Helvetica is available on macOS, but not on the Linux font image.
pub(crate) fn installed_font_picker_family() -> String {
    let families = openapp_text::available_font_families();
    families
        .iter()
        .find(|family| family.as_str() == "Helvetica")
        .or_else(|| families.first())
        .expect("FontPicker overlay witnesses require an installed family")
        .clone()
}

// ─────────────────────────────────────────────────────────────────────────────
// THE BRANDS
// ─────────────────────────────────────────────────────────────────────────────

/// Every colour role of [`Theme`], by name. Every sweep derives its role count
/// from this list (`ROLE_NAMES.len()`), never from a literal.
pub const ROLE_NAMES: [&str; 18] = [
    "primary",
    "secondary",
    "background",
    "surface",
    "on_primary",
    "on_background",
    "error",
    "on_secondary",
    "on_background_muted",
    "on_error",
    "success",
    "on_success",
    "warning",
    "on_warning",
    "info",
    "on_info",
    "selection",
    "on_selection",
];

/// The role `ROLE_NAMES[i]` names, as a place.
fn role_mut(t: &mut Theme, i: usize) -> &mut Color {
    match i {
        0 => &mut t.primary,
        1 => &mut t.secondary,
        2 => &mut t.background,
        3 => &mut t.surface,
        4 => &mut t.on_primary,
        5 => &mut t.on_background,
        6 => &mut t.error,
        7 => &mut t.on_secondary,
        8 => &mut t.on_background_muted,
        9 => &mut t.on_error,
        10 => &mut t.success,
        11 => &mut t.on_success,
        12 => &mut t.warning,
        13 => &mut t.on_warning,
        14 => &mut t.info,
        15 => &mut t.on_info,
        16 => &mut t.selection,
        17 => &mut t.on_selection,
        _ => unreachable!("{} roles", ROLE_NAMES.len()),
    }
}

/// A light theme whose every role is `sentinel(i)` — sentinels no palette
/// constant or default-pack value can collide with.
fn brand(sentinel: impl Fn(u8) -> Color) -> Theme {
    let mut t = Theme::light();
    for i in 0..ROLE_NAMES.len() {
        *role_mut(&mut t, i) = sentinel(i as u8);
    }
    t
}

/// Brand A — light mode, every role a sentinel. The first seven keep their
/// historical values.
pub fn brand_a() -> Theme {
    brand(|i| match i {
        0..=5 => Color::rgb(0x13 + 0x11 * i, 0x57 + 0x11 * i, 0x9B + 0x11 * i),
        6 => Color::rgb(0x79, 0xBD, 0x01),
        _ => Color::rgb(0x0B + 0x13 * (i - 7), 0x2F, 0x8D - 0x07 * (i - 7)),
    })
}

/// Brand B — every role differs from brand A's (and from each other).
pub fn brand_b() -> Theme {
    brand(|i| match i {
        0..=5 => Color::rgb(0x9B + 0x11 * i, 0x13 + 0x11 * i, 0x57 + 0x11 * i),
        6 => Color::rgb(0x01, 0x79, 0xBD),
        _ => Color::rgb(0x8D - 0x07 * (i - 7), 0x0B + 0x13 * (i - 7), 0x2F),
    })
}

pub fn roles(theme: &Theme) -> [Color; ROLE_NAMES.len()] {
    let mut t = theme.clone();
    std::array::from_fn(|i| *role_mut(&mut t, i))
}

/// `base` with exactly ONE role (by `ROLE_NAMES` index) replaced by brand B's
/// value for that role — the per-role dependency probe.
pub fn with_role_moved(base: &Theme, role: usize) -> Theme {
    let b = roles(&brand_b());
    let mut t = base.clone();
    *role_mut(&mut t, role) = b[role];
    t
}

/// Same roles, `is_dark` flipped — isolates the MODE bit: a color that
/// moves here but under no role move is a mode-switched constant.
pub fn with_mode_flipped(base: &Theme) -> Theme {
    ThemeSpec::from_roles(base.clone(), !base.is_dark()).resolve()
}

/// Every radius step tripled (and offset so a zero step moves too).
pub fn with_radius_moved(base: &Theme) -> Theme {
    let mut t = base.clone();
    let r = &mut t.radius;
    for step in [&mut r.sm, &mut r.md, &mut r.lg, &mut r.xl] {
        *step = *step * 3.0 + 5.0;
    }
    t
}

/// Every type-scale step scaled by 1.5.
pub fn with_type_scale_moved(base: &Theme) -> Theme {
    let mut t = base.clone();
    let s = &mut t.type_scale;
    for step in [
        &mut s.caption,
        &mut s.small,
        &mut s.body,
        &mut s.title,
        &mut s.heading,
    ] {
        *step *= 1.5;
    }
    t
}

/// A different font family on the token.
pub fn with_font_family_moved(base: &Theme) -> Theme {
    let mut t = base.clone();
    t.font_family = String::from("Menlo");
    t
}

/// The WHOLE spacing ramp scaled ×1.5 (card `padding-defaults`): a roomier
/// ramp, every step moved by the same factor.
pub fn with_spacing_moved(base: &Theme) -> Theme {
    let mut t = base.clone();
    let s = &mut t.spacing;
    for step in [&mut s.xs, &mut s.sm, &mut s.md, &mut s.lg, &mut s.xl] {
        *step *= 1.5;
    }
    t
}

/// Every elevation preset replaced by a sentinel shadow.
pub fn with_elevation_moved(base: &Theme) -> Theme {
    let mut t = base.clone();
    let sentinel = openapp_paint::Shadow::new(
        openapp_geo::Point::new(3.0, 11.0),
        37.0,
        Color::rgba(0x21, 0x43, 0x65, 0x99),
    )
    .with_spread(1.0);
    t.elevation.page = sentinel;
    t.elevation.drag = sentinel;
    t.elevation.floating = sentinel;
    t.elevation.menu = sentinel;
    t.elevation.dialog = sentinel;
    t
}

// ─────────────────────────────────────────────────────────────────────────────
// THE ORACLE
// ─────────────────────────────────────────────────────────────────────────────

pub fn rgb_key(c: Color) -> u32 {
    ((c.r() as u32) << 16) | ((c.g() as u32) << 8) | (c.b() as u32)
}

pub fn rgba_key(c: Color) -> u32 {
    ((c.r() as u32) << 24) | ((c.g() as u32) << 16) | ((c.b() as u32) << 8) | (c.a() as u32)
}

pub fn push_paint(out: &mut Vec<Color>, p: &Paint) {
    match p {
        Paint::Solid(c) => out.push(*c),
        Paint::LinearGradient(g) => out.extend(g.stops.iter().map(|(_, c)| *c)),
        Paint::RadialGradient(g) => out.extend(g.stops.iter().map(|(_, c)| *c)),
        _ => {}
    }
}

pub fn style_colors(out: &mut Vec<Color>, s: &Style, theme: &Theme) {
    // The ink is a DECLARATION: resolve it against the theme the pack was
    // built from, so the oracle keeps comparing the colours that reach the
    // pixels — a role's resolved value, not the role's name.
    if let Some(c) = s.color {
        out.push(c.resolve(theme));
    }
    if let Some(p) = &s.background {
        // Same reasoning as the ink above: the oracle compares the colours
        // that reach the pixels, so a background declaration is resolved.
        push_paint(out, &p.resolve(theme));
    }
    if let Some(b) = &s.border {
        // A border ink is a DECLARATION too — resolve it for the same reason.
        out.push(b.color.resolve(theme));
    }
    if let Some(sh) = &s.shadow {
        // A shadow is a DECLARATION as well (`ShadowStyle`) — resolved alike.
        out.push(sh.color.resolve(theme));
    }
}

pub fn slots_colors(out: &mut Vec<Color>, slots: &StyleSlots, theme: &Theme) {
    for s in [
        &slots.base,
        &slots.hover,
        &slots.focus,
        &slots.active,
        &slots.disabled,
    ]
    .into_iter()
    .flatten()
    {
        style_colors(out, s, theme);
    }
}

/// Every color the `openapp_style::defaults` pack yields for `theme` — the
/// sanctioned token→default projection. A widget whose emitted color is in
/// here is reading its default the blessed way.
pub fn pack_colors(theme: &Theme) -> BTreeSet<u32> {
    let mut out = Vec::new();
    for v in [
        ButtonVariantKind::Primary,
        ButtonVariantKind::Secondary,
        ButtonVariantKind::Destructive,
        ButtonVariantKind::Toolbar,
        ButtonVariantKind::Link,
    ] {
        slots_colors(&mut out, &defaults::button_slots(theme, v), theme);
    }
    slots_colors(&mut out, &defaults::text_field_slots(theme), theme);
    style_colors(&mut out, &defaults::dialog_surface(theme), theme);
    style_colors(&mut out, &defaults::menu_row(theme, false), theme);
    style_colors(&mut out, &defaults::menu_row(theme, true), theme);
    style_colors(&mut out, &defaults::selected_row(theme, false), theme);
    style_colors(&mut out, &defaults::selected_row(theme, true), theme);
    style_colors(&mut out, &defaults::menu_separator(theme), theme);
    style_colors(&mut out, &defaults::menu_panel(theme), theme);
    let ca = defaults::code_area(theme);
    out.extend([
        ca.background,
        ca.foreground,
        ca.selection,
        ca.find_highlight,
        ca.gutter_background,
        ca.gutter_foreground,
        ca.caret,
        // w5-14c — the editors' bar inks are the runtime's stock box.
        defaults::scroll_track(theme),
        defaults::scroll_thumb(theme),
    ]);
    let rd = defaults::rich_doc_area(theme);
    out.extend([
        rd.background,
        rd.foreground,
        rd.selection,
        rd.caret,
        rd.block_outline,
        rd.rule,
        rd.table_rule,
        rd.embed_placeholder,
        rd.find_highlight,
    ]);
    out.extend([
        defaults::neutral_fill(theme),
        defaults::border(theme),
        defaults::track(theme.primary, theme),
        defaults::scroll_thumb(theme),
        defaults::scroll_track(theme),
        defaults::raised_surface(theme),
        defaults::text_selection(theme),
        // w5-70 — the selected sheet cell's fill, read from its ONE definition.
        match defaults::sheet_cell_slots(theme)
            .selected
            .and_then(|look| look.background)
        {
            Some(openapp_style::Background::Color(fill)) => fill.resolve(theme),
            _ => panic!("sheet_cell_slots declares its selected fill as a colour"),
        },
        defaults::toolbar_overflow_wash(theme),
        defaults::scrim(theme),
        defaults::surface_pole(theme),
    ]);
    out.into_iter().map(rgb_key).collect()
}

/// Every `Color` constant `openapp_style::palette` exports (the two `Shadow`
/// presets contribute their `color`). Kept as an explicit list so a NEW palette
/// constant is a deliberate addition here too.
pub fn palette_colors() -> BTreeSet<u32> {
    [
        palette::SYSTEM_BLUE_PRIMARY_LIGHT,
        palette::SYSTEM_BLUE_PRIMARY_DARK,
        palette::PRIMARY_FILL_LIGHT,
        palette::PRIMARY_FILL_DARK,
        palette::NEUTRAL_BACKDROP_LIGHT,
        palette::NEUTRAL_BACKDROP_DARK,
        palette::NEUTRAL_SURFACE_WHITE,
        palette::NEUTRAL_SURFACE_DARK,
        palette::NEUTRAL_TEXT_BLACK,
        palette::NEUTRAL_FILL_LIGHT,
        palette::NEUTRAL_FILL_DARK,
        palette::ERROR_FILL,
        palette::ON_ERROR,
        palette::NEUTRAL_TEXT_MUTED_LIGHT,
        palette::NEUTRAL_TEXT_MUTED_DARK,
        palette::SUCCESS_FILL,
        palette::WARNING_FILL,
        palette::INFO_FILL,
        palette::NEUTRAL_TRANSPARENT,
        palette::TOOLBAR_FILL_TRANSPARENT,
        palette::COLOR_PICKER_NONE_SEED,
        palette::DIALOG_CONTENT_BG_FALLBACK,
        palette::DIALOG_SHADOW_DEFAULT,
        palette::MENU_PANEL_SHADOW_DEFAULT,
        palette::PAGE_SHADOW.color,
        palette::DRAG_SHADOW.color,
        palette::FLOATING_SHADOW.color,
        palette::CHIP_DISMISS_BG,
        palette::CHIP_LABEL_DISABLED,
        palette::MARK_HIGHLIGHT_YELLOW,
    ]
    .into_iter()
    .map(rgb_key)
    .collect()
}

/// Every colour of the theme's chart palette (`Theme::chart`): a theme token
/// like the roles — a chart paints its series, ramps and "Other" from it, and a
/// brand recolours them through `ThemeSpec::with_chart` (chart heat, lane B).
pub fn chart_palette(theme: &Theme) -> Vec<Color> {
    let p = &theme.chart;
    let mut out = p.categorical().to_vec();
    out.extend(p.sequential());
    out.extend(p.diverging());
    out.extend([
        p.status_success,
        p.status_warning,
        p.status_serious,
        p.status_error,
        p.other,
    ]);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    Token,
    Pack,
    Palette,
    /// A color the FIXTURE supplied as content (a `ColorWell` value, a
    /// `.color(..)` argument) — caller data, never chrome.
    Content,
    Foreign,
}

pub struct Oracle {
    pub tokens: BTreeSet<u32>,
    pub pack: BTreeSet<u32>,
    pub palette: BTreeSet<u32>,
    pub content: BTreeSet<u32>,
}

impl Oracle {
    pub fn for_theme(theme: &Theme, content: &[Color]) -> Self {
        Self {
            content: content.iter().copied().map(rgb_key).collect(),
            tokens: roles(theme)
                .into_iter()
                .chain(chart_palette(theme))
                .map(rgb_key)
                .collect(),
            pack: pack_colors(theme),
            palette: palette_colors(),
        }
    }

    pub fn classify(&self, c: Color) -> Class {
        let k = rgb_key(c);
        if self.content.contains(&k) {
            Class::Content
        } else if self.tokens.contains(&k) {
            Class::Token
        } else if self.pack.contains(&k) {
            Class::Pack
        } else if self.palette.contains(&k) {
            Class::Palette
        } else {
            Class::Foreign
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// FIXTURES
// ─────────────────────────────────────────────────────────────────────────────

/// The color a fixture hands a widget as CONTENT (a `ColorWell` value, the
/// `ColorPicker` selection). Classified `Content`, never chrome.
pub const CONTENT: Color = Color::rgb(0xD1, 0x5E, 0xA5);

/// Fixed caller-supplied ink in the CustomPaint fixture.
const CALLER_PAINT_CONTENT: &[Color] = &[Color::rgb(0x27, 0x93, 0xD1)];

/// What a `ColorPicker` exists to SHOW: the selected color, and the color-space
/// anchors of its hue bar and saturation/value field (the six pure hues, the
/// white / black / transparent poles, and the pure hue of the selection).
/// Theming these would make the picker lie about colors, so they are content.
/// The picker's CHROME — panel, field border, thumb ring, preset frames — is
/// not listed and stays audited.
pub const COLOR_PICKER_GAMUT: &[Color] = &[
    CONTENT,
    Color::rgb(0xFF, 0x00, 0x00),
    Color::rgb(0xFF, 0xFF, 0x00),
    Color::rgb(0x00, 0xFF, 0x00),
    Color::rgb(0x00, 0xFF, 0xFF),
    Color::rgb(0x00, 0x00, 0xFF),
    Color::rgb(0xFF, 0x00, 0xFF),
    // The pure hue of `CONTENT` (#D15EA5 → hue 323°) — the field's far corner.
    Color::rgb(0xFF, 0x00, 0x9D),
    // The saturation / value field's poles. (The thumb's white ring is
    // indistinguishable from the white pole by color, so it rides along.)
    Color::rgb(0xFF, 0xFF, 0xFF),
    Color::rgb(0x00, 0x00, 0x00),
];

pub fn sweep_sheet() -> openapp_widgets::SheetView {
    let model = openapp_model::SparseGridModel::new();
    model.set_cell(
        openapp_model::CellAddr::new(1, 1),
        openapp_model::CellContent::Value(openapp_model::CellValue::Text("cell content".into())),
    );
    let mut selection = openapp_grid::engine::Selection2D::default();
    selection.move_active_to(openapp_model::CellAddr { row: 1, col: 1 }, false);
    openapp_widgets::SheetView::new(model)
        .row_axis(openapp_grid::engine::AxisMetrics::new(8, 24.0))
        .col_axis(openapp_grid::engine::AxisMetrics::new(8, 60.0))
        .selection(Signal::new(selection))
        .width(320.0)
        .height(180.0)
}

pub fn submenu_def() -> MenuDef {
    MenuDef::new(
        "Cascade",
        vec![MenuItem::submenu(MenuDef::new(
            "More",
            vec![MenuItem::item(
                "Deep action",
                None,
                "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:494",
                openapp_signals::Event::new(),
            )],
        ))],
    )
}

pub fn menu_def() -> MenuDef {
    MenuDef::new(
        "File",
        vec![
            MenuItem::item(
                "New",
                None,
                "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:501",
                openapp_signals::Event::new(),
            ),
            MenuItem::separator(),
            MenuItem::item(
                "Open",
                None,
                "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:503",
                openapp_signals::Event::new(),
            ),
        ],
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SweepCol(pub u8);

pub struct SweepTable {
    pub columns: Vec<openapp_model::ColumnSpec<SweepCol>>,
    pub notifier: openapp_model::Notifier<openapp_model::TableChange>,
    /// Every cell holds a value (so a `cell_template` builds content).
    pub filled: bool,
}

impl openapp_model::TableModel for SweepTable {
    type Item = SweepCol;
    type ColumnId = SweepCol;
    fn row_count_untracked(&self) -> usize {
        3
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<SweepCol>] {
        &self.columns
    }
    fn cell_untracked(&self, _row: usize, col: SweepCol) -> Option<SweepCol> {
        self.filled.then_some(col)
    }
}

impl openapp_model::ModelPublisher for SweepTable {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

pub fn sweep_table() -> SweepTable {
    let col = |id: u8, label: &str| {
        openapp_model::ColumnSpec::new(
            SweepCol(id),
            label.to_string(),
            openapp_model::ColumnWidth::Fixed(80.0),
        )
        .with_sortable(true)
        .with_resizable(true)
    };
    SweepTable {
        columns: vec![col(0, "Name"), col(1, "Size")],
        notifier: openapp_model::Notifier::<openapp_model::TableChange>::new(),
        filled: false,
    }
}

/// [`sweep_table`] with a value in every cell, and a table over it whose
/// cells show their row — row content a probe can measure.
pub fn sweep_table_filled() -> SweepTable {
    SweepTable {
        filled: true,
        ..sweep_table()
    }
}

/// The two-level [`sweep_tree`] with its root EXPANDED, so both children are
/// rows (collapsed, the tree shows its root alone and a child selection never
/// paints).
pub fn sweep_tree_open() -> Tree<SweepTree> {
    Tree::new(sweep_tree(), openapp_widgets::TreeCell::display)
        .expanded(Signal::new(std::collections::HashSet::from([0u32])))
}

/// A two-level tree: a root with two labelled children (one expandable), so
/// rows, chevrons and the selection highlight all paint.
#[derive(Clone)]
pub struct SweepNode(pub &'static str, pub bool);

impl SweepNode {
    fn label(&self) -> &str {
        self.0
    }
    fn is_expandable(&self) -> bool {
        self.1
    }
}

impl std::fmt::Display for SweepNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

pub struct SweepTree {
    notifier: openapp_model::TreeNotifier,
    nodes: Vec<SweepNode>,
}

pub fn sweep_tree() -> SweepTree {
    SweepTree {
        notifier: Default::default(),
        nodes: vec![
            SweepNode("root", true),
            SweepNode("alpha", false),
            SweepNode("beta", false),
        ],
    }
}

impl openapp_model::TreeNavigation for SweepTree {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: u32) -> openapp_model::TreeChildren<u32> {
        openapp_model::TreeChildren::dense(if id == 0 { vec![1, 2] } else { Vec::new() })
    }
}

impl openapp_model::ModelPublisher for SweepTree {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for SweepTree {
    type Item = SweepNode;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<SweepNode> {
        let node: &SweepNode = { &self.nodes[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &SweepNode = { &self.nodes[id as usize] };
        node.is_expandable()
    }
}

/// A Miller-column model: two first-level rows, one of them with a child.
pub fn miller() -> MapTreeModel<u64, String> {
    let mut t = MapTreeModel::<u64, String>::new(0, "root".into());
    t.insert_child(0, 10, "Apples".into()).unwrap();
    t.insert_child(0, 11, "Bananas".into()).unwrap();
    t.insert_child(10, 100, "Granny Smith".into()).unwrap();
    t
}

fn three_rows() -> VecModel<String> {
    VecModel::from(vec![
        "one".to_string(),
        "two".to_string(),
        "three".to_string(),
    ])
}

/// A single selection of the row whose item is `item` (card `w5-24`: a list
/// selects by the item's key — here the item itself).
fn selected(item: &str) -> Signal<Selection<String>> {
    Signal::new(Selection::single(item.to_string()))
}

// ─────────────────────────────────────────────────────────────────────────────
// THE ROSTER
// ─────────────────────────────────────────────────────────────────────────────

/// How a widget's overlay is opened in the pixel lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    /// A primary click on the widget's center opens a popup.
    Click,
    /// A secondary click opens a context menu.
    RightClick,
    /// Hovering and letting the tooltip delay elapse shows a tooltip.
    HoverDwell,
}

/// The RTL contract is fixture data, consumed by the sweep without exemptions.
#[derive(Debug, Clone, Copy)]
pub enum Rtl {
    Mirror,
    Symmetric,
    Invariant { reason: &'static str },
}
/// The content regions of the mounted window that keep their own orientation
/// in a right-to-left window: every widget that declares
/// [`Widget::content_direction`] answers with the scrolled-content clip of the
/// scroll viewport it mounts, else its own box; a region inside another is the outer one's.
/// Read from the widgets themselves, so a sweep needs no per-widget list: the
/// chrome outside these regions mirrors, the picture inside one moves with it.
pub fn content_regions(
    h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) -> Vec<openapp_geo::Rect> {
    let runtime = h
        .app()
        .runtime(openapp_platform::WindowId::MAIN)
        .expect("main window runtime");
    let mut regions: Vec<openapp_geo::Rect> = runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .filter(|(id, _)| {
            runtime
                .arena()
                .get(*id)
                .is_some_and(|widget| widget.content_direction().is_some())
        })
        // A widget the window does not show (an inactive tab's body) keeps a
        // committed box and has no region.
        .filter(|(id, _)| matches!(runtime.native_paint_envelope_for_test(*id), Ok(Some(_))))
        .filter_map(|(id, own)| {
            let at = runtime.native_allocation_for_test(id)?;
            let clip = runtime
                .scroll_viewport_clip_for_test(id, own)
                .unwrap_or(own);
            (clip.size.width > 0.0 && clip.size.height > 0.0).then(|| {
                openapp_geo::Rect::new(
                    at.origin.x + clip.origin.x - own.origin.x,
                    at.origin.y + clip.origin.y - own.origin.y,
                    clip.size.width,
                    clip.size.height,
                )
            })
        })
        .collect();
    let all = regions.clone();
    regions.retain(|inner| {
        !all.iter().any(|outer| {
            outer != inner
                && outer.origin.x <= inner.origin.x
                && outer.origin.y <= inner.origin.y
                && outer.origin.x + outer.size.width >= inner.origin.x + inner.size.width
                && outer.origin.y + outer.size.height >= inner.origin.y + inner.size.height
        })
    });
    regions.sort_by(|a, b| {
        (a.origin.y, a.origin.x)
            .partial_cmp(&(b.origin.y, b.origin.x))
            .expect("finite region origins")
    });
    regions.dedup();
    regions
}
/// Independently specified, non-directional artwork carried by a stroke op.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvariantStroke {
    BoxTick,
    MenuTick,
}
/// How a roster fixture builds its widget.
pub type Build = fn() -> Box<dyn Widget>;

/// What a decorated fixture (a squiggle under a misspelled word) is measured
/// against: the same content with no decoration (the decoration is the
/// difference), and the same widget with no text (the text's ink is the
/// difference between that and `plain` — a decoration moves with its text).
pub struct DecorationReference {
    pub plain: Build,
    pub without_text: Build,
}

/// Horizontal input semantics of this populated fixture. Empty/non-horizontal
/// fixtures declare None; the sweep never credits an ignored key as movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HorizontalKeys {
    None,
    Mirrored,
    Physical,
    ContentLtr,
    Tree,
    Columns,
    Breadcrumb,
    Popup,
    Grid,
}

/// Focus ownership is an explicit fixture contract, never inferred from a
/// popup body's lack of a Tab stop. Opt-in delegation must be runtime-proven.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FocusScope {
    #[default]
    Observed,
    AnchoredEditingTrigger,
}

/// Independent stock focus-outline recipes for the translation component oracle.
/// Selection is fixture data; no comparator dispatches on a widget's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CanonicalOutlineRecipe {
    StockPill,
    StockPrimaryButton,
}

/// Positive content sizing contract: spelling/decor boundary does not choose a size.
#[derive(Debug, Clone, Copy)]
pub enum ContentFontRecipe {
    Role(openapp_style::TypeStep),
    Fixed(f32),
}
impl ContentFontRecipe {
    pub fn size(self, theme: &Theme) -> u32 {
        let size = match self {
            Self::Role(step) => step.of(&theme.type_scale),
            Self::Fixed(px) => px,
        };
        (size * 100.0).round() as u32
    }
}

/// Declared scene-placement protocol, independent of fixture names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RasterPlacement {
    Widget,
    Window,
}

pub struct Case {
    pub(crate) raster_placement: RasterPlacement,
    pub content_font_recipe: Option<ContentFontRecipe>,
    /// A content face owned by its host; None follows the theme family.
    pub content_font_family: Option<&'static str>,
    pub(crate) canonical_outline: Option<CanonicalOutlineRecipe>,
    /// Child fixture for independently varying an explicit scope’s own theme.
    /// The original build remains the fixed-scope isolation fixture.
    pub(crate) scoped_content: Option<Build>,
    pub(crate) nonempty_companion: Option<Build>,
    pub(crate) fixture_contract: super::new_fixture_support::Contract,
    pub horizontal_keys: HorizontalKeys,
    pub rtl: Rtl,
    /// Non-directional image ops: placement reflects; local artwork stays identical.
    pub invariant_image_ops: &'static [usize],
    /// Stroke recipes: exact artwork at each placement; component placement reflects.
    pub invariant_stroked_marks: &'static [InvariantStroke],
    /// The references of the content-local decoration oracle.
    pub without_decorations: Option<DecorationReference>,
    /// An actual registered EMPTY editor caret follows the window start.
    /// Nonempty first-strong text must use DecorationReference instead.
    pub content_caret: bool,
    pub name: &'static str,
    /// The short `Widget::type_name` (generics stripped) — how the mounted
    /// probes find the widget in a `hit_chain`.
    pub type_name: &'static str,
    /// Optional exact source identity for widgets whose mounted names are homonyms.
    /// An absent value is resolved only when the source identity is unambiguous.
    pub source_identity: Option<&'static str>,
    pub build: fn() -> Box<dyn Widget>,
    /// The same instance built with `.disabled(true)`, where the builder exists.
    pub build_disabled: Option<fn() -> Box<dyn Widget>>,
    /// Caller-supplied content colors this fixture carries.
    pub content: &'static [Color],
    /// Colors the widget DERIVES from its fixture's data — an `Avatar`'s
    /// name-hash identity hue (the disc is identity DATA, like a `SheetView`
    /// cell). Classified `Content` exactly like `content`, so the sweep KNOWS
    /// the disc instead of guessing; unlike `content`, a press does not edit
    /// them, so the pressed state is still driven.
    pub derived: Vec<Color>,
    /// The same fixture at a DIFFERENT box size, for a widget that sizes its
    /// label from its own geometry (an `Avatar`'s initials are ×0.4 of the
    /// diameter). The type-scale arm then checks the label FOLLOWS the box —
    /// observed on a second mount, never assumed.
    pub resized: Option<fn() -> Box<dyn Widget>>,
    pub overlay: Option<Overlay>,
    pub overlay_invariant_images: &'static [usize],
    pub overlay_invariant_marks: usize,
    pub overlay_content_caret: bool,
    /// An ITEM HOST's items — the tabs, rows, segments, menu rows the widget
    /// paints itself — named by the AX role each item publishes, so a probe
    /// finds item k's bounds from the accessibility tree, never from
    /// hand-coded geometry (card `styleable-adoption` family 4). `None` for a
    /// widget whose states belong to ONE surface.
    pub items: Option<openapp_a11y::AxRole>,
    /// `(enabled, disabled)`: one fixture twice — same items, same selection,
    /// item CONTENT a probe can measure — the second with its LAST item
    /// disabled by the MODEL (`row_enabled`, a disabled menu item), the widget
    /// itself enabled, so the two frames differ in that item only.
    pub model_disabled: Option<(Build, Build)>,
    /// How a keyboard user reaches this widget from a fresh mount (card
    /// `w3-19`): the focus-visual arm drives exactly this and requires focus
    /// to land INSIDE the case. A case whose declared entry does not reach it
    /// is RED, never skipped. Default `Tab`.
    pub entry: KeyboardEntry,
    /// Whether the fixture is FOCUSED WHEN IT OPENS (card w5-62: a dialog
    /// takes its initial focus on open). The focus-visual arm then reads the
    /// ring from the opened mount itself instead of from a Tab. Default `No`.
    pub focus_at_open: FocusAtOpen,
    pub focus_scope: FocusScope,
}

/// Whether a roster fixture holds keyboard focus as soon as it is mounted
/// (card w5-62).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusAtOpen {
    No,
    Yes,
}

/// A roster case's keyboard entry (card `w3-19`).
#[derive(Clone, Copy, Debug)]
pub enum KeyboardEntry {
    /// One `Tab` from a fresh mount.
    Tab,
    /// This key sequence from a fresh mount — an item host entered from its
    /// host (`Tab`, then an arrow onto an item).
    Keys(&'static [openapp_platform::event::Key]),
    /// Popup CONTENT: mount its trigger instead and drive this key sequence
    /// (reach the trigger, open it, arrow onto a row). The keyboard's position
    /// in popup content is the highlighted row it publishes, not a ring.
    Trigger {
        trigger: fn() -> Box<dyn Widget>,
        keys: &'static [openapp_platform::event::Key],
    },
}

macro_rules! case {
    ($name:literal, $ty:literal, $keys:expr, $rtl:expr, $build:expr) => {
        Case {
            raster_placement: RasterPlacement::Widget,
            scoped_content: None,
            nonempty_companion: None,
            fixture_contract: super::new_fixture_support::Contract::Existing,
            name: $name,
            rtl: $rtl,
            horizontal_keys: $keys,
            invariant_image_ops: &[],
            invariant_stroked_marks: &[],
            without_decorations: None,
            content_caret: false,
            type_name: $ty,
            source_identity: None,
            build: || Box::new($build),
            build_disabled: None,
            content: &[],
            derived: Vec::new(),
            resized: None,
            overlay: None,
            overlay_invariant_images: &[],
            overlay_invariant_marks: 0,
            overlay_content_caret: false,
            items: None,
            model_disabled: None,
            entry: KeyboardEntry::Tab,
            focus_at_open: FocusAtOpen::No,
            focus_scope: FocusScope::Observed,
            canonical_outline: None,
            content_font_recipe: None,
            content_font_family: None,
        }
    };
    ($name:literal, $ty:literal, $keys:expr, $rtl:expr, $build:expr, disabled: $dis:expr) => {
        Case {
            raster_placement: RasterPlacement::Widget,
            scoped_content: None,
            nonempty_companion: None,
            fixture_contract: super::new_fixture_support::Contract::Existing,
            name: $name,
            rtl: $rtl,
            horizontal_keys: $keys,
            invariant_image_ops: &[],
            invariant_stroked_marks: &[],
            without_decorations: None,
            content_caret: false,
            type_name: $ty,
            source_identity: None,
            build: || Box::new($build),
            build_disabled: Some(|| Box::new($dis)),
            content: &[],
            derived: Vec::new(),
            resized: None,
            overlay: None,
            overlay_invariant_images: &[],
            overlay_invariant_marks: 0,
            overlay_content_caret: false,
            items: None,
            model_disabled: None,
            entry: KeyboardEntry::Tab,
            focus_at_open: FocusAtOpen::No,
            focus_scope: FocusScope::Observed,
            canonical_outline: None,
            content_font_recipe: None,
            content_font_family: None,
        }
    };
}

/// A monochrome glyph in the shape of every bundled `OpenIcon` (authored
/// `currentColor`, which resolves to black): its ink comes from the cascade.
fn glyph() -> openapp_paint::Icon {
    openapp_paint::Icon::template(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M2 2H8V16H22V22H2Z" fill="currentColor"/></svg>"##,
    )
    .expect("parse roster glyph")
}

/// Static style-roster pose of a real ordinary ToastQueue. The runtime mounts
/// and paints its actual ToastRow/ToastPill descendants; this wrapper does not
/// paint a pill or implement another overlay protocol. Only this static roster
/// pins slide progress to its resolved resting endpoint. Motion, input timing
/// and first-presentation tests install the actual queue without this wrapper.
struct ToastProbe(ToastQueue);

impl openapp_widget::Renderable for ToastProbe {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.0.paint(ctx, bounds); // The real root is paint-empty; descendants own all ink.
    }
}
impl Widget for ToastProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.0.style_properties()
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.0.register_children(arena);
    }
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        self.0.children(out);
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.0.forget_child(id);
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
        self.0.mount(mount);
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        self.0.mapping()
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.0.layout_style()
    }
    fn layout_style_resolved(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.0.layout_style_resolved(theme)
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        self.0.content_floor()
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.0.taffy_style_contribution()
    }
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        size: openapp_geo::Size,
        solved: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        // The queue owns placement, viewport capture and token reads. Select a
        // static pose only AFTER it resolves the actual fixture's viewport;
        // FRAME cannot be hardcoded because RTL/hug/translation lanes differ.
        let placement = self
            .0
            .structural_placement(direction, _cascade, size, solved);
        for index in 0..self.0.visible_count() {
            let (_, rest) = self
                .0
                .slide_in_endpoints(index)
                .expect("visible toast has slide endpoints");
            self.0.pin_slide_coordinate_for_test(index, rest);
        }
        placement
    }
    fn handle(
        &self,
        ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        self.0.handle(ctx, event)
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        self.0.accessibility()
    }
}

impl openapp_widget::__private::WidgetProbes for ToastProbe {
    fn as_rebuildable(&self) -> Option<&dyn openapp_widget::Rebuildable> {
        self.0.as_rebuildable()
    }
}
fn toast_probe(toast: Toast) -> ToastProbe {
    let queue = ToastQueue::new();
    queue.push(toast);
    ToastProbe(queue)
}

/// The same four per-kind rows inserted into the shared roster, also available
/// to its non-vacuity control without widget-name filtering in a sweep.
pub fn toast_cases() -> [Case; 4] {
    [
        case!(
            "Toast (Info)",
            "ToastProbe",
            HorizontalKeys::None,
            Rtl::Mirror,
            toast_probe(Toast::info("Saved"))
        ),
        case!(
            "Toast (Success)",
            "ToastProbe",
            HorizontalKeys::None,
            Rtl::Mirror,
            toast_probe(Toast::success("Saved"))
        ),
        case!(
            "Toast (Warning)",
            "ToastProbe",
            HorizontalKeys::None,
            Rtl::Mirror,
            toast_probe(Toast::warning("Saved"))
        ),
        case!(
            "Toast (Error)",
            "ToastProbe",
            HorizontalKeys::None,
            Rtl::Mirror,
            toast_probe(Toast::error("Saved"))
        ),
    ]
}

/// Flags every word: an editor whose squiggles paint (the `error` reader).
struct FlagAll;

impl openapp_text::SpellCheckProvider for FlagAll {
    fn check_word(&self, _w: &str, _l: &openapp_geo::Locale) -> openapp_text::WordVerdict {
        openapp_text::WordVerdict::MisSpelled
    }
    fn suggestions(&self, _w: &str, _l: &openapp_geo::Locale, _m: usize) -> Vec<String> {
        Vec::new()
    }
    fn supports_locale(&self, _l: &openapp_geo::Locale) -> bool {
        true
    }
}

fn tf() -> EditHistory<openapp_text::GapBuffer> {
    EditHistory::new(openapp_text::GapBuffer::from("hello".to_string()))
}

fn rich() -> StyledString {
    StyledString::with_text("hello", RichStyle::default())
}

fn mounted_page_content_fixture() -> openapp_widgets::Column {
    use openapp_widget::Styled as _;
    let mut model = openapp_text::RichDocModel::new();
    model.insert_styled_text(
        openapp_text::DocCaret::start(),
        "HHHH",
        &RichStyle::plain().with_font_size(Some(20.0)),
    );
    assert!(
        model.set_page_setup(
            openapp_text::PageSetup::default()
                .with_page_width(160.0)
                .with_page_height(64.0)
                .with_margin_top(6.0)
                .with_margin_right(6.0)
                .with_margin_bottom(6.0)
                .with_margin_left(6.0)
        ),
        "native page fixture setup must be admitted"
    );
    let editor =
        openapp_widgets::rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model))
            .paged(true);
    let page = editor.handle().page_content(0);
    // The mounted editor prepares accepted native content. Only the observed
    // content leaf contributes artwork to this ordinary inline fixture.
    column()
        .gap(0.0)
        .child(editor.width(160.0).height(1.0).opacity(0.0))
        .child(page.width(160.0).height(64.0))
}

fn date() -> Signal<CalendarDate> {
    Signal::new(CalendarDate::from_ymd(2026, 1, 15))
}

/// A DatePicker's binding — "no date" is `None` (w7-11).
fn picked_date() -> Signal<Option<CalendarDate>> {
    Signal::new(Some(CalendarDate::from_ymd(2026, 1, 15)))
}

use super::census_identities;

pub fn roster() -> Vec<Case> {
    let cases = fixture_variants();
    census_identities::reconcile_widgets(
        cases
            .iter()
            .map(|case| case.source_identity.unwrap_or(case.type_name)),
    );
    cases
}

fn fixture_variants() -> Vec<Case> {
    let [toast_info, toast_success, toast_warning, toast_error] = toast_cases();
    let mut v = vec![
        Case {
            // CollectionView is the tiled ListView implementation.
            source_identity: Some("ListView"),
            content_font_recipe: Some(ContentFontRecipe::Role(openapp_style::TypeStep::Body)),
            ..case!(
                "CollectionView",
                "CollectionView",
                HorizontalKeys::Mirrored,
                Rtl::Mirror,
                super::canvas_editor_fixtures::collection()
                    .width(600.)
                    .height(360.)
            )
        },
        Case {
            content_font_recipe: Some(ContentFontRecipe::Role(openapp_style::TypeStep::Body)),
            ..case!(
                "InfiniteScroll",
                "InfiniteScroll",
                HorizontalKeys::None,
                Rtl::Mirror,
                super::canvas_editor_fixtures::paging()
                    .width(600.)
                    .height(360.)
            )
        },
        Case {
            content_font_recipe: Some(ContentFontRecipe::Role(openapp_style::TypeStep::Body)),
            // The page field's two stepper chevrons (see the NumberField row).
            invariant_image_ops: &[0, 1],
            ..case!(
                "PrintPreview",
                "PrintPreview",
                HorizontalKeys::None,
                Rtl::Mirror,
                // Narrow enough that the bar shows the SAME items under a
                // wider spelling (uppercase) as under the plain one: the rest
                // stand in its overflow menu either way.
                // And short enough that its page list and its side panel
                // scroll at EVERY reading scale (see the NodeGraph row).
                super::canvas_editor_fixtures::preview()
                    .width(480.)
                    .height(220.)
            )
        },
        Case {
            content_font_recipe: Some(ContentFontRecipe::Role(openapp_style::TypeStep::Body)),
            ..case!(
                "PivotView",
                "PivotView",
                HorizontalKeys::None,
                Rtl::Mirror,
                super::canvas_editor_fixtures::pivot()
                    .width(600.)
                    .height(360.)
            )
        },
        Case {
            content_font_recipe: Some(ContentFontRecipe::Role(openapp_style::TypeStep::Body)),
            ..case!(
                "SchedulerView",
                "SchedulerView",
                HorizontalKeys::None,
                Rtl::Mirror,
                super::canvas_editor_fixtures::scheduler()
                    .width(600.)
                    .height(360.)
            )
        },
        case!(
            "TokenField",
            "TokenField",
            HorizontalKeys::None,
            Rtl::Mirror,
            super::canvas_editor_fixtures::tokens()
                .width(600.)
                .height(360.)
        ),
        Case {
            content_font_recipe: Some(ContentFontRecipe::Role(openapp_style::TypeStep::Body)),
            ..case!(
                "KanbanBoard",
                "KanbanBoard",
                HorizontalKeys::None,
                Rtl::Mirror,
                super::canvas_editor_fixtures::board()
                    .width(600.)
                    .height(360.)
            )
        },
        case!(
            "TimelineView",
            "TimelineView",
            HorizontalKeys::None,
            Rtl::Mirror,
            super::canvas_editor_fixtures::timeline()
                .width(600.)
                .height(360.)
        ),
        case!(
            "NodeGraph",
            "NodeGraph",
            HorizontalKeys::None,
            Rtl::Mirror,
            // A width at which the bar's first overflowing item is the same
            // under a wider spelling (see the PrintPreview row).
            // And short enough that its connect panel scrolls at EVERY reading
            // scale: a viewport that only starts to overflow under a larger
            // scale flashes its bar on a fresh mount and not on the change
            // (the scroller's resize rule, not a stale frame).
            super::canvas_editor_fixtures::graph()
                .width(520.)
                .height(240.)
        ),
        Case {
            content_font_recipe: Some(ContentFontRecipe::Fixed(13.0)),
            content_font_family: Some("monospace-ui"),
            ..case!(
                "DiffView",
                "DiffView",
                HorizontalKeys::None,
                Rtl::Mirror,
                super::canvas_editor_fixtures::diff()
                    .width(600.)
                    .height(360.)
            )
        },
        case!("Button", "Button", HorizontalKeys::None, Rtl::Symmetric, button("OK"), disabled: button("OK").disabled(true)),
        // Variant cases: roles a widget reads only OFF its default (theme-roles).
        case!(
            "Button (Secondary)",
            "Button",
            HorizontalKeys::None,
            Rtl::Symmetric,
            button("OK").variant(ButtonVariant::Secondary)
        ),
        case!(
            "Button (Destructive)",
            "Button",
            HorizontalKeys::None,
            Rtl::Symmetric,
            button("OK").variant(ButtonVariant::Destructive)
        ),
        // Launch lane C: the link button (link ink, no fill, AxRole::Link).
        case!(
            "Button (Link)",
            "Button",
            HorizontalKeys::None,
            Rtl::Symmetric,
            button("OK")
                .variant(ButtonVariant::Link)
                .link_target("https://example.test/ok")
        ),
        case!(
            "ToggleButton",
            "ToggleButton", HorizontalKeys::None, Rtl::Symmetric,
            toggle_button("Bold", Signal::new(false)),
            disabled: toggle_button("Bold", Signal::new(false)).disabled(true)
        ),
        Case {
            invariant_stroked_marks: &[InvariantStroke::BoxTick],
            ..case!(
                "Checkbox",
                "Checkbox", HorizontalKeys::None, Rtl::Mirror,
                checkbox("Enable", Signal::new(true)),
                disabled: checkbox("Enable", Signal::new(true)).disabled(true)
            )
        },
        case!(
            "Switch",
            "Switch", HorizontalKeys::None, Rtl::Mirror,
            switch(Signal::new(true)),
            disabled: switch(Signal::new(true)).disabled(true)
        ),
        case!(
            "RadioGroup",
            "RadioGroup", HorizontalKeys::None, Rtl::Mirror,
            radio_group(Signal::new(0u8)).option(0u8, "A").option(1u8, "B"),
            disabled: radio_group(Signal::new(0u8))
                .option(0u8, "A")
                .option(1u8, "B")
                .disabled(true)
        ),
        case!(
            "Slider",
            "Slider", HorizontalKeys::Mirrored, Rtl::Mirror,
            slider(Signal::new(0.5_f32)),
            disabled: slider(Signal::new(0.5_f32)).disabled(true)
        ),
        case!(
            "RangeSlider",
            "RangeSlider", HorizontalKeys::Mirrored, Rtl::Mirror,
            range_slider(Signal::new((0.2_f32, 0.8_f32))),
            disabled: range_slider(Signal::new((0.2_f32, 0.8_f32))).disabled(true)
        ),
        case!(
            "Dial",
            "Dial", HorizontalKeys::Physical, Rtl::Invariant { reason: "Clockwise rotation and increasing values are physical conventions." },
            dial(Signal::new(0.5_f32)),
            disabled: dial(Signal::new(0.5_f32)).disabled(true)
        ),
        case!(
            "ProgressBar",
            "ProgressBar",
            HorizontalKeys::None,
            Rtl::Mirror,
            progress_bar(Signal::new(0.5_f32))
        ),
        case!(
            "ProgressSpinner",
            "ProgressSpinner",
            HorizontalKeys::None,
            Rtl::Invariant {
                reason: "Rotation phase and direction retain their physical convention."
            },
            progress_spinner()
        ),
        Case {
            invariant_image_ops: &[0, 1],
            ..case!(
                "NumberField",
                "NumberField", HorizontalKeys::ContentLtr, Rtl::Mirror,
                number_field(Signal::new(Some(5.0_f64))),
                disabled: number_field(Signal::new(Some(5.0_f64))).disabled(true)
            )
        },
        // Launch-widgets heat, lane A: the search field (a NumberField-shape
        // host over a chromeless text field), holding a query so its clear
        // button paints.
        // The magnifier and the clear mark are invariant glyph images (a
        // magnifier is not a direction glyph); their PLACES mirror.
        Case {
            invariant_image_ops: &[0, 1],
            ..case!(
                "SearchField",
                "SearchField",
                HorizontalKeys::ContentLtr,
                Rtl::Mirror,
                openapp_widgets::search_field(Signal::new("query".to_string()))
            )
        },
        case!(
            "TextField",
            "TextField", HorizontalKeys::ContentLtr, Rtl::Mirror,
            text_field(tf()).build(),
            disabled: text_field(tf()).disabled(true).build()
        ),
        case!(
            "TextArea",
            "TextArea", HorizontalKeys::ContentLtr, Rtl::Mirror,
            text_area(tf()).build(),
            disabled: text_area(tf()).disabled(true).build()
        ),
        case!(
            "RichTextField",
            "RichTextField", HorizontalKeys::ContentLtr, Rtl::Mirror,
            rich_text_field(rich()).build(),
            disabled: rich_text_field(rich()).disabled(true).build()
        ),
        case!(
            "RichTextArea",
            "RichTextArea", HorizontalKeys::ContentLtr, Rtl::Mirror,
            rich_text_area(rich()).build(),
            disabled: rich_text_area(rich()).disabled(true).build()
        ),
        Case {
            content_font_recipe: Some(ContentFontRecipe::Fixed(13.0)),
            content_font_family: Some("monospace-ui"),
            ..case!(
                "CodeArea",
                "CodeArea",
                HorizontalKeys::ContentLtr,
                Rtl::Mirror,
                code_area(EditHistory::new(openapp_text::GapBuffer::from(
                    "fn main() {}".to_string()
                )))
            )
        },
        Case {
            overlay_content_caret: true,
            ..case!(
                "Combobox",
                "Combobox", HorizontalKeys::ContentLtr, Rtl::Mirror,
                combobox::<String>(Signal::new("ap".to_string()))
                    .options(Signal::new(vec!["apple".to_string(), "apricot".to_string()]))
                    .option_label(|s: &String| s.clone()),
                disabled: combobox::<String>(Signal::new("ap".to_string())).disabled(true)
            )
        },
        Case {
            overlay_content_caret: true,
            ..case!(
                "FontPicker",
                "FontPicker",
                HorizontalKeys::ContentLtr,
                Rtl::Mirror,
                font_picker(Signal::new(installed_font_picker_family()))
            )
        },
        Case {
            overlay_invariant_images: &[1],
            ..case!(
                "Dropdown",
                "Dropdown", HorizontalKeys::None, Rtl::Mirror,
                dropdown(Signal::new("a")).option("a", "Apple").option("b", "Banana"),
                disabled: dropdown(Signal::new("a"))
                    .option("a", "Apple")
                    .option("b", "Banana")
                    .disabled(true)
            )
        },
        case!(
            "MenuButton",
            "MenuButton", HorizontalKeys::None, Rtl::Mirror,
            menu_button(menu_def()),
            disabled: menu_button(menu_def()).disabled(true)
        ),
        // R17: the bundled down chevron is non-directional artwork. Its
        // image rectangle reflects, while decoded local bytes stay identical;
        // the RTL component oracle checks exact count, geometry and artwork.
        Case {
            invariant_image_ops: &[0],
            overlay_invariant_images: &[0],
            ..case!(
                "SplitButton",
                "SplitButton", HorizontalKeys::None, Rtl::Mirror,
                split_button(Signal::new(false), menu_def()),
                disabled: split_button(Signal::new(false), menu_def()).disabled(true)
            )
        },
        case!(
            "Menu",
            "Menu",
            HorizontalKeys::None,
            Rtl::Mirror,
            menu(vec![
                MenuItem::item(
                    "New",
                    None,
                    "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:1155",
                    openapp_signals::Event::new()
                ),
                MenuItem::separator(),
                MenuItem::item(
                    "Open",
                    None,
                    "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:1157",
                    openapp_signals::Event::new()
                ),
            ])
        ),
        // w4-05: check art is invariant; its gutter placement reflects.
        Case {
            invariant_stroked_marks: &[InvariantStroke::MenuTick],
            entry: KeyboardEntry::Trigger {
                trigger: || {
                    Box::new(menu_button(MenuDef::new("Checked", vec![
                    MenuItem::item("Checked row", None, "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:1165", openapp_signals::Event::new()).checked(Signal::new(true)),
                    MenuItem::item("Plain row", None, "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:1166", openapp_signals::Event::new()),
                ])))
                },
                keys: &[
                    openapp_platform::Key::Tab,
                    openapp_platform::Key::Space,
                    openapp_platform::Key::ArrowDown,
                ],
            },
            ..case!(
                "Menu (checked)",
                "Menu",
                HorizontalKeys::None,
                Rtl::Mirror,
                menu(vec![
                    MenuItem::item(
                        "Checked row",
                        None,
                        "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:1171",
                        openapp_signals::Event::new()
                    )
                    .checked(Signal::new(true)),
                    MenuItem::item(
                        "Plain row",
                        None,
                        "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:1172",
                        openapp_signals::Event::new()
                    ),
                ])
            )
        },
        Case {
            entry: KeyboardEntry::Trigger {
                trigger: || Box::new(menu_button(submenu_def())),
                keys: &[
                    openapp_platform::Key::Tab,
                    openapp_platform::Key::Space,
                    openapp_platform::Key::ArrowDown,
                ],
            },
            ..case!(
                "Menu (submenu)",
                "Menu",
                HorizontalKeys::Popup,
                Rtl::Mirror,
                menu(submenu_def().items)
            )
        },
        // Card `w3-03`: a highlighted row is the SELECTION pair — the resting
        // off-default state that credits `selection` / `on_selection` (the
        // row an Arrow key or the pointer highlights, set through the menu's
        // public `cursor_signal` handle).
        case!(
            "Menu (highlighted)",
            "Menu",
            HorizontalKeys::None,
            Rtl::Mirror,
            {
                let m = menu(vec![
                    MenuItem::item(
                        "New",
                        None,
                        "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:1188",
                        openapp_signals::Event::new(),
                    ),
                    MenuItem::separator(),
                    MenuItem::item(
                        "Open",
                        None,
                        "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:1190",
                        openapp_signals::Event::new(),
                    ),
                ]);
                m.set_highlighted_for_test(Some(0));
                m
            }
        ),
        // The labels are long enough that label + horizontal padding beats the 80 px
        // base-width floor, so the spacing ramp decides the hugging box. Do not
        // shorten them.
        case!(
            "SegmentedControl",
            "SegmentedControl", HorizontalKeys::Mirrored, Rtl::Mirror,
            segmented_control(Signal::new(1u8))
                .segment(0u8, "Small print")
                .segment(1u8, "Medium print")
                .segment(2u8, "Large print"),
            disabled: segmented_control(Signal::new(1u8))
                .segment(0u8, "Small print")
                .segment(1u8, "Medium print")
                .segment(2u8, "Large print")
                .disabled(true)
        ),
        case!(
            "TabPanel",
            "TabPanel",
            HorizontalKeys::Mirrored,
            Rtl::Mirror,
            tab_panel(Signal::new(1u8))
                .tab(0u8, "One", text("first body"))
                .tab(1u8, "Two", text("second body"))
                .tab(2u8, "Three", text("third body"))
        ),
        case!(
            "Badge",
            "Badge",
            HorizontalKeys::None,
            Rtl::Mirror,
            badge(3u32)
        ),
        case!(
            "Badge (Success)",
            "Badge",
            HorizontalKeys::None,
            Rtl::Mirror,
            badge(3u32).severity(Severity::Success)
        ),
        case!(
            "Badge (Warning)",
            "Badge",
            HorizontalKeys::None,
            Rtl::Mirror,
            badge(3u32).severity(Severity::Warning)
        ),
        case!(
            "Badge (Info)",
            "Badge",
            HorizontalKeys::None,
            Rtl::Mirror,
            badge(3u32).severity(Severity::Info)
        ),
        case!(
            "Badge (Error)",
            "Badge",
            HorizontalKeys::None,
            Rtl::Mirror,
            badge(3u32).severity(Severity::Error)
        ),
        toast_info,
        toast_success,
        toast_warning,
        toast_error,
        Case {
            without_decorations: Some(DecorationReference {
                plain: || Box::new(text_field(tf()).build()),
                without_text: || {
                    Box::new(text_field(EditHistory::new(openapp_text::GapBuffer::new())).build())
                },
            }),
            ..case!(
                "TextField (misspelled)",
                "TextField",
                HorizontalKeys::ContentLtr,
                Rtl::Mirror,
                {
                    let field = text_field(tf()).build();
                    field.run_spellcheck_pass_for_test(FlagAll, openapp_geo::Locale::EN_US);
                    field
                }
            )
        },
        // theme-roles: an EMPTY editor paints its placeholder in the
        // `on_background_muted` role — the off-default state that credits it.
        case!(
            "TextField (placeholder)",
            "TextField",
            HorizontalKeys::None,
            Rtl::Mirror,
            text_field(EditHistory::new(openapp_text::GapBuffer::new()))
                .placeholder("Search")
                .build()
        ),
        case!(
            "Chip",
            "Chip", HorizontalKeys::None, Rtl::Mirror,
            chip("Tag"),
            disabled: chip("Tag").disabled(true)
        ),
        // w3-19 — an OPERABLE chip (its click event minted): a Tab stop and a
        // Button, so the focus-visual lanes measure a real chip stop. The
        // inert "Chip" above is the truthful negative (static, not a stop).
        Case {
            canonical_outline: Some(CanonicalOutlineRecipe::StockPill),
            ..case!(
                "Chip (clickable)",
                "Chip",
                HorizontalKeys::None,
                Rtl::Mirror,
                {
                    let c = chip("Tag");
                    let _ = c.clicked();
                    c
                }
            )
        },
        case!(
            "Avatar",
            "Avatar",
            HorizontalKeys::None,
            Rtl::Mirror,
            avatar("JS")
        ),
        case!(
            "Avatar (status)",
            "Avatar",
            HorizontalKeys::None,
            Rtl::Mirror,
            avatar("JS").status(AvatarStatus::Busy)
        ),
        case!(
            "Breadcrumb",
            "Breadcrumb",
            HorizontalKeys::Breadcrumb,
            Rtl::Mirror,
            // Opted into its `Navigation` node, so its chips publish as items
            // (family 4: the items of an item host are reachable by AT).
            breadcrumb(
                Signal::new(vec!["Home".to_string(), "Docs".to_string()]),
                |s: &String| s.clone()
            )
            .accessibility_label("Path")
        ),
        case!(
            "Divider",
            "Divider",
            HorizontalKeys::None,
            Rtl::Symmetric,
            divider()
        ),
        // Chart heat lane A: a titled two-series bar chart — grid, baseline,
        // bars, tick labels and title; the plot mirrors in RTL and ←/→ step
        // the marks mirrored (lane C's keyboard).
        case!(
            "Chart",
            "Chart",
            HorizontalKeys::Mirrored,
            Rtl::Mirror,
            openapp_widgets::Chart::from(
                openapp_widgets::bar_chart(vec![
                    ("Q1", 3.0, "A"),
                    ("Q2", 5.0, "A"),
                    ("Q1", 4.0, "B"),
                    ("Q2", 2.0, "B")
                ])
                .x(|r| r.0)
                .y(|r| r.1)
                .series(|r| r.2)
                .title("Units")
                // A fixed box: the nice ticks follow the plot's size, so a
                // sweep that re-hosts the case (a styled container, a hugging
                // row) sees the same tick labels.
                .width(320.0)
                .height(180.0)
            )
        ),
        case!(
            "GroupBox",
            "GroupBox",
            HorizontalKeys::None,
            Rtl::Mirror,
            group_box("Title").body(text("body"))
        ),
        case!(
            "DisclosureGroup",
            "DisclosureGroup",
            HorizontalKeys::None,
            Rtl::Mirror,
            disclosure_group("More", Signal::new(true))
        ),
        // w3-40 — ASYMMETRIC on purpose: three different-width items and the
        // overflow chip. Two equal pills are symmetric, so "mirrors its
        // non-text ink" passed without the toolbar mirroring anything.
        Case {
            canonical_outline: Some(CanonicalOutlineRecipe::StockPrimaryButton),
            ..case!(
                "Toolbar",
                "Toolbar",
                HorizontalKeys::Mirrored,
                Rtl::Mirror,
                asymmetric_toolbar()
            )
        },
        case!(
            "Sidebar",
            "Sidebar",
            HorizontalKeys::None,
            Rtl::Mirror,
            sidebar(column().child(text("nav")))
        ),
        // One mounted case keeps the live two-pane and mirrored-key contract.
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "Splitter",
                "Splitter",
                HorizontalKeys::Mirrored,
                Rtl::Mirror,
                splitter(vec![column().child(text("L")), column().child(text("R"))])
            )
        },
        case!(
            "ScrollArea",
            "ScrollArea",
            HorizontalKeys::None,
            Rtl::Mirror,
            scroll_area(
                column()
                    .child(text("a"))
                    .child(spacer_of(900.0))
                    .child(text("z"))
            )
        ),
        case!(
            "Container",
            "Container",
            HorizontalKeys::None,
            Rtl::Symmetric,
            container().body(text("boxed"))
        ),
        case!(
            "Text",
            "Text",
            HorizontalKeys::None,
            Rtl::Symmetric,
            text("Hello")
        ),
        // PR #230: a nonvisual polite live region — no paint, no extent, never
        // focused; its accessibility node is the whole widget.
        Case {
            fixture_contract: super::new_fixture_support::Contract::Nonvisual,
            ..case!(
                "Announcement",
                "Announcement",
                HorizontalKeys::None,
                Rtl::Symmetric,
                openapp_widgets::announcement("Saved")
            )
        },
        // Launch lane C: a paragraph whose link runs are Tab stops and AX links.
        case!(
            "Text (links)",
            "Text",
            HorizontalKeys::None,
            Rtl::Symmetric,
            openapp_widgets::text_spans([
                openapp_widgets::text_run("See "),
                openapp_widgets::text_run("docs").link("https://example.test/docs"),
                openapp_widgets::text_run(" or "),
                openapp_widgets::text_run("FAQ").link("https://example.test/faq"),
            ])
        ),
        case!(
            "LcdDisplay",
            "LcdDisplay",
            HorizontalKeys::None,
            Rtl::Invariant {
                reason: "Numerals remain LTR inside RTL scripts."
            },
            lcd_display("42")
        ),
        case!(
            "Icon",
            "Icon",
            HorizontalKeys::None,
            Rtl::Invariant {
                reason: "Nondirectional artwork preserves its authored orientation."
            },
            icon(glyph()).width(24.0)
        ),
        case!(
            "Icon (directional)",
            "Icon",
            HorizontalKeys::None,
            Rtl::Mirror,
            icon(glyph()).width(24.0).flip_in_rtl(true)
        ),
        case!(
            "CalendarView",
            "CalendarView",
            HorizontalKeys::Mirrored,
            Rtl::Mirror,
            calendar_view(date())
        ),
        case!(
            "DatePicker",
            "DatePicker", HorizontalKeys::None, Rtl::Mirror,
            date_picker(picked_date()),
            disabled: date_picker(picked_date()).disabled(true)
        ),
        case!(
            "TimePicker",
            "TimePicker", HorizontalKeys::None, Rtl::Mirror,
            time_picker(Signal::new(Time::from_hms(10, 30, 0))),
            disabled: time_picker(Signal::new(Time::from_hms(10, 30, 0))).disabled(true)
        ),
        case!(
            "DateTimePicker",
            "DateTimePicker", HorizontalKeys::None, Rtl::Mirror,
            date_time_picker(Signal::new(DateTime::new(
                CalendarDate::from_ymd(2026, 1, 15),
                Time::from_hms(10, 30, 0),
            ))),
            disabled: date_time_picker(Signal::new(DateTime::new(
                CalendarDate::from_ymd(2026, 1, 15),
                Time::from_hms(10, 30, 0),
            ))).disabled(true)
        ),
        // The open NoneRow still paints a non-directional slash (not a w4-05 glyph).
        Case {
            overlay_invariant_marks: 1,
            ..case!(
                "ColorWell",
                "ColorWell",
                HorizontalKeys::None,
                Rtl::Mirror,
                color_well(Signal::new(Some(CONTENT)))
            )
        },
        case!(
            "ColorPicker",
            "ColorPicker",
            HorizontalKeys::Mirrored,
            Rtl::Mirror,
            color_picker(Signal::new(CONTENT))
        ),
        Case {
            content_font_recipe: Some(ContentFontRecipe::Role(openapp_style::TypeStep::Body)),
            ..case!(
                "ListView",
                "ListView",
                HorizontalKeys::None,
                Rtl::Mirror,
                list_view(
                    VecModel::from(vec![
                        "one".to_string(),
                        "two".to_string(),
                        "three".to_string()
                    ]),
                    |s: &String, _| text(s.clone())
                )
                .selection(selected("two"), String::clone)
            )
        },
        Case {
            content_font_recipe: Some(ContentFontRecipe::Role(openapp_style::TypeStep::Small)),
            ..case!(
                "ColumnView",
                "ColumnView",
                HorizontalKeys::Columns,
                Rtl::Mirror,
                column_view(miller(), openapp_widgets::TreeCell::display)
                    .selection(Signal::new(openapp_model::Selection::single(10u64)))
            )
        },
        Case {
            content_font_recipe: Some(ContentFontRecipe::Role(openapp_style::TypeStep::Body)),
            ..case!(
                "VirtualList",
                "VirtualList",
                HorizontalKeys::None,
                Rtl::Mirror,
                virtual_list(RangeModel::new(0..20), |i: &usize, _| text(format!(
                    "row {i}"
                )))
            )
        },
        Case {
            content_font_recipe: Some(ContentFontRecipe::Role(openapp_style::TypeStep::Body)),
            ..case!(
                "TableView",
                "TableView",
                HorizontalKeys::None,
                Rtl::Mirror,
                table_view(sweep_table()).selection(
                    Signal::new(openapp_model::Selection::single(1)),
                    |table_row| table_row.index()
                )
            )
        },
        Case {
            content_font_recipe: Some(ContentFontRecipe::Fixed(
                openapp_style::TypeScale::baseline().small,
            )),
            ..case!(
                "SheetView",
                "SheetView",
                HorizontalKeys::Grid,
                Rtl::Mirror,
                sweep_sheet()
            )
        },
        case!(
            "TableView (asymmetric columns)",
            "TableView",
            HorizontalKeys::None,
            Rtl::Mirror,
            table_view(sweep_table_filled()).cell_template(|_, col, _| {
                button(if col.0 == 0 {
                    "First column"
                } else {
                    "Second column"
                })
                .variant(if col.0 == 0 {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
            })
        ),
        Case {
            // TreeGrid is the same TableView implementation with hierarchical source policy.
            source_identity: Some("TableView"),
            content_font_recipe: Some(ContentFontRecipe::Role(openapp_style::TypeStep::Body)),
            ..case!(
                "TreeGrid",
                "TreeGrid",
                HorizontalKeys::Tree,
                Rtl::Mirror,
                openapp_widgets::tree_grid(
                    miller(),
                    vec![
                        openapp_model::ColumnSpec::new(
                            0u8,
                            "Name",
                            openapp_model::ColumnWidth::Flex(2)
                        ),
                        openapp_model::ColumnSpec::new(
                            1u8,
                            "Value",
                            openapp_model::ColumnWidth::Flex(1)
                        )
                    ],
                    0,
                    |id, column, item| text(if column == 0 {
                        item.cloned().unwrap_or_default()
                    } else {
                        format!("{id}")
                    })
                )
                .unwrap()
                .expanded(Signal::new(std::collections::HashSet::from([0, 10])))
                .node_selection(Signal::new(openapp_model::Selection::single(10u64)))
            )
        },
        Case {
            content_font_recipe: Some(ContentFontRecipe::Role(openapp_style::TypeStep::Small)),
            ..case!(
                "Tree",
                "Tree",
                HorizontalKeys::Tree,
                Rtl::Mirror,
                sweep_tree_open().selection(Signal::new(openapp_model::Selection::single(1u32)))
            )
        },
        case!(
            "ReorderableColumn",
            "ReorderableColumn",
            HorizontalKeys::None,
            Rtl::Mirror,
            reorderable_column(
                Signal::new(vec![1u32, 2u32]),
                |x: &u32| *x,
                |x: &u32| text(format!("item {x}"))
            )
        ),
        case!(
            "SelectableRow",
            "SelectableRow",
            HorizontalKeys::None,
            Rtl::Mirror,
            selectable_row(text("row")).selected(Signal::new(true))
        ),
        Case {
            fixture_contract: super::new_fixture_support::Contract::EmptyStructure,
            nonempty_companion: Some(|| {
                Box::new(
                    wizard(Signal::new(0usize)).page(openapp_widgets::WizardPage::new(
                        "Details",
                        text("Wizard content"),
                    )),
                )
            }),
            ..case!(
                "Wizard",
                "Wizard",
                HorizontalKeys::None,
                Rtl::Mirror,
                wizard(Signal::new(0usize))
            )
        },
        case!(
            "NotificationBanner",
            "NotificationBanner",
            HorizontalKeys::None,
            Rtl::Mirror,
            notification_banner("Saved")
        ),
        case!(
            "NotificationBanner (Success)",
            "NotificationBanner",
            HorizontalKeys::None,
            Rtl::Mirror,
            notification_banner("Saved").level(Severity::Success)
        ),
        case!(
            "NotificationBanner (Warning)",
            "NotificationBanner",
            HorizontalKeys::None,
            Rtl::Mirror,
            notification_banner("Saved").level(Severity::Warning)
        ),
        case!(
            "NotificationBanner (Error)",
            "NotificationBanner",
            HorizontalKeys::None,
            Rtl::Mirror,
            notification_banner("Saved").level(Severity::Error)
        ),
        case!(
            "Dialog",
            "Dialog",
            HorizontalKeys::None,
            Rtl::Mirror,
            dialog(column().child(text("dialog body")))
        ),
        Case {
            raster_placement: RasterPlacement::Window,
            fixture_contract: super::new_fixture_support::Contract::Presented {
                observed: "ModalDialog",
            },
            ..case!(
                "ModalDialog",
                "ModalDialog",
                HorizontalKeys::None,
                Rtl::Mirror,
                modal_dialog(Signal::new(true), column().child(text("modal body")))
            )
        },
        Case {
            raster_placement: RasterPlacement::Window,
            fixture_contract: super::new_fixture_support::Contract::Presented {
                observed: "AboutDialog",
            },
            ..case!(
                "AboutDialog",
                "AboutDialog",
                HorizontalKeys::None,
                Rtl::Mirror,
                about_dialog(Signal::new(true))
            )
        },
        // Launch-widgets lane B: the alert / confirm templates present their
        // `ModalDialog` (the presented body the sweep measures).
        Case {
            raster_placement: RasterPlacement::Window,
            fixture_contract: super::new_fixture_support::Contract::Presented {
                observed: "ModalDialog",
            },
            ..case!(
                "Alert",
                "Alert",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::alert(Signal::new(true), "Saved")
                    .message("Your changes are saved.")
            )
        },
        Case {
            raster_placement: RasterPlacement::Window,
            fixture_contract: super::new_fixture_support::Contract::Presented {
                observed: "ModalDialog",
            },
            ..case!(
                "Confirm",
                "Confirm",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::confirm(Signal::new(true), "Discard changes?")
                    .message("Your edits will be lost.")
            )
        },
        Case {
            raster_placement: RasterPlacement::Window,
            fixture_contract: super::new_fixture_support::Contract::Presented {
                observed: "ModalDialog",
            },
            ..case!(
                "Confirm (destructive)",
                "Confirm",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::confirm(Signal::new(true), "Delete file?")
                    .message("This cannot be undone.")
                    .confirm_label("Delete")
                    .destructive()
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::EmptyStructure,
            nonempty_companion: Some(|| Box::new(form().row("Name", text_field(tf()).build()))),
            ..case!("Form", "Form", HorizontalKeys::None, Rtl::Mirror, form())
        },
    ];
    // w408 source-discovered identities. Each body case is constructed by
    // its real public owner; the typed fixture protocol opens/verifies the body.
    v.extend([
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "BadgedWidget",
                "BadgedWidget",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::WidgetBadge::badge(button("Inbox"), badge(3u32))
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "ChipGroup",
                "ChipGroup",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::chip_group(Signal::new(vec![
                    "One".to_string(),
                    "Two".to_string()
                ]))
                .chip_builder(|value: &String| chip(value.clone()))
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "Column",
                "Column",
                HorizontalKeys::None,
                Rtl::Mirror,
                column().child(text("Column content"))
            )
        },
        Case {
            focus_scope: FocusScope::AnchoredEditingTrigger,
            fixture_contract: super::new_fixture_support::Contract::PopupBody {
                trigger: "Combobox",
                observed: "ComboboxBody",
                open: super::new_fixture_support::Open::InputField,
            },
            ..case!(
                "ComboboxBody",
                "ComboboxBody",
                HorizontalKeys::None,
                Rtl::Mirror,
                combobox::<String>(Signal::new("a".to_string()))
                    .options(Signal::new(vec![
                        "apple".to_string(),
                        "apricot".to_string()
                    ]))
                    .option_label(|value: &String| value.clone())
            )
        },
        Case {
            raster_placement: RasterPlacement::Window,
            focus_at_open: FocusAtOpen::Yes,
            content_caret: true,
            fixture_contract: super::new_fixture_support::Contract::PopupBody {
                trigger: "CommandPalette",
                observed: "PaletteBody",
                open: super::new_fixture_support::Open::Visible,
            },
            ..case!(
                "CommandPalette",
                "CommandPalette",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::command_palette(Signal::new(true))
                    .items(Signal::new(vec!["Open".to_string(), "Close".to_string()]))
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "ContextMenuWrapper",
                "ContextMenuWrapper",
                HorizontalKeys::None,
                Rtl::Mirror,
                button("Context target").context_menu(|_, defaults| Some(
                    openapp_widgets::Menu::new(vec![defaults.item("Copy", "w408.copy")])
                ))
            )
        },
        Case {
            content: CALLER_PAINT_CONTENT,
            fixture_contract: super::new_fixture_support::Contract::CallerPaint,
            ..case!(
                "CustomPaint",
                "CustomPaint",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::custom_paint(
                    openapp_geo::Size {
                        width: 60.0,
                        height: 32.0
                    },
                    |painter, size| {
                        painter.fill_rect(
                            openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                                0.0,
                                0.0,
                                size.width,
                                size.height,
                            ),
                            &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(Color::rgb(
                                0x27, 0x93, 0xD1,
                            )),
                        );
                    }
                )
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "DockArea",
                "DockArea",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::dock_area(openapp_widgets::DockLayout::leaf(
                    openapp_widgets::DockPanelId::named("1")
                ))
                .panel(openapp_widgets::dock_panel(
                    openapp_widgets::DockPanelId::named("1"),
                    text("Dock content")
                ))
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "DockPanel",
                "DockPanel",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::dock_panel(
                    openapp_widgets::DockPanelId::named("1"),
                    text("Panel content")
                )
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::PopupBody {
                trigger: "Dropdown",
                observed: "DropdownBody",
                open: super::new_fixture_support::Open::Click,
            },
            ..case!(
                "DropdownBody",
                "DropdownBody",
                HorizontalKeys::None,
                Rtl::Mirror,
                dropdown(Signal::new("one"))
                    .option("one", "One")
                    .option("two", "Two")
            )
        },
        Case {
            // The ellipsis popup body is crate-private: the case is the
            // breadcrumb's, observed through the body it opens.
            source_identity: Some("Breadcrumb"),
            fixture_contract: super::new_fixture_support::Contract::PopupBody {
                trigger: "Breadcrumb",
                observed: "EllipsisSegmentList",
                open: super::new_fixture_support::Open::Ellipsis,
            },
            ..case!(
                "EllipsisSegmentList",
                "EllipsisSegmentList",
                HorizontalKeys::None,
                Rtl::Mirror,
                breadcrumb(
                    Signal::new(vec![
                        "Home".to_string(),
                        "Projects".to_string(),
                        "OpenApp".to_string(),
                        "Docs".to_string()
                    ]),
                    |value: &String| value.clone()
                )
                .collapse_threshold(2)
                .accessibility_role(openapp_a11y::AxRole::Navigation)
                .accessibility_label("w408 breadcrumbs")
                .width(160.0)
            )
        },
        Case {
            raster_placement: RasterPlacement::Window,
            focus_at_open: FocusAtOpen::Yes,
            fixture_contract: super::new_fixture_support::Contract::FindBar,
            ..case!(
                "FindBar",
                "FindBar",
                HorizontalKeys::None,
                Rtl::Mirror,
                text_area(tf()).build()
            )
        },
        Case {
            raster_placement: RasterPlacement::Window,
            focus_at_open: FocusAtOpen::Yes,
            invariant_stroked_marks: &[InvariantStroke::BoxTick],
            fixture_contract: super::new_fixture_support::Contract::Presented {
                observed: "FormDialog",
            },
            ..case!(
                "FormDialog",
                "FormDialog",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::form_dialog(
                    Signal::new(true),
                    super::new_fixture_support::FormFields
                )
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "Grid",
                "Grid",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::grid().child(text("Grid content"))
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            // The mounted `type_name` stays "Image"; the source identity is `ImageWidget` (card api-compat-residue).
            source_identity: Some("image::ImageWidget"),
            ..case!(
                "ImageWidget",
                "Image",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::image(openapp_paint::ImageSource::Bytes(std::sync::Arc::from(
                    include_bytes!("image_witness_48x24.png").as_slice()
                )))
                .width(48.0)
                .height(24.0)
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..Case {
                content_font_recipe: Some(ContentFontRecipe::Role(openapp_style::TypeStep::Small)),
                ..case!(
                    "InlineFilePicker",
                    "InlineFilePicker",
                    HorizontalKeys::None,
                    Rtl::Mirror,
                    super::new_fixture_support::files()
                )
            }
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "MenuBar",
                "MenuBar",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::MenuBar::new(menu_def())
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "MenuBarGroup",
                "MenuBarGroup",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::menu_bar_group(openapp_widgets::MenuBar::new(menu_def()))
            )
        },
        Case {
            raster_placement: RasterPlacement::Window,
            focus_at_open: FocusAtOpen::Yes,
            content_caret: true,
            fixture_contract: super::new_fixture_support::Contract::PopupBody {
                trigger: "CommandPalette",
                observed: "PaletteBody",
                open: super::new_fixture_support::Open::Visible,
            },
            ..case!(
                "PaletteBody",
                "PaletteBody",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::command_palette(Signal::new(true))
                    .items(Signal::new(vec!["Open".to_string(), "Close".to_string()]))
            )
        },
        // Launch-widgets heat, lane D: the popover (closed: its trigger is
        // what mounts) and THE popup panel as the open popover's body.
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "Popover",
                "Popover",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::popover(Signal::new(false), || text("Popover content"))
                    .trigger(button("Popover trigger"))
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::PopupBody {
                trigger: "Popover",
                observed: "PopupPanel",
                open: super::new_fixture_support::Open::Click,
            },
            ..case!(
                "PopupPanel",
                "PopupPanel",
                HorizontalKeys::None,
                Rtl::Mirror,
                {
                    // Opened as a user opens it: a click on the trigger sets `open`.
                    let open = Signal::new(false);
                    let trigger = button("Popover trigger");
                    trigger.clicked().listen({
                        let open = open.clone();
                        move |_| open.set(true)
                    });
                    openapp_widgets::popover(open, || text("Popover content")).trigger(trigger)
                }
            )
        },
        Case {
            content_caret: true,
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "RichDocArea",
                "RichDocArea",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::rich_doc_area()
            )
        },
        Case {
            source_identity: Some("rich_doc_area::page_content::RichDocPageContent"),
            content_font_recipe: Some(ContentFontRecipe::Fixed(20.0)),
            fixture_contract: super::new_fixture_support::Contract::Existing,
            ..case!(
                "RichDocPageContent",
                "RichDocPageContent",
                HorizontalKeys::None,
                Rtl::Mirror,
                mounted_page_content_fixture()
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "Row",
                "Row",
                HorizontalKeys::None,
                Rtl::Mirror,
                row().child(text("Row content"))
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::StructuralSpace,
            ..case!(
                "Spacer",
                "Spacer",
                HorizontalKeys::None,
                Rtl::Mirror,
                spacer_of(24.0)
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "Stack",
                "Stack",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::stack().child(text("Stack content"))
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::Mounted,
            ..case!(
                "Sticky",
                "Sticky",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::sticky(text("Sticky content"))
            )
        },
        Case {
            scoped_content: Some(|| Box::new(text("Explicit scope"))),
            fixture_contract: super::new_fixture_support::Contract::ExplicitTheme,
            ..case!(
                "ThemeScope",
                "ThemeScope",
                HorizontalKeys::None,
                Rtl::Mirror,
                openapp_widgets::with_theme(
                    openapp_style::ThemeSpec::light(),
                    text("Explicit scope")
                )
            )
        },
        Case {
            fixture_contract: super::new_fixture_support::Contract::DetachedTooltip,
            ..case!(
                "TooltipOverlay",
                "TooltipOverlay",
                HorizontalKeys::None,
                Rtl::Mirror,
                button("Tooltip target").tooltip("w408 live tooltip")
            )
        },
    ]);

    for c in &mut v {
        use openapp_a11y::AxRole;
        c.items = match c.name {
            "TabPanel" => Some(AxRole::Tab),
            // Segments and Miller rows publish NO item node today; the datum
            // names the role they must publish (family 4 adds them).
            "Breadcrumb" => Some(AxRole::ListItem),
            "ColumnView" => Some(AxRole::TreeItem),
            "ListView" | "TableView" => Some(AxRole::ListBoxOption),
            "CollectionView" => Some(AxRole::Cell),
            "Tree" => Some(AxRole::TreeItem),
            "TreeGrid" => Some(AxRole::Row),
            "Menu" => Some(AxRole::MenuItem),
            "Toolbar" => Some(AxRole::Button),
            "Text (links)" => Some(AxRole::Link),
            _ => None,
        };
        c.model_disabled = match c.name {
            "ListView" => Some((
                || {
                    Box::new(
                        list_view(three_rows(), |s: &String, _| text(s.clone()))
                            .selection(selected("two"), String::clone),
                    )
                },
                || {
                    Box::new(
                        list_view(three_rows(), |s: &String, _| text(s.clone()))
                            .row_enabled(|s: &String| s != "three")
                            .selection(selected("two"), String::clone),
                    )
                },
            )),
            "TableView" => Some((
                || {
                    Box::new(
                        table_view(sweep_table_filled())
                            .cell_template(|row, _, _| text(format!("row {row}")))
                            .selection(
                                Signal::new(openapp_model::Selection::single(1)),
                                |table_row| table_row.index(),
                            ),
                    )
                },
                || {
                    Box::new(
                        table_view(sweep_table_filled())
                            .cell_template(|row, _, _| text(format!("row {row}")))
                            .row_enabled(|table_row| {
                                let row = table_row.index();
                                row != 2
                            })
                            .selection(
                                Signal::new(openapp_model::Selection::single(1)),
                                |table_row| table_row.index(),
                            ),
                    )
                },
            )),
            "Tree" => Some((
                || {
                    Box::new(
                        sweep_tree_open()
                            .selection(Signal::new(openapp_model::Selection::single(1u32))),
                    )
                },
                || {
                    Box::new(
                        sweep_tree_open()
                            .row_enabled(|node: &SweepNode| node.0 != "beta")
                            .selection(Signal::new(openapp_model::Selection::single(1u32))),
                    )
                },
            )),
            "ColumnView" => Some((
                || {
                    Box::new(
                        column_view(miller(), openapp_widgets::TreeCell::display)
                            .selection(Signal::new(openapp_model::Selection::single(10u64))),
                    )
                },
                || {
                    Box::new(
                        column_view(miller(), openapp_widgets::TreeCell::display)
                            .row_enabled(|name: &String| name != "Bananas")
                            .selection(Signal::new(openapp_model::Selection::single(10u64))),
                    )
                },
            )),
            "Menu" => {
                Some((
                    || {
                        Box::new(menu(vec![
                        MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:1574", openapp_signals::Event::new()),
                        MenuItem::separator(),
                        MenuItem::item("Open", None, "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:1576", openapp_signals::Event::new()),
                    ]))
                    },
                    || {
                        Box::new(menu(vec![
                        MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.style_support.roster.rs:1581", openapp_signals::Event::new()),
                        MenuItem::separator(),
                        MenuItem::disabled("Open"),
                    ]))
                    },
                ))
            }
            _ => None,
        };
        {
            use openapp_platform::event::Key;
            c.entry = match c.name {
                // A menu is popup content: its trigger is reached, opened, and
                // an arrow walks onto a row.
                "Menu" | "Menu (highlighted)" => KeyboardEntry::Trigger {
                    trigger: || Box::new(menu_button(menu_def())),
                    keys: &[Key::Tab, Key::Space, Key::ArrowDown],
                },
                // (w3-19 → family 4: a SelectableRow is its own Tab stop —
                // the arrows between rows are the CONTAINER's cursor — so its
                // entry is the Tab alone, the default. VirtualList has no row
                // cursor either: it is the Tab stop and its arrows SCROLL.)
                _ => c.entry,
            };
        }
        // w5-62 — a dialog that takes its initial focus when it opens.
        // Launch lane B: alert / confirm focus their default button on open.
        if matches!(
            c.name,
            "AboutDialog" | "Alert" | "Confirm" | "Confirm (destructive)"
        ) {
            c.focus_at_open = FocusAtOpen::Yes;
        }
        match c.name {
            "ColorWell" => c.content = &[CONTENT],
            "ColorPicker" => c.content = COLOR_PICKER_GAMUT,
            "Avatar" | "Avatar (status)" => {
                c.derived = vec![Avatar::computed_background_color("JS", None)];
                c.resized = Some(|| Box::new(avatar("JS").size(48.0)));
            }
            _ => {}
        }
        c.overlay = match c.name {
            "Dropdown" | "Combobox" | "FontPicker" | "MenuButton" | "SplitButton"
            | "DatePicker" | "DateTimePicker" | "ColorWell" => Some(Overlay::Click),
            "TextField" | "TextArea" => Some(Overlay::RightClick),
            _ => None,
        };
    }
    v
}

/// The mount frame both lanes use: the widget inset from the window origin
/// (so an origin-anchored paint is visible as a defect) with a free band below
/// (so a pointer can be parked outside even a FILL widget).
pub const INSET: f32 = 24.0;

pub fn framed(w: Box<dyn Widget>) -> impl Widget {
    // A DEFINITE box around the widget: a fill-axis widget (List / Table /
    // Tree / TabPanel) collapses to nothing inside a hug row, and a collapsed
    // widget paints no chrome to audit.
    column()
        .child(spacer_of(INSET))
        .child(
            row()
                .child(spacer_of(INSET))
                .child(column().width(FRAME.width).height(FRAME.height).child(w)),
        )
        .child(spacer_of(48.0))
}

/// The definite box `framed` gives every widget.
pub const FRAME: openapp_geo::Size = openapp_geo::Size {
    width: 360.0,
    height: 260.0,
};

/// w3-40 — the roster's Toolbar: three items of different widths in a bar
/// too narrow for them, so the trailing ones overflow behind the "…" chip.
/// Nothing about it reads the same mirrored.
fn asymmetric_toolbar() -> openapp_widgets::Toolbar {
    let mut bar = toolbar()
        .collapse_priority(openapp_widgets::CollapsePriority::RightToLeft)
        .width(150.0);
    for label in ["A", "Bold", "Superscript", "Italic"] {
        bar = bar.child_with_popup_builder(button(label), move || Box::new(button(label)));
    }
    bar
}
