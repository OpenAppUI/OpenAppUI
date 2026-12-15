//! The sparse 2D cell model tier — [`SparseGridModel`], the one grid model.
//!
//! A grid view (`SheetView`) reads the model's cells, spans and track
//! metadata through `SparseGridModel`'s own methods, so the grid tier has one
//! model type rather than a trait: an app keeps its sheet data in a
//! `SparseGridModel` (its content parameter `C` defaults to [`CellContent`]).
//!
//! This module is the 2D sibling of the row-oriented [`TableModel`](crate::TableModel).
//! Where a `TableModel` has typed columns (`row_count`/`columns`/`cell(row,
//! ColumnId)`), a [`SparseGridModel`] addresses cells by a sparse `(row, col)`
//! [`CellAddr`] over a `u32 × u32` address space — the model behind a
//! spreadsheet or a document table.
//!
//! # Sparse storage — O(occupied), not proportional to the address space
//!
//! [`SparseGridModel`] stores cells in a `HashMap<CellAddr, GridCell<C>>`, so a
//! model over a million-row × million-col address space allocates only for the
//! cells that are actually occupied: `set_cell` on one extreme address inserts
//! exactly ONE map entry, and [`SparseGridModel::occupied_cell_count`] is the
//! map's cardinality (`map.len()`) — never a dense buffer sized to
//! `row × col`. A dense `Vec` indexed by `row * W + col` would OOM allocating
//! ~10¹² slots; the `HashMap` keying is what makes the tier sparse.
//!
//! # Synchronous precise emit — the VecModel contract, generalized to 2D
//!
//! [`SparseGridModel::set_cell`] mirrors [`VecModel::update`](crate::VecModel)
//! (`src/vec_model.rs:129`, DD-03a): it mutates the store, releases the borrow,
//! then emits the precise [`GridChange`] **synchronously, inside the call,
//! before returning** — through the reused crate-private `Notifier<GridChange>`
//! substrate (`src/subscription.rs:176`, the same registry `VecModel` uses for
//! `Notifier<ListChange>`). A listener registered through
//! [`SparseGridModel::subscribe`] observes the change the instant `set_cell`
//! returns — there is no flush, queue, or frame tick.
//!
//! # 2D version-counter damage discipline
//!
//! Every mutation bumps ONE monotone `u64` model counter (the SSOT) and stamps
//! that single new value onto three sub-model tiers: the touched
//! [`GridCell::version`], a sparse per-row `HashMap<u32, u64>`, and a sparse
//! per-col `HashMap<u32, u64>`. Untouched rows/cols carry no map key and read
//! their default (`0`), so a million unused lines allocate nothing (the
//! RichDocModel single-monotone-counter discipline, `rich_doc.rs:34-36`,
//! generalized from two tiers — block/doc — to three — cell/row/col). The
//! invariant: a mutation to `(r, c)` makes
//! `cell_version(r, c) == row_version(r) == col_version(c) == model_version()`,
//! and every untouched line stays at its prior value (`0` if never touched).
//! See [`SparseGridModel::model_version`] / [`cell_version`] / [`row_version`] /
//! [`col_version`].
//!
//! [`cell_version`]: SparseGridModel::cell_version
//! [`row_version`]: SparseGridModel::row_version
//! [`col_version`]: SparseGridModel::col_version
//!
//! # Structure ops — O(occupied) address remap
//!
//! [`SparseGridModel::insert_rows`] / [`remove_rows`](SparseGridModel::remove_rows)
//! / [`move_rows`](SparseGridModel::move_rows) and their col mirrors rebuild the
//! `HashMap<CellAddr, GridCell<C>>` keys so every occupied cell at or past the
//! mutation point moves to its shifted [`CellAddr`], then emit the precise
//! [`GridChange`] (`RowsInserted` / `RowsRemoved` / `RowsMoved` / the `Cols*`
//! siblings) synchronously. The rebuild loops over the map's LIVE entries, never
//! the `u32` address range, so a million-row space with three occupied cells
//! rebuilds exactly three keys — the sparse "unused lines cost nothing"
//! invariant survives structure ops. Content re-reads at the shifted address
//! through [`cell`](SparseGridModel::cell).
//!
//! # Merged cells — the anchor-keyed span store
//!
//! [`SparseGridModel`] records merged cells in a second sparse map, a
//! `HashMap<CellAddr, Span>` keyed by each merge's top-left
//! [`anchor`](Span::anchor) — occupied anchors only, so a million unmerged cells
//! allocate nothing. [`SparseGridModel::merge`] records a [`Span`] over an
//! inclusive [`CellRect`] and **rejects an overlapping merge with a typed
//! [`Err`]`(`[`MergeError`]`)`, never a silent overwrite** (the store is left
//! intact on rejection); it emits [`GridChange::SpanChanged`]`{ anchor }`
//! synchronously, the same `Notifier<GridChange>` discipline as `set_cell`.
//! [`SparseGridModel::span_at`] resolves ANY covered address — the anchor OR any
//! interior cell — to its top-left `Span` by a covering-rect scan, so a hit test
//! at an interior cell recovers the merge's anchor. The structure ops
//! (`insert_rows` … `move_cols`) adjust spans in lock-step with the cell remap:
//! an insert grows a span it lands inside, a remove shrinks or drops one it cuts,
//! and a move invalidates a span it would tear.
//!
//! # Content abstraction — pillar 1
//!
//! The framework-default cell type is the blessed [`CellContent`] enum
//! (`Empty | Value(CellValue) | Paragraph(ContentId) | Widget(ContentId)`), the
//! default of both [`SparseGridModel`]'s `C` parameter and [`GridModel::Cell`].
//! Its heavy arms carry a model-minted [`ContentId`] INLINE: the model owns the
//! **identity** (minted once, monotonically, via
//! [`SparseGridModel::mint_content_id`]), while the **payload data** (styled
//! paragraph buffer, widget instance) lives in the consumer tier keyed by that
//! id — the DAG-safety split (`openapp-text`/`openapp-widget` sit above
//! `openapp-model`, so the model can hold only the `u64` handle). Storing the id
//! ON the address-keyed cell (never recomputing it from the address) is what
//! makes a cell's identity STABLE across an unrelated cell's mutation.
//!
//! [`TableModel`]: crate::TableModel

type StructureObserver = std::rc::Weak<dyn Fn(&GridStructure)>;

use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;

use crate::subscription::Notifier;
use crate::CellValue;

/// Workspace coordination receipt for one admitted structural operation.
/// The same index map drives storage and attached reactive state before public delivery.
#[doc(hidden)]
#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub enum GridStructure {
    Insert {
        rows: bool,
        start: u32,
        len: u32,
    },
    Remove {
        rows: bool,
        start: u32,
        len: u32,
    },
    Move {
        rows: bool,
        from: u32,
        to: u32,
        len: u32,
    },
    Reorder {
        rows: bool,
        inverse: Vec<u32>,
    },
}
#[allow(missing_docs)]
impl GridStructure {
    pub fn rows(&self) -> bool {
        match self {
            Self::Insert { rows, .. }
            | Self::Remove { rows, .. }
            | Self::Move { rows, .. }
            | Self::Reorder { rows, .. } => *rows,
        }
    }
    pub fn index(&self, index: u32) -> Option<u32> {
        match self {
            Self::Insert { start, len, .. } => {
                Some(if index >= *start { index + len } else { index })
            }
            Self::Remove { start, len, .. } => {
                if index < *start {
                    Some(index)
                } else if index < start + len {
                    None
                } else {
                    Some(index - len)
                }
            }
            Self::Move { from, to, len, .. } => Some(if index >= *from && index < from + len {
                to + (index - from)
            } else {
                let p = if index < *from { index } else { index - len };
                if p >= *to {
                    p + len
                } else {
                    p
                }
            }),
            Self::Reorder { inverse, .. } => {
                Some(inverse.get(index as usize).copied().unwrap_or(index))
            }
        }
    }
    pub fn address(&self, addr: CellAddr) -> Option<CellAddr> {
        if self.rows() {
            self.index(addr.row).map(|row| CellAddr::new(row, addr.col))
        } else {
            self.index(addr.col).map(|col| CellAddr::new(addr.row, col))
        }
    }
    pub fn apply<C: Clone + 'static>(&self, model: &SparseGridModel<C>) {
        match self {
            Self::Insert { rows, start, len } => {
                if *rows {
                    model.insert_rows(*start, *len)
                } else {
                    model.insert_cols(*start, *len)
                }
            }
            Self::Remove { rows, start, len } => {
                if *rows {
                    model.remove_rows(*start, *len)
                } else {
                    model.remove_cols(*start, *len)
                }
            }
            Self::Move {
                rows,
                from,
                to,
                len,
            } => {
                if *rows {
                    model.move_rows(*from, *to, *len)
                } else {
                    model.move_cols(*from, *to, *len)
                }
            }
            Self::Reorder { rows, .. } => {
                // Admission belongs to the render owner. A dependent store may
                // have different spans; remap cells and retire spans that tear.
                let remap = |index| self.index(index);
                if *rows {
                    model.remap_rows(remap);
                    model.remap_span_rows(remap, true);
                } else {
                    model.remap_cols(remap);
                    model.remap_span_cols(remap, true);
                }
                model.publish_structure(self);
                model.bump_version();
                model.notifier.notify(&GridChange::Reset);
            }
        }
    }
}

type RowCellIndex = std::collections::BTreeMap<u32, std::collections::BTreeSet<u32>>;

/// The 2D `(row, col)` address of a cell — the `HashMap` key of
/// [`SparseGridModel`].
///
/// Both coordinates are `u32` (>4×10⁹ each), so the addressable grid exceeds
/// the "million-row/col" requirement at half the memory of `usize` keys.
/// `Hash` + `Eq` are load-bearing: `CellAddr` is the sparse store's key.
///
/// The ONE cell address of the framework (audit A36): the grid engine's
/// selection algebra and edit controller address cells with it too. The
/// default is `(0, 0)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct CellAddr {
    /// The 0-based row index.
    pub row: u32,
    /// The 0-based column index.
    pub col: u32,
}

impl CellAddr {
    /// Construct a [`CellAddr`] from its `(row, col)` coordinates.
    pub fn new(row: u32, col: u32) -> Self {
        CellAddr { row, col }
    }
}

/// An **inclusive** rectangle of cell addresses `(r0, c0)..=(r1, c1)` — THE
/// cell rectangle: the argument to
/// [`SparseGridModel::merge`], the model's
/// [`occupied_bounds`](SparseGridModel::occupied_bounds), and the unit of a
/// grid selection.
///
/// Inclusive means both corners are covered: `(1,1)..=(2,2)` is the 2×2 block
/// `{(1,1), (1,2), (2,1), (2,2)}`. A single cell is `(r,c)..=(r,c)`
/// ([`Self::cell`]).
///
/// A far edge is **open** when it is `None`: the rect runs to the end of that
/// axis, however many lines the grid has — a whole column is
/// `{ r0: 0, r1: None, c0: c, c1: Some(c) }`, a whole row the mirror, the whole
/// grid both. An open edge is O(1) and needs no track count; a consumer that
/// must materialize the cells clamps it to the model's extent first.
///
/// A well-formed rect has `r1 >= r0` and `c1 >= c0`. An inverted rect is a
/// caller error — [`merge`](SparseGridModel::merge) rejects it (and an open
/// edge: a merge is a finite block) with [`MergeError::InvalidRect`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellRect {
    /// The top row (inclusive).
    pub r0: u32,
    /// The left column (inclusive).
    pub c0: u32,
    /// The bottom row (inclusive), or `None`: every row from `r0` on.
    pub r1: Option<u32>,
    /// The right column (inclusive), or `None`: every column from `c0` on.
    pub c1: Option<u32>,
}

