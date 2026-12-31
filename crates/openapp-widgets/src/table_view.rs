//! A virtualized table over a reactive TableModel.
//! Model getters track publication through normal signal dependencies, including
//! prepared column geometry and rendered cells. The view owns no model listener,
//! window-attribution closure or repaint fallback.

#![allow(clippy::type_complexity)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;

use crate::table_source::TableViewSource;
use openapp_geo::space::{Committed, Content, Local, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{finitize_length, Alignment, Size, WidgetId};
use openapp_model::TableModel;
use openapp_model::{ColumnSort, Selection, SortOrder};
use openapp_paint::{ParagraphPlacement as _, TextBox};
use openapp_platform::{CursorIcon, EventResult, Key, Modifiers, MouseButton, UiEvent};

// `SignalSetFallback` (P4.7.3 idiom — matches `tab_panel.rs`/`radio.rs`):
// `drag_state.set(..)` writes a `Signal<Option<crate::splitter::DividerDrag<(M::ColumnId, f32)>>>`
// whose `T` is generic-over-the-model (not statically `Debug`), so the bound-free
// `SignalSetFallback::set` is selected (identical write, no §15.3 value payload).
use openapp_signals::{ReadSignal, Signal, SignalSetFallback};

use openapp_style::{AccessibilityPreferences, StyleProps, StyleSlots, StyleTarget, Styleable};

use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget};

use crate::scroll::ScrollController;

/// The sticky header band's floor in logical pixels (the band never resolves
/// shorter); the resolved band is [`TableView::header_height`].
const HEADER_FLOOR: f32 = 28.0;

/// The widest an [`openapp_model::ColumnWidth::Auto`] column grows to
/// (logical px): a column of very long cells stays beside its neighbours.
const AUTO_MAX_WIDTH: f32 = 640.0;

/// The identity salt of a column header's accessibility item: a header's item
/// key is the hash of `(salt, column id)`, apart from every row key.
const HEADER_AX_SALT: &str = "table-view-column-header";

/// Half-width (in logical px) of the grab band on each side of a column
/// divider's right-edge x — the [`crate::Sidebar`]/[`crate::Splitter`] grab
/// half-band (`HANDLE_HIT_HALF_WIDTH = 4.0`, `sidebar.rs:134`;
/// `SPLIT_HANDLE_HIT_HALF_WIDTH = 4.0`, `splitter.rs:87`). A MouseDown / hover
/// within this band of a *resizable* column's right edge engages the divider.
const COLUMN_HANDLE_HIT_HALF_WIDTH: f32 = 4.0;

/// Minimum width a column can be dragged to (logical px) — a drag cannot
/// collapse a column to `<= 0` and desync the `column_extents` x-accumulator.
/// Mirrors `Sidebar`'s `.clamp(min_width, max_width)` floor (`sidebar.rs:1010`).
const COLUMN_MIN_WIDTH: f32 = 24.0;

/// The gap (logical px) between the sorted column's order chevron and the
/// header band's trailing edge.
const SORT_CHEVRON_INSET: f32 = 6.0;

// Every width-ingestion boundary in `compute_extents` and the divider-drag delta
// reads `finitize_length(v).max(floor)`, so no `NaN` / `±Inf` width can reach
// paint, hit-test or the scroll-metric commit.

/// A virtualized, rows × columns Model-view widget over a
/// [`openapp_model::TableModel`]-backed source.
///
/// Built ON the [`VirtualList`](crate::VirtualList) substrate: it
/// reuses the visible-window virtualization (the `[first_row, count)` window
/// math + clip-to-bounds), model read tracking, and the selection /
/// scroll model patterns from [`ListView`](crate::ListView). The
/// ONLY net-new surface is **columns + headers**: the per-column x-extent
/// layout from [`ColumnSpec`](openapp_model::ColumnSpec) /
/// [`openapp_model::ColumnWidth`], and the sticky header row.
///
/// ONE widget / ONE Taffy node ([`Widget::children`] empty — mirrors
/// `Tree<N>`); the header + per-cell widgets are pure paint output (the
/// virtualization guarantee). Model data is observed through tracked getters.
///
/// Generic over the model `M: TableViewSource`, monomorphized at the use site
/// (Path A — the model is held by value, no `Box<dyn ...>` indirection).
/// `M::Item: Clone + 'static` is the **view-side** consumer bound (DD-D).
///
/// # Keyboard
///
/// The row keys match [`ListView`](crate::ListView): Up/Down, Page Up/Down and
/// Home/End move the current row and select it alone, Shift with Up/Down or
/// Page Up/Down extends the selection from the anchor, Space toggles the current row,
/// Select All (Cmd+A on macOS, Ctrl+A elsewhere) selects every enabled row of a
/// multiple-selection table, and Enter activates the current row. Left and
/// Right reveal the next column (in a tree grid they collapse and expand).
/// Keys pressed inside a cell's own editor or control stay with it.
///
/// # Builder methods
///
/// - [`table_view`] / [`TableView::new`] — construct from a model value.
/// - [`TableView::cell_template`] — the per-cell composition
///   (`Fn(usize, ColumnId, &Item) -> impl Widget`).
/// - [`TableView::row_height`] — fix the per-body-row height (default: the
///   row type × the density).
/// - [`TableView::selection`] — bind a keyed
///   [`Selection`] signal; the key follows its row.
/// - [`TableView::activated`] — the event a row's activation publishes.
/// - [`TableView::scroll`] — inject a shared [`ScrollController`].
/// - [`TableView::sort`] — share the table's sort: a click on a
///   [`sortable`](openapp_model::ColumnSpec::sortable) column's header writes it.
pub struct TableView<M: TableViewSource, K = usize>
where
    M::Item: Clone + 'static,
    M::ColumnId: Send,
    K: Clone + Eq + Hash + Send + Sync + 'static,
{
    sizing: openapp_widget::LayoutStyle,
    pub(crate) hierarchy: Option<Rc<dyn crate::table_source::TableHierarchy>>,
    row_enabled: Option<std::rc::Rc<dyn Fn(&TableRow<'_, M>) -> bool>>,
    /// One private owner shared with the current-geometry derivation; no Clone bound on M.
    model: Rc<M>,
    /// The user's per-cell composition: `Fn(row, ColumnId, &Item) -> impl
    /// Widget`. A row's cells are MOUNTED — built once when
    /// the row enters the band, as children of the row's node. Defaults to
    /// an empty cell
    /// (paints nothing) until [`TableView::cell_template`] is called.
    cell_template: Rc<dyn Fn(usize, M::ColumnId, &M::Item) -> Box<dyn Widget>>,
    /// The selection, keyed by the model: the app's key over
    /// each row once bound through [`TableView::selection`], so it follows its
    /// row through every reorder; until then the table's own selection, keyed
    /// by row position (no identity was given).
    selected: openapp_signals::SignalBinding<Selection<K>>,
    /// Preserve mounted editors by key. Only
    /// [`TableView::selection_retaining_rows`] turns it on, and every builder
    /// that carries it supplies stable keys.
    retain_rows: bool,
    retained_columns: RefCell<(Vec<M::ColumnId>, u64)>,
    /// The live rows as keys — the one position ↔ key translation.
    keys: crate::row_keys::KeysOf<M, K>,
    cursor: crate::row_cursor::RowCursor<'static, K>,
    /// Viewport scroll offset. `offset.get().y` picks the visible body window
    /// (`scroll.rs:97`). The header is STICKY — it does NOT scroll with
    /// `offset.y`; only the body window does. Owned by default; inject a shared
    /// one via [`TableView::scroll`].
    scroll: ScrollController,
    /// This table as mounted: the row follow and the column reveal
    /// go through the engine (`MountedNode::reveal_content`). `None` detached.
    mounted: std::cell::Cell<Option<openapp_widget::MountedNode>>,
    /// The explicit per-body-row height
    /// ([`TableView::row_height`]); `None`: the row type × the density.
    explicit_row_height: Option<f32>,
    /// The sticky header labels' LABEL part (ink + type size).
    header_label_style: openapp_widget::LabelStyle,
    /// Read-only handle to the runtime's committed node bounds.
    geometry_bounds: openapp_widget::GeometryBounds,
    identity: openapp_widget::IdPublication,
    focus_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    /// Prepared column positions shared by paint and interaction queries.
    prepared_geometry: Rc<openapp_widget::PreparedGeometry<Rc<TableGeometry<M::ColumnId>>>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<std::cell::Cell<u64>>,
    /// The band's MOUNTED rows: one
    /// `ItemRow` per row key, its template a row of the columns' cells.
    rows: openapp_widget::ItemRows<K>,
    /// The band gate: the band of rows the scroll offset, the body viewport,
    /// the row count and the pitch select — a layout that reads it re-runs
    /// only when a row enters or leaves the band.
    band: ReadSignal<std::ops::Range<usize>>,
    /// The row pitch the band gate reads (the layout writes it).
    band_pitch: Rc<std::cell::Cell<f32>>,
    /// Per-column WIDTH OVERRIDE, keyed by `M::ColumnId` (NOT positional). Empty
    /// until a `resizable = true` divider is dragged; a present entry overrides
    /// the [`ColumnSpec::width`](openapp_model::ColumnSpec) for that column
    /// inside [`TableView::column_extents`]. Id-keyed (not a `Vec<f32>`) so a
    /// future `ColumnsChanged` reorder/insert cannot silently re-target a saved
    /// width onto the wrong column. Read in `column_extents` (self-managing —
    /// the `Sidebar::width`/`Splitter::sizes` Signal idiom, NOT a reactive node).
    column_widths: openapp_signals::SignalBinding<HashMap<M::ColumnId, f32>>,
    /// The once-per-state latch of the debug diagnostic a table
    /// with NO columns (no declared width) raises when committed 0 wide.
    fill_latch: crate::virtual_list::widget::FillWidthLatch,
    /// The table's sort, written by a click on a sortable column's header and
    /// marked on the sorted column's header. The app applies it to its model.
    sort: openapp_signals::SignalBinding<Option<ColumnSort<M::ColumnId>>>,
    /// The natural width of the widest cell each `Auto` column has shown, at
    /// the model's content revision it was measured under. Rows measure their
    /// cells as they are built: a scroll only widens a column (no jitter), a
    /// content change measures afresh.
    auto_cells: Signal<(u64, HashMap<M::ColumnId, f32>)>,
    /// In-flight divider drag, `None` when idle — the same `DividerDrag` shape
    /// `Splitter` and `Sidebar` hold.
    drag_state: Signal<Option<crate::splitter::DividerDrag<(M::ColumnId, f32)>>>,

    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    /// styleable-adoption family 4 — the table's ONE style storage, resolved
    /// over [`openapp_style::defaults::collection_slots`] (for the table's own
    /// focus bit) per surface through [`openapp_widget::ItemSurfaces`]: the
    /// table's box, the body row under the pointer, the selected row. The
    /// `selected` slot is the one spelling of the selected-row look.
    slots: StyleSlots<StyleProps>,
    /// The storage `.disabled(..)` writes, handed to the
    /// runtime's DISABLED producer.
    is_disabled: openapp_widget::MaybeSignal<bool>,
    /// The body rows' pointer state, written by the runtime
    /// (this table is their item host; the header band is no item).
    items: openapp_widget::ItemPointerState<K>,
    /// Row activation: Enter on the current row, a double click on a row.
    activated: Rc<crate::lazy_event::LazyEvent<K>>,
}

#[derive(PartialEq)]
struct TableGeometry<C> {
    columns: Rc<Vec<(C, f32, f32)>>,
    header_height: f32,
    row_pitch: f32,
}

fn table_header_font(
    theme: &openapp_style::ComputedStyle,
    declared: Option<&StyleProps>,
    part: &openapp_widget::LabelStyle,
) -> f32 {
    // Card `w3-21`: the header LABEL part over the declared size.
    crate::typography::label_part_font_size(
        theme,
        theme.type_scale.small,
        declared
            .and_then(|props| props.font_size.as_ref())
            .map(|value| value.get()),
        part,
    )
}
fn table_header_height(
    theme: &openapp_style::ComputedStyle,
    declared: Option<&StyleProps>,
    part: &openapp_widget::LabelStyle,
) -> f32 {
    HEADER_FLOOR.max(
        crate::typography::label_size(theme, "Ag", table_header_font(theme, declared, part)).height
            + 15.0,
    )
}
/// The body-row pitch: an explicit `row_height`, else the
/// table's row type (the header's: the Small step or the declared size, which
/// the cells inherit) × the cascade's density.
fn table_row_pitch(
    theme: &openapp_style::ComputedStyle,
    declared: Option<&StyleProps>,
    explicit: Option<f32>,
    native_controls: bool,
) -> f32 {
    explicit.unwrap_or_else(|| {
        let pitch = crate::typography::row(
            theme,
            theme.type_scale.small,
            crate::typography::RowType::Declared(
                declared
                    .and_then(|props| props.font_size.as_ref())
                    .map(|value| value.get()),
            ),
        )
        .pitch;
        if native_controls {
            let line = crate::typography::line_box(
                theme,
                openapp_style::defaults::LineBoxRole::Text,
                theme.font_size,
            );
            pitch.max(crate::field_chrome::row_height(line) + theme.spacing.xs)
        } else {
            pitch
        }
    })
}
/// The width of each [`openapp_model::ColumnWidth::Auto`] column: its header
/// label's natural width (with the sort chevron's room when it is sortable)
/// or the widest cell it has shown (`cells`), whichever is wider, within
/// [`COLUMN_MIN_WIDTH`] ..= [`AUTO_MAX_WIDTH`].
fn table_auto_widths<C: Copy + Eq + Hash>(
    columns: &[openapp_model::ColumnSpec<C>],
    theme: &openapp_style::ComputedStyle,
    declared: Option<&StyleProps>,
    part: &openapp_widget::LabelStyle,
    cells: &HashMap<C, f32>,
) -> HashMap<C, f32> {
    let font = table_header_font(theme, declared, part);
    columns
        .iter()
        .filter(|spec| matches!(spec.width, openapp_model::ColumnWidth::Auto))
        .map(|spec| {
            let label = if spec.label.is_empty() {
                0.0
            } else {
                crate::typography::label_size(theme, &spec.label, font).width
            };
            let chevron = if spec.sortable {
                crate::glyph_icon::glyph_side(font) + 2.0 * SORT_CHEVRON_INSET
            } else {
                0.0
            };
            let cell = cells.get(&spec.id).copied().unwrap_or(0.0);
            let width = finitize_length((label + chevron).max(cell));
            (spec.id, width.clamp(COLUMN_MIN_WIDTH, AUTO_MAX_WIDTH))
        })
        .collect()
}

/// An `Auto` column's width from [`table_auto_widths`]; the resize floor
/// before it is known.
fn auto_width<C: Eq + Hash>(auto: &HashMap<C, f32>, column: &C) -> f32 {
    auto.get(column).copied().unwrap_or(COLUMN_MIN_WIDTH)
}

/// A cell's natural (unconstrained) width, when the cell can say: a measured
/// leaf's max-content width, else its intrinsic width. A composite cell that
/// answers neither leaves its column to its header.
fn natural_cell_width(cell: &dyn Widget, ctx: &openapp_widget::MeasureCtx<'_>) -> Option<f32> {
    if let Some(measure) = cell.measure_context(ctx) {
        return Some(
            measure(openapp_widget::MeasureInput::new(None, None))
                .size
                .width,
        );
    }
    cell.intrinsic_size(ctx).map(|size| size.size().width)
}

/// Measure the cells of a row just built (`cells`, by column) that sit in an
/// `Auto` column, and widen the measured widths in `auto_cells` to them. The
/// measurements belong to the content `revision`: a newer revision starts
/// afresh (its band is rebuilt whole), the same revision only widens. Writes
/// only when a width grows.
fn measure_auto_cells<C: Copy + Eq + Hash + 'static>(
    columns: &[openapp_model::ColumnSpec<C>],
    cells: &[(C, Box<dyn Widget>)],
    ctx: &openapp_widget::MeasureCtx<'_>,
    revision: u64,
    auto_cells: &Signal<(u64, HashMap<C, f32>)>,
) {
    let (seen, mut widths) = auto_cells.peek();
    let fresh = seen != revision;
    if fresh {
        widths.clear();
    }
    let mut grew = false;
    for (column, cell) in cells {
        let auto = columns.iter().any(|spec| {
            spec.id == *column && matches!(spec.width, openapp_model::ColumnWidth::Auto)
        });
        if !auto {
            continue;
        }
        let Some(width) = natural_cell_width(cell.as_ref(), ctx).map(finitize_length) else {
            continue;
        };
        let known = widths.entry(*column).or_insert(0.0);
        if width > *known {
            *known = width;
            grew = true;
        }
    }
    if fresh || grew {
        auto_cells.set((revision, widths));
    }
}

