//! [`SheetView`] — a virtualized spreadsheet surface over typed cell values.
//!
//! # What this widget IS
//!
//! `SheetView` is a sibling of [`TableView`](crate::TableView), using tracked
//! model reads, that paints a sparse [`SparseGridModel`] into a small viewport
//! through the grid engine's 2D window. Unsized sheets prefer six live columns
//! by ten live rows plus headers; Sizable declarations override that
//! preference. The full axes remain the scrollable content extent. Paint and
//! accessibility windows also respect the window and ancestor clips:
//!
//! - **Bounded children.** [`Widget::children`] reports the frozen-pane
//!   quadrant nodes; each quadrant mounts only the widget cells
//!   ([`SheetView::widget_cells`]) inside its visible band. Value cells are
//!   transient paint output and mint no arena nodes — the property that lets
//!   a `1_000_000 × 1_000_000` sheet paint in a bounded frame.
//! - **2D-windowed.** Geometry preparation calls
//!   [`GridWindow::compute`](openapp_grid::engine::GridWindow::compute) to obtain
//!   the [`VisibleGrid`] — the INDEPENDENTLY
//!   windowed `rows × cols` ranges — and iterates ONLY that window (tens of cells),
//!   NEVER the model's `u32 × u32` address space. A non-virtualized paint that
//!   walked the whole address space would emit ~10¹² cell ops and never return; the
//!   bounded per-cell emission count is the virtualization proof.
//! - **Model-owned publication.** Preparation observes the model's geometry
//!   channel and painting observes content reads. Changes invalidate the actual
//!   reading widget/window through the signal graph; this widget installs no
//!   model listener or separate repaint bridge.
//! - **Per-column typed-value formatter.** Each occupied
//!   [`CellContent::Value`] cell renders its
//!   [`CellValue`] through the configured formatter
//!   (`Fn(&CellValue) -> String`, the pillar-1 typed-value fast path); without
//!   one, through the one format door in the sheet's locale.
//!
//! # Frozen-pane paint split + header routing
//!
//! On top of the core, the sheet adds its CHROME + scroll
//! correctness:
//!
//! - **Frozen-pane PAINT split.** Geometry preparation asks GR2 for the
//!   4-quadrant [`FrozenLayout`] via
//!   [`GridWindow::compute_with_frozen`](openapp_grid::engine::GridWindow::compute_with_frozen)
//!   (instead of the plain single [`GridWindow::compute`] window), then paints
//!   the frozen leading-COLUMN band from the [`FrozenLayout::frozen_col`]
//!   quadrant (whose horizontal offset GR2 zeroed → PINNED x) and the scrolling
//!   body from the [`FrozenLayout::body`] quadrant (scroll-translated x). A
//!   pinned column keeps its x under a horizontal scroll while the body slides.
//! - **Header divider drag → GR1 col-width write.** A drag on a column-header
//!   divider hot-zone routes into
//!   [`SparseGridModel::set_col_width`](openapp_model::SparseGridModel::set_col_width)
//!   — the persistent resize metadata.
//! - **Row-header click → GR2 whole-row selection.** A click on the row-header
//!   strip routes into [`Selection2D::select_row`](openapp_grid::engine::Selection2D::select_row)
//!   (the O(1) whole-axis mode), not the single-cell `click`.
//! - **Body-cell click + keyboard cursor (owner addendum, 2026-08-02).** A
//!   body-cell click resolves through the frozen-aware axis translation into
//!   [`Selection2D::click`] (SHIFT-click extends); arrows / Tab / Home route
//!   into [`Selection2D::move_active`](openapp_grid::engine::Selection2D::move_active)
//!   with scroll-follow; Copy / Paste (Cmd+C / Cmd+V on macOS, Ctrl+C /
//!   Ctrl+V on Windows and Linux) drive the clipboard verbs. The widget is
//!   focusable; the selection paints (wash + active outline). Pinned by
//!   `behav_gr6_sheet_keyboard_cursor.rs`.
//! - **Pointer drag-select + Accelerator+A + column headers + disjoint.** The
//!   four selection entry points (the accelerator is Cmd on macOS, Ctrl on
//!   Windows and Linux):
//!   - **Drag-select** — a body-cell `MouseDown` latches a drag; a following
//!     `MouseMove` maps the pointer through the frozen-aware inverse hit-test and
//!     [`Selection2D::extend_to`] (anchor fixed, active follows the pointer, wash
//!     updates live via the V02-E frame service); `MouseUp` releases. A pointer
//!     past the header edges / outside the body CLAMPS to the nearest body cell
//!     (row 0 / col 0 low-edge saturation). A pointer PAST the painted bounds
//!     additionally arms the EDGE AUTO-SCROLL driver — a repeating interval that
//!     keeps scrolling the sheet toward the pointer (and growing the selection
//!     into the scrolled-in rows/cols) EVEN with the mouse held perfectly still
//!     (see `AutoScrollCtx` + `cell_clamped`).
//!   - **Accelerator+A** → [`Selection2D::select_all`] (O(1) whole-grid rect; the wash
//!     stays windowed).
//!   - **Column-header click** → [`Selection2D::select_col`] (the mirror of the
//!     row-header → `select_row`); SHIFT-click →
//!     [`Selection2D::extend_col`](openapp_grid::engine::Selection2D::extend_col)
//!     (the whole-column band). The row header gains the symmetric SHIFT →
//!     [`Selection2D::extend_row`](openapp_grid::engine::Selection2D::extend_row).
//!   - **Accelerator+click** on a body cell → [`Selection2D::add_disjoint`] (a disjoint
//!     rect); the wash paints over ALL rects (membership is the real rect set).
//!   Pinned by `behav_gr6_sheet_pointer_selection.rs`.
//!
//! # TSV clipboard interop
//!
//! `SheetView` has the two
//! clipboard verbs every spreadsheet must have, over the platform
//! [`Clipboard`] service:
//!
//! - **COPY** — [`copy_selection_to_clipboard`](SheetView::copy_selection_to_clipboard)
//!   serializes the GR2 [`Selection2D`] bounding rect to TSV (a TAB between the
//!   columns of a row, a NEWLINE between rows, NO trailing newline — the `a b /
//!   c d` block becomes EXACTLY `"a\tb\nc\td"`) and hands it to
//!   [`Clipboard::set_text`](openapp_platform::Clipboard::set_text). Cells carry
//!   what they DISPLAY (a localized copy is not parsed back to typed values);
//!   `Empty`/`Paragraph`/`Widget` cells
//!   render as an empty field.
//! - **PASTE** — [`paste_at`](SheetView::paste_at) reads
//!   [`Clipboard::get_text`](openapp_platform::Clipboard::get_text), splits the
//!   TSV on `\n` (rows) then `\t` (cols), and writes each parsed value back into
//!   the model via [`set_cell`](openapp_model::SparseGridModel::set_cell) as a
//!   [`CellContent::Value`]`(`[`CellValue::Text`]`)` — the Text baseline (typed
//!   re-inference is a declared v2 seam).
//! - **Fill-handle seam** — [`with_fill_handle`](SheetView::with_fill_handle)
//!   opts in the Excel drag-fill grip (F2, live): the active selection's
//!   bottom-right corner paints a grip square, a grip drag sweeps a
//!   single-axis target range from the source, and release replicates the
//!   source block into it. Fill SEMANTICS (relative-reference adjustment) are an
//!   APP concern via the [`fill_content`](SheetView::fill_content) transform
//!   seam (pillar-2 split); the widget owns grip / gesture / target-range /
//!   commit and defaults to a verbatim copy.
//!
//! # Formula-bar seam
//!
//! `SheetView` has a PUBLIC two-half
//! formula-bar seam — the out-of-cell twin of the GR3 in-cell editor — that an
//! APP (not the framework) drives from a formula-bar text field:
//!
//! - **READ half** — [`formula_bar_buffer_signal`](SheetView::formula_bar_buffer_signal)
//!   returns a reactive [`ReadSignal<String>`](openapp_signals::ReadSignal)
//!   [`derived`] from the ACTIVE cell's RAW edit
//!   buffer (the [`CellValue`]'s canonical string, NOT the per-column formatter
//!   display render). An app formula-bar [`TextField`](crate::TextField) binds
//!   to it (reactive-by-design — a `Signal`, never an `on_*` callback). Because
//!   the derivation reads [`SparseGridModel::cell`] on the SAME `Rc`-shared
//!   model the paint path reads, it is a genuine VIEW over model state, not a
//!   write-only scratch field.
//! - **WRITE half** — [`commit_formula_bar`](SheetView::commit_formula_bar)
//!   takes the new raw string (the app has already done its own parsing),
//!   resolves the active [`CellAddr`] from the SAME GR2
//!   [`Selection2D::active`](openapp_grid::engine::Selection2D::active) anchor,
//!   and writes the cell through the GR1 [`set_cell`](openapp_model::SparseGridModel::set_cell)
//!   mutator — REAL, damage-tracked model state. It commits through the SAME
//!   write path as the in-cell editor, so the two edit surfaces cannot diverge.
//!
//! Styled-paragraph (RichDocArea-tier) cell editing is NOT this seam's concern
//! (deferred to GR5); every observable here is typed-value / `TextField`-tier.
//!
//! # Header labels + gridlines
//!
//! A sheet must READ as a spreadsheet, so it paints BOTH visible header
//! labels AND cell-boundary gridlines:
//!
//! - **Header LABELS.** The column-header band paints spreadsheet-style column
//!   letters (`A`, `B`, … `Z`, then the bijective base-26 rollover `AA`, `AB`,
//!   …) centered over each column; the row-header band paints 1-based row
//!   numbers (`1`, `2`, …) centered in each row. Labels are driven by the SAME
//!   [`AxisMetrics`]/[`GridWindow`] geometry the cells paint with — never a
//!   parallel axis computation — so a label sits exactly over its track under
//!   scroll, honors the frozen-pane split (labels over a pinned band stay
//!   pinned; body labels scroll-translate — the same quadrant discipline as the
//!   cell paint), and tracks a column resize. Styled with the theme foreground
//!   (the [`TableView`](crate::TableView) header idiom) on the header-strip
//!   backdrop.
//! - **GRIDLINES.** A theme-derived hairline (`ctx.theme.color` at
//!   `GRIDLINE_ALPHA` — NOT a hardcoded grey, so it tracks light/dark) rules
//!   every visible column boundary and row boundary. The lines are emitted from
//!   the SAME per-cell [`GridWindow::cell_rect`] each cell fills, so they land
//!   exactly on the track boundaries at any scroll offset, pin/translate
//!   correctly under frozen panes (the frozen-col right edge is the single seam
//!   line — no double-stroke, no gap), and follow a column resize.
//!
//! A model span paints one union box and one anchor value; covered
//! cells emit no interior gridlines. Paint, selection and the in-cell editor
//! use the same frozen-aware union geometry.
//!
//! # In-cell editing (`V02-B2R`)
//!
//! `SheetView` edits cells IN PLACE, through the ONE GR3
//! [`GridEditController`] (the containment
//! doctrine — no parallel edit path):
//!
//! - **Begin (Excel grammar).** With the sheet focused and no edit live, a
//!   printable character BEGINS an edit seeded from that character
//!   (typing-starts-edit); **Enter** or **F2** begins seeded from the cell's
//!   existing value (caret at end). Both route through
//!   `GridEditController::begin_edit`, seeding the
//!   shared `edit_buffer` `Signal` the mounted editor binds
//!   to.
//! - **The mounted editor is a REAL [`TextField`](crate::TextField).** The
//!   `editing_cell` SSOT drives the `V02-B1` runtime arena seam
//!   (`as_grid_edit_control` →
//!   [`Runtime::reconcile_grid_editors`](openapp_widget::Runtime)) to mount a
//!   single `GridCellEditor` host —
//!   whose child is a genuine, self-painting `TextField` — over the cell.
//!   Exactly-one-editor is structural (the single-`Option` SSOT). The `TextField`
//!   is focused, so keys reach IT (its own in-buffer caret / selection / IME;
//!   arrows move the text caret, not the grid cursor), and it PAINTS itself —
//!   the sheet only SUPPRESSES the editing cell's committed value and hands the
//!   runtime's grid-editor overlay pass the force-pinned cell rect (so a
//!   scroll-out mid-edit never tears the edit down). The `TextField`'s own caret,
//!   selection band, and text are its own rendering, not a hand-painted buffer.
//! - **Commit / cancel.** **Enter** commits then moves the cursor DOWN, **Tab**
//!   commits then moves RIGHT (Shift+Tab LEFT) — through
//!   `GridEditController::commit_edit` with the
//!   model as the [`CellWriter`] (commit-before-
//!   navigate), applying TYPED RE-INFERENCE (clean `i64` → `Int`, clean finite
//!   `f64` → `Float`, else `Text`; an empty buffer clears the cell). **Esc**
//!   cancels with the model left untouched. Enter is the child's `submitted`
//!   event;
//!   Tab / Esc BUBBLE from the focused `TextField` to the host wrapper.
//!
//! Styled-paragraph (RichDocArea-tier) cell editing is still a GR5 concern; the
//! in-cell editor here is `TextField`-tier — but a genuine, mounted `TextField`,
//! so IME anchoring / within-buffer clipboard / word-nav / undo come from the
//! shipped widget rather than being re-implemented.
//!
//! # What this widget is NOT (yet)
//!
//! In-cell HEADER editing (renaming a column) is not this widget's concern —
//! header labels are READ-ONLY chrome. A reader must not mistake this for the
//! finished sheet; it establishes the virtualized surface + frozen split +
//! header routing + chrome + in-cell editing those layers build upon.
//!
//! # Model type
//!
//! The sheet takes its model by name: [`SparseGridModel<CellContent>`](SparseGridModel)
//! is the one grid model, and the cells, spans and track metadata the sheet
//! reads are its own methods. A formula sheet passes the reactive
//! `ReactiveSheetModel`, which keeps its cells in the same model.

mod range_navigation;
mod sheet_actions;
mod sheet_context;
pub use sheet_context::{SheetContext, SheetContextTarget};
#[path = "sheet_view/sheet_move.rs"]
mod sheet_move;
#[path = "sheet_view/sheet_overflow.rs"]
mod sheet_overflow;
pub use sheet_actions::{
    SheetCellAction, SheetCellActions, SheetInteractionPolicy, SheetMoveCommand, SheetMoveMode,
};
type ActionRegions = Rc<RefCell<std::collections::BTreeMap<(u32, u32), Option<SpaceRect<Local>>>>>;

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::{Rc, Weak};

use openapp_geo::space::{Committed, Content, Local, Point as SpacePoint, Rect as SpaceRect};
type Rect = SpaceRect<Committed>;
type CommittedPoint = SpacePoint<Committed>;
use openapp_geo::{Alignment, Point, Size, WidgetId};
use openapp_grid::__private::{CellWriter, GridEditController};
use openapp_grid::engine::{
    AxisMetrics, CellDirection, Frozen, FrozenLayout, GridWindow, Selection2D, VisibleGrid,
};
use openapp_model::CellAddr as GridCell;
use openapp_model::{CellAddr, CellContent, CellRect, CellValue, SelectionMode, SparseGridModel};
use openapp_paint::Paragraph as _;
use openapp_paint::{Paint, ParagraphPlacement as _, TextBox};
use openapp_platform::{
    Clipboard, CursorIcon, EventResult, Key, MouseButton, PlatformError, UiEvent,
};
use openapp_signals::{derived, ReadSignal, Signal};
use openapp_widget::{
    interval, AccessibilityNode, EventCtx, GridEditControl, IntervalHandle, PaintCtx, Renderable,
    Widget,
};

use crate::grid_cell_editor::{
    commit_buffer, infer_committed_content, CellEditorOptions, EditSource, EditorField,
    GridCellEditor,
};
use crate::scroll::ScrollController;

#[inline]
fn grid_line(track: usize) -> u32 {
    u32::try_from(track).unwrap_or(u32::MAX)
}
#[inline]
fn grid_cell(row: usize, col: usize) -> GridCell {
    GridCell::new(grid_line(row), grid_line(col))
}
fn navigate_visible(
    rows: &AxisMetrics,
    cols: &AxisMetrics,
    cell: GridCell,
    direction: CellDirection,
) -> GridCell {
    let step = |axis: &AxisMetrics, index: u32, forward: bool| {
        let index = index as usize;
        let next = if forward {
            axis.next_visible(index.saturating_add(1))
        } else {
            index.checked_sub(1).and_then(|i| axis.previous_visible(i))
        };
        grid_line(next.unwrap_or(index.min(axis.count().saturating_sub(1))))
    };
    match direction {
        CellDirection::Up => GridCell::new(step(rows, cell.row, false), cell.col),
        CellDirection::Down => GridCell::new(step(rows, cell.row, true), cell.col),
        CellDirection::Left => GridCell::new(cell.row, step(cols, cell.col, false)),
        CellDirection::Right => GridCell::new(cell.row, step(cols, cell.col, true)),
    }
}

fn span_last(span: openapp_model::Span) -> CellAddr {
    CellAddr::new(
        span.anchor.row + (span.rows - 1),
        span.anchor.col + (span.cols - 1),
    )
}
fn resolve_merged(model: &SparseGridModel<CellContent>, cell: GridCell) -> GridCell {
    model
        .span_at(CellAddr::new(cell.row, cell.col))
        .map_or(cell, |s| {
            grid_cell(s.anchor.row as usize, s.anchor.col as usize)
        })
}
fn navigate_merged(
    model: &SparseGridModel<CellContent>,
    rows: &AxisMetrics,
    cols: &AxisMetrics,
    cell: GridCell,
    direction: CellDirection,
) -> GridCell {
    let mut edge = resolve_merged(model, cell);
    if let Some(span) = model.span_at(CellAddr::new(edge.row, edge.col)) {
        let last = span_last(span);
        let Some(row) = rows
            .next_visible(edge.row as usize)
            .filter(|row| *row <= last.row as usize)
        else {
            return edge;
        };
        let Some(col) = cols
            .next_visible(edge.col as usize)
            .filter(|col| *col <= last.col as usize)
        else {
            return edge;
        };
        match direction {
            CellDirection::Right => {
                edge.row = grid_line(row);
                edge.col = last.col;
            }
            CellDirection::Down => {
                edge.row = last.row;
                edge.col = grid_line(col);
            }
            CellDirection::Left => edge.row = grid_line(row),
            CellDirection::Up => edge.col = grid_line(col),
        }
    }
    let target = navigate_visible(rows, cols, edge, direction);
    // At an axis boundary, a merged region remains the current logical cell.
    resolve_merged(model, target)
}

/// Default row-axis track count — the sheet spans a large addressable space by
/// default (the model's own `u32` space is sparse; the axis supplies the finite
/// scrollable extent). Overridable via [`SheetView::row_axis`].
const DEFAULT_ROW_COUNT: usize = 1_000_000;
/// Default column-axis track count. Overridable via [`SheetView::col_axis`].
const DEFAULT_COL_COUNT: usize = 1_000_000;

/// The pre-layout row pitch: the stock Small row at the regular
/// density, until a cascade-carrying pass resolves the cascade's.
fn seed_row_pitch() -> f32 {
    openapp_style::defaults::row_pitch(
        openapp_style::TypeScale::baseline().small,
        &openapp_style::Density::regular(),
    )
}
/// Default uniform column width in logical pixels.
const DEFAULT_COL_WIDTH: f32 = 80.0;
/// Preferred unsized viewport, in LIVE tracks, independent of content extent.
const PREFERRED_VIEWPORT_COLUMNS: usize = 6;
const PREFERRED_VIEWPORT_ROWS: usize = 10;
// Card `padding-defaults`: the inset of a cell's text from its rect edges
// (retired `CELL_TEXT_PADDING`, 4) is `defaults::sheet_cell_padding`.
/// The STOCK height of the column-header strip along the top of the sheet, in
/// logical pixels — at the stock header type ([`HeaderBands`]). A pointer with
/// widget-local `y < col_height` is over the column-header band (where the
/// divider hot-zones live).
const COL_HEADER_HEIGHT: f32 = 22.0;
/// The STOCK width of the row-header strip along the left of the sheet, in
/// logical pixels — at the stock header type ([`HeaderBands`]). A pointer with
/// widget-local `x < row_width` (below the column header) is over the
/// row-header band (a click there whole-row-selects).
const ROW_HEADER_WIDTH: f32 = 44.0;

/// **The header BANDS follow the resolved header type** (rule 1: a
/// typed part is an input of the size of what it styles; the header part's
/// type size sizes the header bands). The column-header height is the header
/// type plus the stock band's padding (`22 − 11` at the stock Caption step);
/// the row-header width scales with the type (`44 × type / 11`), so the row
/// numbers keep their stock proportion. At the stock type both are
/// byte-identically the historic `22` / `44`. NOT a band: the cell rows and
/// columns — a grid track is data the model owns ([`AxisMetrics`]), so a cell
/// part's type size does not size it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct HeaderBands {
    col_height: f32,
    row_width: f32,
}

impl HeaderBands {
    /// The bands for a resolved header type size.
    fn for_type(header_type: f32) -> Self {
        let stock = openapp_style::TypeScale::baseline().caption;
        Self {
            col_height: header_type + (COL_HEADER_HEIGHT - stock),
            row_width: ROW_HEADER_WIDTH * header_type / stock,
        }
    }
}

type HeaderMeasureCache = Rc<RefCell<Option<HeaderMeasurement>>>;
struct HeaderMeasurement {
    shaping: openapp_text::TextStyle,
    labels: Vec<String>,
    digits: usize,
    padding: openapp_geo::Insets,
    extra: (Option<u32>, openapp_style::TextTransform),
    bands: HeaderBands,
}
/// Measure the complete row-number domain with the same face and localized
/// digits as paint. A shared per-view cache avoids reshaping during hit testing.
fn measured_header_bands(
    style: &openapp_style::ComputedStyle,
    part: &openapp_widget::InkSurfaceStyle,
    rows: usize,
    locale: &Option<crate::Locale>,
    cache: &HeaderMeasureCache,
) -> HeaderBands {
    let font = crate::typography::part_font_size(style, style.type_scale.caption, |inherited| {
        part.resolve_font_size(inherited, &style.type_scale)
    });
    let mut bands = HeaderBands::for_type(font);
    let digits = rows.max(1).to_string().len();
    let locale = crate::numeric_domain::format_locale(locale);
    let labels: Vec<_> = (0..10)
        .map(|digit| {
            openapp_i18n::format::value(
                &openapp_i18n::format::Value::integer(digit, false),
                &locale,
            )
        })
        .collect();
    let padding = part.resolve_padding(openapp_geo::Insets::ZERO, &style.spacing);
    let shaping = crate::typography::text_style(style, font, crate::typography::MEASURE_INK);
    let extra = (
        openapp_style::defaults::line_height(style, openapp_style::defaults::LineBoxRole::Text)
            .map(f32::to_bits),
        style.text_transform,
    );
    if let Some(previous) = cache.borrow().as_ref()
        && previous.shaping == shaping
        && previous.labels == labels
        && previous.digits == digits
        && previous.padding == padding
        && previous.extra == extra
    {
        return previous.bands;
    }
    let widest = labels
        .iter()
        .map(|label| crate::typography::label_size(style, &label.repeat(digits), font).width)
        .fold(0.0, f32::max);
    bands.row_width = bands
        .row_width
        .max((widest + padding.left + padding.right + 12.0).ceil());
    *cache.borrow_mut() = Some(HeaderMeasurement {
        shaping,
        labels,
        digits,
        padding,
        extra,
        bands,
    });
    bands
}

/// **The sheet's natural height**: its preferred viewport's, one
/// band taller while its columns overflow — the band its declared horizontal
/// bar reserves, as committed ([`ScrollController::horizontal_bar_band`]) —
/// so its last row never lies under the strip. Explicit sizing wins through
/// the engine's overlay.
fn natural_height(preferred: Size, scroll: &ScrollController) -> f32 {
    preferred.height + scroll.horizontal_bar_band()
}

fn sheet_content_rect<S>(bounds: SpaceRect<S>, bands: HeaderBands) -> SpaceRect<S> {
    openapp_geo::ContentInsets::new(openapp_geo::Insets {
        left: bands.row_width,
        top: bands.col_height,
        ..openapp_geo::Insets::ZERO
    })
    .content_rect(bounds)
}

/// A sheet axis as one axis of the cells' grid geometry.
struct SheetAxis(Rc<RefCell<AxisMetrics>>);

impl openapp_widget::GridAxis for SheetAxis {
    fn count(&self) -> usize {
        self.0.borrow().count()
    }
    fn offset_of(&self, index: usize) -> f32 {
        self.0.borrow().offset_of(index)
    }
    fn extent_of(&self, index: usize) -> f32 {
        self.0.borrow().extent_of(index)
    }
    fn index_at(&self, px: f32) -> usize {
        self.0.borrow().index_at(px)
    }
}

/// The model's merges as the grid geometry's spans.
fn sheet_spans(model: &Rc<SparseGridModel<CellContent>>) -> openapp_widget::GridSpans {
    let model = Rc::clone(model);
    Rc::new(move |row, col| {
        model
            .span_at(CellAddr::new(row as u32, col as u32))
            .map(|span| {
                openapp_widget::GridSpan::new(
                    span.anchor.row as usize,
                    span.anchor.col as usize,
                    span.rows as usize,
                    span.cols as usize,
                )
            })
    })
}

/// **The sheet's cells as ONE two-axis geometry** over
/// `frame`: the header bands, the scroll offset of the unpinned tracks, the
/// frozen prefixes and the axes. Its inverse is the one cell inverse (the
/// press, the drag, the autoscroll and the runtime's item pointer) and its
/// forward map the one cell rect (paint, the editor anchor, the fill grip).
struct SheetGrid<'a> {
    bands: HeaderBands,
    offset: SpacePoint<Content>,
    frozen: Frozen,
    rows: &'a Rc<RefCell<AxisMetrics>>,
    cols: &'a Rc<RefCell<AxisMetrics>>,
    spans: Option<openapp_widget::GridSpans>,
}

impl SheetGrid<'_> {
    /// The geometry over the committed `frame`, columns mirrored when `rtl`.
    fn over(&self, frame: Rect, rtl: bool) -> openapp_widget::GridGeometry {
        openapp_widget::GridGeometry::new(
            frame,
            Rc::new(SheetAxis(Rc::clone(self.rows))),
            Rc::new(SheetAxis(Rc::clone(self.cols))),
        )
        .with_leading(self.bands.row_width)
        .with_top(self.bands.col_height)
        .with_offset(self.offset)
        .with_frozen_rows(self.frozen.rows)
        .with_frozen_cols(self.frozen.cols)
        .with_spans(self.spans.clone())
        .with_rtl(rtl)
    }

    /// The geometry over a logical, origin-zero frame of `size` (the
    /// controller's pointer frame).
    fn local(&self, size: Size) -> openapp_widget::GridGeometry {
        self.over(Rect::new(0.0, 0.0, size.width, size.height), false)
    }
}

/// A logical `(x, y, w, h)` from the grid geometry placed at `origin`.
fn place_at<S>(origin: SpacePoint<S>, (x, y, w, h): (f32, f32, f32, f32)) -> SpaceRect<S> {
    SpaceRect::new(origin.x + x, origin.y + y, w, h)
}

// Selection of any covered member selects the single merged cell. This
// remains rectangle algebra: even a million-row span is not enumerated.
fn cell_selected_in(
    model: &SparseGridModel<CellContent>,
    sel: &Selection2D,
    cell: GridCell,
) -> bool {
    let Some(span) = model.span_at(CellAddr::new(cell.row, cell.col)) else {
        return sel.contains(cell);
    };
    let r0 = span.anchor.row as usize;
    let c0 = span.anchor.col as usize;
    let r1 = r0 + span.rows as usize - 1;
    let c1 = c0 + span.cols as usize - 1;
    // An open far edge (w7-11) reaches every later line.
    sel.rects().iter().any(|rect| {
        rect.r0 as usize <= r1
            && rect.r1.is_none_or(|e| e as usize >= r0)
            && rect.c0 as usize <= c1
            && rect.c1.is_none_or(|e| e as usize >= c0)
    })
}

/// A widget cell's key: its address (a
/// merge's anchor) and its data-owned content identity. A cell whose content
/// changes (a new [`ContentId`](openapp_model::ContentId), or no longer a
/// widget) is a new key: only that cell re-mints; a survivor keeps its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct WidgetCellKey {
    addr: CellAddr,
    content: openapp_model::ContentId,
}
// A quadrant's band gate is a `derived` over these keys.
openapp_geo::reflexive_eq!(WidgetCellKey);

/// The app's widget-cell builder ([`SheetView::widget_cells`]).
type WidgetCellBuilder = Rc<
    dyn Fn(
        CellAddr,
        openapp_model::ContentId,
        ReadSignal<openapp_widget::ItemState>,
    ) -> Box<dyn Widget>,
>;

/// One of the four frozen quadrants a
/// sheet's widget cells mount in: the pinned corner, the pinned rows (their
/// columns scroll), the pinned columns (their rows scroll) and the body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quadrant {
    Corner,
    FrozenRow,
    FrozenCol,
    Body,
}

impl Quadrant {
    const ALL: [Quadrant; 4] = [
        Quadrant::Corner,
        Quadrant::FrozenRow,
        Quadrant::FrozenCol,
        Quadrant::Body,
    ];

    /// Whether this quadrant's columns / rows scroll.
    fn scrolls(self) -> (bool, bool) {
        match self {
            Quadrant::Corner => (false, false),
            Quadrant::FrozenRow => (true, false),
            Quadrant::FrozenCol => (false, true),
            Quadrant::Body => (true, true),
        }
    }

    /// This quadrant's window in a frozen layout.
    fn grid(self, layout: &FrozenLayout) -> &VisibleGrid {
        match self {
            Quadrant::Corner => &layout.corner,
            Quadrant::FrozenRow => &layout.frozen_row,
            Quadrant::FrozenCol => &layout.frozen_col,
            Quadrant::Body => &layout.body,
        }
    }

    /// This quadrant's first row and column.
    fn origin(self, frozen: Frozen) -> (usize, usize) {
        let (xs, ys) = self.scrolls();
        (
            if ys { frozen.rows } else { 0 },
            if xs { frozen.cols } else { 0 },
        )
    }

    /// The rows and columns this quadrant holds, of `rows × cols` tracks.
    fn tracks(self, frozen: Frozen, rows: usize, cols: usize) -> (Range<usize>, Range<usize>) {
        let (xs, ys) = self.scrolls();
        let (fr, fc) = (frozen.rows.min(rows), frozen.cols.min(cols));
        (
            if ys { fr..rows } else { 0..fr },
            if xs { fc..cols } else { 0..fc },
        )
    }

    /// Whether cell `(row, col)` lies in this quadrant.
    fn holds(self, frozen: Frozen, row: usize, col: usize) -> bool {
        let (xs, ys) = self.scrolls();
        (row >= frozen.rows) == ys && (col >= frozen.cols) == xs
    }

    /// This quadrant's logical rect in a body of `size` whose pinned prefix
    /// is `pinned` (`(width, height)`), from the body's leading top corner.
    fn band(self, size: Size, pinned: (f32, f32)) -> (f32, f32, f32, f32) {
        let (pw, ph) = (
            pinned.0.clamp(0.0, size.width.max(0.0)),
            pinned.1.clamp(0.0, size.height.max(0.0)),
        );
        let (rw, rh) = ((size.width - pw).max(0.0), (size.height - ph).max(0.0));
        match self {
            Quadrant::Corner => (0.0, 0.0, pw, ph),
            Quadrant::FrozenRow => (pw, 0.0, rw, ph),
            Quadrant::FrozenCol => (0.0, ph, pw, rh),
            Quadrant::Body => (pw, ph, rw, rh),
        }
    }
}

/// The widget cell at `(row, col)` as this quadrant's key: its merge's
/// anchor, if the anchor lies in `quadrant` and holds a widget.
fn widget_cell_key(
    model: &SparseGridModel<CellContent>,
    quadrant: Quadrant,
    frozen: Frozen,
    row: usize,
    col: usize,
) -> Option<WidgetCellKey> {
    let addr = CellAddr::new(row as u32, col as u32);
    let anchor = model.span_at(addr).map_or(addr, |span| span.anchor);
    if !quadrant.holds(frozen, anchor.row as usize, anchor.col as usize) {
        return None;
    }
    match model.cell(anchor)? {
        CellContent::Widget(content) => Some(WidgetCellKey {
            addr: anchor,
            content,
        }),
        _ => None,
    }
}

/// A quadrant's BAND GATE: the widget cells
/// it mounts — its visible window widened by [`openapp_widget::ItemRows::OVERSCAN`]
/// on each axis (clamped to its tracks), filtered to widget cells, merges at
/// their anchor — plus the editing cell when it is one of its widget cells
/// (kept mounted while scrolled out). A derived value: the quadrant's
/// placement re-runs only when the band moves, never for a scroll inside a
/// track.
fn quadrant_band(
    quadrant: Quadrant,
    model: Rc<SparseGridModel<CellContent>>,
    rows: Rc<RefCell<AxisMetrics>>,
    cols: Rc<RefCell<AxisMetrics>>,
    frozen: Frozen,
    scroll: ScrollController,
    editing: ReadSignal<Option<CellAddr>>,
) -> ReadSignal<Vec<WidgetCellKey>> {
    derived(move || {
        let offset = scroll.offset_signal().get();
        let viewport = scroll.viewport_size_signal().get();
        let (rows, cols) = (rows.borrow(), cols.borrow());
        let layout = GridWindow::compute_with_frozen(
            &rows,
            &cols,
            SpaceRect::<Local>::new(0.0, 0.0, viewport.width, viewport.height),
            openapp_geo::space::Point::new(offset.x.max(0.0), offset.y.max(0.0)),
            frozen,
        );
        let window = quadrant.grid(&layout);
        let (row_tracks, col_tracks) = quadrant.tracks(frozen, rows.count(), cols.count());
        let widen = |window: &Range<usize>, tracks: &Range<usize>| -> Range<usize> {
            if window.is_empty() {
                return 0..0;
            }
            let over = openapp_widget::ItemRows::<WidgetCellKey>::OVERSCAN;
            window.start.saturating_sub(over).max(tracks.start)
                ..window.end.saturating_add(over).min(tracks.end)
        };
        let (band_rows, band_cols) = (
            widen(&window.rows, &row_tracks),
            widen(&window.cols, &col_tracks),
        );
        drop((rows, cols));
        let mut seen = std::collections::HashSet::new();
        let mut keys = Vec::new();
        for row in band_rows {
            for col in band_cols.clone() {
                if let Some(key) = widget_cell_key(&model, quadrant, frozen, row, col) {
                    if seen.insert(key) {
                        keys.push(key);
                    }
                }
            }
        }
        if let Some(addr) = editing.get() {
            if let Some(key) = widget_cell_key(
                &model,
                quadrant,
                frozen,
                addr.row as usize,
                addr.col as usize,
            ) {
                if seen.insert(key) {
                    keys.push(key);
                }
            }
        }
        keys
    })
}

/// **One frozen quadrant of a sheet's
/// widget cells**: a structural node placed on its quadrant's band that
/// clips its cells to that band and translates them by the scroll on its
/// scrolled axes (mirrored under RTL), so a scroll inside a track moves
/// them with no relayout. Its widget cells are mounted children through
/// ONE `ItemRows<WidgetCellKey>` band, placed in the quadrant's unscrolled
/// frame through the one grid geometry's cell rects. It takes no hit of
/// its own (a gap falls through to the sheet) and publishes no AX node
/// (its cells publish under their grid cells).
struct SheetQuadrant {
    sizing: openapp_widget::LayoutStyle,
    which: Quadrant,
    rows: openapp_widget::ItemRows<WidgetCellKey>,
    band: ReadSignal<Vec<WidgetCellKey>>,
    translation: ReadSignal<(f32, f32)>,
    axes: (Rc<RefCell<AxisMetrics>>, Rc<RefCell<AxisMetrics>>),
    frozen: Frozen,
    spans: openapp_widget::GridSpans,
    state: openapp_widget::RowState<WidgetCellKey>,
    template: openapp_widget::RowTemplate<WidgetCellKey>,
}

impl SheetQuadrant {
    /// Cell `key`'s visual rect in this quadrant's unscrolled frame of
    /// `width` (mirrored under `rtl`).
    fn cell_rect(
        &self,
        key: &WidgetCellKey,
        width: f32,
        rtl: bool,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Visual> {
        let grid = SheetGrid {
            bands: HeaderBands {
                row_width: 0.0,
                col_height: 0.0,
            },
            offset: SpacePoint::<Content>::new(0.0, 0.0),
            frozen: self.frozen,
            rows: &self.axes.0,
            cols: &self.axes.1,
            spans: Some(Rc::clone(&self.spans)),
        }
        .local(Size::default());
        let (origin_row, origin_col) = self.which.origin(self.frozen);
        let (ox, oy) = (
            self.axes.1.borrow().offset_of(origin_col),
            self.axes.0.borrow().offset_of(origin_row),
        );
        let (x, y, w, h) = grid.logical_cell_rect(key.addr.row as usize, key.addr.col as usize);
        let x = x - ox;
        let x = if rtl { width - x - w } else { x };
        openapp_geo::space::Rect::new(x, y - oy, w, h)
    }
}

impl openapp_widget::Sizable for SheetQuadrant {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Renderable for SheetQuadrant {
    fn paint(&self, _ctx: &mut PaintCtx<'_>, _bounds: Rect) {}
}

impl Widget for SheetQuadrant {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn type_name(&self) -> &'static str {
        "SheetQuadrant"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.rows.bind(mount);
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new()
            .hit_self(false)
            .clip(openapp_widget::MappingValue::computed(|bounds| {
                Some(openapp_widget::ChildClip::square(bounds))
            }))
            .transform(
                openapp_widget::MappingValue::from(self.translation.clone()).with_direction(
                    |(x, y), direction| {
                        openapp_geo::Affine::translate(if direction.is_rtl() { x } else { -x }, -y)
                    },
                ),
            )
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.rows.children(out);
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.rows.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    /// The quadrant's box is its sheet's placement; its cells never size it.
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
        // Content 0: a key carries its content, so a changed cell is a new key.
        self.rows
            .want(self.band.get(), Some(0), &self.state, &self.template);
        let rtl = direction.is_rtl();
        Some(
            openapp_widget::StructuralPlacement::new(
                self.rows
                    .placements(|key| Some(self.cell_rect(key, own_solved_size.width, rtl))),
            )
            .with_own_size(None),
        )
    }
}
/// Half-width of a column divider's hit hot-zone, in logical pixels — a press
/// within this many px either side of a column's trailing edge (in the column
/// header) grabs that column's resize divider (the `TableView`
/// `COLUMN_HANDLE_HIT_HALF_WIDTH` discipline, table_view.rs).
const DIVIDER_HIT_HALF_WIDTH: f32 = 4.0;
/// Thickness of a gridline hairline, in logical pixels — the 1px cell-boundary
/// rule that makes the sheet read as a grid of boxes.
const GRIDLINE_THICKNESS: f32 = 1.0;

/// The gridline part resolved once per frame: every hairline the
/// sheet draws is built here, so its ink, thickness and inset agree.
struct GridRule {
    paint: Paint,
    thickness: f32,
    inset: f32,
}

impl GridRule {
    /// A vertical rule whose TRAILING edge is `edge_x`, spanning `y..y + h`
    /// less the inset at both ends.
    fn vertical(&self, edge_x: f32, y: f32, h: f32) -> Rect {
        Rect::new(
            edge_x - self.thickness,
            y + self.inset,
            self.thickness,
            (h - 2.0 * self.inset).max(0.0),
        )
    }