impl CellRect {
    /// The bounded rect `(r0, c0)..=(r1, c1)`.
    pub const fn new(r0: u32, c0: u32, r1: u32, c1: u32) -> Self {
        CellRect {
            r0,
            c0,
            r1: Some(r1),
            c1: Some(c1),
        }
    }

    /// The 1×1 rect of the single cell `(row, col)`.
    pub const fn cell(row: u32, col: u32) -> Self {
        CellRect::new(row, col, row, col)
    }

    /// Whether `(row, col)` lies inside — an open far edge admits every line
    /// from its near edge on.
    pub fn contains(&self, row: u32, col: u32) -> bool {
        self.r0 <= row
            && self.r1.is_none_or(|r1| row <= r1)
            && self.c0 <= col
            && self.c1.is_none_or(|c1| col <= c1)
    }

    /// Whether both far edges are bounded (the rect is a finite block).
    pub fn is_bounded(&self) -> bool {
        self.r1.is_some() && self.c1.is_some()
    }

    /// The covering rect of `self` and `other`: the lesser near edges, the
    /// greater far edges — an open far edge on either side stays open.
    pub fn union(&self, other: &CellRect) -> CellRect {
        let far = |a: Option<u32>, b: Option<u32>| a.zip(b).map(|(a, b)| a.max(b));
        CellRect {
            r0: self.r0.min(other.r0),
            c0: self.c0.min(other.c0),
            r1: far(self.r1, other.r1),
            c1: far(self.c1, other.c1),
        }
    }
}

/// A merged-cell record — the geometry of a block of cells that render and
/// behave as one merged region.
///
/// A `Span` covers the inclusive block
/// `(anchor.row ..= anchor.row + rows - 1) × (anchor.col ..= anchor.col + cols - 1)`.
/// The `anchor` is the **top-left** cell of the merge — being a [`CellAddr`]
/// field DISTINCT from any query address is exactly what lets
/// [`SparseGridModel::span_at`] resolve an *interior* cell (say `(2,2)`) back to
/// its top-left `anchor` (say `(1,1)`) rather than echo the query. Spans carry
/// geometry only — no cell content (that lives in the cell store, keyed by
/// address).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Span {
    /// The top-left cell of the merged block — the sparse span store's key.
    pub anchor: CellAddr,
    /// The block height in rows (`>= 1`).
    pub rows: u32,
    /// The block width in columns (`>= 1`).
    pub cols: u32,
}

impl Span {
    /// The `rows` × `cols` block whose top-left cell is `anchor`.
    pub const fn new(anchor: CellAddr, rows: u32, cols: u32) -> Self {
        Span { anchor, rows, cols }
    }
}

impl Span {
    /// Whether this span's inclusive block covers `addr` — the covering-rect
    /// test [`SparseGridModel::span_at`] scans the sparse store with.
    ///
    /// Subtraction form (`addr.row - anchor.row < rows`, guarded by the `>=`
    /// check) so a span touching the last `u32` line never overflows the
    /// `anchor + extent` sum — `(u32::MAX, u32::MAX)` is a VALID address and
    /// must be queryable.
    fn covers(&self, addr: CellAddr) -> bool {
        addr.row >= self.anchor.row
            && addr.row - self.anchor.row < self.rows
            && addr.col >= self.anchor.col
            && addr.col - self.anchor.col < self.cols
    }

    /// The inclusive bottom-right corner of this span's block — the last covered
    /// address on each axis.
    ///
    /// Parenthesized as `anchor + (extent - 1)`: every recorded span has
    /// `rows >= 1` / `cols >= 1` and its last line `<= u32::MAX`, so this order
    /// never overflows — `anchor + extent - 1` would, for a span touching the
    /// last `u32` line.
    fn last(&self) -> CellAddr {
        CellAddr {
            row: self.anchor.row + (self.rows - 1),
            col: self.anchor.col + (self.cols - 1),
        }
    }

    /// Whether this span's block intersects `other`'s block — two inclusive
    /// blocks overlap iff they overlap on BOTH the row and the col axis (the
    /// overlap check [`SparseGridModel::merge`] rejects on).
    fn intersects(&self, other: &Span) -> bool {
        let (a, b) = (self.anchor, self.last());
        let (oa, ob) = (other.anchor, other.last());
        a.row <= ob.row && oa.row <= b.row && a.col <= ob.col && oa.col <= b.col
    }
}

/// The typed rejection [`SparseGridModel::merge`] returns instead of silently
/// overwriting or corrupting a span.
///
/// A rejection is never a silent overwrite: on `Err` the span store is
/// unchanged (no partial mutation, no notification). Exhaustive (policy P1): a
/// later rejection reason is a compile error in the caller's match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeError {
    /// The requested rect covers a cell already inside an existing span —
    /// merges must be disjoint. The existing span is left intact.
    Overlap,
    /// The requested rect is inverted (`r1 < r0` or `c1 < c0`) — it describes
    /// no block —, has an OPEN far edge (a merge is a finite block), or its
    /// extent is unrepresentable (a full-axis rect of 2³² lines exceeds `u32`).
    /// Nothing is recorded.
    InvalidRect,
}

impl std::fmt::Display for MergeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Overlap => "the merge overlaps an existing span",
            Self::InvalidRect => "the merge rect is inverted, open-ended or too large",
        })
    }
}

impl std::error::Error for MergeError {}

/// A change to a [`SparseGridModel`] — the 2D sibling of
/// [`TableChange`](crate::TableChange) (`src/table.rs:80`).
///
/// Emitted synchronously inside the mutation call to every registered
/// listener, in registration order. Exhaustive (policy P1): a variant a
/// future change adds (the structure ops added the six `Rows*`/`Cols*` arms
/// below, then `SpanChanged`) is a compile error in every listener's match.
///
/// `PartialEq` is load-bearing: the behavioral spy asserts a captured
/// `Vec<GridChange>` `contains(&GridChange::RowsInserted { start, len })`;
/// `Clone` lets that spy push each observed change into its buffer (the
/// [`ListChange`](crate::ListChange)-derive idiom).
#[derive(Debug, Clone, PartialEq)]
pub enum GridChange {
    /// The cell at `(row, col)` was updated; a view may repaint just that cell.
    /// Carries the `u32` `row`/`col` so a listener repaints exactly that cell.
    // The `row`/`col` payload is documented by the variant doc above and kept on
    // ONE line: the p7-7-01 witness pins the exact inline
    // `CellUpdated { row: u32, col: u32 }` shape (a multiline form would let
    // rustfmt add a trailing comma and diverge). `missing_docs` is scoped here
    // rather than splitting the fields across lines.
    #[allow(missing_docs)]
    CellUpdated { row: u32, col: u32 },

    /// `len` rows were inserted starting at row `start`; every occupied cell with
    /// `row >= start` shifted DOWN by `len` (emitted by
    /// [`SparseGridModel::insert_rows`]). A view repaints from `start` onward.
    #[allow(missing_docs)]
    RowsInserted { start: u32, len: u32 },

    /// The `len` rows in `[start, start + len)` were removed; every occupied cell
    /// below the band shifted UP by `len` (emitted by
    /// [`SparseGridModel::remove_rows`]). A view repaints from `start` onward.
    #[allow(missing_docs)]
    RowsRemoved { start: u32, len: u32 },

    /// The `len`-row band at `from` was relocated to land at `to`
    /// (remove-then-insert in the post-removal coordinate space — the
    /// [`ListChange::Moved`](crate::ListChange) payload shape, emitted by
    /// [`SparseGridModel::move_rows`]). A view repaints the union of the vacated
    /// and landed bands.
    #[allow(missing_docs)]
    RowsMoved { from: u32, to: u32, len: u32 },

    /// `len` cols were inserted starting at col `start`; every occupied cell with
    /// `col >= start` shifted RIGHT by `len` (emitted by
    /// [`SparseGridModel::insert_cols`]). A view repaints from `start` onward.
    #[allow(missing_docs)]
    ColsInserted { start: u32, len: u32 },

    /// The `len` cols in `[start, start + len)` were removed; every occupied cell
    /// right of the band shifted LEFT by `len` (emitted by
    /// [`SparseGridModel::remove_cols`]). A view repaints from `start` onward.
    #[allow(missing_docs)]
    ColsRemoved { start: u32, len: u32 },

    /// The `len`-col band at `from` was relocated to land at `to`
    /// (remove-then-insert in the post-removal coordinate space, emitted by
    /// [`SparseGridModel::move_cols`]). A view repaints the union of the vacated
    /// and landed bands.
    #[allow(missing_docs)]
    ColsMoved { from: u32, to: u32, len: u32 },

    /// A merged-cell [`Span`] anchored at `anchor` was recorded (emitted by
    /// [`SparseGridModel::merge`]). A view repaints the merged block as one
    /// region; it reads the block extent back through
    /// [`SparseGridModel::span_at`]`(anchor)`. Carries only the `anchor`
    /// [`CellAddr`] (the top-left) — the extent is a store lookup, not part of
    /// the change, so the arm stays the `CellUpdated`-shaped precise-address
    /// payload.
    #[allow(missing_docs)]
    SpanChanged { anchor: CellAddr },

    /// A transaction wrote these precise destinations; observers see every
    /// committed value before this single notification is delivered.
    CellsUpdated {
        /// Written addresses, sorted row-major and deduplicated.
        cells: Vec<CellAddr>,
    },

    /// Row-height or column-width metadata changed. Cell content and damage
    /// versions are unchanged; views must refresh their prepared axes.
    GeometryChanged,

    /// The model changed in a way that cannot be described as a composition of
    /// the more precise variants; views must rebuild from scratch.
    Reset,
}

/// One stored cell: its content plus the monotone model `version` at which it
/// was last written — the per-cell tier of the 2D damage discipline.
///
/// [`SparseGridModel::set_cell`] stamps this slot with the model counter's new
/// value on every write; [`SparseGridModel::cell_version`] reads it back (an
/// unoccupied address has no `GridCell`, so its cell version is the sparse
/// default `0`).
#[derive(Debug, Clone)]
pub struct GridCell<C> {
    /// The cell's content payload.
    pub content: C,
    /// The model version at which this cell was last written — stamped by
    /// [`SparseGridModel::set_cell`] and read by
    /// [`SparseGridModel::cell_version`].
    pub version: u64,
}

/// A stable, model-minted identity for a heavy cell payload — the token that
/// [`CellContent::Paragraph`] and [`CellContent::Widget`] carry INLINE.
///
/// # Identity vs. payload — the DAG-safety split
///
/// `openapp-text` and `openapp-widget` sit **above** `openapp-model` in the
/// crate DAG, so a [`CellContent`] cell can never embed a styled-paragraph
/// buffer or a `Box<dyn Widget>` directly. Instead the model owns only the
/// **identity** — this `ContentId` — while the **payload data** (the styled
/// paragraph buffer, the widget instance) is owned by the consumer tier, keyed
/// by the same `ContentId`. The model thereby keeps its deps
/// (`openapp-signals` + `openapp-trace` + `log`) with no upward edge.
///
/// A `u64` newtype is what makes the identity **copyable**, **comparable**, and
/// **monotone-mintable** — a stable token, not a position/path/address. Minted
/// once via [`SparseGridModel::mint_content_id`] (the `RichDocModel::mint_id`
/// one-monotone-counter discipline), it is DISTINCT from every other cell's id
/// and STABLE across an unrelated cell's mutation, because it is stored ON the
/// cell rather than recomputed from the cell's address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ContentId(u64);