/// Pass 1 of the column policy, shared by the placement
/// ([`table_column_extents`]) and the table's preferred width
/// ([`table_preferred_width`]): the width the columns reserve (Fixed, Auto at
/// its measured width, a resized column at its override), the total flex
/// weight, and how many (un-resized) Flex columns share the leftover.
fn table_column_reservation<C: Copy + Eq + Hash>(
    columns: &[openapp_model::ColumnSpec<C>],
    overrides: &HashMap<C, f32>,
    auto: &HashMap<C, f32>,
) -> (f32, u32, usize) {
    // An overridden column contributes its override width to `reserved`
    // (NOT its spec width) so the `leftover` the remaining non-overridden
    // Flex columns re-divide is correct.
    let mut total_flex_weight: u32 = 0;
    let mut flex_columns = 0usize;
    let mut reserved: f32 = 0.0;
    for spec in columns {
        if let Some(&override_w) = overrides.get(&spec.id) {
            // Finiteness-SSOT: an `+Inf`/`NaN` override collapses to the MIN
            // floor (it can never inflate `reserved` to a non-finite value).
            reserved += finitize_length(override_w).max(COLUMN_MIN_WIDTH);
            continue;
        }
        // The column sizes itself at home (api-h2 lane E2): a Flex column
        // shares the leftover; Fixed and Auto reserve their width.
        // Finiteness-SSOT: a `Fixed(+Inf)`/`Fixed(NaN)` spec collapses to 0.
        if let Some(weight) = spec.width.flex_weight() {
            total_flex_weight += weight as u32;
            flex_columns += 1;
        } else {
            reserved += finitize_length(spec.width.resolve(auto_width(auto, &spec.id), |_| 0.0));
        }
    }
    (reserved, total_flex_weight, flex_columns)
}
/// The table's preferred (max-content) width is its DECLARED
/// column policy, never its rows: the reserved width (Fixed, Auto, resized)
/// plus each Flex column at its minimum, the resize floor
/// ([`COLUMN_MIN_WIDTH`]). A table alone in a hugging parent takes this width.
fn table_preferred_width<C: Copy + Eq + Hash>(
    columns: &[openapp_model::ColumnSpec<C>],
    overrides: &HashMap<C, f32>,
    auto: &HashMap<C, f32>,
) -> f32 {
    let (reserved, _, flex_columns) = table_column_reservation(columns, overrides, auto);
    reserved + flex_columns as f32 * COLUMN_MIN_WIDTH
}
fn table_column_extents<C: Copy + Eq + Hash>(
    columns: &[openapp_model::ColumnSpec<C>],
    available_width: f32,
    overrides: &HashMap<C, f32>,
    auto: &HashMap<C, f32>,
) -> Vec<(C, f32, f32)> {
    // Pass 1: total weight + reserved (Fixed + Auto + overridden).
    let (reserved, total_flex_weight, _) = table_column_reservation(columns, overrides, auto);

    // Leftover for the (non-overridden) Flex columns (never negative; and
    // finite since `reserved` is now finitized and `available_width` is the
    // already-finitized painted bounds width).
    let leftover = (available_width - reserved).max(0.0);

    // Pass 2: walk in display order, accumulating the x-start.
    let mut out = Vec::with_capacity(columns.len());
    let mut x = 0.0_f32;
    for spec in columns {
        let w = if let Some(&override_w) = overrides.get(&spec.id) {
            // Resized → the pinned override width (finitized + min-clamped).
            finitize_length(override_w).max(COLUMN_MIN_WIDTH)
        } else {
            finitize_length(spec.width.resolve(auto_width(auto, &spec.id), |weight| {
                if total_flex_weight == 0 {
                    0.0
                } else {
                    leftover * (weight as f32) / (total_flex_weight as f32)
                }
            }))
        };
        out.push((spec.id, x, w));
        x += w;
    }
    out
}