    /// A horizontal rule whose BOTTOM edge is `edge_y`, spanning `x..x + w`
    /// less the inset at both ends.
    fn horizontal(&self, x: f32, edge_y: f32, w: f32) -> Rect {
        Rect::new(
            x + self.inset,
            edge_y - self.thickness,
            (w - 2.0 * self.inset).max(0.0),
            self.thickness,
        )
    }
}

/// A cell-like box (a sheet cell, a header cell) resolved from its
/// ink-surface part once per frame.
struct CellBox {
    fill: Paint,
    radius: f32,
    border: openapp_style::ResolvedBorder,
    shadow: openapp_paint::Shadow,
    ink: openapp_paint::Color,
    padding: openapp_geo::Insets,
}

impl CellBox {
    fn resolve(
        part: &openapp_widget::InkSurfaceStyle,
        fill: impl Into<openapp_style::Background>,
        ink: openapp_paint::Color,
        padding: openapp_geo::Insets,
        ctx: &PaintCtx<'_>,
    ) -> Self {
        let theme = ctx.app_theme();
        Self {
            fill: part.resolve_background(fill, theme),
            radius: part.resolve_corner_radius(0.0, &ctx.theme.radius),
            border: part
                .resolve_border(openapp_style::Border::NONE)
                .resolve(theme),
            shadow: part.resolve_shadow(openapp_style::ShadowStyle::NONE, theme),
            ink: part.resolve_color(ink, theme),
            padding: part.resolve_padding(padding, &ctx.theme.spacing),
        }
    }

    /// The one colour a plain box fills its rectangle with. `None` for a box
    /// with a radius, a border, a shadow or a paint that is not one colour.
    fn flat_fill(&self) -> Option<openapp_paint::Color> {
        let plain = self.radius <= 0.0 && !self.border.is_visible() && self.shadow.color.a() == 0;
        self.fill.solid_color().filter(|_| plain)
    }

    /// Paint the box over `rect` (already visual). A plain box (square, no
    /// border, no shadow — every stock cell) is exactly ONE `fill_rect`, the
    /// virtualization observable; a clear plain box paints nothing.
    fn paint(&self, ctx: &mut PaintCtx<'_>, rect: Rect) {
        let plain = self.radius <= 0.0 && !self.border.is_visible() && self.shadow.color.a() == 0;
        if plain {
            let clear = matches!(&self.fill, Paint::Solid(c) if c.a() == 0);
            if !clear {
                ctx.painter.fill_rect(rect, &self.fill);
            }
        } else {
            openapp_widget::paint_resolved_surface(
                ctx,
                rect,
                self.radius,
                &openapp_widget::ResolvedSurface::new(
                    self.fill.clone(),
                    openapp_widget::ResolvedSurface::NO_WASH,
                    self.border.clone(),
                    self.shadow,
                ),
            );
        }
    }
}

/// The active-cell outline stroke thickness (the Excel heavy-border
/// affordance) — pinned by `behav_gr6_sheet_keyboard_cursor.rs`.
const ACTIVE_OUTLINE_THICKNESS: f32 = 2.0;

/// Side length of the fill-handle GRIP square (the Excel drag-fill grip), in
/// logical pixels — a small theme-primary square centered on the bottom-right
/// corner of the active selection's bounding rect (F2, [`with_fill_handle`]).
const FILL_GRIP_SIZE: f32 = 6.0;

/// Half-extent of the fill-grip HIT hot-zone around the grip's corner point, in
/// logical pixels — a press within this many px (either axis) of the selection's
/// bottom-right corner grabs the grip (the [`DIVIDER_HIT_HALF_WIDTH`] discipline,
/// slightly wider than the grip itself so the ~6px square is comfortably
/// grabbable). F2.
const FILL_GRIP_HIT_HALF: f32 = 5.0;

/// Thickness of the fill-drag PREVIEW outline stroke, in logical pixels — the
/// four theme-primary strips ruled over the swept target range live during a
/// fill drag (F2).
const FILL_PREVIEW_THICKNESS: f32 = 2.0;

// ── F1/F2 EDGE AUTO-SCROLL driver constants (the Excel "drag past the edge
//    keeps scrolling" behavior; see [`AutoScrollCtx`] + [`SheetView::cell_clamped`]).
//    A latched drag whose pointer sits beyond the widget's painted bounds arms a
//    REPEATING interval that steps the shared offset toward the pointer each tick
//    at a rate PROPORTIONAL to the overshoot distance — so the sheet keeps
//    scrolling even while the mouse is held perfectly still (no further
//    `MouseMove` events arrive). ──────────────────────────────────────────────

use crate::edge_scroll::{autoscroll_axis_step, autoscroll_overshoot, AUTOSCROLL_PERIOD};

/// In-flight column-header divider drag: which column is being resized plus the
/// baseline captured at `MouseDown`, so a `MouseMove` computes the new width as
/// `start_width + (pos.x - start_mouse_x)` (the `TableView` `ColumnDragState`
/// shape, table_view.rs).
#[derive(Clone, Copy, Debug)]
struct ColHeaderDrag {
    /// The column whose trailing divider was grabbed.
    col: u32,
    /// Window-local x at `MouseDown` — the delta baseline.
    start_mouse_x: f32,
    /// The column's [`SparseGridModel::col_width`] at `MouseDown`.
    start_width: f32,
}

/// In-flight row-header divider drag (V02-D) — the row-axis MIRROR of
/// [`ColHeaderDrag`]: which row is being resized plus the baseline captured at
/// `MouseDown`, so a `MouseMove` computes the new height as
/// `start_height + (pos.y - start_mouse_y)`.
#[derive(Clone, Copy, Debug)]
struct RowHeaderDrag {
    /// The row whose trailing (bottom) divider was grabbed.
    row: u32,
    /// Window-local y at `MouseDown` — the delta baseline.
    start_mouse_y: f32,
    /// The row's [`SparseGridModel::row_height`] at `MouseDown`.
    start_height: f32,
}

/// In-flight fill-handle drag (F2) — the Excel drag-fill gesture state. A
/// `MouseDown` in the grip hot-zone latches this with `source` = the selection's
/// bounding rect at latch time; each `MouseMove` recomputes `target` as a
/// SINGLE-AXIS extension of the source along the dominant drag axis; `MouseUp`
/// replicates the source into `target` and releases.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FillDrag {
    /// The source range — the selection's [`Selection2D::bounding`] rect captured
    /// at the grip `MouseDown` (a whole-axis selection never shows a grip). The
    /// fill replicates THIS block.
    source: FillRange,
    /// The current target range — the source extended along the dominant drag
    /// axis to include the pointer cell (Excel single-axis fill: either the row
    /// band OR the column band grows, never both). Equal to `source` before the
    /// pointer leaves the source (no fill yet). Painted as the live preview
    /// outline and replicated into on `MouseUp`.
    target: FillRange,
}

/// A FINITE inclusive range of body cells `(r0, c0)..=(r1, c1)` in engine
/// (`usize`) lines — the F2 fill's source / target. Built only from a BOUNDED
/// [`CellRect`] ([`Self::of`]; a selection with an open edge shows no fill
/// grip), so its corners are always finite.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FillRange {
    r0: usize,
    c0: usize,
    r1: usize,
    c1: usize,
}

impl FillRange {
    /// The range of a bounded `rect`; `None` when an edge is open.
    fn of(rect: CellRect) -> Option<Self> {
        Some(FillRange {
            r0: rect.r0 as usize,
            c0: rect.c0 as usize,
            r1: rect.r1? as usize,
            c1: rect.c1? as usize,
        })
    }
}

/// The per-column typed-value render closure: format a [`CellValue`] to the
/// string painted in the cell (the pillar-1 typed-value fast path).
type CellFormatter = Box<dyn Fn(&CellValue) -> String>;

/// The fill-content transform (F2, builder-config, formatter-style — NOT an
/// event callback): map a `(source, target)` cell-address pair to the raw string
/// committed at `target` during a drag-fill, or `None` to fall back to the
/// default (copy the source cell's [`CellContent`] verbatim). Set via
/// [`SheetView::fill_content`]. Only [`CellAddr`] / [`String`] cross this seam —
/// the app owns the fill SEMANTICS (relative-reference adjustment, series, …),
/// the widget owns the grip / gesture / target-range / commit (pillar-2 split).
type FillContent = Rc<dyn Fn(CellAddr, CellAddr) -> Option<String>>;

/// The live cell eligibility predicate installed by [`SheetView::cell_enabled`].
type CellEnabled = Rc<dyn Fn(&CellRef<'_>) -> bool>;

/// **One cell of a [`SheetView`]** — the ONE argument of
/// [`SheetView::cell_enabled`], as `&Item` is on the row collections and
/// [`crate::TableRow`] on TableView. It borrows the model for the call.
pub struct CellRef<'a> {
    addr: CellAddr,
    model: &'a SparseGridModel<CellContent>,
}

impl<'a> CellRef<'a> {
    /// The cell's address.
    pub fn addr(&self) -> CellAddr {
        self.addr
    }

    /// The cell's content, if it has any.
    pub fn content(&self) -> Option<CellContent> {
        self.model.cell(self.addr)
    }
}

type CellTextMeasure = dyn Fn(CellAddr, &str, bool) -> (Size, bool);

/// A shared handle to a sheet's single native in-cell editor. Document commands
/// can commit pending text before saving or switching workbooks without moving
/// the selection. All writes use the same grid edit controller as Enter/Tab.
#[derive(Clone)]
pub struct SheetEditSession {
    focus_target: openapp_widget::MountBound<openapp_widget::WidgetId>,
    controller: Rc<GridEditController>,
    model: Rc<dyn CellWriter>,
    buffer: Signal<String>,
    source: EditSource,
    field: EditorField,
    field_version: Signal<u64>,
    measure_text: Rc<CellTextMeasure>,
}
impl SheetEditSession {
    /// Return a policy that restores keyboard navigation to this mounted sheet.
    /// An unmounted session preserves current focus instead of naming a stale node.
    pub fn keyboard_focus(&self) -> openapp_widget::SubmitFocus {
        self.focus_target.peek().map_or(
            openapp_widget::SubmitFocus::Keep,
            openapp_widget::SubmitFocus::To,
        )
    }
    /// Measure cell content with the last painted cascade, current column width
    /// and the same per-cell typography/wrapping used for native painting.
    /// The returned size includes the cell's padding, in logical window pixels.
    pub fn measure_cell_text(&self, addr: CellAddr, text: &str) -> Size {
        (self.measure_text)(addr, text, true).0
    }
    /// Measure the natural width of each hard line with per-cell typography,
    /// ignoring soft wrap so a column-fitting command can reveal its contents.
    pub fn measure_unwrapped_cell_text(&self, addr: CellAddr, text: &str) -> Size {
        (self.measure_text)(addr, text, false).0
    }
    /// Complete painted-layout measurement, or None if the renderer's line cap
    /// omits content. Use this when a fitting command must reveal the full source.
    pub fn measure_complete_cell_text(&self, addr: CellAddr, text: &str) -> Option<Size> {
        let (size, truncated) = (self.measure_text)(addr, text, true);
        (!truncated).then_some(size)
    }
    /// Natural hard-line measurement with the same complete-content guarantee.
    pub fn measure_complete_unwrapped_cell_text(&self, addr: CellAddr, text: &str) -> Option<Size> {
        let (size, truncated) = (self.measure_text)(addr, text, false);
        (!truncated).then_some(size)
    }
    /// Whether an in-cell edit is pending.
    pub fn is_editing(&self) -> bool {
        self.controller.editing_cell().peek().is_some()
    }
    /// A non-subscribing snapshot of pending text, for document validation.
    pub fn text(&self) -> String {
        self.buffer.peek()
    }
    /// Observe the canonical pending cell; None means the editor is closed.
    pub fn editing_cell_signal(&self) -> openapp_signals::ReadSignal<Option<CellAddr>> {
        self.controller.editing_cell()
    }
    /// Observe pending text without constructing a second editor buffer.
    pub fn text_signal(&self) -> openapp_signals::ReadSignal<String> {
        self.buffer.read_only()
    }
    /// Observe replacement of the mounted native editor's text handle.
    pub fn field_version_signal(&self) -> openapp_signals::ReadSignal<u64> {
        self.field_version.read_only()
    }
    /// Obtain the live field for caret-aware completion/refactoring. None while
    /// closed or before the runtime has mounted its TextField. The handle uses
    /// the same model/history/caret as typing, Enter and Tab.
    pub fn text_field(
        &self,
    ) -> Option<crate::TextFieldHandle<openapp_text::EditHistory<openapp_text::GapBuffer>>> {
        match self.text_editor()? {
            crate::PlainTextEditorHandle::Field(handle) => Some(handle),
            crate::PlainTextEditorHandle::Area(_) => None,
        }
    }
    /// Obtain the canonical field or multiline area's source/caret/history handle.
    pub fn text_editor(
        &self,
    ) -> Option<crate::PlainTextEditorHandle<openapp_text::EditHistory<openapp_text::GapBuffer>>>
    {
        self.is_editing()
            .then(|| self.field.borrow().clone())
            .flatten()
    }
    /// Commit and end the pending edit, retaining the current selection. Text
    /// that still equals the cell's own source ends the edit without a write.
    /// Returns false when there was no pending edit.
    pub fn commit(&self) -> bool {
        if !self.is_editing() {
            return false;
        }
        commit_buffer(
            &self.controller,
            &*self.model,
            &self.buffer,
            &self.source,
            CellDirection::Down,
        );
        true
    }
    /// Discard the pending edit without writing to the model.
    pub fn cancel(&self) {
        self.controller.cancel_edit();
    }
}

/// Horizontal placement of a cell value within its content band.
/// Automatic placement distinguishes numeric values from text; explicit start
/// and end edges follow reading direction without changing source or track size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetCellAlignment {
    /// Right-align numeric model values and left-align other values.
    #[default]
    Automatic,
    /// Align to the logical start edge.
    Start,
    /// Center within the cell.
    Center,
    /// Align to the logical end edge.
    End,
}

/// A horizontal data bar drawn within the cell, underneath selection and text.
/// The application supplies normalized extents, optional zero-axis position and
/// theme inks. The renderer clips the projection to the cell content box.
#[derive(Clone)]
#[non_exhaustive]
pub struct SheetCellBar {
    /// Leading extent as a fraction of cell width; finite values are clamped to 0–1.
    pub start: f32,
    /// Trailing extent as a fraction of cell width; finite values are clamped to 0–1.
    pub end: f32,
    /// Optional zero axis as a fraction of cell width.
    pub axis: Option<f32>,
    /// Bar fill, resolved against the application theme.
    pub color: openapp_style::ThemeColor,
    /// Zero-axis ink, resolved against the application theme.
    pub axis_color: openapp_style::ThemeColor,
}

/// Vertical placement of a cell's shaped content, independent of row height.
/// Top, middle and bottom select the paragraph's position inside the existing
/// padded content band; the grid remains the owner of row and editor geometry.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum SheetCellVerticalAlignment {
    /// Place content against the top padding.
    Top,
    /// Centre content vertically (the legacy default).
    #[default]
    Middle,
    /// Place content against the bottom padding.
    Bottom,
}

/// Content presentation for one visible sheet cell. Track sizing and editor
/// geometry remain owned by the grid axes. Text clips to its cell unless the
/// sheet opts into horizontal overflow.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct SheetCellPresentation {
    /// Background over the sheet's base cell surface, under the selection wash.
    pub background: Option<openapp_style::ThemeColor>,
    /// Text color; absent uses the sheet's inherited ink.
    pub color: Option<openapp_style::ThemeColor>,
    /// Font weight; absent uses inherited text weight.
    pub font_weight: Option<openapp_style::FontWeight>,
    /// Upright or italic; absent uses inherited text style.
    pub font_style: Option<openapp_style::FontStyle>,
    /// Underline across the shaped line or accounting content width.
    pub underline: openapp_paint::ParagraphUnderline,
    /// A single, independently positioned strikethrough stroke.
    pub strikethrough: bool,
    /// Logical pixels before the reading scale; invalid values use inherited size.
    pub font_size: Option<f32>,
    /// Explicit primary font family; None retains the inherited cell face.
    pub font_family: Option<std::sync::Arc<str>>,
    /// Soft-wrap text within its content width. Numeric overflow remains explicit.
    pub wrap: bool,
    /// Override the sheet's opt-in horizontal text overflow for this value.
    /// Numeric and wrapped values always retain their own cell bounds.
    pub text_overflow: Option<bool>,
    /// Override whether this cell blocks neighboring text. Absent uses stored
    /// content; hosts can distinguish styled blanks from empty formula results.
    pub overflow_occupied: Option<bool>,
    /// Placement of the shaped lines inside the row.
    pub vertical_alignment: SheetCellVerticalAlignment,
    /// Physical edges; shared edges resolve to one stroke, wider edges winning.
    pub borders: Option<std::sync::Arc<crate::SheetCellBorders>>,
    /// Physical diagonal strokes beneath cell text and selection, with no added padding.
    pub diagonals: Option<std::sync::Arc<crate::SheetCellDiagonals>>,
    /// Stable minimum content insets for projected borders, in logical pixels.
    /// A merged-cell owner can precompute the maximum perimeter stroke widths
    /// outside painting and provide them here. This keeps wrapping/measurement
    /// independent of which edge segments happen to be visible while scrolling.
    /// Absent values retain the anchor/corner border padding. Invalid or negative
    /// values are ignored; each inset is bounded to 17 pixels.
    pub border_padding: Option<openapp_geo::Insets>,
    /// Horizontal alignment, independent of the displayed text's value type.
    pub alignment: SheetCellAlignment,
    /// Numeric content whose overflow must be shown explicitly rather than clipped.
    pub numeric: bool,
    /// Optional application policy for choosing a width-fitted display string.
    /// The predicate measures each complete candidate with this cell's actual
    /// font and padded width. Return the selected string, or None to keep the
    /// normal display. The final result is measured again and must fit. Model,
    /// editor and accessible text are unchanged. The application owns candidate
    /// generation, rounding, notation, units and overflow-marker policy.
    pub fit_text: Option<Rc<SheetTextFit>>,
    /// Optional top-corner marker for an app-provided cell annotation.
    pub note_marker: Option<openapp_style::ThemeColor>,
    /// Localized application-owned description of the annotation, appended to
    /// the accessible cell name. A visual marker alone supplies no spoken text.
    pub note_label: Option<std::sync::Arc<str>>,
    /// Optional normalized data bar beneath the cell value and selection wash.
    pub bar: Option<SheetCellBar>,
    /// Hide the painted value while retaining its model, editor and accessible text.
    pub hide_value: bool,
}

/// Application-owned choice of a complete cell display string.
/// The predicate measures native text in the cell's actual font and content box.
/// Candidate generation and numeric-format policy remain with the application.
pub type SheetTextFit = dyn Fn(&mut dyn FnMut(&str) -> bool) -> Option<String>;

/// Keep the live edit on its cell when the application inserts, removes or moves
/// rows or columns under it, and the selection that the edit started from with
/// it, so a commit moves on from the edited cell. Removing the edited cell
/// discards the edit.
fn follow_structure(
    model: &SparseGridModel<CellContent>,
    controller: &GridEditController,
    selection: &EditSelection,
) -> Rc<dyn Fn(&openapp_model::GridStructure)> {
    let controller = controller.clone();
    let selection = Rc::clone(selection);
    let listener: Rc<dyn Fn(&openapp_model::GridStructure)> = Rc::new(move |change| {
        let Some(from) = controller.editing_cell().peek() else {
            return;
        };
        match change.address(from) {
            Some(to) if to == from => {}
            Some(to) => {
                controller.begin_edit(to);
                let selection = selection.borrow().clone();
                let before = selection.peek();
                if before.active() == from {
                    selection.set(moved_selection(&before, to, |at| change.address(at)));
                }
            }
            None => controller.cancel_edit(),
        }
    });
    model.__subscribe_structure(Rc::clone(&listener));
    listener
}

/// `before` with its active cell at `to`. One block of cells moves with its
/// corners; anything else becomes the one cell.
fn moved_selection(
    before: &Selection2D,
    to: CellAddr,
    map: impl Fn(CellAddr) -> Option<CellAddr>,
) -> Selection2D {
    let mut after = before.clone();
    after.click(to);
    if let [rect] = before.rects()
        && let (Some(r1), Some(c1)) = (rect.r1, rect.c1)
        && let (Some(first), Some(last)) = (
            map(CellAddr::new(rect.r0, rect.c0)),
            map(CellAddr::new(r1, c1)),
        )
        && first != last
    {
        let block = CellRect::new(
            first.row.min(last.row),
            first.col.min(last.col),
            first.row.max(last.row),
            first.col.max(last.col),
        );
        if block.contains(to.row, to.col) {
            after.click(first);
            after.extend_to(last);
            after.set_active_cell(to);
        }
    }
    after
}

/// The selection a live edit moves, rebound by [`SheetView::selection`].
type EditSelection = Rc<RefCell<openapp_signals::SignalBinding<Selection2D>>>;
type ClearContent = Rc<dyn Fn(&Selection2D) -> Vec<CellAddr>>;
type ResizeBases = (
    std::collections::HashMap<u32, Option<f32>>,
    std::collections::HashMap<u32, Option<f32>>,
);
type JumpNavigation = Rc<dyn Fn(GridCell, SheetJump) -> Option<GridCell>>;
type SelectionPrepare = Rc<dyn Fn(&Selection2D) -> bool>;
type CellNavigation = Rc<dyn Fn(GridCell, SheetStep) -> Option<GridCell>>;
fn cell_has_visible_geometry(
    model: &SparseGridModel<CellContent>,
    rows: &AxisMetrics,
    cols: &AxisMetrics,
    cell: GridCell,
) -> bool {
    if (cell.row as usize) >= rows.count() || (cell.col as usize) >= cols.count() {
        return false;
    }
    let addr = CellAddr::new(cell.row, cell.col);
    let last = model.span_at(addr).map(span_last).unwrap_or(addr);
    rows.next_visible(cell.row as usize)
        .is_some_and(|row| row <= last.row as usize)
        && cols
            .next_visible(cell.col as usize)
            .is_some_and(|col| col <= last.col as usize)
}
fn normalize_selection(model: &SparseGridModel<CellContent>, selection: &mut Selection2D) {
    let spans = model.spans();
    for _ in 0..spans.len() {
        let mut changed = false;
        for span in &spans {
            let last = span_last(*span);
            changed |= selection.include_intersecting_rect(CellRect::new(
                span.anchor.row,
                span.anchor.col,
                last.row,
                last.col,
            ));
        }
        if !changed {
            break;
        }
    }
    let active = resolve_merged(model, selection.active());
    selection.set_active_cell(active);
}

type CopyContent = Rc<dyn Fn(&Selection2D) -> Option<String>>;
type PasteContent = Rc<dyn Fn(CellAddr, &str) -> Option<Vec<(CellAddr, String)>>>;
type CellPresentation = Rc<dyn Fn(&CellRef<'_>) -> SheetCellPresentation>;

/// What the host's presentation function answered during the paint that is
/// running. One paint asks about a cell several times: for the cell itself,
/// and once from each neighbour that shares an edge with it. Between paints
/// nothing is kept, so a host's change shows on the next paint as before.
/// The sheet's committed bounds and resolved direction as one paint read
/// them. A paint places every cell, rule and label through
/// [`SheetView::place_visual`]; with this each placement is arithmetic, where
/// reading the two afresh is several tracked reads apiece. Between paints
/// nothing is kept.
#[derive(Clone, Copy)]
struct PaintPlacement {
    bounds: SpaceRect<openapp_geo::space::Committed>,
    direction: openapp_geo::LayoutDirection,
}

/// Forgets what the paint read when the paint ends.
struct PaintPlacementGuard<'a>(&'a SheetView);

impl Drop for PaintPlacementGuard<'_> {
    fn drop(&mut self) {
        self.0.paint_placement.set(None);
        self.0.paint_merged.set(None);
    }
}

#[derive(Default)]
struct PresentationMemo {
    painting: Cell<bool>,
    answered: RefCell<std::collections::HashMap<CellAddr, SheetCellPresentation>>,
}

impl PresentationMemo {
    fn present(
        &self,
        project: &dyn Fn(&CellRef<'_>) -> SheetCellPresentation,
        cell: &CellRef<'_>,
    ) -> SheetCellPresentation {
        if !self.painting.get() {
            return project(cell);
        }
        if let Some(answer) = self.answered.borrow().get(&cell.addr) {
            return answer.clone();
        }
        // Asked outside the borrow: the host's function is free to read the
        // sheet.
        let answer = project(cell);
        self.answered.borrow_mut().insert(cell.addr, answer.clone());
        answer
    }

    /// Keep answers until the returned guard drops. A paint inside a paint
    /// shares the outer one's answers.
    fn paint(&self) -> PresentationPaint<'_> {
        PresentationPaint {
            memo: (!self.painting.replace(true)).then_some(self),
        }
    }
}

struct PresentationPaint<'a> {
    memo: Option<&'a PresentationMemo>,
}

impl Drop for PresentationPaint<'_> {
    fn drop(&mut self) {
        if let Some(memo) = self.memo {
            memo.painting.set(false);
            memo.answered.borrow_mut().clear();
        }
    }
}
fn span_visible_bounds(
    span: openapp_model::Span,
    rows: &AxisMetrics,
    cols: &AxisMetrics,
) -> Option<(usize, usize, usize, usize)> {
    let last = span_last(span);
    let (r0, c0) = (
        rows.next_visible(span.anchor.row as usize)?,
        cols.next_visible(span.anchor.col as usize)?,
    );
    let (r1, c1) = (
        rows.previous_visible(last.row as usize)?,
        cols.previous_visible(last.col as usize)?,
    );
    (r0 <= r1 && c0 <= c1).then_some((r0, c0, r1, c1))
}
/// Whether this frame repaints any pixel a header cell at `placed` draws.
/// Its box, its separator and its label all stay inside its rectangle; the
/// slack covers an edge that antialiasing spreads onto the next pixel.
fn header_in_damage(
    placed: SpaceRect<openapp_geo::space::Committed>,
    damage: &[SpaceRect<openapp_geo::space::Committed>],
) -> bool {
    const SLACK: f32 = 2.0;
    let reach = SpaceRect::<openapp_geo::space::Committed>::new(
        placed.origin.x - SLACK,
        placed.origin.y - SLACK,
        placed.size.width + 2.0 * SLACK,
        placed.size.height + 2.0 * SLACK,
    );
    damage.iter().any(|part| part.intersects(reach))
}
fn projected_borders(
    project: Option<&CellPresentation>,
    model: &SparseGridModel<CellContent>,
    addr: CellAddr,
) -> Option<std::sync::Arc<crate::SheetCellBorders>> {
    project.and_then(|p| p(&CellRef { addr, model }).borders)
}
// Physical covered edges stay in the model/presentation for unmerge. Only the
// visible perimeter participates in merged paint or neighboring shared edges.
// `merged` is false only where the caller knows the model has no merged cell
// at all; the lookups for one are then skipped.
fn physical_borders(
    project: Option<&CellPresentation>,
    model: &SparseGridModel<CellContent>,
    rows: &AxisMetrics,
    cols: &AxisMetrics,
    addr: CellAddr,
    current: Option<Option<&crate::SheetCellBorders>>,
    merged: bool,
) -> crate::SheetCellBorders {
    let mut own = current
        .map(|b| b.cloned().unwrap_or_default())
        .unwrap_or_else(|| {
            projected_borders(project, model, addr)
                .as_deref()
                .cloned()
                .unwrap_or_default()
        });
    if let Some(span) = merged.then(|| model.span_at(addr)).flatten() {
        let Some((r0, c0, r1, c1)) = span_visible_bounds(span, rows, cols) else {
            return crate::SheetCellBorders::default();
        };
        let fallback = if addr == span.anchor {
            own.clone()
        } else {
            projected_borders(project, model, span.anchor)
                .as_deref()
                .cloned()
                .unwrap_or_default()
        };
        let (r, c) = (addr.row as usize, addr.col as usize);
        own.top = if r == r0 {
            own.top.or(fallback.top)
        } else {
            None
        };
        own.bottom = if r == r1 {
            own.bottom.or(fallback.bottom)
        } else {
            None
        };
        own.left = if c == c0 {
            own.left.or(fallback.left)
        } else {
            None
        };
        own.right = if c == c1 {
            own.right.or(fallback.right)
        } else {
            None
        };
    }
    own
}
fn resolved_physical_borders(
    project: Option<&CellPresentation>,
    model: &SparseGridModel<CellContent>,
    rows: &AxisMetrics,
    cols: &AxisMetrics,
    addr: CellAddr,
    current: Option<Option<&crate::SheetCellBorders>>,
    merged: bool,
) -> crate::SheetCellBorders {
    use crate::sheet_borders::choose;
    let lookup = |row: Option<usize>, col: Option<usize>| {
        let (Some(r), Some(c)) = (row, col) else {
            return None;
        };
        Some(physical_borders(
            project,
            model,
            rows,
            cols,
            CellAddr::new(r as u32, c as u32),
            None,
            merged,
        ))
    };
    let r = addr.row as usize;
    let c = addr.col as usize;
    let own = physical_borders(project, model, rows, cols, addr, current, merged);
    let top = lookup(
        r.checked_sub(1).and_then(|r| rows.previous_visible(r)),
        Some(c),
    );
    let bottom = lookup(rows.next_visible(r.saturating_add(1)), Some(c));
    let left = lookup(
        Some(r),
        c.checked_sub(1).and_then(|c| cols.previous_visible(c)),
    );
    let right = lookup(Some(r), cols.next_visible(c.saturating_add(1)));
    crate::SheetCellBorders {
        top: choose(
            top.as_ref().and_then(|b| b.bottom.as_ref()),
            own.top.as_ref(),
        ),
        bottom: choose(
            own.bottom.as_ref(),
            bottom.as_ref().and_then(|b| b.top.as_ref()),
        ),
        left: choose(
            left.as_ref().and_then(|b| b.right.as_ref()),
            own.left.as_ref(),
        ),
        right: choose(
            own.right.as_ref(),
            right.as_ref().and_then(|b| b.left.as_ref()),
        ),
    }
}
fn resolved_borders(
    project: Option<&CellPresentation>,
    model: &SparseGridModel<CellContent>,
    rows: &AxisMetrics,
    cols: &AxisMetrics,
    addr: CellAddr,
    current: Option<&crate::SheetCellBorders>,
    merged: bool,
) -> crate::SheetCellBorders {
    if let Some(span) = merged.then(|| model.span_at(addr)).flatten() {
        let Some((r0, c0, r1, c1)) = span_visible_bounds(span, rows, cols) else {
            return crate::SheetCellBorders::default();
        };
        let first = resolved_physical_borders(
            project,
            model,
            rows,
            cols,
            CellAddr::new(r0 as u32, c0 as u32),
            None,
            merged,
        );
        let last = resolved_physical_borders(
            project,
            model,
            rows,
            cols,
            CellAddr::new(r1 as u32, c1 as u32),
            None,
            merged,
        );
        // A constant-time default. Owners with segmented perimeter widths can
        // provide the stable global maximum through border_padding.
        crate::SheetCellBorders {
            top: first.top,
            left: first.left,
            right: last.right,
            bottom: last.bottom,
        }
    } else {
        resolved_physical_borders(project, model, rows, cols, addr, Some(current), merged)
    }
}
fn border_content_padding(
    borders: &crate::SheetCellBorders,
    provided: Option<openapp_geo::Insets>,
    base: openapp_geo::Insets,
) -> openapp_geo::Insets {
    let mut result = borders.padded(base);
    if let Some(p) = provided {
        let inset = |base: f32, v: f32| {
            if v.is_finite() && v >= 0.0 {
                base.max(v.min(17.0))
            } else {
                base
            }
        };
        result.top = inset(result.top, p.top);
        result.bottom = inset(result.bottom, p.bottom);
        result.left = inset(result.left, p.left);
        result.right = inset(result.right, p.right);
    }
    result
}

/// Application-defined sparse worksheet jump, requested only by a focused grid.
/// The host resolves data edges and last-used-cell requests against its model.
/// The sheet validates the resulting address and retains geometry and focus ownership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetJump {
    /// Ctrl/Cmd + an arrow: move to a data boundary in that direction.
    DataEdge(CellDirection),
    /// Ctrl/Cmd + End: move to the last used worksheet cell.
    LastUsedCell,
}

/// Geometry-resolved navigation that an application may resolve sparsely.
/// Requests distinguish directional moves, tab traversal and row or sheet starts.
/// The application can supply an admitted target using the existing selection owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetStep {
    /// An arrow or Enter commit moves along the indicated axis.
    Direction(CellDirection),
    /// Tab/Shift+Tab may traverse application-defined eligible input cells.
    Tab(bool),
    /// Page Up/Down or horizontal paging starts at the viewport-sized candidate.
    Page(CellDirection),
    /// Home moves to the start of the active row.
    RowStart,
    /// Ctrl/Cmd+Home moves to the first eligible worksheet cell.
    SheetStart,
}

/// Adjacent worksheet navigation requested by a focused, non-editing grid.
/// Previous and next identify the requested direction; the host chooses the
/// workbook destination while native editing and focus gates remain in the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetDirection {
    /// Visit the preceding worksheet in the application's visible order.
    Previous,
    /// Visit the following worksheet in the application's visible order.
    Next,
}
/// The stored or formula-backed model accepted by the one sheet constructor.
/// App code passes either model directly; the conversion preserves its owner.
#[non_exhaustive]
pub enum SheetModel {
    /// Plain sparse cell storage.
    Stored(Rc<SparseGridModel<CellContent>>),
    /// Formula input and its computed render model share this owner.
    Reactive(Rc<openapp_grid::ReactiveSheetModel>),
}
impl From<SparseGridModel<CellContent>> for SheetModel {
    fn from(model: SparseGridModel<CellContent>) -> Self {
        Self::Stored(Rc::new(model))
    }
}
impl From<Rc<SparseGridModel<CellContent>>> for SheetModel {
    fn from(model: Rc<SparseGridModel<CellContent>>) -> Self {
        Self::Stored(model)
    }
}
impl From<Rc<openapp_grid::ReactiveSheetModel>> for SheetModel {
    fn from(model: Rc<openapp_grid::ReactiveSheetModel>) -> Self {
        Self::Reactive(model)
    }
}