/// The blessed pillar-1 content abstraction of a grid cell — the default
/// content parameter of [`SparseGridModel`].
///
/// A cell is one of four things:
///
/// - [`Empty`](CellContent::Empty) — the sparse-hole arm for an un-set cell.
/// - [`Value`](CellContent::Value) — the typed-value fast path. It **reuses**
///   the existing [`CellValue`](crate::CellValue) (`src/cell_value.rs`) inline
///   — no fork.
/// - [`Paragraph`](CellContent::Paragraph) — a styled-paragraph handle. Carries
///   only a [`ContentId`]; the paragraph buffer lives in the consumer tier
///   keyed by that id.
/// - [`Widget`](CellContent::Widget) — the any-widget escape hatch. Carries only
///   a [`ContentId`]; the widget instance lives in the consumer tier keyed by
///   that id.
///
/// The `Paragraph`/`Widget` arms carry the [`ContentId`] **inline** — storing
/// the id ON the cell (never recomputing it from the cell's address) is what
/// keeps a cell's identity STABLE across an unrelated cell's mutation. Carrying
/// only the `u64` handle (no `openapp-text`/`openapp-widget` type) is what keeps
/// `openapp-model` free of an upward DAG edge.
///
/// Exhaustive (policy P1): a content arm added later is a compile error in
/// every renderer's match.
#[derive(Debug, Clone, PartialEq)]
pub enum CellContent {
    /// An un-set cell — the sparse-hole arm.
    Empty,
    /// A typed value cell, reusing the existing [`CellValue`](crate::CellValue)
    /// inline (no fork).
    Value(CellValue),
    /// A styled-paragraph cell. Carries a model-minted [`ContentId`] INLINE; the
    /// paragraph payload is owned by the consumer tier keyed by this id.
    Paragraph(ContentId),
    /// An any-widget cell — the escape hatch. Carries a model-minted
    /// [`ContentId`] INLINE; the widget instance is owned by the consumer tier
    /// keyed by this id, so `openapp-model` gains no dep on `openapp-widget`.
    Widget(ContentId),
}

impl ContentId {
    /// The id with the raw value `raw`. [`SparseGridModel::mint_content_id`]
    /// is the door that mints a fresh, distinct one.
    pub const fn new(raw: u64) -> Self {
        ContentId(raw)
    }

    /// The raw value ([`Self::new`]'s inverse).
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// The default per-column width, in logical pixels, a column reports before any
/// resize override is written. Read by [`col_width`](SparseGridModel::col_width)
/// for every column absent from the sparse
/// [`col_widths`](SparseGridModel::col_widths) override map.
pub const DEFAULT_COL_WIDTH: f32 = 80.0;

/// The minimum per-column width, in logical pixels.
/// [`set_col_width`](SparseGridModel::set_col_width) clamps every write to this
/// floor (and coerces a non-finite width to it), so a degenerate divider drag
/// (`0.0` / negative / `NaN`) can never collapse or non-finitize a column — the
/// `finitize_length(..).max(COLUMN_MIN_WIDTH)` discipline `TableView` already uses.
pub const COLUMN_MIN_WIDTH: f32 = 8.0;

/// The minimum per-row height, in logical pixels — the row-axis mirror of
/// [`COLUMN_MIN_WIDTH`]. [`set_row_height`](SparseGridModel::set_row_height)
/// clamps every write to this floor (and coerces a non-finite height to it), so a
/// degenerate row-divider drag (`0.0` / negative / `NaN`) can never collapse or
/// non-finitize a row.
pub const ROW_MIN_HEIGHT: f32 = 8.0;

/// The grid model — the sparse `VecModel` sibling.
///
/// Cells live in a `HashMap<CellAddr, GridCell<C>>`, so only OCCUPIED addresses
/// are stored and [`occupied_cell_count`](SparseGridModel::occupied_cell_count)
/// is the map's cardinality — never proportional to the `(row, col)` address
/// space. Mutations emit precise [`GridChange`]s synchronously through the
/// reused `Notifier<GridChange>` (the [`VecModel`](crate::VecModel) DD-03a
/// contract).
///
/// The content parameter `C` defaults to the blessed [`CellContent`] enum — the
/// framework's pillar-1 content abstraction. An advanced consumer names its own
/// `C`; the model stores it without reading it.
///
/// # Col-width resize metadata
///
/// The model also carries persistent per-column width RESIZE METADATA
/// ([`set_col_width`](Self::set_col_width) / [`col_width`](Self::col_width)),
/// stored as a sparse `HashMap<u32, f32>` of overrides over the
/// `DEFAULT_COL_WIDTH` extent — a million un-resized columns cost nothing,
/// mirroring the sparse-override discipline the cell/version maps use. This is a
/// SEPARATE map from cell storage, versions, and spans: a resize touches no cell
/// and bumps no model version. The header-divider drag of a `SheetView` routes
/// into `set_col_width`; the paint/hit-test path reads `col_width`.
pub struct SparseGridModel<C = CellContent> {
    cell_transaction_depth: Cell<usize>,
    cell_transaction_pending: RefCell<Vec<CellAddr>>,
    /// The sparse store. Only occupied addresses are inserted, so cardinality
    /// is `map.len()`. `RefCell` gives the `&self` interior mutability the
    /// VecModel-style synchronous-emit mutators need.
    cells: RefCell<HashMap<CellAddr, GridCell<C>>>,
    /// Built lazily for ordered row queries; ordinary grid users pay no index allocation.
    row_cells: RefCell<Option<RowCellIndex>>,
    /// The sparse merged-cell store — [`Span`]s keyed by their top-left
    /// [`anchor`](Span::anchor). Only OCCUPIED anchors are inserted (a merge
    /// records exactly one entry), so a million unmerged cells allocate nothing.
    /// [`span_at`](Self::span_at) resolves any covered address to its anchor
    /// `Span` by a covering-rect scan over this map; [`merge`](Self::merge)
    /// rejects an overlapping insert.
    spans: RefCell<HashMap<CellAddr, Span>>,
    /// The reused crate-private listener registry + DD5 re-entrant guard
    /// (`src/subscription.rs:176`), exactly as `VecModel` owns
    /// `Notifier<ListChange>`.
    notifier: Notifier<GridChange>,
    structure: RefCell<Vec<StructureObserver>>,
    /// The single monotone model version counter — the SSOT of the 2D damage
    /// discipline. Bumped exactly once per mutation; the resulting value is
    /// stamped onto the touched cell + [`row_versions`](Self::row_versions) +
    /// [`col_versions`](Self::col_versions).
    version: Cell<u64>,
    /// Sparse per-row damage tier: `row_versions[r]` is the model version at
    /// which row `r` was last touched. Only touched rows hold a key; an absent
    /// row reads the default `0` (a million untouched rows allocate nothing).
    row_versions: RefCell<HashMap<u32, u64>>,
    /// Sparse per-col damage tier: `col_versions[c]` is the model version at
    /// which col `c` was last touched. Only touched cols hold a key; an absent
    /// col reads the default `0` (a million untouched cols allocate nothing).
    col_versions: RefCell<HashMap<u32, u64>>,
    /// The monotone [`ContentId`] mint counter — the next id
    /// [`mint_content_id`](Self::mint_content_id) will hand out. Interior-mutable
    /// (`Cell<u64>`) because the mint helper runs behind `&self` (the VecModel
    /// synchronous-emit shape). Each mint reads then increments it, so two mints
    /// read two different values ⇒ two DISTINCT ids (the `RichDocModel::mint_id`
    /// discipline).
    next_content_id: Cell<u64>,
    /// Sparse per-column width resize metadata: `col_widths[c]` is the width
    /// override written for column `c` by [`set_col_width`](Self::set_col_width).
    /// Only RESIZED columns hold a key; an absent column reads
    /// [`DEFAULT_COL_WIDTH`] (a million un-resized columns allocate nothing —
    /// the same sparse-override discipline the cell/version maps use). Held in a
    /// `RefCell` for the `&self` interior mutability the VecModel-style mutators
    /// need, and kept SEPARATE from cell storage so a resize perturbs no cell,
    /// version, or span.
    col_widths: RefCell<HashMap<u32, f32>>,
    /// Sparse per-row height resize metadata — the row-axis MIRROR of
    /// [`col_widths`](Self::col_widths): `row_heights[r]` is the height override
    /// written for row `r` by [`set_row_height`](Self::set_row_height). Only
    /// RESIZED rows hold a key; an absent row has no model height — its view
    /// sizes it (a million un-resized rows allocate nothing). Kept SEPARATE from cell storage
    /// so a resize perturbs no cell, version, or span.
    row_heights: RefCell<HashMap<u32, f32>>,
}

impl<C> SparseGridModel<C> {
    /// Construct an empty sparse grid model.
    pub fn new() -> Self {
        SparseGridModel {
            cell_transaction_depth: Cell::new(0),
            cell_transaction_pending: RefCell::new(Vec::new()),
            cells: RefCell::new(HashMap::new()),
            row_cells: RefCell::new(None),
            spans: RefCell::new(HashMap::new()),
            notifier: Notifier::new(),
            structure: RefCell::new(Vec::new()),
            version: Cell::new(0),
            row_versions: RefCell::new(HashMap::new()),
            col_versions: RefCell::new(HashMap::new()),
            next_content_id: Cell::new(0),
            col_widths: RefCell::new(HashMap::new()),
            row_heights: RefCell::new(HashMap::new()),
        }
    }

    /// Mint a fresh, monotone [`ContentId`] for a heavy cell payload.
    ///
    /// Reads the `next_content_id` counter, increments
    /// it, and returns the pre-increment value — the `RichDocModel::mint_id`
    /// one-monotone-counter discipline (`rich_doc.rs:401-403`) behind `&self`
    /// interior mutability. Because each call reads a fresh counter value, two
    /// mints return DISTINCT ids — the distinctness half of stable cell identity.
    pub fn mint_content_id(&self) -> ContentId {
        let id = self.next_content_id.get();
        self.next_content_id.set(id + 1);
        ContentId(id)
    }

    /// Mint a fresh [`ContentId`] and wrap it as a [`CellContent::Paragraph`]
    /// cell — the styled-paragraph entry point. Pass the result to
    /// [`set_cell`](Self::set_cell) to store it inline at an address; the
    /// paragraph payload is owned by the consumer tier keyed by the minted id.
    pub fn new_paragraph_cell(&self) -> CellContent {
        CellContent::Paragraph(self.mint_content_id())
    }

    /// Mint a fresh [`ContentId`] and wrap it as a [`CellContent::Widget`] cell
    /// — the any-widget escape hatch. Pass the result to
    /// [`set_cell`](Self::set_cell) to store it inline at an address; the widget
    /// instance is owned by the consumer tier keyed by the minted id.
    pub fn new_widget_cell(&self) -> CellContent {
        CellContent::Widget(self.mint_content_id())
    }