impl<M: TableViewSource, K: Clone + Eq + Hash + Send + Sync + 'static> TableView<M, K>
where
    M::Item: Clone + 'static,
    M::ColumnId: Send,
{
    fn header_font(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        table_header_font(theme, self.style_properties(), &self.header_label_style)
    }
    fn prepared_header_height(&self) -> f32 {
        self.prepared_geometry
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
            .header_height
    }
    /// **The sticky header band's height under `cascade`** — the band the
    /// table lays out, paints and hit-tests: the header label's line box (the
    /// Small step, or this table's `Styled::font_size`) plus its 15 px of
    /// insets, never shorter than 28 px. Theme-aware and readable before the
    /// table is prepared, so a caller can size a viewport around it (the
    /// body starts here).
    pub fn header_height(&self, cascade: &openapp_style::ComputedStyle) -> f32 {
        table_header_height(cascade, self.style_properties(), &self.header_label_style)
    }
    /// The body-row pitch the prepared geometry carries — the cascade-less
    /// paths' (keys, hit, items) read of [`table_row_pitch`].
    fn row_pitch(&self) -> f32 {
        self.prepared_geometry
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
            .row_pitch
    }
    /// The keyboard's read of the pitch: a key can arrive before the first
    /// layout, when there is no viewport yet (and so no pitch to page by or
    /// reveal into).
    fn prepared_row_pitch(&self) -> Option<f32> {
        self.prepared_geometry
            .get()
            .map(|geometry| geometry.row_pitch)
    }
    /// [`table_row_pitch`] under `theme` — the paths that hold a cascade.
    fn measured_row_pitch(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        table_row_pitch(
            theme,
            self.style_properties(),
            self.explicit_row_height,
            self.hierarchy.is_some(),
        )
    }
    /// Set a live row eligibility predicate over the ROW ([`TableRow`],
    /// the one row argument of the four row collections). Navigation
    /// and activation consult current row data, never a child's paint state.
    pub fn row_enabled(mut self, predicate: impl Fn(&TableRow<'_, M>) -> bool + 'static) -> Self {
        self.row_enabled = Some(std::rc::Rc::new(predicate));
        self
    }

    fn select_pressed_row(&self, modifiers: Modifiers) -> bool {
        if self.is_disabled.get() {
            return false;
        }
        let Some(key) = self.items.peek().hovered else {
            return false;
        };
        let rows = crate::row_keys::ClickOrder::new(
            &self.selected,
            &key,
            modifiers,
            self.keys(),
            self.enabled_rows().as_deref(),
        );
        crate::row_keys::click_row(&self.selected, key, modifiers, rows);
        true
    }

    /// Disable the table: it takes no pointer or keyboard input
    /// and the runtime dims it in one layer. A single ROW is disabled through
    /// [`Self::row_enabled`]. Accepts a static value or a signal.
    pub fn disabled(mut self, disabled: impl Into<openapp_widget::MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// The selected row and the table's per-surface looks — the ONE decision
    /// the paint (box, row washes, selected band, cell
    /// ink) and the cell preparation (the ink a cell shapes in) both read: a
    /// subscribing selection read, so a selection write repaints AND
    /// re-prepares, and the one item resolver over the stock pack for the
    /// table's own focus bit (`psr`), with the pointer rungs washing `ground`.
    fn row_looks(
        &self,
        parent: &openapp_style::ComputedStyle,
        theme: &openapp_style::Theme,
        psr: crate::pseudo_state_paint::PseudoStateRead,
        ground: openapp_style::GroundRole,
    ) -> (
        crate::row_keys::SelectedRows<K>,
        openapp_widget::ItemSurfaces,
    ) {
        let looks = openapp_widget::ItemSurfaces::resolve(
            parent,
            &self.slots,
            &openapp_style::defaults::collection_slots(theme, psr.focused(), ground),
            AccessibilityPreferences::default(),
            psr.states(),
        );
        (
            crate::row_keys::SelectedRows {
                selection: self.selected.get(),
                keys: self.keys(),
            },
            looks,
        )
    }

    /// Whether a pointer rung re-inks row content — the resolver's answer
    /// ([`crate::pseudo_state_paint::pointer_rungs_ink`]) over the stock pack.
    fn pointer_inks(
        &self,
        parent: &openapp_style::ComputedStyle,
        theme: &openapp_style::Theme,
    ) -> bool {
        crate::pseudo_state_paint::pointer_rungs_ink(
            parent,
            theme,
            &self.slots,
            &openapp_style::defaults::collection_slots(
                theme,
                false,
                openapp_style::GroundRole::Background,
            ),
        )
    }

    /// Set the per-cell delegate: `(row_index, ColumnId, &Item) -> impl
    /// Widget`. The produced widget is MOUNTED: built once when its row
    /// enters the visible band, as a child of the row's node, and laid out
    /// into the column's x-extent.
    pub fn cell_template<W: Widget + 'static>(
        mut self,
        f: impl Fn(usize, M::ColumnId, &M::Item) -> W + 'static,
    ) -> Self {
        self.cell_template = Rc::new(move |row, col, item| f(row, col, item).into_boxed_widget());
        self
    }

    /// [`Self::selection`] that also preserves mounted editors across content
    /// updates and reorders. The key that binds the selection is the row
    /// identity, so retention cannot be requested without stable keys. Mutable
    /// cell contents must use live bindings/reactive reads; template row indices
    /// and values are initial snapshots only. Column identity/order changes
    /// rebuild the cell structure. Rows leaving the mounted band still retire
    /// their widgets and scopes.
    pub fn selection_retaining_rows<K2>(
        self,
        signal: impl Into<openapp_signals::SignalBinding<Selection<K2>>>,
        key: impl Fn(&TableRow<'_, M>) -> K2 + 'static,
    ) -> TableView<M, K2>
    where
        K2: Clone + Eq + Hash + Send + Sync + 'static,
    {
        let mut view = self.selection(signal, key);
        view.retain_rows = true;
        view
    }

    /// Row activation, distinct from selection: Enter on the current row and
    /// a double click on a row publish that row's key. A disabled row does not
    /// activate. Take the event after [`selection`](Self::selection): binding a
    /// selection re-keys the table, and the event carries the bound key.
    pub fn activated(&self) -> openapp_signals::Event<K> {
        self.activated.get()
    }

    /// Fix the per-body-row height in logical pixels. The explicit height
    /// wins; the density sets the default (the row type × the theme's
    /// [`openapp_style::Density`]). Clamped to a minimum of `1.0`
    /// so the window math never divides by zero (mirrors `Tree`/`VirtualList`'s
    /// floor).
    pub fn row_height(mut self, h: f32) -> Self {
        self.explicit_row_height = Some(h.max(1.0));
        self
    }

    /// Style the sticky header labels — a
    /// [`LabelStyle`](openapp_widget::LabelStyle) part: their ink (unset: the
    /// table's) and type size (unset or invalid: the table's declared size,
    /// else the Small step), WITHOUT the body — `Styled::font_size` sizes both.
    /// The size is read by the header band's measure AND its paint.
    pub fn header_label_style(mut self, style: openapp_widget::LabelStyle) -> Self {
        self.header_label_style = style;
        self
    }

    /// Bind the selection to `signal`, KEYED by `key` over each row:
    /// the selection holds the rows' keys, so it follows its row
    /// through a sort, a filter, a move or an insert, and a key the model no
    /// longer has drops out of it (no other row takes its place). The key is
    /// required with the binding; an unbound table's own selection is keyed
    /// by row position. The bound signal carries its own `SelectionMode`
    /// (default [`openapp_model::SelectionMode::Single`]). Configure it with
    /// `Selection::new(mode)`; binding never mutates the application state.
    pub fn selection<K2>(
        self,
        signal: impl Into<openapp_signals::SignalBinding<Selection<K2>>>,
        key: impl Fn(&TableRow<'_, M>) -> K2 + 'static,
    ) -> TableView<M, K2>
    where
        K2: Clone + Eq + Hash + Send + Sync + 'static,
    {
        let signal = signal.into();

        let keys = crate::row_keys::cached_keys_of(
            |model: &M| (model.reactivity(), model.key_projection()),
            |model: &M| model.row_count_untracked(),
            move |model: &M, index| Some(key(&TableRow { index, model })),
        );
        let cursor = crate::row_keys::selection_cursor(&signal);
        TableView {
            sizing: self.sizing,
            hierarchy: self.hierarchy,
            row_enabled: self.row_enabled,
            model: self.model,
            cell_template: self.cell_template,
            scroll: self.scroll,
            mounted: self.mounted,
            explicit_row_height: self.explicit_row_height,
            header_label_style: self.header_label_style,
            geometry_bounds: self.geometry_bounds,
            identity: self.identity,
            focus_states: self.focus_states,
            prepared_geometry: self.prepared_geometry,
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: self.geometry_evaluations,
            rows: openapp_widget::ItemRows::new(),
            band: self.band,
            band_pitch: self.band_pitch,
            column_widths: self.column_widths,
            fill_latch: self.fill_latch,
            drag_state: self.drag_state,
            sort: self.sort,
            auto_cells: self.auto_cells,
            ax: self.ax,
            slots: self.slots,
            is_disabled: self.is_disabled,
            items: openapp_widget::ItemPointerState::new(),
            activated: Rc::new(crate::lazy_event::LazyEvent::default()),
            retain_rows: self.retain_rows,
            retained_columns: self.retained_columns,
            selected: signal,
            keys,
            cursor,
        }
    }

    /// The live rows as keys.
    pub(crate) fn tree_source(&self) -> &M {
        &self.model
    }
    pub(crate) fn source_keys(mut self, keys: crate::row_keys::KeysOf<M, K>) -> Self {
        self.keys = keys;
        self
    }

    fn keys(&self) -> Rc<dyn crate::row_keys::RowKeys<K>> {
        (self.keys)(&self.model)
    }

    /// Share the [`ScrollController`] (the [`VirtualList`](crate::VirtualList) /
    /// scroll offset — `scroll.rs:92`). The header is sticky: it does NOT
    /// scroll with `offset.y`; only the body window does. By default the
    /// `TableView` owns a fresh zeroed controller.
    pub fn scroll(mut self, controller: ScrollController) -> Self {
        self.scroll = controller;
        // w6-05b2-ii — the band gate reads the injected controller.
        self.band = table_band_gate(&self.model, &self.scroll, &self.band_pitch);
        self
    }

    /// Bind the table's sort to `signal` (two-way). A click on the header of
    /// a [`sortable`](openapp_model::ColumnSpec::sortable) column writes it: a
    /// column the table is not sorted by sorts
    /// [`Ascending`](SortOrder::Ascending), the sorted column reverses its
    /// order. The sorted column's header shows the order. The table does not
    /// reorder its rows itself: the app reads the signal and applies the sort
    /// to its model, which stays the one source of the row order. By default
    /// the table owns an unsorted (`None`) sort.
    pub fn sort(
        mut self,
        signal: impl Into<openapp_signals::SignalBinding<Option<ColumnSort<M::ColumnId>>>>,
    ) -> Self {
        let signal = signal.into();

        self.sort = signal;
        self
    }

    // ── read accessors (master/detail wiring + __test-support) ───────────────

    /// Read the table's sort (`None` while unsorted): the app's own signal
    /// once bound through [`TableView::sort`].
    pub fn sort_signal(&self) -> ReadSignal<Option<ColumnSort<M::ColumnId>>> {
        self.sort.read_only()
    }

    /// Read the view-side selection signal (a sibling detail pane subscribes to
    /// it). Once bound it is the app's own signal, keyed by the rows; an
    /// unbound table's selection is keyed by row POSITION (no identity was
    /// given).
    pub fn selection_signal(&self) -> ReadSignal<Selection<K>> {
        self.selected.read_only()
    }

    /// **Test-support writer** (owned state goes out read-only).
    /// Production selects through pointer and keyboard input.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_selection_for_test(&self, selection: Selection<K>) {
        self.selected.set(selection);
    }

    pub(crate) fn focus_states(&self) -> openapp_widget::MountBound<openapp_widget::PseudoBits> {
        self.focus_states.clone()
    }
    pub(crate) fn focus_id_signal(&self) -> ReadSignal<Option<WidgetId>> {
        self.identity.read_only()
    }

    /// Read the [`ScrollController`] handle (a test reads the offset, or a
    /// wrapping `ScrollArea` shares it).
    pub fn controller(&self) -> &ScrollController {
        &self.scroll
    }

    /// The total content height = `header band + row_count() * row_height` —
    /// the full content extent, so a wrapping `ScrollArea` can size its
    /// scrollbar. The header occupies a fixed band above the scrollable body.
    fn content_height(&self, header_height: f32, row_pitch: f32) -> f32 {
        (header_height
            + openapp_layout::rows::FixedRows::new(row_pitch).extent(self.model.row_count()))
        .min(f32::MAX)
    }

    /// **THE body-row geometry SSOT** — the WIDGET-LOCAL logical rect of body
    /// row `row`, spanning the full `width` of the table box.
    ///
    /// One source, two consumers: [`TableView::paint`] (which translates it by
    /// the widget origin to place the selection wash and every cell of the row)
    /// and [`TableView::accessibility_items`] (which publishes it as
    /// [`openapp_a11y::AxItem::rect`] — the widget-local convention the publish
    /// engine composes with the container's window box). Because the AX rect
    /// and the painted band come out of the SAME expression, an item node can
    /// never claim a frame the row does not occupy.
    ///
    /// The body starts BELOW the sticky header, so the local top is
    /// `header band + row * row_height − scroll.y` (the header band never
    /// scrolls; only the body content translates). The offset is floored at
    /// `0.0` — an over-scroll bounce must not drag row 0 into the header.
    fn body_row_widget_rect(&self, row: usize, width: f32) -> SpaceRect<Local> {
        let content = openapp_layout::rows::FixedRows::new(self.row_pitch()).rect(row, width);
        // The real content -> widget-local translation: sticky header minus
        // body scroll. Preserve the original offset arithmetic exactly.
        SpaceRect::new(
            content.origin.x + 0.0,
            content.origin.y
                + (self.prepared_header_height()
                    - openapp_geo::finitize_length(self.scroll.offset_signal().get().y)),
            content.size.width,
            content.size.height,
        )
    }

    fn body_viewport<S>(&self, bounds: SpaceRect<S>) -> SpaceRect<S> {
        bounds
            .split_edge(
                openapp_geo::RectEdge::Top,
                self.prepared_header_height(),
                0.0,
            )
            .1
    }

    /// The bounded row window shared by preparation and selection painting.
    fn visible_rows(&self, size: Size) -> std::ops::Range<usize> {
        openapp_layout::rows::FixedRows::new(self.row_pitch()).visible(
            self.model.row_count(),
            self.scroll.offset_signal().get().y,
            self.body_viewport(SpaceRect::<Local> {
                origin: SpacePoint::ZERO,
                size,
            })
            .size
            .height,
        )
    }

    /// **fix61 / TABLE-TREE-SCROLL — the BODY scroll metrics in the controller's
    /// coordinate frame.** The content height is row_count * row_height,
    /// excluding the sticky header band; the content width is the columns'
    /// run, never less than the body's width: Flex columns fill the
    /// leftover, so only fixed / auto / dragged widths past the box give the
    /// horizontal axis a range. The mount viewport resolver supplies the
    /// independent body viewport from its actual GeometryCtx cascade.
    ///
    /// This is the SAME body-relative frame the visible-window math and the
    /// item geometry (`mount`) use (`first_row = (oy / row_h).floor()`, no
    /// `header band` term on `oy`), so [`ScrollController::ensure_visible`] on
    /// a row's body rect (`{ y: idx * row_h, height: row_h }`) clamps into the
    /// exact offset the paint window reads.
    fn body_content_extent<S>(
        &self,
        theme: &openapp_style::ComputedStyle,
        bounds: SpaceRect<S>,
        row_pitch: f32,
    ) -> Size {
        Size {
            // The body viewport is the box below the header: its width is the
            // box's (`body_viewport` splits the top edge only).
            width: self
                .columns_width(theme, bounds.size.width)
                .max(bounds.size.width),
            height: openapp_layout::rows::FixedRows::new(row_pitch).extent(self.model.row_count()),
        }
    }

    /// **fix61 — scroll the body row `idx` into view via the owned
    /// [`ScrollController`]** (the [`crate::ListView::scroll_to_index`] idiom,
    /// `list_view.rs`). Builds the row's BODY content rect (`{ y: idx * row_h,
    /// height: row_h }`, body-relative — the same frame `oy` lives in) and calls
    /// [`ScrollController::ensure_visible`], which clamps the offset so the row
    /// is fully inside the body viewport. The clamp reads the `viewport_size` +
    /// `content_size` the paint pass commits (see [`Self::body_content_extent`]).
    fn scroll_row_into_view(&self, idx: usize) {
        // Unprepared: no viewport to reveal into — the first paint commits it.
        let Some(pitch) = self.prepared_row_pitch() else {
            return;
        };
        let row = openapp_layout::rows::FixedRows::new(pitch).rect(idx, 0.0);
        // w7-15b — through the engine: the row's band spans the whole content
        // width, so the horizontal offset stays where it is (a span wider than
        // the view that meets it does not move), and every enclosing viewport
        // follows.
        let width = self.scroll.content_size_signal().peek().width;
        if let Some(node) = self.mounted.get() {
            node.reveal_content(SpaceRect::<Content>::new(
                0.0,
                row.origin.y,
                width,
                row.size.height,
            ));
        }
    }

    /// The horizontal scroll offset: logical (toward the reading
    /// end, the window's direction owns this viewport's axis), finite, never
    /// negative (an over-scroll bounce does not drag column 0 off its start).
    fn scroll_x(&self) -> f32 {
        openapp_geo::finitize_length(self.scroll.offset_signal().get().x).max(0.0)
    }

    /// The columns' run at `available` width (the extent table's last
    /// far edge): what the horizontal axis spans. The same `table_column_extents`
    /// preparation commits, so the declared extent and the painted columns
    /// agree before the preparation runs.
    fn columns_width(&self, theme: &openapp_style::ComputedStyle, available: f32) -> f32 {
        table_column_extents(
            self.model.columns(),
            available,
            &self.column_widths.get(),
            &self.auto_widths(theme),
        )
        .last()
        .map_or(0.0, |(_, x, w)| x + w)
    }

    /// The `Auto` columns' widths under `theme` (a tracked read of the
    /// measured cells): see [`table_auto_widths`].
    fn auto_widths(&self, theme: &openapp_style::ComputedStyle) -> HashMap<M::ColumnId, f32> {
        table_auto_widths(
            self.model.columns(),
            theme,
            self.style_properties(),
            &self.header_label_style,
            &self.auto_cells.get().1,
        )
    }

    /// **THE column-geometry SSOT**: the column at `x .. x + w` of
    /// the extent table (content space, logical) as a band `y .. y + h` of the
    /// box — scrolled by the horizontal offset, then mirrored in `direction`.
    /// The header labels, the prepared cells and the divider hit all read it,
    /// so the #21 cursor ↔ hit ↔ paint contract holds under a scroll.
    ///
    /// On the typed geometry: this returns the LOGICAL band
    /// (committed space, before the direction's mirror); each caller mirrors
    /// it through the owner's one typed door (`place_committed` in paint, the
    /// `GeometryBounds` / detached-frame pair in preparation).
    fn column_band(
        &self,
        bounds: SpaceRect<Committed>,
        x: f32,
        w: f32,
        y: f32,
        h: f32,
    ) -> SpaceRect<Committed> {
        SpaceRect::<Committed>::new(bounds.origin.x + x - self.scroll_x(), y, w, h)
    }

    /// **← / → reveal a column.** The arrows are PHYSICAL: each
    /// reveals what lies to its side of the view (under a right-to-left
    /// window "the left" is the logical end). A column at a time — the first
    /// column not fully visible past that edge becomes fully visible; a column
    /// wider than the view, by the view's width per press until its far edge
    /// shows. `false` (the key is Ignored) when the columns fit or nothing is
    /// left on that side.
    fn reveal_column(&self, direction: openapp_geo::LayoutDirection, rightward: bool) -> bool {
        let toward_end = rightward != direction.is_rtl();
        let view = self.scroll.viewport_size_signal().peek().width;
        let total = self.scroll.content_size_signal().peek().width;
        let offset = self.scroll.offset_signal().peek();
        let ox = openapp_geo::finitize_length(offset.x).max(0.0);
        let max = (total - view).max(0.0);
        if view <= 0.0 {
            return false;
        }
        let columns = self.column_extents();
        let target = if toward_end {
            if ox >= max - 0.5 {
                return false;
            }
            let Some(&(_, x, w)) = columns.iter().find(|(_, x, w)| x + w > ox + view + 0.5) else {
                return false;
            };
            if w > view {
                (ox + view).min(x + w - view)
            } else {
                x + w - view
            }
        } else {
            if ox <= 0.5 {
                return false;
            }
            let Some(&(_, x, w)) = columns.iter().rev().find(|(_, x, _)| *x < ox - 0.5) else {
                return false;
            };
            if w > view {
                (ox - view).max(x)
            } else {
                x
            }
        };
        // w7-15b — through the engine: a view-wide band at the target (it
        // fits, so the offset lands on it exactly), spanning the whole content
        // height so the vertical offset stays.
        let height = self.scroll.content_size_signal().peek().height;
        if let Some(node) = self.mounted.get() {
            node.reveal_content(SpaceRect::<Content>::new(
                target.clamp(0.0, max),
                0.0,
                view,
                height,
            ));
        }
        true
    }

    /// The host's subscription to its cells' content (a
    /// tracked read of the model's content channel), answering the model's
    /// revision: what the mounted rows must have been built from.
    fn content_gate(&self) -> u64 {
        crate::row_window::content_revision(self.model.as_ref())
    }

    /// The row template: the row of `key` as a
    /// [`TableRowCells`] holding one `cell_template` cell per column with a
    /// value; the cells are placed on the columns' bands of the row. Each
    /// cell of an `Auto` column is measured under `cascade` as it is built
    /// (at the content `revision` the band is built from).
    fn row_template(
        &self,
        cascade: &openapp_style::ComputedStyle,
        direction: openapp_geo::LayoutDirection,
        revision: u64,
    ) -> openapp_widget::RowTemplate<K> {
        let (model, keys, template) = (
            Rc::clone(&self.model),
            self.keys.clone(),
            Rc::clone(&self.cell_template),
        );
        let hierarchy = self.hierarchy.clone();
        let widths = self.column_widths.clone();
        let auto_cells = self.auto_cells.clone();
        let declared = self.style_properties().cloned();
        let part = self.header_label_style.clone();
        let cascade = Rc::new(cascade.clone());
        Rc::new(move |key: &K, _state| {
            let Some(row) = keys(&model).position(key) else {
                return Box::new(crate::spacer::spacer()) as Box<dyn Widget>;
            };
            let pending: Vec<(M::ColumnId, Box<dyn Widget>)> = model
                .columns()
                .iter()
                .enumerate()
                .filter_map(|(column, spec)| {
                    model.cell(row, spec.id).map(|value| {
                        let body = template(row, spec.id, &value);
                        let body = if let Some(hierarchy) = &hierarchy {
                            hierarchy.clone().decorate_cell(
                                row,
                                column,
                                model.header(spec.id).unwrap_or_default(),
                                body,
                            )
                        } else {
                            body
                        };
                        (spec.id, body)
                    })
                })
                .collect();
            measure_auto_cells(
                model.columns(),
                &pending,
                &openapp_widget::MeasureCtx::new(&cascade, direction, 1.0),
                revision,
                &auto_cells,
            );
            let (model, widths, auto_cells) =
                (Rc::clone(&model), widths.clone(), auto_cells.clone());
            let (cascade, declared, part) = (Rc::clone(&cascade), declared.clone(), part.clone());
            Box::new(TableRowCells {
                sizing: openapp_widget::LayoutStyle::default(),
                pending: RefCell::new(pending),
                cells: RefCell::new(Vec::new()),
                extents: Rc::new(move |width| {
                    let auto = table_auto_widths(
                        model.columns(),
                        &cascade,
                        declared.as_ref(),
                        &part,
                        &auto_cells.get().1,
                    );
                    table_column_extents(model.columns(), width, &widths.get(), &auto)
                }),
            }) as Box<dyn Widget>
        })
    }

    /// [`Self::row_is_enabled`] to keep, or `None` where every row is enabled.
    fn enabled_rows(&self) -> Option<Rc<dyn Fn(usize) -> bool>> {
        let (model, enabled) = (Rc::clone(&self.model), self.row_enabled.clone()?);
        Some(Rc::new(move |index| {
            enabled(&TableRow {
                index,
                model: &model,
            })
        }))
    }

    fn row_is_enabled(&self, row: usize) -> bool {
        self.row_enabled.as_ref().is_none_or(|enabled| {
            enabled(&TableRow {
                index: row,
                model: &self.model,
            })
        })
    }

    /// Resolve the per-column x-extent table from the model's
    /// [`ColumnSpec`](openapp_model::ColumnSpec) list + the available viewport
    /// width. The distribution:
    ///
    /// 1. sum the [`openapp_model::ColumnWidth::Fixed`] widths;
    /// 2. [`openapp_model::ColumnWidth::Auto`] columns get [`AUTO_FALLBACK_WIDTH`]
    ///    (no content measure);
    /// 3. distribute the leftover viewport width across [`openapp_model::ColumnWidth::Flex`]
    ///    columns proportionally by weight;
    /// 4. produce `Vec<(ColumnId, x_start, width)>` — the column-extent table
    ///    both the header paint and each body-row cell paint read.
    ///
    /// Prepared before interaction and paint from `model.columns()`, so a `ColumnsChanged`
    /// notification just needs to mark paint-dirty (no cached column state).
    fn column_extents(&self) -> Rc<Vec<(M::ColumnId, f32, f32)>> {
        self.prepared_geometry
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
            .columns
            .clone()
    }

    /// The [`sortable`](openapp_model::ColumnSpec::sortable) column whose
    /// header lies under the widget-local `local`: the y in the sticky header
    /// band, the x inside the column's extent and off a resizable divider's
    /// grab band (a press there resizes). Reads the same override-aware extent
    /// table, scroll and mirror as [`Self::resizable_divider_at_local`].
    fn sortable_header_at_local(&self, local: SpacePoint<Local>) -> Option<M::ColumnId> {
        if self.resizable_divider_at_local(local).is_some() {
            return None;
        }
        let bounds = SpaceRect::<Local> {
            origin: SpacePoint::ZERO,
            size: self.geometry_bounds.peek()?.size,
        };
        if !(0.0..self.prepared_header_height()).contains(&local.y) {
            return None;
        }
        let x = self
            .geometry_bounds
            .visual(bounds, SpaceRect::<Local>::new(local.x, 0.0, 0.0, 0.0))
            .origin
            .x
            + self.scroll_x();
        let extents = self.column_extents();
        let (column, _, _) = extents
            .iter()
            .find(|(_, col_x, col_w)| (*col_x..col_x + col_w).contains(&x))?;
        self.model
            .columns()
            .iter()
            .any(|spec| spec.id == *column && spec.sortable)
            .then_some(*column)
    }

    /// Bind stable column identities directly to application workspace state.
    /// Unknown columns and invalid widths are removed once on installation;
    /// native resizing writes through the same binding and preserves sibling fields.
    pub fn column_widths(
        mut self,
        widths: impl Into<openapp_signals::SignalBinding<HashMap<M::ColumnId, f32>>>,
    ) -> Self {
        let widths = widths.into();
        widths.update_if_changed(|values| {
            values.retain(|id, width| {
                if !self.model.columns().iter().any(|column| column.id == *id)
                    || !width.is_finite()
                    || *width <= 0.0
                {
                    return false;
                }
                *width = width.max(COLUMN_MIN_WIDTH);
                true
            })
        });
        self.column_widths = widths;
        self
    }

    fn set_column_width(&self, column: M::ColumnId, width: f32) {
        let width = finitize_length(width).max(COLUMN_MIN_WIDTH);
        self.column_widths.update_if_changed(|widths| {
            widths.insert(column, width);
        });
    }

    /// Sort a new column ascending; reverse the current sorted column.
    fn sort_by_header(&self, column: M::ColumnId) {
        let next = match self.sort.peek() {
            Some(current) if *current.column() == column => {
                ColumnSort::new(column, current.order().reversed())
            }
            _ => ColumnSort::new(column, SortOrder::Ascending),
        };
        self.sort.set(Some(next));
    }

    /// The accessibility identity of `column`'s header item.
    fn header_ax_key(column: &M::ColumnId) -> u64 {
        openapp_widget::ax_key(&(HEADER_AX_SALT, column))
    }

    /// The column whose header item is `key`, with whether it is sortable.
    fn header_of_ax_key(&self, key: u64) -> Option<(M::ColumnId, bool)> {
        self.model
            .columns_untracked()
            .iter()
            .find(|spec| Self::header_ax_key(&spec.id) == key)
            .map(|spec| (spec.id, spec.sortable))
    }

    /// **The sort chord**: Accelerator+N (N = 1..9; Cmd on macOS, Ctrl on
    /// Windows and Linux) names the N-th column in display order, the
    /// keyboard's header press. `None` for any other key.
    fn sort_chord_column(&self, key: &Key, modifiers: Modifiers) -> Option<M::ColumnId> {
        if modifiers.shift || !modifiers.is_accelerator_chord(openapp_geo::Platform::current()) {
            return None;
        }
        let Key::Character(text) = key else {
            return None;
        };
        let mut chars = text.chars();
        let digit = chars.next()?.to_digit(10).filter(|d| (1..=9).contains(d))?;
        if chars.next().is_some() {
            return None;
        }
        self.model
            .columns()
            .get(digit as usize - 1)
            .map(|spec| spec.id)
    }

    /// The header items: one `ColumnHeader` per column, in display order,
    /// named by its label, framed on its header band (scrolled on x, mirrored
    /// in the window's direction); a sorted header speaks its order as its
    /// value. A sortable header's item takes the Click action
    /// ([`Widget::accessibility_actions`]).
    fn header_ax_items(&self, bounds: SpaceRect<Local>) -> Vec<openapp_a11y::AxItem> {
        let extents = self.column_extents();
        let columns = self.model.columns();
        let sort = self.sort.peek();
        let header = self.prepared_header_height();
        let count = columns.len();
        columns
            .iter()
            .enumerate()
            .map(|(index, spec)| {
                let rect = extents
                    .iter()
                    .find(|(id, _, _)| *id == spec.id)
                    .map(|&(_, x, w)| {
                        let band = self.geometry_bounds.visual(
                            bounds,
                            SpaceRect::<Local>::new(x - self.scroll_x(), 0.0, w, header),
                        );
                        [
                            band.origin.x,
                            band.origin.y,
                            band.size.width,
                            band.size.height,
                        ]
                    });
                let mut item = crate::collection_a11y::column_header(
                    Self::header_ax_key(&spec.id),
                    index,
                    index,
                    count,
                    Some(spec.label.clone()),
                    rect,
                );
                // A resizable header's numeric value is its width (the
                // value actions resize it).
                if spec.resizable {
                    if let Some(&(_, _, width)) = extents.iter().find(|(id, _, _)| *id == spec.id) {
                        item.node.state.numeric = Some(
                            openapp_a11y::AxNumeric::default()
                                .with_value(f64::from(width))
                                .with_min(f64::from(COLUMN_MIN_WIDTH))
                                .with_max(f64::from(f32::MAX))
                                .with_step(16.),
                        );
                    }
                }
                let order =
                    sort.filter(|sort| *sort.column() == spec.id)
                        .map(|sort| match sort.order() {
                            SortOrder::Ascending => crate::collection_a11y::ax_readout(
                                crate::bundled_i18n::tr!("table-header-sorted-ascending"),
                            ),
                            SortOrder::Descending => crate::collection_a11y::ax_readout(
                                crate::bundled_i18n::tr!("table-header-sorted-descending"),
                            ),
                        });
                item.node = item.node.with_value(order);
                item
            })
            .collect()
    }

    /// Resolve which column's RIGHT-edge divider sits under the window-local
    /// `pos`, gated on the column being `resizable = true` and the y landing in
    /// the sticky header band. Returns `(col_id, rendered_width)` for the column
    /// to the LEFT of the divider (the one a drag resizes), or `None`.
    ///
    /// `EventCtx` carries no bounds , so the hit-test reuses the runtime `geometry_bounds` to translate the window-local `pos` into the widget-
    /// local extent space.
    ///
    /// The divider edges are read against the override-AWARE
    /// [`TableView::column_extents`] — the SAME extent table paint draws, the
    /// drag-engage MouseDown arm re-engages on, and [`Self::cursor_icon`]
    /// advertises the EwResize band over. So after a divider is dragged, the
    /// grab band, the painted divider, and the resize cursor all track the moved
    /// edge identically (the #21 cursor↔hit↔paint contract — a one-sided base-
    /// extent cursor band re-creates the divergence and is rejected).
    fn resizable_divider_at_local(&self, local: SpacePoint<Local>) -> Option<(M::ColumnId, f32)> {
        // `local` is widget-local (`GeometryBounds::to_local` in `handle`, the
        // runtime's local `cursor_icon` pos). Divider handles live in the
        // sticky header band `[0, header band)` (fixed in widget-local space
        // — the header does not scroll on y). Reject a y outside it.
        let bounds = SpaceRect::<Local> {
            origin: SpacePoint::ZERO,
            size: self.geometry_bounds.peek()?.size,
        };
        let widget_local_y = local.y;
        if !(0.0..self.prepared_header_height()).contains(&widget_local_y) {
            return None;
        }
        // The direction's mirror on the LOCAL x (after `to_local`), then into
        // the extent table's content space (w5-157: the header scrolls on x —
        // the inverse of `column_band`).
        let widget_local_x = self
            .geometry_bounds
            .visual(
                bounds,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(local.x, 0.0, 0.0, 0.0),
            )
            .origin
            .x
            + self.scroll_x();
        let extents = self.column_extents();
        let columns = self.model.columns();
        for (col_id, col_x, col_w) in extents.iter() {
            let right_edge = col_x + col_w;
            if (widget_local_x - right_edge).abs() <= COLUMN_HANDLE_HIT_HALF_WIDTH {
                // Only a column flagged `resizable = true` owns a live divider.
                let resizable = columns
                    .iter()
                    .find(|spec| spec.id == *col_id)
                    .map(|spec| spec.resizable)
                    .unwrap_or(false);
                if resizable {
                    return Some((*col_id, *col_w));
                }
            }
        }
        None
    }
}

/// The band gate over `model` scrolled by `scroll` at the
/// row `pitch`: the body rows the offset and the body viewport show, widened by
/// the one overscan default. Only the y offset: an x scroll moves no row in or
/// out (the rows are offset-free children; the runtime translates them).
fn table_band_gate<M: TableViewSource + 'static>(
    model: &Rc<M>,
    scroll: &ScrollController,
    pitch: &Rc<std::cell::Cell<f32>>,
) -> ReadSignal<std::ops::Range<usize>> {
    let model = Rc::clone(model);
    crate::row_window::gate(move || model.row_count(), scroll, pitch)
}

/// ONE body row of a [`TableView`] as a node:
/// the row's cells (the user's `cell_template`, one per column) are its
/// children, each placed on its column's band. The row is the item — one
/// `ItemRow` per row key — so the selection wash is one band across the row
/// and the row's AX item has the cells as its children.
struct TableRowCells<C: Copy + Eq + Hash + 'static> {
    sizing: openapp_widget::LayoutStyle,
    /// The cells until `register_children` mounts them.
    pending: RefCell<Vec<(C, Box<dyn Widget>)>>,
    /// The mounted cells, in column order.
    cells: RefCell<Vec<(C, WidgetId)>>,
    /// The columns' extents (`(id, x, width)`, logical) at a row width — a
    /// TRACKED read of the columns and the dragged widths, so a resize
    /// re-places the cells.
    extents: Rc<dyn Fn(f32) -> Vec<(C, f32, f32)>>,
}