/// The Excel-class virtualized typed-value sheet surface — a single arena leaf
/// that paints a sparse [`SparseGridModel`] through the GR2 2D window.
///
/// See the [module docs](self) for the full "what this IS / is NOT" contract.
///
/// # Example
///
/// (Runs in its own process: the example touches the signals runtime, whose thread-affinity pin is process-wide, and the merged doctest binary runs every example on its own thread.)
/// ```standalone_crate
/// use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
/// use openapp_widgets::SheetView;
///
/// let model = SparseGridModel::new();
/// model.set_cell(CellAddr::new(3, 2), CellContent::Value(CellValue::Int(42)));
/// let _view = SheetView::new(model).column_formatter(|v| v.to_string());
/// ```
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct SheetView {
    paste_policy: Rc<dyn crate::PastePolicy>,
    /// The header labels' part ([`Self::header_style`]).
    header_part: openapp_widget::InkSurfaceStyle,
    header_measure_cache: HeaderMeasureCache,
    /// The cells' part ([`Self::cell_style`]); shared with the
    /// content font-size source below, which reads its `font_size`.
    cell_part: Rc<openapp_widget::InkSurfaceStyle>,
    cell_presentation: Option<CellPresentation>,
    presentation_memo: Rc<PresentationMemo>,
    text_overflow: bool,
    cell_actions: Option<openapp_widget::MaybeSignal<Rc<SheetCellActions>>>,
    cell_action_events: Rc<crate::lazy_event::LazyEvent<CellAddr>>,
    interaction_policy: Option<Rc<dyn SheetInteractionPolicy>>,
    context_items: Option<sheet_context::ContextItems>,
    cell_action_regions: ActionRegions,
    copy_content: Option<CopyContent>,
    cut_range: openapp_widget::MaybeSignal<Option<CellRect>>,
    clear_content: Option<ClearContent>,
    paste_content: Option<PasteContent>,
    /// The gridlines' part ([`Self::grid_rule_style`]).
    grid_rule_part: openapp_widget::HairlineStyle,
    /// The cell text's content-owned size, shared with the live editor. Its
    /// source is the cell part's `font_size` over the stock Small value
    /// (content: never the scoped type ramp).
    cell_font_size: crate::typography::ContentFontSize,
    edit_font_size: Signal<Option<f32>>,
    edit_font_family: Signal<Option<String>>,
    edit_font_weight: Signal<Option<openapp_style::FontWeight>>,
    edit_font_style: Signal<Option<openapp_style::FontStyle>>,
    edit_decorations: Signal<openapp_paint::ParagraphDecorations>,
    measure_context: Rc<
        RefCell<(
            openapp_style::ComputedStyle,
            openapp_geo::LayoutDirection,
            openapp_geo::Insets,
        )>,
    >,
    /// Layout sizing hints (the `Sizable` surface, mirrors `TableView`).
    sizing: openapp_widget::LayoutStyle,
    /// The model — held behind an [`Rc`] (the `TableView`/`Tree<N>` "Path A":
    /// no `Box<dyn>` indirection). Tracked model reads mark
    /// paint-dirty (it never reaches back into the widget). The `Rc` share lets
    /// the formula-bar READ half's [`derived`] closure
    /// ([`formula_bar_buffer`](SheetView::formula_bar_buffer)) hold a `'static`
    /// handle to the SAME model the paint path reads, so the seam handle is a
    /// genuine live VIEW over model state (not a snapshot copy).
    model: Rc<SparseGridModel<CellContent>>,
    /// App-owned editable source when display cells hold calculated values.
    edit_source: Option<Rc<dyn Fn(CellAddr) -> String>>,
    jump_navigation: Option<JumpNavigation>,
    selection_prepare: Option<SelectionPrepare>,
    cell_navigation: Option<CellNavigation>,
    sheet_navigation: Rc<crate::lazy_event::LazyEvent<SheetDirection>>,
    sheet_navigation_enabled: openapp_widget::MaybeSignal<bool>,
    auto_focus: bool,
    editor_spellcheck: bool,
    editor_multiline: bool,
    selection_finished: Rc<crate::lazy_event::LazyEvent<CellRect>>,
    navigation_exhausted: Rc<crate::lazy_event::LazyEvent<()>>,
    key_claim: openapp_widget::MaybeSignal<crate::KeyClaim>,
    key_focus: openapp_widget::MaybeSignal<openapp_widget::SubmitFocus>,
    focus_target: openapp_widget::MountBound<openapp_widget::WidgetId>,
    key_events: Rc<crate::lazy_event::LazyEvent<openapp_widget::KeyEvent>>,
    editor_keys: openapp_widget::MaybeSignal<crate::KeyClaim>,
    editor_key_events: Rc<crate::lazy_event::LazyEvent<openapp_widget::KeyEvent>>,
    editor_field: EditorField,
    editor_field_version: Signal<u64>,
    /// Retain formula input, cells and output effects with the mounted view.
    formula_model: Option<Rc<openapp_grid::ReactiveSheetModel>>,
    /// The row axis — the variable-extent prefix-sum axis GR2 windows vertically.
    ///
    /// Behind a [`RefCell`] (the FT-10 col mirror, extended to rows for V02-D)
    /// because a row-header divider drag mutates it (`&self` interior mutability,
    /// the pointer path): a resize mirrors the GR1
    /// [`SparseGridModel::set_row_height`] metadata write into this axis via
    /// [`AxisMetrics::set_extent`], so the SHARED paint geometry (cells,
    /// gridlines, AND row-number labels, which all read this one axis) reflects
    /// the new height on the next frame. Without the mirror the axis stays uniform
    /// and a divider drag would move nothing on screen. The model stays the height
    /// SSOT (it owns the clamp / non-finite coercion); this axis mirrors its
    /// clamped result.
    ///
    /// `Rc<RefCell<…>>` (not a bare `RefCell`) so the F1/F2 edge auto-scroll
    /// driver — a `'static` [`interval`] closure with no `&self` — shares the
    /// SAME axis to map the clamped pointer to a cell each tick.
    rows: Rc<RefCell<AxisMetrics>>,
    /// `true` once [`SheetView::row_axis`] supplied the row axis:
    /// its default extent is the app's, never restated from the theme.
    explicit_row_axis: bool,
    resize_scale: f32,
    // Original configured point overrides underneath the model's resize overlay.
    resize_bases: RefCell<ResizeBases>,
    /// The column axis — windowed INDEPENDENTLY of the row axis (genuine 2D
    /// virtualization; a `TableView` never windows columns).
    ///
    /// Behind a [`RefCell`] because a column-header divider drag mutates it
    /// (`&self` interior mutability, the pointer path): a resize mirrors the
    /// GR1 [`SparseGridModel::set_col_width`] metadata write into this axis via
    /// [`AxisMetrics::set_extent`], so the SHARED paint geometry (cells,
    /// gridlines, AND header labels, which all read this one axis) reflects the
    /// new width on the next frame. Without the mirror the axis stays uniform
    /// and a divider drag would move nothing on screen — the column-width metadata
    /// write would be invisible. The model stays the width SSOT (it owns the
    /// clamp / non-finite coercion); this axis mirrors its clamped result.
    ///
    /// `Rc<RefCell<…>>` (the [`rows`](Self::rows) shape) so the edge auto-scroll
    /// driver shares the SAME axis.
    cols: Rc<RefCell<AxisMetrics>>,
    /// View-local scroll offset (the sanctioned view-side state).
    /// `offset.get()` picks the visible 2D window each paint.
    /// Owned by default; share one via [`SheetView::scroll`].
    scroll: ScrollController,
    /// This sheet as mounted: the cell follow and the drag
    /// autoscroll go through the engine (`MountedNode::reveal_content`).
    /// `None` detached.
    mounted: std::cell::Cell<Option<openapp_widget::MountedNode>>,
    /// The app's per-column typed-value formatter ([`SheetView::column_formatter`]);
    /// `None` renders through the one format door in the sheet's locale.
    formatter: Option<CellFormatter>,
    /// An explicit format locale (`.locale(..)`, static), else the
    /// app's format locale, live — the default cell rendering and the row
    /// headers.
    locale: Option<crate::Locale>,
    /// How many LEADING rows/cols are frozen (pinned) — the descriptor fed to
    /// [`GridWindow::compute_with_frozen`]. Defaults to
    /// [`Frozen::default`] (`{ rows: 0, cols: 0 }` — no freeze). Set via
    /// [`SheetView::frozen`].
    frozen: Frozen,
    /// Shared reactive grid selection, used by view, editor and autoscroll.
    selection: openapp_signals::SignalBinding<Selection2D>,
    /// The [`SelectionMode`] the sheet's input obeys, per cell
    /// (the row collections' verb): `MultipleWithModifier` (the default — a
    /// bare press replaces; Shift ranges, Cmd-disjoint, headers, select-all),
    /// `Multiple` (the same, and a bare press ADDS the cell), `Single` (one
    /// cell: every press a plain click, no extension), `None` (input selects
    /// nothing).
    selection_mode: SelectionMode,
    /// The live cell eligibility predicate ([`CellRef`]): a
    /// disabled cell takes no press, and the keyboard steps over it.
    cell_enabled: Option<CellEnabled>,
    /// The in-flight column-header divider drag (see [`ColHeaderDrag`]), or
    /// `None` when no resize is being dragged. `Cell` for `&self` mutation from
    /// the pointer path (the `TableView` `drag_state` shape).
    col_drag: Cell<Option<ColHeaderDrag>>,
    /// The in-flight row-header divider drag (V02-D, see [`RowHeaderDrag`]), or
    /// `None` when no row resize is being dragged. The row-axis mirror of
    /// [`col_drag`](Self::col_drag).
    row_drag: Cell<Option<RowHeaderDrag>>,
    /// The in-flight BODY drag-select latch (F1) — the cell the anchoring
    /// `MouseDown` landed in, or `None` when no drag is in flight. The pointer
    /// sibling of [`col_drag`](Self::col_drag) / [`row_drag`](Self::row_drag): a
    /// press on a body cell latches it (AFTER the divider + commit-live-edit
    /// checks so divider drags keep precedence), a following `MouseMove` maps the
    /// pointer through [`cell_clamped`](Self::cell_clamped) and
    /// [`Selection2D::extend_to`] (anchor fixed, active follows), and `MouseUp`
    /// releases it. The stored anchor is advisory — `extend_to` grows from the
    /// selection's OWN anchor (which `click`/`add_disjoint` set at press) — its
    /// `Some`/`None` state is the load-bearing "drag active" flag.
    ///
    /// `Rc<Cell<…>>` so the edge auto-scroll driver reads the latch each tick to
    /// (a) know the drag is still live and (b) re-extend the selection as rows
    /// scroll in.
    body_drag: Rc<Cell<Option<GridCell>>>,
    /// The cells' pointer state: the runtime writes it
    /// (the item host declared at mount), keyed by `(row, col)`.
    cell_pointer: openapp_widget::ItemPointerState<(usize, usize)>,
    /// Shared read-only committed bounds; auto-scroll retains the same handle.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// Where the sheet sits and which way it runs, while it paints.
    paint_placement: Cell<Option<PaintPlacement>>,
    /// Whether the model has any merged cell, while the sheet paints.
    paint_merged: Cell<Option<bool>>,
    prepared_grid: RefCell<Option<PreparedSheetGeometry>>,

    /// Whether the fill handle is opted in (F2). Set via
    /// [`SheetView::with_fill_handle`], read via
    /// [`SheetView::fill_handle_enabled`]. When `true` (and no edit is live) the
    /// active selection's bottom-right corner paints a grip square, the grip
    /// hot-zone advertises a crosshair cursor, and a grip drag replicates the
    /// source range into the swept target (the F2 drag-fill engine, live).
    move_enabled: bool,
    move_commit: RefCell<Option<sheet_move::MoveCommit>>,
    /// The accessibility declaration (`Accessible`): a declared name names the
    /// grid, a declared role replaces the anchor's, `accessibility_hidden()`
    /// takes the sheet's subtree out of the tree.
    ax: openapp_widget::AxDecl,
    fill_handle: bool,
    /// The in-flight fill-handle drag (F2, see [`FillDrag`]), or `None` when no
    /// fill is being dragged. `Cell` for the `&self` pointer path (the
    /// [`col_drag`](Self::col_drag) / [`body_drag`](Self::body_drag) shape). A
    /// grip `MouseDown` latches it; each `MouseMove` recomputes the target range;
    /// `MouseUp` commits the fill and releases.
    ///
    /// Shared signal so the edge auto-scroll driver updates the same in-flight
    /// target that preview painting observes as columns/rows scroll in.
    fill_drag: Signal<Option<FillDrag>>,
    move_drag: Signal<Option<sheet_move::MoveDrag>>,
    /// The FILL-CONTENT transform (F2) — the builder-config `(source, target) ->
    /// Option<String>` seam an app sets to inject fill SEMANTICS (relative-ref
    /// adjustment, series). `None` (unset) ⇒ default = copy the source cell's
    /// [`CellContent`] verbatim. Set via [`SheetView::fill_content`]. Held behind
    /// an [`Rc`] (the `CellFormatter` sibling) — it is a pure content transform,
    /// NOT an event callback (reactive-by-design).
    fill_content: Option<FillContent>,
    /// The ONE GR3 cell-edit controller (`V02-B2`) — the `editing_cell` SSOT the
    /// begin grammar sets, the mounted [`GridCellEditor`] commits/cancels
    /// through, and the paint suppresses the committed value for. Held behind an
    /// [`Rc`] so the mounted editor shares the SAME controller (containment: one
    /// controller, no parallel edit path).
    cell_edit: Rc<GridEditController>,
    /// The shared live-edit buffer (`V02-B2R`) — a [`Signal<String>`] the begin
    /// grammar SEEDS and the mounted [`GridCellEditor`]'s child [`TextField`] is
    /// bound two-way to (every keystroke writes it back). A commit reads the
    /// current text off it for typed re-inference. `Signal` (Copy) so both the
    /// sheet's begin path and the mounted editor share the ONE buffer.
    edit_buffer: Signal<String>,
    /// The cell source an Enter/F2 edit was seeded with; `None` for an edit that
    /// typing began. A commit of the unchanged source writes nothing.
    edit_seed: EditSource,
    /// Keeps the live edit on its cell while rows and columns move under it.
    /// The model holds this listener weakly, so the sheet owns it.
    _edit_structure: Rc<dyn Fn(&openapp_model::GridStructure)>,
    edit_selection: EditSelection,
    /// The last-painted editing-cell screen rect (`V02-B2`), or `None` when no
    /// edit is live. Written each paint (frozen-aware, force-pinned so a
    /// scroll-out mid-edit still yields a rect); the
    /// [`GridEditControl::anchor`] closure reads it so the runtime commits the
    /// mounted editor's overlay bounds to the cell. `Rc<Cell<…>>` so the anchor
    /// closure (a `'static` `Rc<dyn Fn>`) reads the anchor published during
    /// geometry preparation, before the runtime places the editor overlay.
    edit_anchor: Rc<Cell<Option<SpaceRect<openapp_geo::space::Committed>>>>,
    /// The opaque edit-target token (`V02-B2`) — a [`ReadSignal`] `derived` from
    /// [`cell_edit`](Self::cell_edit)'s `editing_cell`, packing the live
    /// `(row, col)` into a STABLE `u64` (`None` when no edit is live). Returned
    /// in the [`GridEditControl`] the runtime keys the editor mount on; the
    /// packing is a stable function of the cell (no foreign `CellAddr`
    /// crosses the widget-runtime boundary, and a re-`begin_edit` of the live
    /// cell yields the SAME token, so it never spuriously remounts).
    edit_token: ReadSignal<Option<u64>>,
    /// The last widget-local pointer position of a latched drag gesture (F1/F2) —
    /// written on every body `MouseDown` / `MouseMove`, read ONLY by the edge
    /// auto-scroll driver so it can keep scrolling toward the pointer while the
    /// mouse is held perfectly STILL (no further `MouseMove` events arrive).
    /// `Rc<Cell<…>>` so the `'static` driver closure shares the value the pointer
    /// path writes. Never paint-read.
    last_pointer: Rc<Cell<SpacePoint<Local>>>,
    /// The F1/F2 EDGE AUTO-SCROLL driver's repeating [`interval`] back-patch slot
    /// (the [`crate::scrollbar_autohide`] timer shape). Armed by
    /// [`arm_autoscroll`](Self::arm_autoscroll) when a latched drag's pointer
    /// leaves the painted bounds; each tick steps the shared offset toward the
    /// pointer and re-extends the gesture; self-disables (`set_period(None)`) the
    /// moment the pointer re-enters, the offset pins at an extent, or the latch
    /// clears. A scope-swept [`AutoScrollTimerCanceller`] homed at construction
    /// cancels it at scope teardown BEFORE the deferred arena removal drains a
    /// zombie — so the driver never steps (or panics) post-teardown.
    autoscroll_timer: Rc<RefCell<Option<IntervalHandle>>>,
    /// The app's widget-cell builder ([`Self::widget_cells`]);
    /// `None`: the sheet mounts no widget cell (and stays one leaf).
    widget_cells: Option<WidgetCellBuilder>,
    /// The four quadrant nodes its widget cells mount in (corner, frozen
    /// row, frozen column, body), minted at registration.
    quadrants: Vec<WidgetId>,
}

/// Scope-swept cancellation guard for the edge auto-scroll [`interval`] — the
/// [`crate::scrollbar_autohide::ScrollbarAutohide`] deferred-removal defense.
///
/// When a bare `SheetView::new(..)` built inside a `dynamic`/`show`/`for_each`
/// view closure is rebuilt, that transient child scope is disposed SYNCHRONOUSLY,
/// but the owning widget lingers one more frame in the arena (deferred removal)
/// as a ZOMBIE. Without this guard the zombie still holds a live driver
/// [`IntervalHandle`]: the event loop's `advance_intervals` tick keeps FIRING it
/// for those frames, so a torn-down sheet keeps stepping its (shared) offset +
/// selection — POST-DROP work on a widget that is on its way out. Worse, it is
/// exactly the deferred-removal zombie shape that panics via
/// `Graph::dropped_signal_panic` the instant any fire touches a scope-bound
/// [`Signal`] (today the driver writes only the scope-immune
/// [`ScrollController`] offset, so it does not panic — but the house rule is to
/// close the window by construction, not to depend on that).
///
/// Homed inside a scope-swept [`effect`](openapp_signals::effect) (like [`crate::debounce`]) in the SAME
/// scope active at construction, so that scope's `Drop` ALSO drops this guard,
/// whose `Drop` clears the timer slot — dropping the `IntervalHandle` (which
/// unregisters the entry) BEFORE the removal drains the zombie, so the driver
/// cannot fire post-teardown. On a live widget (app-lifetime scope) the guard
/// never drops, so auto-scroll is unchanged.
#[must_use = "Dropping this timer owner cancels scheduled callbacks; retain it for the timer lifetime"]
struct AutoScrollTimerCanceller {
    /// `Weak` so this guard never keeps the timer slot alive on its own: if the
    /// widget already dropped its `Rc`, the handle is gone (upgrade returns
    /// `None`) and there is nothing to cancel.
    timer: Weak<RefCell<Option<IntervalHandle>>>,
}

impl Drop for AutoScrollTimerCanceller {
    fn drop(&mut self) {
        if let Some(slot) = self.timer.upgrade() {
            // Scope disposal runs during the reactive rebuild — NOT mid
            // timer-tick — so `try_borrow_mut` is a defensive belt only.
            if let Ok(mut slot) = slot.try_borrow_mut() {
                *slot = None;
            }
        }
    }
}

/// The shared handles the edge auto-scroll driver's `'static` [`interval`]
/// closure needs — Rc-clones of the widget's geometry / drag-latch / selection /
/// scroll state, captured once at [`arm`](SheetView::arm_autoscroll) time. Bundled
/// so the closure moves ONE value, and so the per-tick [`step`](Self::step) logic
/// lives beside the geometry it drives rather than in a 9-argument free function.
struct AutoScrollCtx {
    last_pointer: Rc<Cell<SpacePoint<Local>>>,
    geometry_bounds: openapp_widget::GeometryBounds,
    rows: Rc<RefCell<AxisMetrics>>,
    cols: Rc<RefCell<AxisMetrics>>,
    frozen: Frozen,
    scroll: ScrollController,
    /// The sheet as mounted (copied at arm): the autoscroll step
    /// reveals through the engine.
    mounted: Option<openapp_widget::MountedNode>,
    selection: openapp_signals::SignalBinding<Selection2D>,
    model: Rc<SparseGridModel<CellContent>>,
    selection_prepare: Option<SelectionPrepare>,
    body_drag: Rc<Cell<Option<GridCell>>>,
    fill_drag: Signal<Option<FillDrag>>,
    move_drag: Signal<Option<sheet_move::MoveDrag>>,
    /// The sheet's recorded header type (shared), for the bands.
    header_part: openapp_widget::InkSurfaceStyle,
    header_measure_cache: HeaderMeasureCache,
    locale: Option<crate::Locale>,
}

impl AutoScrollCtx {
    fn publish_selection(&self, mut selection: Selection2D) {
        normalize_selection(&self.model, &mut selection);
        if self
            .selection_prepare
            .as_ref()
            .is_none_or(|prepare| prepare(&selection))
        {
            self.selection.set_if_changed(selection);
        }
    }
    /// The header bands at the sheet's recorded header type.
    fn bands(&self) -> HeaderBands {
        let style = self
            .geometry_bounds
            .style()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        measured_header_bands(
            &style,
            &self.header_part,
            self.rows.borrow().count(),
            &self.locale,
            &self.header_measure_cache,
        )
    }

    /// ONE auto-scroll driver step. Returns `true` while STILL auto-scrolling
    /// (keep the interval armed), `false` to self-disable — the latch cleared
    /// (`MouseUp`), the pointer re-entered the body, or the offset is pinned at an
    /// axis extent (nothing left to scroll; do not busy-spin at the edge).
    ///
    /// Each engaged step (a) steps the shared offset toward the pointer at a rate
    /// [`AUTOSCROLL_GAIN`]-proportional to the overshoot (clamped
    /// [`AUTOSCROLL_MIN_STEP`]..[`AUTOSCROLL_MAX_STEP`]), clamped to `[0, extent]`,
    /// then (b) re-extends the latched gesture to the cell now under the clamped
    /// pointer at the NEW offset, so the drag-select wash / fill preview visibly
    /// grows as rows/cols scroll in. These signal writes invalidate their
    /// geometry and paint readers through the normal reactive pipeline.
    fn step(&self) -> bool {
        let body_latched = self.body_drag.get().is_some();
        let fill = self.fill_drag.get();
        let moving = self.move_drag.get();
        if !body_latched && fill.is_none() && moving.is_none() {
            return false; // latch cleared — self-disable.
        }
        let bounds = SpaceRect::<Local> {
            origin: SpacePoint::ZERO,
            size: self
                .geometry_bounds
                .peek()
                .map(|bounds| bounds.size)
                .unwrap_or_default(),
        };
        let pointer = self.last_pointer.get();
        let over = autoscroll_overshoot(bounds.size, pointer);
        if over.x == 0.0 && over.y == 0.0 {
            return false; // pointer re-entered the body — self-disable.
        }
        let step = Point::new(autoscroll_axis_step(over.x), autoscroll_axis_step(over.y));
        let cur = self.scroll.offset_signal().get();
        // w5-115 — the ONE clamp over the declaration's committed extents (the
        // axes' totals over the body less the horizontal strip's band): the
        // autoscroll stops where the wheel stops.
        let next = openapp_widget::clamp_scroll_offset(
            SpacePoint::<Content>::new(cur.x + step.x, cur.y + step.y),
            self.scroll.content_size_signal().peek(),
            self.scroll.viewport_size_signal().peek(),
        );
        if next.x == cur.x && next.y == cur.y {
            return false; // pinned at the extent — stop (no idle ticks at the edge).
        }
        // w7-15b — through the engine: reveal the body-sized window at the
        // stepped offset (it fits, so the offset lands on it exactly).
        let viewport = self.scroll.viewport_size_signal().peek();
        if let Some(node) = self.mounted {
            node.reveal_content(SpaceRect::<Content>::new(
                next.x,
                next.y,
                viewport.width,
                viewport.height,
            ));
        }
        let grid = SheetGrid {
            bands: self.bands(),
            offset: next,
            frozen: self.frozen,
            rows: &self.rows,
            cols: &self.cols,
            spans: None,
        };
        let (row, col) = grid
            .local(bounds.size)
            .cell_clamped_logical(pointer.x, pointer.y)
            .unwrap_or((0, 0));
        if body_latched {
            let mut selection = self.selection.peek();
            selection.extend_to(grid_cell(row, col));
            self.publish_selection(selection);
        } else if let Some(mut drag) = moving {
            drag.update(
                pointer,
                row,
                col,
                self.rows.borrow().count(),
                self.cols.borrow().count(),
            );
            self.move_drag.set_if_changed(Some(drag));
        } else if let Some(mut drag) = fill {
            drag.target = SheetView::fill_target_for(drag.source, row, col);
            self.fill_drag.set_if_changed(Some(drag));
        }
        true
    }
}

/// Pack a live [`CellAddr`] into the opaque `u64` edit-target token the
/// [`GridEditControl`] carries — `(row << 32) | col`, a stable function of the
/// cell identity.
fn pack_edit_token(addr: CellAddr) -> u64 {
    ((addr.row as u64) << 32) | (addr.col as u64)
}

/// Paint a `thickness`-wide rectangular OUTLINE (four edge strips) over `r` —
/// the F2 fill-drag target-range preview (the same four-strip idiom the
/// active-cell heavy border uses, factored for the preview).
fn paint_outline(ctx: &mut PaintCtx<'_>, r: Rect, thickness: f32, paint: &Paint) {
    let t = thickness;
    let edges = [
        // Top.
        Rect {
            origin: r.origin,
            size: Size {
                width: r.size.width,
                height: t,
            },
        },
        // Bottom.
        Rect {
            origin: CommittedPoint::new(r.origin.x, r.origin.y + r.size.height - t),
            size: Size {
                width: r.size.width,
                height: t,
            },
        },
        // Left.
        Rect {
            origin: r.origin,
            size: Size {
                width: t,
                height: r.size.height,
            },
        },
        // Right.
        Rect {
            origin: CommittedPoint::new(r.origin.x + r.size.width - t, r.origin.y),
            size: Size {
                width: t,
                height: r.size.height,
            },
        },
    ];
    for edge in edges {
        ctx.painter.fill_rect(edge, paint);
    }
}

/// The F2 fill-handle GRIP square — a [`FILL_GRIP_SIZE`] box CENTERED on the
/// bottom-right corner of `corner` (the selection's bottom-right cell rect), so
/// the grip straddles the corner the way Excel's does.
fn grip_square<S>(corner: SpaceRect<S>) -> SpaceRect<S> {
    let cx = corner.origin.x + corner.size.width;
    let cy = corner.origin.y + corner.size.height;
    SpaceRect {
        origin: SpacePoint::new(cx - FILL_GRIP_SIZE * 0.5, cy - FILL_GRIP_SIZE * 0.5),
        size: Size {
            width: FILL_GRIP_SIZE,
            height: FILL_GRIP_SIZE,
        },
    }
}

impl SheetView {
    /// **Style the CELLS.** An [`openapp_widget::InkSurfaceStyle`]
    /// part: `background` recolors every cell's substrate, `color` its value
    /// text, `font_size` the value text's size (content-owned, shared with the
    /// live in-cell editor; accessibility scaling applies once), `padding`
    /// the text inset; `corner_radius` / `border` / `shadow` give each cell a
    /// box. Stock look: the `surface` role, the inherited ink, 13 px,
    /// `defaults::sheet_cell_padding`, square. The selection look is the
    /// collection door's (`defaults::sheet_cell_slots`), over this surface.
    /// Every field is reactive (a `Signal` repaints).
    pub fn cell_style(mut self, style: openapp_widget::InkSurfaceStyle) -> Self {
        let part = Rc::new(style);
        let reader = Rc::clone(&part);
        self.cell_font_size
            .set_source(openapp_widget::MaybeSignal::computed(move || {
                // w3-21: the part's DECLARED size (a `TypeStep` stays a step, resolved
                // at the content's own ramp); unset keeps the stock Small pixels.
                reader.font_size.as_ref().map_or(
                    openapp_style::FontSize::Px(openapp_style::TypeScale::baseline().small),
                    openapp_widget::MaybeSignal::get,
                )
            }));
        self.cell_part = part;
        self
    }

    /// Project content formatting for each visible cell. Reads made by this
    /// function participate in normal reactive painting. The projection runs
    /// only over the virtualized window, never over the entire address space.
    pub fn cell_presentation(
        mut self,
        presentation: impl Fn(&CellRef<'_>) -> SheetCellPresentation + 'static,
    ) -> Self {
        let memo = Rc::clone(&self.presentation_memo);
        self.cell_presentation = Some(Rc::new(move |cell: &CellRef<'_>| {
            memo.present(&presentation, cell)
        }));
        self
    }

    /// Allow unwrapped text to paint into empty neighbors. Cell geometry,
    /// editors, selection and accessibility targets remain unchanged. Merges,
    /// active editors, addressed controls and frozen-pane seams bound overflow.
    pub fn text_overflow(mut self, enabled: bool) -> Self {
        self.text_overflow = enabled;
        self
    }

    /// **Style the HEADER labels** (the column letters and row
    /// numbers). An [`openapp_widget::InkSurfaceStyle`] part: `color` and
    /// `font_size` size and ink the labels only (a label part: the cells keep
    /// their own), `padding` insets the label within its header cell;
    /// `background` / `corner_radius` / `border` / `shadow` give each header
    /// cell a box. Stock look: no ground (the host's shows through), the
    /// inherited ink, the Caption step. Every field is reactive.
    pub fn header_style(mut self, style: openapp_widget::InkSurfaceStyle) -> Self {
        self.header_part = style;
        self
    }

    /// **Style the GRIDLINES** (every cell boundary, the header
    /// separators and the header/body seams). A
    /// [`openapp_widget::HairlineStyle`] part: `color`, `thickness`, and an
    /// `inset` that trims each rule at both ends. Stock look: the
    /// `defaults::rule` ink at 1 px, untrimmed. Every field is reactive.
    pub fn grid_rule_style(mut self, style: openapp_widget::HairlineStyle) -> Self {
        self.grid_rule_part = style;
        self
    }

    fn header_font(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        crate::typography::part_font_size(theme, theme.type_scale.caption, |inherited| {
            self.header_part
                .resolve_font_size(inherited, &theme.type_scale)
        })
    }