    /// Insert or replace the cell at `addr`, stamp the 2D damage tiers, then
    /// emit [`GridChange::CellUpdated`] synchronously before returning.
    ///
    /// Mirrors [`VecModel::update`](crate::VecModel) (`src/vec_model.rs:129`,
    /// DD-03a): take the store's `borrow_mut`, insert the `GridCell` at `addr`
    /// (only the occupied address enters the map), **release the borrow**, then
    /// `bump_and_stamp` the model counter ONCE and stamp the touched
    /// cell/row/col to it, then `notify` the precise change. Every
    /// borrow is released before `notify` so a re-entrant listener never finds a
    /// live borrow.
    pub fn set_cell(&self, addr: CellAddr, content: C) {
        // Insert-and-release: the `borrow_mut()` temporary is dropped at the
        // end of this statement, before the stamp/notify below. The `version`
        // slot is filled by `bump_and_stamp` below (it is `0` for the instant
        // between insert and stamp, both inside this call).
        self.cells.borrow_mut().insert(
            addr,
            GridCell {
                content,
                version: 0,
            },
        );
        if let Some(rows) = self.row_cells.borrow_mut().as_mut() {
            rows.entry(addr.row).or_default().insert(addr.col);
        }
        // Bump the single model counter once and stamp the touched cell/row/col
        // to it — each borrow is taken and released within the helper.
        self.bump_and_stamp(addr);
        if self.cell_transaction_depth.get() == 0 {
            self.notifier.notify(&GridChange::CellUpdated {
                row: addr.row,
                col: addr.col,
            });
        } else {
            self.cell_transaction_pending.borrow_mut().push(addr);
        }
    }

    /// Workspace attachment hook, delivered after storage remapping and before public notifications.
    /// The caller must retain the listener; the model holds only a weak reference.
    #[cfg(any(test, feature = "__runtime-internal"))]
    #[doc(hidden)]
    pub fn __subscribe_structure(&self, listener: std::rc::Rc<dyn Fn(&GridStructure)>) {
        self.structure
            .borrow_mut()
            .push(std::rc::Rc::downgrade(&listener));
    }

    fn publish_structure(&self, change: &GridStructure) {
        let listeners: Vec<_> = {
            let mut slots = self.structure.borrow_mut();
            slots.retain(|slot| slot.strong_count() != 0);
            slots.iter().filter_map(std::rc::Weak::upgrade).collect()
        };
        for listener in listeners {
            listener(change);
        }
    }

    /// Group cell writes into one synchronous content notification. Nested
    /// brackets join the outer action; a panic still publishes landed writes.
    /// Pending addresses follow structural row/column edits; deleted addresses
    /// are discarded. Cell/row/column versions remain per-write stamps.
    pub fn with_cell_transaction<R>(&self, write: impl FnOnce() -> R) -> R {
        self.cell_transaction_depth
            .set(self.cell_transaction_depth.get() + 1);
        let transaction = CellTransaction(self);
        let result = write();
        drop(transaction);
        result
    }

    /// Bump the single monotone model counter ONCE, stamp the resulting version
    /// onto the touched cell + its row + its col, and return that version.
    ///
    /// This is the 2D damage discipline's SSOT helper: one `+1` bump, three
    /// tier stamps (cell/row/col). The touched cell (if occupied) gets the new
    /// version; the sparse per-row / per-col maps get a key at `addr.row` /
    /// `addr.col` — untouched lines keep no key and read their default `0`. Each
    /// borrow is released within this call so no borrow is held across the
    /// caller's `notify`. The structure ops and the content writes
    /// reuse THIS helper rather than re-deriving the stamp discipline.
    fn bump_and_stamp(&self, addr: CellAddr) -> u64 {
        let version = self.version.get().wrapping_add(1);
        self.version.set(version);
        // Cell tier: stamp the just-inserted GridCell. A caller that bumps
        // without an occupied cell at `addr` (a future structure op) simply
        // skips this stamp; the row/col tiers below still record the damage.
        if let Some(cell) = self.cells.borrow_mut().get_mut(&addr) {
            cell.version = version;
        }
        // Row + col tiers: sparse insert (only the touched line gets a key).
        self.row_versions.borrow_mut().insert(addr.row, version);
        self.col_versions.borrow_mut().insert(addr.col, version);
        version
    }

    /// Record a merged-cell [`Span`] over the inclusive rect `rect`, then emit
    /// [`GridChange::SpanChanged`]`{ anchor }` synchronously before returning.
    ///
    /// The anchor is the top-left `(rect.r0, rect.c0)`; the extent is
    /// `rows = rect.r1 - rect.r0 + 1`, `cols = rect.c1 - rect.c0 + 1`. On success
    /// the `Span` is inserted into the sparse anchor-keyed store, the model
    /// version is bumped ONCE and stamped onto every row/col line the merge
    /// extent covers (the damage discipline), and the notification is
    /// delivered — the [`VecModel::update`](crate::VecModel) synchronous-emit
    /// shape (`src/vec_model.rs:129`), with the store borrow released before
    /// `notify`.
    ///
    /// # Errors
    ///
    /// - [`MergeError::InvalidRect`] if `rect` is inverted (`r1 < r0` or
    ///   `c1 < c0`), has an open far edge (`None`: a merge is a finite block),
    ///   or its extent is unrepresentable (a full-axis rect of 2³²
    ///   lines exceeds `u32`) — no block, nothing recorded.
    /// - [`MergeError::Overlap`] if `rect` covers any cell already inside an
    ///   existing span — merges must be disjoint. This is a **typed rejection,
    ///   never a silent overwrite**: on `Err` the span store is unchanged, the
    ///   model version is not bumped, and no notification is emitted.
    fn merge_candidate(&self, rect: CellRect) -> Result<Span, MergeError> {
        // Card `w7-11`: an open far edge describes no finite block.
        let (Some(r1), Some(c1)) = (rect.r1, rect.c1) else {
            return Err(MergeError::InvalidRect);
        };
        if r1 < rect.r0 || c1 < rect.c0 {
            return Err(MergeError::InvalidRect);
        }
        // Extent representability: a full-axis rect (`r0 == 0, r1 == u32::MAX`)
        // describes 2³² lines — one more than `u32` can hold — so it is
        // rejected as InvalidRect rather than overflowing the `+ 1`. The
        // subtractions cannot underflow (the inversion check above).
        let (Some(rows), Some(cols)) =
            ((r1 - rect.r0).checked_add(1), (c1 - rect.c0).checked_add(1))
        else {
            return Err(MergeError::InvalidRect);
        };
        let anchor = CellAddr {
            row: rect.r0,
            col: rect.c0,
        };
        let candidate = Span { anchor, rows, cols };
        // Overlap check: scan the sparse store, reject if any existing span's
        // block intersects the candidate's block. Two inclusive blocks intersect
        // iff they overlap on BOTH axes. The borrow is scoped so it is released
        // before the mutating insert below.
        {
            let spans = self.spans.borrow();
            if spans.values().any(|s| candidate.intersects(s)) {
                return Err(MergeError::Overlap);
            }
        }
        Ok(candidate)
    }

    /// Validate a finite disjoint merge without mutation or notification.
    pub fn can_merge(&self, rect: CellRect) -> Result<(), MergeError> {
        self.merge_candidate(rect).map(|_| ())
    }

    /// Insert one validated span, preserving every original covered cell.
    pub fn merge(&self, rect: CellRect) -> Result<(), MergeError> {
        let candidate = self.merge_candidate(rect)?;
        let anchor = candidate.anchor;
        let CellAddr { row: r1, col: c1 } = candidate.last();
        // Insert-and-release: the `borrow_mut()` temporary is dropped at the end
        // of this statement, before the stamp/notify below.
        self.spans.borrow_mut().insert(anchor, candidate);
        // Bump the single model counter once, then stamp every line the merge
        // extent covers (the 2D damage discipline, on the merge extent).
        let version = self.bump_version();
        {
            let mut rows_v = self.row_versions.borrow_mut();
            for row in rect.r0..=r1 {
                rows_v.insert(row, version);
            }
        }
        {
            let mut cols_v = self.col_versions.borrow_mut();
            for col in rect.c0..=c1 {
                cols_v.insert(col, version);
            }
        }
        self.notifier.notify(&GridChange::SpanChanged { anchor });
        Ok(())
    }

    /// Snapshot the occupied merged blocks in anchor order. Cell values are
    /// independent of this geometry and are never removed by span projection.
    #[must_use]
    pub fn spans(&self) -> Vec<Span> {
        self.notifier.reactivity().track_content();
        let mut spans: Vec<_> = self.spans.borrow().values().copied().collect();
        spans.sort_by_key(|s| (s.anchor.row, s.anchor.col));
        spans
    }

    /// Atomically project a complete set of disjoint merged blocks. Equal input
    /// is a no-op. Invalid extents or overlap leave geometry, values, versions
    /// and notifications unchanged. Successful replacement bumps the version
    /// once and publishes each changed anchor after releasing the store borrow.
    pub fn replace_spans(&self, spans: &[Span]) -> Result<(), MergeError> {
        let mut next = HashMap::<CellAddr, Span>::new();
        for span in spans {
            if span.rows == 0
                || span.cols == 0
                || span.anchor.row.checked_add(span.rows - 1).is_none()
                || span.anchor.col.checked_add(span.cols - 1).is_none()
            {
                return Err(MergeError::InvalidRect);
            }
            if next.values().any(|other| span.intersects(other)) {
                return Err(MergeError::Overlap);
            }
            next.insert(span.anchor, *span);
        }
        let changed = {
            let old = self.spans.borrow();
            old.values()
                .filter(|v| next.get(&v.anchor) != Some(*v))
                .chain(next.values().filter(|v| old.get(&v.anchor) != Some(*v)))
                .copied()
                .collect::<Vec<_>>()
        };
        if changed.is_empty() {
            return Ok(());
        }
        *self.spans.borrow_mut() = next;
        let version = self.bump_version();
        for span in &changed {
            for row in span.anchor.row..=span.last().row {
                self.row_versions.borrow_mut().insert(row, version);
            }
            for col in span.anchor.col..=span.last().col {
                self.col_versions.borrow_mut().insert(col, version);
            }
        }
        let anchors: std::collections::BTreeSet<_> = changed
            .iter()
            .map(|s| (s.anchor.row, s.anchor.col))
            .collect();
        for (row, col) in anchors {
            self.notifier.notify(&GridChange::SpanChanged {
                anchor: CellAddr::new(row, col),
            });
        }
        Ok(())
    }

    /// Resolve any covered address — the anchor OR any interior cell — to its
    /// top-left [`Span`], or `None` when `addr` is not inside any merged block.
    ///
    /// Scans the sparse span store (O(occupied spans)) for the block covering
    /// `addr` and returns the stored `Span`. Because the returned `Span` carries
    /// its top-left `anchor`, a query at an interior cell `(2,2)` yields the SAME
    /// `Span { anchor: (1,1), .. }` as a query at the anchor `(1,1)` — the
    /// interior→anchor resolution the merged-cell hit test and paint geometry
    /// consume. Returns `Option<Span>` (not a bool) so the resolved anchor rides
    /// back to the caller.
    pub fn span_at(&self, addr: CellAddr) -> Option<Span> {
        self.notifier.reactivity().track_content();
        self.spans
            .borrow()
            .values()
            .find(|s| s.covers(addr))
            .copied()
    }

    /// Remove the span covering this original address. Absent is inert.
    /// Covered content and original addresses are never moved or erased.
    pub fn unmerge(&self, addr: CellAddr) -> Option<Span> {
        let span = self.span_at(addr)?;
        self.spans.borrow_mut().remove(&span.anchor)?;
        let version = self.bump_version();
        let last = span.last();
        {
            let mut rows = self.row_versions.borrow_mut();
            for row in span.anchor.row..=last.row {
                rows.insert(row, version);
            }
        }
        {
            let mut cols = self.col_versions.borrow_mut();
            for col in span.anchor.col..=last.col {
                cols.insert(col, version);
            }
        }
        self.notifier.notify(&GridChange::SpanChanged {
            anchor: span.anchor,
        });
        Some(span)
    }