impl<C: Copy + Eq + Hash + 'static> Renderable for TableRowCells<C> {
    fn paint(&self, _ctx: &mut PaintCtx<'_>, _bounds: SpaceRect<Committed>) {}
}

impl<C: Copy + Eq + Hash + 'static> openapp_widget::Sizable for TableRowCells<C> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<C: Copy + Eq + Hash + 'static> Widget for TableRowCells<C> {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn type_name(&self) -> &'static str {
        "TableRowCells"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.cells.borrow().iter().map(|(_, id)| *id));
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        let pending = std::mem::take(&mut *self.pending.borrow_mut());
        let cells = pending
            .into_iter()
            .map(|(column, cell)| (column, arena.insert_dyn(cell).0))
            .collect();
        *self.cells.borrow_mut() = cells;
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.cells.borrow_mut().retain(|(_, cell)| *cell != id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    /// The row's box is its host's placement; its cells never size it.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let width = own_solved_size.width;
        let extents = (self.extents)(width);
        let children = self
            .cells
            .borrow()
            .iter()
            .map(|(column, id)| {
                match extents.iter().find(|(c, _, _)| c == column) {
                    Some(&(_, x, w)) => {
                        // The column's band in the row, mirrored in `direction`.
                        let x = if direction.is_rtl() { width - x - w } else { x };
                        openapp_widget::StructuralChildPlacement::visual(
                            *id,
                            openapp_geo::space::Rect::new(x, 0.0, w, own_solved_size.height),
                            false,
                        )
                    }
                    None => openapp_widget::StructuralChildPlacement::visual(
                        *id,
                        openapp_geo::space::Rect::new(0.0, 0.0, 0.0, 0.0),
                        true,
                    ),
                }
            })
            .collect();
        Some(openapp_widget::StructuralPlacement::new(children))
    }
}