    /// Resolve the header type over `theme` (the ONE header size paint
    /// shapes at), record it for the cascade-less paths, and return its bands.
    fn place_visual(
        &self,
        rect: SpaceRect<openapp_geo::space::Committed>,
    ) -> SpaceRect<openapp_geo::space::Committed> {
        if let Some(placed) = self.paint_placement.get() {
            // The same three steps as below, on the values the paint read.
            let origin = placed.bounds.origin;
            let visual = placed.direction.visual(
                SpaceRect::<Local>::new(
                    0.0,
                    0.0,
                    placed.bounds.size.width,
                    placed.bounds.size.height,
                ),
                SpaceRect::<Local>::new(
                    rect.origin.x - origin.x,
                    rect.origin.y - origin.y,
                    rect.size.width,
                    rect.size.height,
                ),
            );
            return SpaceRect::new(
                visual.origin.x + origin.x,
                visual.origin.y + origin.y,
                visual.size.width,
                visual.size.height,
            );
        }
        self.geometry_bounds.to_committed_visual_rect(
            self.geometry_bounds.visual(
                self.geometry_bounds
                    .local()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG),
                self.geometry_bounds.to_local_rect(rect),
            ),
        )
    }

    /// Read the bounds, the direction and whether any cell is merged once,
    /// tracked, for the paint that is starting; every placement and border
    /// lookup until the guard drops uses them.
    fn placed_for_paint(&self) -> PaintPlacementGuard<'_> {
        let placement = self
            .geometry_bounds
            .get()
            .zip(self.geometry_bounds.direction())
            .map(|(bounds, direction)| PaintPlacement { bounds, direction });
        self.paint_placement.set(placement);
        // One tracked read of the merged cells stands for the lookups every
        // cell would make for itself and its four neighbours.
        self.paint_merged.set(Some(!self.model.spans().is_empty()));
        PaintPlacementGuard(self)
    }

    /// Whether a cell may be part of a merged one. Outside a paint nothing
    /// is known, and every cell may be.
    fn may_merge(&self) -> bool {
        self.paint_merged.get().unwrap_or(true)
    }

    /// The merged cell `addr` is part of. A paint of a model with no merged
    /// cell answers without asking the model again.
    fn span_at(&self, addr: CellAddr) -> Option<openapp_model::Span> {
        self.may_merge().then(|| self.model.span_at(addr)).flatten()
    }

    fn resolve_bands(&self, theme: &openapp_style::ComputedStyle) -> HeaderBands {
        self.cell_font_size.set_type_scale(&theme.type_scale);
        // Card `w3-24` — the row axis's default extent is the cells' content
        // face × the density (an explicit `row_axis` keeps its own).
        if !self.explicit_row_axis {
            let pitch = openapp_style::defaults::row_pitch(
                crate::typography::scaled_content_size(self.cell_font_size.get()),
                &theme.density,
            );
            self.rows.borrow_mut().set_default_extent(pitch);
        }
        measured_header_bands(
            theme,
            &self.header_part,
            self.rows.borrow().count(),
            &self.locale,
            &self.header_measure_cache,
        )
    }

    /// The header bands at the header type the last cascade-carrying
    /// pass resolved.
    fn bands(&self) -> HeaderBands {
        let style = self
            .geometry_bounds
            .style()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        measured_header_bands(
            &style,
            &self.header_part,
            self.rows.borrow().count(),
            &self.locale,
            &self.header_measure_cache,
        )
    }
    /// Construct a `SheetView` over `model`.
    ///
    /// Defaults: a `DEFAULT_ROW_COUNT × DEFAULT_COL_COUNT` uniform grid
    /// (the row type × the density / `DEFAULT_COL_WIDTH` extents), an owned (zeroed)
    /// [`ScrollController`], the identity `CellValue::to_string` formatter, and no
    /// widget-owned model subscription.
    /// Keep an app-owned sparse model shared with the sheet and editor.
    pub fn from_shared_model(model: Rc<SparseGridModel<CellContent>>) -> Self {
        Self::new(model)
    }

    /// Construct a sheet over stored cells or a retained formula-backed model.
    pub fn new(model: impl Into<SheetModel>) -> Self {
        let (model, formula_model) = match model.into() {
            SheetModel::Stored(model) => (model, None),
            SheetModel::Reactive(model) => (model.model(), Some(model)),
        };
        // The GR3 edit controller + the derived edit-target token: the token
        // packs the live `editing_cell` `(row, col)` into an opaque `u64` (the
        // GridEditControl carries `u64`, not the foreign `CellAddr` — AP#2).
        let cell_edit = Rc::new(GridEditController::default());
        let selection: openapp_signals::SignalBinding<Selection2D> =
            Signal::new(Selection2D::default()).into();
        let edit_selection = Rc::new(RefCell::new(selection.clone()));
        let edit_structure = follow_structure(&model, &cell_edit, &edit_selection);
        let editing_cell = cell_edit.editing_cell();
        let edit_token = derived(move || editing_cell.get().map(pack_edit_token));
        // Home the scope-swept auto-scroll timer canceller in the reactive scope
        // active at construction, so a `dynamic`/`for_each` teardown cancels the
        // driver at that scope's Drop — before the deferred arena removal drains a
        // zombie that would otherwise keep firing (post-drop stepping).
        let autoscroll_timer: Rc<RefCell<Option<IntervalHandle>>> = Rc::new(RefCell::new(None));
        {
            let canceller = AutoScrollTimerCanceller {
                timer: Rc::downgrade(&autoscroll_timer),
            };
            // The guard-less helper leaves the scope as SOLE owner (the debounce
            // W9-rebless idiom): only the scope's `Drop` disposes the effect. The
            // effect reads no signals — it never re-runs; it exists solely to carry
            // the guard's scope-Drop cancellation.
            // Heat 1 / U6-8 — the one scope-owned guard helper.
            openapp_widget::__private::scope_owned_guard(canceller);
        }
        Self {
            paste_policy: Rc::new(crate::editor::clipboard::accept_paste),
            header_part: openapp_widget::InkSurfaceStyle::default(),
            header_measure_cache: Rc::new(RefCell::new(None)),
            cell_part: Rc::new(openapp_widget::InkSurfaceStyle::default()),
            cell_presentation: None,
            presentation_memo: Rc::new(PresentationMemo::default()),
            text_overflow: false,
            cell_actions: None,
            cell_action_events: Rc::new(crate::lazy_event::LazyEvent::new()),
            interaction_policy: None,
            context_items: None,
            cell_action_regions: Default::default(),
            copy_content: None,
            cut_range: openapp_widget::MaybeSignal::value(None),
            clear_content: None,
            paste_content: None,
            grid_rule_part: openapp_widget::HairlineStyle::default(),
            cell_font_size: crate::typography::ContentFontSize::new(
                openapp_style::TypeScale::baseline().small,
            ),
            edit_font_size: Signal::new(None),
            edit_font_family: Signal::new(None),
            edit_font_weight: Signal::new(None),
            edit_font_style: Signal::new(None),
            edit_decorations: Signal::new(openapp_paint::ParagraphDecorations::default()),
            measure_context: Rc::new(RefCell::new((
                openapp_style::ComputedStyle::root_default(),
                openapp_geo::LayoutDirection::Ltr,
                openapp_geo::Insets::default(),
            ))),
            sizing: openapp_widget::LayoutStyle::default(),
            model,
            edit_source: None,
            jump_navigation: None,
            selection_prepare: None,
            cell_navigation: None,
            sheet_navigation: Rc::new(crate::lazy_event::LazyEvent::new()),
            sheet_navigation_enabled: openapp_widget::MaybeSignal::value(false),
            auto_focus: false,
            editor_spellcheck: true,
            editor_multiline: false,
            selection_finished: Rc::new(crate::lazy_event::LazyEvent::new()),
            navigation_exhausted: Rc::new(crate::lazy_event::LazyEvent::new()),
            key_claim: openapp_widget::MaybeSignal::value(crate::KeyClaim::Observe),
            key_focus: openapp_widget::MaybeSignal::value(openapp_widget::SubmitFocus::Keep),
            focus_target: openapp_widget::MountBound::new(),
            key_events: Rc::new(crate::lazy_event::LazyEvent::new()),
            editor_keys: openapp_widget::MaybeSignal::value(crate::KeyClaim::Observe),
            editor_key_events: Rc::new(crate::lazy_event::LazyEvent::new()),
            editor_field: Rc::new(RefCell::new(None)),
            editor_field_version: Signal::new(0),
            formula_model,
            rows: Rc::new(RefCell::new(AxisMetrics::new(
                DEFAULT_ROW_COUNT,
                seed_row_pitch(),
            ))),
            explicit_row_axis: false,
            resize_scale: 1.0,
            resize_bases: RefCell::new((
                std::collections::HashMap::new(),
                std::collections::HashMap::new(),
            )),
            cols: Rc::new(RefCell::new(AxisMetrics::new(
                DEFAULT_COL_COUNT,
                DEFAULT_COL_WIDTH,
            ))),
            scroll: ScrollController::new(),
            mounted: std::cell::Cell::new(None),
            formatter: None,
            locale: None,
            frozen: Frozen::default(),
            selection,
            selection_mode: SelectionMode::MultipleWithModifier,
            cell_enabled: None,
            col_drag: Cell::new(None),
            row_drag: Cell::new(None),
            body_drag: Rc::new(Cell::new(None)),
            cell_pointer: openapp_widget::ItemPointerState::new(),
            geometry_bounds: Default::default(),
            paint_placement: Cell::new(None),
            paint_merged: Cell::new(None),
            prepared_grid: RefCell::new(None),

            move_enabled: false,
            move_commit: RefCell::new(None),
            ax: openapp_widget::AxDecl::default(),
            move_drag: Signal::new(None),
            fill_handle: false,
            fill_drag: Signal::new(None),
            fill_content: None,
            cell_edit,
            edit_buffer: Signal::new(String::new()),
            edit_seed: EditSource::default(),
            _edit_structure: edit_structure,
            edit_selection,
            edit_anchor: Rc::new(Cell::new(None)),
            edit_token,
            last_pointer: Rc::new(Cell::new(SpacePoint::new(0.0, 0.0))),
            autoscroll_timer,
            widget_cells: None,
            quadrants: Vec::new(),
        }
    }

    /// Install a named application policy for workbook admission and mutations.
    /// Native editing, selection, gesture cancellation and model-version guards
    /// remain owned by the sheet. The default policy delegates ordinary edits
    /// and fills to their existing native owners and declines host-only moves.
    pub fn interaction_policy(mut self, policy: Rc<dyn SheetInteractionPolicy>) -> Self {
        self.interaction_policy = Some(policy);
        self
    }

    /// Supply original editable source for a calculated display cell.
    /// Used when Enter/F2 begins an in-cell edit and by the formula-bar read
    /// handle. Commits still write into the shared model through the normal path.
    pub fn edit_source(mut self, source: impl Fn(CellAddr) -> String + 'static) -> Self {
        self.edit_source = Some(Rc::new(source));
        self
    }

    /// Enable or disable spelling checks in the native in-cell editor.
    /// Defaults to enabled; structured-data applications can opt out independently
    /// of ordinary text fields and annotation editors.
    pub fn editor_spellcheck(mut self, enabled: bool) -> Self {
        self.editor_spellcheck = enabled;
        self
    }
    /// Mount a multiline native cell editor. Enter commits down, Shift+Enter up,
    /// Alt+Enter inserts a hard line, Tab commits sideways and Escape cancels.
    /// Its viewport grows within the sheet; single-line editing remains default.
    pub fn editor_multiline(mut self, enabled: bool) -> Self {
        self.editor_multiline = enabled;
        self
    }

    /// One-shot event when a body pointer selection finishes, even if the same
    /// cell/range was selected again. Resize and fill gestures do not fire it.
    /// The selection signal remains the sole geometry/navigation state.
    pub fn selection_finished(&self) -> openapp_signals::Event<CellRect> {
        self.selection_finished.get()
    }

    /// Fired when retained-range navigation exhausts its disabled-cell query budget.
    /// The active cell and selection are retained; a preceding edit stays committed.
    pub fn navigation_exhausted(&self) -> openapp_signals::Event<()> {
        self.navigation_exhausted.get()
    }

    /// Resolve Ctrl/Cmd+Arrow and Ctrl/Cmd+End using application data semantics.
    /// The callback runs only for a focused grid with no live cell editor.
    /// None leaves selection unchanged. Returned cells must be in bounds,
    /// visible and enabled. Shift extends the shared selection; normal arrows,
    /// editing and scroll-follow retain their existing behavior.
    pub fn jump_navigation(
        mut self,
        target: impl Fn(GridCell, SheetJump) -> Option<GridCell> + 'static,
    ) -> Self {
        self.jump_navigation = Some(Rc::new(target));
        self
    }

    /// Turn the previous/next worksheet keys on for this sheet (off by
    /// default). While on, and while the sheet has focus with no cell editor
    /// open, these keys fire [`sheet_navigation`](Self::sheet_navigation)
    /// instead of moving the cell cursor:
    ///
    /// - Ctrl+Page Up (previous) and Ctrl+Page Down (next), on every platform:
    ///   the Control key itself, on macOS too.
    /// - On macOS also Option+Left (previous) and Option+Right (next).
    ///
    /// No other modifier may be held. The application subscribes to the event
    /// and owns worksheet order and admission. An open cell editor keeps these
    /// keys.
    pub fn sheet_navigation_enabled(
        mut self,
        enabled: impl Into<openapp_widget::MaybeSignal<bool>>,
    ) -> Self {
        self.sheet_navigation_enabled = enabled.into();
        self
    }

    /// A request to show the previous or next worksheet; the grid selection is
    /// not changed. It fires only once
    /// [`sheet_navigation_enabled`](Self::sheet_navigation_enabled) is on, for
    /// the keys listed there.
    pub fn sheet_navigation(&self) -> openapp_signals::Event<SheetDirection> {
        self.sheet_navigation.get()
    }

    /// Request focus once after this sheet mounts. Defaults to false.
    /// Useful when keyboard navigation replaces the active worksheet surface.
    pub fn auto_focus(mut self, enabled: bool) -> Self {
        self.auto_focus = enabled;
        self
    }

    /// Declare unmodified keys consumed before normal grid navigation. Default
    /// Observe leaves navigation/editing unchanged. Modifier chords are untouched.
    pub fn keys(mut self, keys: impl Into<openapp_widget::MaybeSignal<crate::KeyClaim>>) -> Self {
        self.key_claim = keys.into();
        self
    }
    /// Focus policy after a locally claimed key, using normal runtime validation.
    pub fn key_focus(
        mut self,
        focus: impl Into<openapp_widget::MaybeSignal<openapp_widget::SubmitFocus>>,
    ) -> Self {
        self.key_focus = focus.into();
        self
    }
    /// One-shot event for each key the [`Self::keys`] claim consumed.
    pub fn key_claimed(&self) -> openapp_signals::Event<openapp_widget::KeyEvent> {
        self.key_events.get()
    }

    /// Declare unmodified completion/navigation keys for the actual in-cell
    /// TextField. Unclaimed keys retain normal editor commit/cancel behavior.
    pub fn editor_keys(
        mut self,
        keys: impl Into<openapp_widget::MaybeSignal<crate::KeyClaim>>,
    ) -> Self {
        self.editor_keys = keys.into();
        self
    }
    /// One-shot event for each key the [`Self::editor_keys`] claim consumed.
    pub fn editor_key_claimed(&self) -> openapp_signals::Event<openapp_widget::KeyEvent> {
        self.editor_key_events.get()
    }

    fn cell_writer(&self) -> &dyn CellWriter {
        match &self.formula_model {
            Some(model) => &**model,
            None => &*self.model,
        }
    }
    fn shared_cell_writer(&self) -> Rc<dyn CellWriter> {
        match &self.formula_model {
            Some(model) => model.clone(),
            None => self.model.clone(),
        }
    }

    /// Set the per-column typed-value formatter (`Fn(&CellValue) -> String`, the
    /// pillar-1 typed-value render path). Each occupied
    /// [`CellContent::Value`] cell renders its [`CellValue`] through this
    /// closure. Without one a cell renders through the one format door in the
    /// sheet's locale: an Int grouped, a Float at full
    /// round-trip precision with the locale's decimal mark, a Bool the catalog's
    /// words (`sheet-true` / `sheet-false` — WAHR / FALSCH, VRAI / FAUX, …),
    /// Text as written.
    pub fn column_formatter(mut self, f: impl Fn(&CellValue) -> String + 'static) -> Self {
        self.formatter = Some(Box::new(f));
        self
    }

    /// Pin an EXPLICIT, STATIC locale for the default cell rendering and the
    /// row headers (NumberField's rule): it wins over the format
    /// locale and does not track it. Without it the sheet follows the app's
    /// format locale live.
    pub fn locale(mut self, locale: crate::Locale) -> Self {
        self.locale = Some(locale);
        self
    }

    /// What a typed cell DISPLAYS (paint, accessibility, copy): the app's
    /// formatter, else the one door in the sheet's locale. Subscribing — a
    /// paint or publish that renders re-runs on a live locale switch. The edit
    /// buffer is NOT this: it seeds from the machine form (typed parse-back is
    /// the declared v2 seam).
    fn cell_display(&self, value: &CellValue) -> String {
        if let Some(formatter) = &self.formatter {
            return formatter(value);
        }
        crate::numeric_domain::cell_value_display(
            value,
            &crate::numeric_domain::format_locale(&self.locale),
        )
    }

    /// Override the row axis — the variable-extent axis GR2 windows vertically.
    /// Construct via [`AxisMetrics::new`] (`AxisMetrics::new(count, extent)`).
    /// The explicit extent wins; the density sets the default (the cells'
    /// content size × the theme's [`openapp_style::Density`]).
    // AP#11-DEFERRED: builder for a non-default row extent/count; the shipped SheetView + the sheet-demo manifesto ride the default AxisMetrics, so the framework has no call site. Intended consumer = an app configuring custom row heights at construction.
    pub fn row_axis(mut self, axis: AxisMetrics) -> Self {
        self.rows = Rc::new(RefCell::new(axis));
        self.resize_bases.get_mut().1.clear();
        self.explicit_row_axis = true;
        self
    }

    /// Override the column axis — windowed independently of the row axis.
    /// Construct via [`AxisMetrics::new`].
    // AP#11-DEFERRED: builder for a non-default column extent/count; the shipped SheetView + the sheet-demo manifesto ride the default AxisMetrics, so the framework has no call site. Intended consumer = an app configuring custom column widths at construction.
    pub fn col_axis(mut self, axis: AxisMetrics) -> Self {
        self.cols = Rc::new(RefCell::new(axis));
        self.resize_bases.get_mut().0.clear();
        self
    }

    /// Scale model resize metadata into view coordinates. Configured axes must
    /// use the same scale; divider drags are converted back to model units.
    /// Invalid/nonpositive scales fall back to one.
    pub fn resize_scale(mut self, scale: f32) -> Self {
        self.resize_scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        self
    }

    /// Share the [`ScrollController`] (a wrapping `ScrollArea` injects its own).
    /// By default the `SheetView` owns a fresh zeroed controller.
    pub fn scroll(mut self, controller: ScrollController) -> Self {
        self.scroll = controller;
        self
    }

    /// Read the [`ScrollController`] handle (a test reads the offset, or a
    /// wrapping `ScrollArea` shares it).
    pub fn controller(&self) -> &ScrollController {
        &self.scroll
    }

    /// Freeze (pin) `frozen.rows` leading rows and/or `frozen.cols` leading
    /// columns: the frozen bands stay put while the body scrolls. Fed to
    /// [`GridWindow::compute_with_frozen`] each paint. Defaults to no freeze
    /// (`Frozen { rows: 0, cols: 0 }`), in which the paint is identical to the
    /// single-window path (every column scroll-translated).
    pub fn frozen(mut self, frozen: Frozen) -> Self {
        self.frozen = frozen;
        self
    }

    /// **The sheet's widget cells**: a
    /// [`CellContent::Widget`] cell is a REAL widget subtree `build` returns
    /// for its address and its data-owned [`ContentId`](openapp_model::ContentId),
    /// with the cell's [`ItemState`](openapp_widget::ItemState) (the pointer,
    /// the selection, the enablement). A widget cell is mounted while it is in
    /// its quadrant's band (the visible window ± the overscan, or the editing
    /// cell) and torn down when it leaves; a cell keeps its subtree for as long
    /// as its address and content identity live. It is placed on its cell,
    /// clipped by its frozen quadrant, scrolled with it, and published as its
    /// grid cell's accessibility content.
    ///
    /// **Per-cell state lives on the cell DATA** (GR3-d): read any per-cell
    /// `Signal` from a store keyed by the `ContentId` — never mint one inside
    /// `build`. A cell scrolled out and back in is built afresh; data-owned
    /// state survives that, state minted in `build` does not.
    pub fn widget_cells<W: Widget + 'static>(
        mut self,
        build: impl Fn(CellAddr, openapp_model::ContentId, ReadSignal<openapp_widget::ItemState>) -> W
            + 'static,
    ) -> Self {
        self.widget_cells = Some(Rc::new(move |addr, content, state| {
            Box::new(build(addr, content, state)) as Box<dyn Widget>
        }));
        self
    }

    /// Bind the grid selection shared with editors, autoscroll and other views.
    pub fn selection(
        mut self,
        selection: impl Into<openapp_signals::SignalBinding<Selection2D>>,
    ) -> Self {
        let selection = selection.into();

        *self.edit_selection.borrow_mut() = selection.clone();
        self.selection = selection;
        self
    }

    /// Validate a complete, merge-normalized input selection before publication.
    /// False preserves the existing selection. This includes body/header presses,
    /// drags/autoscroll, select-all, navigation, editor commits and accessibility.
    /// External writers of the bound signal retain responsibility for their state.
    pub fn selection_prepare(mut self, prepare: impl Fn(&Selection2D) -> bool + 'static) -> Self {
        self.selection_prepare = Some(Rc::new(prepare));
        self
    }
    /// Resolve an eligible cell without scanning a large disabled-cell gap.
    /// The candidate already follows grid geometry. None retains the selection.
    /// Returned cells must be in bounds and enabled; the full selection is still
    /// checked by selection_prepare. Unconfigured sheets keep existing navigation.
    pub fn cell_navigation(
        mut self,
        resolve: impl Fn(GridCell, SheetStep) -> Option<GridCell> + 'static,
    ) -> Self {
        self.cell_navigation = Some(Rc::new(resolve));
        self
    }

    /// The grid selection, read-only. An app that writes the
    /// selection binds its own signal through [`Self::selection`].
    pub fn selection_signal(&self) -> ReadSignal<Selection2D> {
        self.selection.read_only()
    }

    /// **Test-support writer** (owned state goes out read-only).
    /// Equality-gated like `Signal::set_if_changed`; returns whether it wrote.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_selection_for_test(&self, selection: Selection2D) -> bool {
        self.selection.set_if_changed(selection)
    }

    /// Set the [`SelectionMode`] the sheet's input obeys, per cell (the row
    /// collections' verb). `MultipleWithModifier` (the
    /// default) keeps ranges, header selections, Cmd-disjoint and select-all
    /// with a bare press replacing; `Multiple` adds the cell on a bare press;
    /// `Single` makes every press a plain click on one cell (the current
    /// selection collapses to its active cell); `None` selects nothing from
    /// input.
    pub fn selection_mode(mut self, mode: SelectionMode) -> Self {
        self.selection_mode = mode;
        if !self.extends() {
            self.selection.update_if_changed(|sel| {
                let active = sel.active();
                sel.click(active);
            });
        }
        self
    }

    /// Set a live cell eligibility predicate over the cell ([`CellRef`]):
    /// a disabled cell takes no press and the arrow keys step over
    /// it. A paste and a drag-fill leave its content alone. A header selection
    /// spans the whole row or column as before.
    pub fn cell_enabled(mut self, predicate: impl Fn(&CellRef<'_>) -> bool + 'static) -> Self {
        self.cell_enabled = Some(Rc::new(predicate));
        self
    }

    fn include_merged_selection(&self, selection: &mut Selection2D) {
        normalize_selection(&self.model, selection);
    }

    fn prepare_selection(&self, selection: &mut Selection2D) -> bool {
        self.include_merged_selection(selection);
        self.selection_prepare
            .as_ref()
            .is_none_or(|prepare| prepare(selection))
    }
    fn publish_selection(&self, mut selection: Selection2D) -> bool {
        if !self.prepare_selection(&mut selection) {
            return false;
        }
        self.selection.set_if_changed(selection);
        true
    }
    fn navigation_target(&self, candidate: GridCell, reason: SheetStep) -> Option<GridCell> {
        let target = self
            .cell_navigation
            .as_ref()
            .map_or(Some(candidate), |resolve| resolve(candidate, reason))?;
        if (target.row as usize) >= self.rows.borrow().count()
            || (target.col as usize) >= self.cols.borrow().count()
        {
            return None;
        }
        let target = resolve_merged(&self.model, target);
        if !cell_has_visible_geometry(
            &self.model,
            &self.rows.borrow(),
            &self.cols.borrow(),
            target,
        ) {
            return None;
        }
        self.cell_is_enabled(target).then_some(target)
    }

    fn cell_is_enabled(&self, cell: GridCell) -> bool {
        self.cell_enabled.as_ref().is_none_or(|enabled| {
            enabled(&CellRef {
                addr: CellAddr::new(cell.row, cell.col),
                model: &self.model,
            })
        })
    }

    /// Whether input may extend or add to the selection (the two multiple
    /// modes).
    fn extends(&self) -> bool {
        matches!(
            self.selection_mode,
            SelectionMode::Multiple | SelectionMode::MultipleWithModifier
        )
    }

    /// Read the model (a test drives `set_cell` on the SAME model the paint path
    /// reads through the model-owned publication boundary).
    pub fn model(&self) -> &SparseGridModel<CellContent> {
        &self.model
    }

    /// The width required by the displayed values in `col` over `rows`, plus
    /// the cell part's resolved insets, with its header included. Uses the same
    /// shaped paragraphs as paint; equal character counts need not have equal
    /// widths. Unbounded rows inspect occupied values, not a million-row axis.
    ///
    /// # Panics
    /// Requires the sheet's mounted or explicitly prepared geometry inputs.
    /// An unresolved/retired node has no theme or direction to measure against.
    pub fn fit_width(&self, col: u32, rows: impl core::ops::RangeBounds<u32>) -> f32 {
        use openapp_paint::Paragraph as _;
        let cascade = self
            .geometry_bounds
            .style()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let theme = self
            .geometry_bounds
            .app_theme()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let direction = self
            .geometry_bounds
            .direction()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let ink = cascade.ink(&theme);
        let cell_ink = self.cell_part.resolve_color(ink, &theme);
        let padding = self.cell_part.resolve_padding(
            openapp_style::defaults::sheet_cell_padding(&cascade.spacing),
            &cascade.spacing,
        );
        let header_padding = self
            .header_part
            .resolve_padding(openapp_geo::Insets::ZERO, &cascade.spacing);
        let header = self.header_paragraph(
            &cascade,
            direction,
            &column_label(col),
            self.header_part.resolve_color(ink, &theme),
        );
        let mut width = header.intrinsic_size().width + header_padding.left + header_padding.right;
        for (_, value) in self.model.column_cells(col, rows) {
            if let CellContent::Value(value) = value {
                let text = self.cell_display(&value);
                if !text.is_empty() {
                    let paragraph = self.value_paragraph(&cascade, direction, &text, cell_ink);
                    width =
                        width.max(paragraph.intrinsic_size().width + padding.left + padding.right);
                }
            }
        }
        width
    }

    /// Fit the named columns to all their occupied displayed values and header,
    /// writing through the same model width door as divider resizing. Call on
    /// a mounted/prepared sheet; no build-time theme snapshot is retained.
    pub fn auto_fit(&self, cols: impl IntoIterator<Item = u32>) {
        for col in cols {
            self.model.set_col_width(col, self.fit_width(col, ..));
        }
    }

    // One value recipe, shared by fit and paint. The part resolves against the
    // current node ramp, never ContentFontSize's pre-mount baseline snapshot.
    fn value_paragraph(
        &self,
        cascade: &openapp_style::ComputedStyle,
        direction: openapp_geo::LayoutDirection,
        text: &str,
        ink: openapp_paint::Color,
    ) -> openapp_text::LaidOutParagraph {
        let size = self.cell_part.resolve_font_size(
            openapp_style::TypeScale::baseline().small,
            &cascade.type_scale,
        );
        crate::typography::content_paragraph(cascade, direction, text, size, ink)
    }

    fn header_paragraph(
        &self,
        cascade: &openapp_style::ComputedStyle,
        direction: openapp_geo::LayoutDirection,
        text: &str,
        ink: openapp_paint::Color,
    ) -> Rc<openapp_text::LaidOutParagraph> {
        // Shared: a header's label is the same paragraph in every frame, and
        // a scroll step repaints the strip without changing one.
        crate::typography::shared_paragraph(
            cascade,
            direction,
            text,
            self.header_font(cascade),
            ink,
        )
    }

    /// **READ half of the formula-bar seam** — a reactive
    /// [`ReadSignal<String>`] view over the ACTIVE cell's RAW edit buffer.
    ///
    /// Resolves the active cell from the GR2 [`Selection2D::active`] anchor and
    /// [`derived`]s the cell's RAW source text from the
    /// [`SparseGridModel`]: the underlying [`CellValue`]'s
    /// canonical string for an occupied [`CellContent::Value`] cell, or the
    /// empty string for an absent / non-`Value` cell. The buffer is the
    /// EDITABLE SOURCE — **not** the per-column
    /// [`column_formatter`](Self::column_formatter) DISPLAY render, and **not**
    /// the [`Option<CellAddr>`](CellAddr) anchor: an app-side formula-bar
    /// [`TextField`](crate::TextField) binds to this handle
    /// (reactive-by-design — a signal, never an `on_*` callback) and shows the
    /// raw value the user edits.
    ///
    /// The returned handle is a genuine VIEW over model state: the [`derived`]
    /// closure reads [`SparseGridModel::cell`] on the SAME `Rc`-shared model the
    /// paint path reads, so re-reading the seam after a
    /// [`commit_formula_bar`](Self::commit_formula_bar) (or any other
    /// [`set_cell`](openapp_model::SparseGridModel::set_cell) write) surfaces the
    /// NEW buffer — never a write-only scratch field the paint path ignores.
    ///
    /// # Why [`ReadSignal`], not [`Signal`]
    ///
    /// This is the READ half, and it is read-only **by type** (the N2 doctrine
    /// [`derived`] enforces). A writable handle here would be a corruption
    /// surface: `buffer.set("42")` would overwrite the *formula's own output
    /// cell*, so the paint path and the seam would report `"42"` while the model
    /// still held the old value — until the next recompute silently reverted it.
    /// The ONLY sanctioned route from a typed buffer back into the model is the
    /// WRITE half, [`commit_formula_bar`](Self::commit_formula_bar), which goes
    /// through `set_cell` and is therefore damage-tracked, version-bumping, and
    /// visible to the recalc graph. Binding a `TextField` still works unchanged:
    /// a field takes its display value from a read handle and reports the user's
    /// edit back through the commit hook.
    pub fn formula_bar_buffer_signal(&self) -> ReadSignal<String> {
        let model = Rc::clone(&self.model);
        let source = self.edit_source.clone();
        let selection = self.selection.clone();
        derived(move || {
            let active = resolve_merged(&model, selection.get().active());
            let addr = CellAddr::new(active.row, active.col);
            if let Some(source) = &source {
                return source(addr);
            }
            match model.cell(addr) {
                // The RAW editable source — the value's canonical string, NOT
                // the per-column formatter's display render.
                Some(CellContent::Value(value)) => value.to_string(),
                // Absent / Empty / Paragraph / Widget → an empty edit buffer.
                _ => String::new(),
            }
        })
    }

    /// **WRITE half of the formula-bar seam** — commit a NEW raw buffer string
    /// to the ACTIVE cell.
    ///
    /// The active cell is resolved from the same selection as the read half.
    /// Plain storage retains a text value; a reactive sheet routes the original
    /// source to its app-owned parser. In-cell commits and application paste/fill
    /// adapters use that same source-input path. Typed cell writes bypass parsing
    /// and retain their `CellValue` variant.
    pub fn commit_formula_bar(&self, raw: String) {
        let active = resolve_merged(&self.model, self.selection.get().active());
        let addr = CellAddr::new(active.row, active.col);
        if self
            .interaction_policy
            .as_ref()
            .is_some_and(|p| !p.prepare_edit(addr))
        {
            return;
        }
        self.cell_writer()
            .set_input(addr, &raw, CellContent::Value(CellValue::Text(raw.clone())));
    }

    /// Opt in to a fill handle on the active selection's bottom-right corner
    /// (F2). When `enabled` (and no in-cell edit is live) the widget paints a
    /// small theme-primary grip square at the selection's bottom-right corner,
    /// advertises a crosshair cursor over the grip hot-zone, and — on a grip
    /// drag — sweeps a target range from the source (the selection bounding rect)
    /// along the dominant drag axis and, on release, REPLICATES the source block
    /// into the swept range (relative-reference adjustment via the
    /// [`fill_content`](Self::fill_content) seam; verbatim copy by default).
    /// Read the flag via [`fill_handle_enabled`](Self::fill_handle_enabled).
    /// Defaults to `false`.
    pub fn with_fill_handle(mut self, enabled: bool) -> Self {
        self.fill_handle = enabled;
        self
    }

    /// Whether the fill handle is opted in (see
    /// [`with_fill_handle`](Self::with_fill_handle)). The pull-side read of the
    /// flag that gates the grip paint + drag-fill gesture.
    pub fn fill_handle_enabled(&self) -> bool {
        self.fill_handle
    }

    /// **The FILL-CONTENT seam (F2)** — set the `(source, target) ->
    /// Option<String>` transform the drag-fill applies per replicated cell.
    ///
    /// This is a builder-config CONTENT transform (formatter-style, NOT an event
    /// callback — reactive-by-design): the pillar-2 split keeps the fill
    /// SEMANTICS (relative-reference adjustment, series, …) in the APP tier while
    /// the widget owns the grip / gesture / target-range / commit. On a fill
    /// commit, each target cell is mapped to its source cell by MODULAR REPEAT of
    /// the source range along the drag axis; the transform is called with those
    /// two [`CellAddr`]s and:
    ///
    /// - `Some(text)` ⇒ `text` is committed at the target through the SAME
    ///   [`CellWriter`] + `infer_committed_content` path an in-cell edit commit
    ///   uses (so damage / [`GridChange`](openapp_model::GridChange) / any write-through all fire);
    /// - `None` (or an unset transform) ⇒ the DEFAULT: the source cell's
    ///   [`CellContent`] is copied to the target verbatim.
    ///
    /// Only [`CellAddr`] / [`String`] cross the seam — no foreign engine type. An
    /// app whose source cell holds a formula re-emits the formula with its
    /// references shifted by `target − source`; a non-formula source returns
    /// `None` and takes the widget's verbatim copy.
    pub fn fill_content(
        mut self,
        transform: impl Fn(CellAddr, CellAddr) -> Option<String> + 'static,
    ) -> Self {
        self.fill_content = Some(Rc::new(transform));
        self
    }

    /// Supply the addresses a Delete/Backspace key clears when the grid has
    /// focus. The projection avoids iterating an unbounded whole-axis range.
    /// Without a projection these keys retain their existing behavior.
    pub fn clear_content(
        mut self,
        content: impl Fn(&Selection2D) -> Vec<CellAddr> + 'static,
    ) -> Self {
        self.clear_content = Some(Rc::new(content));
        self
    }

    /// Project selection content to clipboard text. Returning `None` keeps the
    /// clipboard untouched. Without a projection, the stock TSV grammar applies.
    pub fn copy_content(
        mut self,
        content: impl Fn(&Selection2D) -> Option<String> + 'static,
    ) -> Self {
        self.copy_content = Some(Rc::new(content));
        self
    }
    /// Show the application's pending cut source independently of selection.
    /// This is reactive paint state. Use `None` when the cut is cancelled,
    /// pasted, or belongs to another sheet; selection remains independent.
    /// A static dashed outline uses the selection ink and sheet ground, clips
    /// to each frozen pane, and never changes cell styles or text padding.
    /// Only bounded, ordered ranges inside the configured axes are painted.
    pub fn cut_range(
        mut self,
        range: impl Into<openapp_widget::MaybeSignal<Option<CellRect>>>,
    ) -> Self {
        self.cut_range = range.into();
        self
    }

    /// Parse and validate an entire paste before any model writes. Returning
    /// `None` rejects the operation; `Some` supplies original cell sources.
    /// Without a projection, the stock literal TSV grammar applies.
    pub fn paste_content(
        mut self,
        content: impl Fn(CellAddr, &str) -> Option<Vec<(CellAddr, String)>> + 'static,
    ) -> Self {
        self.paste_content = Some(Rc::new(content));
        self
    }

    /// **COPY** — serialize the current GR2 [`Selection2D`] rect to TSV and hand
    /// it to the platform [`Clipboard::set_text`].
    ///
    /// The grammar is the exact Excel / Sheets / Numbers baseline: a **TAB**
    /// (`\t`) between the columns of a row, a **NEWLINE** (`\n`) between rows,
    /// and **NO trailing newline** — so the 2×2 value block `a b / c d`
    /// serializes to EXACTLY `"a\tb\nc\td"`. For a CONTIGUOUS (single-rect)
    /// selection the block is the selection's [`Selection2D::bounding`] rect,
    /// read in ROW-MAJOR order (`r0..=r1`, and within each row `c0..=c1`).
    ///
    /// Value rendering is the **canonical** [`CellValue`] display (`Text`
    /// verbatim; numeric / bool arms render their canonical form) — the
    /// per-column formatter richness is a paint-path concern, TSV uses the
    /// canonical rendering. A cell that is [`Empty`](CellContent::Empty),
    /// [`Paragraph`](CellContent::Paragraph), or [`Widget`](CellContent::Widget)
    /// renders as an EMPTY field (no panic, no [`ContentId`] handle leak into the
    /// TSV). An empty selection — or a whole-axis selection whose extent this
    /// pure algebra cannot materialize — copies the empty string.
    ///
    /// A `Text` value that itself EMBEDS a `\t` or `\n` serializes VERBATIM
    /// (v1 is unquoted — no Excel-style `"…"` field quoting), so such a field
    /// splits into extra columns/rows on paste; quoting is a declared v2 seam.
    ///
    /// # Disjoint (multi-range) selections — PER-PIECE
    ///
    /// An Accelerator+click (Cmd on macOS, Ctrl on Windows and Linux) DISJOINT selection ([`Selection2D::add_disjoint`](openapp_grid::engine::Selection2D::add_disjoint))
    /// exports EACH rect as its OWN TSV block — **not** the covering bounding
    /// rect, and **not** the interior cells that lie between the pieces. Blocks
    /// are ordered deterministically **row-major by top-left corner** (ties by
    /// column; the sort is done at the widget tier, so the engine's
    /// [`rects`](openapp_grid::engine::Selection2D::rects) order is not relied
    /// on), separated by exactly **ONE blank line** (`\n\n` between blocks). So
    /// the two disjoint corners `(0,0)=A` and `(1,1)=D` copy `"A\n\nD"` — the
    /// interior `(0,1)`/`(1,0)` never appear.
    ///
    /// This is strictly MORE than Excel, which simply REFUSES to copy a
    /// multi-range selection ("That command cannot be used on multiple
    /// selections"). A whole-axis PIECE in the mix (a `select_col` / `select_row`
    /// / `select_all` alongside other rects) is CLAMPED to the model's
    /// [`occupied_bounds`](SparseGridModel::occupied_bounds) — the export
    /// iterates the occupied region, never the 1M×1M address space. A
    /// LONE whole-axis selection (a header click, Accelerator+A) is clamped the
    /// same way. An empty model yields an empty block for such a piece.
    ///
    /// ## Copy / paste round-trip semantic (Accelerator+C / Accelerator+V)
    ///
    /// [`paste_at`](Self::paste_at) writes the clipboard text LITERALLY, so the
    /// per-piece blank SEPARATOR line pastes as an **empty row** (one Empty-text
    /// cell): `"A\n\nD"` round-trips to three rows `A` / `` / `D`. This is the
    /// documented trade for exporting disjoint pieces at all — the pieces are
    /// preserved, and the separators re-materialize as blank rows on paste.
    ///
    /// # Returns
    ///
    /// The number of cells copied. `0` when there is nothing to copy (a
    /// whole-axis selection of an empty model): the clipboard keeps its
    /// contents. A [`copy_content`](Self::copy_content) projection that returns
    /// `None` copies nothing and leaves the clipboard untouched too. `Err` is the
    /// platform refusing the clipboard write.
    ///
    /// [`ContentId`]: openapp_model::ContentId
    pub fn copy_selection_to_clipboard(&self) -> Result<usize, PlatformError> {
        let (tsv, cells) = if let Some(project) = &self.copy_content {
            let Some(text) = project(&self.selection.get()) else {
                return Ok(0);
            };
            let cells = crate::editor::clipboard::parse_tsv(&text)
                .map(|rows| rows.iter().map(Vec::len).sum())
                .unwrap_or(0);
            (text, cells)
        } else {
            let (text, cells) = self.selection_to_tsv();
            if cells == 0 {
                return Ok(0);
            }
            (text, cells)
        };
        Clipboard::set_text(&tsv)?;
        Ok(cells)
    }

    /// Serialize the current selection to the TSV grammar (`\t` between columns,
    /// `\n` between rows, no trailing newline), reading each cell's canonical
    /// [`CellValue`] display in row-major order. Factored out so
    /// [`copy_selection_to_clipboard`](Self::copy_selection_to_clipboard) is
    /// purely "serialize → `set_text`".
    ///
    /// Two shapes:
    ///
    /// - **Single rect** (a contiguous drag / arrow selection, or a lone
    ///   whole-axis `select_all` / `select_col` / `select_row`) — the covering
    ///   [`Selection2D::bounding`] rect materialized row-major, a whole-axis
    ///   rect clamped to the occupied extent like a whole-axis piece below. A
    ///   block whose last row is one empty field ends with an extra line break,
    ///   because a paste reads one final line break as a terminator.
    /// - **Multi-rect** (a disjoint Accelerator+click selection) — PER-PIECE: each rect
    ///   serializes as its OWN TSV block, blocks ordered row-major by top-left
    ///   corner (ties by column, sorted at the widget tier — the engine's
    ///   [`rects`](Selection2D::rects) order is not relied on), separated by
    ///   exactly ONE blank line. A whole-axis PIECE in the mix is clamped to the
    ///   model's [`occupied_bounds`](SparseGridModel::occupied_bounds) so the
    ///   export iterates the occupied region, never the address space.
    fn selection_to_tsv(&self) -> (String, usize) {
        let sel = self.selection.get();
        let rects = sel.rects();
        // SINGLE-RECT (and empty): the covering bounding rect.
        if rects.len() <= 1 {
            let Some(bound) = sel.bounding() else {
                return (String::new(), 0);
            };
            let (mut text, cells) = self.piece_to_tsv_block(bound, self.model.occupied_bounds());
            if text.ends_with('\n') {
                text.push('\n');
            }
            return (text, cells);
        }
        // MULTI-RECT (disjoint Cmd+click): per-piece export. Row-major by
        // top-left corner (ties by column) — sort at the WIDGET tier; the
        // engine's `rects()` order is unspecified for clipboard purposes and we
        // must not change engine ordering semantics.
        let mut pieces: Vec<CellRect> = rects.to_vec();
        pieces.sort_by_key(|r| (r.r0, r.c0));
        // A whole-axis piece is clamped to the model's OCCUPIED extent (below).
        let occupied = self.model.occupied_bounds();
        let blocks: Vec<_> = pieces
            .iter()
            .map(|&r| self.piece_to_tsv_block(r, occupied))
            .collect();
        let cells = blocks.iter().map(|(_, count)| count).sum();
        // Preserve separator rows in TSV; they are framing, not copied cells.
        (
            blocks
                .iter()
                .map(|(text, _)| text.as_str())
                .collect::<Vec<_>>()
                .join("\n\n"),
            cells,
        )
    }

    /// One selected rect → its TSV block. A bounded piece is materialized as-is
    /// (trailing/interior empty cells serialize as empty fields, matching v1). A
    /// whole-axis piece is CLIPPED to the model's occupied extent on the
    /// unbounded axis (the bounded axis stays as selected), so a `select_col`
    /// piece exports its column over the occupied rows — never the 1M-row space.
    /// An empty model (no `occupied` bound) yields an empty block.
    fn piece_to_tsv_block(&self, rect: CellRect, occupied: Option<CellRect>) -> (String, usize) {
        if let (Some(r1), Some(c1)) = (rect.r1, rect.c1) {
            return self.materialize_rect(
                rect.r0 as usize,
                rect.c0 as usize,
                r1 as usize,
                c1 as usize,
            );
        }
        // Whole-axis piece: clamp each OPEN axis to the occupied extent (from
        // the piece's own near edge on); a BOUNDED axis (e.g. the single column
        // of a `select_col`) stays as selected. No occupied cells ⇒ nothing to
        // materialize.
        // The occupied bound is always a finite block (`occupied_bounds`).
        let Some((occ, occ_r1, occ_c1)) = occupied.and_then(|occ| Some((occ, occ.r1?, occ.c1?)))
        else {
            return (String::new(), 0);
        };
        let (r0, r1) = match rect.r1 {
            Some(r1) => (rect.r0, r1),
            None => (rect.r0.max(occ.r0), occ_r1),
        };
        let (c0, c1) = match rect.c1 {
            Some(c1) => (rect.c0, c1),
            None => (rect.c0.max(occ.c0), occ_c1),
        };
        let (r0, r1, c0, c1) = (r0 as usize, r1 as usize, c0 as usize, c1 as usize);
        // Defensive: an inverted clip materializes nothing (never underflows the
        // `r1 - r0 + 1` capacity arithmetic in `materialize_rect`).
        if r1 < r0 || c1 < c0 {
            return (String::new(), 0);
        }
        self.materialize_rect(r0, c0, r1, c1)
    }

    /// Materialize a FINITE inclusive rect to TSV: what each cell DISPLAYS
    /// (`cell_display`), `\t` between columns, `\n` between rows, NO trailing
    /// newline. An [`Empty`](CellContent::Empty) / [`Paragraph`](CellContent::Paragraph)
    /// / [`Widget`](CellContent::Widget) cell renders as an EMPTY field (no
    /// [`ContentId`](openapp_model::ContentId) handle leak, no panic).
    fn materialize_rect(&self, r0: usize, c0: usize, r1: usize, c1: usize) -> (String, usize) {
        let mut cells = 0usize;
        let mut rows_out: Vec<String> = Vec::with_capacity(r1 - r0 + 1);
        for row in r0..=r1 {
            let mut cols_out: Vec<String> = Vec::with_capacity(c1 - c0 + 1);
            for col in c0..=c1 {
                let field = match self.model.cell(CellAddr::new(row as u32, col as u32)) {
                    Some(CellContent::Value(value)) => self.cell_display(&value),
                    // Empty / Paragraph / Widget → empty field (no handle leak).
                    _ => String::new(),
                };
                cells += 1;
                cols_out.push(crate::editor::clipboard::quote_tsv_field(&field));
            }
            // TAB between the columns of a row.
            rows_out.push(cols_out.join("\t"));
        }
        // NEWLINE between rows — NO trailing newline (`join`, not per-row append).
        (rows_out.join("\n"), cells)
    }

    /// Decide each pasted cell before the framework writes it. The policy
    /// receives no writer; Replace supplies typed content, Reject preserves
    /// the original cell, and all accepted writes share one transaction.
    pub fn paste_policy(mut self, policy: impl crate::PastePolicy + 'static) -> Self {
        self.paste_policy = Rc::new(policy);
        self
    }

    /// **PASTE** — read the system clipboard via [`Clipboard::get_text`], parse
    /// the TSV, and write the block back into the [`SparseGridModel`]
    /// starting at `anchor`.
    ///
    /// Rows split on `\n`, columns split on `\t`; each parsed field is written at
    /// `anchor + (row_offset, col_offset)` via one [`SparseGridModel::set_cell`]
    /// per value. It is a **no-op** when the clipboard holds no text
    /// ([`Clipboard::get_text`] returns `None`) for the plain baseline.
    /// An installed application paste adapter also receives HTML-only clipboard
    /// contents, with an empty text argument; it can read its supported formats.
    ///
    /// Each parsed field is written as
    /// [`CellContent::Value`]`(`[`CellValue::Text`]`(field))` — the **Text
    /// baseline**. Typed re-inference on paste (recognizing `"42"` as
    /// [`CellValue::Int`]) is a DECLARED **v2 seam**, NOT built here.
    ///
    /// One final line break ends the last row and adds no row of its own (Excel
    /// and Sheets end every copied row with one). A field that does not follow
    /// the quoting rules, such as `5" pipe`, pastes as it stands.
    ///
    /// A cell that [`cell_enabled`](Self::cell_enabled) disables keeps its
    /// content and is reported as rejected.
    ///
    /// Paste is otherwise LITERAL: a per-piece disjoint copy
    /// ([`copy_selection_to_clipboard`](Self::copy_selection_to_clipboard)) whose
    /// blocks are separated by a blank line pastes that blank line as an EMPTY
    /// ROW (a single Empty-text cell), so `"A\n\nD"` lands as three rows
    /// `A` / `` / `D`. That is the documented round-trip semantic.
    pub fn paste_at(&self, anchor: CellAddr) -> crate::PasteOutcome {
        // The diagnostic belongs to this read, never an earlier rejection.
        let _ = Clipboard::take_paste_refused();
        let text = Clipboard::get_text();
        if let Some(project) = &self.paste_content {
            if text.is_some() || Clipboard::get_html().is_some() {
                if let Some(cells) = project(anchor, text.as_deref().unwrap_or("")) {
                    let count = cells.len();
                    let writer = self.cell_writer();
                    writer.transaction(&mut || {
                        for (addr, source) in &cells {
                            writer.set_input(
                                *addr,
                                source,
                                CellContent::Value(CellValue::Text(source.clone())),
                            );
                        }
                    });
                    return crate::PasteOutcome::Applied { cells: count };
                }
                return crate::PasteOutcome::Rejected(crate::CellPasteRefused::Cells(vec![
                    crate::RejectedCell {
                        cell: anchor,
                        reason: "application paste adapter refused the clipboard content".into(),
                    },
                ]));
            }
        }
        let Some(text) = text else {
            let reason = Clipboard::take_paste_refused().map_or(
                crate::CellPasteRefused::NoText,
                crate::CellPasteRefused::ClipboardLimit,
            );
            return crate::PasteOutcome::Rejected(reason);
        };
        crate::editor::clipboard::paste_grid(
            self.cell_writer(),
            anchor,
            &text,
            &|cell: CellAddr, value: &str| {
                if self.cell_is_enabled(cell) {
                    self.paste_policy.accept(cell, value)
                } else {
                    crate::PasteDecision::Reject("the cell is disabled".into())
                }
            },
        )
    }

    /// A bounded natural viewport, computed from live row/column metrics.
    /// Explicit sizing wins through the engine's normal sizing overlay.
    fn preferred_viewport(&self, bands: HeaderBands) -> Size {
        self.refresh_axis_metrics();
        let cols = self.cols.borrow();
        let rows = self.rows.borrow();
        Size {
            width: bands.row_width
                + cols.offset_of(
                    cols.visible_indices(0..cols.count())
                        .take(PREFERRED_VIEWPORT_COLUMNS)
                        .last()
                        .map_or(0, |i| i + 1),
                ),
            height: bands.col_height
                + rows.offset_of(
                    rows.visible_indices(0..rows.count())
                        .take(PREFERRED_VIEWPORT_ROWS)
                        .last()
                        .map_or(0, |i| i + 1),
                ),
        }
    }

    fn refresh_axis_metrics(&self) {
        fn overlay(
            axis: &mut AxisMetrics,
            bases: &mut std::collections::HashMap<u32, Option<f32>>,
            sizes: &std::collections::HashMap<u32, f32>,
            scale: f32,
        ) {
            bases.retain(|&index, original| {
                if sizes.contains_key(&index) {
                    return true;
                }
                if let Some(size) = *original {
                    axis.set_extent(index as usize, size);
                } else {
                    axis.clear_extent(index as usize);
                }
                false
            });
            for (&index, &size) in sizes {
                bases
                    .entry(index)
                    .or_insert_with(|| axis.extent_override(index as usize));
                axis.set_extent(index as usize, size * scale);
            }
        }
        self.model.with_resize_metadata(|columns, rows| {
            let mut bases = self.resize_bases.borrow_mut();
            overlay(
                &mut self.cols.borrow_mut(),
                &mut bases.0,
                columns,
                self.resize_scale,
            );
            overlay(
                &mut self.rows.borrow_mut(),
                &mut bases.1,
                rows,
                self.resize_scale,
            );
        });
    }

    /// **The GR3 cell-edit SSOT (`V02-B2`).** The reactive `editing_cell`
    /// signal — `Some(addr)` while an in-cell edit is live at `addr`, `None`
    /// otherwise. Returns a read-only handle, NOT a snapshot: an app binds to it reactively (reactive-by-design — e.g. a
    /// toolbar that disables while a cell is being edited). The in-cell editor,
    /// the paint's committed-value suppression, and the runtime mount all key
    /// off this ONE source of truth.
    pub fn editing_cell_signal(&self) -> ReadSignal<Option<CellAddr>> {
        self.cell_edit.editing_cell()
    }

    /// Obtain a shared editor session for Save, workbook switching and quit.
    /// Create it after configuring the sheet's presentation and axes so its text
    /// measurements use the same configuration as the mounted worksheet.
    pub fn edit_session(&self) -> SheetEditSession {
        let context = Rc::clone(&self.measure_context);
        let project = self.cell_presentation.clone();
        let actions = self.cell_actions.clone();
        let model = Rc::clone(&self.model);
        let cols = Rc::clone(&self.cols);
        let rows = Rc::clone(&self.rows);
        let font = self.cell_font_size.clone();
        let measure_text = Rc::new(move |addr: CellAddr, text: &str, allow_wrap: bool| {
            let addr = model.span_at(addr).map_or(addr, |s| s.anchor);
            let (cascade, direction, padding) = context.borrow().clone();
            let look = project
                .as_ref()
                .map(|p| {
                    p(&CellRef {
                        addr,
                        model: &model,
                    })
                })
                .unwrap_or_default();
            let borders = resolved_borders(
                project.as_ref(),
                &model,
                &rows.borrow(),
                &cols.borrow(),
                addr,
                look.borders.as_deref(),
                true,
            );
            let padding = sheet_actions::action_padding(
                border_content_padding(&borders, look.border_padding, padding),
                actions.as_ref(),
                addr,
            );
            let mut cascade = cascade;
            if let Some(family) = &look.font_family {
                cascade.font_family = family.to_string();
            }
            if let Some(weight) = look.font_weight {
                cascade.font_weight = weight;
            }
            if let Some(style) = look.font_style {
                cascade.font_style = style;
            }
            let size = look
                .font_size
                .filter(|n| n.is_finite() && *n > 0.0)
                .map(|n| n.clamp(4.0, 512.0))
                .unwrap_or_else(|| font.get());
            let span = model.span_at(addr);
            let column_width = span.map_or_else(
                || cols.borrow().extent_of(addr.col as usize),
                |s| {
                    let axis = cols.borrow();
                    axis.offset_of(span_last(s).col as usize + 1)
                        - axis.offset_of(s.anchor.col as usize)
                },
            );
            let width = (column_width - padding.left - padding.right).max(1.0);
            let p = if !look.numeric && ((allow_wrap && look.wrap) || text.contains(['\n', '\r'])) {
                crate::typography::wrapped_content_paragraph(
                    &cascade,
                    direction,
                    text,
                    size,
                    crate::typography::MEASURE_INK,
                    if allow_wrap && look.wrap {
                        width
                    } else {
                        f32::INFINITY
                    },
                )
            } else {
                crate::typography::content_paragraph(
                    &cascade,
                    direction,
                    text,
                    size,
                    crate::typography::MEASURE_INK,
                )
            };
            let measured = p.intrinsic_size();
            let measured_width = if !look.numeric && allow_wrap && look.wrap {
                measured.width.min(width)
            } else {
                measured.width
            };
            (
                Size {
                    width: measured_width + padding.left + padding.right,
                    height: measured.height + padding.top + padding.bottom,
                },
                p.exceeds_line_limit(),
            )
        });
        SheetEditSession {
            focus_target: self.focus_target.clone(),
            controller: Rc::clone(&self.cell_edit),
            model: self.shared_cell_writer(),
            buffer: self.edit_buffer.clone(),
            source: Rc::clone(&self.edit_seed),
            field: Rc::clone(&self.editor_field),
            field_version: self.editor_field_version.clone(),
            measure_text,
        }
    }

    /// A non-subscribing peek of the live editing cell (the event / paint path).
    fn editing_addr(&self) -> Option<CellAddr> {
        self.cell_edit.editing_cell().peek()
    }

    /// **Test-support (`V02-B2R`)** — a non-subscribing peek of the shared
    /// `edit_buffer`. The mounted [`GridCellEditor`]'s child
    /// [`TextField`](crate::TextField) is bound two-way to it, so this reflects the
    /// text the REAL editor currently holds — the witness observable proving the
    /// mounted field received + processed typed input. `#[doc(hidden)]` per the
    /// Q18 test-support discipline (not a public reactive surface — an app binds a
    /// formula bar via [`formula_bar_buffer`](Self::formula_bar_buffer)).
    /// **Test-support** — the frozen header bands the last pass
    /// resolved: `(row header width, column header height)`, logical px. The
    /// bar witness keeps the declared bar's strips out of both, in either
    /// direction.
    #[doc(hidden)]
    #[must_use]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn header_bands_for_test(&self) -> (f32, f32) {
        let bands = self.bands();
        (bands.row_width, bands.col_height)
    }

    #[doc(hidden)]
    #[must_use]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn edit_buffer_peek_for_test(&self) -> String {
        self.edit_buffer.peek()
    }

    /// **Test-support (`V02-D`)** — a non-subscribing peek of the last-committed
    /// editing-cell overlay anchor rect (the force-pinned on-screen box the
    /// runtime commits the mounted editor to). `None` when no edit is live / the
    /// sheet has not painted. The witness observable proving a scroll mid-edit
    /// TRACKS the cell (the anchor slides with the scroll) rather than tearing the
    /// editor down. `#[doc(hidden)]` per the Q18 test-support discipline.
    #[doc(hidden)]
    #[must_use]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn edit_anchor_peek_for_test(&self) -> Option<Rect> {
        self.edit_anchor.get()
    }

    /// **Begin an in-cell edit at the ACTIVE cell (`V02-B2`), seeding the buffer
    /// with `seed`.** The Excel typing-starts-edit / Enter-F2 begin grammar.
    ///
    /// Seeds the shared `edit_buffer` [`Signal`] BEFORE
    /// setting the GR3 `editing_cell` SSOT via
    /// [`GridEditController::begin_edit`], so the child [`TextField`] the runtime
    /// mounts next frame is bound to an already-seeded buffer (and its
    /// `caret_to_end_on_focus` lands the caret past the seed). Routing through the
    /// ONE controller is the containment discipline (no parallel edit state). A
    /// no-op-safe re-begin: `begin_edit` overwrites the single-`Option` SSOT, so
    /// the mount stays exactly-one.
    fn begin_edit_seeded(&self, seed: String, from_cell: bool) {
        if !self.cell_is_enabled(self.selection.peek().active()) {
            return;
        }
        let active = resolve_merged(&self.model, self.selection.get().active());
        let addr = CellAddr::new(active.row, active.col);
        if self
            .interaction_policy
            .as_ref()
            .is_some_and(|p| !p.prepare_edit(addr))
        {
            return;
        }
        let size = self
            .cell_presentation
            .as_ref()
            .and_then(|p| {
                p(&CellRef {
                    addr,
                    model: &self.model,
                })
                .font_size
            })
            .filter(|n| n.is_finite() && *n > 0.0)
            .map(|n| n.clamp(4.0, 512.0));
        let look = self
            .cell_presentation
            .as_ref()
            .map(|p| {
                p(&CellRef {
                    addr,
                    model: &self.model,
                })
            })
            .unwrap_or_default();
        self.edit_font_family
            .set(look.font_family.map(|f| f.to_string()));
        self.edit_font_weight.set(look.font_weight);
        self.edit_font_style.set(look.font_style);
        let mut decorations = openapp_paint::ParagraphDecorations::default();
        decorations.underline = look.underline;
        decorations.strikethrough = look.strikethrough;
        self.edit_decorations.set(decorations);
        self.edit_font_size.set(size);
        *self.edit_seed.borrow_mut() = from_cell.then(|| seed.clone());
        self.edit_buffer.set(seed);
        self.cell_edit.begin_edit(addr);
        // Seed the overlay anchor EAGERLY (from the last paint's geometry + live
        // scroll), so the runtime's `anchor_grid_editors` — which runs BEFORE this
        // frame's paint — commits the freshly-mounted editor's bounds on the SAME
        // frame it mounts. Without this the anchor would be a frame behind (paint
        // writes `edit_anchor`, but paint runs after the anchor pass), leaving the
        // editing cell empty for one frame. Paint keeps `edit_anchor` refreshed
        // for scroll-tracking thereafter.
        self.edit_anchor.set(self.prepared_editing_cell_rect());
    }

    /// **Commit the live in-cell edit WITHOUT navigating the grid cursor
    /// (`V02-C`).** The Excel "an outside pointer commits the live edit; the
    /// pointer itself chooses the next cursor position" grammar — the host-side
    /// half of the click/scroll-outside-commits behavior. No-op when no edit is
    /// live.
    ///
    /// Routed EXCLUSIVELY through the ONE GR3 [`GridEditController`] (containment
    /// — no parallel edit path): [`GridEditController::commit_edit`] writes the
    /// typed-re-inferred [`CellContent`] (the SAME [`infer_committed_content`] the
    /// mounted editor's Enter/Tab grammar uses) durably into the model
    /// (commit-before-navigate), then [`GridEditController::cancel_edit`] clears
    /// `editing_cell` so the runtime seam unmounts the editor + restores focus to
    /// the sheet.
    ///
    /// **Why the grammar lives HERE, not in the runtime seam.** The `V02-B1`
    /// runtime editor-mount seam ([`Runtime::reconcile_grid_editors`](openapp_widget::Runtime))
    /// is a GENERIC mount driver — a grid editor is NOT a modal, so the runtime
    /// must not grow a "commit-on-outside-pointer" special case. Excel's
    /// commit-on-outside-click is a SPREADSHEET grammar, so the host (SheetView)
    /// owns it: it intercepts its own outside `MouseDown` / `Scroll` and commits
    /// here BEFORE its normal handling proceeds. Unlike the Enter/Tab commit
    /// ([`commit_cell`](crate::grid_cell_editor)) this deliberately does NOT
    /// [`Selection2D::move_active`] — the click's own cell resolution (or the
    /// scroll's viewport move) chooses where the cursor lands next.
    fn commit_live_edit_no_nav(&self) {
        self.edit_session().commit();
    }

    /// The editing cell's on-screen rect computed from committed
    /// bounds + the live scroll offset + the current axes — the self-contained
    /// rect (through the one grid geometry) the
    /// event path (begin) uses to seed the overlay anchor eagerly, before this
    /// frame's paint has run. `None` when no edit is live or the sheet has not
    /// been laid out yet.
    fn prepared_editing_cell_rect(&self) -> Option<SpaceRect<openapp_geo::space::Committed>> {
        let addr = self.editing_addr()?;
        let bounds = self.geometry_bounds.local_peek()?;
        if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
            return None;
        }
        // Card `w6-05b3a` (ruling F6) — the editing cell's rect through the
        // one grid geometry (frozen-aware, FORCE-PINNED: computed even when
        // scrolled beyond the window — the editor tracks its cell).
        // Editing is an overlay on the cell, never a second, enlarged cell.
        // Multiline input scrolls its own content to the caret; the formula bar
        // provides an explicitly expandable surface for longer source text.
        let rect = place_at(
            bounds.origin,
            self.sheet_grid()
                .local(bounds.size)
                .logical_cell_rect(addr.row as usize, addr.col as usize),
        );
        Some(
            self.geometry_bounds
                .to_committed_visual_rect(self.geometry_bounds.visual(bounds, rect)),
        )
    }

    /// The RAW source string of the cell at `addr` — the editable value a
    /// Enter/F2 begin seeds from (the canonical [`CellValue`] string, or empty
    /// for an absent / non-`Value` cell). Mirrors the formula-bar READ half.
    fn raw_cell_source(&self, addr: CellAddr) -> String {
        let addr = self.span_at(addr).map_or(addr, |s| s.anchor);
        if let Some(source) = &self.edit_source {
            return source(addr);
        }
        if let Some(source) = self
            .formula_model
            .as_ref()
            .and_then(|model| model.source(addr))
        {
            return source;
        }
        match self.model.cell(addr) {
            Some(CellContent::Value(value)) => value.to_string(),
            _ => String::new(),
        }
    }

    /// The rect COVERING an inclusive cell range `rect` (from the top-left of
    /// `(r0, c0)` to the bottom-right of `(r1, c1)`), frozen-aware, in the
    /// frame whose leading top corner is `origin` — the F2 fill target-range
    /// preview / source extent. A [`FillRange`] is always finite.
    fn range_rect<S>(
        grid: &openapp_widget::GridGeometry,
        origin: SpacePoint<S>,
        rect: FillRange,
    ) -> SpaceRect<S> {
        let tl = place_at(origin, grid.logical_cell_rect(rect.r0, rect.c0));
        let br = place_at(origin, grid.logical_cell_rect(rect.r1, rect.c1));
        SpaceRect::new(
            tl.origin.x,
            tl.origin.y,
            br.origin.x + br.size.width - tl.origin.x,
            br.origin.y + br.size.height - tl.origin.y,
        )
    }

    /// The F2 fill-handle SOURCE range — the selection's bounding rect — IF a
    /// grip should be live: the flag is opted in, NO in-cell edit is live (the
    /// grip is suppressed while editing), the selection is non-empty, and its
    /// bounding corners are FINITE (a whole-axis selection cannot show a corner
    /// grip). `None` otherwise. The single gate shared by the grip paint, the
    /// grip hit-test, and the crosshair cursor — so all three agree exactly.
    fn fill_source_bounding(&self) -> Option<FillRange> {
        if !self.fill_handle || self.editing_addr().is_some() {
            return None;
        }
        // Empty selection → no bound; an open edge → no finite range.
        FillRange::of(self.selection.get().bounding()?)
    }

    /// The F2 fill GRIP square in widget-local space — a [`FILL_GRIP_SIZE`] box centered
    /// on the bottom-right corner of the selection's bounding rect — computed from
    /// committed bounds + the live scroll + the current axes (the
    /// event-path sibling of [`prepared_editing_cell_rect`](Self::prepared_editing_cell_rect),
    /// so the grip hit-test needs no paint frame). `None` when no grip is live
    /// (see [`fill_source_bounding`](Self::fill_source_bounding)) or the sheet has
    /// not been prepared.
    fn prepared_fill_grip_rect(&self) -> Option<SpaceRect<Local>> {
        let bound = self.fill_source_bounding()?;
        let bounds = self.geometry_bounds.local()?;
        if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
            return None;
        }
        let corner = place_at(
            bounds.origin,
            self.sheet_grid()
                .local(bounds.size)
                .logical_cell_rect(bound.r1, bound.c1),
        );
        Some(grip_square(corner))
    }

    /// Is widget-local `pos` inside the F2 fill-grip HIT hot-zone (the grip
    /// square expanded by [`FILL_GRIP_HIT_HALF`] on each side)? `false` when no
    /// grip is live. Shared by the `MouseDown` engage arm and the crosshair
    /// cursor so the affordance and the action agree.
    fn fill_grip_at(&self, pos: SpacePoint<Local>) -> bool {
        let Some(grip) = self.prepared_fill_grip_rect() else {
            return false;
        };
        let hit = SpaceRect {
            origin: SpacePoint::<Local>::new(
                grip.origin.x - FILL_GRIP_HIT_HALF,
                grip.origin.y - FILL_GRIP_HIT_HALF,
            ),
            size: Size {
                width: grip.size.width + 2.0 * FILL_GRIP_HIT_HALF,
                height: grip.size.height + 2.0 * FILL_GRIP_HIT_HALF,
            },
        };
        pos.x >= hit.origin.x
            && pos.x <= hit.origin.x + hit.size.width
            && pos.y >= hit.origin.y
            && pos.y <= hit.origin.y + hit.size.height
    }

    /// Recompute the F2 fill TARGET range for a drag pointer landing on body cell
    /// `(pr, pc)`, extending `source` along the DOMINANT drag axis only (Excel
    /// single-axis fill, either direction). The dominant axis is whichever the
    /// pointer left the source range farther along; a pointer still inside the
    /// source yields `target == source` (no fill yet).
    fn fill_target_for(source: FillRange, pr: usize, pc: usize) -> FillRange {
        // How far past the source the pointer is on each axis (0 inside the band).
        let vert = if pr > source.r1 {
            pr - source.r1
        } else {
            source.r0.saturating_sub(pr)
        };
        let horiz = if pc > source.c1 {
            pc - source.c1
        } else {
            source.c0.saturating_sub(pc)
        };
        if vert == 0 && horiz == 0 {
            return source; // pointer inside the source — no extension.
        }
        if vert >= horiz {
            // Vertical fill — grow the row band to include `pr`, columns fixed.
            FillRange {
                r0: source.r0.min(pr),
                c0: source.c0,
                r1: source.r1.max(pr),
                c1: source.c1,
            }
        } else {
            // Horizontal fill — grow the column band to include `pc`, rows fixed.
            FillRange {
                r0: source.r0,
                c0: source.c0.min(pc),
                r1: source.r1,
                c1: source.c1.max(pc),
            }
        }
    }

    /// **Commit an F2 fill** — replicate the `drag.source` block into every
    /// target cell OUTSIDE the source, mapping each target to its source cell by
    /// MODULAR REPEAT of the source range along the drag axis, then extend the
    /// selection to `source ∪ target` (= `target`, which always contains the
    /// source). Each replicated cell is written through the SAME
    /// [`CellWriter`](openapp_grid::CellWriter) + [`infer_committed_content`] path
    /// an in-cell edit commit uses, so damage / [`GridChange`](openapp_model::GridChange) / any write-through
    /// fire — the fill is indistinguishable from a burst of edit commits.
    fn commit_fill(&self, drag: FillDrag) {
        let src = drag.source;
        let tgt = drag.target;
        // The source dimensions the modular repeat wraps around.
        let src_h = (src.r1 - src.r0 + 1) as i64;
        let src_w = (src.c1 - src.c0 + 1) as i64;
        let vertical = tgt.r0 != src.r0 || tgt.r1 != src.r1;
        let host_fill = self.interaction_policy.as_ref().and_then(|policy| {
            policy.fill_range(
                CellRect::new(src.r0 as u32, src.c0 as u32, src.r1 as u32, src.c1 as u32),
                CellRect::new(tgt.r0 as u32, tgt.c0 as u32, tgt.r1 as u32, tgt.c1 as u32),
            )
        });
        if host_fill == Some(false) {
            return;
        }
        if host_fill.is_none() {
            for tr in tgt.r0..=tgt.r1 {
                for tc in tgt.c0..=tgt.c1 {
                    // Leave the source block itself untouched.
                    let in_source = tr >= src.r0 && tr <= src.r1 && tc >= src.c0 && tc <= src.c1;
                    if in_source || !self.cell_is_enabled(grid_cell(tr, tc)) {
                        continue;
                    }
                    // Map the target to its source cell by modular repeat along the
                    // drag axis; the cross axis maps 1:1 (single-axis fill).
                    let (sr, sc) = if vertical {
                        let off = tr as i64 - src.r0 as i64;
                        (src.r0 + off.rem_euclid(src_h) as usize, tc)
                    } else {
                        let off = tc as i64 - src.c0 as i64;
                        (tr, src.c0 + off.rem_euclid(src_w) as usize)
                    };
                    let src_addr = CellAddr::new(sr as u32, sc as u32);
                    let tgt_addr = CellAddr::new(tr as u32, tc as u32);
                    // The fill-content transform (app semantics) or the default copy.
                    let provided = self
                        .fill_content
                        .as_ref()
                        .and_then(|f| f(src_addr, tgt_addr));
                    let writer = self.cell_writer();
                    match provided {
                        Some(text) => {
                            writer.set_input(tgt_addr, &text, infer_committed_content(&text))
                        }
                        None => writer.set_cell(
                            tgt_addr,
                            self.model.cell(src_addr).unwrap_or(CellContent::Empty),
                        ),
                    }
                }
            }
        }
        // Extend the selection to source ∪ target (= target). A fresh click at
        // the target's top-left + extend to its bottom-right yields exactly the
        // covering rect, with `active` at the far corner.
        let mut sel = self.selection.peek();
        sel.click(grid_cell(tgt.r0, tgt.c0));
        sel.extend_to(grid_cell(tgt.r1, tgt.c1));
        self.publish_selection(sel);
    }

    fn paint_border(
        &self,
        ctx: &mut PaintCtx<'_>,
        edge: Option<&crate::SheetCellBorder>,
        rect: Rect,
        clip: Rect,
        side: crate::sheet_borders::Side,
        default_ink: openapp_paint::Color,
    ) {
        if let Some(edge) = edge
            && let Some(width) = edge.width()
        {
            let ink = edge
                .color
                .map(|c| c.resolve(ctx.app_theme()))
                .unwrap_or(default_ink);
            let mut normalized = edge.clone();
            normalized.width = width;
            for fragment in normalized.fragments(rect, clip, side) {
                ctx.painter
                    .fill_rect(self.place_visual(fragment), &Paint::Solid(ink));
            }
        }
    }

    /// Paint one [`FrozenLayout`] quadrant: iterate its bounded `rows × cols`
    /// window, place each cell at its track rect from the one grid geometry
    /// (pinned per axis inside the frozen prefixes, scroll-translated past
    /// them), and fill the substrate +
    /// the formatted typed value for occupied `Value` cells. Clipped to the
    /// quadrant's `band` so a scrolled fringe cell does not bleed into a
    /// neighbouring quadrant. An empty window paints nothing.
    ///
    /// Per cell, the layers paint in ONE order:
    /// ground (substrate, selection wash, trailing gridlines) → value (not
    /// under a live edit) → the active box → the range perimeter. OWNS the
    /// quadrant's band clip (one save/restore pair around the whole loop).
    fn paint_quadrant(
        &self,
        ctx: &mut PaintCtx<'_>,
        frame: &QuadrantFrame<'_, '_>,
        grid: &VisibleGrid,
        band: SpaceRect<Local>,
    ) {
        if self.text_overflow {
            self.paint_overflow_quadrant(ctx, frame, grid, band);
            return;
        }
        let QuadrantFrame {
            content_origin,
            sel,
            ..
        } = *frame;
        if grid.rows.is_empty() || grid.cols.is_empty() {
            return;
        }
        // Clip to this quadrant's band (viewport-space `band` shifted into the
        // widget-local content frame).
        let clip = Rect {
            origin: CommittedPoint::new(
                content_origin.x + band.origin.x,
                content_origin.y + band.origin.y,
            ),
            size: band.size,
        };
        ctx.painter.save();
        ctx.painter.clip_rect(self.place_visual(clip));

        let mut painted = std::collections::HashSet::new();
        for physical_row in self.rows.borrow().visible_indices(grid.rows.clone()) {
            for physical_col in self.cols.borrow().visible_indices(grid.cols.clone()) {
                if self
                    .span_at(CellAddr::new(physical_row as u32, physical_col as u32))
                    .is_some()
                {
                    continue;
                }
                let addr = self
                    .span_at(CellAddr::new(physical_row as u32, physical_col as u32))
                    .map_or(
                        CellAddr::new(physical_row as u32, physical_col as u32),
                        |s| s.anchor,
                    );
                if !painted.insert(addr) {
                    continue;
                }
                let (row, col) = (addr.row as usize, addr.col as usize);
                let cell_rect = place_at(frame.origin, frame.grid.logical_cell_rect(row, col));
                let presentation = self
                    .cell_presentation
                    .as_ref()
                    .map(|project| {
                        project(&CellRef {
                            addr: CellAddr::new(row as u32, col as u32),
                            model: &self.model,
                        })
                    })
                    .unwrap_or_default();
                let borders = resolved_borders(
                    self.cell_presentation.as_ref(),
                    &self.model,
                    &self.rows.borrow(),
                    &self.cols.borrow(),
                    CellAddr::new(row as u32, col as u32),
                    presentation.borders.as_deref(),
                    self.may_merge(),
                );
                let in_selection = self.cell_selected(sel, grid_cell(row, col));
                self.paint_cell_ground(
                    ctx,
                    frame,
                    cell_rect,
                    clip,
                    (row, col),
                    in_selection,
                    &presentation,
                );
                let cell = frame.cell;
                if let Some(marker) = presentation.note_marker {
                    ctx.painter.fill_rect(
                        self.place_visual(Rect {
                            origin: CommittedPoint::new(
                                cell_rect.origin.x + cell_rect.size.width - 7.0,
                                cell_rect.origin.y + 3.0,
                            ),
                            size: Size {
                                width: 4.0,
                                height: 4.0,
                            },
                        }),
                        &Paint::Solid(marker.resolve(ctx.app_theme())),
                    );
                }
                self.paint_cell_action(
                    ctx,
                    addr,
                    presentation
                        .color
                        .map(|c| c.resolve(ctx.app_theme()))
                        .unwrap_or(cell.ink),
                );
                // SUPPRESS the committed value under a LIVE in-cell edit
                // (`V02-B2`): while this cell is being edited the host paints the
                // editor buffer + caret over it (the editor overlay pass below),
                // so the formatted committed value must not paint underneath.
                let is_editing_cell =
                    self.editing_addr() == Some(CellAddr::new(row as u32, col as u32));
                if let Some(text) =
                    self.prepare_cell_text(ctx, frame, addr, cell_rect, &presentation, &borders)
                {
                    self.paint_cell_text(ctx, &text, &presentation);
                }

                self.paint_cell_edges(
                    ctx,
                    frame,
                    grid,
                    clip,
                    addr,
                    cell_rect,
                    &borders,
                    in_selection,
                    is_editing_cell,
                );
            }
        }

        self.paint_cut_range(ctx, frame, grid, clip);
        ctx.painter.restore();
    }

    fn paint_cut_range(
        &self,
        ctx: &mut PaintCtx<'_>,
        frame: &QuadrantFrame<'_, '_>,
        grid: &VisibleGrid,
        clip: Rect,
    ) {
        let Some(range) = frame.cut_range else {
            return;
        };
        let (Some(r1), Some(c1)) = (range.r1, range.c1) else {
            return;
        };
        let (r0, c0, r1, c1) = (
            range.r0 as usize,
            range.c0 as usize,
            r1 as usize,
            c1 as usize,
        );
        let rows = self.rows.borrow();
        let cols = self.cols.borrow();
        if r0 > r1
            || c0 > c1
            || r1 >= rows.count()
            || c1 >= cols.count()
            || r1 < grid.rows.start
            || r0 >= grid.rows.end
            || c1 < grid.cols.start
            || c0 >= grid.cols.end
        {
            return;
        }
        // Translate the entire source rectangle with THIS pane's transform.
        // Mapping its two corners independently would mix frozen and scrolled
        // coordinates and invent edges at pane seams. Axis prefix sums also
        // collapse hidden tracks without enumerating the source range.
        let anchor = place_at(
            frame.origin,
            frame
                .grid
                .logical_cell_rect(grid.rows.start, grid.cols.start),
        );
        let rect = Rect::new(
            anchor.origin.x + cols.offset_of(c0) - cols.offset_of(grid.cols.start),
            anchor.origin.y + rows.offset_of(r0) - rows.offset_of(grid.rows.start),
            cols.offset_of(c1 + 1) - cols.offset_of(c0),
            rows.offset_of(r1 + 1) - rows.offset_of(r0),
        );
        if rect.size.width <= 0.0 || rect.size.height <= 0.0 {
            return;
        }
        let mut edge = crate::SheetCellBorder {
            width: 2.0,
            color: None,
            pattern: crate::SheetCellBorderPattern::Solid,
            double_parts: None,
        };
        for side in [
            crate::SheetCellBorderSide::Top,
            crate::SheetCellBorderSide::Right,
            crate::SheetCellBorderSide::Bottom,
            crate::SheetCellBorderSide::Left,
        ] {
            // Erase the solid selection ring underneath so the cut dashes
            // remain legible even while the source is still selected.
            for fragment in edge.fragments(rect, clip, side) {
                ctx.painter
                    .fill_rect(self.place_visual(fragment), &frame.cell.fill);
            }
            edge.pattern = crate::SheetCellBorderPattern::Dashed;
            for fragment in edge.fragments(rect, clip, side) {
                ctx.painter
                    .fill_rect(self.place_visual(fragment), frame.outline_paint);
            }
            edge.pattern = crate::SheetCellBorderPattern::Solid;
        }
    }

    /// A cell's ground: exactly one substrate rect, the cell
    /// item's surface over it, then the trailing (right + bottom) gridlines.
    #[allow(clippy::too_many_arguments)]
    fn paint_cell_ground(
        &self,
        ctx: &mut PaintCtx<'_>,
        frame: &QuadrantFrame<'_, '_>,
        cell_rect: Rect,
        clip: Rect,
        key: (usize, usize),
        in_selection: bool,
        presentation: &SheetCellPresentation,
    ) {
        self.paint_cell_ground_rules(
            ctx,
            frame,
            cell_rect,
            clip,
            key,
            in_selection,
            presentation,
            true,
        );
    }

    /// The grounds of cells whose rectangles overlap nowhere, a layer at a
    /// time: every substrate, every presentation background, each cell's own
    /// marks, every gridline. Within one cell the order is the one
    /// [`Self::paint_cell_ground_rules`] paints, and no layer of one cell
    /// reaches into another, so each pixel gets the same colours in the same
    /// order. The flat layers go out joined ([`sheet_overflow::FillRuns`]).
    fn paint_cell_grounds(
        &self,
        ctx: &mut PaintCtx<'_>,
        frame: &QuadrantFrame<'_, '_>,
        clip: Rect,
        grounds: &[sheet_overflow::CellGround<'_>],
    ) {
        let substrate = frame.cell.flat_fill();
        let rule_color = frame.rule.paint.solid_color();
        // A diagonal is antialiased and may tint the neighbour's edge pixel,
        // which the neighbour's substrate then paints over: only the cell by
        // cell order reproduces that.
        let layered = grounds.iter().all(|ground| ground.look.diagonals.is_none());
        let (Some(substrate), Some(rule_color), true) = (substrate, rule_color, layered) else {
            for ground in grounds {
                self.paint_cell_ground_rules(
                    ctx,
                    frame,
                    ground.rect,
                    clip,
                    ground.key,
                    ground.selected,
                    ground.look,
                    ground.vertical_rule,
                );
            }
            return;
        };
        let mut runs = sheet_overflow::FillRuns::default();
        if substrate.a() != 0 {
            for ground in grounds {
                runs.push(self.place_visual(ground.rect), substrate);
            }
            runs.flush(ctx);
        }
        for ground in grounds {
            if let Some(background) = ground.look.background {
                runs.push(
                    self.place_visual(ground.rect),
                    background.resolve(ctx.app_theme()),
                );
            }
        }
        runs.flush(ctx);
        for ground in grounds {
            self.paint_cell_marks(
                ctx,
                frame,
                ground.rect,
                clip,
                ground.key,
                ground.selected,
                ground.look,
            );
        }
        let rule = frame.rule;
        for ground in grounds {
            let rect = ground.rect;
            if ground.vertical_rule {
                runs.push(
                    self.place_visual(rule.vertical(
                        rect.origin.x + rect.size.width,
                        rect.origin.y,
                        rect.size.height,
                    )),
                    rule_color,
                );
            }
        }
        // The two directions cross at each cell's corner, so they are joined
        // apart: joined rectangles must not overlap.
        runs.flush(ctx);
        for ground in grounds {
            let rect = ground.rect;
            runs.push(
                self.place_visual(rule.horizontal(
                    rect.origin.x,
                    rect.origin.y + rect.size.height,
                    rect.size.width,
                )),
                rule_color,
            );
        }
        runs.flush(ctx);
    }

    /// What a cell paints between its background and its gridlines: its data
    /// bar, its diagonals and its item surface.
    #[allow(clippy::too_many_arguments)]
    fn paint_cell_marks(
        &self,
        ctx: &mut PaintCtx<'_>,
        frame: &QuadrantFrame<'_, '_>,
        cell_rect: Rect,
        clip: Rect,
        key: (usize, usize),
        in_selection: bool,
        presentation: &SheetCellPresentation,
    ) {
        let QuadrantFrame {
            cell_looks,
            pointer,
            ..
        } = *frame;
        if let Some(bar) = presentation.bar.as_ref() {
            if let Some((body, axis)) = data_bar_geometry(bar, cell_rect) {
                ctx.painter.fill_rect(
                    self.place_visual(body),
                    &Paint::Solid(bar.color.resolve(ctx.app_theme())),
                );
                if let Some(axis) = axis {
                    ctx.painter.fill_rect(
                        self.place_visual(axis),
                        &Paint::Solid(bar.axis_color.resolve(ctx.app_theme())),
                    );
                }
            }
        }

        if let Some(diagonals) = presentation.diagonals.as_ref() {
            // Map the owning rectangle once. Up/down describe physical corners,
            // so RTL changes cell placement without reflecting the stroke slope.
            let rect = self.place_visual(cell_rect);
            let clip = self.place_visual(clip);
            for (edge, direction) in [
                (&diagonals.up, crate::SheetCellDiagonal::Up),
                (&diagonals.down, crate::SheetCellDiagonal::Down),
            ] {
                if let Some(edge) = edge
                    && let Some(width) = edge.width()
                {
                    let paint = Paint::Solid(
                        edge.color
                            .map(|c| c.resolve(ctx.app_theme()))
                            .unwrap_or(ctx.theme.ink(ctx.app_theme())),
                    );
                    let mut normalized = edge.clone();
                    normalized.width = width;
                    normalized.visit_diagonal_fragments(rect, clip, direction, |points| {
                        let mut path = openapp_paint::PathBuilder::new().move_to(points[0]);
                        for &point in &points[1..] {
                            path = path.line_to(point);
                        }
                        ctx.painter.fill_path(&path.close().build(), &paint);
                    });
                }
            }
        }

        // Card `w6-05b3a` — the cell is an ITEM: its surface comes through
        // the one item paint door from its state (the runtime's cell pointer
        // state, the selection, the enablement). The sheet cell pack's
        // `selected` look is the translucent selection fill over the exact
        // cell rect (over the substrate, under the gridlines / text); the
        // pack declares no pointer look (ruling F4: a spreadsheet does not
        // hover cells), so hover and press paint nothing.
        let (hovered, active) = pointer.of(&key);
        let state = {
            let mut sync_init = openapp_widget::ItemState::default();
            sync_init.hovered = hovered;
            sync_init.active = active;
            sync_init.selected = in_selection;
            sync_init.disabled = !self.cell_is_enabled(grid_cell(key.0, key.1));
            sync_init
        };
        openapp_widget::paint_item(
            ctx,
            self.place_visual(cell_rect),
            0.0,
            state,
            cell_looks,
            |_| {},
        );
    }

    // Same cell ground primitive for legacy and staged painting; only the trailing rule differs.
    #[allow(clippy::too_many_arguments)]
    fn paint_cell_ground_rules(
        &self,
        ctx: &mut PaintCtx<'_>,
        frame: &QuadrantFrame<'_, '_>,
        cell_rect: Rect,
        clip: Rect,
        key: (usize, usize),
        in_selection: bool,
        presentation: &SheetCellPresentation,
        vertical_rule: bool,
    ) {
        let QuadrantFrame { cell, rule, .. } = *frame;
        // Exactly one substrate rect per visible cell (the virtualization
        // observable — bounded by the window, not the address space).
        cell.paint(ctx, self.place_visual(cell_rect));
        if let Some(background) = presentation.background {
            ctx.painter.fill_rect(
                self.place_visual(cell_rect),
                &Paint::Solid(background.resolve(ctx.app_theme())),
            );
        }

        self.paint_cell_marks(ctx, frame, cell_rect, clip, key, in_selection, presentation);

        // Cell-boundary gridlines — the RIGHT + BOTTOM hairline of THIS
        // cell, emitted from the SAME `cell_rect` the substrate filled
        // (no parallel boundary math): drawn just inside the trailing
        // edge so the band `clip_rect` above keeps them from bleeding
        // into a neighbour quadrant, yet the line lands exactly on the
        // track boundary. The leading (left/top) edges are the shared
        // seams with the neighbour quadrant / the header bands, stroked
        // once by the header/body frame — so an interior boundary is one
        // line, and the frozen seam is the frozen band's trailing edge
        // alone (no double-stroke, no gap).
        if vertical_rule {
            let right_edge = cell_rect.origin.x + cell_rect.size.width;
            ctx.painter.fill_rect(
                self.place_visual(rule.vertical(
                    right_edge,
                    cell_rect.origin.y,
                    cell_rect.size.height,
                )),
                &rule.paint,
            );
        }
        let bottom_edge = cell_rect.origin.y + cell_rect.size.height;
        ctx.painter.fill_rect(
            self.place_visual(rule.horizontal(
                cell_rect.origin.x,
                bottom_edge,
                cell_rect.size.width,
            )),
            &rule.paint,
        );
    }

    /// ACTIVE-CELL OUTLINE — the Excel heavy border: four
    /// `ACTIVE_OUTLINE_THICKNESS` strips on the active cell's own
    /// edges, over everything (last ink in the cell).
    ///
    /// V02-C: SUPPRESS the outline on the cell under a LIVE in-cell
    /// edit (`!is_editing_cell`). The mounted editor is a `TextField`
    /// whose ROUNDED-rect chrome (4px corner radius) is the cell's
    /// frame while live; a SQUARE outline painted underneath pokes
    /// stray blue corner ticks past the rounding (the typing-start
    /// artifact the owner saw). The editor owns the cell's appearance
    /// while mounted, so the sheet paints no competing outline there.
    fn paint_active_outline(&self, ctx: &mut PaintCtx<'_>, cell_rect: Rect, outline_paint: &Paint) {
        let r = cell_rect;
        let t = ACTIVE_OUTLINE_THICKNESS;
        let edges = [
            Rect {
                origin: r.origin,
                size: Size {
                    width: r.size.width,
                    height: t,
                },
            },
            Rect {
                origin: CommittedPoint::new(r.origin.x, r.origin.y + r.size.height - t),
                size: Size {
                    width: r.size.width,
                    height: t,
                },
            },
            Rect {
                origin: r.origin,
                size: Size {
                    width: t,
                    height: r.size.height,
                },
            },
            Rect {
                origin: CommittedPoint::new(r.origin.x + r.size.width - t, r.origin.y),
                size: Size {
                    width: t,
                    height: r.size.height,
                },
            },
        ];
        for edge in edges {
            ctx.painter
                .fill_rect(self.place_visual(edge), outline_paint);
        }
    }

    /// RANGE PERIMETER BORDER (owner live-play ruling 2026-08-06):
    /// the Excel heavy border traces the PERIMETER of every selected
    /// range, not only the active cell — each selected cell paints
    /// an `ACTIVE_OUTLINE_THICKNESS` strip on every edge whose
    /// NEIGHBOR is outside the selection. Composed per-cell, the
    /// strips form the union perimeter of ANY selection shape
    /// (blocks, whole-axis bands, disjoint Accelerator+click rects) with the
    /// quadrant clip handling frozen seams for free. Neighbor
    /// membership is MODEL-space (`Selection2D::contains`), so a
    /// range spanning a frozen seam draws one continuous border.
    /// The ACTIVE cell is skipped — its four-edge box above already
    /// covers its perimeter edges (and V02-C's editing suppression
    /// keeps the mounted editor's chrome uncontested).
    fn paint_range_perimeter(
        &self,
        ctx: &mut PaintCtx<'_>,
        sel: &Selection2D,
        row: usize,
        col: usize,
        cell_rect: Rect,
        outline_paint: &Paint,
    ) {
        let outside = |r: Option<usize>, c: Option<usize>| -> bool {
            match (r, c) {
                (Some(nr), Some(nc)) => !self.cell_selected(sel, grid_cell(nr, nc)),
                _ => true, // past axis 0 ⇒ outside the selection
            }
        };
        let t = ACTIVE_OUTLINE_THICKNESS;
        let r = cell_rect;
        if outside(row.checked_sub(1), Some(col)) {
            ctx.painter.fill_rect(
                self.place_visual(Rect {
                    origin: r.origin,
                    size: Size {
                        width: r.size.width,
                        height: t,
                    },
                }),
                outline_paint,
            );
        }
        if outside(Some(row + 1), Some(col)) {
            ctx.painter.fill_rect(
                self.place_visual(Rect {
                    origin: CommittedPoint::new(r.origin.x, r.origin.y + r.size.height - t),
                    size: Size {
                        width: r.size.width,
                        height: t,
                    },
                }),
                outline_paint,
            );
        }
        if outside(Some(row), col.checked_sub(1)) {
            ctx.painter.fill_rect(
                self.place_visual(Rect {
                    origin: r.origin,
                    size: Size {
                        width: t,
                        height: r.size.height,
                    },
                }),
                outline_paint,
            );
        }
        if outside(Some(row), Some(col + 1)) {
            ctx.painter.fill_rect(
                self.place_visual(Rect {
                    origin: CommittedPoint::new(r.origin.x + r.size.width - t, r.origin.y),
                    size: Size {
                        width: t,
                        height: r.size.height,
                    },
                }),
                outline_paint,
            );
        }
    }

    /// The cells' grid geometry at the live scroll (the
    /// one inverse and forward map; see [`SheetGrid`]).
    fn sheet_grid(&self) -> SheetGrid<'_> {
        let raw = self.scroll.offset_signal().get();
        SheetGrid {
            bands: self.bands(),
            offset: SpacePoint::<Content>::new(raw.x.max(0.0), raw.y.max(0.0)),
            frozen: self.frozen,
            rows: &self.rows,
            cols: &self.cols,
            spans: Some(sheet_spans(&self.model)),
        }
    }

    /// The BODY cell (a merged cell at its anchor) under the logical,
    /// widget-local `pos`, or `None` off the cells (headers / outside) —
    /// through the grid geometry's one inverse.
    fn cell_under(&self, pos: SpacePoint<Local>) -> Option<(usize, usize)> {
        let size = self
            .geometry_bounds
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
            .size;
        self.sheet_grid().local(size).cell_at_logical(pos.x, pos.y)
    }

    /// The body cell a DRAG pointer at logical, widget-local `pos` maps to,
    /// CLAMPED to the nearest visible cell (past the leading / top band the
    /// first track, past the trailing / bottom edge the last visible one) —
    /// the F1 drag-select companion of [`cell_under`](Self::cell_under), and
    /// the inverse the edge auto-scroll ([`AutoScrollCtx`]) re-runs each tick
    /// at the stepped offset. Through the grid geometry's one clamped
    /// inverse.
    fn cell_clamped(&self, pos: SpacePoint<Local>) -> (usize, usize) {
        let size = self
            .geometry_bounds
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
            .size;
        self.sheet_grid()
            .local(size)
            .cell_clamped_logical(pos.x, pos.y)
            .unwrap_or((0, 0))
    }

    /// Arm-or-disarm the edge auto-scroll driver for the current pointer during a
    /// latched drag (F1/F2). Called from the body/fill `MouseMove` arms AFTER the
    /// live extend: if `pos` overshoots the painted bounds, arm the repeating
    /// driver so the sheet keeps scrolling with NO further events; if it is back
    /// inside, disarm so the interval never fires while not auto-scrolling.
    fn update_autoscroll(&self, pos: SpacePoint<Local>) {
        let over = autoscroll_overshoot(
            self.geometry_bounds
                .local()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                .size,
            pos,
        );
        if over.x != 0.0 || over.y != 0.0 {
            self.arm_autoscroll();
        } else {
            self.disarm_autoscroll();
        }
    }

    /// Start (or revive) the repeating edge auto-scroll [`interval`]. First call
    /// lazily creates it against the current timer scope (the runtime pushes one
    /// in `dispatch_event`, so this must be reached from `Widget::handle`); later
    /// calls re-anchor via `set_period(Some(..))`, reviving a self-disabled timer.
    /// The action steps the shared state through [`AutoScrollCtx::step`] and
    /// self-disables (`set_period(None)`) the moment `step` reports it is done.
    fn arm_autoscroll(&self) {
        if let Some(handle) = self.autoscroll_timer.borrow().as_ref() {
            handle.set_period(Some(AUTOSCROLL_PERIOD));
            return;
        }
        let ctx = AutoScrollCtx {
            last_pointer: self.last_pointer.clone(),
            geometry_bounds: self.geometry_bounds.clone(),
            rows: self.rows.clone(),
            cols: self.cols.clone(),
            frozen: self.frozen,
            // Clone shares the SAME offset/content/viewport Signal cells (ARCH §4).
            scroll: self.scroll.clone(),
            mounted: self.mounted.get(),
            selection: self.selection.clone(),
            model: self.model.clone(),
            selection_prepare: self.selection_prepare.clone(),
            body_drag: self.body_drag.clone(),
            fill_drag: self.fill_drag.clone(),
            move_drag: self.move_drag.clone(),
            header_part: self.header_part.clone(),
            header_measure_cache: self.header_measure_cache.clone(),
            locale: self.locale.clone(),
        };
        let slot_weak: Weak<RefCell<Option<IntervalHandle>>> =
            Rc::downgrade(&self.autoscroll_timer);
        let handle = interval(AUTOSCROLL_PERIOD, move || {
            if !ctx.step() {
                // Self-disable through the back-patched handle (`set_period(None)`
                // touches only Cells on the timer entry — borrow-safe from inside
                // the firing action). Re-armed by the next overshooting MouseMove.
                if let Some(slot) = slot_weak.upgrade() {
                    if let Some(handle) = slot.borrow().as_ref() {
                        handle.set_period(None);
                    }
                }
            }
        });
        *self.autoscroll_timer.borrow_mut() = Some(handle);
    }

    /// Turn the auto-scroll driver OFF (handle kept, re-armable) — the pointer
    /// re-entered the body or the latch released. Idempotent; no-op if never armed.
    fn disarm_autoscroll(&self) {
        if let Some(handle) = self.autoscroll_timer.borrow().as_ref() {
            handle.set_period(None);
        }
    }

    /// Resolve which column a `MouseDown` at window-local `pos` clicked in the
    /// COLUMN-HEADER strip, or `None` if the press is not on the column-header
    /// band. The col-axis MIRROR of [`row_header_at`](Self::row_header_at) (F1).
    ///
    /// A column-header hit requires widget-local `y ∈ [0, COL_HEADER_HEIGHT)` and
    /// `x ≥ ROW_HEADER_WIDTH` (past the top-left corner). The pointer's
    /// content-space x is `(widget_local_x − ROW_HEADER_WIDTH) + offset.x` for a
    /// click over the scrolling body region (un-scrolled within the pinned
    /// frozen-col prefix), and [`AxisMetrics::index_at`] resolves the column.
    fn col_header_at(&self, pos: SpacePoint<Local>) -> Option<usize> {
        let bands = self.bands();
        let local_y = pos.y;
        if !(0.0..bands.col_height).contains(&local_y) {
            return None;
        }
        let local_x = pos.x;
        let viewport_x = local_x - bands.row_width;
        if viewport_x < 0.0 {
            // Over the top-left corner (above the row-header strip), not a column.
            return None;
        }
        let offset_x = self.scroll.offset_signal().get().x.max(0.0);
        let cols = self.cols.borrow();
        let pinned_col_w = cols.offset_of(self.frozen.cols);
        let content_x = if viewport_x < pinned_col_w {
            viewport_x
        } else {
            viewport_x + offset_x
        };
        Some(cols.index_at(content_x))
    }

    /// Page using committed viewport geometry and retain the active cell's
    /// screen position where frozen bands and sheet boundaries permit it.
    fn page_move(&self, horizontal: bool, forward: bool, extend: bool) {
        let viewport = self.scroll.viewport_size_signal().peek();
        let rows = self.rows.borrow();
        let cols = self.cols.borrow();
        let (axis, frozen, extent) = if horizontal {
            (&*cols, self.frozen.cols, viewport.width)
        } else {
            (&*rows, self.frozen.rows, viewport.height)
        };
        let mut selection = self.selection.peek();
        let from = selection.active();
        let source_index = if horizontal {
            from.col as usize
        } else {
            from.row as usize
        };
        let addr = CellAddr::new(from.row, from.col);
        let last = self.span_at(addr).map(span_last).unwrap_or(addr);
        let Some(row) = rows
            .next_visible(from.row as usize)
            .filter(|row| *row <= last.row as usize)
        else {
            return;
        };
        let Some(col) = cols
            .next_visible(from.col as usize)
            .filter(|col| *col <= last.col as usize)
        else {
            return;
        };
        let visible_origin = if horizontal { col } else { row };
        let Some(index) = openapp_grid::engine::page_target(
            axis,
            visible_origin,
            extent - axis.offset_of(frozen),
            forward,
        ) else {
            return;
        };
        let direction = match (horizontal, forward) {
            (true, true) => CellDirection::Right,
            (true, false) => CellDirection::Left,
            (false, true) => CellDirection::Down,
            (false, false) => CellDirection::Up,
        };
        let candidate = if horizontal {
            grid_cell(row, index)
        } else {
            grid_cell(index, col)
        };
        let mut target = resolve_merged(&self.model, candidate);
        if target == from && index != source_index {
            target = navigate_merged(&self.model, &rows, &cols, from, direction);
        }
        if let Some(resolve) = &self.cell_navigation {
            let Some(next) = resolve(target, SheetStep::Page(direction)) else {
                return;
            };
            if (next.row as usize) >= rows.count() || (next.col as usize) >= cols.count() {
                return;
            }
            target = resolve_merged(&self.model, next);
            if !self.cell_is_enabled(target)
                || !cell_has_visible_geometry(&self.model, &rows, &cols, target)
            {
                return;
            }
        }
        while !cell_has_visible_geometry(&self.model, &rows, &cols, target)
            || !self.cell_is_enabled(target)
        {
            let next = navigate_merged(&self.model, &rows, &cols, target, direction);
            if next == target {
                return;
            }
            target = next;
        }
        let target_index = if horizontal {
            target.col as usize
        } else {
            target.row as usize
        };
        let delta = axis.offset_of(target_index) - axis.offset_of(source_index);
        selection.move_active_to(target, extend);
        drop(rows);
        drop(cols);
        if !self.publish_selection(selection) {
            return;
        }
        let mut offset = self.scroll.offset_signal().peek();
        if horizontal {
            offset.x = (offset.x + delta).max(0.0);
        } else {
            offset.y = (offset.y + delta).max(0.0);
        }
        let viewport = self.scroll.viewport_size_signal().peek();
        if let Some(node) = self.mounted.get() {
            node.reveal_content(SpaceRect::<Content>::new(
                offset.x,
                offset.y,
                viewport.width,
                viewport.height,
            ));
        }
        self.follow_active();
    }

    /// Scroll-follow the active cell (the `TableView::scroll_row_into_view`
    /// parity, 2D + frozen-aware): nudge the shared scroll offset so the active
    /// cell's content band lies inside the visible BODY window. A cell inside a
    /// frozen prefix is always visible, so its axis never scrolls.
    fn follow_active(&self) {
        let active = self.selection.get().active();
        // w5-115 — the reveal's window is the controller's scroll viewport:
        // the body less the horizontal strip's band (a row revealed at the
        // bottom stops clear of the strip).
        let viewport = self.scroll.viewport_size_signal().peek();
        let (body_w, body_h) = (viewport.width, viewport.height);
        if body_w <= 0.0 || body_h <= 0.0 {
            return;
        }
        let rows = self.rows.borrow();
        let cols = self.cols.borrow();
        let first = resolve_merged(&self.model, active);
        let last = self
            .span_at(CellAddr::new(first.row, first.col))
            .map_or(CellAddr::new(first.row, first.col), span_last);
        let x0 = cols.offset_of(first.col as usize);
        let x1 = cols.offset_of(last.col as usize + 1);
        let y0 = rows.offset_of(first.row as usize);
        let y1 = rows.offset_of(last.row as usize + 1);
        let pinned_w = cols.offset_of(self.frozen.cols);
        let pinned_h = rows.offset_of(self.frozen.rows);
        // Keyboard navigation leads an oversized merged cell at its logical
        // start. Reveal only its leading viewport-sized slice: the general
        // scroll engine intentionally leaves an intersecting oversized rect
        // alone, which would strand the active anchor near the trailing edge.
        let x1 = x1.min(x0 + (body_w - pinned_w).max(0.0));
        let y1 = y1.min(y0 + (body_h - pinned_h).max(0.0));
        // w7-15b — through the engine: per axis, the cell's band widened by
        // the frozen prefix it must clear (`x0 - pinned_w .. x1`), or — for a
        // cell inside the frozen prefix, always visible — the whole content
        // span, which no reveal moves. Every enclosing viewport follows.
        let total = self.scroll.content_size_signal().peek();
        let (rx, rw) = if x0 >= pinned_w {
            ((x0 - pinned_w).max(0.0), x1 - (x0 - pinned_w).max(0.0))
        } else {
            (0.0, total.width.max(body_w))
        };
        let (ry, rh) = if y0 >= pinned_h {
            ((y0 - pinned_h).max(0.0), y1 - (y0 - pinned_h).max(0.0))
        } else {
            (0.0, total.height.max(body_h))
        };
        if let Some(node) = self.mounted.get() {
            node.reveal_content(SpaceRect::<Content>::new(rx, ry, rw, rh));
        }
    }

    /// Resolve which column's TRAILING divider a `MouseDown` at window-local
    /// `pos` grabbed, or `None` if the press is not on a column-header divider
    /// hot-zone.
    ///
    /// A divider hit requires the press to land in the column-header strip
    /// (widget-local `y ∈ [0, COL_HEADER_HEIGHT)`) and PAST the row-header corner
    /// (widget-local `x ≥ ROW_HEADER_WIDTH`). The pointer's content-space x is
    /// `content_x = (widget_local_x − ROW_HEADER_WIDTH) + offset.x` for a press
    /// over the scrolling body region, or the un-scrolled `widget_local_x −
    /// ROW_HEADER_WIDTH` when it falls within the pinned frozen-col prefix. The
    /// column whose trailing edge (`cols.offset_of(col + 1)`) sits within
    /// [`DIVIDER_HIT_HALF_WIDTH`] of `content_x` is the resize target — so a
    /// press exactly on column `C`'s trailing edge resolves to `C` (never the
    /// off-by-one `C + 1`).
    fn divider_col_at(&self, pos: SpacePoint<Local>) -> Option<u32> {
        let bands = self.bands();
        let local_y = pos.y;
        if !(0.0..bands.col_height).contains(&local_y) {
            return None;
        }
        let local_x = pos.x;
        let viewport_x = local_x - bands.row_width;
        if viewport_x < 0.0 {
            // Over the top-left corner (above the row-header strip), not a column.
            return None;
        }
        let offset_x = self.scroll.offset_signal().get().x.max(0.0);
        let cols = self.cols.borrow();
        let pinned_col_w = cols.offset_of(self.frozen.cols);
        // A press within the pinned frozen-col prefix reads un-scrolled content x;
        // past it, add the horizontal scroll (the `body` window mapping).
        let content_x = if viewport_x < pinned_col_w {
            viewport_x
        } else {
            viewport_x + offset_x
        };

        // The column under the pointer, then the candidate trailing edges: its
        // OWN trailing edge, and (for a press just right of a boundary) the
        // trailing edge of the previous column.
        let idx = cols.index_at(content_x);
        let trailing = cols.offset_of(idx + 1);
        if (content_x - trailing).abs() <= DIVIDER_HIT_HALF_WIDTH {
            return Some(idx as u32);
        }
        if idx > 0 {
            let prev_trailing = cols.offset_of(idx);
            if (content_x - prev_trailing).abs() <= DIVIDER_HIT_HALF_WIDTH {
                return cols.previous_visible(idx - 1).map(|i| i as u32);
            }
        }
        None
    }

    /// Resolve which row's TRAILING (bottom) divider a `MouseDown` at window-local
    /// `pos` grabbed, or `None` if the press is not on a ROW-HEADER divider
    /// hot-zone. The row-axis MIRROR of [`divider_col_at`](Self::divider_col_at)
    /// (V02-D).
    ///
    /// A divider hit requires the press to land in the row-header strip
    /// (widget-local `x ∈ [0, ROW_HEADER_WIDTH)`) and PAST the column-header corner
    /// (widget-local `y ≥ COL_HEADER_HEIGHT`). The pointer's content-space y is
    /// `content_y = (widget_local_y − COL_HEADER_HEIGHT) + offset.y` for a press
    /// over the scrolling body region, or the un-scrolled `widget_local_y −
    /// COL_HEADER_HEIGHT` when it falls within the pinned frozen-row prefix. The
    /// row whose trailing edge (`rows.offset_of(row + 1)`) sits within
    /// [`DIVIDER_HIT_HALF_WIDTH`] of `content_y` is the resize target — so a press
    /// exactly on row `R`'s trailing edge resolves to `R` (never the off-by-one
    /// `R + 1`), with the previous-row disambiguation for a press just below a
    /// boundary.
    fn divider_row_at(&self, pos: SpacePoint<Local>) -> Option<u32> {
        let bands = self.bands();
        let local_x = pos.x;
        if !(0.0..bands.row_width).contains(&local_x) {
            return None;
        }
        let local_y = pos.y;
        let viewport_y = local_y - bands.col_height;
        if viewport_y < 0.0 {
            // Over the top-left corner (above the row-header strip), not a row.
            return None;
        }
        let offset_y = self.scroll.offset_signal().get().y.max(0.0);
        let rows = self.rows.borrow();
        let pinned_row_h = rows.offset_of(self.frozen.rows);
        // A press within the pinned frozen-row prefix reads un-scrolled content y;
        // past it, add the vertical scroll (the `body` window mapping).
        let content_y = if viewport_y < pinned_row_h {
            viewport_y
        } else {
            viewport_y + offset_y
        };

        // The row under the pointer, then the candidate trailing edges: its OWN
        // trailing edge, and (for a press just below a boundary) the trailing edge
        // of the previous row.
        let idx = rows.index_at(content_y);
        let trailing = rows.offset_of(idx + 1);
        if (content_y - trailing).abs() <= DIVIDER_HIT_HALF_WIDTH {
            return Some(idx as u32);
        }
        if idx > 0 {
            let prev_trailing = rows.offset_of(idx);
            if (content_y - prev_trailing).abs() <= DIVIDER_HIT_HALF_WIDTH {
                return rows.previous_visible(idx - 1).map(|i| i as u32);
            }
        }
        None
    }

    /// Resolve which row a `MouseDown` at window-local `pos` clicked in the
    /// ROW-HEADER strip, or `None` if the press is not on the row-header band.
    ///
    /// A row-header hit requires widget-local `x ∈ [0, ROW_HEADER_WIDTH)` and
    /// `y ≥ COL_HEADER_HEIGHT` (below the column-header strip). The pointer's
    /// content-space y is `(widget_local_y − COL_HEADER_HEIGHT) + offset.y` for a
    /// click over the scrolling body region (un-scrolled within the pinned
    /// frozen-row prefix), and [`AxisMetrics::index_at`] resolves the row.
    fn row_header_at(&self, pos: SpacePoint<Local>) -> Option<usize> {
        let bands = self.bands();
        let local_x = pos.x;
        if !(0.0..bands.row_width).contains(&local_x) {
            return None;
        }
        let local_y = pos.y;
        let viewport_y = local_y - bands.col_height;
        if viewport_y < 0.0 {
            // Over the top-left corner (left of the column-header strip).
            return None;
        }
        let offset_y = self.scroll.offset_signal().get().y.max(0.0);
        let rows = self.rows.borrow();
        let pinned_row_h = rows.offset_of(self.frozen.rows);
        let content_y = if viewport_y < pinned_row_h {
            viewport_y
        } else {
            viewport_y + offset_y
        };
        Some(rows.index_at(content_y))
    }

    /// Paint the column-letter labels + the inter-column separator hairlines for
    /// one horizontal SEGMENT of the column-header strip — the pinned frozen
    /// columns (called with `x_offset == 0`, clipped to the pinned prefix) or
    /// the scrolling body columns (called with `x_offset == offset.x`, clipped
    /// past the prefix). The label x is `content_origin_x + cell_rect(0,
    /// col).x − x_offset` — the SAME placement the cell quadrants use (a pinned
    /// column's header stays put; a body column's header scroll-translates),
    /// so header and cell can never drift, and a column resize (which mutates
    /// the shared `cols` axis) moves both together. Each label is CENTERED in
    /// its column via the paragraph's own intrinsic width.
    #[allow(clippy::too_many_arguments)]
    fn paint_col_header_segment(
        &self,
        ctx: &mut PaintCtx<'_>,
        window: &GridWindow<'_>,
        cols: Range<usize>,
        content_origin_x: f32,
        strip_top: f32,
        x_offset: f32,
        clip: Rect,
        header: &CellBox,
        rule: &GridRule,
    ) {
        let bands = self.bands();
        if cols.is_empty() || clip.size.width <= 0.0 {
            return;
        }
        ctx.painter.save();
        ctx.painter.clip_rect(self.place_visual(clip));
        let damage = ctx.repaint_rects(self.place_visual(clip));
        for col in self.cols.borrow().visible_indices(cols) {
            let cr = window.cell_rect(0, col);
            let x_left = content_origin_x + cr.origin.x - x_offset;
            let w = cr.size.width;
            // The header cell's box (w5-65; stock: none), under its separator.
            let cell_rect = Rect::new(x_left, strip_top, w, bands.col_height);
            if !header_in_damage(self.place_visual(cell_rect), &damage) {
                continue;
            }
            header.paint(ctx, self.place_visual(cell_rect));
            // Trailing (right-edge) separator, inside the boundary so the clip
            // keeps it in this segment (mirrors the body cell gridline).
            ctx.painter.fill_rect(
                self.place_visual(rule.vertical(x_left + w, strip_top, bands.col_height)),
                &rule.paint,
            );
            // Centered column-letter label.
            let label = column_label(col as u32);
            let paragraph = self.header_paragraph(&ctx.theme, ctx.direction, &label, header.ink);
            let origin = paragraph.origin_in(
                self.place_visual(
                    openapp_geo::ContentInsets::new(header.padding).content_rect(cell_rect),
                ),
                TextBox::CapBand,
                Alignment::Center,
            );
            ctx.painter.save();
            ctx.painter.clip_rect(self.place_visual(Rect::new(
                x_left,
                strip_top,
                w,
                bands.col_height,
            )));
            ctx.painter.draw_paragraph(&*paragraph, origin);
            ctx.painter.restore();
        }
        ctx.painter.restore();
    }

    /// Paint the 1-based row-number labels + inter-row separator hairlines for
    /// one vertical SEGMENT of the row-header strip — the pinned frozen rows
    /// (`y_offset == 0`) or the scrolling body rows (`y_offset == offset.y`).
    /// The row-header twin of [`paint_col_header_segment`](Self::paint_col_header_segment):
    /// the label y is `content_origin_y + cell_rect(row, 0).y − y_offset`, the
    /// SAME placement the cell quadrants use, so a pinned row's number stays put
    /// while body numbers scroll-translate to match the visible window (row 100
    /// visible ⇒ the band shows `101`, not `1`).
    #[allow(clippy::too_many_arguments)]
    fn paint_row_header_segment(
        &self,
        ctx: &mut PaintCtx<'_>,
        window: &GridWindow<'_>,
        rows: Range<usize>,
        strip_left: f32,
        content_origin_y: f32,
        y_offset: f32,
        clip: Rect,
        header: &CellBox,
        rule: &GridRule,
    ) {
        let bands = self.bands();
        if rows.is_empty() || clip.size.height <= 0.0 {
            return;
        }
        ctx.painter.save();
        ctx.painter.clip_rect(self.place_visual(clip));
        let damage = ctx.repaint_rects(self.place_visual(clip));
        for row in self.rows.borrow().visible_indices(rows) {
            let cr = window.cell_rect(row, 0);
            let y_top = content_origin_y + cr.origin.y - y_offset;
            let h = cr.size.height;
            // The header cell's box (w5-65; stock: none), under its separator.
            let cell_rect = Rect::new(strip_left, y_top, bands.row_width, h);
            if !header_in_damage(self.place_visual(cell_rect), &damage) {
                continue;
            }
            header.paint(ctx, self.place_visual(cell_rect));
            // Trailing (bottom-edge) separator, inside the boundary.
            ctx.painter.fill_rect(
                self.place_visual(rule.horizontal(strip_left, y_top + h, bands.row_width)),
                &rule.paint,
            );
            // Centered 1-based row number, in the sheet's locale's digits, no
            // grouping (card `w7-05`).
            let label = openapp_i18n::format::value(
                &openapp_i18n::format::Value::integer(row as i128 + 1, false),
                &crate::numeric_domain::format_locale(&self.locale),
            );
            let paragraph = self.header_paragraph(&ctx.theme, ctx.direction, &label, header.ink);
            let origin = paragraph.origin_in(
                self.place_visual(
                    openapp_geo::ContentInsets::new(header.padding).content_rect(cell_rect),
                ),
                TextBox::CapBand,
                Alignment::Center,
            );
            ctx.painter.save();
            ctx.painter.clip_rect(self.place_visual(Rect::new(
                strip_left,
                y_top,
                bands.row_width,
                h,
            )));
            ctx.painter.draw_paragraph(&*paragraph, origin);
            ctx.painter.restore();
        }
        ctx.painter.restore();
    }

    /// **Build the accessibility Grid subtree the
    /// VISIBLE window publishes.** An [`openapp_a11y::AxRole::Grid`] container
    /// over one [`openapp_a11y::AxRole::Row`] per visible row — a leading
    /// COLUMN-HEADER row of [`openapp_a11y::AxRole::ColumnHeader`] items (the
    /// spreadsheet column letters) then the data rows — each row parenting its
    /// cells as an [`openapp_a11y::AxItemCollection`] of
    /// [`openapp_a11y::AxRole::Cell`] items.
    ///
    /// The window is the SAME frozen 4-quadrant split the paint uses
    /// ([`GridWindow::compute_with_frozen`]), so the published cells match the
    /// painted cells exactly:
    ///
    /// - **ABSOLUTE model indices** — a cell carries `row_index` / `col_index`
    ///   and `position_in_set = col + 1` / `size_of_set = total_cols`; each Row
    ///   carries `position_in_set = row + 1` / `size_of_set = total_rows`. A
    ///   virtualized window at row 200 therefore announces "201 of `total_rows`",
    ///   never "1 of a handful".
    /// - **name from the FORMATTED cell value** — an occupied
    ///   [`CellContent::Value`] cell's name is the per-column
    ///   [`column_formatter`](Self::column_formatter) render (the PAINTED
    ///   string), not the raw [`CellValue`]; an absent / non-`Value` cell is
    ///   unnamed.
    /// - **REAL per-cell geometry** — each item's widget-local `rect` is the
    ///   SAME [`GridWindow::cell_rect`] the cells fill, shifted by the header
    ///   insets and the frozen offset (pinned frozen columns/rows keep
    ///   `offset == 0`; body columns/rows scroll-translate). The macOS AX cursor
    ///   SKIPS a frameless item, so this is the point of the whole publisher.
    ///
    /// The four quadrants partition the visible cells with NO overlap, so
    /// iterating the frozen prefix (`0..frozen`) then the body window yields each
    /// visible `(row, col)` EXACTLY once — no duplicate/missing rows across the
    /// frozen quadrants. Before the first paint (or a degenerate 0-area box) the
    /// grid publishes with no rows (honest frameless).
    fn visible_ax_grid(&self) -> openapp_a11y::AxGrid {
        let bands = self.bands();
        let selection = self.selection.get();
        let rows = self.rows.borrow();
        let total_rows = rows.count();
        let cols = self.cols.borrow();
        let total_cols = cols.count();
        let bounds = self.geometry_bounds.peek().unwrap_or_default();
        // Not painted yet / degenerate box → the honest empty (frameless) grid.
        if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
            return crate::collection_a11y::grid(total_rows, Vec::new());
        }
        let raw_offset = self.scroll.offset_signal().get();
        let offset = Point::new(raw_offset.x.max(0.0), raw_offset.y.max(0.0));
        let prepared = self.prepared_grid.borrow();
        let Some(geometry) = prepared.as_ref() else {
            return crate::collection_a11y::grid(total_rows, Vec::new());
        };
        let layout = &geometry.layout;
        let window = GridWindow::from_axes(&rows, &cols);

        // Visible rows/cols, ascending + disjoint: the frozen prefix
        // (`0..frozen`) then the scrolling body window. The four quadrants
        // partition the visible cells (body ranges start PAST the frozen prefix),
        // so this lists each visible track once.
        let visible_rows: Vec<usize> = rows
            .visible_indices(layout.frozen_row.rows.clone())
            .chain(rows.visible_indices(layout.body.rows.clone()))
            .collect();
        let visible_cols: Vec<usize> = cols
            .visible_indices(layout.frozen_col.cols.clone())
            .chain(cols.visible_indices(layout.body.cols.clone()))
            .collect();

        // Widget-local cell rect `[x, y, w, h]`, mirroring the paint placement:
        // content origin = `(ROW_HEADER_WIDTH, COL_HEADER_HEIGHT)`; frozen
        // cols/rows pin (offset 0), body cols/rows scroll-translate.
        let cell_local = |row: usize, col: usize| -> [f32; 4] {
            let cr = window.cell_rect(row, col);
            let x_off = if col < self.frozen.cols {
                0.0
            } else {
                offset.x
            };
            let y_off = if row < self.frozen.rows {
                0.0
            } else {
                offset.y
            };
            let cell = SpaceRect::<Local>::new(
                bands.row_width + cr.origin.x - x_off,
                bands.col_height + cr.origin.y - y_off,
                cr.size.width,
                cr.size.height,
            );
            let visual = self.geometry_bounds.visual(
                self.geometry_bounds
                    .local()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG),
                cell,
            );
            // AX grid rectangles are physical placement relative to this owner.
            [
                visual.origin.x,
                visual.origin.y,
                visual.size.width,
                visual.size.height,
            ]
        };

        let mut rows_out: Vec<openapp_a11y::AxGridRow> = Vec::with_capacity(visible_rows.len() + 1);

        // ── Leading COLUMN-HEADER row — the spreadsheet column letters (A, B,
        //    …) as ColumnHeader items in the top strip. ────────────────────────
        let mut header_cells: Vec<openapp_a11y::AxItem> = Vec::with_capacity(visible_cols.len());
        for (slot, &col) in visible_cols.iter().enumerate() {
            let [x, _y, w, _h] = cell_local(0, col);
            header_cells.push(crate::collection_a11y::column_header(
                // Card `w6-05b3a` — a header's identity is its column (the
                // header row's key `usize::MAX`), so it keeps its node through
                // a scroll.
                openapp_widget::ax_key(&(usize::MAX, col)),
                slot,
                col,
                total_cols,
                Some(column_label(col as u32)),
                // The header sits in the top strip `[0, COL_HEADER_HEIGHT)` at
                // the column's x (pinned/translated exactly like the cell below).
                Some([x, 0.0, w, bands.col_height]),
            ));
        }
        // Heat 2 / U5-6: every row is keyed — the header row by
        // `ax_key(&usize::MAX)`, a data row by `ax_key(&row)` — so a row keeps
        // its node through a scroll.
        rows_out.push(crate::collection_a11y::grid_row(
            openapp_widget::ax_key(&usize::MAX),
            None,
            total_cols,
            header_cells,
        ));

        let mut data_rows = std::collections::BTreeMap::<usize, Vec<openapp_a11y::AxItem>>::new();
        let mut published = std::collections::HashSet::new();
        for &physical_row in &visible_rows {
            data_rows.entry(physical_row).or_default();
            for (slot, &physical_col) in visible_cols.iter().enumerate() {
                let physical = CellAddr::new(physical_row as u32, physical_col as u32);
                let span = self.span_at(physical);
                let addr = span.map_or(physical, |s| s.anchor);
                if !published.insert(addr) {
                    continue;
                }
                let (row, col) = (addr.row as usize, addr.col as usize);
                let mut name = match self.model.cell(addr) {
                    Some(CellContent::Value(value)) => {
                        let text = self.cell_display(&value);
                        (!text.is_empty()).then_some(text)
                    }
                    _ => None,
                };
                if let Some(label) = self.cell_presentation.as_ref().and_then(|project| {
                    project(&CellRef {
                        addr,
                        model: &self.model,
                    })
                    .note_label
                }) {
                    name = Some(match name {
                        Some(value) => format!("{value} · {label}"),
                        None => label.to_string(),
                    });
                }
                let cr = window.span_rect(&self.model, grid_cell(row, col));
                let last = span.map_or(addr, span_last);
                let local = {
                    // All AX targets cover only their visible pane fragments.
                    // Unmerged fringe cells also scroll behind frozen bands;
                    // their full rectangle's center can hit a different cell.
                    let mut union: Option<(f32, f32, f32, f32)> = None;
                    for (grid, band, shift) in [
                        (&layout.corner, layout.corner_band, layout.corner_offset),
                        (
                            &layout.frozen_row,
                            layout.frozen_row_band,
                            layout.frozen_row_offset,
                        ),
                        (
                            &layout.frozen_col,
                            layout.frozen_col_band,
                            layout.frozen_col_offset,
                        ),
                        (&layout.body, layout.body_band, layout.body_offset),
                    ] {
                        if grid.rows.is_empty()
                            || grid.cols.is_empty()
                            || row >= grid.rows.end
                            || (last.row as usize) < grid.rows.start
                            || col >= grid.cols.end
                            || (last.col as usize) < grid.cols.start
                        {
                            continue;
                        }
                        let left = (cr.origin.x - shift.x).max(band.origin.x);
                        let top = (cr.origin.y - shift.y).max(band.origin.y);
                        let right = (cr.origin.x + cr.size.width - shift.x)
                            .min(band.origin.x + band.size.width);
                        let bottom = (cr.origin.y + cr.size.height - shift.y)
                            .min(band.origin.y + band.size.height);
                        if left >= right || top >= bottom {
                            continue;
                        }
                        union = Some(union.map_or(
                            (left, top, right, bottom),
                            |(x0, y0, x1, y1)| {
                                (x0.min(left), y0.min(top), x1.max(right), y1.max(bottom))
                            },
                        ));
                    }
                    let Some((x0, y0, x1, y1)) = union else {
                        continue;
                    };
                    SpaceRect::<Local>::new(
                        bands.row_width + x0,
                        bands.col_height + y0,
                        x1 - x0,
                        y1 - y0,
                    )
                };
                let rect = self.geometry_bounds.visual(
                    self.geometry_bounds
                        .local()
                        .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG),
                    local,
                );
                // Card `w6-05b3b` (ruling F4) — a widget cell's identity is its
                // widget-cell key, its mounted row's: the grid cell parents
                // the mounted cell.
                let widget_key = match self.model.cell(CellAddr::new(row as u32, col as u32)) {
                    Some(CellContent::Widget(content)) => Some(WidgetCellKey {
                        addr: CellAddr::new(row as u32, col as u32),
                        content,
                    }),
                    _ => None,
                };
                let mut item = crate::collection_a11y::grid_cell(
                    widget_key.map_or_else(
                        || openapp_widget::ax_key(&(row, col)),
                        |key| openapp_widget::ax_key(&key),
                    ),
                    slot,
                    crate::collection_a11y::GridPlace {
                        row,
                        col,
                        col_count: total_cols,
                        span: span.map(|s| (s.rows as usize, s.cols as usize)),
                    },
                    name,
                    Some([
                        rect.origin.x,
                        rect.origin.y,
                        rect.size.width,
                        rect.size.height,
                    ]),
                );
                item.node.state.selected = self.cell_selected(&selection, grid_cell(row, col));
                item.node.state.disabled = !self.cell_is_enabled(grid_cell(row, col));
                data_rows.entry(row).or_default().push(item);
            }
        }
        for (row, items) in data_rows {
            rows_out.push(crate::collection_a11y::grid_row(
                openapp_widget::ax_key(&row),
                Some((row, total_rows)),
                total_cols,
                items,
            ));
        }

        crate::collection_a11y::grid(total_rows, rows_out)
    }
}