    /// Bump the single monotone model version counter ONCE and return the new
    /// value — the structure-op analogue of [`bump_and_stamp`](Self::bump_and_stamp)
    /// (one counter, incremented once per mutation).
    ///
    /// A structure op re-keys the per-row / per-col damage maps THROUGH
    /// [`remap_rows`](Self::remap_rows) / [`remap_cols`](Self::remap_cols), so
    /// each surviving line carries its prior last-touched version to its new
    /// index (a removed line's version entry is dropped). The model counter is
    /// the SSOT a consumer combines with the emitted structural [`GridChange`] to
    /// decide what to repaint; there is no dense per-line re-stamp (that would
    /// cost O(address-space), breaking the sparse invariant).
    fn bump_version(&self) -> u64 {
        let version = self.version.get().wrapping_add(1);
        self.version.set(version);
        version
    }

    /// Rebuild the sparse cell store and the per-row damage map under a row-index
    /// remap `f`: `f(old_row)` returns the cell's new row, or `None` to DROP it (a
    /// removed row).
    ///
    /// **O(occupied)** — the loop is over the `HashMap`'s LIVE entries, never the
    /// `u32` address range, so a million-row space with three occupied cells
    /// rebuilds three keys (the sparse-non-allocation invariant, preserved under
    /// structure ops). `f` must be injective on the surviving rows so no two old
    /// rows collide on one new row; the three callers (insert / remove / move) are
    /// each a permutation (or a permutation of a subset) of the row-index space.
    /// Pending cell addresses and row-height overrides follow the same remap.
    /// The per-row `HashMap<u32, u64>` version map is re-keyed the same way (a
    /// moved row carries its version to its new index); the per-col map is
    /// untouched (a row op does not move columns).
    fn remap_rows(&self, f: impl Fn(u32) -> Option<u32>) {
        {
            let mut cells = self.cells.borrow_mut();
            let old = std::mem::take(&mut *cells);
            let mut rebuilt = HashMap::with_capacity(old.len());
            for (addr, cell) in old {
                if let Some(new_row) = f(addr.row) {
                    rebuilt.insert(
                        CellAddr {
                            row: new_row,
                            col: addr.col,
                        },
                        cell,
                    );
                }
            }
            *cells = rebuilt;
        }
        *self.row_cells.borrow_mut() = None;
        let mut rows = self.row_versions.borrow_mut();
        let old = std::mem::take(&mut *rows);
        let mut rebuilt = HashMap::with_capacity(old.len());
        for (row, version) in old {
            if let Some(new_row) = f(row) {
                rebuilt.insert(new_row, version);
            }
        }
        *rows = rebuilt;
        drop(rows);
        let mut sizes = self.row_heights.borrow_mut();
        *sizes = std::mem::take(&mut *sizes)
            .into_iter()
            .filter_map(|(index, size)| f(index).map(|index| (index, size)))
            .collect();
        self.cell_transaction_pending
            .borrow_mut()
            .retain_mut(|addr| {
                if let Some(row) = f(addr.row) {
                    addr.row = row;
                    true
                } else {
                    false
                }
            });
    }

    /// The col-axis mirror of [`remap_rows`](Self::remap_rows): rebuild the cell
    /// store and the per-col damage map under a col-index remap `f` (`None`
    /// drops). Pending addresses and width overrides follow the same remap.
    /// O(occupied); the per-row map is untouched (a col op does not move rows).
    fn remap_cols(&self, f: impl Fn(u32) -> Option<u32>) {
        {
            let mut cells = self.cells.borrow_mut();
            let old = std::mem::take(&mut *cells);
            let mut rebuilt = HashMap::with_capacity(old.len());
            for (addr, cell) in old {
                if let Some(new_col) = f(addr.col) {
                    rebuilt.insert(
                        CellAddr {
                            row: addr.row,
                            col: new_col,
                        },
                        cell,
                    );
                }
            }
            *cells = rebuilt;
        }
        *self.row_cells.borrow_mut() = None;
        let mut cols = self.col_versions.borrow_mut();
        let old = std::mem::take(&mut *cols);
        let mut rebuilt = HashMap::with_capacity(old.len());
        for (col, version) in old {
            if let Some(new_col) = f(col) {
                rebuilt.insert(new_col, version);
            }
        }
        *cols = rebuilt;
        drop(cols);
        let mut sizes = self.col_widths.borrow_mut();
        *sizes = std::mem::take(&mut *sizes)
            .into_iter()
            .filter_map(|(index, size)| f(index).map(|index| (index, size)))
            .collect();
        self.cell_transaction_pending
            .borrow_mut()
            .retain_mut(|addr| {
                if let Some(col) = f(addr.col) {
                    addr.col = col;
                    true
                } else {
                    false
                }
            });
    }

    /// Adjust every recorded [`Span`] under a ROW-index remap `f` after a
    /// structure op — the span half of the O(occupied) remap contract.
    ///
    /// Each span's row extent `[anchor.row ..= anchor.row + rows - 1]` is mapped
    /// row-by-row through the SAME `f` the cell store used, then re-anchored:
    ///
    /// - **insert / remove** (`drop_if_torn == false`): the new span is the
    ///   bounding box of the surviving row images. An insert *inside* a span
    ///   grows it to cover the inserted rows (the images straddle the gap, so the
    ///   bounding box fills it); a remove *inside* a span shrinks it (removed rows
    ///   map to `None`, the survivors stay contiguous); a span whose rows all map
    ///   to `None` is DROPPED (its block was fully removed).
    /// - **move** (`drop_if_torn == true`): a `move` permutes rows, so it can
    ///   TEAR a span whose block does not relocate as one contiguous unit. A span
    ///   whose row images are non-contiguous is INVALIDATED (dropped) rather than
    ///   silently corrupted into a wrong bounding box; a span that moves as a unit
    ///   (or is untouched) is kept at its new anchor.
    ///
    /// O(occupied spans × merge height); the per-col extent is untouched (a row
    /// op does not move columns). Anchor keys are rebuilt because the top-left
    /// may shift.
    fn remap_span_rows(&self, f: impl Fn(u32) -> Option<u32>, drop_if_torn: bool) {
        let mut spans = self.spans.borrow_mut();
        let old = std::mem::take(&mut *spans);
        let mut rebuilt = HashMap::with_capacity(old.len());
        for span in old.into_values() {
            let anchor_row = span.anchor.row;
            let mut lo = u32::MAX;
            let mut hi = 0u32;
            let mut survivors = 0u32;
            // Inclusive range to the span's last covered row: the exclusive
            // `anchor + rows` end would overflow for a span touching the last
            // `u32` line (`Span::last` is overflow-safe by construction).
            for row in anchor_row..=span.last().row {
                if let Some(new_row) = f(row) {
                    lo = lo.min(new_row);
                    hi = hi.max(new_row);
                    survivors += 1;
                }
            }
            if survivors == 0 {
                continue; // whole block removed → drop
            }
            let new_rows = hi - lo + 1;
            if drop_if_torn && (survivors != span.rows || new_rows != span.rows) {
                continue; // a move tore the block → invalidate
            }
            let new_anchor = CellAddr {
                row: lo,
                col: span.anchor.col,
            };
            rebuilt.insert(
                new_anchor,
                Span {
                    anchor: new_anchor,
                    rows: new_rows,
                    cols: span.cols,
                },
            );
        }
        *spans = rebuilt;
    }

    /// The col-axis mirror of [`remap_span_rows`](Self::remap_span_rows): adjust
    /// every span's col extent under a col-index remap `f` (the per-row extent is
    /// untouched — a col op does not move rows). Same insert-grows / remove-shrinks
    /// / move-tears-invalidate semantics.
    fn remap_span_cols(&self, f: impl Fn(u32) -> Option<u32>, drop_if_torn: bool) {
        let mut spans = self.spans.borrow_mut();
        let old = std::mem::take(&mut *spans);
        let mut rebuilt = HashMap::with_capacity(old.len());
        for span in old.into_values() {
            let anchor_col = span.anchor.col;
            let mut lo = u32::MAX;
            let mut hi = 0u32;
            let mut survivors = 0u32;
            // Inclusive range to the span's last covered col (the col mirror of
            // the overflow-safe row loop above).
            for col in anchor_col..=span.last().col {
                if let Some(new_col) = f(col) {
                    lo = lo.min(new_col);
                    hi = hi.max(new_col);
                    survivors += 1;
                }
            }
            if survivors == 0 {
                continue; // whole block removed → drop
            }
            let new_cols = hi - lo + 1;
            if drop_if_torn && (survivors != span.cols || new_cols != span.cols) {
                continue; // a move tore the block → invalidate
            }
            let new_anchor = CellAddr {
                row: span.anchor.row,
                col: lo,
            };
            rebuilt.insert(
                new_anchor,
                Span {
                    anchor: new_anchor,
                    rows: span.rows,
                    cols: new_cols,
                },
            );
        }
        *spans = rebuilt;
    }

    /// Insert `len` empty rows starting at row `start`: every occupied cell with
    /// `row >= start` re-keys to `row + len` (the O(occupied) address REMAP), then
    /// emit [`GridChange::RowsInserted`]`{ start, len }` synchronously before
    /// returning.
    ///
    /// Mirrors [`VecModel::move_item`](crate::VecModel)'s discipline
    /// (`src/vec_model.rs`): the store is rebuilt inside a scoped borrow that is
    /// released BEFORE `notify` (a listener may re-read the model), and the emit
    /// is synchronous. Content re-reads at the SHIFTED address through
    /// [`cell`](Self::cell) — never a returned index. `len == 0` is a **no-op**
    /// (no observable change, nothing emitted — the `move_item` no-op rule).
    ///
    /// # Bounds
    ///
    /// `start` may be any row (rows are inserted at any point of the unbounded
    /// `u32` address space). The caller must keep `row + len` within `u32` for
    /// every TOUCHED `row >= start` — occupied cells, damage-stamped rows
    /// ([`row_version`](Self::row_version) keys), and recorded span extents all
    /// shift through the same remap. A shift past `u32::MAX` is a caller error:
    /// the add overflows (panicking in debug builds), and a model that panicked
    /// mid-rebuild must be treated as poisoned.
    pub fn insert_rows(&self, start: u32, len: u32) {
        if len == 0 {
            return;
        }
        let change = GridStructure::Insert {
            rows: true,
            start,
            len,
        };
        let remap = |index| change.index(index);
        self.remap_rows(remap);
        // Span adjustment (p7-7-04): shift spans below `start` down by `len`;
        // grow a span the insert lands inside; an insert never removes rows, so
        // no span is torn (`drop_if_torn = false`).
        self.remap_span_rows(remap, false);
        self.publish_structure(&change);
        self.bump_version();
        self.notifier
            .notify(&GridChange::RowsInserted { start, len });
    }