/// A zero-ink leaf cell used as the default `cell_template` output (before the
/// caller sets one). Paints nothing; reports a zero size.
struct EmptyCell {
    sizing: openapp_widget::LayoutStyle,
}
impl Renderable for EmptyCell {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Sizable for EmptyCell {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Widget for EmptyCell {
    // Heat 3 / U5-1 c — an empty cell has no content size.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "TableView::EmptyCell"
    }
}

impl<M: TableViewSource> TableView<M>
where
    M::Item: Clone + 'static,
    M::ColumnId: Send,
{
    /// Construct a `TableView` over `model`.
    ///
    /// Defaults: an empty `cell_template` (paints nothing — set one via
    /// [`TableView::cell_template`]), `row_height` = the row type × the density
    /// (`22.0`), an owned (zeroed) [`ScrollController`], an owned
    /// position-keyed selection (empty), no subscription
    /// installed yet (it is installed at mount), and no accessibility
    /// role/name.
    pub fn new(model: M) -> Self {
        let model = Rc::new(model);
        let scroll = ScrollController::new();
        let band_pitch = Rc::new(std::cell::Cell::new(0.0));
        let band = table_band_gate(&model, &scroll, &band_pitch);
        let selected = Signal::new(Selection::default());
        let cursor = crate::row_keys::selection_cursor(&selected);
        let keys: crate::row_keys::KeysOf<M, usize> = Rc::new(|model: &M| {
            Rc::new(crate::row_keys::PositionKeys(model.row_count()))
                as Rc<dyn crate::row_keys::RowKeys<usize>>
        });
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            hierarchy: None,
            row_enabled: None,
            model,
            cell_template: Rc::new(|_row, _col, _item| {
                Box::new(EmptyCell {
                    sizing: openapp_widget::LayoutStyle::default(),
                }) as Box<dyn Widget>
            }),
            selected: selected.into(),
            retain_rows: false,
            retained_columns: RefCell::new((Vec::new(), 0)),
            keys,
            cursor,
            scroll,
            mounted: std::cell::Cell::new(None),
            explicit_row_height: None,
            header_label_style: openapp_widget::LabelStyle::new(),
            geometry_bounds: Default::default(),
            identity: Default::default(),
            focus_states: Default::default(),
            prepared_geometry: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(std::cell::Cell::new(0)),
            rows: openapp_widget::ItemRows::new(),
            band,
            band_pitch,
            column_widths: Signal::new(HashMap::new()).into(),
            fill_latch: Default::default(),
            drag_state: Signal::new(None),
            sort: Signal::new(None).into(),
            auto_cells: Signal::new((0, HashMap::new())),
            ax: openapp_widget::AxDecl::default(),
            slots: StyleSlots::default(),
            is_disabled: openapp_widget::MaybeSignal::value(false),
            items: openapp_widget::ItemPointerState::new(),
            activated: Rc::new(crate::lazy_event::LazyEvent::default()),
        }
    }
}

/// **One row of a [`TableView`]** — the ONE argument of
/// [`TableView::row_enabled`] and of the selection key, as `&Item` is on
/// ListView, Tree and ColumnView. It borrows the model for the call and reads
/// the row's cells untracked, at the moment the table asks.
pub struct TableRow<'a, M: TableViewSource> {
    index: usize,
    model: &'a M,
}

impl<'a, M: TableViewSource> TableRow<'a, M> {
    /// The row's position in the model.
    pub fn index(&self) -> usize {
        self.index
    }

    /// The row's cell in `column`, read untracked (`None` past the model's end).
    pub fn cell(&self, column: M::ColumnId) -> Option<M::Item> {
        self.model.cell_untracked(self.index, column)
    }

    /// The model, for a predicate that needs more than this row.
    pub fn model(&self) -> &'a M {
        self.model
    }
}

/// Free constructor for [`TableView`]. Mirrors the workspace `fn tree(model)` /
/// `fn virtual_list(...)` / `fn list_view(...)` convention.
///
/// `table_view(model)` builds a virtualized rows × columns view over any
/// [`openapp_model::TableModel`]; chain [`TableView::cell_template`] to set the per-cell
/// widget.
pub fn table_view<M: TableModel>(model: M) -> TableView<M>
where
    M::Item: Clone + 'static,
    M::ColumnId: Send,
{
    TableView::new(model)
}

// ─────────────────────────────────────────────────────────────────────────
// Renderable
// ─────────────────────────────────────────────────────────────────────────

impl<M: TableViewSource, K: Clone + Eq + Hash + Send + Sync + 'static> Renderable
    for TableView<M, K>
where
    M::Item: Clone + 'static,
    M::ColumnId: Send,
{
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let row_h = self.row_pitch();
        if row_h <= 0.0 {
            return;
        }

        // ── Column x-extents (D.4) — recomputed each paint from the model. ──
        let extents = self.column_extents();

        // ── The table's surfaces (styleable-adoption family 4) ─────────────
        // ONE slot stack resolved per surface through the shared item
        // resolver: the table's BOX (stock: no fill), the body row under the
        // pointer (a wash, R1), the selected row (card `w3-03`: the accent pair
        // while the table holds focus, the quiet pair otherwise). The same
        // decision shapes each selected row's cell ink.
        let pointer = self.items.peek();
        let psr = crate::pseudo_state_paint::over_items(
            crate::pseudo_state_paint::read_pseudo_state(ctx),
            &pointer,
        );
        let (selected, looks) = self.row_looks(
            &ctx.theme,
            ctx.app_theme(),
            psr,
            openapp_style::GroundRole::Background,
        );
        let hovered = pointer
            .hovered
            .as_ref()
            .and_then(|key| selected.keys.position(key));
        let active = pointer
            .active
            .as_ref()
            .and_then(|key| selected.keys.position(key));
        // A hovered row that is SELECTED is washed on its selection ground
        // (the layer takes its ground's ink).
        let over_selection = hovered.filter(|row| selected.is(*row)).and_then(|_| {
            let ground = openapp_style::defaults::selection_ground(psr.focused());
            self.row_looks(&ctx.theme, ctx.app_theme(), psr, ground)
                .1
                .pointer
        });
        let app = ctx.app_theme();
        let box_surface = openapp_widget::ResolvedSurface::of(&looks.base, app);
        // A hovered row that is selected takes the over-selection pointer look.
        let over_selected = over_selection.map(|look| {
            let mut surfaces = looks.clone();
            surfaces.pointer = Some(look);
            surfaces
        });
        let box_radius = looks.base.corner_radius;
        let row_radius = looks.selected.corner_radius;
        // The header labels take the box's ink.
        let fg = looks.base.ink(app);
        openapp_widget::paint_resolved_surface(ctx, bounds, box_radius, &box_surface);

        // ── Sticky header row (step 4.3) — painted FIRST, at bounds.origin.y,
        //    height header band. UNAFFECTED by scroll_offset.y (the
        //    header-invariance-under-scroll contract — BT2); it scrolls on x
        //    with the body (w5-157), inside the box. ────────────────────────
        let header_font_size = self.header_font(&ctx.theme);
        let sort = self.sort.get();
        ctx.painter.save();
        ctx.painter.clip_rect(bounds);
        for (col_id, col_x, col_w) in extents.iter() {
            // Every column draws its one header paragraph (the apih3 extent
            // contract), clipped to the box when scrolled out of view. The
            // band: scrolled on x (`column_band`), mirrored through the owner.
            let band = crate::prepared_paint::place_committed(
                ctx,
                &self.geometry_bounds,
                self.geometry_bounds.is_bound(),
                bounds,
                self.column_band(
                    bounds,
                    *col_x,
                    *col_w,
                    bounds.origin.y,
                    self.prepared_header_height(),
                ),
            );
            let label_ink = self.header_label_style.resolve_color(fg, ctx.app_theme());
            // The sorted column's header ends in its order's chevron; the
            // label keeps the rest of the band.
            let sorted = sort
                .filter(|sort| sort.column() == col_id)
                .map(|sort| sort.order());
            let chevron_side = crate::glyph_icon::glyph_side(header_font_size);
            let label_band = match sorted {
                Some(_) => {
                    let reserve = (chevron_side + 2.0 * SORT_CHEVRON_INSET).min(band.size.width);
                    let x = if ctx.direction.is_rtl() {
                        band.origin.x + reserve
                    } else {
                        band.origin.x
                    };
                    SpaceRect::<Committed>::new(
                        x,
                        band.origin.y,
                        band.size.width - reserve,
                        band.size.height,
                    )
                }
                None => band,
            };
            if let Some(label) = self.model.header(*col_id) {
                if !label.is_empty() {
                    let label_paragraph =
                        // Card `w3-21`: the header LABEL part's ink.
                        crate::typography::paragraph(&ctx.theme, ctx.direction, &label, header_font_size, label_ink);
                    let label_origin = label_paragraph.origin_in(
                        label_band,
                        TextBox::CapBand,
                        if ctx.direction.is_rtl() {
                            Alignment::CenterRight
                        } else {
                            Alignment::CenterLeft
                        },
                    );
                    ctx.painter.save();
                    ctx.painter.clip_rect(label_band);
                    ctx.painter.draw_paragraph(&label_paragraph, label_origin);
                    ctx.painter.restore();
                }
            }
            if let Some(order) = sorted {
                let half = chevron_side * 0.5 + SORT_CHEVRON_INSET;
                let cx = if ctx.direction.is_rtl() {
                    band.origin.x + half
                } else {
                    band.origin.x + band.size.width - half
                };
                let cy = (band.origin.y + band.size.height / 2.0).round();
                let glyph = match order {
                    SortOrder::Ascending => openapp_icons::OpenIcon::ChevronUp,
                    SortOrder::Descending => openapp_icons::OpenIcon::ChevronDown,
                };
                ctx.painter.save();
                ctx.painter.clip_rect(band);
                crate::glyph_icon::draw_glyph_icon(
                    ctx.painter,
                    ctx.scale_factor,
                    glyph,
                    SpacePoint::new(cx, cy),
                    chevron_side,
                    label_ink,
                    false,
                );
                ctx.painter.restore();
            }
        }
        ctx.painter.restore();

        // ── The scrolled body (card w5-104) — the rows and their cells paint
        //    inside the viewport's declared clip (its body, below the sticky
        //    header), so a partially scrolled row never paints over the
        //    header, and the bottom row stops at the table's edge. ──────────
        ctx.scrolled(&self.scroll, bounds, |ctx| {
            // ── Visible body window (step 4.4) — the virtualization. ────────────
            let row_count = self.model.row_count();
            if row_count > 0 {
                let visible_rows = self.visible_rows(bounds.size);

                // The visible window [first_row, last_row) is the SINGLE
                // load-bearing virtualization mechanism — O(visible) iterations,
                // independent of row_count. The scrolled scope's clip handles the
                // visual fringe. Reverting this clamp to `0..row_count` is the AP#18
                // arm that re-REDs the per-cell virtualization witness (BT3).
                for row_idx in visible_rows {
                    // The row's WIDGET-LOCAL band comes from the body-row geometry
                    // SSOT (`body_row_widget_rect` — which also feeds the AX item
                    // rects, so paint and a11y can never drift); translate by the
                    // widget origin → window-local.
                    let local = self.body_row_widget_rect(row_idx, bounds.size.width);
                    let row_top = bounds.origin.y + local.origin.y;

                    let row_rect = openapp_geo::space::Rect {
                        origin: openapp_geo::space::Point::new(
                            bounds.origin.x + local.origin.x,
                            row_top,
                        ),
                        size: local.size,
                    };
                    // The item door paints the row's surface (card `w6-05a`):
                    // the selected band across the full body row (the `Tree<N>`
                    // / `ListView` look), then the pointer wash OVER it (a
                    // pointer state outranks `selected`).
                    let state = openapp_widget::ItemState::default()
                        .with_hovered(hovered == Some(row_idx))
                        .with_active(active == Some(row_idx))
                        .with_selected(selected.is(row_idx));
                    if state != openapp_widget::ItemState::default() {
                        let surfaces = over_selected
                            .as_ref()
                            .filter(|_| state.selected)
                            .unwrap_or(&looks);
                        openapp_widget::paint_item(
                            ctx,
                            row_rect,
                            row_radius,
                            state,
                            surfaces,
                            |_| {},
                        );
                    }
                }
            }

            // The cells are the mounted rows' children: the runtime paints them
            // over these washes, and a row's ink and its disabled token are its
            // `ItemRow`'s (`ItemInks`, published in `prepare_geometry`).
        });
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Widget — event handling
// ─────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────
// Widget
// ─────────────────────────────────────────────────────────────────────────

/// styleable-adoption family 4 — the table's one style storage, per surface
/// (through [`openapp_widget::ItemSurfaces`]): the base slot is the table's
/// BOX (fill, border, radius; as `color` the header and cell ink), `hover` /
/// `active` wash the ONE body row under the pointer, `selected` is the
/// selected row's look (fill and cell ink, over the focused / quiet stock
/// pair), `focus` rings the box, `disabled` is the one dim (a single row:
/// [`TableView::row_enabled`], at the same token). Rejected: `padding` (rows
/// are full-bleed) and `shadow` (the table casts none).
impl<M: TableViewSource, K: Clone + Eq + Hash + Send + Sync + 'static> Styleable for TableView<M, K>
where
    M::Item: Clone + 'static,
    M::ColumnId: Send,
{
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        // Active is supported: ACTIVE_WITHIN reaches the table through the
        // one runtime producer.
        !matches!(target, StyleTarget::Padding | StyleTarget::Shadow)
    }
}