/// What every quadrant of one frame paints with: the axes'
/// window, the content origin, the resolved parts and the ONE selection
/// snapshot (a value copy; the quadrant loop holds no live borrow).
#[derive(Clone, Copy)]
struct QuadrantFrame<'f, 'w> {
    window: &'f GridWindow<'w>,
    content_origin: CommittedPoint,
    /// The cells' grid geometry over the paint bounds
    /// (logical; `place_visual` mirrors) and the bounds' origin it places at.
    grid: &'f openapp_widget::GridGeometry,
    origin: CommittedPoint,
    cell: &'f CellBox,
    rule: &'f GridRule,
    sel: &'f Selection2D,
    /// The cells' item surfaces (the sheet cell pack) and the cell pointer
    /// state, read once per frame.
    cell_looks: &'f openapp_widget::ItemSurfaces,
    pointer: &'f openapp_widget::ItemPointer<(usize, usize)>,
    outline_paint: &'f Paint,
    cut_range: Option<CellRect>,
}

impl Renderable for SheetView {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // A declared name is published on the grid: read it here (tracked) so
        // a change repaints and republishes the grid.
        let _ = self.ax.name.as_ref().map(|name| name.get());
        let _presentations = self.presentation_memo.paint();
        let _placed = self.placed_for_paint();
        let bands = self.resolve_bands(&ctx.theme);
        // ── (a) scroll offset + the CELL content region (bounds inset by the
        //    header strips) + its viewport in the axes' content-origin frame. ──
        // Read as the place of banded content: a scroll moves the bands'
        // pixels (`PaintCtx::scroll_band`) and repaints what that exposed.
        let raw_offset = ctx.band_offset(&self.scroll);
        let offset = openapp_geo::space::Point::new(raw_offset.x, raw_offset.y);
        let content_origin = sheet_content_rect(bounds, bands).origin;
        // ── (b) the FROZEN-PANE 4-quadrant split — the load-bearing paint site.
        //    GR2 owns the geometry: `compute_with_frozen` windows each quadrant
        //    (the `frozen_col` band with a zeroed horizontal offset → PINNED x,
        //    the `body` band scroll-translated). The widget owns only the PAINT
        //    split: it references BOTH the `frozen_col` quadrant AND the `body`
        //    quadrant below. A paint that reads ONLY `body` (or a single
        //    `compute` window) moves the frozen col-0 cell by `-offset.x` and
        //    re-REDs the pinned-vs-scrolled observable (AP#18). Each visible
        //    quadrant iterates its own bounded `rows × cols`, NEVER the address
        //    space, preserving the p7-7-50 virtualization. ─────────────────────
        // Borrow the (interior-mutable) row + column axes for the whole frame. A
        // divider drag mutates them between frames, never during paint.
        let rows = self.rows.borrow();
        let cols = self.cols.borrow();
        let prepared = self.prepared_grid.borrow();
        let Some(geometry) = prepared.as_ref() else {
            return;
        };
        let viewport = geometry.viewport;
        let layout = &geometry.layout;
        let window = GridWindow::from_axes(&rows, &cols);