    /// Remove the `len` rows in `[start, start + len)`: cells in the band are
    /// dropped and every occupied cell with `row >= start + len` re-keys to
    /// `row - len` (O(occupied) REMAP), then emit
    /// [`GridChange::RowsRemoved`]`{ start, len }` synchronously.
    ///
    /// `len == 0` is a no-op. The scoped-borrow-then-synchronous-emit discipline
    /// matches [`insert_rows`](Self::insert_rows).
    ///
    /// # Bounds
    ///
    /// The caller must keep `start + len` within `u32`.
    pub fn remove_rows(&self, start: u32, len: u32) {
        if len == 0 {
            return;
        }
        let change = GridStructure::Remove {
            rows: true,
            start,
            len,
        };
        let remap = |index| change.index(index);
        self.remap_rows(remap);
        // Span adjustment (p7-7-04): shrink a span the removed band cuts into
        // (removed rows map to `None`, survivors stay contiguous), drop a span
        // whose rows are all removed, shift survivors up. Removal leaves survivors
        // contiguous, so `drop_if_torn = false` (the bounding box is exact).
        self.remap_span_rows(remap, false);
        self.publish_structure(&change);
        self.bump_version();
        self.notifier
            .notify(&GridChange::RowsRemoved { start, len });
    }

    /// Relocate the `len`-row band at `from` so it lands at `to`, the 2D
    /// generalization of [`VecModel::move_item`](crate::VecModel): remove the band
    /// then re-insert it at `to` in the POST-REMOVAL coordinate space, then emit
    /// [`GridChange::RowsMoved`]`{ from, to, len }` synchronously.
    ///
    /// The row-index map is a permutation, so every occupied cell re-keys with no
    /// collision (O(occupied)). `len == 0` or `from == to` is a **no-op** (the
    /// identity permutation — nothing emitted, the `move_item` no-op rule).
    ///
    /// # Bounds
    ///
    /// `to` is in the post-removal coordinate space (as in `move_item`). The
    /// caller keeps the landed band `[to, to + len)` and the shifted lines within
    /// `u32`.
    pub fn move_rows(&self, from: u32, to: u32, len: u32) {
        if len == 0 || from == to {
            return;
        }
        let change = GridStructure::Move {
            rows: true,
            from,
            to,
            len,
        };
        let remap = |index| change.index(index);
        self.remap_rows(remap);
        // Span adjustment (p7-7-04): a move permutes rows, so a span that does
        // not relocate as one contiguous unit is TORN — `drop_if_torn = true`
        // invalidates it rather than corrupting it into a wrong bounding box; a
        // span that moves as a unit (or is untouched) keeps its new anchor.
        self.remap_span_rows(remap, true);
        self.publish_structure(&change);
        self.bump_version();
        self.notifier
            .notify(&GridChange::RowsMoved { from, to, len });
    }

    /// Insert `len` empty cols starting at col `start` — the col-axis mirror of
    /// [`insert_rows`](Self::insert_rows). Every occupied cell with `col >= start`
    /// re-keys to `col + len`, then emit
    /// [`GridChange::ColsInserted`]`{ start, len }` synchronously. `len == 0` is a
    /// no-op.
    ///
    /// # Bounds
    ///
    /// The caller keeps `col + len` within `u32` for every TOUCHED `col >= start`
    /// (occupied cells, damage-stamped cols, and recorded span extents — the
    /// [`insert_rows`](Self::insert_rows) bounds rule, col-mirrored).
    pub fn insert_cols(&self, start: u32, len: u32) {
        if len == 0 {
            return;
        }
        let change = GridStructure::Insert {
            rows: false,
            start,
            len,
        };
        let remap = |index| change.index(index);
        self.remap_cols(remap);
        // Span adjustment (p7-7-04): the col-axis mirror of `insert_rows` — shift
        // spans right of `start`, grow a span the insert lands inside; an insert
        // tears nothing (`drop_if_torn = false`).
        self.remap_span_cols(remap, false);
        self.publish_structure(&change);
        self.bump_version();
        self.notifier
            .notify(&GridChange::ColsInserted { start, len });
    }

    /// Remove the `len` cols in `[start, start + len)` — the col-axis mirror of
    /// [`remove_rows`](Self::remove_rows). Band cells are dropped, cells with
    /// `col >= start + len` re-key to `col - len`, then emit
    /// [`GridChange::ColsRemoved`]`{ start, len }` synchronously. `len == 0` is a
    /// no-op.
    ///
    /// # Bounds
    ///
    /// The caller keeps `start + len` within `u32`.
    pub fn remove_cols(&self, start: u32, len: u32) {
        if len == 0 {
            return;
        }
        let change = GridStructure::Remove {
            rows: false,
            start,
            len,
        };
        let remap = |index| change.index(index);
        self.remap_cols(remap);
        // Span adjustment (p7-7-04): the col-axis mirror of `remove_rows` —
        // shrink a span the removed band cuts into, drop a fully-removed span,
        // shift survivors left; survivors stay contiguous (`drop_if_torn = false`).
        self.remap_span_cols(remap, false);
        self.publish_structure(&change);
        self.bump_version();
        self.notifier
            .notify(&GridChange::ColsRemoved { start, len });
    }

    /// Relocate the `len`-col band at `from` to land at `to` — the col-axis mirror
    /// of [`move_rows`](Self::move_rows) (remove-then-insert in the post-removal
    /// coordinate space). Emits [`GridChange::ColsMoved`]`{ from, to, len }`
    /// synchronously. `len == 0` or `from == to` is a no-op.
    ///
    /// # Bounds
    ///
    /// `to` is in the post-removal coordinate space; the caller keeps the landed
    /// and shifted lines within `u32`.
    pub fn move_cols(&self, from: u32, to: u32, len: u32) {
        if len == 0 || from == to {
            return;
        }
        let change = GridStructure::Move {
            rows: false,
            from,
            to,
            len,
        };
        let remap = |index| change.index(index);
        self.remap_cols(remap);
        // Span adjustment (p7-7-04): the col-axis mirror of `move_rows` — a col
        // move can tear a span; `drop_if_torn = true` invalidates a non-contiguous
        // survivor rather than corrupting it.
        self.remap_span_cols(remap, true);
        self.publish_structure(&change);
        self.bump_version();
        self.notifier
            .notify(&GridChange::ColsMoved { from, to, len });
    }

    /// The single monotone model version counter — the SSOT the per-cell,
    /// per-row, and per-col tiers are all stamped from. Strictly increases by
    /// `1` on every mutation ([`set_cell`](Self::set_cell)); starts at `0`.
    pub fn model_version(&self) -> u64 {
        self.notifier.reactivity().track_content();
        self.version.get()
    }

    /// The per-cell damage version: the model version at which the cell at
    /// `(row, col)` was last written, or the sparse default `0` when the
    /// address is unoccupied (the untouched-cell non-bump).
    pub fn cell_version(&self, row: u32, col: u32) -> u64 {
        self.notifier.reactivity().track_content();
        self.cells
            .borrow()
            .get(&CellAddr { row, col })
            .map(|c| c.version)
            .unwrap_or(0)
    }

    /// The per-row damage version: the model version at which any cell in `row`
    /// was last written, or the sparse default `0` when `row` was never touched
    /// (absent map key ⇒ `0`; a million untouched rows cost nothing).
    pub fn row_version(&self, row: u32) -> u64 {
        self.notifier.reactivity().track_content();
        self.row_versions.borrow().get(&row).copied().unwrap_or(0)
    }

    /// The per-col damage version: the model version at which any cell in `col`
    /// was last written, or the sparse default `0` when `col` was never touched
    /// (absent map key ⇒ `0`; a million untouched cols cost nothing).
    pub fn col_version(&self, col: u32) -> u64 {
        self.notifier.reactivity().track_content();
        self.col_versions.borrow().get(&col).copied().unwrap_or(0)
    }

    /// The number of STORED cells — the real sparse cardinality (`map.len()`),
    /// never the capacity of the address range.
    pub fn occupied_cell_count(&self) -> usize {
        self.notifier.reactivity().track_content();
        self.cells.borrow().len()
    }

    /// The inclusive [`CellRect`] covering every OCCUPIED cell — the min/max
    /// `(row, col)` over the sparse store — or `None` when the model holds no
    /// cells.
    ///
    /// **O(occupied)**: a single fold over the `HashMap`'s LIVE keys, never the
    /// `u32` address range — a million-row space with three occupied cells costs
    /// three comparisons. This is the model's *occupied extent*: the finite bound
    /// a consumer clamps a WHOLE-AXIS selection (a `select_col` / `select_row` /
    /// `select_all`, whose selection rect has an open far edge) to before
    /// materializing it — so a whole-axis clipboard export iterates the
    /// occupied region, never the address space.
    ///
    /// An [`Empty`](CellContent::Empty) cell that was explicitly `set_cell`'d
    /// COUNTS as occupied (it holds a `GridCell` entry) — the bound is over
    /// storage, not over non-empty content. A model that has only ever had cells
    /// cleared back to absence (never inserted) returns `None`.
    pub fn occupied_bounds(&self) -> Option<CellRect> {
        self.notifier.reactivity().track_content();
        let cells = self.cells.borrow();
        let mut keys = cells.keys();
        let first = keys.next()?;
        let (mut r0, mut c0, mut r1, mut c1) = (first.row, first.col, first.row, first.col);
        for addr in keys {
            r0 = r0.min(addr.row);
            c0 = c0.min(addr.col);
            r1 = r1.max(addr.row);
            c1 = c1.max(addr.col);
        }
        Some(CellRect::new(r0, c0, r1, c1))
    }

    /// Read the authoritative sparse resize overrides without cloning them.
    /// The first map contains column widths, the second row heights. Mutating
    /// the model from `read` is unsupported while these immutable borrows live.
    pub fn with_resize_metadata<R>(
        &self,
        read: impl FnOnce(&HashMap<u32, f32>, &HashMap<u32, f32>) -> R,
    ) -> R {
        self.notifier.reactivity().track_geometry();
        read(&self.col_widths.borrow(), &self.row_heights.borrow())
    }

    /// Write column `col`'s persistent width RESIZE-METADATA override, in logical
    /// pixels — the target of a `SheetView` header-divider drag.
    ///
    /// Sparse: only resized columns enter the `col_widths`
    /// override map, including an explicit `DEFAULT_COL_WIDTH` when a view
    /// uses a different default. A million un-resized columns allocate nothing. Takes
    /// `&self` (interior mutability, matching [`set_cell`](Self::set_cell)'s
    /// VecModel-mutator discipline — no `&mut self` on the shared model). This is
    /// a metadata-only write: it touches NO cell, bumps NO model version, and
    /// emits [`GridChange::GeometryChanged`] so views refresh their axes.
    ///
    /// `width` is CLAMPED to `COLUMN_MIN_WIDTH`, and a non-finite `width`
    /// (`NaN` / `±∞`, e.g. from a degenerate drag) is coerced to
    /// `COLUMN_MIN_WIDTH`, so a bad drag can never collapse or non-finitize a
    /// column — [`col_width`](Self::col_width) always reports a finite
    /// `>= COLUMN_MIN_WIDTH` extent.
    pub fn set_col_width(&self, col: u32, width: f32) {
        let clamped = if width.is_finite() {
            width.max(COLUMN_MIN_WIDTH)
        } else {
            COLUMN_MIN_WIDTH
        };
        // An explicit model-default width is still an override: a view may
        // choose a different default extent for columns without metadata.
        if self.col_widths.borrow().get(&col).copied() != Some(clamped) {
            self.col_widths.borrow_mut().insert(col, clamped);
            self.notifier.notify(&GridChange::GeometryChanged);
        }
    }