impl<M: TableViewSource, K: Clone + Eq + Hash + Send + Sync + 'static> openapp_widget::Sizable
    for TableView<M, K>
where
    M::Item: Clone + 'static,
    M::ColumnId: Send,
{
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl<M: TableViewSource, K: Clone + Eq + Hash + Send + Sync + 'static> openapp_widget::Accessible
    for TableView<M, K>
where
    M::Item: Clone + 'static,
    M::ColumnId: Send,
{
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<M: TableViewSource, K: Clone + Eq + Hash + Send + Sync + 'static> TableView<M, K>
where
    M::Item: Clone + 'static,
    M::ColumnId: Send,
{
    fn apply_ax_item(&self, key: u64, action: openapp_a11y::AxItemAction) {
        let keys = self.keys();
        crate::row_keys::dispatch_ax_row(
            &*keys,
            key,
            action,
            |row| self.row_is_enabled(row),
            |key| {
                crate::row_keys::click_row(
                    &self.selected,
                    key,
                    openapp_platform::Modifiers::NONE,
                    keys.clone(),
                )
            },
            |row| self.scroll_row_into_view(row),
        );
    }
}

impl<M: TableViewSource, K: Clone + Eq + Hash + Send + Sync + 'static> Widget for TableView<M, K>
where
    M::Item: Clone + 'static,
    M::ColumnId: Send,
{
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(key) = target else {
            return openapp_widget::AxActionTable::default();
        };
        // A header item: a sortable header's press sorts like a header click;
        // a resizable header's value is its width; a header that is neither
        // takes no action.
        if let Some((column, sortable)) = self.header_of_ax_key(key) {
            let resizable = self
                .model
                .columns_untracked()
                .iter()
                .any(|spec| spec.id == column && spec.resizable);
            let mut table = if sortable {
                openapp_widget::AxActionTable::default().click(move |_ctx| {
                    if !self.is_disabled.get() {
                        self.sort_by_header(column);
                    }
                })
            } else {
                openapp_widget::AxActionTable::default()
            };
            if resizable {
                table = table.values(move |action, _ctx| {
                    if self.is_disabled.get() {
                        return;
                    }
                    let width = self
                        .column_extents()
                        .iter()
                        .find(|(id, _, _)| *id == column)
                        .map_or(COLUMN_MIN_WIDTH, |(_, _, width)| *width);
                    let width = match action {
                        openapp_a11y::AxValueAction::Increment => width + 16.,
                        openapp_a11y::AxValueAction::Decrement => width - 16.,
                        openapp_a11y::AxValueAction::SetValue(value) => {
                            value.min(f64::from(f32::MAX)) as f32
                        }
                    };
                    self.set_column_width(column, width);
                });
            }
            return table;
        }
        let table = openapp_widget::AxActionTable::default()
            .click(move |_ctx| self.apply_ax_item(key, openapp_a11y::AxItemAction::Click));
        let table = table.reveal(move |_ctx| {
            self.apply_ax_item(key, openapp_a11y::AxItemAction::ScrollIntoView)
        });
        if let Some(hierarchy) = &self.hierarchy {
            let keys = self.keys();
            if let Some((row, _)) = openapp_widget::row_of_ax_key(&*keys, key) {
                if let Some(expanded) = hierarchy.row(row).and_then(|meta| meta.expanded) {
                    return table.expansion(expanded, move |action, _ctx| {
                        if self.row_is_enabled(row) {
                            hierarchy
                                .expand(row, matches!(action, openapp_a11y::AxExpandAction::Expand))
                        }
                    });
                }
            }
        }
        table
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let model = self.model.clone();
        let widths = self.column_widths.clone();
        let declared = self.style_properties().cloned();
        let header_label = self.header_label_style.clone();
        let explicit = self.explicit_row_height;
        let native_controls = self.hierarchy.is_some();
        let auto_cells = self.auto_cells.clone();
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = self.geometry_evaluations.clone();
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.prepared_geometry, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a, b| a == b,
                        move || {
                            let bounds = bounds.get()?;
                            let cascade = inputs.style()?;
                            #[cfg(any(test, feature = "__test-support"))]
                            evaluations.set(evaluations.get() + 1);
                            let auto = table_auto_widths(
                                model.columns(),
                                &cascade,
                                declared.as_ref(),
                                &header_label,
                                &auto_cells.get().1,
                            );
                            Some(Rc::new(TableGeometry {
                                columns: Rc::new(table_column_extents(
                                    model.columns(),
                                    bounds.size.width,
                                    &widths.get(),
                                    &auto,
                                )),
                                header_height: table_header_height(
                                    &cascade,
                                    declared.as_ref(),
                                    &header_label,
                                ),
                                row_pitch: table_row_pitch(
                                    &cascade,
                                    declared.as_ref(),
                                    explicit,
                                    native_controls,
                                ),
                            }))
                        },
                    )
                }),
            ),
        )
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: SpaceRect<Committed>,
    ) {
        if ctx.detached_frame().is_some() && !self.prepared_geometry.is_reactive() {
            self.prepared_geometry.set_detached(Rc::new(TableGeometry {
                columns: Rc::new(table_column_extents(
                    self.model.columns(),
                    bounds.size.width,
                    &self.column_widths.get(),
                    &self.auto_widths(ctx.theme),
                )),
                header_height: self.header_height(ctx.theme),
                row_pitch: self.measured_row_pitch(ctx.theme),
            }));
        }
        // Card `w5-24`: a key the model no longer has drops out of the
        // selection (no other row takes its place).
        let keys = self.keys();
        crate::row_keys::retain_live(&self.selected, &keys);
        let previous = self
            .selected
            .peek()
            .current()
            .and_then(|key| keys.position(key));
        let next = self
            .cursor
            .reconcile(&*keys, false, |index| self.row_is_enabled(index));
        // w5-14b: runtime declaration commits body extents; columns remain a live geometry derivation.
        if next != previous {
            if let Some(index) = next {
                self.scroll_row_into_view(index);
            }
        }
        // Card `w3-03` / family 4: a row's cells take the row ink
        // [`Self::row_looks`] decides — w6-05b2-ii: through the mounted rows'
        // `ItemRow` (`ItemInks`), published once for every row.
        let psr = crate::pseudo_state_paint::read_pseudo_state_geometry(ctx);
        let (_, looks) = self.row_looks(
            ctx.theme,
            ctx.app_theme,
            psr,
            openapp_style::GroundRole::Background,
        );
        let pointer_inks = self.pointer_inks(ctx.theme, ctx.app_theme);
        self.rows.set_inks(
            crate::pseudo_state_paint::RowInks::of(&looks, ctx.app_theme, pointer_inks)
                .item_inks(openapp_style::defaults::disabled_opacity(ctx.app_theme)),
        );
        let _ = bounds;
    }
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }

    // Card `w3-03`: this node's state-rung opacity over the SAME pack and
    // states the table paints with, for the runtime's layer. A pointer rung's
    // BACKGROUND is the hovered row's; its OPACITY is the node's.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        // w6-05b2-ii — the rows are children: the pointer over a cell is
        // hover-WITHIN the table (the cell owns the leaf `:hover` bit).
        let states = crate::pseudo_state_paint::selected_states(state, false)
            .with_hover(state.with_hover_within().hovered())
            .with_active(state.with_active_within().active());
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::collection_slots(
                theme,
                states.focus(),
                openapp_style::GroundRole::Background,
            ),
            states,
        )
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn cancel_pointer_gesture(&self) {
        self.drag_state.set(None);
    }

    /// This viewport's wheel and gesture latch are the
    /// runtime's (`EdgePolicy::Chain`: at an edge the wheel goes on to the
    /// enclosing viewport), and so are its extents: the body below the header,
    /// the rows' extent, and the columns' run — a horizontal axis
    /// the window's direction owns (the columns place through the owner's
    /// typed mirror).
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.identity);
        if let Some(source) = mount.arena().pseudo_state_source(mount.widget_id()) {
            mount.bind(&self.focus_states, source);
        }
        // w6-05b2-ii — the band's rows mount under this node.
        self.rows.bind(mount);
        mount.scroll_viewport(
            openapp_widget::ScrollViewport::new(
                &self.scroll,
                openapp_widget::ScrollAxes::Both,
                openapp_widget::EdgePolicy::Chain,
            )
            // w6-05b2-ii — the rows are this node's children, laid out
            // offset-free; the runtime translates and clips them to the body.
            .children()
            .viewport(|table: &Self, ctx, bounds| {
                // Mount declarations run before prepared geometry publication.
                // Resolve the same header metric from this actual cascade.
                bounds
                    .split_edge(
                        openapp_geo::RectEdge::Top,
                        table.header_height(ctx.theme),
                        0.0,
                    )
                    .1
            })
            .extent(|table: &Self, ctx, bounds| {
                table.body_content_extent(ctx.theme, bounds, table.measured_row_pitch(ctx.theme))
            })
            // w5-14c — the runtime paints the body's bar (below the header)
            // and owns its drag.
            .scrollbar(
                openapp_widget::ScrollbarKind::Interactive,
                openapp_widget::ScrollbarMode::Auto,
            ),
        );
        self.mounted.set(Some(mount.mounted_node()));
        // w6-05a — this table is its body rows' item host: the runtime
        // resolves the enabled row under the pointer inside the declared body
        // (the sticky header is no item) and writes `items`.
        mount.item_host(
            openapp_widget::ItemHost::new(
                &self.items,
                |table: &Self| table.keys(),
                |table: &Self, bounds| {
                    let row0 = table.body_row_widget_rect(0, bounds.size.width);
                    openapp_widget::ItemGeometry::uniform(
                        bounds.origin.y + row0.origin.y,
                        row0.size.height,
                    )
                },
            )
            .enabled(|table: &Self, key: &K| {
                table
                    .keys()
                    .position(key)
                    .is_some_and(|row| table.row_is_enabled(row))
            }),
        );
    }

    fn capture(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers,
            ..
        } = event
        {
            if self
                .resizable_divider_at_local(self.geometry_bounds.to_local(*pos))
                .is_none()
            {
                self.select_pressed_row(*modifiers);
            }
        }
        EventResult::Ignored
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // A disabled table takes no input (the Radio / Checkbox gate).
        if self.is_disabled.get() {
            return EventResult::Ignored;
        }
        let direction = ctx.direction();
        if let Some(result) = crate::splitter::divider_pointer(
            &self.drag_state,
            ctx,
            event,
            CursorIcon::EwResize,
            |pos| pos.x,
            |pos, _| {
                self.resizable_divider_at_local(self.geometry_bounds.to_local(pos))
                    .map(crate::splitter::DividerStart::Drag)
            },
            |&(column, width), delta| {
                // Capture physical X, then apply the current direction to the delta,
                // preserving a held resize across a live direction change.
                let width = finitize_length(width + direction.delta(delta)).max(COLUMN_MIN_WIDTH);
                self.set_column_width(column, width);
            },
        ) {
            // Rejected divider presses must still reach ordinary row selection.
            if result == EventResult::Handled {
                return result;
            }
        }
        if let UiEvent::MouseDown {
            pos,
            button: MouseButton::Left,
            ..
        } = event
        {
            if let Some(column) = self.sortable_header_at_local(self.geometry_bounds.to_local(*pos))
            {
                self.sort_by_header(column);
                return EventResult::Handled;
            }
        }
        match event {
            UiEvent::MouseDown {
                button: MouseButton::Left,
                modifiers,
                click_count,
                ..
            } => {
                // Own-target row background; descendant presses select in
                // capture and must not toggle modifier selection again.
                let selected = ctx.bubbled_from().is_none() && self.select_pressed_row(*modifiers);
                if *click_count == 2 {
                    // The hovered item is an enabled body row (the header is no item).
                    if let Some(key) = self.items.peek().hovered {
                        self.activated.fire(key);
                        return EventResult::Handled;
                    }
                }
                if selected {
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            }
            UiEvent::KeyDown {
                key,
                modifiers,
                repeat,
                ..
            } => {
                if ctx.bubbled_from().is_none() && *modifiers == Modifiers::NONE {
                    if let Some(hierarchy) = &self.hierarchy {
                        if matches!(key, Key::ArrowLeft | Key::ArrowRight) {
                            let keys = self.keys();
                            // The row the keys act from, which a Shift extension
                            // moves away from the first selected one.
                            let selected = self.selected.peek();
                            if let Some(row) = selected
                                .current()
                                .and_then(|id| keys.position(id))
                                .or_else(|| selected.first().and_then(|id| keys.position(id)))
                            {
                                let opening =
                                    matches!(key, Key::ArrowRight) != ctx.direction().is_rtl();
                                if let Some(meta) = hierarchy.row(row) {
                                    let target = if opening {
                                        if meta.expanded == Some(false) {
                                            hierarchy.expand(row, true);
                                            None
                                        } else {
                                            hierarchy.first_child(row)
                                        }
                                    } else if meta.expanded == Some(true) {
                                        hierarchy.expand(row, false);
                                        None
                                    } else {
                                        hierarchy.parent(row)
                                    };
                                    if let Some(target) = target.filter(|&p| self.row_is_enabled(p))
                                    {
                                        if let Some(key) = keys.key_at(target) {
                                            crate::row_keys::click_row(
                                                &self.selected,
                                                key,
                                                Modifiers::NONE,
                                                keys.clone(),
                                            );
                                            self.scroll_row_into_view(target);
                                        }
                                    }
                                    return EventResult::Handled;
                                }
                            }
                        }
                    }
                }
                // Text/number descendants keep their editing navigation.
                if self.hierarchy.is_some() && ctx.bubbled_from().is_some() {
                    return EventResult::Ignored;
                }
                // w5-157 — the physical arrows reveal a column toward their side.
                if *modifiers == Modifiers::NONE && matches!(key, Key::ArrowLeft | Key::ArrowRight)
                {
                    let rightward = matches!(key, Key::ArrowRight);
                    return if self.reveal_column(ctx.direction(), rightward) {
                        EventResult::Handled
                    } else {
                        EventResult::Ignored
                    };
                }
                if let Some(column) = self.sort_chord_column(key, *modifiers) {
                    let sortable = self
                        .model
                        .columns()
                        .iter()
                        .any(|spec| spec.id == column && spec.sortable);
                    if !sortable {
                        return EventResult::Ignored;
                    }
                    if !*repeat {
                        self.sort_by_header(column);
                    }
                    return EventResult::Handled;
                }
                let keys = self.keys();
                // The table's own row keys; a cell's editor or control keeps
                // its own Enter, Space and Select All.
                if ctx.bubbled_from().is_none() {
                    if matches!(key, Key::Character(v) if v.eq_ignore_ascii_case("a"))
                        && modifiers.is_accelerator_chord(crate::editor::caret_edit::nav_platform())
                    {
                        crate::row_keys::select_all_rows(&self.selected, keys, |i| {
                            self.row_is_enabled(i)
                        });
                        return EventResult::Handled;
                    }
                    if matches!(key, Key::Enter | Key::Space) {
                        let Some(current) = self.selected.peek().current().cloned() else {
                            return EventResult::Ignored;
                        };
                        if !*repeat
                            && keys
                                .position(&current)
                                .is_some_and(|i| self.row_is_enabled(i))
                        {
                            if matches!(key, Key::Enter) {
                                self.activated.fire(current);
                            } else {
                                // Space toggles the current row: the accelerator
                                // click of the one row-click routine.
                                crate::row_keys::click_row(
                                    &self.selected,
                                    current,
                                    Modifiers::ACCELERATOR,
                                    keys.clone(),
                                );
                            }
                        }
                        return EventResult::Handled;
                    }
                }
                let Some(navigation) = crate::row_cursor::RowNavigation::for_key(key, *modifiers)
                else {
                    return EventResult::Ignored;
                };
                // Shift extends from the anchor; a plain move replaces the selection.
                let (selection, order) = (self.selected.clone(), keys.clone());
                let enabled = self.enabled_rows();
                let held = *modifiers;
                let cursor = self.cursor.with_publish(move |next| {
                    if let Some(key) = next {
                        if held.shift {
                            let rows = crate::row_keys::ClickOrder::new(
                                &selection,
                                &key,
                                held,
                                order.clone(),
                                enabled.as_deref(),
                            );
                            crate::row_keys::click_row(&selection, key, held, rows);
                        } else {
                            selection.update_if_changed(|s| s.select_only(key));
                        }
                    }
                });
                navigation
                    .advance(
                        &cursor,
                        &*keys,
                        crate::row_cursor::RowPage {
                            viewport_height: self.scroll.viewport_size_signal().peek().height,
                            pitch: self.prepared_row_pitch(),
                        },
                        |index| self.row_is_enabled(index),
                        |index| self.scroll_row_into_view(index),
                    )
                    .event_result()
            }
            _ => EventResult::Ignored,
        }
    }

    fn cursor_icon(
        &self,
        local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        // Advertise the resize affordance ONLY over a `resizable = true`
        // column's right-edge divider band (header band y); `None` everywhere
        // else — including a non-resizable column's divider (the `sidebar.rs:1046`
        // pattern). Reads the SAME override-aware `resizable_divider_at` as paint
        // + the drag-engage arm, so after a divider drag the EwResize band tracks
        // the moved edge (the #21 cursor↔hit↔paint contract — a base-extent
        // cursor band would stick at the stale pre-resize x).
        if self.resizable_divider_at_local(local_pos).is_some() {
            Some(CursorIcon::EwResize)
        } else {
            None
        }
    }

    fn is_focusable(&self) -> bool {
        true
    }

    /// A FILL box by default (the retired `IntrinsicFill`
    /// leaf's stamps: grow, shrink, cross-axis stretch), now that the table is
    /// a structural container; a declared size or flex intent wins.
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        let mut style = openapp_widget::Sizable::into_layout_style(self);
        style.flex_grow.get_or_insert(1.0);
        style.flex_shrink.get_or_insert(1.0);
        style
            .align_self
            .get_or_insert(openapp_widget::SelfAlign::Stretch);
        style
    }

    /// focus-outline — the resolved `focus` rung's ring, drawn just INSIDE the
    /// full-bleed table on top of its header and its rows (the node's
    /// children; a scroll viewport would clip an outside ring),
    /// through the one painter.
    fn paint_over_children(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let pointer = self.items.peek();
        let psr = crate::pseudo_state_paint::over_items(
            crate::pseudo_state_paint::read_pseudo_state(ctx),
            &pointer,
        );
        let (_, looks) = self.row_looks(
            &ctx.theme,
            ctx.app_theme(),
            psr,
            openapp_style::GroundRole::Background,
        );
        let ring = looks.base.outline(ctx.app_theme());
        openapp_widget::paint_outline_ring(ctx, bounds, looks.base.corner_radius, ring.inside());
    }

    /// The band's MOUNTED rows, each a row of cells.
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.rows.children(out);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.rows.forget(id);
    }

    /// No child floor: the table's box is its own
    /// measured extent, and the rows it places never size it.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }

    /// The table's layout asks for its band (through the
    /// band gate it re-runs only when the band changes) and places each
    /// mounted row on its body band: below the sticky header, the columns'
    /// run wide, offset-free (the runtime translates and clips the rows to
    /// the body).
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let pitch = self.measured_row_pitch(cascade);
        self.band_pitch.set(pitch);
        // The gate says WHEN to lay out again. The band itself is computed here:
        // the gate's answer can predate this layout's row pitch, when the body
        // height was known before the first layout (a kept `ScrollController`).
        let _ = self.band.get();
        let band = crate::row_window::band(
            self.model.row_count(),
            pitch,
            self.scroll.offset_signal().peek().y,
            self.scroll.viewport_size_signal().peek().height,
        );
        let header = self.header_height(cascade);
        let keys = self.keys();
        let wanted: Vec<K> = band.filter_map(|row| keys.key_at(row)).collect();
        let (pointer, selection, source) =
            (self.items.clone(), self.selected.clone(), self.keys.clone());
        let (model, enabled) = (Rc::clone(&self.model), self.row_enabled.clone());
        let state: openapp_widget::RowState<K> = Rc::new(move |key: &K| {
            let (hovered, active) = pointer.pointer_signal().get().of(key);
            let keys = source(&model);
            let position = keys.position(key);
            let selection = selection.get();
            openapp_widget::ItemState::default()
                .with_hovered(hovered)
                .with_active(active)
                .with_selected(
                    position.is_some_and(|p| crate::row_keys::row_selected(&*keys, &selection, p)),
                )
                .with_disabled(position.is_some_and(|index| {
                    enabled.as_ref().is_some_and(|enabled| {
                        !enabled(&TableRow {
                            index,
                            model: &*model,
                        })
                    })
                }))
        });
        let revision = self.content_gate();
        let content = if self.retain_rows {
            let columns: Vec<_> = self.model.columns().iter().map(|c| c.id).collect();
            let mut retained = self.retained_columns.borrow_mut();
            if retained.0 != columns {
                retained.0 = columns;
                retained.1 = retained.1.wrapping_add(1);
            }
            retained.1
        } else {
            revision
        };
        self.rows.want(
            wanted,
            Some(content),
            &state,
            &self.row_template(cascade, direction, revision),
        );
        let width = self
            .columns_width(cascade, own_solved_size.width)
            .max(own_solved_size.width);
        Some(openapp_widget::StructuralPlacement::new(
            self.rows.placements(|key| {
                keys.position(key).map(|row| {
                    let band = openapp_layout::rows::FixedRows::new(pitch).rect(row, width);
                    openapp_geo::space::Rect::new(
                        0.0,
                        header + band.origin.y,
                        width,
                        band.size.height,
                    )
                })
            }),
        ))
    }

    /// A table's width is its column policy; only a table with
    /// NO columns has nothing declared, and is reported once in debug when it
    /// is committed 0 wide with rows to show.
    fn commit_layout_side_effect(
        &self,
        committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let rows = self.model.row_count_untracked();
        let no_width = self.model.columns_untracked().is_empty()
            && committed_rect.size.width <= 0.0
            && rows > 0;
        self.fill_latch.note("TableView", no_width, rows);
    }

    fn type_name(&self) -> &'static str {
        if self.hierarchy.is_some() {
            "TreeGrid"
        } else {
            "TableView"
        }
    }

    /// **Fill-leaf displacer cure (the `CodeArea` idiom, `code_area.rs:3004`).**
    /// The reconciler stamps `flex_grow 1` + `flex_shrink 1` + `flex_basis
    /// Length(0)` + `align_self Stretch` + `Auto × Auto` size. Without this the
    /// leaf falls to the measured-leaf arm, which freezes the FULL content
    /// extent (`measure_context` below — header + every row) as a rigid
    /// `Length × Length` floor: a bare `table_view(..).fill()` inside a fill
    /// container solves to its whole-content height, so the declared viewport sees
    /// `viewport == content` and IGNORES every wheel until an unrelated
    /// relayout re-solves the stretch (the Support-Desk "must click before the
    /// queue scrolls" finding). `basis 0` removes the floor; the box fills its
    /// container and the committed viewport is the REAL clip window, so the
    /// wheel overflow gate is live from the first frame.
    ///
    /// A STRUCTURAL container now (its rows are its
    /// children), sized as the measured leaf it was ([`Self::measure_context`]),
    /// filling by default through [`Widget::layout_style`]'s stamps.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Measured,
            Vec::new(),
        ))
    }

    /// The connected-tree content-height source (mirrors `Tree<N>` /
    /// `VirtualList`, `tree/widget.rs:901`) — under `IntrinsicFill` (above)
    /// this feeds taffy's INTRINSIC sizing only (the `CodeArea` hug-preferred
    /// compose): hug-sized ancestors read the full table extent while fill
    /// contexts keep the grow-1/basis-0 stretch. Reports `Size { width,
    /// header band + row_count * row_height }` — the FULL content extent the
    /// shadow measure sources. Without it the leaf default collapses to `0×0`
    /// under a fill container (no body paint, no scrollbar sizing). `None`
    /// (max-content) reports width 0 (a fill table has no preferred
    /// max-content width). The height is computed eagerly (the closure captures
    /// the value, not `&self`).
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let height = self.content_height(self.header_height(theme), self.measured_row_pitch(theme));
        // Card `w5-206`: the max-content width is the declared column policy
        // . It reads the columns, never a row.
        let preferred = table_preferred_width(
            self.model.columns(),
            &self.column_widths.get(),
            &self.auto_widths(theme),
        );
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: width.unwrap_or(preferred).max(0.0),
                    height,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    /// The table's structural node, published by default; the declared role /
    /// name (`Accessible`) override it. The body rows publish as child nodes
    /// through `accessibility_items`; the container node also carries the
    /// live selection audibly.
    ///
    /// **The selection readout (the P1 "selection is inaudible" fix).** The
    /// published node reflects the live single-selection `Signal<Option<usize>>`
    /// through its `value` readout ONLY — the container carries no
    /// `state.selected` (a11y-airtight NS-tier: only a per-row item is selected,
    /// never the table container). `value` speaks
    /// the selected row's position within the table (`"Row 4 of 20"`) or, with
    /// nothing selected, the row count (`"20 items"`) — the `CalendarView`
    /// `name = selected-day` precedent (`crate::collection_a11y`). The
    /// republish rides the existing paint-dirty → `ax_dirty_set` chain:
    /// [`Renderable::paint`] reads `self.selected.get()`, so a selection flip
    /// repaints AND republishes this node with the fresh readout. This method
    /// peeks (the paint-side read owns the edge), mirroring
    /// `SelectableRow::accessibility`.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // COMPLIANCE-BY-DEFAULT (container-default flip) — a table is a
        // collection: it publishes its structural node BY DEFAULT (role
        // `AxRole::ListBox`, the closest shipped grid/collection role; no
        // `Table`/`Grid` variant exists) so an UNNAMED table is still
        // enumerable + operable (its synthetic per-row item nodes realize
        // through this node). The `.accessibility` / `.accessibility_label`
        // builders are now PURE OVERRIDES; the opt-OUT is
        // `.accessibility_hidden()`. A structural role carries no name
        // requirement — the live selection readout below speaks the state.
        let role = if self.hierarchy.is_some() {
            openapp_a11y::AxRole::TreeGrid
        } else {
            openapp_a11y::AxRole::ListBox
        };
        let selected = self.selected.peek();
        let keys = self.keys();
        let value = crate::collection_a11y::collection_value(
            selected.len(),
            selected.first().and_then(|key| keys.position(key)),
            self.model.row_count(),
        );
        // The NS-tier container door: no name, never
        // selected (a per-row property), the readout in `value`.
        Some(crate::collection_a11y::container_node(role, Some(value)))
    }

    /// **container-item-nodes (a11y-airtight) — synthetic per-ROW children BY
    /// DEFAULT.** Every published `TableView` enumerates its MATERIALIZED body
    /// rows as `ListBoxOption` nodes so a VoiceOver user can walk the rows,
    /// hear which is selected, and press one — the developer writes ZERO a11y
    /// code (the opt-out doctrine). Per-CELL nodes are out of scope; the ROW is
    /// the item.
    ///
    /// - `total = row_count()` (stamped `size_of_set`); the items are exactly
    ///   the visible body window paint materializes (`first_row..last_row`,
    ///   from the SAME cached bounds − `header band` + scroll offset), so the
    ///   build is O(window), not O(row_count) — the a11y perf fence.
    /// - The row item carries NO name of its own: its cells are its MOUNTED
    ///   children and publish under it with their own names, so
    ///   the AX names and the painted cells are the same nodes.
    /// - `key` = `position` = the ABSOLUTE row index (the [`openapp_model::TableModel`] exposes
    ///   no per-row identity; the selection is `Option<usize>` keyed by row
    ///   index), and `selected` is the live single-selection verdict.
    /// - The item RECT is `TableView::body_row_widget_rect` — the SAME body-row
    ///   geometry `paint` places the cells with — so the published item bounds
    ///   land on the painted band (a frameless item node is skipped by the
    ///   macOS accessibility cursor / Voice Control / the magnifier).
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        let total = self.model.row_count();

        let Some(bounds) = self.geometry_bounds.peek() else {
            return Some(openapp_a11y::AxItemCollection::new(total, Vec::new()));
        };
        // w6-05b2-ii — a table laid out but not yet prepared (its rows mint
        // in the layout, before the preparation) has no body band to publish.
        if self.prepared_geometry.get().is_none() {
            return Some(openapp_a11y::AxItemCollection::new(total, Vec::new()));
        }
        // The SAME body window math as `paint`: first_row = floor(oy/h);
        // FixedRows selects rows intersecting the unobscured body viewport.
        let body_vh = self.body_viewport(bounds).size.height;
        let range = self.visible_rows(bounds.size);
        let first_row = range.start;
        let last_row = range.end;
        // Has this table actually been painted into a box with a body band?
        // Only then do its rows have on-screen geometry to publish.
        let framed = bounds.size.width > 0.0 && body_vh > 0.0;
        let selected = crate::row_keys::SelectedRows {
            selection: self.selected.peek(),
            keys: self.keys(),
        };
        // The column headers first (reading order: the header band, then the
        // body rows).
        let mut items = if framed {
            self.header_ax_items(SpaceRect::<Local> {
                origin: SpacePoint::ZERO,
                size: bounds.size,
            })
        } else {
            Vec::new()
        };
        if first_row < total {
            for row_idx in first_row..last_row {
                // w6-05b2-ii (F7) — the row's cells are its MOUNTED children
                // and publish under this item with their own names; the item
                // carries none of its own.
                let name: Option<String> = None;
                // Card `w5-24`: the row KEY hashed — an item keeps its AX node
                // (and assistive focus) through a reorder; through the one door
                // (card `w6-05b1`). A row with no key has no item.
                let Some(key) = selected.keys.key_at(row_idx) else {
                    continue;
                };
                items.extend(openapp_widget::ax_item(
                    &*selected.keys,
                    &key,
                    {
                        let mut node =
                            crate::collection_a11y::item_node(name, selected.is(row_idx));
                        if let Some(hierarchy) = &self.hierarchy {
                            node.role = openapp_a11y::AxRole::Row;
                            node.state.disabled = !self.row_is_enabled(row_idx);
                            node.state.row_index = Some(row_idx);
                            if let Some(meta) = hierarchy.row(row_idx) {
                                node.state.level = Some(meta.depth + 1);
                                node.state.expanded = meta.expanded;
                            }
                        }
                        node
                    },
                    // The row's own frame, from the SAME `body_row_widget_rect`
                    // SSOT paint washes/places the row with — so the item node's
                    // published bounds land exactly on the painted band (a
                    // frameless item is skipped by the macOS a11y cursor). A
                    // DEGENERATE cached box (no paint yet — the pre-paint window
                    // still materializes one speculative row) publishes honestly
                    // frameless rather than claiming a zero-area frame.
                    framed.then(|| {
                        let r = self.body_row_widget_rect(row_idx, bounds.size.width);
                        [r.origin.x, r.origin.y, r.size.width, r.size.height]
                    }),
                ));
            }
        }
        Some(openapp_widget::ax_items(&*selected.keys, items))
    }
}