        // Card w5-104 — no whole-sheet clip: the cells (the four quadrants) and
        // the fill handle paint inside `ctx.scrolled`, cut to the declared
        // body (below the column-header strip, beside the row-header strip);
        // the header segments cut themselves to their strips.

        let looks = self.frame_looks(ctx);

        // ── (c) header STRIPS — no band of their own (family 4, plan §11; see
        //    the ground note above). FT-10 paints the labels; the pointer path
        //    routes through the same strip geometry. ────────────────────────────

        // ── (d) the four quadrants. The frozen-col band paints PINNED (its
        //    `frozen_col_offset.x == 0`); the body paints scroll-translated. All
        //    four share one code path; empty quadrants (e.g. `Frozen { 0, 0 }`
        //    has empty corner/frozen bands) paint nothing, so a no-freeze sheet
        //    is identical to the single-window path. ──────────────────────────
        let grid = SheetGrid {
            bands,
            offset: SpacePoint::<Content>::new(offset.x, offset.y),
            frozen: self.frozen,
            rows: &self.rows,
            cols: &self.cols,
            spans: Some(sheet_spans(&self.model)),
        }
        .over(bounds, false);
        let pointer = self.cell_pointer.peek();
        let frame = QuadrantFrame {
            window: &window,
            content_origin,
            grid: &grid,
            origin: bounds.origin,
            cell: &looks.cell,
            rule: &looks.rule,
            sel: &looks.sel,
            cell_looks: &looks.cell_looks,
            pointer: &pointer,
            outline_paint: &looks.outline_paint,
            cut_range: self.cut_range.get(),
        };
        self.paint_quadrants(ctx, bounds, &frame, layout);
        // The axes are read here, once per frame; the strips and the frame
        // rules take the extents, never a second borrow.
        let strips = HeaderStrips {
            bands,
            viewport,
            offset,
            pinned_col_w: cols.offset_of(self.frozen.cols),
            pinned_row_h: rows.offset_of(self.frozen.rows),
        };
        self.paint_header_labels(ctx, bounds, &frame, layout, &looks.header, strips);
        self.paint_frame_rules(ctx, bounds, &frame, rows.total_extent(), offset);
        self.paint_fill_handle(ctx, bounds, &frame);
        self.paint_move_preview(ctx, &looks.outline_paint);