    /// Apply a batch of column-width and row-height overrides atomically.
    ///
    /// Existing overrides remain unless updated. Duplicate indices use their
    /// last supplied value. Values use the same finite/minimum clamping as
    /// [`Self::set_col_width`] and [`Self::set_row_height`]. Both axes are staged
    /// before publication; changed batches emit exactly one geometry notification,
    /// while equal batches emit none. Cell content and versions are unchanged.
    pub fn update_resize_metadata(
        &self,
        columns: impl IntoIterator<Item = (u32, f32)>,
        rows: impl IntoIterator<Item = (u32, f32)>,
    ) {
        // Consume application iterators before reading the state they may mutate.
        // Neither axis is committed if iteration unwinds.
        let columns: Vec<_> = columns.into_iter().collect();
        let rows: Vec<_> = rows.into_iter().collect();
        let mut next_columns = self.col_widths.borrow().clone();
        let mut next_rows = self.row_heights.borrow().clone();
        for (index, size) in columns {
            next_columns.insert(
                index,
                if size.is_finite() {
                    size.max(COLUMN_MIN_WIDTH)
                } else {
                    COLUMN_MIN_WIDTH
                },
            );
        }
        for (index, size) in rows {
            next_rows.insert(
                index,
                if size.is_finite() {
                    size.max(ROW_MIN_HEIGHT)
                } else {
                    ROW_MIN_HEIGHT
                },
            );
        }
        if *self.col_widths.borrow() == next_columns && *self.row_heights.borrow() == next_rows {
            return;
        }
        *self.col_widths.borrow_mut() = next_columns;
        *self.row_heights.borrow_mut() = next_rows;
        self.notifier.notify(&GridChange::GeometryChanged);
    }

    /// Replace both sparse resize maps atomically, clearing absent overrides.
    /// Values use the same clamping as single-track resizing. Changed replacements
    /// publish one geometry notification and leave cells/model versions unchanged.
    /// Equal replacements publish none. This restores inherited view geometry
    /// when a previously resized track is removed from saved metadata.
    pub fn replace_resize_metadata(
        &self,
        columns: impl IntoIterator<Item = (u32, f32)>,
        rows: impl IntoIterator<Item = (u32, f32)>,
    ) {
        let normalize = |size: f32, min: f32| if size.is_finite() { size.max(min) } else { min };
        let next_columns = columns
            .into_iter()
            .map(|(i, v)| (i, normalize(v, COLUMN_MIN_WIDTH)))
            .collect::<HashMap<_, _>>();
        let next_rows = rows
            .into_iter()
            .map(|(i, v)| (i, normalize(v, ROW_MIN_HEIGHT)))
            .collect::<HashMap<_, _>>();
        if *self.col_widths.borrow() == next_columns && *self.row_heights.borrow() == next_rows {
            return;
        }
        *self.col_widths.borrow_mut() = next_columns;
        *self.row_heights.borrow_mut() = next_rows;
        self.notifier.notify(&GridChange::GeometryChanged);
    }

    /// Read column `col`'s width, in logical pixels: the override written by
    /// [`set_col_width`](Self::set_col_width) when present, else
    /// `DEFAULT_COL_WIDTH`.
    ///
    /// O(1) — a single sparse-map lookup. The real, band-aid-immune observable a
    /// `SheetView` resize behavioral test asserts (`col_width(C) == w0 + delta`
    /// after a `+delta` divider drag).
    pub fn col_width(&self, col: u32) -> f32 {
        self.notifier.reactivity().track_geometry();
        self.col_widths
            .borrow()
            .get(&col)
            .copied()
            .unwrap_or(DEFAULT_COL_WIDTH)
    }

    /// Write row `row`'s persistent height RESIZE-METADATA override, in logical
    /// pixels — the target of a `SheetView` row-header-divider drag. The row-axis
    /// MIRROR of [`set_col_width`](Self::set_col_width).
    ///
    /// Sparse: only resized rows enter the `row_heights`
    /// override map, so a million un-resized rows allocate nothing. Takes `&self`
    /// (interior mutability, matching [`set_cell`](Self::set_cell)'s VecModel-
    /// mutator discipline). This is a metadata-only write: it touches NO cell,
    /// bumps NO model version, and emits [`GridChange::GeometryChanged`] so views
    /// refresh their axes.
    ///
    /// `height` is CLAMPED to `ROW_MIN_HEIGHT`, and a non-finite `height` (`NaN`
    /// / `±∞`, e.g. from a degenerate drag) is coerced to `ROW_MIN_HEIGHT`, so a
    /// bad drag can never collapse or non-finitize a row — [`row_height`](Self::row_height)
    /// always reports a finite `>= ROW_MIN_HEIGHT` override. Only a CHANGED
    /// override notifies; writing a height equal to what the view shows for an
    /// un-resized row is a real write (the row then holds that override).
    pub fn set_row_height(&self, row: u32, height: f32) {
        let clamped = if height.is_finite() {
            height.max(ROW_MIN_HEIGHT)
        } else {
            ROW_MIN_HEIGHT
        };
        // Card `w3-24` — guard on the OVERRIDE.
        if self.row_heights.borrow().get(&row) != Some(&clamped) {
            self.row_heights.borrow_mut().insert(row, clamped);
            self.notifier.notify(&GridChange::GeometryChanged);
        }
    }

    /// Read row `row`'s resize override, in logical pixels: the height written by
    /// [`set_row_height`](Self::set_row_height), or `None`. An un-resized row has
    /// no model height; its view sizes it (a `SheetView`: the cells' content size
    /// × the theme's density).
    ///
    /// O(1) — a single sparse-map lookup. The real, band-aid-immune observable a
    /// `SheetView` row-resize behavioral test asserts (`row_height(R) == Some(h0 +
    /// delta)` after a `+delta` row-divider drag from the shown height `h0`).
    pub fn row_height(&self, row: u32) -> Option<f32> {
        self.notifier.reactivity().track_geometry();
        self.row_heights.borrow().get(&row).copied()
    }
}

impl<C: Clone> SparseGridModel<C> {
    /// The content of the cell at `addr`, cloned, or `None` when the address is
    /// unoccupied. The structure ops read
    /// content back at a shifted address.
    pub fn cell(&self, addr: CellAddr) -> Option<C> {
        self.notifier.reactivity().track_content();
        self.peek_cell(addr)
    }

    /// Read committed content without subscribing the caller to content changes.
    pub fn peek_cell(&self, addr: CellAddr) -> Option<C> {
        self.cells.borrow().get(&addr).map(|c| c.content.clone())
    }

    /// The nearest stored cell strictly before `col` in one row. Explicitly
    /// stored empty content counts as stored. The first row query builds a sparse
    /// ordered index in O(occupied log occupied); later reads are O(log occupied).
    /// No holes are materialised. Structural remaps invalidate the index lazily.
    pub fn row_cell_before(&self, row: u32, col: u32) -> Option<(CellAddr, C)> {
        self.index_rows();
        let column = self
            .row_cells
            .borrow()
            .as_ref()?
            .get(&row)?
            .range(..col)
            .next_back()
            .copied()?;
        let addr = CellAddr::new(row, column);
        self.cell(addr).map(|value| (addr, value))
    }

    /// The nearest stored cell strictly after `col` in one row. Shares the lazy
    /// index and non-materialisation contract of [`Self::row_cell_before`].
    pub fn row_cell_after(&self, row: u32, col: u32) -> Option<(CellAddr, C)> {
        use std::ops::Bound::{Excluded, Unbounded};
        self.index_rows();
        let column = self
            .row_cells
            .borrow()
            .as_ref()?
            .get(&row)?
            .range((Excluded(col), Unbounded))
            .next()
            .copied()?;
        let addr = CellAddr::new(row, column);
        self.cell(addr).map(|value| (addr, value))
    }

    fn index_rows(&self) {
        self.notifier.reactivity().track_content();
        if self.row_cells.borrow().is_some() {
            return;
        }
        let mut index = RowCellIndex::new();
        for addr in self.cells.borrow().keys() {
            index.entry(addr.row).or_default().insert(addr.col);
        }
        *self.row_cells.borrow_mut() = Some(index);
    }

    /// Cloned occupied values in deterministic row/column order. Scans only
    /// stored cells; holes are not materialised and the borrow ends on return.
    pub fn occupied_cells(&self) -> Vec<(CellAddr, C)> {
        self.notifier.reactivity().track_content();
        let mut cells: Vec<_> = self
            .cells
            .borrow()
            .iter()
            .map(|(addr, cell)| (*addr, cell.content.clone()))
            .collect();
        cells.sort_by_key(|(addr, _)| (addr.row, addr.col));
        cells
    }

    /// Cloned occupied values in `col` and `rows`, in row order. Iterates the
    /// sparse store, never the row address space; callbacks/formatting happen
    /// after its borrow is released. Empty holes are not materialised.
    pub fn column_cells(&self, col: u32, rows: impl core::ops::RangeBounds<u32>) -> Vec<(u32, C)> {
        self.notifier.reactivity().track_content();
        let mut values: Vec<_> = self
            .cells
            .borrow()
            .iter()
            .filter(|(addr, _)| addr.col == col && rows.contains(&addr.row))
            .map(|(addr, cell)| (addr.row, cell.content.clone()))
            .collect();
        values.sort_by_key(|(row, _)| *row);
        values
    }

    /// A DEEP, content-independent copy of this model — the undo-snapshot
    /// capture primitive.
    ///
    /// The reactive model is interior-mutable and holds a listener
    /// [`Notifier`], so it is deliberately NOT [`Clone`]: a plain clone would
    /// either alias the live cell store (a snapshot that mutates when the live
    /// document is edited) or carry the live subscribers into an inert
    /// snapshot. `deep_clone` copies the occupied-cell map, the merged-span
    /// map, the `col_widths` / `row_heights`
    /// override maps, and ALL counters (the monotone `version`
    /// + per-row/-col damage tiers + the `next_content_id`
    /// mint counter) into a fresh instance with a **fresh, subscriber-free**
    /// [`Notifier`] — a snapshot is inert (it drives no view). Because only
    /// occupied addresses are stored, the copy is `O(occupied)`, NOT
    /// `O(rows × cols)`.
    ///
    /// The doc tier uses this to give an undo snapshot its OWN cell store so a
    /// later live edit cannot reach back into the recorded state (see
    /// `DocTable`'s `Clone`).
    pub fn deep_clone(&self) -> Self {
        self.notifier.reactivity().track_content();
        self.notifier.reactivity().track_geometry();
        SparseGridModel {
            cell_transaction_depth: Cell::new(0),
            cell_transaction_pending: RefCell::new(Vec::new()),
            cells: RefCell::new(self.cells.borrow().clone()),
            row_cells: RefCell::new(self.row_cells.borrow().clone()),
            spans: RefCell::new(self.spans.borrow().clone()),
            notifier: Notifier::new(),
            structure: RefCell::new(Vec::new()),
            version: Cell::new(self.version.get()),
            row_versions: RefCell::new(self.row_versions.borrow().clone()),
            col_versions: RefCell::new(self.col_versions.borrow().clone()),
            next_content_id: Cell::new(self.next_content_id.get()),
            col_widths: RefCell::new(self.col_widths.borrow().clone()),
            row_heights: RefCell::new(self.row_heights.borrow().clone()),
        }
    }
}

impl<C> Default for SparseGridModel<C> {
    fn default() -> Self {
        Self::new()
    }
}

/// The grid's one publisher: every [`GridChange`] goes through it, and
/// both channels are provided from it.
impl<C> crate::ModelPublisher for SparseGridModel<C> {
    type Change = GridChange;