#[cfg(test)]
mod current_table_geometry_controls {
    use super::*;
    use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange};
    // Intentionally not Clone: view-private sharing must not strengthen M's public bound.
    struct Model {
        alternate: Signal<bool>,
        first: Vec<ColumnSpec<u8>>,
        second: Vec<ColumnSpec<u8>>,
        notifier: Notifier<TableChange>,
    }
    impl TableModel for Model {
        type Item = usize;
        type ColumnId = u8;
        fn row_count_untracked(&self) -> usize {
            1
        }
        fn columns_untracked(&self) -> &[ColumnSpec<u8>] {
            if self.alternate.peek() {
                &self.second
            } else {
                &self.first
            }
        }
        fn cell_untracked(&self, row: usize, _: u8) -> Option<usize> {
            (row == 0).then_some(0)
        }
    }

    impl openapp_model::ModelPublisher for Model {
        type Change = openapp_model::TableChange;

        fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
            self.notifier.clone()
        }
    }
    fn column(id: u8, width: ColumnWidth) -> ColumnSpec<u8> {
        ColumnSpec::new(id, format!("Column {id}"), width).with_resizable(true)
    }
    #[test]
    fn workspace_width_binding_repairs_values_and_resize_preserves_siblings() {
        crate::test_worker::on_main(|| {
            openapp_widget::build_arena::detached_build(|| {
                let workspace = Signal::new((
                    HashMap::from([(0u8, 2.0f32), (1, f32::NAN), (99, 10.0)]),
                    "draft".to_owned(),
                ));
                let widths =
                    workspace.project(|state| state.0.clone(), |state, widths| state.0 = widths);
                let table = table_view(Model {
                    alternate: Signal::new(false),
                    notifier: Notifier::new(),
                    first: vec![
                        column(0, ColumnWidth::Flex(1)),
                        column(1, ColumnWidth::Flex(1)),
                    ],
                    second: vec![],
                })
                .column_widths(widths);
                assert_eq!(workspace.peek().0, HashMap::from([(0u8, COLUMN_MIN_WIDTH)]));
                table.set_column_width(1, 180.0);
                assert_eq!(workspace.peek().0.get(&1), Some(&180.0));
                assert_eq!(workspace.peek().1, "draft");
            })
        });
    }
    #[test]
    fn columns_overrides_and_header_metrics_are_live_without_preparing_cell_widgets() {
        crate::test_worker::on_main(|| {
            openapp_widget::build_arena::detached_build(|| {
                let alternate = Signal::new(false);
                let notifier = Notifier::<TableChange>::new();
                let table = table_view(Model {
                    alternate: alternate.clone(),
                    notifier: notifier.clone(),
                    first: vec![
                        column(0, ColumnWidth::Flex(1)),
                        column(1, ColumnWidth::Flex(1)),
                    ],
                    second: vec![
                        column(0, ColumnWidth::Fixed(80.0)),
                        column(1, ColumnWidth::Flex(1)),
                    ],
                });
                let bounds = Signal::new(Some(SpaceRect::<Committed>::new(
                    100.0, 200.0, 300.0, 160.0,
                )));
                let direction = Signal::new(openapp_geo::LayoutDirection::Ltr);
                let style = Signal::new(Some(openapp_style::ComputedStyle::root_default()));
                let _binding = table.geometry().unwrap().bind(
                    openapp_widget::GeometryBinding::detached_with_style(
                        bounds.read_only(),
                        direction.read_only(),
                        style.read_only(),
                    ),
                );
                openapp_widgets_testkit::refresh_widget_geometry(&table, bounds.peek().unwrap());
                let original = table.column_extents();
                assert_eq!(original[0], (0, 0.0, 150.0));
                let work = table.geometry_evaluations.get();
                for _ in 0..32 {
                    let read = table.column_extents();
                    assert!(Rc::ptr_eq(&original, &read));
                    assert_eq!(original.as_ptr(), read.as_ptr());
                    let _ = table.cursor_icon(SpacePoint::new(150.0, 10.0));
                }
                bounds.set_if_changed(bounds.peek());
                style.set_if_changed(style.peek());
                openapp_signals::SignalRuntime::settle_derived();
                assert_eq!(
                    table.geometry_evaluations.get(),
                    work,
                    "clean pointer/identity reads do no column or typography work"
                );
                bounds.set(Some(SpaceRect::new(100.0, 200.0, 400.0, 160.0)));
                openapp_signals::SignalRuntime::settle_derived();
                assert_eq!(table.geometry_evaluations.get(), work + 1);
                assert_eq!(table.column_extents()[0], (0, 0.0, 200.0));
                assert_eq!(
                    table.cursor_icon(SpacePoint::new(200.0, 10.0)),
                    Some(CursorIcon::EwResize),
                    "actual resize hit edge follows current width"
                );
                alternate.set(true);
                notifier.notify(&TableChange::ColumnsChanged);
                openapp_signals::SignalRuntime::settle_derived();
                assert_eq!(table.geometry_evaluations.get(), work + 2);
                assert_eq!(table.column_extents()[0], (0, 0.0, 80.0));
                assert_eq!(
                    table.cursor_icon(SpacePoint::new(80.0, 10.0)),
                    Some(CursorIcon::EwResize)
                );
                table.column_widths.update_if_changed(|widths| {
                    widths.insert(0, 96.0);
                });
                openapp_signals::SignalRuntime::settle_derived();
                assert_eq!(table.geometry_evaluations.get(), work + 3);
                assert_eq!(table.column_extents()[0], (0, 0.0, 96.0));
                assert_eq!(table.column_extents()[1], (1, 96.0, 304.0));
                assert_eq!(
                    table.cursor_icon(SpacePoint::new(96.0, 10.0)),
                    Some(CursorIcon::EwResize)
                );
                let old_header = table.prepared_header_height();
                let mut scoped = style.peek().unwrap();
                scoped.type_scale.small = 60.0;
                style.set(Some(scoped));
                openapp_signals::SignalRuntime::settle_derived();
                assert_eq!(table.geometry_evaluations.get(), work + 4);
                assert!(
                    table.prepared_header_height() > old_header,
                    "header metric follows actual type ramp without prepare"
                );
            })
        });
    }
}