        // Grid navigation owns the whole-sheet keyboard focus indicator.
        // A live editor owns its cell frame instead; focus-within must not
        // leave a second, competing ring around the entire worksheet.
        if self.cell_edit.editing_cell().get().is_none() {
            let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
            let (ring, _) = crate::pseudo_state_paint::default_focus_ring(psr, ctx.app_theme());
            openapp_widget::paint_outline_ring(ctx, bounds, 0.0, ring.inside());
        }
    }
}

/// The frame's resolved looks (one per paint).
struct SheetFrameLooks {
    cell: CellBox,
    header: CellBox,
    rule: GridRule,
    sel: Selection2D,
    /// The cells' item surfaces (`paint_item` resolves).
    cell_looks: openapp_widget::ItemSurfaces,
    outline_paint: Paint,
}

/// The header strips' frame extents (read from the axes once).
#[derive(Clone, Copy)]
struct HeaderStrips {
    bands: HeaderBands,
    viewport: SpaceRect<Local>,
    offset: Point,
    pinned_col_w: f32,
    pinned_row_h: f32,
}

// Card `w3-28b` — the layers `Renderable::paint` runs, in order.
impl SheetView {
    /// The frame's looks, resolved ONCE per paint: the three
    /// parts over their stock looks, the ONE selection snapshot (a value copy:
    /// the paint subscribes to the selection here and the quadrants hold no
    /// live borrow), the selected cell's item surface and the outline paint.
    fn frame_looks(&self, ctx: &PaintCtx<'_>) -> SheetFrameLooks {
        let fg = ctx.theme.ink(ctx.app_theme());
        // w5-65 — the three parts, resolved once per frame over their stock
        // looks: the cells on the `surface` role in the inherited ink with
        // `defaults::sheet_cell_padding`; the header cells with no ground; the
        // gridlines in the rule role at 1 px.
        let cell = CellBox::resolve(
            &self.cell_part,
            openapp_style::ColorRole::Surface,
            fg,
            openapp_style::defaults::sheet_cell_padding(&ctx.theme.spacing),
            ctx,
        );
        *self.measure_context.borrow_mut() = (ctx.theme.clone(), ctx.direction, cell.padding);
        let header = CellBox::resolve(
            &self.header_part,
            openapp_style::Background::TRANSPARENT,
            fg,
            openapp_geo::Insets::ZERO,
            ctx,
        );
        // The header strips paint NO ground of their own (styleable-adoption
        // family 4, plan §11): the host's ground shows through them, so the
        // chrome reads apart from the cell surface on whatever it sits on. They
        // used to fill the cascaded ground — the PAGE, even inside a surface
        // panel.
        // Grid separators use the theme rule role, independent of cell text ink.
        let rule = GridRule {
            paint: Paint::Solid(self.grid_rule_part.resolve_color(
                openapp_style::defaults::rule(ctx.app_theme()),
                ctx.app_theme(),
            )),
            thickness: self.grid_rule_part.resolve_thickness(GRIDLINE_THICKNESS),
            inset: self.grid_rule_part.resolve_inset(0.0),
        };
        // Selection paint state — one snapshot per frame (the RefCell is
        // event-mutated only; paint takes a value copy so the quadrant loop
        // holds no live borrow), the selected cell's resolved surface, and the
        // theme-primary active outline.
        let sel_snapshot = self.selection.get();
        // w5-70 — a selected cell is an ITEM this host paints: its surface is
        // resolved through the collection family's ONE item door
        // (`ItemSurfaces::resolve`) over the sheet cell pack, never a fill the
        // sheet mixes itself. The pack's `selected` look is deliberately
        // LIGHTER than the text selection (owner ruling 2026-08-03): a text
        // highlight covers a thin run, a sheet range covers whole cells. Card
        // `w3-03`: both are the `selection` role — the cell at its own alpha,
        // the active-cell outline the role opaque. SheetView declares no slots
        // of its own (not `Styleable` today), and the cell pack has no rung a
        // live host bit selects (cells carry no pointer state), so no bit is
        // read — reading them would subscribe this paint to every hover flip
        // for nothing. A pack that grows such a rung passes the host's bits
        // here, like every item host.
        let cell_looks = openapp_widget::ItemSurfaces::resolve(
            &ctx.theme,
            &openapp_style::StyleSlots::default(),
            &openapp_style::defaults::sheet_cell_slots(ctx.app_theme()),
            openapp_style::AccessibilityPreferences::default(),
            openapp_style::PseudoStates::default(),
        );
        let outline_paint = Paint::Solid(ctx.app_theme().selection);
        SheetFrameLooks {
            cell,
            header,
            rule,
            sel: sel_snapshot,
            cell_looks,
            outline_paint,
        }
    }

    // Selection of any covered member selects the single merged cell. This
    // remains rectangle algebra: even a million-row span is not enumerated.
    fn cell_selected(&self, sel: &Selection2D, cell: GridCell) -> bool {
        cell_selected_in(&self.model, sel, cell)
    }

    /// ── (d) the four quadrants. The frozen-col band paints PINNED (its
    ///    `frozen_col_offset.x == 0`); the body paints scroll-translated. All
    ///    four share one code path; empty quadrants (e.g. `Frozen { 0, 0 }`
    ///    has empty corner/frozen bands) paint nothing, so a no-freeze sheet
    ///    is identical to the single-window path. ──────────────────────────
    ///
    /// OWNS the body clip (`ctx.scrolled`) the four quadrants
    /// paint inside, in the order corner, frozen row, frozen column, body.
    fn paint_quadrants(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect,
        frame: &QuadrantFrame<'_, '_>,
        layout: &FrozenLayout,
    ) {
        ctx.scrolled(&self.scroll, bounds, |ctx| {
            // Each quadrant is a band of its own: it follows the offset on
            // the axes it is not frozen on.
            let origin = frame.content_origin;
            for (index, follows, grid, band) in [
                (0, (false, false), &layout.corner, layout.corner_band),
                (1, (true, false), &layout.frozen_row, layout.frozen_row_band),
                (2, (false, true), &layout.frozen_col, layout.frozen_col_band),
                (3, (true, true), &layout.body, layout.body_band),
            ] {
                let clip = Rect {
                    origin: CommittedPoint::new(origin.x + band.origin.x, origin.y + band.origin.y),
                    size: band.size,
                };
                self.banded(ctx, index, follows, clip, |ctx| {
                    self.paint_quadrant(ctx, frame, grid, band);
                });
            }
            self.paint_spans(ctx, frame, layout);
        });
    }

    /// Run `paint` as the scroll band `index` of this sheet, cut to `clip`
    /// (logical; mirrored here). `follows` says on which axes its content
    /// moves with the scroll offset. An empty clip is no band and paints
    /// nothing.
    fn banded(
        &self,
        ctx: &mut PaintCtx<'_>,
        index: u8,
        follows: (bool, bool),
        clip: Rect,
        paint: impl FnOnce(&mut PaintCtx<'_>),
    ) {
        if clip.size.width <= 0.0 || clip.size.height <= 0.0 {
            return;
        }
        // Mirrored content moves with the horizontal offset, not against it.
        let across = if ctx.direction.is_rtl() { 1 } else { -1 };
        let motion = (
            if follows.0 { across } else { 0 },
            if follows.1 { -1 } else { 0 },
        );
        ctx.scroll_band(&self.scroll, index, motion, self.place_visual(clip), paint);
    }

    // Retained Sniff merged-cell owner, extended with the same presentation
    // and native paragraph primitives used by ordinary cells.
    fn paint_spans(
        &self,
        ctx: &mut PaintCtx<'_>,
        frame: &QuadrantFrame<'_, '_>,
        layout: &FrozenLayout,
    ) {
        // Everything here is drawn for a merged cell.
        if !self.may_merge() {
            return;
        }
        let quadrants = [
            (&layout.corner, layout.corner_band, layout.corner_offset),
            (
                &layout.frozen_row,
                layout.frozen_row_band,
                layout.frozen_row_offset,
            ),
            (
                &layout.frozen_col,
                layout.frozen_col_band,
                layout.frozen_col_offset,
            ),
            (&layout.body, layout.body_band, layout.body_offset),
        ];
        let mut anchors = std::collections::BTreeSet::new();
        for (grid, _, _) in &quadrants {
            for row in self.rows.borrow().visible_indices(grid.rows.clone()) {
                for col in self.cols.borrow().visible_indices(grid.cols.clone()) {
                    if let Some(span) = self.span_at(CellAddr::new(row as u32, col as u32)) {
                        anchors.insert((span.anchor.row as usize, span.anchor.col as usize));
                    }
                }
            }
        }
        for (row, col) in anchors {
            let rect = place_at(frame.origin, frame.grid.logical_cell_rect(row, col));
            // A span belongs only to its own quadrant bands. In particular, a
            // wholly scrolling span cannot bleed underneath unrelated frozen cells.
            let x0 = if col < self.frozen.cols {
                0.0
            } else {
                layout.body_band.origin.x
            };
            let y0 = if row < self.frozen.rows {
                0.0
            } else {
                layout.body_band.origin.y
            };
            let clip = Rect::new(
                frame.content_origin.x + x0,
                frame.content_origin.y + y0,
                (layout.body_band.origin.x + layout.body_band.size.width - x0).max(0.0),
                (layout.body_band.origin.y + layout.body_band.size.height - y0).max(0.0),
            );
            ctx.painter.save();
            ctx.painter.clip_rect(self.place_visual(clip));
            let selected = self.cell_selected(frame.sel, grid_cell(row, col));
            let addr = CellAddr::new(row as u32, col as u32);
            let look = self
                .cell_presentation
                .as_ref()
                .map(|project| {
                    project(&CellRef {
                        addr,
                        model: &self.model,
                    })
                })
                .unwrap_or_default();
            let borders = resolved_borders(
                self.cell_presentation.as_ref(),
                &self.model,
                &self.rows.borrow(),
                &self.cols.borrow(),
                addr,
                look.borders.as_deref(),
                self.may_merge(),
            );
            self.paint_cell_ground(ctx, frame, rect, clip, (row, col), selected, &look);
            if let Some(marker) = look.note_marker {
                ctx.painter.fill_rect(
                    self.place_visual(Rect::new(
                        rect.origin.x + rect.size.width - 7.,
                        rect.origin.y + 3.,
                        4.,
                        4.,
                    )),
                    &Paint::Solid(marker.resolve(ctx.app_theme())),
                );
            }
            self.paint_cell_action(
                ctx,
                addr,
                look.color
                    .map(|c| c.resolve(ctx.app_theme()))
                    .unwrap_or(frame.cell.ink),
            );
            // Preserve the single merged value/substrate owner across frozen
            // seams. Physical custom borders still visit each visible pane.
            for (grid, _, _) in &quadrants {
                self.paint_cell_borders(ctx, frame, grid, clip, addr, rect, &borders);
            }
            let editing = self.editing_addr() == Some(CellAddr::new(row as u32, col as u32));
            let active = frame.window.resolve_span(&self.model, frame.sel.active());
            if !editing {
                if let Some(text) = self.prepare_cell_text(ctx, frame, addr, rect, &look, &borders)
                {
                    self.paint_cell_text(ctx, &text, &look);
                }
                if active == (grid_cell(row, col)) {
                    self.paint_active_outline(ctx, rect, frame.outline_paint);
                }
            }
            ctx.painter.restore();
        }
        // One bounded perimeter traversal for all spans, rather than scanning
        // the visible window again for each selected anchor.
        for (grid, band, offset) in &quadrants {
            ctx.painter.save();
            ctx.painter.clip_rect(self.place_visual(Rect::new(
                frame.content_origin.x + band.origin.x,
                frame.content_origin.y + band.origin.y,
                band.size.width,
                band.size.height,
            )));
            for r in self.rows.borrow().visible_indices(grid.rows.clone()) {
                for c in self.cols.borrow().visible_indices(grid.cols.clone()) {
                    let Some(span) = self.span_at(CellAddr::new(r as u32, c as u32)) else {
                        continue;
                    };
                    let anchor = grid_cell(span.anchor.row as usize, span.anchor.col as usize);
                    let active = frame.window.resolve_span(&self.model, frame.sel.active());
                    if self.cell_selected(frame.sel, anchor)
                        && active != anchor
                        && self.editing_addr() != Some(span.anchor)
                    {
                        let track = frame.window.cell_rect(r, c);
                        let track = Rect::new(
                            frame.content_origin.x + track.origin.x - offset.x,
                            frame.content_origin.y + track.origin.y - offset.y,
                            track.size.width,
                            track.size.height,
                        );
                        self.paint_range_perimeter(
                            ctx,
                            frame.sel,
                            r,
                            c,
                            track,
                            frame.outline_paint,
                        );
                    }
                }
            }
            ctx.painter.restore();
        }
    }

    /// ── (e) HEADER LABELS + header-band gridlines (FT-10). The column-header
    ///    strip spans ALL columns along the top; the row-header strip spans
    ///    ALL rows down the left. Each splits into a PINNED segment (the
    ///    frozen prefix — `x/y_offset == 0`, so its labels stay put) and a
    ///    BODY segment (scroll-translated) — the same quadrant discipline as
    ///    the cells, reusing `window.cell_rect` for placement (no parallel
    ///    axis math). The pinned/body COLUMN ranges are exactly the frozen
    ///    split's `frozen_col.cols` (pinned) / `body.cols` (scrolling); the
    ///    ROW ranges are `frozen_row.rows` / `body.rows`. With `Frozen{0,0}`
    ///    the pinned ranges are empty and every header scroll-translates. ────
    fn paint_header_labels(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect,
        frame: &QuadrantFrame<'_, '_>,
        layout: &FrozenLayout,
        header: &CellBox,
        strips: HeaderStrips,
    ) {
        let QuadrantFrame {
            window,
            content_origin,
            rule,
            ..
        } = *frame;
        let HeaderStrips {
            bands,
            viewport,
            offset,
            pinned_col_w,
            pinned_row_h,
        } = strips;
        let col_strip_top = bounds.origin.y;
        let row_strip_left = bounds.origin.x;

        // Column headers — pinned segment (clipped to the pinned prefix).
        let clip = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(content_origin.x, col_strip_top),
            size: Size {
                width: pinned_col_w.min(viewport.size.width),
                height: bands.col_height,
            },
        };
        self.banded(ctx, 4, (false, false), clip, |ctx| {
            self.paint_col_header_segment(
                ctx,
                window,
                layout.frozen_col.cols.clone(),
                content_origin.x,
                col_strip_top,
                0.0,
                clip,
                header,
                rule,
            );
        });
        // Column headers — body segment (clipped past the pinned prefix).
        let clip = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(content_origin.x + pinned_col_w, col_strip_top),
            size: Size {
                width: (viewport.size.width - pinned_col_w).max(0.0),
                height: bands.col_height,
            },
        };
        self.banded(ctx, 5, (true, false), clip, |ctx| {
            self.paint_col_header_segment(
                ctx,
                window,
                layout.body.cols.clone(),
                content_origin.x,
                col_strip_top,
                offset.x,
                clip,
                header,
                rule,
            );
        });

        // Row headers — pinned segment.
        let clip = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(row_strip_left, content_origin.y),
            size: Size {
                width: bands.row_width,
                height: pinned_row_h.min(viewport.size.height),
            },
        };
        self.banded(ctx, 6, (false, false), clip, |ctx| {
            self.paint_row_header_segment(
                ctx,
                window,
                layout.frozen_row.rows.clone(),
                row_strip_left,
                content_origin.y,
                0.0,
                clip,
                header,
                rule,
            );
        });
        // Row headers — body segment.
        let clip = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(row_strip_left, content_origin.y + pinned_row_h),
            size: Size {
                width: bands.row_width,
                height: (viewport.size.height - pinned_row_h).max(0.0),
            },
        };
        self.banded(ctx, 7, (false, true), clip, |ctx| {
            self.paint_row_header_segment(
                ctx,
                window,
                layout.body.rows.clone(),
                row_strip_left,
                content_origin.y,
                offset.y,
                clip,
                header,
                rule,
            );
        });
    }

    /// ── (f) the leading FRAME + header/body separators: the top and left
    ///    grid edges the per-cell right/bottom hairlines leave undrawn. One
    ///    horizontal rule at the column-header / body seam (`content_origin.y`)
    ///    across the full width, and one vertical rule at the row-header /
    ///    body seam (`content_origin.x`) down to the last row's bottom edge
    ///    or the box's, whichever comes first: below the rows lies
    ///    the band a horizontal bar reserves (or any slack of an explicitly
    ///    sized box), and a gridline there would say "a row is here". ─────
    fn paint_frame_rules(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect,
        frame: &QuadrantFrame<'_, '_>,
        rows_extent: f32,
        offset: Point,
    ) {
        let QuadrantFrame {
            content_origin,
            rule,
            ..
        } = *frame;
        ctx.painter.fill_rect(
            self.place_visual(rule.horizontal(
                bounds.origin.x,
                content_origin.y,
                bounds.size.width,
            )),
            &rule.paint,
        );
        let rows_bottom =
            (content_origin.y + rows_extent - offset.y).min(bounds.origin.y + bounds.size.height);
        ctx.painter.fill_rect(
            self.place_visual(rule.vertical(
                content_origin.x,
                bounds.origin.y,
                (rows_bottom - bounds.origin.y).max(0.0),
            )),
            &rule.paint,
        );
    }

    /// ── (h) the FILL HANDLE (F2). When opted in + no edit live + a finite
    ///    selection, paint the theme-primary grip square at the selection's
    ///    bottom-right corner; while a fill drag is in flight (and the pointer
    ///    has left the source, so `target != source`), paint the live
    ///    target-range PREVIEW outline over the swept range. Both reuse the
    ///    SAME grid geometry the cells paint with (no parallel
    ///    axis math), cut to the declared body (a grip scrolled under a header
    ///    strip stays under it). `fill_source_bounding`
    ///    is the single gate the grip hit-test + crosshair cursor also read. ──
    fn paint_fill_handle(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect,
        frame: &QuadrantFrame<'_, '_>,
    ) {
        let QuadrantFrame {
            grid,
            origin,
            outline_paint,
            ..
        } = *frame;
        ctx.scrolled(&self.scroll, bounds, |ctx| {
            if let Some(source) = self.fill_source_bounding() {
                if let Some(drag) = self.fill_drag.get() {
                    if drag.target != drag.source {
                        let preview = Self::range_rect(grid, origin, drag.target);
                        let preview = self.place_visual(preview);
                        paint_outline(ctx, preview, FILL_PREVIEW_THICKNESS, outline_paint);
                    }
                }
                let corner = place_at(origin, grid.logical_cell_rect(source.r1, source.c1));
                ctx.painter
                    .fill_rect(self.place_visual(grip_square(corner)), outline_paint);
            }
        });
    }
}
impl openapp_widget::Sizable for SheetView {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders. A declared name names the sheet's grid
/// (the node an assistive technology reads as the sheet), not the neutral
/// anchor it hangs from; a declared role and `accessibility_hidden()` apply
/// to the anchor, and a hidden anchor takes the grid with it.
impl openapp_widget::Accessible for SheetView {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for SheetView {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        let mut anchor = self.ax.clone();
        anchor.name = None;
        anchor
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn geometry_uses_visible_rect(&self) -> bool {
        true
    }

    /// The grid is a scroll viewport the runtime drives, both axes.
    /// `Contain`: a sheet is its own scroll universe (the wheel over it never
    /// scrolls the page around it — its behaviour before the mechanism).
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if self.move_enabled && self.interaction_policy.is_none() {
            sheet_move::report_drag_move_without_policy();
        }
        mount.bind(
            &self.focus_target,
            Signal::new(mount.widget_id()).read_only(),
        );
        if self.auto_focus && self.selection_mode != SelectionMode::None {
            mount.initial_focus();
        }
        mount.scroll_viewport(
            openapp_widget::ScrollViewport::new(
                &self.scroll,
                openapp_widget::ScrollAxes::Both,
                openapp_widget::EdgePolicy::Contain,
            )
            // The scrolling body: the bounds minus the frozen headers — the
            // row header on the LEADING side, so the logical body mirrors
            // under RTL (w5-14c: the bar's strips lie in it).
            .viewport(|sheet: &Self, ctx, bounds| {
                sheet.place_visual(sheet_content_rect(bounds, sheet.resolve_bands(ctx.theme)))
            })
            // The axes' total extents (the pinned prefix cancels out of the
            // max, as in the autoscroll clamp).
            .extent(|sheet: &Self, _ctx, _bounds| {
                sheet.refresh_axis_metrics();
                Size {
                    width: sheet.cols.borrow().total_extent(),
                    height: sheet.rows.borrow().total_extent(),
                }
            })
            // w5-14c — the runtime paints the bar over the scrolling body
            // (below and beside the frozen headers) and owns its drag.
            .scrollbar(
                openapp_widget::ScrollbarKind::Interactive,
                openapp_widget::ScrollbarMode::Auto,
            ),
        );
        // Card `w6-05b3a` — the cells are ITEMS of a two-axis item host: the
        // runtime resolves the cell under the pointer through the one grid
        // geometry (ruling F2) and writes `cell_pointer`; a cell is no node
        // (ruling F1). A disabled cell takes no pointer.
        mount.item_host(
            openapp_widget::ItemHost::new(
                &self.cell_pointer,
                |sheet: &Self| -> Rc<dyn openapp_widget::RowKeys<(usize, usize)>> {
                    Rc::new(openapp_widget::GridKeys::new(
                        sheet.rows.borrow().count(),
                        sheet.cols.borrow().count(),
                    ))
                },
                |sheet: &Self, bounds| {
                    let rtl = sheet
                        .geometry_bounds
                        .direction()
                        .is_some_and(|d| d.is_rtl());
                    openapp_widget::ItemGeometry::Grid(sheet.sheet_grid().over(bounds, rtl))
                },
            )
            .enabled(|sheet: &Self, &(row, col)| sheet.cell_is_enabled(grid_cell(row, col))),
        );
        self.mounted.set(Some(mount.mounted_node()));
    }

    fn prepare_geometry(
        &self,
        _ctx: &openapp_widget::GeometryCtx<'_>,
        _bounds: SpaceRect<openapp_geo::space::Committed>,
    ) {
        // Normalize controlled/programmatic selections and editor commit
        // navigation before publishing geometry or accessibility for this frame.
        self.publish_selection(self.selection.get());
        let _ = self.resolve_bands(_ctx.theme);
        self.refresh_axis_metrics();
        let bounds = _bounds;
        // w5-14b — the extents are the declaration's (committed before this
        // preparation): the body viewport and the axes' total extents.
        let raw = _ctx.band_offset(&self.scroll);
        let offset = openapp_geo::space::Point::new(raw.x, raw.y);
        let viewport = SpaceRect::<Local>::new(
            0.0,
            0.0,
            sheet_content_rect(bounds, self.bands()).size.width,
            sheet_content_rect(bounds, self.bands()).size.height,
        );
        let mut layout = GridWindow::compute_with_frozen(
            &self.rows.borrow(),
            &self.cols.borrow(),
            viewport,
            offset,
            self.frozen,
        );
        // The addressable content and explicit outer bounds may be enormous.
        // Window every quadrant against the effective clip before any cell,
        // header, or accessibility enumeration. Prefix sums keep this O(log n).
        let content_origin = sheet_content_rect(bounds, self.bands()).origin;
        let visible = _ctx.visible_rect(bounds).map(|r| {
            let r = self
                .geometry_bounds
                .to_committed_visual_rect(self.geometry_bounds.visual(
                    self.geometry_bounds.to_local_rect(bounds),
                    self.geometry_bounds.to_local_rect(r),
                ));
            SpaceRect::<Local> {
                origin: SpacePoint::new(
                    r.origin.x - content_origin.x,
                    r.origin.y - content_origin.y,
                ),
                size: r.size,
            }
        });
        let clip_grid = |grid: &mut VisibleGrid, band: SpaceRect<Local>, applied: Point| {
            let Some(visible) = visible else {
                grid.rows = 0..0;
                grid.cols = 0..0;
                return;
            };
            // Intersect axes independently: a header can still be visible
            // when its body band has zero height/width.
            let x = band.origin.x.max(visible.origin.x);
            let y = band.origin.y.max(visible.origin.y);
            let right =
                (band.origin.x + band.size.width).min(visible.origin.x + visible.size.width);
            let bottom =
                (band.origin.y + band.size.height).min(visible.origin.y + visible.size.height);
            let clip = SpaceRect::<Local>::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0));
            let clipped = GridWindow::compute(
                &self.rows.borrow(),
                &self.cols.borrow(),
                clip,
                openapp_geo::space::Point::new(
                    clip.origin.x + applied.x,
                    clip.origin.y + applied.y,
                ),
            );
            grid.rows.start = grid.rows.start.max(clipped.rows.start).min(grid.rows.end);
            grid.rows.end = grid.rows.end.min(clipped.rows.end).max(grid.rows.start);
            grid.cols.start = grid.cols.start.max(clipped.cols.start).min(grid.cols.end);
            grid.cols.end = grid.cols.end.min(clipped.cols.end).max(grid.cols.start);
        };
        clip_grid(&mut layout.corner, layout.corner_band, layout.corner_offset);
        clip_grid(
            &mut layout.frozen_row,
            layout.frozen_row_band,
            layout.frozen_row_offset,
        );
        clip_grid(
            &mut layout.frozen_col,
            layout.frozen_col_band,
            layout.frozen_col_offset,
        );
        clip_grid(&mut layout.body, layout.body_band, layout.body_offset);
        let geometry = PreparedSheetGeometry { viewport, layout };
        if self.prepared_grid.borrow().as_ref() != Some(&geometry) {
            *self.prepared_grid.borrow_mut() = Some(geometry);
        }
        self.prepare_cell_action_regions();
        let _ = self.cell_edit.editing_cell().get();
        let anchor = self.prepared_editing_cell_rect();
        if self.edit_anchor.get() != anchor {
            self.edit_anchor.set(anchor);
        }
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn cancel_pointer_gesture(&self) {
        self.disarm_autoscroll();
        self.col_drag.set(None);
        self.row_drag.set(None);
        self.fill_drag.set_if_changed(None);
        self.cancel_move();
        self.body_drag.set(None);
    }

    fn capture(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers,
            ..
        } = event
        {
            let mut local = self.geometry_bounds.to_local(*pos);
            local.x = ctx.direction().leading_offset(
                self.geometry_bounds
                    .local()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                    .size
                    .width,
                local.x,
            );
            if let Some((row, col)) = self.cell_under(local) {
                // The painted fill grip is chrome above the cell content.
                if self.fill_grip_at(local) {
                    return self.on_press(ctx, &local, *modifiers);
                }
                self.commit_live_edit_no_nav();
                self.select_cell_for_press(grid_cell(row, col), *modifiers);
            }
        }
        EventResult::Ignored
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Events arrive in committed space; the grid controller and its drag /
        // autoscroll state use logical, widget-local coordinates throughout.
        // Localize exactly once through the owner, then numerically orient the
        // controller's scalar x relative to that same origin-zero Local frame.
        // This changes orientation, not the owner, origin, or space marker.
        let mut logical_event = self.geometry_bounds.localize(event);
        match &mut logical_event {
            UiEvent::MouseDown { pos, .. }
            | UiEvent::MouseMove { pos, .. }
            | UiEvent::MouseUp { pos, .. } => {
                pos.x = ctx.direction().leading_offset(
                    self.geometry_bounds
                        .local()
                        .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                        .size
                        .width,
                    pos.x,
                );
            }
            UiEvent::KeyDown { key, .. } => {
                *key = ctx.direction().horizontal_key(key);
            }
            _ => {}
        }
        if self.context_items.is_some() {
            if let UiEvent::MouseDown { pos, button, .. } = &logical_event
                && *button == MouseButton::Right
            {
                let UiEvent::MouseDown { pos: committed, .. } = event else {
                    unreachable!()
                };
                let point = ctx.to_window(*committed);
                return self.context_pointer(ctx, *pos, point);
            }
            if let UiEvent::KeyDown {
                key: Key::F10,
                modifiers,
                ..
            } = &logical_event
                && modifiers.shift
                && !modifiers.alt
                && !modifiers.accelerator_class()
            {
                return self.context_keyboard(ctx);
            }
        }
        let event = &logical_event;
        if let UiEvent::KeyDown {
            key,
            modifiers,
            repeat,
            ..
        } = event
        {
            if self.key_claim.peek().claims(key, modifiers) {
                ctx.apply_submit_focus(self.key_focus.peek());
                self.key_events.fire(openapp_widget::KeyEvent::new(
                    key.clone(),
                    *modifiers,
                    *repeat,
                ));
                return EventResult::Handled;
            }
        }
        if let UiEvent::KeyDown {
            key: Key::ArrowDown,
            modifiers,
            ..
        } = event
            && modifiers.alt
            && !modifiers.accelerator_class()
            && !modifiers.shift
        {
            let active = self.selection.peek().active();
            let addr = CellAddr::new(active.row, active.col);
            if self.action_for(addr).is_some() {
                self.activate_cell_action(addr);
                return EventResult::Handled;
            }
        }
        match event {
            UiEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers,
                ..
            } => {
                if ctx.bubbled_from().is_none() {
                    self.on_press(ctx, pos, *modifiers)
                } else {
                    EventResult::Ignored
                }
            }
            UiEvent::MouseMove { pos, modifiers } => self.on_pointer_move(pos, *modifiers),
            UiEvent::ModifiersChanged { modifiers } => {
                if self.update_move(self.last_pointer.get(), *modifiers) {
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            }
            UiEvent::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers,
            } => self.on_release(pos, *modifiers),
            // The grid is a declared scroll viewport (`MountCtx::scroll_viewport`,
            // `EdgePolicy::Contain`: a sheet is its own scroll universe). A LIVE editor
            // follows the scroll: the offset change re-runs `prepare_geometry` (it reads
            // the offset subscribing), which re-anchors `edit_anchor` BEFORE the
            // runtime's `anchor_grid_editors` in the same frame — the edit stays open.
            UiEvent::KeyDown { key, modifiers, .. } => self.on_key(ctx, key, *modifiers),
            // Printable text on a focused sheet with NO live edit BEGINS an edit
            // seeded from the typed character (Excel typing-starts-edit). While
            // an edit IS live the mounted editor is focused and consumes
            // TextInput, so this arm only fires pre-edit. Begins through the ONE
            // controller (the seeded buffer is the editor's initial content).
            UiEvent::TextInput { text } => self.on_text(text),
            _ => EventResult::Ignored,
        }
    }

    fn wants_tab(&self) -> bool {
        self.cell_navigation.is_some()
            || self.key_claim.peek().claims_plain(&Key::Tab)
            || range_navigation::is_range(&self.model, &self.selection.peek())
    }

    fn is_focusable(&self) -> bool {
        // KeyDown reaches the sheet when focused (the TableView idiom) — the
        // keyboard cursor is unreachable without it.
        true
    }

    fn pointer_gesture_cursor(&self) -> Option<CursorIcon> {
        self.move_drag.get().map(|drag| {
            if drag.mode.is_copy() {
                CursorIcon::Copy
            } else {
                CursorIcon::Move
            }
        })
    }

    /// **Resize-affordance cursor (V02-D, owner live-play round 2) — the
    /// `TableView` #21 cursor↔hit↔paint contract.** Advertise `Crosshair` over
    /// the F2 fill-grip hot-zone, `EwResize` over a COLUMN-header divider
    /// hot-zone, and `NsResize` over a ROW-header divider hot-zone; `None`
    /// everywhere else. Without this the divider drags + the fill grip (which the
    /// widget already routes) were humanly UNDISCOVERABLE — no visible affordance
    /// over the ~4px hot bands.
    ///
    /// Cursor and pointer handling query the same widget-local divider regions.
    fn cursor_icon(&self, local_pos: SpacePoint<Local>) -> Option<CursorIcon> {
        let local_pos = SpacePoint::<Local>::new(
            self.geometry_bounds
                .direction()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                .leading_offset(
                    self.geometry_bounds
                        .local()
                        .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                        .size
                        .width,
                    local_pos.x,
                ),
            local_pos.y,
        );
        if self.action_at(local_pos).is_some() {
            return Some(CursorIcon::Pointer);
        }
        // Fill-grip crosshair FIRST — the grip sits over the body (past the
        // header bands), so it never collides with the divider hot-zones, but the
        // Excel affordance is the drag-fill crosshair so it takes precedence.
        if self.fill_grip_at(local_pos) {
            return Some(CursorIcon::Crosshair);
        }
        if self.move_border_at(local_pos).is_some() {
            return Some(CursorIcon::Move);
        }
        if self.divider_col_at(local_pos).is_some() {
            return Some(CursorIcon::EwResize);
        }
        if self.divider_row_at(local_pos).is_some() {
            return Some(CursorIcon::NsResize);
        }
        None
    }

    /// A value cell is transient paint output — ZERO nodes per cell. A
    /// sheet with widget cells has
    /// its four quadrant nodes as children (its widget cells mount in them).
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.quadrants.iter().copied());
    }

    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        let Some(build) = self.widget_cells.clone() else {
            return;
        };
        let (pointer, selection, model, enabled) = (
            self.cell_pointer.clone(),
            self.selection.clone(),
            Rc::clone(&self.model),
            self.cell_enabled.clone(),
        );
        let state: openapp_widget::RowState<WidgetCellKey> = Rc::new(move |key: &WidgetCellKey| {
            let cell = grid_cell(key.addr.row as usize, key.addr.col as usize);
            let (hovered, active) = pointer
                .pointer_signal()
                .get()
                .of(&(cell.row as usize, cell.col as usize));
            {
                let mut sync_init = openapp_widget::ItemState::default();
                sync_init.hovered = hovered;
                sync_init.active = active;
                sync_init.selected = cell_selected_in(&model, &selection.get(), cell);
                sync_init.disabled = enabled.as_ref().is_some_and(|enabled| {
                    !enabled(&CellRef {
                        addr: key.addr,
                        model: &model,
                    })
                });
                sync_init
            }
        });
        let template: openapp_widget::RowTemplate<WidgetCellKey> =
            Rc::new(move |key: &WidgetCellKey, state| build(key.addr, key.content, state));
        let editing = self.cell_edit.editing_cell();
        for which in Quadrant::ALL {
            let scroll = self.scroll.clone();
            let (xs, ys) = which.scrolls();
            let quadrant = SheetQuadrant {
                sizing: openapp_widget::LayoutStyle::default(),
                which,
                rows: openapp_widget::ItemRows::new(),
                band: quadrant_band(
                    which,
                    Rc::clone(&self.model),
                    Rc::clone(&self.rows),
                    Rc::clone(&self.cols),
                    self.frozen,
                    self.scroll.clone(),
                    editing.clone(),
                ),
                translation: derived(move || {
                    let offset = scroll.offset_signal().get();
                    (
                        if xs { offset.x.max(0.0) } else { 0.0 },
                        if ys { offset.y.max(0.0) } else { 0.0 },
                    )
                }),
                axes: (Rc::clone(&self.rows), Rc::clone(&self.cols)),
                frozen: self.frozen,
                spans: sheet_spans(&self.model),
                state: Rc::clone(&state),
                template: Rc::clone(&template),
            };
            self.quadrants.push(arena.insert_dyn(Box::new(quadrant)).0);
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.quadrants.retain(|quadrant| *quadrant != id);
    }

    /// A sheet with widget cells is a STRUCTURAL container
    /// (its quadrants are its children), sized as the measured leaf it is
    /// ([`Self::measure_context`]); without widget cells it stays that leaf.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.widget_cells.as_ref().map(|_| {
            openapp_widget::TaffyStyleContribution::structural(
                openapp_widget::OwnSize::Measured,
                Vec::new(),
            )
        })
    }

    /// The sheet's box is its own measure; its quadrants never size it.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }

    /// The four quadrants on their bands of the cell body (below the column
    /// header, beside the row header — on the trailing side of it under RTL).
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        if self.quadrants.is_empty() {
            return None;
        }
        let bands = self.resolve_bands(cascade);
        let body = sheet_content_rect(
            SpaceRect::<Local>::new(0.0, 0.0, own_solved_size.width, own_solved_size.height),
            bands,
        );
        let pinned = (
            self.cols.borrow().offset_of(self.frozen.cols),
            self.rows.borrow().offset_of(self.frozen.rows),
        );
        let children = self
            .quadrants
            .iter()
            .zip(Quadrant::ALL)
            .map(|(id, which)| {
                let (x, y, w, h) = which.band(body.size, pinned);
                let x = body.origin.x + x;
                let x = if direction.is_rtl() {
                    own_solved_size.width - x - w
                } else {
                    x
                };
                openapp_widget::StructuralChildPlacement::visual(
                    *id,
                    openapp_geo::space::Rect::new(x, body.origin.y + y, w, h),
                    w <= 0.0 || h <= 0.0,
                )
            })
            .collect();
        Some(openapp_widget::StructuralPlacement::new(children).with_own_size(None))
    }

    fn type_name(&self) -> &'static str {
        "SheetView"
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// Preferred viewport only. Scroll-range calculations use the full axes'
    /// content extents; Sizable declarations are applied by the engine.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let preferred = self.preferred_viewport(self.resolve_bands(theme));
        let scroll = self.scroll.clone();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: width.map_or(preferred.width, |w| preferred.width.min(w.max(0.0))),
                    height: natural_height(preferred, &scroll),
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
            .with_first_baseline(None)
        }))
    }

    /// **A11Y-1 — the sheet's accessibility container node.** Compliance-by-
    /// default: `SheetView` publishes a structural container so its
    /// VISIBLE-window Grid → Row → Cell / ColumnHeader subtree
    /// ([`accessibility_grids`](Self::accessibility_grids)) realizes as live
    /// synthetic descendants under it — the publish engine parents that subtree
    /// under THIS node (which must exist for the grid to publish), and each
    /// per-cell widget-local `rect` composes against this node's committed
    /// window box. The `AxRole::Grid` container itself (carrying the honest full
    /// row count) + the Row/Cell/ColumnHeader items are the
    /// `accessibility_grids` payload; this node is their framed anchor, so it
    /// stays a neutral [`openapp_a11y::AxRole::Generic`] container rather than a
    /// second, redundant Grid.
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(
            AccessibilityNode::new(openapp_a11y::AxRole::Generic)
                .with_name(None)
                .with_value(None)
                .with_state(openapp_a11y::AxState::default()),
        )
    }

    /// **In-cell editor mount control (`V02-B2`) — the `V02-B1` runtime arena
    /// seam this widget declares its single live cell editor through.**
    ///
    /// A `SheetView` is a single arena LEAF (its `layout`/`paint` cannot insert
    /// an editor subtree), so the TextField-tier in-cell editor is mounted by
    /// the per-frame [`Runtime::reconcile_grid_editors`](openapp_widget::Runtime)
    /// reconcile off this control (the exact sibling of `as_modal_control`):
    ///
    /// - [`edit_token`](GridEditControl::edit_token) is the derived opaque `u64`
    ///   token (packing the live `editing_cell` `(row, col)`, `None` when no
    ///   edit) the runtime keys the mount on — `None → Some` mounts,
    ///   `Some(a) → Some(b)` retargets, `Some → None` unmounts + restores focus.
    ///   A `u64`, not the foreign `CellAddr`, crosses the boundary.
    /// - [`build_editor`](GridEditControl::build_editor) constructs the
    ///   `GridCellEditor` host over the SHARED controller / model / selection /
    ///   edit buffer — the host mounts a REAL [`TextField`](crate::TextField)
    ///   child bound to the buffer and commits/cancels through the SAME controller
    ///   (one edit path, the containment doctrine).
    /// - [`anchor`](GridEditControl::anchor) returns the last-painted editing
    ///   cell rect (force-pinned — valid even scrolled out), so the runtime
    ///   commits the editor host + its child's overlay bounds to the cell each
    ///   frame, and the grid-editor overlay pass paints/hit-tests them there.
    fn as_grid_edit_control(&self) -> Option<GridEditControl> {
        let controller = Rc::clone(&self.cell_edit);
        let model = self.shared_cell_writer();
        let selection = self.selection.clone();
        // V2 signals are owning handles (no `Copy`): each `.clone()` here is a
        // second handle onto the SAME cell, not a fork.
        let buffer = self.edit_buffer.clone();
        let anchor_cell = Rc::clone(&self.edit_anchor);
        let inherited = self.cell_font_size.clone();
        let explicit = self.edit_font_size.clone();
        let font = crate::typography::ContentFontSize::new(inherited.get());
        font.set_source(openapp_widget::MaybeSignal::computed(move || {
            openapp_style::FontSize::Px(explicit.get().unwrap_or_else(|| inherited.get()))
        }));
        let rows = Rc::clone(&self.rows);
        let cols = Rc::clone(&self.cols);
        let navigation_model = Rc::clone(&self.model);
        let enabled = self.cell_enabled.clone();
        let exhausted = Rc::clone(&self.navigation_exhausted);
        let resolve_cell = self.cell_navigation.clone();
        let prepare_selection = self.selection_prepare.clone();
        let navigation_bounds = Rc::new(move |selection: &Selection2D, dir: CellDirection| {
            let retain = range_navigation::is_range(&navigation_model, selection);
            let cell = if retain {
                match range_navigation::target(
                    &navigation_model,
                    selection,
                    &rows.borrow(),
                    &cols.borrow(),
                    dir,
                    enabled.as_ref(),
                ) {
                    Ok(cell) => cell.unwrap_or(selection.active()),
                    Err(()) => {
                        exhausted.fire(());
                        selection.active()
                    }
                }
            } else {
                navigate_merged(
                    &navigation_model,
                    &rows.borrow(),
                    &cols.borrow(),
                    selection.active(),
                    dir,
                )
            };
            let cell = if !retain {
                if let Some(resolve) = &resolve_cell {
                    let reason = match dir {
                        CellDirection::Left => SheetStep::Tab(false),
                        CellDirection::Right => SheetStep::Tab(true),
                        _ => SheetStep::Direction(dir),
                    };
                    resolve(cell, reason).unwrap_or(selection.active())
                } else {
                    cell
                }
            } else {
                cell
            };
            if (cell.row as usize) >= rows.borrow().count()
                || (cell.col as usize) >= cols.borrow().count()
            {
                return (selection.active(), retain);
            }
            let cell = resolve_merged(&navigation_model, cell);
            if !cell_has_visible_geometry(&navigation_model, &rows.borrow(), &cols.borrow(), cell) {
                return (selection.active(), retain);
            }
            if enabled.as_ref().is_some_and(|enabled| {
                !enabled(&CellRef {
                    addr: CellAddr::new(cell.row, cell.col),
                    model: &navigation_model,
                })
            }) {
                return (selection.active(), retain);
            }
            let mut proposed = selection.clone();
            if retain {
                proposed.set_active_cell(cell);
            } else {
                proposed.click(cell);
            }
            // Merge expansion is checked here too: controller publication must
            // not create a selection that the next grid frame would reject.
            normalize_selection(&navigation_model, &mut proposed);
            if prepare_selection
                .as_ref()
                .is_some_and(|prepare| !prepare(&proposed))
            {
                return (selection.active(), retain);
            }
            (cell, retain)
        });
        let spellcheck = self.editor_spellcheck;
        let keys = self.editor_keys.clone();
        let events = Rc::clone(&self.editor_key_events);
        let field = Rc::clone(&self.editor_field);
        let field_version = self.editor_field_version.clone();
        // Only explicit cell overrides are declared on the editor. Unspecified
        // properties inherit the live declaring-site cascade through the existing
        // detached-overlay style owner, rather than a nonreactive snapshot.
        let font_family = self.edit_font_family.clone();
        let font_weight = self.edit_font_weight.clone();
        let font_style = self.edit_font_style.clone();
        let decorations = self.edit_decorations.clone();
        let paragraph_decorations =
            openapp_widget::MaybeSignal::computed(move || Some(decorations.get()));
        let options = CellEditorOptions {
            source: Rc::clone(&self.edit_seed),
            bounds: navigation_bounds,
            spellcheck,
            multiline: self.editor_multiline,
            keys,
            events,
            field,
            field_version,
            font_family,
            font_weight,
            font_style,
            paragraph_decorations,
        };
        Some(GridEditControl::new(
            self.edit_token.clone(),
            Rc::new(move || {
                Box::new(GridCellEditor::new(
                    Rc::clone(&controller),
                    Rc::clone(&model),
                    selection.clone(),
                    buffer.clone(),
                    font.clone(),
                    options.clone(),
                )) as Box<dyn Widget>
            }),
            Rc::new(move || anchor_cell.get()),
        ))
    }

    /// **The live Grid/Row/Cell publication.** One
    /// [`openapp_a11y::AxGrid`] (keyed `0` — the sheet's single grid) built by
    /// the SSOT `Self::visible_ax_grid`. The publish engine
    /// ([`Widget::accessibility_grids`])
    /// expands it into synthetic Grid → Row → Cell (+ ColumnHeader) descendants
    /// parented under this widget's own node, preserving the
    /// `position_in_set` / `size_of_set` / `row_index` / `col_index` stamps AND
    /// composing each cell's widget-local `rect` into on-screen `bounds`. A
    /// scroll re-publishes the new window (the offset `Signal` marks paint-dirty
    /// → the next frame re-reads this hook with the shifted `geometry_bounds` /
    /// offset).
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        self.action_ax_items()
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(key) = target else {
            return Default::default();
        };
        let addr = CellAddr::new((key >> 32) as u32, key as u32);
        if self.action_rect_local(addr).is_none() {
            return Default::default();
        }
        openapp_widget::AxActionTable::default().click(move |_ctx| {
            self.activate_cell_action(addr);
        })
    }
    fn accessibility_grids(&self) -> Vec<(u64, openapp_a11y::AxGrid)> {
        let mut grid = self.visible_ax_grid();
        if let Some(name) = &self.ax.name {
            grid.grid = grid.grid.with_name(Some(name.peek()));
        }
        vec![(0, grid)]
    }
}