    fn notifier(&self) -> Notifier<GridChange> {
        self.notifier.clone()
    }
}

struct CellTransaction<'a, C>(&'a SparseGridModel<C>);
impl<C> Drop for CellTransaction<'_, C> {
    fn drop(&mut self) {
        let model = self.0;
        let depth = model.cell_transaction_depth.get() - 1;
        model.cell_transaction_depth.set(depth);
        if depth != 0 {
            return;
        }
        let mut cells = std::mem::take(&mut *model.cell_transaction_pending.borrow_mut());
        cells.sort_by_key(|cell| (cell.row, cell.col));
        cells.dedup();
        if cells.is_empty() {
            return;
        }
        let change = if cells.len() == 1 {
            GridChange::CellUpdated {
                row: cells[0].row,
                col: cells[0].col,
            }
        } else {
            GridChange::CellsUpdated { cells }
        };
        // Notifier contains listener panics and delivers every observer. Avoid
        // a double panic if a policy already unwound after some landed writes.
        let unwinding = std::thread::panicking();
        let delivered = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            model.notifier.notify(&change)
        }));
        if let Err(panic) = delivered {
            if !unwinding {
                std::panic::resume_unwind(panic);
            }
        }
    }
}

#[cfg(test)]
mod geometry_metadata_tests {
    use super::*;
    use crate::ModelChannels;
    use std::rc::Rc;

    #[test]
    fn resize_metadata_notifies_only_effective_changes_without_cell_damage() {
        let model = SparseGridModel::<()>::new();
        let changes = Rc::new(Cell::new(0));
        let count = changes.clone();
        let _subscription = model.subscribe(move |change| {
            assert!(matches!(change, GridChange::GeometryChanged));
            count.set(count.get() + 1);
        });
        model.set_col_width(2, DEFAULT_COL_WIDTH);
        model.set_col_width(2, DEFAULT_COL_WIDTH);
        // First explicit metadata must survive views with another default.
        model.with_resize_metadata(|cols, _| {
            assert_eq!(cols.get(&2), Some(&DEFAULT_COL_WIDTH));
        });
        assert_eq!(changes.get(), 1);
        model.set_col_width(2, 120.0);
        model.set_col_width(2, 120.0);
        model.set_row_height(3, 35.0);
        model.set_row_height(3, 35.0);
        assert_eq!(changes.get(), 3);
        assert_eq!(model.model_version(), 0);
        model.with_resize_metadata(|cols, rows| {
            assert_eq!(cols.get(&2), Some(&120.0));
            assert_eq!(rows.get(&3), Some(&35.0));
        });
    }
}

#[cfg(test)]
mod span_projection_tests {
    use super::*;
    use crate::ModelChannels;
    use std::rc::Rc;
    #[test]
    fn span_projection_is_atomic_idempotent_reversible_and_preserves_cell_content() {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        let addr = CellAddr::new(2, 2);
        model.set_cell(addr, CellContent::Value(CellValue::Text("retained".into())));
        let changes = Rc::new(RefCell::new(Vec::new()));
        let log = changes.clone();
        let weak = Rc::downgrade(&model);
        let _subscription = model.subscribe(move |change| {
            // Reentrant reads must observe the whole projected set.
            let grid = weak.upgrade().unwrap();
            let _ = grid.spans();
            log.borrow_mut().push(change.clone());
        });
        let span = Span {
            anchor: CellAddr::new(1, 1),
            rows: 2,
            cols: 3,
        };
        let version = model.model_version();
        model.replace_spans(&[span]).unwrap();
        assert_eq!(model.span_at(addr), Some(span));
        assert_eq!(model.model_version(), version + 1);
        assert_eq!(model.row_version(2), version + 1);
        assert_eq!(model.col_version(3), version + 1);
        model.replace_spans(&[span]).unwrap();
        assert_eq!(model.model_version(), version + 1);
        assert_eq!(changes.borrow().len(), 1);
        for invalid in [
            Span { rows: 0, ..span },
            Span {
                anchor: CellAddr::new(u32::MAX, 0),
                rows: 2,
                cols: 1,
            },
        ] {
            assert_eq!(
                model.replace_spans(&[invalid]),
                Err(MergeError::InvalidRect)
            );
            assert_eq!(model.spans(), vec![span]);
        }
        assert_eq!(
            model.replace_spans(&[
                span,
                Span {
                    anchor: addr,
                    rows: 1,
                    cols: 1
                }
            ]),
            Err(MergeError::Overlap)
        );
        assert_eq!(changes.borrow().len(), 1);
        model.replace_spans(&[]).unwrap();
        assert!(model.span_at(addr).is_none());
        assert_eq!(
            model.cell(addr),
            Some(CellContent::Value(CellValue::Text("retained".into())))
        );
        assert_eq!(model.model_version(), version + 2);
        assert_eq!(changes.borrow().len(), 2);
    }
}

#[cfg(test)]
mod review_regressions {
    use super::*;
    use crate::ModelChannels;
    use std::rc::Rc;

    #[test]
    fn pending_cell_addresses_follow_structural_edits_on_both_axes() {
        let model = SparseGridModel::<i32>::new();
        let events = Rc::new(RefCell::new(Vec::new()));
        let log = events.clone();
        let _sub =
            model.subscribe(move |change: &GridChange| log.borrow_mut().push(change.clone()));
        model.with_cell_transaction(|| {
            model.set_cell(CellAddr::new(0, 0), 7);
            model.insert_rows(0, 1);
            model.insert_cols(0, 2);
        });
        assert_eq!(model.cell(CellAddr::new(1, 2)), Some(7));
        assert_eq!(
            events.borrow().last(),
            Some(&GridChange::CellUpdated { row: 1, col: 2 })
        );
        events.borrow_mut().clear();
        model.with_cell_transaction(|| {
            model.set_cell(CellAddr::new(1, 2), 8);
            model.remove_rows(1, 1);
        });
        assert_eq!(
            &*events.borrow(),
            &[GridChange::RowsRemoved { start: 1, len: 1 }]
        );
    }

    #[test]
    fn resize_batches_preserve_reentrant_edits_and_iteration_panic_atomicity() {
        let model = SparseGridModel::<i32>::new();
        let columns = std::iter::once_with(|| {
            model.set_col_width(9, 200.0);
            (0, 150.0)
        });
        model.update_resize_metadata(columns, [(0, 88.0)]);
        assert_eq!(model.col_width(9), 200.0);
        assert_eq!(model.col_width(0), 150.0);
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            model.update_resize_metadata(
                [(0, 300.0)],
                std::iter::once_with(|| -> (u32, f32) { panic!("iterator") }),
            );
        }));
        assert!(failed.is_err());
        assert_eq!(model.col_width(0), 150.0);
        assert_eq!(model.row_height(0), Some(88.0));
    }

    #[test]
    fn resize_overrides_follow_track_identity_through_insert_move_and_delete() {
        let model = SparseGridModel::<i32>::new();
        model.set_row_height(1, 88.0);
        model.set_col_width(1, 188.0);
        model.insert_rows(0, 1);
        model.insert_cols(0, 1);
        assert_eq!(model.row_height(2), Some(88.0));
        assert_eq!(model.col_width(2), 188.0);
        assert_eq!(model.row_height(0), None);
        assert_eq!(model.col_width(0), DEFAULT_COL_WIDTH);
        model.move_rows(2, 0, 1);
        model.move_cols(2, 0, 1);
        assert_eq!(model.row_height(0), Some(88.0));
        assert_eq!(model.col_width(0), 188.0);
        model.remove_rows(0, 1);
        model.remove_cols(0, 1);
        model.with_resize_metadata(|cols, rows| {
            assert!(cols.is_empty());
            assert!(rows.is_empty());
        });
    }

    #[test]
    fn reordering_remaps_resize_metadata_and_pending_addresses_once() {
        let model = SparseGridModel::<i32>::new();
        model.set_row_height(0, 88.0);
        model.set_col_width(0, 188.0);
        let events = Rc::new(RefCell::new(Vec::new()));
        let log = events.clone();
        let _sub =
            model.subscribe(move |change: &GridChange| log.borrow_mut().push(change.clone()));
        model.with_cell_transaction(|| {
            model.set_cell(CellAddr::new(0, 0), 7);
            assert!(model.reorder_rows(&[1, 0]));
            assert!(model.reorder_cols(&[1, 0]));
        });
        assert_eq!(model.row_height(1), Some(88.0));
        assert_eq!(model.row_height(0), None);
        assert_eq!(model.col_width(1), 188.0);
        assert_eq!(model.col_width(0), DEFAULT_COL_WIDTH);
        assert_eq!(model.cell(CellAddr::new(1, 1)), Some(7));
        assert_eq!(
            events.borrow().last(),
            Some(&GridChange::CellUpdated { row: 1, col: 1 })
        );
    }
}

impl<C: Clone + 'static> SparseGridModel<C> {
    /// Atomically reorder the finite prefix: `order[new] = old`. Original cells,
    /// span anchors, resize overrides and damage stamps follow their axes. Invalid
    /// bijections or spans whose ordered members would tear refuse before any
    /// mutation. The untouched suffix remains exact. Identity emits nothing;
    /// changed accepted work emits one Reset, never intermediate band moves.
    pub fn reorder_rows(&self, order: &[u32]) -> bool {
        self.reorder_axis(order, true)
    }
    /// Column counterpart of `reorder_rows`, with the same atomic admission.
    pub fn reorder_cols(&self, order: &[u32]) -> bool {
        self.reorder_axis(order, false)
    }
    fn reorder_axis(&self, order: &[u32], rows: bool) -> bool {
        if u32::try_from(order.len()).is_err() {
            return false;
        }
        let mut inverse = vec![None; order.len()];
        for (new, &old) in order.iter().enumerate() {
            let Some(slot) = inverse.get_mut(old as usize) else {
                return false;
            };
            if slot.replace(new as u32).is_some() {
                return false;
            }
        }
        let change = GridStructure::Reorder {
            rows,
            inverse: inverse.into_iter().map(Option::unwrap).collect(),
        };
        let remap = |old: u32| change.index(old);
        for span in self.spans.borrow().values() {
            let (start, len) = if rows {
                (span.anchor.row, span.rows)
            } else {
                (span.anchor.col, span.cols)
            };
            let Some(first) = remap(start) else {
                return false;
            };
            if !(0..len).all(|i| start.checked_add(i).and_then(remap) == first.checked_add(i)) {
                return false;
            }
        }
        if order
            .iter()
            .enumerate()
            .all(|(new, &old)| new == old as usize)
        {
            return true;
        }
        if rows {
            self.remap_rows(remap);
            self.remap_span_rows(remap, true);
        } else {
            self.remap_cols(remap);
            self.remap_span_cols(remap, true);
        }
        self.publish_structure(&change);
        self.bump_version();
        self.notifier.notify(&GridChange::Reset);
        true
    }
}

// Weak observers do not extend source-owner lifetime.

#[cfg(test)]
mod structure_attachment_lifetime_controls {
    use super::*;
    #[test]
    fn structural_attachment_never_extends_its_retired_owner() {
        let model = SparseGridModel::<CellContent>::new();
        let seen = std::rc::Rc::new(Cell::new(0));
        let counter = seen.clone();
        let listener: std::rc::Rc<dyn Fn(&GridStructure)> =
            std::rc::Rc::new(move |_| counter.set(counter.get() + 1));
        let weak = std::rc::Rc::downgrade(&listener);
        model.__subscribe_structure(listener.clone());
        model.insert_rows(0, 1);
        assert_eq!(
            seen.get(),
            1,
            "attachment runs before structural publication returns"
        );
        drop(listener);
        assert!(
            weak.upgrade().is_none(),
            "render storage cannot retain the attachment owner"
        );
        model.insert_rows(0, 1);
        assert_eq!(seen.get(), 1, "retired attachment is silent");
    }
}