#[cfg(test)]
mod preferred_width {
    use super::*;
    use openapp_model::{ColumnSpec, ColumnWidth};
    fn column(id: u8, width: ColumnWidth) -> ColumnSpec<u8> {
        ColumnSpec::new(id, String::new(), width).with_resizable(true)
    }
    /// The preferred width is the declared column policy:
    /// Fixed at its width, Auto at its measured width, Flex at the resize
    /// floor, a resized column at its (floored) override — the placement's
    /// own pass 1.
    #[test]
    fn the_preferred_width_is_the_column_policy_with_resized_overrides() {
        let columns = [
            column(0, ColumnWidth::Fixed(80.0)),
            column(1, ColumnWidth::Auto),
            column(2, ColumnWidth::Flex(1)),
            column(3, ColumnWidth::Flex(3)),
        ];
        let none = HashMap::new();
        let auto = HashMap::from([(1u8, 97.0)]);
        assert_eq!(
            table_preferred_width(&columns, &none, &auto),
            80.0 + 97.0 + 2.0 * COLUMN_MIN_WIDTH
        );
        assert_eq!(
            table_preferred_width(&columns, &none, &none),
            80.0 + COLUMN_MIN_WIDTH + 2.0 * COLUMN_MIN_WIDTH,
            "an Auto column not yet measured holds the resize floor"
        );
        // A resized Flex column counts its override, not the floor; a resized
        // Fixed column its override, not its spec; an override under the floor
        // is floored.
        let resized = HashMap::from([(2u8, 150.0), (0u8, 10.0)]);
        assert_eq!(
            table_preferred_width(&columns, &resized, &auto),
            COLUMN_MIN_WIDTH + 97.0 + 150.0 + COLUMN_MIN_WIDTH
        );
        // The placement at the preferred width fills exactly that width (the
        // Flex columns share the floors' sum by weight).
        let at = table_preferred_width(&columns, &none, &auto);
        let extents = table_column_extents(&columns, at, &none, &auto);
        assert_eq!(extents.last().map(|(_, x, w)| x + w), Some(at));
        assert_eq!(
            table_preferred_width::<u8>(&[], &none, &none),
            0.0,
            "no columns: nothing declared"
        );
    }
}