// Card `w3-28a` — the input arms `Widget::handle` routes to.
impl SheetView {
    /// A primary press, in its precedence order: the edit
    /// commit, then the latches (column divider, row divider, fill grip), then
    /// the selections (column header, row header, body cell). The FIRST arm
    /// whose hit zone holds `pos` takes the press; the order is the invariant.
    /// OWNS the `last_pointer` write and every latch / selection write below.
    fn select_cell_for_press(
        &self,
        cell: GridCell,
        modifiers: openapp_platform::Modifiers,
    ) -> bool {
        if !self.cell_is_enabled(cell) || self.selection_mode == SelectionMode::None {
            return false;
        }
        let mut sel = self.selection.peek();
        if !self.extends() {
            sel.click(cell);
            return self.publish_selection(sel);
        }
        // `Multiple`: a bare press adds the cell, as a bare click
        // toggles a row in on the row collections.
        if modifiers.command()
            || (self.selection_mode == SelectionMode::Multiple && !modifiers.shift)
        {
            sel.add_disjoint(cell);
        } else if modifiers.shift {
            sel.extend_to(cell);
        } else {
            sel.click(cell);
        }
        self.publish_selection(sel)
    }

    fn on_press(
        &self,
        ctx: &mut EventCtx<'_>,
        pos: &SpacePoint<Local>,
        modifiers: openapp_platform::Modifiers,
    ) -> EventResult {
        // Record the pointer for the edge auto-scroll driver (a latched
        // drag's driver keeps scrolling toward this position with no
        // further events).
        self.last_pointer.set(*pos);
        // ── V02-C: an outside pointer COMMITS the live edit first. ──
        // A `MouseDown` that reaches the sheet's own handler landed
        // OUTSIDE the mounted editor's cell rect (a click INSIDE it is
        // claimed by the runtime grid-editor overlay hit-test pass and
        // routes to the TextField for caret positioning — it never
        // reaches here). Excel's grammar: that outside click COMMITS the
        // live edit (no cursor-navigate — the click below chooses the next
        // cursor), THEN proceeds to its normal divider / header / cell
        // handling. No-op when no edit is live.
        if let Some(addr) = self.action_at(*pos) {
            self.activate_cell_action(addr);
            return EventResult::Handled;
        }
        self.commit_live_edit_no_nav();
        // Divider-drag arm FIRST — a grab on a column-header divider
        // hot-zone begins a resize (capturing the column + baseline
        // width) WITHOUT also selecting. Start from the visible axis
        // extent: an unresized view may use another model-default width.
        if let Some(col) = self.divider_col_at(*pos) {
            ctx.hold_cursor_until_release(CursorIcon::EwResize);
            self.col_drag.set(Some(ColHeaderDrag {
                col,
                start_mouse_x: pos.x,
                start_width: self.cols.borrow().extent_of(col as usize),
            }));
            return EventResult::Handled;
        }
        // Row-divider-drag arm (V02-D) — a grab on a ROW-header divider
        // hot-zone begins a resize (capturing the row + baseline height)
        // WITHOUT also whole-row-selecting. Checked BEFORE the row-header
        // select arm below (a divider press lives inside the row-header
        // strip, so `row_header_at` would otherwise claim it as a select).
        // Card `w3-24`: the drag baseline is the height the row SHOWS
        // — the row axis's extent (a resize override, else the cells'
        // content size × the density); the model holds overrides only
        // .
        if let Some(row) = self.divider_row_at(*pos) {
            ctx.hold_cursor_until_release(CursorIcon::NsResize);
            let start_height = self.rows.borrow().extent_of(row as usize);
            self.row_drag.set(Some(RowHeaderDrag {
                row,
                start_mouse_y: pos.y,
                start_height,
            }));
            return EventResult::Handled;
        }
        // Fill-grip engage arm (F2) — BEFORE the header/body selection
        // arms, AFTER the divider arms (a divider press keeps resize
        // precedence). A `MouseDown` in the grip hot-zone LATCHES a fill
        // drag with `source` = the selection's current bounding rect (the
        // block to replicate); it does NOT re-select the underlying body
        // cell. `target` starts equal to `source` (no fill until the
        // pointer leaves it). `fill_grip_at` is `false` unless the grip is
        // live (opted in, no edit, finite selection), so this arm is inert
        // when the handle is off.
        if self.fill_grip_at(*pos) {
            if let Some(source) = self.fill_source_bounding() {
                ctx.hold_cursor_until_release(CursorIcon::Crosshair);
                self.fill_drag.set_if_changed(Some(FillDrag {
                    source,
                    target: source,
                }));
                return EventResult::Handled;
            }
        }
        if self.begin_move(*pos, modifiers) {
            ctx.hold_cursor_until_release(CursorIcon::Move);
            return EventResult::Handled;
        }
        // Column-header click → GR2 whole-column selection (F1 — the
        // col-axis MIRROR of the row-header arm below). Checked AFTER the
        // divider arm (a divider press in the header band keeps resize
        // precedence). A bare click REPLACES with the one O(1) whole-column
        // rect; SHIFT-click EXTENDS the whole-column band from the anchor
        // column to the clicked column (`extend_col` — preserves the
        // whole-axis nature; a bare `extend_to` would collapse it to a
        // single row). Marks paint-dirty for the highlighted column.
        if let Some(col) = self.col_header_at(*pos) {
            // A whole column is many cells: `Multiple` only (w6-07b).
            if !self.extends() {
                return EventResult::Handled;
            }
            let mut sel = self.selection.peek();
            if modifiers.shift {
                sel.extend_col(grid_line(col));
            } else {
                sel = Selection2D::default();
                sel.select_col(grid_line(col));
            }
            self.publish_selection(sel);
            return EventResult::Handled;
        }
        // Row-header click → GR2 whole-row selection (the O(1) whole-axis
        // mode, NOT the single-cell `click`). A bare click REPLACES the
        // selection with the one whole-row rect (spreadsheet UX): reset
        // to the empty selection, then `select_row` PUSHES its single
        // O(1) axis-spanning rect — so a second row-header click leaves
        // `rects().len() == 1`, not an accumulating set. SHIFT-click
        // EXTENDS the whole-row band (`extend_row` — the col-header
        // mirror). Marks paint-dirty so the next frame repaints the row.
        if let Some(row) = self.row_header_at(*pos) {
            if !self.extends() {
                return EventResult::Handled;
            }
            let mut sel = self.selection.peek();
            if modifiers.shift {
                sel.extend_row(grid_line(row));
            } else {
                sel = Selection2D::default();
                sel.select_row(grid_line(row));
            }
            self.publish_selection(sel);
            return EventResult::Handled;
        }
        // Body-cell click → the GR2 cursor + the F1 drag-select latch. A
        // bare click REPLACES the selection (`Selection2D::click`);
        // SHIFT-click EXTENDS the anchor→pointer rect; CMD-click PUSHES a
        // DISJOINT rect (`add_disjoint` — Excel ctrl-multi, the anchor
        // moves to the new rect so a following drag grows IT). All three
        // then LATCH the body drag so a following `MouseMove` extends the
        // anchor→pointer rect live. The selection signal schedules its readers.
        if let Some((row, col)) = self.cell_under(*pos) {
            let cell = grid_cell(row, col);
            // Card w6-07b — a disabled cell takes no press; the mode
            // decides what a press may do (the row collections' rule).
            if !self.cell_is_enabled(cell) || self.selection_mode == SelectionMode::None {
                return EventResult::Handled;
            }
            let mut sel = self.selection.peek();
            if !self.extends() {
                sel.click(cell);
                self.publish_selection(sel);
                return EventResult::Handled;
            }
            // `Multiple`: a bare press adds the cell, as a bare click
            // toggles a row in on the row collections.
            if modifiers.command()
                || (self.selection_mode == SelectionMode::Multiple && !modifiers.shift)
            {
                sel.add_disjoint(cell);
            } else if modifiers.shift {
                sel.extend_to(cell);
            } else {
                sel.click(cell);
            }
            if !self.publish_selection(sel) {
                return EventResult::Handled;
            }
            // Latch the drag (the anchor is now set inside the selection;
            // the stored cell is advisory — see `body_drag`).
            ctx.hold_pointer_gesture();
            self.body_drag.set(Some(cell));
            return EventResult::Handled;
        }
        EventResult::Ignored
    }

    /// A pointer move while a gesture is latched: the column
    /// resize, the row resize, the fill preview, the drag-select, in that
    /// order (at most one is latched). OWNS the `last_pointer` write and the
    /// latched gesture's write; arms the edge auto-scroll past the edge.
    fn on_pointer_move(
        &self,
        pos: &SpacePoint<Local>,
        modifiers: openapp_platform::Modifiers,
    ) -> EventResult {
        // Record the pointer for the edge auto-scroll driver: a latched
        // drag steps toward THIS position each tick even with no further
        // MouseMove events.
        self.last_pointer.set(*pos);
        // If a divider drag is in flight, route the new width into GR1's
        // col-width resize metadata: `set_col_width(col, start_width +
        // (pos.x - start_mouse_x))`. `set_col_width` clamps to the min
        // floor, so a degenerate drag cannot collapse the column. The
        // next paint reads the metadata; the widget marks paint-dirty.
        if let Some(drag) = self.col_drag.get() {
            let new_width = drag.start_width + (pos.x - drag.start_mouse_x);
            // GR1 metadata write — the model owns the clamp / non-finite
            // coercion (`set_col_width` floors at COLUMN_MIN_WIDTH).
            self.model
                .set_col_width(drag.col, new_width / self.resize_scale);
            return EventResult::Handled;
        }
        // Row-divider drag (V02-D) — the row-axis mirror: route the new
        // height into GR1's row-height resize metadata, then mirror the
        // CLAMPED result into the shared paint axis so the next frame's
        // cells, gridlines, AND row-number labels all reflect the resize
        // (they read this one axis).
        if let Some(drag) = self.row_drag.get() {
            let new_height = drag.start_height + (pos.y - drag.start_mouse_y);
            self.model
                .set_row_height(drag.row, new_height / self.resize_scale);
            return EventResult::Handled;
        }
        // Fill drag (F2) — while latched, map the pointer to the nearest
        // body cell (clamped like the drag-select) and recompute the
        // target range as a SINGLE-AXIS extension of the source along the
        // dominant drag axis. The selection is left UNTOUCHED mid-drag
        // (only the preview outline moves); the commit re-selects on
        // release. The shared preview signal invalidates its paint readers.
        if let Some(mut drag) = self.fill_drag.get() {
            let (pr, pc) = self.cell_clamped(*pos);
            drag.target = Self::fill_target_for(drag.source, pr, pc);
            self.fill_drag.set_if_changed(Some(drag));
            // Edge auto-scroll: if the pointer overshoots the bounds, keep
            // scrolling the target band into view with no further events.
            self.update_autoscroll(*pos);
            return EventResult::Handled;
        }
        if self.update_move(*pos, modifiers) {
            return EventResult::Handled;
        }
        // Body drag-select (F1) — while latched, map the pointer to the
        // nearest body cell (clamped: past-header saturates to row 0 /
        // col 0) and EXTEND the anchor→pointer rect. The anchor stays fixed
        // (set at MouseDown); `extend_to` grows the last rect, so a drag
        // over a plain click grows ONE rect and a drag over a Cmd+click
        // grows the disjoint rect. The V02-E frame service renders the
        // continuous gesture live — no per-gesture wake here. A pointer PAST
        // the edge additionally arms the auto-scroll driver below.
        if self.body_drag.get().is_some() {
            let (row, col) = self.cell_clamped(*pos);
            let mut selection = self.selection.peek();
            selection.extend_to(grid_cell(row, col));
            self.publish_selection(selection);
            // Edge auto-scroll: overshoot arms the repeating driver so the
            // selection keeps growing into scrolled-in rows with no events.
            self.update_autoscroll(*pos);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }

    /// A primary release: ends the ONE latched gesture (a
    /// fill commits first; a drag disarms the auto-scroll before it clears).
    fn on_release(
        &self,
        pos: &SpacePoint<Local>,
        modifiers: openapp_platform::Modifiers,
    ) -> EventResult {
        if self.finish_move(*pos, modifiers) {
            return EventResult::Handled;
        }
        // Commit (end) the divider drag; the width/height override already
        // persists in the model's resize metadata.
        if self.col_drag.get().is_some() {
            self.col_drag.set(None);
            return EventResult::Handled;
        }
        if self.row_drag.get().is_some() {
            self.row_drag.set(None);
            return EventResult::Handled;
        }
        // Fill-drag release (F2) — COMMIT the fill (replicate the source
        // into the swept target + extend the selection to source ∪ target)
        // then clear the latch. A degenerate drag whose pointer never left
        // the source (`target == source`) commits nothing — `commit_fill`
        // skips every in-source cell — and just re-selects the source.
        if let Some(drag) = self.fill_drag.get() {
            // Stop the edge auto-scroll driver BEFORE clearing the latch.
            self.disarm_autoscroll();
            self.fill_drag.set_if_changed(None);
            self.commit_fill(drag);
            return EventResult::Handled;
        }
        // Release the F1 body drag-select latch (the selection already
        // holds the final extended rect; a later stray MouseMove must not
        // keep extending). Stop the edge auto-scroll driver first.
        if self.body_drag.get().is_some() {
            self.disarm_autoscroll();
            self.body_drag.set(None);
            if let Some(rect) = self.selection.peek().bounding() {
                self.selection_finished.fire(rect);
            }
            return EventResult::Handled;
        }
        EventResult::Ignored
    }

    /// The keyboard cursor and its verbs. Every arm routes
    /// through the ONE `Selection2D` (no parallel cursor state), scroll-follows,
    /// and notifies selection readers through the shared signal.
    fn on_key(
        &self,
        _ctx: &mut EventCtx<'_>,
        key: &Key,
        modifiers: openapp_platform::Modifiers,
    ) -> EventResult {
        let edit = openapp_platform::EditCommand::from_key(
            key,
            modifiers,
            crate::editor::caret_edit::nav_platform(),
        );
        if self.move_drag.get().is_some() && *key == Key::Escape {
            self.cancel_pointer_gesture();
            return EventResult::Handled;
        }
        // ── The GR2 keyboard cursor: every arm routes through the ONE
        //    `Selection2D` (no parallel cursor state), scroll-follows,
        //    and notifies selection readers through the shared signal. ──────────────
        let platform = crate::editor::caret_edit::nav_platform();
        let exact = |wanted| {
            openapp_platform::Shortcut::modifiers_match(
                wanted,
                modifiers,
                platform,
                openapp_platform::ModifierMatch::Exact,
            )
        };
        let sheet_direction = if exact(openapp_platform::Modifiers::CTRL) {
            match key {
                Key::PageUp => Some(SheetDirection::Previous),
                Key::PageDown => Some(SheetDirection::Next),
                _ => None,
            }
        } else if platform.accelerator_is_command() && exact(openapp_platform::Modifiers::ALT) {
            match key {
                Key::ArrowLeft => Some(SheetDirection::Previous),
                Key::ArrowRight => Some(SheetDirection::Next),
                _ => None,
            }
        } else {
            None
        };
        if let Some(direction) = sheet_direction
            && self.sheet_navigation_enabled.get()
        {
            if self.editing_addr().is_some() {
                return EventResult::Ignored;
            }
            if self.selection_mode != SelectionMode::None {
                self.sheet_navigation.fire(direction);
            }
            return EventResult::Handled;
        }
        if matches!(key, Key::PageUp | Key::PageDown) {
            // Editors own their paging keys; accelerator chords are
            // reserved for workbook-level worksheet switching.
            if self.editing_addr().is_some() || modifiers.accelerator_class() {
                return EventResult::Ignored;
            }
            if self.selection_mode != SelectionMode::None {
                self.page_move(
                    modifiers.alt,
                    matches!(key, Key::PageDown),
                    self.extends() && modifiers.shift,
                );
            }
            return EventResult::Handled;
        }
        let dir = match key {
            Key::ArrowUp => Some(CellDirection::Up),
            Key::ArrowDown => Some(CellDirection::Down),
            Key::ArrowLeft => Some(CellDirection::Left),
            Key::ArrowRight => Some(CellDirection::Right),
            // Tab / Shift+Tab: lateral movement, never extension.
            Key::Tab => Some(if modifiers.shift {
                CellDirection::Left
            } else {
                CellDirection::Right
            }),
            _ => None,
        };
        let jump_chord = (modifiers.accelerator_class()) && !modifiers.alt;
        let request = if jump_chord {
            match key {
                Key::End => Some(SheetJump::LastUsedCell),
                Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight => {
                    dir.map(SheetJump::DataEdge)
                }
                _ => None,
            }
        } else {
            None
        };
        if let Some(request) = request
            && let Some(resolve) = &self.jump_navigation
        {
            if self.editing_addr().is_some() {
                return EventResult::Ignored;
            }
            if self.selection_mode == SelectionMode::None {
                return EventResult::Handled;
            }
            let mut selection = self.selection.peek();
            if let Some(target) = resolve(selection.active(), request) {
                let rows = self.rows.borrow();
                let cols = self.cols.borrow();
                if (target.row as usize) < rows.count() && (target.col as usize) < cols.count() {
                    let target = resolve_merged(&self.model, target);
                    if cell_has_visible_geometry(&self.model, &rows, &cols, target)
                        && self.cell_is_enabled(target)
                    {
                        selection.move_active_to(target, self.extends() && modifiers.shift);
                        drop(rows);
                        drop(cols);
                        self.publish_selection(selection);
                        self.follow_active();
                    }
                }
            }
            return EventResult::Handled;
        }
        if self.editing_addr().is_none()
            && !modifiers.accelerator_class()
            && !modifiers.alt
            && matches!(key, Key::Tab | Key::Enter)
            && range_navigation::is_range(&self.model, &self.selection.peek())
        {
            if self.selection_mode != SelectionMode::None {
                self.traverse_range(match key {
                    Key::Tab if modifiers.shift => CellDirection::Left,
                    Key::Tab => CellDirection::Right,
                    _ if modifiers.shift => CellDirection::Up,
                    _ => CellDirection::Down,
                });
            }
            return EventResult::Handled;
        }
        if let Some(dir) = dir {
            if self.selection_mode == SelectionMode::None {
                return EventResult::Handled;
            }
            let extend = self.extends() && modifiers.shift && !matches!(key, Key::Tab);
            // Card w6-07b — step over disabled cells in the direction; a
            // move that finds no enabled cell before the edge moves nothing.
            let before = self.selection.peek();
            let mut sel = before.clone();
            if self.cell_navigation.is_some() {
                let candidate = navigate_merged(
                    &self.model,
                    &self.rows.borrow(),
                    &self.cols.borrow(),
                    sel.active(),
                    dir,
                );
                let reason = if matches!(key, Key::Tab) {
                    SheetStep::Tab(!modifiers.shift)
                } else {
                    SheetStep::Direction(dir)
                };
                if let Some(target) = self.navigation_target(candidate, reason) {
                    sel.move_active_to(target, extend);
                    self.publish_selection(sel);
                    self.follow_active();
                }
                return EventResult::Handled;
            }
            loop {
                let from = sel.active();
                let target = navigate_merged(
                    &self.model,
                    &self.rows.borrow(),
                    &self.cols.borrow(),
                    sel.active(),
                    dir,
                );
                sel.move_active_to(target, extend);
                if self.cell_is_enabled(sel.active()) {
                    break;
                }
                if sel.active() == from {
                    sel = before.clone();
                    break;
                }
            }
            self.publish_selection(sel);
            self.follow_active();
            return EventResult::Handled;
        }
        match key {
            // Enter / F2 BEGIN an in-cell edit seeded from the ACTIVE
            // cell's EXISTING value (caret at end) — the Excel
            // edit-from-value grammar. Gated on no live edit (belt-and-
            // suspenders: while editing, the focused editor consumes
            // these keys — Enter/Tab commit, Esc cancels — so they never
            // reach the sheet). Begins through the ONE controller.
            Key::Delete | Key::Backspace if self.editing_addr().is_none() => {
                if let Some(project) = &self.clear_content {
                    let addresses = project(&self.selection.get());
                    let writer = self.cell_writer();
                    writer.transaction(&mut || {
                        for addr in &addresses {
                            writer.set_cell(*addr, CellContent::Empty);
                        }
                    });
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            }
            Key::Enter | Key::F2 if self.editing_addr().is_none() => {
                let active = self.selection.get().active();
                let addr = self
                    .span_at(CellAddr::new(active.row, active.col))
                    .map_or(CellAddr::new(active.row, active.col), |span| span.anchor);
                self.begin_edit_seeded(self.raw_cell_source(addr), true);
                EventResult::Handled
            }
            // Home → column 0 of the active row; Cmd+Home → the sheet
            // origin (the Excel jump grammar). SHIFT extends either.
            Key::Home if self.editing_addr().is_some() => EventResult::Ignored,
            Key::Home if self.selection_mode == SelectionMode::None => EventResult::Handled,
            Key::Home => {
                let mut sel = self.selection.peek();
                let target = if modifiers.accelerator_class() {
                    grid_cell(0_usize, 0_usize)
                } else {
                    grid_cell((sel.active().row) as usize, 0_usize)
                };
                let target = grid_cell(
                    self.rows
                        .borrow()
                        .next_visible(target.row as usize)
                        .unwrap_or(target.row as usize),
                    self.cols
                        .borrow()
                        .next_visible(target.col as usize)
                        .unwrap_or(target.col as usize),
                );
                let reason = if modifiers.accelerator_class() {
                    SheetStep::SheetStart
                } else {
                    SheetStep::RowStart
                };
                if let Some(target) = self.navigation_target(target, reason) {
                    sel.move_active_to(target, self.extends() && modifiers.shift);
                    self.publish_selection(sel);
                }
                self.follow_active();
                EventResult::Handled
            }
            // Cmd+A → GR2 whole-sheet select-all (F1). One O(1) whole-grid
            // rect (`Selection2D::select_all`); the wash paint stays
            // WINDOWED — the quadrant loop asks `contains` per VISIBLE cell
            // (O(1) on the single whole-grid rect), never iterating the
            // 1M×1M address space. Case-insensitive like the c/v binds.
            Key::Character(_)
                if edit == Some(openapp_platform::EditCommand::SelectAll) && self.extends() =>
            {
                let mut selection = self.selection.peek();
                selection.select_all();
                self.publish_selection(selection);
                EventResult::Handled
            }
            // Cmd+C / Cmd+V → the landed clipboard verbs (the AP#11
            // intended consumer). Copy is side-effect-free on the
            // model; paste writes through `set_cell`, whose model-owned
            // publication invalidates content readers.
            Key::Character(_)
                if edit == Some(openapp_platform::EditCommand::Cut)
                    && self.editing_addr().is_none() =>
            {
                if let Some(text) = self
                    .interaction_policy
                    .as_ref()
                    .and_then(|policy| policy.cut(&self.selection.get()))
                {
                    if let Some(text) = text {
                        let _ = Clipboard::set_text(&text);
                    }
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            }
            Key::Character(_) if edit == Some(openapp_platform::EditCommand::Copy) => {
                let _ = self.copy_selection_to_clipboard();
                EventResult::Handled
            }
            Key::Character(_) if edit == Some(openapp_platform::EditCommand::Paste) => {
                let active = self.selection.get().active();
                self.paste_at(CellAddr::new(active.row, active.col));
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }

    /// Typing on a focused sheet with no live edit begins one.
    fn on_text(&self, text: &str) -> EventResult {
        if !text.is_empty() {
            if self.editing_addr().is_none() {
                self.begin_edit_seeded(text.to_string(), false);
            } else {
                // Input may arrive in a burst before the runtime mounts
                // and focuses the editor. Retain it in the shared buffer;
                // once mounted, the TextField consumes input itself.
                self.edit_buffer.update(|buffer| buffer.push_str(text));
            }
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
}

/// The spreadsheet **column label** for a 0-based column index — the bijective
/// base-26 (A-Z, AA-AZ, …) numeral system every spreadsheet uses:
/// `0 → "A"`, `25 → "Z"`, `26 → "AA"`, `27 → "AB"`, `701 → "ZZ"`, `702 → "AAA"`.
///
/// This is a BIJECTIVE base-26 (there is no zero digit), NOT plain base-26 — the
/// `idx = idx / 26 - 1` carry after emitting each least-significant letter is
/// what makes `26` roll over to `"AA"` rather than `"BA"`.
fn column_label(mut idx: u32) -> String {
    let mut buf = [0u8; 8]; // u32 needs ≤ 7 base-26 letters; 8 is ample.
    let mut n = 0;
    loop {
        let rem = (idx % 26) as u8;
        buf[n] = b'A' + rem;
        n += 1;
        if idx < 26 {
            break;
        }
        idx = idx / 26 - 1;
    }
    // `buf[..n]` holds the letters least-significant first; reverse into place.
    buf[..n].reverse();
    // Every byte is `b'A'..=b'Z'` — valid ASCII/UTF-8 by construction.
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

/// Free constructor for a [`SheetView`] over `model` (mirrors
/// `table_view`).
pub fn sheet_view(model: impl Into<SheetModel>) -> SheetView {
    SheetView::new(model)
}

#[derive(Clone, PartialEq)]
struct PreparedSheetGeometry {
    viewport: SpaceRect<Local>,
    layout: FrozenLayout,
}

fn data_bar_geometry(bar: &SheetCellBar, cell: Rect) -> Option<(Rect, Option<Rect>)> {
    if !bar.start.is_finite()
        || !bar.end.is_finite()
        || !cell.size.width.is_finite()
        || !cell.size.height.is_finite()
        || cell.size.width <= 6.0
        || cell.size.height <= 6.0
    {
        return None;
    }
    let width = cell.size.width - 6.0;
    let start = bar.start.clamp(0.0, 1.0).min(bar.end.clamp(0.0, 1.0));
    let end = bar.start.clamp(0.0, 1.0).max(bar.end.clamp(0.0, 1.0));
    let body = Rect {
        origin: CommittedPoint::new(cell.origin.x + 3.0 + width * start, cell.origin.y + 3.0),
        size: Size {
            width: width * (end - start),
            height: cell.size.height - 6.0,
        },
    };
    let axis = bar.axis.filter(|v| v.is_finite()).map(|v| Rect {
        origin: CommittedPoint::new(
            cell.origin.x + 3.0 + (width * v.clamp(0.0, 1.0)).min(width - 1.0),
            cell.origin.y + 3.0,
        ),
        size: Size {
            width: 1.0,
            height: cell.size.height - 6.0,
        },
    });
    Some((body, axis))
}

impl SheetCellBar {
    /// Construct this retained input from its complete explicit source values.
    /// Validation remains with the existing receiving model or renderer.
    pub fn new(
        start: f32,
        end: f32,
        axis: Option<f32>,
        color: openapp_style::ThemeColor,
        axis_color: openapp_style::ThemeColor,
    ) -> Self {
        Self {
            start,
            end,
            axis,
            color,
            axis_color,
        }
    }
}

#[cfg(test)]
mod data_bar_tests {
    use super::*;
    #[test]
    fn data_bars_clamp_to_inset_cell_geometry_and_reject_nonfinite_extents() {
        let cell = Rect {
            origin: CommittedPoint::new(100.0, 200.0),
            size: Size {
                width: 126.0,
                height: 30.0,
            },
        };
        let mut bar = SheetCellBar {
            start: -1.0,
            end: 2.0,
            axis: Some(0.5),
            color: openapp_paint::Color::rgb(0, 0, 0).into(),
            axis_color: openapp_paint::Color::rgb(0, 0, 0).into(),
        };
        let (body, axis) = data_bar_geometry(&bar, cell).unwrap();
        assert_eq!(body.origin.x, 103.0);
        assert_eq!(body.origin.y, 203.0);
        assert_eq!(body.size.width, 120.0);
        assert_eq!(body.size.height, 24.0);
        assert_eq!(axis.unwrap().origin.x, 163.0);
        bar.start = f32::NAN;
        assert!(data_bar_geometry(&bar, cell).is_none());
        bar.start = 0.8;
        bar.end = 0.2;
        bar.axis = Some(f32::INFINITY);
        let (body, axis) = data_bar_geometry(&bar, cell).unwrap();
        assert!(body.origin.x >= 103.0 && body.origin.x + body.size.width <= 223.0);
        assert!(axis.is_none());
    }
}

#[cfg(test)]
mod presentation_memo_tests {
    use super::*;

    fn asked(
        memo: &PresentationMemo,
        calls: &Cell<u32>,
        row: u32,
        col: u32,
    ) -> SheetCellPresentation {
        let model = SparseGridModel::<CellContent>::new();
        memo.present(
            &|cell: &CellRef<'_>| {
                calls.set(calls.get() + 1);
                SheetCellPresentation {
                    numeric: cell.addr().row == 1,
                    ..SheetCellPresentation::default()
                }
            },
            &CellRef {
                addr: CellAddr::new(row, col),
                model: &model,
            },
        )
    }

    #[test]
    fn one_paint_asks_the_host_about_a_cell_once() {
        let memo = PresentationMemo::default();
        let calls = Cell::new(0);
        // Between paints every question reaches the host.
        asked(&memo, &calls, 1, 1);
        asked(&memo, &calls, 1, 1);
        assert_eq!(calls.get(), 2);
        {
            let _paint = memo.paint();
            assert!(asked(&memo, &calls, 1, 1).numeric);
            assert!(asked(&memo, &calls, 1, 1).numeric);
            assert!(!asked(&memo, &calls, 2, 1).numeric);
            {
                // A paint inside the paint shares its answers and does not
                // end it.
                let _inner = memo.paint();
                asked(&memo, &calls, 2, 1);
            }
            asked(&memo, &calls, 1, 1);
            assert_eq!(calls.get(), 4, "one question per cell in the paint");
        }
        // The next paint asks again: nothing is kept between paints.
        let _paint = memo.paint();
        asked(&memo, &calls, 1, 1);
        assert_eq!(calls.get(), 5);
    }
}
