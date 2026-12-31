//! `Tree<N>` widget — expand / collapse, lazy children and drag-reorder.
//!
//! ## One tree model contract
//!
//! `Tree<N>` is generic over `N: openapp_model::TreeModel` (the tree model
//! contract it shares with `ColumnView`) and holds the model by value, so a
//! `children()` call costs no dynamic dispatch.
//!
//! ## Children load lazily
//!
//! The paint walk descends into a node's children ONLY if the node is in
//! `expanded_ids`; the widget never walks the whole tree on first paint. The
//! model's [`openapp_model::TreeNavigation::children`] is called once per
//! expanded node per frame, and an expand or collapse is one signal write.
//!
//! ## Theme
//!
//! Rows paint with the cascade's background and ink. The selected row takes
//! the selected-row look: the `selection` pair while the tree has focus, the
//! quiet inactive selection otherwise (the `selected` style slot overrides
//! either) — fill and ink.
//!
//! ## Rows from a cell template
//!
//! A row shows the [`TreeCell`] the `cell_template` makes from the node's
//! `TreeModel::item` (default: `item.to_string()`); the disclosure comes from
//! `TreeModel::is_expandable`. A node whose item is not loaded yet (`None`)
//! paints a placeholder row (its disclosure only) and is not enabled.
//!
//! ## Drag-reorder — opt-in, typed payload
//!
//! Row drag-reorder is possible only when the model implements
//! [`MovableTreeModel`], and switched on by the app with
//! [`Tree::reorderable`]; only then does the tree register its drag source
//! (payload `N::NodeId`) and drop target. ONE resolver (`resolve_row_drop`)
//! turns the row under the pointer and the zone on it (above / into / below;
//! a leaf has no "into") into `(parent, final index)`, refusing a drop onto
//! the payload, into its own subtree, beside the root, or of a node the model
//! no longer holds; the model's [`MovableTreeModel::can_move`] then has the
//! last word. The drag's `can_accept` verdict and the release run the same
//! resolver, so what the drag shows is what the release does.

// The widget closure/callback fields below are genuinely complex boxed
// trait-object types (`Rc<dyn Fn(...) -> ...>` in `RefCell`/`Option`
// wrappers); a type alias per field would not improve clarity. Allow
// the pre-existing shape rather than churn the public-ish field types
// (clippy 1.96 type_complexity, newly reached under the 1.96 gate).
#![allow(clippy::type_complexity)]

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use openapp_geo::space::{Local, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Alignment, Size, WidgetId};
type Point = SpacePoint<Local>;
type Rect = SpaceRect<Local>;
use openapp_paint::{ParagraphPlacement as _, TextBox};
use openapp_platform::{CursorIcon, EventResult, Key, MouseButton, UiEvent};
use openapp_signals::{Event, ReadSignal, Signal};
use openapp_style::{AccessibilityPreferences, StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_widget::{DragGhost, DragPreview, EventCtx, PaintCtx, Renderable, Widget};

use crate::breadcrumb::DragPayload;
use crate::tree::model::{TreeNode, TreeNodeId};
use openapp_model::{MovableTreeModel, MoveRefused, TreeModel, TreeNotifier};

// Card `padding-defaults` — the retired `pub const DEFAULT_INDENT: f32 = 18.0`
// is DERIVED now: the stock per-depth indent is the disclosure glyph box plus
// `SpacingScale::half(lg)` (`12 + 6 = 18` at the stock type and spacing ramps;
// see `Tree::stock_indent`), so a roomier ramp indents more. `Tree::indent`
// still overrides it.

/// The pre-preparation row pitch: the stock Small row at the
/// regular density, until `prepare_geometry` resolves the cascade's.
fn seed_row_pitch() -> f32 {
    openapp_style::defaults::row_pitch(
        openapp_style::TypeScale::baseline().small,
        &openapp_style::Density::regular(),
    )
}

/// The disclosure glyphs: the one place to swap them.
const TREE_COLLAPSED: openapp_icons::OpenIcon = openapp_icons::OpenIcon::ChevronRight;
/// See [`TREE_COLLAPSED`].
const TREE_EXPANDED: openapp_icons::OpenIcon = openapp_icons::OpenIcon::ChevronDown;

// ─────────────────────────────────────────────────────────────────────────
// `TreeCell` — the one row descriptor of the tree views (card w6-07a)
// ─────────────────────────────────────────────────────────────────────────
//
// Tree and ColumnView both take their rows from a `cell_template(Fn(&Item) ->
// TreeCell)` over the one model contract. The cell is DATA, not a widget: the
// view paints it with its own row painter and inks (no user code runs in
// paint), and its label is also the row's accessible name.

/// A focused, richer-than-`Display` descriptor for one tree-view row, returned
/// by the `cell_template` closure of [`crate::tree::Tree`] and
/// [`crate::ColumnView`]: an optional leading icon and a label.
///
/// This is a **focused descriptor**, NOT an arbitrary-widget cell: the tree
/// views are paint-walking leaves that draw every row themselves. The
/// disclosure affordance is not a field: whether a row is expandable is a model
/// fact ([`openapp_model::TreeModel::is_expandable`]), drawn by the view.
///
/// The cells are the views' constructor argument:
/// `tree(model, cell)`, `column_view(model, cell)`. [`TreeCell::display`] is the
/// stock cell for items that implement `Display`.
#[derive(Default, Debug, Clone)]
pub struct TreeCell {
    /// Optional leading icon, blitted at the row's start ahead of the label.
    pub(crate) icon: Option<openapp_paint::Icon>,
    /// The row label (also the row's accessible name); empty → no label.
    pub(crate) label: String,
}

impl TreeCell {
    /// A cell showing `label` with no leading icon. Chain [`TreeCell::icon`]
    /// to attach one.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            icon: None,
            label: label.into(),
        }
    }

    /// Attach a leading [`openapp_paint::Icon`], blitted at the row's start
    /// ahead of the label (the `Button::icon` Leading idiom). Takes
    /// `impl Into<Icon>`, so a bundled `openapp_icons::OpenIcon` feeds directly.
    /// `Icon` is an `Rc`-shared handle: a template that clones a pre-built icon
    /// per row hits the shared raster cache.
    pub fn icon(mut self, icon: impl Into<openapp_paint::Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// The row label this cell draws.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// **The stock cell for a `Display` item**: the item's
    /// text as the label, no icon — `tree(model, TreeCell::display)`. The
    /// `Display` bound lives here and on no view: a model of non-`Display`
    /// items passes its own cell fn.
    pub fn display<T: std::fmt::Display>(item: &T) -> TreeCell {
        TreeCell::new(item.to_string())
    }
}

/// Where a row drag lands relative to the row under the pointer: the upper
/// third above it, the middle third into it when it is expandable, the lower
/// third below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DropPosition {
    /// Drop above this row (insert as a sibling before).
    Above,
    /// Drop into this row as a child (only valid if the row is
    /// expandable).
    Into,
    /// Drop below this row (insert as a sibling after).
    Below,
}

/// The payload of [`Tree::dropped`] — an external [`DragPayload`] drag
/// released over the tree: the `target` row's id (the ROOT for a release
/// below the last row) and the dropped `payload`, as one owned event
/// payload; resolve the node through your model.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct TreeDrop<Id> {
    /// The row under the release point, or the model root.
    pub target: Id,
    /// The dropped paths.
    pub payload: DragPayload,
}

/// The payload of [`Tree::moved`] — a row drag-REORDER of a
/// [`Tree::reorderable`] tree was released with a plan and committed through
/// the model's [`MovableTreeModel::move_node`]: the dragged `node`, the
/// `parent` and final `index` the plan named, and the model's `outcome`. An
/// `Err` names the rule the model refused the move by (it changed nothing and
/// published nothing); an `Ok` move was published through the model's own
/// notifier.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct TreeMove<Id> {
    /// The dragged row's node.
    pub node: Id,
    /// The parent the plan attached the node to.
    pub parent: Id,
    /// The node's final index under `parent`.
    pub index: usize,
    /// The model's verdict on the commit.
    pub outcome: Result<(), MoveRefused>,
}

/// `Tree<N>` widget.
///
/// Generic over `N: openapp_model::TreeModel` (the one tree model contract).
/// Holds the model by value; the widget itself stays `&self`-only
/// per the framework-wide widget-state discipline (interior
/// mutability via `RefCell` is used for the lazy-load drag state).
///
/// # Builder methods
///
/// - [`Tree::new`] — construct from a model value.
/// - [`Tree::expanded`] — replace the default `expanded_ids` signal.
/// - [`Tree::selection`] — bind the selection to an app-owned signal.
/// - [`Tree::indent`] — replace the per-depth indent (default: the
///   disclosure glyph box plus half the spacing ramp's `lg` step).
/// - [`Tree::row_height`] — fix the per-row height (default: the row type ×
///   the density).
///
/// # Examples
///
/// ```ignore
/// use openapp_widgets::tree::{Tree, TreeCell};
/// use openapp_signals::Signal;
/// use std::collections::HashSet;
///
/// // Construct from any `openapp_model::TreeModel` (e.g. a `MapTreeModel`).
/// let model = my_model();
/// let expanded = Signal::new(HashSet::<NodeId>::new());
/// let _tree = Tree::new(model, |item: &Item| TreeCell::new(item.name.clone()))
///     .expanded(expanded);
/// ```
pub struct Tree<N>
where
    N: TreeModel,
{
    sizing: openapp_widget::LayoutStyle,
    row_enabled: Option<std::rc::Rc<dyn Fn(&N::Item) -> bool>>,
    /// The row descriptor for a node's item (label + optional
    /// leading icon), given to the constructor. Also the row's
    /// accessible name.
    cell_template: Rc<dyn Fn(&N::Item) -> TreeCell>,
    /// The move capability, `Some` only through
    /// [`Tree::reorderable`] (which exists only for a [`MovableTreeModel`]):
    /// row drag-reorder is possible only by the model's type and switched on
    /// by the app. `None` → no row drag source, no row drop target.
    mover: Option<Mover<N>>,
    /// The tree model — held by value per Path A.
    ///
    /// `RefCell` because [`MovableTreeModel::move_node`] (`&mut self`)
    /// mutates the model from the drop handler (which
    /// receives `&self`). The framework's `&self` widget discipline
    /// is preserved at the widget level; interior mutability
    /// scopes to the drop-mutation arm.
    /// Wrapped in `Rc<RefCell<_>>` so the drag/drop
    /// registration closures (registered via
    /// [`Widget::mount`] +
    /// [`Widget::mount`]) can capture cloned
    /// handles. The handles share a single underlying `N` with the
    /// widget's own `&self` reach; no double-storage.
    model: Rc<RefCell<N>>,
    /// Currently-expanded node ids. The widget reads this on each
    /// paint to decide which subtrees to walk.
    expanded_ids: openapp_signals::SignalBinding<HashSet<N::NodeId>>,
    /// The selection (its [`openapp_model::SelectionMode`] decides single or
    /// multiple).
    selected_id: openapp_signals::SignalBinding<openapp_model::Selection<N::NodeId>>,
    cursor: crate::row_cursor::RowCursor<'static, N::NodeId>,
    /// Per-depth indent in logical pixels set by [`Tree::indent`]; `None` =
    /// the stock indent derived from the cascade ([`Tree::stock_indent`]).
    indent: Option<f32>,
    /// The resolved per-depth indent, prepared with the geometry for the
    /// input path (which has no cascade).
    prepared_indent: Cell<f32>,
    /// Per-row height in logical pixels when fixed by [`Tree::row_height`]
    /// (`explicit_row_height`); otherwise the pre-preparation seed.
    row_height: f32,
    explicit_row_height: bool,
    prepared_row_height: Rc<Cell<f32>>,
    prepared_disclosure_width: Cell<f32>,
    /// In-flight drag's source NodeId, snapshotted at drag-start.
    /// `None` when no drag is in flight. Mirrors the
    /// `NoteListPane::active_drag` convention from
    /// `examples/drag-drop-smoke`.
    ///
    /// Wrapped in `Rc<RefCell<_>>` so the drag-source
    /// snapshot closure registered in
    /// [`Widget::mount`] can capture a cloned
    /// handle. The MouseDown arm of [`Widget::handle`] populates
    /// this cell with the hit row's id at press time; the snapshot
    /// closure (invoked at threshold-cross time by the runtime's
    /// translation arm) reads it back to resolve the typed payload.
    active_drag: Rc<RefCell<Option<N::NodeId>>>,
    /// Read-only framework layout bounds shared by interaction and rendering.
    layout_bounds: openapp_widget::GeometryBounds,
    /// The part of the tree that is visible: its box clipped
    /// by the window and every ancestor clip (the nearest scroll viewport
    /// included), prepared from `GeometryCtx::visible_rect` as a vertical band
    /// `(top, bottom)` in the tree's LOCAL space. The keyboard page is its
    /// height, and paint fetches items only for the rows it touches.
    /// `None`: never prepared, so paint walks the whole box and the page is
    /// the box; `Some(None)`: fully clipped, so no row is painted.
    prepared_visible: Cell<Option<Option<(f32, f32)>>>,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    /// Whether the `▸`/`▾` disclosure
    /// triangle mirrors horizontally under an RTL base direction. Default
    /// `true`; set `false` via [`Self::flip_in_rtl`] to keep it in its LTR
    /// orientation even under RTL.
    flip_in_rtl: bool,
    /// styleable-adoption family 4 — the tree's ONE style storage, resolved
    /// over [`openapp_style::defaults::collection_slots`] (for the tree's own
    /// focus bit) per surface through [`openapp_widget::ItemSurfaces`]: the
    /// tree's box, the row under the pointer, the selected row. The `selected`
    /// slot is the one spelling of the selected-row look.
    slots: StyleSlots<StyleProps>,
    /// The storage `.disabled(..)` writes, handed to the
    /// runtime's DISABLED producer.
    is_disabled: openapp_widget::MaybeSignal<bool>,
    /// The rows' pointer state, written by the runtime (this
    /// tree is their item host).
    items: openapp_widget::ItemPointerState<N::NodeId>,
    /// The visible rows (the expanded-path preorder), built
    /// once per model publication or expansion change ([`Self::rows`]): paint,
    /// the item host and the press read positions from it, and no pointer move
    /// or scroll walks the tree.
    rows: Rc<RefCell<Option<Rc<VisibleRows<N::NodeId>>>>>,
    #[cfg(any(test, feature = "__test-support"))]
    rows_builds: Rc<Cell<u32>>,
    /// This tree's mounted node, the handle its selected row is
    /// revealed through ([`openapp_widget::MountedNode::reveal`]): the runtime
    /// scrolls the NEAREST declared viewport around the tree. `None` until
    /// mount. A Tree owns no scroll controller; the viewport around it does.
    mounted: Cell<Option<openapp_widget::MountedNode>>,
    /// **ONE-SHOT: an external [`DragPayload`] drag was released over this
    /// tree** ([`TreeDrop`] — the target row's id, or the ROOT for a release
    /// below the last row, plus the payload). A lazily-minted `Event`, shared
    /// (`Rc`) with the arena-registered drop closures; minted by
    /// [`Self::dropped`].
    /// While NO listener is armed the tree's `DragPayload` `can_accept`
    /// verdict REFUSES, so file drags fall through to an enclosing drop
    /// target instead of being swallowed. (Selection and expansion are STATE —
    /// read [`Self::selection_signal`] / [`Self::expanded_signal`].)
    dropped: Rc<crate::lazy_event::LazyEvent<TreeDrop<N::NodeId>>>,
    /// **ONE-SHOT: a row drag-reorder was committed** ([`TreeMove`] — the
    /// node, the planned parent and index, and the model's outcome). A
    /// sibling of [`Self::dropped`], shared (`Rc`) with
    /// the arena-registered row drop closure; minted by [`Self::moved`].
    moved: Rc<crate::lazy_event::LazyEvent<TreeMove<N::NodeId>>>,
}

/// A tree's visible rows: `(id, depth)` in expanded-path
/// preorder, the id → position index, and the model revision and expanded set
/// they were walked at (what [`Tree::rows`] checks freshness against).
use super::rows::VisibleRows;

/// The move capability a [`Tree::reorderable`] tree captured from its model's
/// [`MovableTreeModel`] impl — monomorphized fn pointers, so the widget's
/// other impls need no `MovableTreeModel` bound and a tree over a read-only
/// model cannot hold one.
struct Mover<N: TreeModel> {
    can_move: fn(&N, N::NodeId, N::NodeId, usize) -> bool,
    move_node: fn(&mut N, N::NodeId, N::NodeId, usize) -> Result<(), MoveRefused>,
}

impl<N: TreeModel> Clone for Mover<N> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<N: TreeModel> Copy for Mover<N> {}

/// Membership through the one contract: the root, or a node with a parent.
/// `TreeModel::parent_untracked` is O(1) and loads nothing (its contract), so
/// this never walks the forest (the lazy-load rule). Replaces the old
/// contract's `contains`, whose default answered `true` for every id.
fn contains<N: TreeModel>(model: &N, id: N::NodeId) -> bool {
    model.root() == id || model.parent(id).is_some()
}

impl<N> Tree<N>
where
    N: TreeModel,
{
    // Default rows grow with the font; an explicit `row_height` stays
    // fixed.

    fn row_metrics(&self, theme: &openapp_style::ComputedStyle) -> (f32, f32) {
        // Card `w3-24` — the row's type (the Small step, or the declared size
        // through the runtime's door onto the declared properties — the Badge
        // precedent, never a slot field) and its pitch under the density. An
        // explicit `row_height` wins; the density sets the default.
        let row = crate::typography::row(
            theme,
            theme.type_scale.small,
            crate::typography::RowType::Declared(
                self.style_properties()
                    .and_then(|declared| declared.font_size.as_ref())
                    .map(|value| value.get()),
            ),
        );
        let pitch = if self.explicit_row_height {
            self.row_height
        } else {
            row.pitch
        };
        (row.font, pitch)
    }

    fn row_pitch(&self) -> f32 {
        self.prepared_row_height.get()
    }

    /// **The intrinsic size (the height half).** The Tree's
    /// content height = the visible-row count × `row_height` (floored at one
    /// row). The resolved pitch follows typography unless explicitly fixed.
    /// Width tracks the available width
    /// (`c.max`). Shared by `Renderable::layout` and the
    /// `measure_context` closure so the live measure and the first-class
    /// style source never drift. Reads the visible rows paint reads
    /// ([`Self::rows`]).
    fn tree_content_height(&self, pitch: f32) -> f32 {
        let rows = self.rows().rows.len();
        openapp_layout::rows::FixedRows::new(pitch).extent(rows.max(1))
    }

    /// **THE row-geometry SSOT** — the WIDGET-LOCAL logical rect of the
    /// `row_idx`-th VISIBLE (expanded-path preorder) row, spanning the full
    /// `width` of the tree box.
    ///
    /// One source, two consumers: [`Widget::paint`] (which translates it by the
    /// widget origin to place the selection wash / disclosure triangle / label
    /// row) and [`Self::accessibility_item_collection`] (which publishes it as
    /// [`openapp_a11y::AxItem::rect`] — the widget-local convention the publish
    /// engine composes with the container's window box). Because the AX rect and
    /// the painted band come out of the SAME expression, a `TreeItem` node can
    /// never claim a frame the row does not occupy.
    ///
    /// A `Tree` owns NO scroll offset of its own (`scroll` is a *scroll-into-view
    /// request* channel to a wrapping `ScrollArea`, which owns the single
    /// translate), so the row top is the plain content-absolute
    /// `row_idx × row_height` — the scroll-INVARIANT half of the `attach_items`
    /// contract, where the container's own window box carries the offset.
    fn row_local_rect(&self, row_idx: usize, width: f32) -> SpaceRect<Local> {
        // The Tree is the enclosing viewport's content child, not a viewport
        // itself. Its rows are produced in this owner's Local coordinates;
        // the ancestor's live frame owns the only scroll translation.
        row_band(self.row_pitch(), row_idx, width)
    }

    /// Set a live row eligibility predicate over the row's ITEM (the one
    /// row argument of the four row collections). Navigation
    /// and activation consult current row data, never a child's paint state.
    /// A row whose item is not loaded is not enabled whatever the predicate.
    pub fn row_enabled(mut self, predicate: impl Fn(&N::Item) -> bool + 'static) -> Self {
        self.row_enabled = Some(std::rc::Rc::new(predicate));
        self
    }

    /// Construct a `Tree<N>` from a model value.
    ///
    /// Defaults:
    /// - `expanded_ids` — empty `HashSet` (only root visible).
    /// - `selected_id` — `None`.
    /// - `indent` — derived from the disclosure glyph box and the spacing
    ///   ramp (`18.0` at the stock ramps).
    /// - `row_height` — the row type × the density (Small 13
    ///   → 23 at regular).
    /// - each row shows `cell(&item)` — a [`TreeCell`]; [`TreeCell::display`]
    ///   is the stock cell for `Display` items.
    /// - no row drag-reorder ([`Self::reorderable`], for a movable model).
    ///
    /// `N::NodeId: Send` is required HERE, not by the model contract: the tree
    /// mints its expansion, selection and pointer-row `Signal`s, and a signal
    /// payload is `Send` (the cycle-proof payload rule of `Signal::new`).
    pub fn new(model: N, cell: impl Fn(&N::Item) -> TreeCell + 'static) -> Self
    where
        N::NodeId: Send,
    {
        let selected_id = Signal::new(openapp_model::Selection::default());
        let cursor = crate::row_keys::selection_cursor(&selected_id);
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            row_enabled: None,
            cell_template: Rc::new(cell),
            mover: None,
            model: Rc::new(RefCell::new(model)),
            expanded_ids: Signal::new(HashSet::new()).into(),
            selected_id: selected_id.into(),
            cursor,
            indent: None,
            prepared_indent: Cell::new(Self::stock_indent(
                openapp_style::TypeScale::baseline().small,
                &openapp_style::SpacingScale::baseline(),
            )),
            row_height: seed_row_pitch(),
            explicit_row_height: false,
            prepared_row_height: Rc::new(Cell::new(seed_row_pitch())),
            prepared_disclosure_width: Cell::new(Self::disclosure_cell(
                openapp_style::TypeScale::baseline().small,
                &openapp_style::SpacingScale::baseline(),
            )),
            active_drag: Rc::new(RefCell::new(None)),
            layout_bounds: openapp_widget::GeometryBounds::default(),
            prepared_visible: Cell::new(None),

            ax: openapp_widget::AxDecl::default(),
            // P5.0-i18n C6/B2c — direction-sensitive triangle mirrors under RTL
            // by default; opt out via `.flip_in_rtl(false)`.
            flip_in_rtl: true,
            slots: StyleSlots::default(),
            is_disabled: openapp_widget::MaybeSignal::value(false),
            items: openapp_widget::ItemPointerState::new(),
            rows: Rc::new(RefCell::new(None)),
            #[cfg(any(test, feature = "__test-support"))]
            rows_builds: Rc::new(Cell::new(0)),
            mounted: Cell::new(None),
            // Owner ruling #1 — no external-DragPayload drop listener until
            // `.dropped()` is minted; while unarmed the DragPayload
            // can_accept verdict refuses.
            dropped: Rc::new(crate::lazy_event::LazyEvent::new()),
            moved: Rc::new(crate::lazy_event::LazyEvent::new()),
        }
    }

    /// Replace the default `expanded_ids` signal. Use this to
    /// share the expansion state with sibling widgets (e.g. a
    /// "Collapse All" button that calls `expanded.set(HashSet::new())`).
    ///
    /// For a [`TreeNode`]-built tree (`Tree::from_root`, where
    /// `N = TreeNodeModel<R>` and thus `N::NodeId = TreeNodeId`), this
    /// builder instantiates at exactly this signature:
    // pub fn expanded(self, expanded: Signal<HashSet<TreeNodeId>>) -> Self;
    pub fn expanded(
        mut self,
        signal: impl Into<openapp_signals::SignalBinding<HashSet<N::NodeId>>>,
    ) -> Self {
        let signal = signal.into();

        self.expanded_ids = signal;
        self
    }

    /// Opt OUT of RTL mirroring for
    /// this tree's `▸`/`▾` disclosure-triangle glyph. Default `true` (the
    /// triangle mirrors horizontally under an RTL base direction). Pass `false`
    /// to keep the triangle in its LTR orientation even under RTL.
    pub fn flip_in_rtl(mut self, flip: bool) -> Self {
        self.flip_in_rtl = flip;
        self
    }

    /// Disable the tree: it takes no pointer or keyboard input
    /// and the runtime dims it in one layer. A single ROW is disabled through
    /// [`Self::row_enabled`]. Accepts a static value or a signal.
    pub fn disabled(mut self, disabled: impl Into<openapp_widget::MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// The tree's per-surface looks — the ONE decision
    /// its paint reads for the box, the row washes, the selected row and
    /// each row's ink: the one item resolver over the stock pack for the
    /// tree's own focus bit (`psr`), the pointer rungs washing `ground`.
    fn row_looks(
        &self,
        parent: &openapp_style::ComputedStyle,
        theme: &openapp_style::Theme,
        psr: crate::pseudo_state_paint::PseudoStateRead,
        ground: openapp_style::GroundRole,
    ) -> openapp_widget::ItemSurfaces {
        openapp_widget::ItemSurfaces::resolve(
            parent,
            &self.slots,
            &openapp_style::defaults::collection_slots(theme, psr.focused(), ground),
            AccessibilityPreferences::default(),
            psr.states(),
        )
    }

    /// Replace the default `selected_id` signal. Use this to
    /// drive a detail-pane widget off the selected row. The signal carries its
    /// mode (`Selection::new(mode)`); binding never mutates the application state.
    ///
    /// For a [`TreeNode`]-built tree (`Tree::from_root`, where
    /// `N = TreeNodeModel<R>` and thus `N::NodeId = TreeNodeId`), this
    /// builder instantiates at exactly this signature:
    // The §43 signature:
    // pub fn selection(self, selection: Signal<Selection<TreeNodeId>>) -> Self;
    // Card `w5-24`: a tree's node ids ARE the model's stable keys, so the
    // binding needs no key function; the shape is the collection family's one
    // `Selection<K>`.
    pub fn selection(
        mut self,
        signal: impl Into<openapp_signals::SignalBinding<openapp_model::Selection<N::NodeId>>>,
    ) -> Self {
        let signal = signal.into();

        self.cursor = crate::row_keys::selection_cursor(&signal);
        self.selected_id = signal;
        self
    }

    /// **ONE-SHOT event: an external [`DragPayload`] drag was released over
    /// this tree** (the cross-widget file-drag gesture — the same payload
    /// [`crate::Breadcrumb::dropped`] carries), fired with a [`TreeDrop`]:
    /// the id of the row under the release point (a release over the empty
    /// area below the rows resolves to the ROOT — the Finder / VS-Code "drop
    /// into the open folder" semantics) plus the payload. Resolve the node
    /// through your model (`TreeModel::item`). It is
    /// an `Event` the consumer `subscribe`s to; delivered in the flush's
    /// effect phase; keep the `Subscription` alive.
    ///
    /// Minting this (calling it) is what makes the tree ACCEPT `DragPayload`
    /// drags: while no listener is armed the `can_accept` verdict refuses,
    /// so file drags fall through to an enclosing drop target instead of
    /// being silently swallowed.
    ///
    /// This is the app-notification channel only — the tree mutates nothing
    /// and owes no repaint; the subscriber mutates the app's domain model
    /// (typically then rebuilding a [`TreeNode`] tree — expansion / selection
    /// state survives via the stable [`TreeNodeId`]s), and the app's own
    /// signal writes schedule the repaint. Distinct from the internal
    /// row-to-row drag-REORDER channel (a [`Self::reorderable`] tree), which
    /// carries `N::NodeId`, routes through [`MovableTreeModel::move_node`] and
    /// never fires this event. The payload names the target row only — not the
    /// position on it the reorder resolver computes.
    pub fn dropped(&self) -> Event<TreeDrop<N::NodeId>>
    where
        N::NodeId: Send,
    {
        self.dropped.get()
    }

    /// **ONE-SHOT event: a row drag-reorder was committed**, fired
    /// with a [`TreeMove`] on every release of a [`Self::reorderable`] tree's
    /// row drag that resolved to a plan: the dragged node, the planned parent
    /// and final index, and the model's [`MovableTreeModel::move_node`]
    /// outcome. A refused commit (`Err` — the model's rule, or its own error in
    /// [`MoveRefused::Model`]) changed nothing and published nothing; this is
    /// the one place the refusal surfaces. A release with no plan (the drag's
    /// verdict already refused it) fires nothing. Delivered in the flush's
    /// effect phase; keep the `Subscription` alive.
    ///
    /// A sibling of [`Self::dropped`], which reports external `DragPayload`
    /// drops and is untouched by the reorder channel.
    pub fn moved(&self) -> Event<TreeMove<N::NodeId>>
    where
        N::NodeId: Send,
    {
        self.moved.get()
    }

    /// Core `DragPayload` drop dispatch, shared by the
    /// `DropTarget<DragPayload>` trait body (the [`TreeNode`]-tree
    /// instantiation below) and mirrored by the arena-registered typed +
    /// erased closures in [`Widget::mount`]. Resolves the
    /// row under the target-LOCAL `local_pos` (falling back to the ROOT
    /// for a release below the last row) and fires the installed
    /// [`Self::dropped`] handler with `(&node, payload)`. Ctx-free so it
    /// is directly unit-testable (the breadcrumb
    /// `dispatch_segment_drop` shape). No-op while no handler is
    /// installed.
    ///
    /// Borrow hygiene: the node snapshot is CLONED out of the model
    /// borrow before the handler runs, so the handler may re-enter the
    /// tree (expand/select/toggle) without a `RefCell` double-borrow.
    #[cfg(test)]
    fn dispatch_payload_drop(&self, local_pos: Point, payload: &DragPayload) {
        if !self.dropped.is_armed() {
            return;
        }
        let target_id = visible_row_at_y(
            &*self.model.borrow(),
            &self.expanded_ids.get(),
            self.row_pitch(),
            local_pos.y,
        )
        .map(|(id, _depth, _top)| id)
        .unwrap_or_else(|| self.model.borrow().root());
        self.dropped.fire(TreeDrop {
            target: target_id,
            payload: payload.clone(),
        });
    }

    /// Override the per-depth indent in logical pixels. Default: the
    /// disclosure glyph box plus half the spacing ramp's `lg` step (`18.0` at
    /// the stock ramps).
    pub fn indent(mut self, indent: f32) -> Self {
        self.indent = Some(indent.max(0.0));
        self
    }

    /// The disclosure glyph box at the row face `font` — the glyph is drawn
    /// at `12/13` of the row face (the historical 12 px chevron in a 13 px row).
    fn disclosure_glyph_box(font: f32) -> f32 {
        font * (12.0 / 13.0)
    }

    /// **The disclosure cell**: the width reserved at
    /// the start of each row for the `▸` / `▾` glyph — its glyph box at the row
    /// face plus half the ramp's `lg` step — and the hit-test boundary of the
    /// glyph. `18.0` at the stock ramps.
    fn disclosure_cell(font: f32, spacing: &openapp_style::SpacingScale) -> f32 {
        Self::disclosure_glyph_box(font) + openapp_style::SpacingScale::half(spacing.lg)
    }

    /// The stock per-depth indent: one disclosure cell, so a child's chevron
    /// sits under its parent's label.
    fn stock_indent(font: f32, spacing: &openapp_style::SpacingScale) -> f32 {
        Self::disclosure_cell(font, spacing)
    }

    /// The per-depth indent: the [`Tree::indent`] override, else the stock one.
    fn resolved_indent(&self, font: f32, spacing: &openapp_style::SpacingScale) -> f32 {
        self.indent
            .unwrap_or_else(|| Self::stock_indent(font, spacing))
    }

    /// Fix the per-row height in logical pixels. The explicit height wins;
    /// the density sets the default (the row type × the density).
    pub fn row_height(mut self, h: f32) -> Self {
        self.row_height = h.max(8.0);
        self.explicit_row_height = true;
        self.prepared_row_height.set(self.row_height);
        self
    }

    /// Test-support hook: explicitly arm the in-flight drag with a
    /// specific NodeId. Mirrors
    /// `NoteListPane::arm_drag` — production code arms this from
    /// inside `Widget::handle` MouseDown; tests arm directly
    /// so they do NOT depend on the drag-initiation heuristic.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn arm_drag(&self, id: N::NodeId) {
        *self.active_drag.borrow_mut() = Some(id);
    }

    /// **__test-support hook.** Returns a cloned handle to
    /// the interior `active_drag` cell. Because the returned `Rc`
    /// keeps the `RefCell` alive past the widget's own `Drop`, a test
    /// can capture this handle BEFORE dropping the `Tree<N>` and then
    /// observe whether `Drop` actually cleared the cell to `None` —
    /// the behavioral witness for the lifecycle-cleanup guarantee
    /// (see [`Drop for Tree<N>`]).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __active_drag_handle(&self) -> Rc<RefCell<Option<N::NodeId>>> {
        Rc::clone(&self.active_drag)
    }

    /// Toggle the expanded state of `id`. Public so user code (a
    /// "Collapse All" button, a keyboard shortcut binding) can
    /// drive the same code path the disclosure-triangle click
    /// invokes.
    pub fn toggle(&self, id: N::NodeId) {
        // Total over an arbitrary `id` — an id absent from the model is a
        // no-op (never panics in the `notify_expand` node() dispatch), the
        // same guarantee `expand` / `select` give.
        if !contains(&*self.model.borrow(), id) {
            return;
        }
        super::rows::set_expanded(
            &self.expanded_ids,
            id,
            !self.expanded_ids.peek().contains(&id),
        );
    }

    /// Imperative expand: insert `id` into `expanded_ids` if absent.
    /// No-op if already expanded.
    ///
    /// **Total over an arbitrary `id`.** An id not in the model is a no-op:
    /// nothing is inserted into `expanded_ids` and the expanded signal does not
    /// change (it is NOT an error and never panics — mirroring [`Self::collapse`],
    /// which is a pure `HashSet::remove`). Validity is a MEMBERSHIP check
    /// (the root, or a node the model reports a parent for), not a visibility one, so a valid but
    /// currently-collapsed id (an ancestor unexpanded) still expands + fires.
    pub fn expand(&self, id: N::NodeId) {
        if !contains(&*self.model.borrow(), id) {
            return;
        }
        super::rows::set_expanded(&self.expanded_ids, id, true);
    }

    /// Imperative collapse: remove `id` from `expanded_ids`. No-op
    /// if not currently expanded.
    pub fn collapse(&self, id: N::NodeId) {
        super::rows::set_expanded(&self.expanded_ids, id, false);
    }

    /// Set the selected row id. Public so test code + user-facing
    /// keyboard navigation can drive single-selection state.
    ///
    /// The newly selected row is revealed in the nearest declared viewport
    /// around the tree (through the runtime); the imperative path
    /// reveals too, not just keyboard navigation.
    pub fn select(&self, id: Option<N::NodeId>) {
        // Total over an arbitrary id: selecting a node not in the model is a
        // no-op (leaves the prior selection intact, never panics in the
        // `on_select` node() dispatch). `select(None)` always clears.
        // Membership — not visibility — is the gate, so a valid but
        // collapsed-out-of-view id still becomes the selection.
        if let Some(inner) = id {
            if !contains(&*self.model.borrow(), inner) {
                return;
            }
        }
        if id.is_some_and(|id| !self.row_is_enabled(id)) {
            return;
        }
        // Owner ruling #1: the `selected_id` write IS the selection
        // notification (observe `selection_signal()`; no `on_select`).
        match id {
            Some(id) => {
                crate::row_keys::click_row(
                    &self.selected_id,
                    id,
                    openapp_platform::Modifiers::NONE,
                    &[id][..],
                );
                self.scroll_into_view(id);
            }
            None => {
                self.selected_id
                    .update_if_changed(|selection| selection.clear());
            }
        }
    }

    /// **fix61 — the visible-row index of `id`** in depth-first preorder of the
    /// expanded tree (the SAME walk `paint` runs), or `None` if `id` is not
    /// currently visible (an ancestor is collapsed). Row `idx` paints at
    /// content-Y `idx * row_height`.
    fn visible_row_index(&self, id: N::NodeId) -> Option<usize> {
        let mut current = 0usize;
        let mut found: Option<usize> = None;
        self.walk_visible(|_depth, row_id| {
            if found.is_none() {
                if row_id == id {
                    found = Some(current);
                }
                current += 1;
            }
        });
        found
    }

    /// Reveal the row for `id`: no-op when `id` is not
    /// currently visible (a collapsed ancestor) or the tree is not mounted.
    fn scroll_into_view(&self, id: N::NodeId) {
        if let Some(index) = self.visible_row_index(id) {
            self.scroll_index_into_view(index);
        }
    }

    /// Reveal visible row `index` in the nearest declared viewport around the
    /// tree, through the runtime ([`openapp_widget::MountedNode::reveal`]). The
    /// row's rect is in the tree's own space, `index × row_height` down; the
    /// viewport that holds the tree scrolls, outer ones do not, and a row
    /// already visible moves nothing.
    fn scroll_index_into_view(&self, index: usize) {
        if let Some(mounted) = self.mounted.get() {
            let width = self.layout_bounds.peek().unwrap_or_default().size.width;
            mounted.reveal(self.row_local_rect(index, width));
        }
    }

    /// Read the current `expanded_ids` Signal handle.
    pub fn expanded_signal(&self) -> ReadSignal<HashSet<N::NodeId>> {
        self.expanded_ids.read_only()
    }

    /// Read the current `selected_id` Signal handle.
    pub fn selection_signal(&self) -> ReadSignal<openapp_model::Selection<N::NodeId>> {
        self.selected_id.read_only()
    }

    /// Walk the visible-row list and call `visit(depth, id)` for
    /// each row in depth-first preorder. The walk visits only
    /// nodes whose ancestor chain is in `expanded_ids`.
    ///
    /// This is the **lazy-load load-bearing point**: the model's
    /// `children(id)` method is called HERE, ONCE per expanded
    /// node, ONLY for nodes in `expanded`. Non-expanded subtrees
    /// are not walked.
    ///
    /// Returns the total number of visible rows.
    pub fn walk_visible<F>(&self, mut visit: F) -> usize
    where
        F: FnMut(usize, N::NodeId),
    {
        let rows = self.rows();
        for &(id, depth) in &rows.rows {
            visit(depth, id);
        }
        rows.rows.len()
    }

    /// **The selection readout — the "which row is selected, out of how many"
    /// audible fact a virtualized [`Tree`] cannot carry as per-row child
    /// nodes.** Returns `(selected_count, first_selected_visible_index,
    /// visible_row_count)` for [`crate::collection_a11y::collection_value`],
    /// computed non-subscribing (`peek`) because the accessibility publish walk
    /// runs OUTSIDE any tracking scope — the paint-side `.get()` of
    /// `selected_id` + `expanded_ids` already owns the republish edge, so a
    /// selection flip OR an expand/collapse (which changes the visible-row set)
    /// repaints AND republishes the container node with the fresh readout.
    ///
    /// `first_selected_visible_index` is the selected node's 0-based position
    /// in the SAME depth-first preorder `paint` walks, or `None` when the
    /// selection is collapsed out of view (an ancestor is not expanded) — in
    /// which case the readout degrades to the collection-size floor rather than
    /// announcing a phantom row.
    fn selection_readout(&self) -> (usize, Option<usize>, usize) {
        let rows = self.rows();
        let selected = self.selected_id.peek();
        let first = selected.first().and_then(|id| rows.index.get(id)).copied();
        (selected.len(), first, rows.rows.len())
    }

    /// **container-item-nodes (a11y-airtight)** — the MATERIALIZED
    /// (expanded-path VISIBLE window) [`openapp_a11y::AxItemCollection`] a
    /// [`Tree`] publishes via `Widget::accessibility_items`: one
    /// [`openapp_a11y::AxRole::TreeItem`] item per VISIBLE row, in the SAME
    /// depth-first-preorder [`Self::walk_visible`] paints — so a VoiceOver user
    /// can enumerate the rows, hear which is selected + its "N of M" ordinal +
    /// its nesting `level`, hear whether an expandable row is
    /// expanded/collapsed, and press one to select it. The developer writes ZERO
    /// a11y code beyond naming the tree.
    ///
    /// - `total` = the VISIBLE-row count (the expanded-path window), matching
    ///   [`Self::selection_readout`]'s denominator, so the container readout
    ///   ("Row 4 of 20") and the per-item "N of M" agree.
    /// - Each item's `key` is a STABLE hash of its `TreeNavigation::NodeId` —
    ///   NOT the visible-window index (the toast lesson): a row keeps its
    ///   synthetic NodeId across an expand/collapse that shifts its position,
    ///   and a row hidden by a collapsing ancestor has its key VANISH from the
    ///   collection so the engine SHEDS its node (no ghost / no aliasing a
    ///   survivor's identity onto it). Its `position` is the 0-based index in
    ///   the visible preorder walk (the "N of M" ordinal). The inbound
    ///   [`openapp_a11y::AxItemAction`] resolves the key back to its
    ///   `NodeId` by re-walking + hash-matching.
    /// - `name` is the row's own cell label (the cell fn of [`Self::new`]) — the SAME text
    ///   `paint` draws (`widget.rs` row-label paint), so the announced name and
    ///   the rendered label can never drift.
    /// - `expanded` is `Some(is_expanded)` for an EXPANDABLE row (so an AT
    ///   announces "expanded"/"collapsed") and `None` for a leaf.
    /// - `level` is the 1-based nesting depth (`accesskit` `Level`).
    /// - `rect` is [`Self::row_local_rect`] — the SAME row geometry `paint`
    ///   places the row band with — so the published item bounds land on the
    ///   painted row. A frameless item node reports `NSRect::ZERO` on macOS: the
    ///   accessibility cursor skips it, Voice Control cannot click it and the
    ///   magnifier cannot track it. A never-painted tree (no cached box)
    ///   publishes honestly frameless. A row whose band sits BELOW the painted
    ///   box still publishes its content-absolute frame — a `Tree` is
    ///   parent-offset-windowed (the wrapping `ScrollArea` owns the translate),
    ///   so that IS the row's honest place in the container's content, and the
    ///   inbound `ScrollIntoView` leg brings it on screen.
    ///
    /// Peeked (non-subscribing); the paint-side `.get()` of `selected_id` +
    /// `expanded_ids` owns
    /// the republish edge.
    fn accessibility_item_collection(&self) -> openapp_a11y::AxItemCollection {
        let rows = self.rows();
        let selected = self.selected_id.peek();
        let painted = self.layout_bounds.get().unwrap_or_default();
        let framed = painted.size.width > 0.0 && painted.size.height > 0.0;
        let mut items = Vec::with_capacity(rows.rows.len());
        for (pos, &(id, depth)) in rows.rows.iter().enumerate() {
            // Fetch current metadata, then release the model before invoking
            // application predicates/templates. Ordering belongs to this one
            // fresh projection; content is deliberately not frozen in it.
            let (is_expandable, item) = {
                let model = self.model.borrow();
                (model.is_expandable(id), model.item(id))
            };
            let enabled = item.as_ref().is_some_and(|item| self.row_predicate(item));
            let name = item
                .map(|item| (self.cell_template)(&item).label)
                .filter(|label| !label.is_empty());
            let mut node = crate::collection_a11y::item_node_full(
                openapp_a11y::AxRole::TreeItem,
                name,
                selected.contains(&id),
                is_expandable.then(|| rows.expanded.contains(&id)),
                Some(depth + 1),
            );
            node.state.disabled = !enabled;
            items.push(
                openapp_a11y::AxItem::new(openapp_widget::ax_key(&id), pos, node).with_rect(
                    framed.then(|| {
                        let r = self.row_local_rect(pos, painted.size.width);
                        [r.origin.x, r.origin.y, r.size.width, r.size.height]
                    }),
                ),
            );
        }
        openapp_a11y::AxItemCollection::new(rows.rows.len(), items)
    }

    /// Resolve a published stable key through the existing row projection.
    /// Publication refreshes it once per collection; dispatch validates the
    /// current collection before asking for a binding, so stale keys refuse.
    fn visible_node_for_key(&self, key: u64) -> Option<N::NodeId> {
        self.committed_rows().ax_index.get(&key).copied()
    }

    /// **The visible rows**, fresh: rebuilt only when the
    /// model published a change or the expanded set differs from the one they
    /// were walked at — never for a pointer move or a scroll. A tracked read:
    /// the reading computation (paint, preparation) re-runs on either change.
    fn rows(&self) -> Rc<VisibleRows<N::NodeId>> {
        let (rows, built) =
            super::rows::project(&*self.model.borrow(), self.expanded_ids.get(), &self.rows);
        #[cfg(any(test, feature = "__test-support"))]
        if built {
            self.rows_builds.set(self.rows_builds.get() + 1);
        }
        #[cfg(not(any(test, feature = "__test-support")))]
        let _ = built;
        rows
    }

    /// The rows the tree last painted or prepared ([`Self::rows`] when it has
    /// none yet), unchecked — what the pointer is over is what was drawn. The
    /// item host and the press read these, so a pointer move costs no walk and
    /// no expanded-set read.
    fn committed_rows(&self) -> Rc<VisibleRows<N::NodeId>> {
        let rows = self.rows.borrow().clone();
        rows.unwrap_or_else(|| self.rows())
    }

    /// Test-support: the count of times [`Self::rows`] walked the tree (once
    /// per model or expansion change, never per pointer move or
    /// scroll) — a shared handle, readable after the tree is mounted.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn rows_builds_for_test(&self) -> Rc<Cell<u32>> {
        Rc::clone(&self.rows_builds)
    }
}

/// The drop zone for a Y-offset within a row spanning
/// `[row_top, row_top + pitch)`: an EXPANDABLE row has thirds —
/// upper → Above, middle → Into, lower → Below; a leaf has no "into" (the
/// [`DropPosition::Into`] rule) — upper half → Above, lower half → Below.
fn drop_zone(pitch: f32, row_top: f32, local_y: f32, expandable: bool) -> DropPosition {
    let dy = local_y - row_top;
    if expandable {
        let third = pitch / 3.0;
        if dy < third {
            DropPosition::Above
        } else if dy < third * 2.0 {
            DropPosition::Into
        } else {
            DropPosition::Below
        }
    } else if dy < pitch * 0.5 {
        DropPosition::Above
    } else {
        DropPosition::Below
    }
}

/// Whether `node` is `ancestor` itself or lies in its subtree — an upward walk
/// over `TreeModel::parent` (O(depth), no descent, no child load).
fn is_self_or_descendant<N: TreeModel>(model: &N, node: N::NodeId, ancestor: N::NodeId) -> bool {
    let mut cur = Some(node);
    while let Some(n) = cur {
        if n == ancestor {
            return true;
        }
        cur = model.parent(n);
    }
    false
}

/// Shared prepared row band for painting, accessibility and drop feedback.
fn row_band(pitch: f32, index: usize, width: f32) -> SpaceRect<Local> {
    let rows = openapp_layout::rows::FixedRows::new(pitch);
    SpaceRect::new(
        0.0,
        rows.extent(index),
        openapp_geo::finitize_length(width),
        rows.pitch(),
    )
}
fn row_placement<N: TreeModel>(
    model: &N,
    rows: &[(N::NodeId, usize)],
    pitch: f32,
    y: f32,
    width: f32,
) -> Option<openapp_widget::DropPlacement> {
    use openapp_widget::DropPlacement;
    let index = ((y / pitch) as usize).min(rows.len().checked_sub(1)?);
    let (target, _) = rows[index];
    let rect = row_band(pitch, index, width);
    Some(
        match drop_zone(pitch, rect.origin.y, y, model.is_expandable(target)) {
            DropPosition::Above => DropPlacement::Before(rect),
            DropPosition::Into => DropPlacement::Into(rect),
            DropPosition::Below => DropPlacement::After(rect),
        },
    )
}

/// **THE row-drop resolver** — the one place a released (or
/// hovering) row drag at widget-local `local_y` becomes `(parent, index)`,
/// `index` being the payload's FINAL position among `parent`'s children:
///
/// - `Above(t)` → `(parent(t), index_of(t))`; `Below(t)` →
///   `(parent(t), index_of(t) + 1)`, except below an EXPANDED row with
///   children, which is the gap before its first child: `(t, 0)`;
/// - `Into(t)` (an expandable row's middle) → `(t, child_count(t))` (last);
/// - under the last row → `(root, child_count(root))`;
/// - one lower when the payload leaves an earlier slot of the same parent.
///
/// `None` = REFUSED: the payload is not in the model, the target is the
/// payload, the destination lies in the payload's own subtree, or the target
/// is the root and the zone is beside it (the root has no parent).
fn resolve_row_drop<N: TreeModel>(
    model: &N,
    expanded: &HashSet<N::NodeId>,
    pitch: f32,
    local_y: f32,
    payload: N::NodeId,
) -> Option<(N::NodeId, usize)> {
    if local_y < 0.0 || !contains(model, payload) {
        return None;
    }
    let (parent, index) = match visible_row_at_y(model, expanded, pitch, local_y) {
        None => {
            let root = model.root();
            (root, model.child_count(root))
        }
        Some((target, _depth, row_top)) => {
            if target == payload {
                return None;
            }
            match drop_zone(pitch, row_top, local_y, model.is_expandable(target)) {
                DropPosition::Into => (target, model.child_count(target)),
                DropPosition::Below
                    if expanded.contains(&target) && model.child_count(target) > 0 =>
                {
                    (target, 0)
                }
                zone => {
                    let parent = model.parent(target)?;
                    let at = model.children(parent).iter().position(|c| *c == target)?;
                    (
                        parent,
                        if zone == DropPosition::Above {
                            at
                        } else {
                            at + 1
                        },
                    )
                }
            }
        }
    };
    if is_self_or_descendant(model, parent, payload) {
        return None;
    }
    let index = if model.parent(payload) == Some(parent) {
        let from = model.children(parent).iter().position(|c| *c == payload)?;
        if from < index {
            index - 1
        } else {
            index
        }
    } else {
        index
    };
    Some((parent, index))
}

/// The verdict the drag shows for `payload` at `local_y`: the resolver's plan,
/// if the model's [`MovableTreeModel::can_move`] agrees. The release commits
/// exactly this plan ([`commit_row_drop`]).
fn row_drop_plan<N: TreeModel>(
    model: &N,
    mover: Mover<N>,
    expanded: &HashSet<N::NodeId>,
    pitch: f32,
    local_y: f32,
    payload: N::NodeId,
) -> Option<(N::NodeId, usize)> {
    resolve_row_drop(model, expanded, pitch, local_y, payload)
        .filter(|&(parent, index)| (mover.can_move)(model, payload, parent, index))
}

/// Release a row drag: commit the plan (if any) through the model's
/// [`MovableTreeModel::move_node`] — which publishes the committed change, or
/// nothing on a refused commit — report the outcome on [`Tree::moved`], and
/// clear the drag state either way.
#[allow(clippy::too_many_arguments)]
fn commit_row_drop<N: TreeModel>(
    model: &RefCell<N>,
    mover: Mover<N>,
    expanded: &HashSet<N::NodeId>,
    pitch: f32,
    local_y: f32,
    payload: N::NodeId,
    active_drag: &RefCell<Option<N::NodeId>>,
    moved: &crate::lazy_event::LazyEvent<TreeMove<N::NodeId>>,
) {
    let plan = row_drop_plan(&*model.borrow(), mover, expanded, pitch, local_y, payload);
    if let Some((parent, index)) = plan {
        let outcome = (mover.move_node)(&mut *model.borrow_mut(), payload, parent, index);
        moved.fire(TreeMove {
            node: payload,
            parent,
            index,
            outcome,
        });
    }
    *active_drag.borrow_mut() = None;
}

/// Shared row hit-test: which visible row does `local_y` (widget-local)
/// land on? Returns `(id, depth, row_top)` in the depth-first preorder of the
/// expanded tree (the SAME walk `paint` / `walk_visible` run), or `None`
/// when `local_y` is above the widget or below the last row.
///
/// A free function (not a `Tree` method) because the arena-registered
/// `DragPayload` drop closures cannot capture `&self` — they capture the
/// model `Rc` + the `expanded` signal and call this directly, so
/// The payload drop (the mounted payload-drop callback) and the row drop share one
/// hit-test.
fn visible_row_at_y<N: TreeModel>(
    model: &N,
    expanded: &HashSet<N::NodeId>,
    row_height: f32,
    local_y: f32,
) -> Option<(N::NodeId, usize, f32)> {
    if local_y < 0.0 {
        return None;
    }
    let row_index = (local_y / row_height) as usize;
    let mut current = 0usize;
    let mut stack: Vec<(N::NodeId, usize)> = vec![(model.root(), 0)];
    while let Some((id, depth)) = stack.pop() {
        if current == row_index {
            return Some((id, depth, current as f32 * row_height));
        }
        current += 1;
        if expanded.contains(&id) {
            // Push children in REVERSE so they pop in forward order
            // (mirrors `Tree::walk_visible`).
            for child in model.children(id).into_iter().rev() {
                stack.push((child, depth + 1));
            }
        }
    }
    None
}

// Free constructor mirrors WIDGETS.md §43 + the workspace convention.
/// Free constructor for [`Tree`]. The cells are its
/// argument; [`TreeCell::display`] is the stock cell for
/// `Display` items: `tree(model, TreeCell::display)`.
pub fn tree<N>(model: N, cell: impl Fn(&N::Item) -> TreeCell + 'static) -> Tree<N>
where
    N: TreeModel,
    N::NodeId: Send,
{
    Tree::new(model, cell)
}

// ─────────────────────────────────────────────────────────────────────────
// §43 `TreeNode` adapter — `TreeNodeModel<R>` / `TreeNodeRow<R>` / `from_root`
// ─────────────────────────────────────────────────────────────────────────
//
// The documented WIDGETS.md §43 public node model is the per-node
// [`TreeNode`] trait (each node owns its child forest, identity =
// [`TreeNodeId`]); the widget runs on the one model-object contract,
// [`openapp_model::TreeModel`]. `TreeNodeModel<R>` is the bridge: it
// implements `TreeModel` with `NodeId = TreeNodeId` over a `TreeNode` forest,
// so `Tree::from_root(root)` yields a `Tree` whose `expanded` / `selection`
// builders take `Signal<HashSet<TreeNodeId>>` / `Signal<Selection<TreeNodeId>>`
// (the §43 listing's `Signal<Option<TreeNodeId>>` became the collection
// family's `Selection` in w5-24). See the reconciliation note in
// `tree/model.rs`.

/// Row handle for a [`TreeNode`]-built tree — the `TreeModel::Item` of
/// [`TreeNodeModel`].
///
/// Holds the shared root ([`Rc`]) plus the child-index path to this row's
/// node, so `Clone` is cheap (no subtree duplication — an owned-`R` row
/// would clone the node's entire child forest). Derefs to the domain node
/// `&R`, so an `effect` on `selection_signal()` that resolves the selected
/// row reads domain fields directly. `Display` shows the node's label.
pub struct TreeNodeRow<R: TreeNode> {
    /// Shared handle to the forest root the path walks from.
    root: Rc<R>,
    /// Child-index path from the root to this row's node (empty = the
    /// root itself). Resolved on each access; O(depth).
    path: Vec<usize>,
}

impl<R: TreeNode> TreeNodeRow<R> {
    /// Resolve the borrowed domain node this row denotes.
    pub fn node(&self) -> &R {
        let mut cur: &R = &self.root;
        for &i in &self.path {
            cur = &cur.children()[i];
        }
        cur
    }
}

// Manual impl — `derive(Clone)` would demand `R: Clone`, but cloning a row
// is just an `Rc` bump + a small index-path copy.
impl<R: TreeNode> Clone for TreeNodeRow<R> {
    fn clone(&self) -> Self {
        Self {
            root: Rc::clone(&self.root),
            path: self.path.clone(),
        }
    }
}

impl<R: TreeNode> std::ops::Deref for TreeNodeRow<R> {
    type Target = R;
    fn deref(&self) -> &R {
        self.node()
    }
}

impl<R: TreeNode> std::fmt::Display for TreeNodeRow<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.node().label())
    }
}

/// [`openapp_model::TreeModel`] adapter over a [`TreeNode`] forest.
///
/// Construction walks the forest ONCE, indexing every node by its
/// [`TreeNode::id`] (`rows`), precomputing the child-id lists (`children`)
/// and the parent back-index (`parents`, the O(1) `parent` the contract
/// requires). The walk is over the caller's already-in-memory owned forest
/// (`TreeNode::children` returns `&[Self]` — the data exists before the model
/// does), so the widget-side lazy-children contract is untouched:
/// [`crate::tree::Tree`] still calls
/// [`openapp_model::TreeNavigation::children`] only for expanded nodes, and
/// lazy-load happens by observing the tree's `expanded_signal()` (load, then
/// rebuild with the grown forest — expansion/selection state survives the
/// rebuild because the signals are keyed on the stable [`TreeNodeId`]s, not on
/// the rebuilt model).
///
/// The forest is an immutable snapshot: the adapter is not a
/// [`MovableTreeModel`] (apps reorder their domain data and rebuild), and its
/// publisher never fires.
///
/// [`TreeNode::id`]s MUST be unique within the forest (the
/// hash-of-domain-key idiom gives this); a duplicate is a caller bug and
/// trips a `debug_assert`, with last-writer-wins row resolution in
/// release builds.
pub struct TreeNodeModel<R: TreeNode> {
    /// The one publisher behind both channels (`reactivity()` / `subscribe`).
    notifier: TreeNotifier,
    /// Rows indexed by stable node identity.
    rows: HashMap<TreeNodeId, TreeNodeRow<R>>,
    /// Precomputed child-id lists, same walk order as the forest.
    children: HashMap<TreeNodeId, Vec<TreeNodeId>>,
    /// Parent back-index (child → parent); the root has no entry.
    parents: HashMap<TreeNodeId, TreeNodeId>,
    /// The root node's id ([`openapp_model::TreeNavigation::root`]).
    root_id: TreeNodeId,
}

impl<R: TreeNode> TreeNodeModel<R> {
    /// Build the adapter by walking `root`'s owned forest once.
    pub fn new(root: R) -> Self {
        let root = Rc::new(root);
        let root_id = root.id();
        let mut rows = HashMap::new();
        let mut children = HashMap::new();
        let mut parents = HashMap::new();
        let mut stack: Vec<Vec<usize>> = vec![Vec::new()];
        while let Some(path) = stack.pop() {
            // Resolve the node at `path` (O(depth) — construction only).
            let mut cur: &R = &root;
            for &i in &path {
                cur = &cur.children()[i];
            }
            let id = cur.id();
            debug_assert!(
                !rows.contains_key(&id),
                "TreeNodeModel: duplicate TreeNodeId in the forest — \
                 TreeNode::id() must be unique per node (§43)"
            );
            let kids = cur.children();
            let mut kid_ids = Vec::with_capacity(kids.len());
            for (i, kid) in kids.iter().enumerate() {
                kid_ids.push(kid.id());
                parents.insert(kid.id(), id);
                let mut kid_path = path.clone();
                kid_path.push(i);
                stack.push(kid_path);
            }
            children.insert(id, kid_ids);
            rows.insert(
                id,
                TreeNodeRow {
                    root: Rc::clone(&root),
                    path,
                },
            );
        }
        Self {
            notifier: TreeNotifier::new(),
            rows,
            children,
            parents,
            root_id,
        }
    }
}

impl<R: TreeNode> openapp_model::TreeNavigation for TreeNodeModel<R> {
    type NodeId = TreeNodeId;
    fn root_untracked(&self) -> TreeNodeId {
        self.root_id
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(self.children.get(&id).cloned().unwrap_or_default())
    }
}

impl<R: TreeNode> openapp_model::ModelPublisher for TreeNodeModel<R> {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl<R: TreeNode> TreeModel for TreeNodeModel<R> {
    type Item = TreeNodeRow<R>;

    fn parent_untracked(&self, id: TreeNodeId) -> Option<TreeNodeId> {
        // O(1) — the back-index built with the forest walk.
        self.parents.get(&id).copied()
    }

    fn item_untracked(&self, id: TreeNodeId) -> Option<TreeNodeRow<R>> {
        self.rows.get(&id).cloned()
    }

    fn is_expandable_untracked(&self, id: TreeNodeId) -> bool {
        // `TreeNode::is_expandable` (default: has children; a lazy node may
        // say `true` before its children are loaded).
        self.rows
            .get(&id)
            .is_some_and(|row| row.node().is_expandable())
    }
}

impl<R: TreeNode> Tree<TreeNodeModel<R>> {
    /// **Forest constructor** — build a `Tree` directly from a
    /// [`TreeNode`] forest root (named `from_root` because `Tree::new` is
    /// the model-object constructor).
    ///
    /// The resulting tree's `NodeId` IS [`TreeNodeId`], so
    /// [`Tree::expanded`] / [`Tree::selection`] take the
    /// `Signal<HashSet<TreeNodeId>>` / `Signal<Selection<TreeNodeId>>`. Each
    /// row shows its node's [`TreeNode::label`] and [`TreeNode::icon`].
    pub fn from_root(root: R) -> Self {
        Self::new(TreeNodeModel::new(root), |row: &TreeNodeRow<R>| {
            let node = row.node();
            match node.icon() {
                Some(icon) => TreeCell::new(node.label()).icon(icon.clone()),
                None => TreeCell::new(node.label()),
            }
        })
    }
}

impl<N> Tree<N>
where
    N: MovableTreeModel,
{
    /// **Switch row drag-reorder on** — possible only when the
    /// model implements [`MovableTreeModel`], and only when the app asks, so a
    /// movable model shown in a picker cannot start a drag by accident.
    ///
    /// A row dragged onto another row lands where it is dropped: above or
    /// below it, or into an expandable row as its last child (see the
    /// resolver's rules on [`Tree`]); a drop onto the row itself, into its own
    /// subtree or beside the root is refused, and the model's
    /// [`MovableTreeModel::can_move`] can refuse more. The drag shows the same
    /// verdict the release acts on.
    pub fn reorderable(mut self) -> Self {
        self.mover = Some(Mover {
            can_move: <N as MovableTreeModel>::can_move,
            move_node: <N as MovableTreeModel>::move_node,
        });
        self
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Renderable
// ─────────────────────────────────────────────────────────────────────────

impl<N> Renderable for Tree<N>
where
    N: TreeModel,
{
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // P4.22 §3.10 AP#11 — pseudo-state-bit read, its pointer bits the
        // ROWS' (card `w6-05a`: the runtime's item pointer state).
        let pointer = self.items.peek();
        let psr = crate::pseudo_state_paint::over_items(
            crate::pseudo_state_paint::read_pseudo_state(ctx),
            &pointer,
        );
        // styleable-adoption family 4 — ONE slot stack resolved per surface
        // through the shared item resolver: the tree's BOX, the row under the
        // pointer (a wash, R1, OVER its selection on the ground it sits on),
        // the selected row (card `w3-03`: the accent pair while the tree holds
        // focus, the quiet pair otherwise). A disabled tree dims in the
        // runtime's one layer (card w3-03), not per ink here.
        let selected = self.selected_id.get();
        let hovered = pointer.hovered;
        let looks = self.row_looks(
            &ctx.theme,
            ctx.app_theme(),
            psr,
            openapp_style::GroundRole::Background,
        );
        let over_selection = hovered.filter(|id| selected.contains(id)).and_then(|_| {
            let ground = openapp_style::defaults::selection_ground(psr.focused());
            self.row_looks(&ctx.theme, ctx.app_theme(), psr, ground)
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
        let ring = looks.base.outline(app);
        let pointer_inks = crate::pseudo_state_paint::pointer_rungs_ink(
            &ctx.theme,
            app,
            &self.slots,
            &openapp_style::defaults::collection_slots(
                app,
                false,
                openapp_style::GroundRole::Background,
            ),
        );
        let inks = crate::pseudo_state_paint::RowInks::of(&looks, app, pointer_inks);
        let dim = openapp_style::defaults::disabled_opacity(app);
        let box_radius = looks.base.corner_radius;
        let row_radius = looks.selected.corner_radius;
        let fg = looks.base.ink(app);
        // P5.0-i18n C6/B2c (p5i18n-21) — under an RTL base direction the
        // `▸`/`▾` disclosure triangle mirrors horizontally (about its own glyph
        // box center), unless opted out via `.flip_in_rtl(false)`. Read once
        // here so the per-row `ctx.painter` borrow does not conflict.
        let mirror_triangle = ctx.direction.is_rtl() && self.flip_in_rtl;

        // The tree's BOX. Stock: NO fill of its own — a collection does not
        // paint a ground; the host's ground (a page, a surface panel) shows
        // through (plan §11: it used to fill the PAGE ground even inside a
        // surface panel). P4.22 §3.10's whole-tree wash is now the hovered
        // row's (below).
        openapp_widget::paint_resolved_surface(ctx, bounds, box_radius, &box_surface);
        // focus-outline — the resolved `focus` rung's ring, drawn just INSIDE
        // the full-bleed tree (a sidebar / scroll viewport would clip an
        // outside ring), through the one painter.
        openapp_widget::paint_outline_ring(ctx, bounds, box_radius, ring.inside());

        // Indent guide + row stack — walk visible nodes and paint
        // each row.
        let (font_size, row_h) = self.row_metrics(&ctx.theme);
        let indent_px = self.resolved_indent(font_size, &ctx.theme.spacing);
        // Card w6-05a — the rows come from the one visible-rows list (walked
        // once per model or expansion change), and only the rows the prepared
        // visible band touches are painted (a row straddling its edge is), by
        // position: no row above the band is stepped past. Never prepared →
        // the whole box; fully clipped → no row.
        let rows = self.rows();
        let (band_top, band_bottom) = match self.prepared_visible.get() {
            None => (0.0, bounds.size.height),
            Some(None) => (0.0, 0.0),
            Some(Some((top, bottom))) => (top, bottom.min(bounds.size.height)),
        };
        let window = openapp_layout::rows::FixedRows::new(self.row_pitch()).visible(
            rows.rows.len(),
            band_top,
            band_bottom - band_top,
        );
        let model = self.model.borrow();
        for row_idx in window {
            let (id, depth) = rows.rows[row_idx];
            // Compute row bounds from the row-geometry SSOT (`row_local_rect` —
            // which also feeds the AX item rects, so paint and a11y can never
            // drift); translate by the widget origin → window-local.
            let local = self.row_local_rect(row_idx, bounds.size.width);
            let row_top = bounds.origin.y + local.origin.y;
            let row_rect = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(bounds.origin.x + local.origin.x, row_top),
                size: local.size,
            };

            ctx.painter.save();
            ctx.painter.clip_rect(row_rect);
            // The item door (card `w6-05a`): the selected band across the full
            // row width, then the pointer rung's wash over the row under the
            // pointer (a pointer state outranks `selected`).
            let is_selected = selected.contains(&id);
            let is_pointed = hovered == Some(id);
            let (_, is_active) = pointer.of(&id);
            let state = openapp_widget::ItemState::default()
                .with_hovered(is_pointed)
                .with_active(is_active)
                .with_selected(is_selected);
            let surfaces = over_selected
                .as_ref()
                .filter(|_| is_selected)
                .unwrap_or(&looks);
            openapp_widget::paint_item(ctx, row_rect, row_radius, state, surfaces, |_| {});
            let fg = inks.for_row(is_selected, is_pointed).unwrap_or(fg);
            // Card w6-07a — ONE item fetch per painted row, turned into the row's
            // cell. `None` (not loaded yet) is a placeholder row: its
            // disclosure only, and not enabled.
            let item = model.item(id);
            let cell = item.as_ref().map(|item| (self.cell_template)(item));
            // A MODEL-disabled row's content paints at the one disabled token
            // (a host-painted row has no node for the runtime's layer).
            let row_dimmed = !item.as_ref().is_some_and(|item| self.row_predicate(item));
            if row_dimmed {
                ctx.painter.push_layer(dim);
            }

            // Compute disclosure-triangle position.
            let triangle_x = bounds.origin.x + depth as f32 * indent_px;
            let label_x = triangle_x + self.prepared_disclosure_width.get();

            // Render disclosure triangle for expandable nodes.
            let is_expandable = model.is_expandable(id);
            let is_expanded = rows.expanded.contains(&id);
            if is_expandable {
                // Card glyph-icons: the disclosure chevron is a template icon
                // on the icon ink ladder (it was a text triangle).
                let glyph = if is_expanded {
                    TREE_EXPANDED
                } else {
                    TREE_COLLAPSED
                };
                let glyph_font_size = font_size * (12.0 / 13.0);
                // P5.0-i18n C6/B2c — mirror the glyph box about its own center
                // under RTL; the same mapping moves the box and hit boundary. The row
                // LABEL draw below is NOT mirrored.
                let glyph_x = crate::prepared_paint::place_committed(
                    ctx,
                    &self.layout_bounds,
                    self.layout_bounds.is_bound(),
                    bounds,
                    openapp_geo::space::Rect::<openapp_geo::space::Committed>::new(
                        triangle_x + 2.0 + glyph_font_size * 0.5,
                        0.0,
                        0.0,
                        0.0,
                    ),
                )
                .origin
                .x;
                crate::glyph_icon::draw_glyph_icon(
                    ctx.painter,
                    ctx.scale_factor,
                    glyph,
                    openapp_geo::space::Point::new(glyph_x, row_top + row_h * 0.5),
                    crate::glyph_icon::glyph_side(glyph_font_size),
                    fg,
                    mirror_triangle,
                );
            }

            // Phase 6.2 (icon-sweep B, card p62-09) — per-row leading
            // glyph. When the node carries an icon, rasterize the
            // borrowed `openapp_paint::Icon` resource at the row label's
            // metric and blit it LEADING of the label (RIGHT of the
            // disclosure column at `label_x`), then SHIFT the label
            // origin right by `icon_box + gap` so the glyph never eats
            // label width. When `None`, this whole arm is skipped and the
            // label paints at the unshifted `label_x` — byte-identical to
            // pre-icon-sweep. Mirrors `Button::icon`'s Leading arm
            // (button.rs:1668-1707): rasterize via the resource's
            // per-(size, scale_factor, tint) cache + blit via the
            // EXISTING `Painter::draw_image` (the Tree learns nothing
            // about SVG/Skia — the walker lives in openapp-paint).
            let icon_label_font_size = font_size;
            let mut label_x = label_x;
            if let Some(icon) = cell.as_ref().and_then(|cell| cell.icon.as_ref()) {
                let icon_box = crate::button::button_icon_box(icon_label_font_size);
                let icon_y = row_top + (row_h - icon_box) * 0.5;
                let dest = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(label_x, icon_y),
                    size: Size {
                        width: icon_box,
                        height: icon_box,
                    },
                };
                if let Some(image) = icon.rasterized_image_or_tinted(
                    icon_box,
                    icon_box,
                    ctx.scale_factor,
                    openapp_paint::IconInk::inherited(fg),
                ) {
                    let dest = crate::prepared_paint::place_committed(
                        ctx,
                        &self.layout_bounds,
                        self.layout_bounds.is_bound(),
                        bounds,
                        dest,
                    );
                    ctx.painter.draw_image(&image, dest);
                }
                // Reserve the glyph box: shift the label right by
                // `icon_box + gap` (the P3.5.1 clip-class invariant —
                // reserve, do not overlap).
                label_x += icon_box + crate::button::icon_label_gap(&ctx.theme);
            }

            // Render the row label.
            let label = cell.as_ref().map_or("", |cell| cell.label.as_str());
            if !label.is_empty() {
                let font_size = icon_label_font_size;
                let label_paragraph =
                    /* Was: model labels inherited chrome text styling. */ crate::typography::declared_content_paragraph(ctx, &self.slots, label, font_size, fg);
                let band = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(label_x, row_top),
                    size: Size {
                        width: (bounds.origin.x + bounds.size.width - label_x).max(0.0),
                        height: row_h,
                    },
                };
                let band = crate::prepared_paint::place_committed(
                    ctx,
                    &self.layout_bounds,
                    self.layout_bounds.is_bound(),
                    bounds,
                    band,
                );
                let label_origin = label_paragraph.origin_in(
                    band,
                    TextBox::CapBand,
                    if ctx.direction.is_rtl() {
                        Alignment::CenterRight
                    } else {
                        Alignment::CenterLeft
                    },
                );
                ctx.painter.draw_paragraph(&label_paragraph, label_origin);
            }

            if row_dimmed {
                ctx.painter.pop_layer();
            }
            ctx.painter.restore();
        }
        // Suppress unused-borrow warning when there are no rows.
        let _ = ctx.scale_factor;
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Widget — event handling
// ─────────────────────────────────────────────────────────────────────────

impl<N> Tree<N>
where
    N: TreeModel,
{
    fn visible_ids(&self) -> Vec<N::NodeId> {
        self.rows().rows.iter().map(|(id, _)| *id).collect()
    }

    /// Whether a row takes selection, the keyboard cursor and clicks: the
    /// app's [`Self::row_enabled`] predicate AND a loaded item — a node whose
    /// `TreeModel::item` is `None` (not loaded yet) is a placeholder row, not
    /// enabled.
    fn row_is_enabled(&self, id: N::NodeId) -> bool {
        self.model
            .borrow()
            .item_untracked(id)
            .is_some_and(|item| self.row_predicate(&item))
    }

    /// The app's [`Self::row_enabled`] predicate alone (paint has the item in
    /// hand and adds the loaded half itself — one item fetch per row).
    fn row_predicate(&self, item: &N::Item) -> bool {
        self.row_enabled
            .as_ref()
            .is_none_or(|enabled| enabled(item))
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Widget
// ─────────────────────────────────────────────────────────────────────────

/// styleable-adoption family 4 — the tree's one style storage, per surface
/// (through [`openapp_widget::ItemSurfaces`]): the base slot is the tree's BOX
/// (stock: no fill — the host's ground shows through; as `color` the rows'
/// ink), `hover` / `active` wash the ONE row under the pointer, `selected` is
/// the selected row's look (fill, and the ink of its glyph, icon and label),
/// `focus` rings the box, `disabled` is the one dim (a single row:
/// [`Tree::row_enabled`], at the same token). Rejected: `padding` (rows are
/// full-bleed) and `shadow` (the tree casts none).
impl<N> Styleable for Tree<N>
where
    N: TreeModel,
{
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        !matches!(target, StyleTarget::Padding | StyleTarget::Shadow)
    }
}

impl<N> openapp_widget::Sizable for Tree<N>
where
    N: TreeModel,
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
impl<N> openapp_widget::Accessible for Tree<N>
where
    N: TreeModel,
{
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<N> Tree<N>
where
    N: TreeModel,
{
    fn apply_ax_item(&self, key: u64, action: openapp_a11y::AxItemAction) {
        let Some(id) = self.visible_node_for_key(key) else {
            return;
        };
        match action {
            openapp_a11y::AxItemAction::Click => {
                self.select(Some(id));
            }
            openapp_a11y::AxItemAction::ScrollIntoView => {
                self.scroll_into_view(id);
            }
        }
    }
}

impl<N> Widget for Tree<N>
where
    N: TreeModel,
{
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(key) = target else {
            return openapp_widget::AxActionTable::default();
        };
        let Some(id) = self.visible_node_for_key(key) else {
            return openapp_widget::AxActionTable::default();
        };
        let table = openapp_widget::AxActionTable::default()
            .click(move |_ctx| self.apply_ax_item(key, openapp_a11y::AxItemAction::Click))
            .reveal(move |_ctx| {
                self.apply_ax_item(key, openapp_a11y::AxItemAction::ScrollIntoView)
            });
        if self.model.borrow().is_expandable(id) {
            table.expansion(
                self.expanded_ids.peek().contains(&id),
                move |action, _ctx| match action {
                    openapp_a11y::AxExpandAction::Expand => self.expand(id),
                    openapp_a11y::AxExpandAction::Collapse => self.collapse(id),
                },
            )
        } else {
            table
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.layout_bounds))
    }

    /// The keyboard page is the visible part of the tree, so a
    /// scroll of a viewport around it re-prepares it.
    fn geometry_uses_visible_rect(&self) -> bool {
        true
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
    // states the tree paints with, for the runtime's layer. A pointer rung's
    // BACKGROUND is the hovered row's; its OPACITY is the node's.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        let states = crate::pseudo_state_paint::selected_states(state, false);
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

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // A disabled tree takes no input (the Radio / Checkbox gate).
        if self.is_disabled.get() {
            return EventResult::Ignored;
        }
        match event {
            UiEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers,
                ..
            } => {
                // **P4.10-fix1 (closes P4.25 #V23-6).** The runtime's
                // three-phase dispatcher delivers `UiEvent::MouseDown`
                // with `pos` in **window-local** coordinates (see
                // `crates/openapp-widget/src/dispatch.rs:118-183` —
                // `dispatch` passes the `UiEvent` straight through to
                // each widget's `Widget::handle` without
                // translation). When the Tree sits at a non-zero
                // window origin (the file-explorer production
                // composition places it at roughly `(8, 40)` below
                // the breadcrumb chip row), pre-fix1 `Tree::handle`'s
                // `let local_y = pos.y` clause mis-resolved row
                // indices — a MouseDown at window y=40 on the root
                // disclosure triangle picked row_index=1 (`40/22 =
                // 1`), skipped the toggle arm, and silently selected
                // the wrong row.
                //
                // The V-23 test (`tests/v23_file_explorer_user_binary.rs`)
                // surfaced this in its 18×6 hit-test scan: every
                // dispatch missed the disclosure triangle, the
                // `expanded_ids` flip never landed, and the test
                // fell back to a direct signal `.update(...)` —
                // bypassing the production input layer entirely.
                //
                // Fix: recover widget-local coordinates through the one
                // door, `GeometryBounds::to_local` (G12, card `w5-68` (d)),
                // then the direction's mirror on the LOCAL x inside the
                // origin-zero box.
                //
                // Card w6-05a — the pressed row is the ITEM under the press:
                // the runtime resolved it through this tree's item host before
                // this dispatch (a disabled row is never an item under the
                // pointer); its depth is its visible row's.
                //
                // Only a press that takes a row arms the row drag below; one on
                // a disclosure triangle, a disabled row or the space around the
                // rows drags nothing, and an earlier press's row is not left
                // armed for it.
                *self.active_drag.borrow_mut() = None;
                let local = self.layout_bounds.to_local(*pos);
                let size = self.layout_bounds.get().unwrap_or_default().size;
                let local_x = self
                    .layout_bounds
                    .visual(
                        Rect {
                            origin: Point::ZERO,
                            size,
                        },
                        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                            local.x, 0.0, 0.0, 0.0,
                        ),
                    )
                    .origin
                    .x;
                let pressed = self.items.peek().hovered.and_then(|id| {
                    let rows = self.committed_rows();
                    rows.index
                        .get(&id)
                        .map(|&position| (id, rows.rows[position].1))
                });
                if let Some((id, depth)) = pressed {
                    let triangle_left = depth as f32 * self.prepared_indent.get();
                    let triangle_right = triangle_left + self.prepared_disclosure_width.get();
                    if local_x >= triangle_left && local_x < triangle_right {
                        // Click on disclosure triangle — toggle
                        // expansion. The model's children() call
                        // is guarded behind expandable check.
                        let is_expandable = self.model.borrow().is_expandable(id);
                        if is_expandable {
                            self.toggle(id);
                            return EventResult::Handled;
                        }
                    }
                    // Otherwise: the row takes the press through the ONE click
                    // routine of the row collections (card w6-07b) — Shift
                    // extends over the visible rows, the accelerator toggles,
                    // the selection's mode decides.
                    let mut rows = self.visible_ids();
                    if modifiers.shift {
                        // The range leaves out the disabled rows.
                        let anchor = self.selected_id.peek().anchor().copied();
                        rows.retain(|row| {
                            *row == id || Some(*row) == anchor || self.row_is_enabled(*row)
                        });
                    }
                    crate::row_keys::click_row(&self.selected_id, id, *modifiers, rows.as_slice());
                    // **P4.7-fix1 — populate the drag-source payload cell
                    // for the runtime's MouseDown→DragEvent::Start
                    // translation arm.** The runtime's translation arm
                    // hit-tested the press position to this Tree widget
                    // and recorded `pending_drag` BEFORE the dispatch
                    // reached this handler. On the subsequent
                    // threshold-cross MouseMove, the runtime invokes
                    // the snapshot closure registered in
                    // `mount` below; the closure
                    // captures a clone of `self.active_drag` and reads
                    // back the NodeId we set here. Without this write,
                    // the snapshot closure resolves to `None` and the
                    // drag does not originate with the expected payload.
                    //
                    // Pre-P4.7-fix1 this write was a "dead write" — the
                    // runtime had no input-translation arm to invoke
                    // any reader. Post-fix1 the runtime DOES translate,
                    // and the snapshot closure is the consumer.
                    // Card w6-07a: only a `reorderable` tree has a row drag.
                    if self.mover.is_some() {
                        *self.active_drag.borrow_mut() = Some(id);
                    }
                    return EventResult::Handled;
                }
                EventResult::Ignored
            }
            UiEvent::KeyDown { key, modifiers, .. } => {
                // The last row a click or a key reached, as in a table: a Shift
                // extension moves it and leaves the anchor behind.
                let current = self.selected_id.peek().current().copied();
                if let Some(navigation) = crate::row_cursor::RowNavigation::for_key(key, *modifiers)
                {
                    let rows = self.rows();
                    let source: &dyn openapp_widget::RowKeys<N::NodeId> = &*rows;
                    // A deliberately selected collapsed descendant stays latent;
                    // keyboard navigation starts in the currently visible rows.
                    let current = current.filter(|id| rows.index.contains_key(id));
                    // A page is the part of the tree that is visible (card
                    // w6-07b): inside a scroll viewport the rows that fit in it,
                    // never the whole content box. Fully clipped or detached,
                    // the tree's own box. `page_size` never answers zero.
                    let viewport_h = match self.prepared_visible.get() {
                        Some(Some((top, bottom))) => bottom - top,
                        _ => self.layout_bounds.peek().unwrap_or_default().size.height,
                    };
                    navigation.advance_from(
                        &self.cursor,
                        current,
                        source,
                        crate::row_cursor::RowPage {
                            viewport_height: viewport_h,
                            pitch: Some(self.row_pitch()),
                        },
                        |index| self.row_is_enabled(rows.rows[index].0),
                        |index| self.scroll_index_into_view(index),
                    );
                    return EventResult::Handled;
                }
                match ctx.direction().horizontal_key(key) {
                    Key::ArrowRight => {
                        if let Some(id) = current {
                            let expandable = self.model.borrow().is_expandable(id);
                            let already_expanded = self.expanded_ids.get().contains(&id);
                            if expandable && !already_expanded {
                                self.expand(id);
                                return EventResult::Handled;
                            }
                        }
                        EventResult::Ignored
                    }
                    Key::ArrowLeft => {
                        if let Some(id) = current {
                            if self.expanded_ids.get().contains(&id) {
                                self.collapse(id);
                                return EventResult::Handled;
                            }
                            // Card w6-07b — a collapsed row (or a leaf) moves to
                            // its parent row (the outline convention), unless the
                            // parent is disabled; the root has no parent.
                            let parent = self.model.borrow().parent_untracked(id);
                            if let Some(parent) = parent.filter(|p| self.row_is_enabled(*p)) {
                                self.select(Some(parent));
                                return EventResult::Handled;
                            }
                        }
                        EventResult::Ignored
                    }
                    _ => EventResult::Ignored,
                }
            }
            // Card A (collection-parity) — wheel / trackpad `UiEvent::Scroll` is
            // deliberately N/A for `Tree`: unlike the self-viewport-bounded
            // siblings (`ListView` / `TableView` / standalone `VirtualList`, which
            // declare their viewport at mount and let the runtime drive the
            // wheel — w5-14a), `Tree` owns no scroll offset
            // of its own — it reveals its selected row through the runtime
            // (`MountedNode::reveal`, card w6-07b) in the viewport around it. That
            // `ScrollArea` owns the offset + handles the wheel, so `Tree` lets
            // `Scroll` (and every other unhandled event) fall through to `Ignored`
            // and bubble to that enclosing scroller. No behavior change.
            _ => EventResult::Ignored,
        }
    }

    fn cursor_icon(
        &self,
        _local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        None
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {
        // Tree is a leaf widget at the arena layer — it paints all
        // visible rows itself rather than registering a sub-widget
        // per row. Virtualized row arena entries are a v0.2
        // consideration if scrolling demands it (per Sub-deliverable B);
        // registered in `docs/compaction_temp.md` §10 P4.10-fix1 entry.
    }

    fn type_name(&self) -> &'static str {
        "Tree"
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let visible = ctx.visible_rect(bounds).map(|visible| {
            let top = visible.origin.y - bounds.origin.y;
            (top, top + visible.size.height)
        });
        self.prepared_visible.set(Some(visible));
        let (font, pitch) = self.row_metrics(ctx.theme);
        self.prepared_row_height.set(pitch);
        self.prepared_disclosure_width
            .set(Self::disclosure_cell(font, &ctx.theme.spacing));
        self.prepared_indent
            .set(self.resolved_indent(font, &ctx.theme.spacing));
        // Card `w6-05a` — the rows the pointer is resolved over are this
        // frame's (a model or expansion change walks them once, here).
        let _ = self.rows();
        // Card `w5-24` (R1): a node the model no longer has drops out of the
        // selection — no other row takes its place. Membership, not
        // visibility, is the test: a selection in a collapsed subtree stays.
        {
            let model = self.model.borrow();
            openapp_model::Selection::retain_present(&self.selected_id, |id: &N::NodeId| {
                contains(&*model, *id)
            });
        }
        if let Some(selected) = self.selected_id.get().anchor().copied() {
            // A disabled identity reconciles to a live eligible visible row.
            if !self.row_is_enabled(selected) {
                let ids = self.visible_ids();
                self.cursor.reconcile(ids.as_slice(), false, |index| {
                    self.row_is_enabled(ids[index])
                });
            }
        }
    }

    /// The Tree's width tracks the available
    /// width (`c.max`); the height is the visible-row extent. So it is
    /// width-DEPENDENT and sources its first-class connected-tree size from a
    /// `width→Size` closure reproducing
    /// `Size{ c.max.width.max(0), rows * row_height }` — `None` (max-content)
    /// reports width 0 (a fill tree has no preferred max-content width). The
    /// row-count height is computed eagerly (the closure captures the value,
    /// not `&self`). Replaces the capture-from-bridge channel.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let height = self.tree_content_height(self.row_metrics(theme).1);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: width.unwrap_or(0.0).max(0.0),
                    height,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    /// **AccessKit accessibility-node override.**
    /// Returns `Some(_)` only when [`Self::accessibility`] or
    /// [`Self::accessibility_label`](openapp_widget::Accessible::accessibility_label) was called. Path A: maps to `AxRole::Tree`.
    /// Per-row `TreeItem` child nodes are NOT published — a [`Tree`] paints all
    /// visible rows itself rather than minting per-row arena entries (the
    /// virtualized-collection design shared with [`crate::ListView`] /
    /// [`crate::TableView`]; the AX publish walk derives topology from
    /// [`Widget::children`], which a `Tree` leaves empty). So the container node
    /// instead carries the live selection audibly.
    ///
    /// **The selection readout (the P1 "selection is inaudible" fix).** The
    /// published node reflects the live `selected_id` / `expanded_ids` Signals
    /// through its `value` readout ONLY — the container carries no
    /// `state.selected` (a11y-airtight NS-tier: only a per-row TreeItem is
    /// selected, never the Tree itself). `value` speaks
    /// the selection's 1-based position within the currently-visible rows
    /// (`"Row 4 of 20"`) or, with nothing selected, the visible-row count
    /// (`"20 items"`) — the `crate::collection_a11y` readout shared with the
    /// flat collections, applied to a `Tree`'s depth-first-preorder visible-row
    /// list. Because `value` folds the visible-row count, an EXPAND / COLLAPSE
    /// (which grows / shrinks that list) republishes the node with a fresh
    /// readout, not just a selection flip. This method peeks (non-subscribing),
    /// mirroring
    /// [`crate::ListView`]; the paint-side `.get()` of both Signals owns the
    /// republish edge.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // COMPLIANCE-BY-DEFAULT (container-default flip) — a tree is a
        // collection: it publishes its structural `AxRole::Tree` node BY
        // DEFAULT so an UNNAMED tree is still enumerable + operable (its
        // synthetic per-row `TreeItem` nodes realize through this node). The
        // `.accessibility` / `.accessibility_label` builders are now PURE
        // OVERRIDES; the opt-OUT is `.accessibility_hidden()`. A structural
        // role carries no name requirement — the selection readout speaks it.
        let role = openapp_a11y::AxRole::Tree;
        let (selected_count, first_selected, visible_rows) = self.selection_readout();
        let value =
            crate::collection_a11y::collection_value(selected_count, first_selected, visible_rows);
        // The NS-tier container door (heat 1 / U6-4): no name, never
        // selected (a per-row property), the readout in `value`.
        Some(crate::collection_a11y::container_node(role, Some(value)))
    }

    /// **container-item-nodes (a11y-airtight) — synthetic per-row `TreeItem`
    /// children BY DEFAULT.** A named `Tree` enumerates its VISIBLE
    /// (expanded-path) rows as `TreeItem` nodes carrying the live selection,
    /// each expandable row's expanded/collapsed state, and its nesting `level`
    /// — the developer writes ZERO a11y code for item enumeration (the opt-out
    /// doctrine). The nodes only reach the AT when the container node publishes
    /// (i.e. the tree was named — the unchanged opt-in gate on
    /// [`Self::accessibility`]); an un-named tree pays nothing.
    ///
    /// Delegates the visible-window walk to
    /// `Self::accessibility_item_collection`. Peeks (non-subscribing),
    /// mirroring
    /// [`Self::accessibility`]; a selection flip OR an expand/collapse repaints
    /// (via the paint-side `.get()`) and republishes these items with the
    /// swapped states.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        // COMPLIANCE-BY-DEFAULT (container-default flip) — the tree publishes
        // its container node BY DEFAULT, so its visible-row `TreeItem` children
        // realize BY DEFAULT too (no opt-in gate). An `.accessibility_hidden()`
        // tree is skipped upstream by `accessibility_suppressed`.
        Some(self.accessibility_item_collection())
    }

    /// **Register the [`openapp_widget::DragSourceDecl`] (`Payload = NodeId`)
    /// snapshot closure in the arena's drag-source registry.**
    ///
    /// The runtime's MouseDown→DragEvent::Start translation arm
    /// invokes this snapshot at threshold-cross time. The closure
    /// captures the widget's `active_drag` cell (populated by the
    /// MouseDown row-select arm in [`Widget::handle`]) and
    /// reads it back to resolve the typed payload.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // Card w6-07b — the handle the selected row is revealed through.
        self.mounted.set(Some(mount.mounted_node()));
        // Card w6-05a — this tree is its rows' item host: the runtime resolves
        // the enabled row under the pointer over the rows the tree last
        // prepared (no walk per move) and writes `items`. A tree owns no
        // offset: its rows are content-absolute in its own frame.
        mount.item_host(
            openapp_widget::ItemHost::new(
                &self.items,
                |tree: &Self| tree.committed_rows() as Rc<dyn openapp_widget::RowKeys<N::NodeId>>,
                |tree: &Self, bounds| {
                    openapp_widget::ItemGeometry::uniform(bounds.origin.y, tree.row_pitch())
                },
            )
            .enabled(|tree: &Self, id: &N::NodeId| tree.row_is_enabled(*id)),
        );
        // Card w6-07a — the row REORDER channel exists only for a
        // `reorderable` tree (a `MovableTreeModel`, switched on by the app).
        // Both the verdict and the release run the one resolver
        // (`row_drop_plan` / `commit_row_drop`), over the target-LOCAL drop
        // position, so what the drag shows is what the release does.
        if let Some(mover) = self.mover {
            let on_drop_typed: Rc<dyn Fn(N::NodeId, Point)> = {
                let model = Rc::clone(&self.model);
                let expanded = self.expanded_ids.clone();
                let row_height = Rc::clone(&self.prepared_row_height);
                let active_drag = Rc::clone(&self.active_drag);
                let moved = Rc::clone(&self.moved);
                Rc::new(move |payload: N::NodeId, pos: Point| {
                    commit_row_drop(
                        &model,
                        mover,
                        &expanded.peek(),
                        row_height.get(),
                        pos.y,
                        payload,
                        &active_drag,
                        &moved,
                    );
                })
            };
            let model = Rc::clone(&self.model);
            let expanded = self.expanded_ids.clone();
            let row_height = Rc::clone(&self.prepared_row_height);
            let bounds = self.layout_bounds.clone();
            let rows = Rc::clone(&self.rows);
            // The runtime owns feedback and terminal erasure from this one
            // accepted placement verdict.
            // A node id names a row of THIS tree's model alone, so a row dragged
            // over from another tree is refused, not looked up here.
            let reorder = openapp_widget::DropDecl::new(move |payload: N::NodeId, pos| {
                on_drop_typed(payload, pos)
            })
            .resolve(move |payload, pos| {
                let model = model.borrow();
                let expanded = expanded.peek();
                let pitch = row_height.get();
                row_drop_plan(&*model, mover, &expanded, pitch, pos.y, *payload)?;
                row_placement(
                    &*model,
                    &rows.borrow().as_ref()?.rows,
                    pitch,
                    pos.y,
                    bounds.local_peek()?.size.width,
                )
            });
            mount.drop_target(openapp_widget::__private::own_drags_only(reorder));
            let active_drag = Rc::clone(&self.active_drag);
            mount.drag_source(
                openapp_widget::__private::declining_drag_source(
                    // The row the MouseDown handler recorded, or no drag when the
                    // press took none. TAKEN: once the drag has started the
                    // runtime carries the payload, so the tree holds no drag state
                    // — a drop the verdict refuses (which never reaches `on_drop`)
                    // leaves nothing behind (w6-07a).
                    move |_press_pos: SpacePoint<Local>| active_drag.borrow_mut().take(),
                )
                .ghost(tree_drag_ghost),
            );
        }
        {
            // ── §43 — the SECOND payload type: external `DragPayload` drops ──
            //
            // Registered alongside the `N::NodeId` reorder sidecar above — the
            // erased registry is `(WidgetId, TypeId)`-keyed (the §43 re-key in
            // `openapp-widget/src/arena.rs`), so both coexist; the runtime's
            // TypeId pair-match routes each in-flight drag to the right entry.
            // The closures mirror `Tree::dispatch_payload_drop` /
            // `DropTarget::<DragPayload>::can_accept` over cloned `Rc` cells
            // (Tree is not `Clone` — the house inline-mirror pattern), sharing
            // the SAME `visible_row_at_y` hit-test the trait body uses.
            let resolve_drop_row = {
                let model = Rc::clone(&self.model);
                let expanded = self.expanded_ids.clone();
                let row_height = Rc::clone(&self.prepared_row_height);
                move |local: Point| -> N::NodeId {
                    let m = model.borrow();
                    visible_row_at_y(&*m, &expanded.get(), row_height.get(), local.y)
                        .map(|(id, _depth, _top)| id)
                        .unwrap_or_else(|| m.root())
                }
            };
            let on_drop_typed_payload: Rc<dyn Fn(DragPayload, Point)> = {
                let dropped = Rc::clone(&self.dropped);
                Rc::new(move |payload: DragPayload, pos: Point| {
                    if !dropped.is_armed() {
                        return;
                    }
                    let target_id = resolve_drop_row(pos);
                    // Owner ruling #1: fire the one-shot (delivered at the flush —
                    // a subscriber that mutates the model re-enters nothing).
                    dropped.fire(TreeDrop {
                        target: target_id,
                        payload,
                    });
                })
            };
            let can_accept_payload: Rc<dyn Fn(&DragPayload, Point) -> bool> = {
                let dropped = Rc::clone(&self.dropped);
                Rc::new(move |_payload: &DragPayload, _pos: Point| dropped.is_armed())
            };
            let model = Rc::clone(&self.model);
            let expanded = self.expanded_ids.clone();
            let pitch = Rc::clone(&self.prepared_row_height);
            let bounds = self.layout_bounds.clone();
            mount.drop_target(
                openapp_widget::DropDecl::new(move |payload: DragPayload, pos| {
                    on_drop_typed_payload(payload, pos)
                })
                .resolve(move |payload, pos| {
                    if !can_accept_payload(payload, pos) {
                        return None;
                    }
                    let model = model.borrow();
                    let width = bounds.local_peek()?.size.width;
                    // Background drops already commit to the root. They are a
                    // non-row acceptance, not a refused row placement.
                    let Some((_, _, top)) =
                        visible_row_at_y(&*model, &expanded.peek(), pitch.get(), pos.y)
                    else {
                        return Some(openapp_widget::DropPlacement::Accept);
                    };
                    Some(openapp_widget::DropPlacement::Into(row_band(
                        pitch.get(),
                        (top / pitch.get()) as usize,
                        width,
                    )))
                }),
            );
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// DragSource (Payload = N::NodeId) + DropTarget<N::NodeId> — P4.7 typed contract
// ─────────────────────────────────────────────────────────────────────────

/// The Tree's drag ghost — ONE fn the [`openapp_widget::DragSourceDecl`] impl and the mount's
/// drag-source door both pass, so they cannot disagree: a small row-shaped
/// tile centred on the cursor in the theme's `selection` (the focused
/// selected row's substrate) at 0.6.
fn tree_drag_ghost(theme: &openapp_style::Theme) -> DragGhost {
    DragGhost::Declared(
        DragPreview::new(
            Size {
                width: 120.0,
                height: 20.0,
            },
            theme.selection,
        )
        .with_opacity(0.6),
    )
}

// ─────────────────────────────────────────────────────────────────────────
// DropTarget<DragPayload> — §43 external file-drag onto a row
// ─────────────────────────────────────────────────────────────────────────
//
// COHERENCE NOTE: this impl is written on the CONCRETE §43 instantiation
// `Tree<TreeNodeModel<R>>`, not on the generic `Tree<N>` — a generic
// `impl<N> DropTarget<DragPayload> for Tree<N>` conflicts (E0119) with the
// `impl<N> DropTarget<N::NodeId> for Tree<N>` above, because coherence
// must assume the projection `N::NodeId` could unify with `DragPayload`.
// For `N = TreeNodeModel<R>` the projection normalizes to `TreeNodeId`
// (≠ `DragPayload`), so the pair coexists. Generic `TreeModel` trees
// still get the FULL live surface through the arena registration in
// [`Widget::mount`] (the registry is the production
// dispatch channel — both the runtime mouse arm and the orchestrator seam
// consume registry entries, not this trait); the trait impl here is the
// §43 documented contract for the `TreeNode` world plus the seam tests
// drive.

/// **Explicit `Drop`.**
///
/// A `Tree<N>` holds
/// `Signal<HashSet<N::NodeId>>` for expanded_ids + an
/// `active_drag` RefCell that could outlive its window's arena
/// removal. Without an explicit Drop, the implicit derived Drop walks
/// the fields in declaration order — fine for the current fields but
/// brittle against future changes (e.g. timer-bearing model nodes,
/// observable subscriptions that need explicit unbinding).
///
/// This explicit Drop clears the active drag bookkeeping (so a
/// re-mounted Tree with the same model does not see a leaked drag
/// source). The expanded
/// signal is not eagerly cleared (the Signal handle is shared
/// refcounted; clearing here could clobber state on a sibling
/// widget binding the same signal).
impl<N> Drop for Tree<N>
where
    N: TreeModel,
{
    fn drop(&mut self) {
        // Defensive clear of in-flight drag state.
        *self.active_drag.borrow_mut() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_worker::on_main;
    use openapp_model::TreeNavigation;

    // Minimal in-test model fixture for unit assertions.
    #[derive(Clone)]
    struct MockNode {
        label: String,
        expandable: bool,
    }
    impl std::fmt::Display for MockNode {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.label)
        }
    }

    struct MockModel {
        notifier: TreeNotifier,
        // id 0 → root with children [1, 2]; id 1 → leaf; id 2 →
        // has child [3]; id 3 → leaf.
        nodes: Vec<MockNode>,
    }
    impl MockModel {
        fn new() -> Self {
            Self {
                notifier: TreeNotifier::new(),
                nodes: vec![
                    MockNode {
                        label: "Root".into(),
                        expandable: true,
                    },
                    MockNode {
                        label: "Child A".into(),
                        expandable: false,
                    },
                    MockNode {
                        label: "Child B".into(),
                        expandable: true,
                    },
                    MockNode {
                        label: "Grandchild".into(),
                        expandable: false,
                    },
                ],
            }
        }
    }
    impl openapp_model::TreeNavigation for MockModel {
        type NodeId = u32;
        fn root_untracked(&self) -> u32 {
            0
        }
        fn child_slots_untracked(
            &self,
            id: Self::NodeId,
        ) -> openapp_model::TreeChildren<Self::NodeId> {
            openapp_model::TreeChildren::dense(match id {
                0 => vec![1, 2],
                2 => vec![3],
                _ => vec![],
            })
        }
    }

    impl openapp_model::ModelPublisher for MockModel {
        type Change = openapp_model::TreeChange;

        fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
            self.notifier.clone()
        }
    }

    impl TreeModel for MockModel {
        type Item = MockNode;

        fn parent_untracked(&self, id: u32) -> Option<u32> {
            match id {
                1 | 2 => Some(0),
                3 => Some(2),
                _ => None,
            }
        }
        fn item_untracked(&self, id: u32) -> Option<MockNode> {
            self.nodes.get(id as usize).cloned()
        }
        fn is_expandable_untracked(&self, id: u32) -> bool {
            self.nodes.get(id as usize).is_some_and(|n| n.expandable)
        }
    }

    #[test]
    fn visible_consumers_share_order_and_release_model_for_label_callbacks() {
        on_main(|| {
            let slot: Rc<RefCell<Option<Rc<RefCell<MockModel>>>>> = Rc::default();
            let read = slot.clone();
            let tree = Tree::new(MockModel::new(), move |node| {
                assert!(
                    read.borrow().as_ref().unwrap().try_borrow_mut().is_ok(),
                    "application label callbacks run without the model borrowed"
                );
                TreeCell::new(node.label.clone())
            });
            *slot.borrow_mut() = Some(tree.model.clone());
            tree.expand(0);
            assert_eq!(tree.visible_ids(), vec![0, 1, 2]);
            let builds = tree.rows_builds.get();
            tree.select(Some(3)); // selected, but hidden under collapsed node 2.
            assert_eq!(tree.selection_readout(), (1, None, 3));
            let mut walked = Vec::new();
            tree.walk_visible(|depth, id| walked.push((id, depth)));
            assert_eq!(walked, vec![(0, 0), (1, 1), (2, 1)]);
            let items = tree.accessibility_item_collection();
            assert_eq!(
                items.items.iter().map(|item| item.key).collect::<Vec<_>>(),
                [0u32, 1, 2]
                    .iter()
                    .map(openapp_widget::ax_key)
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                tree.rows_builds.get(),
                builds,
                "AX/keyboard/readout share the prepared order"
            );
            tree.expand(2);
            assert_eq!(tree.visible_ids(), vec![0, 1, 2, 3]);
            assert_eq!(tree.selection_readout(), (1, Some(3), 4));
            assert_eq!(tree.accessibility_item_collection().items.len(), 4);
            assert_eq!(tree.rows_builds.get(), builds + 1);
        });
    }

    #[test]
    fn collapsed_root_has_one_visible_row() {
        on_main(|| {
            let t = Tree::new(MockModel::new(), crate::tree::TreeCell::display);
            let mut rows = Vec::new();
            t.walk_visible(|d, id| rows.push((d, id)));
            assert_eq!(rows, vec![(0, 0)]);
        });
    }

    #[test]
    fn expanding_root_shows_children() {
        on_main(|| {
            let t = Tree::new(MockModel::new(), crate::tree::TreeCell::display);
            t.expand(0);
            let mut rows = Vec::new();
            t.walk_visible(|d, id| rows.push((d, id)));
            assert_eq!(rows, vec![(0, 0), (1, 1), (1, 2)]);
        });
    }

    #[test]
    fn expanding_grandchild_path_shows_full_subtree() {
        on_main(|| {
            let t = Tree::new(MockModel::new(), crate::tree::TreeCell::display);
            t.expand(0);
            t.expand(2);
            let mut rows = Vec::new();
            t.walk_visible(|d, id| rows.push((d, id)));
            assert_eq!(rows, vec![(0, 0), (1, 1), (1, 2), (2, 3)]);
        });
    }

    #[test]
    fn collapse_hides_descendants() {
        on_main(|| {
            let t = Tree::new(MockModel::new(), crate::tree::TreeCell::display);
            t.expand(0);
            t.expand(2);
            t.collapse(0);
            let mut rows = Vec::new();
            t.walk_visible(|d, id| rows.push((d, id)));
            assert_eq!(rows, vec![(0, 0)]);
        });
    }

    #[test]
    fn drop_position_within_row_three_zones() {
        // row_top = 0.0, pitch = 22.0; an expandable row has thirds at ~7.33
        // and ~14.67; a leaf (no "into", card w6-07a) has halves at 11.0.
        assert_eq!(drop_zone(22.0, 0.0, 2.0, true), DropPosition::Above);
        assert_eq!(drop_zone(22.0, 0.0, 10.0, true), DropPosition::Into);
        assert_eq!(drop_zone(22.0, 0.0, 18.0, true), DropPosition::Below);
        assert_eq!(drop_zone(22.0, 0.0, 10.0, false), DropPosition::Above);
        assert_eq!(drop_zone(22.0, 0.0, 12.0, false), DropPosition::Below);
    }

    #[test]
    fn is_ancestor_walks_subtree() {
        // Card w6-07a: the upward `parent` walk (no descent) replaced the DFS.
        let m = MockModel::new();
        // 0 → ancestor of 1, 2, 3.
        assert!(is_self_or_descendant(&m, 1, 0));
        assert!(is_self_or_descendant(&m, 2, 0));
        assert!(is_self_or_descendant(&m, 3, 0));
        // 2 → ancestor of 3, not 1.
        assert!(is_self_or_descendant(&m, 3, 2));
        assert!(!is_self_or_descendant(&m, 1, 2));
        // Self is ancestor of self (cycle-prevention edge case).
        assert!(is_self_or_descendant(&m, 1, 1));
    }

    // ─────────────────────────────────────────────────────────────────
    // §43 TreeNode adapter — TreeNodeModel / TreeNodeRow / from_root /
    // on_select / on_expand
    // ─────────────────────────────────────────────────────────────────

    /// Minimal tree-node fixture — the file-tree `FileNode` idiom (owned
    /// child forest, hash-of-domain-key identity).
    struct SpecNode {
        name: String,
        kids: Vec<SpecNode>,
    }
    impl SpecNode {
        fn new(name: &str, kids: Vec<SpecNode>) -> Self {
            Self {
                name: name.into(),
                kids,
            }
        }
    }
    impl TreeNode for SpecNode {
        fn label(&self) -> &str {
            &self.name
        }
        fn children(&self) -> &[Self] {
            &self.kids
        }
        fn id(&self) -> TreeNodeId {
            TreeNodeId::from_hash(&self.name)
        }
    }

    /// root ── a ── a1
    ///      └─ b
    fn spec_forest() -> SpecNode {
        SpecNode::new(
            "root",
            vec![
                SpecNode::new("a", vec![SpecNode::new("a1", vec![])]),
                SpecNode::new("b", vec![]),
            ],
        )
    }

    fn nid(name: &str) -> TreeNodeId {
        TreeNodeId::from_hash(&name.to_string())
    }

    #[test]
    fn tree_node_id_from_raw_zero_is_still_nonzero() {
        assert_eq!(TreeNodeId::from_raw(0), TreeNodeId::from_raw(0));
        assert!(TreeNodeId::from_raw(0).get() != 0);
        assert_eq!(TreeNodeId::from_raw(7).get(), 7);
        // from_hash is deterministic for equal keys, distinct for
        // distinct keys (on this fixture).
        assert_eq!(nid("a"), nid("a"));
        assert_ne!(nid("a"), nid("b"));
    }

    #[test]
    fn tree_node_model_adapts_forest_onto_basic_tree_model() {
        let m = TreeNodeModel::new(spec_forest());
        assert_eq!(m.root(), nid("root"));
        assert_eq!(m.children(nid("root")), vec![nid("a"), nid("b")]);
        assert_eq!(m.children(nid("a")), vec![nid("a1")]);
        assert_eq!(m.children(nid("a1")), Vec::<TreeNodeId>::new());
        // Unknown id → empty children, not a panic.
        assert_eq!(m.children(nid("nope")), Vec::<TreeNodeId>::new());
        // Row item resolves through the path walk (label via Display +
        // default is_expandable = has-children + deref to the domain node);
        // the parent back-index answers upward (card w6-07a).
        let row = m.item(nid("a")).expect("a is in the forest");
        assert_eq!(row.to_string(), "a");
        assert!(m.is_expandable(nid("a")));
        assert!(!m.is_expandable(nid("b")));
        assert_eq!(m.parent(nid("a1")), Some(nid("a")));
        assert_eq!(m.parent(nid("root")), None);
        assert!(m.item(nid("nope")).is_none());
        assert_eq!(row.node().name, "a");
        assert_eq!(row.kids.len(), 1); // Deref → &SpecNode
    }

    #[test]
    fn from_root_tree_walks_and_keys_on_tree_node_id() {
        on_main(|| {
            let t = Tree::from_root(spec_forest());
            // §43: expanded/selected are keyed on TreeNodeId.
            let expanded: Signal<HashSet<TreeNodeId>> = Signal::new(HashSet::new());
            let selected: Signal<openapp_model::Selection<TreeNodeId>> =
                Signal::new(openapp_model::Selection::default());
            let t = t.expanded(expanded.clone()).selection(selected.clone());
            // Collapsed → root only.
            let mut rows = Vec::new();
            t.walk_visible(|d, id| rows.push((d, id)));
            assert_eq!(rows, vec![(0, nid("root"))]);
            // Expand root + a → full left spine visible.
            t.expand(nid("root"));
            t.expand(nid("a"));
            let mut rows = Vec::new();
            t.walk_visible(|d, id| rows.push((d, id)));
            assert_eq!(
                rows,
                vec![
                    (0, nid("root")),
                    (1, nid("a")),
                    (2, nid("a1")),
                    (1, nid("b")),
                ]
            );
            assert!(expanded.get().contains(&nid("a")));
            // Selection writes through the TreeNodeId-keyed signal.
            t.select(Some(nid("b")));
            assert_eq!(selected.get().first().copied(), Some(nid("b")));
        });
    }

    #[test]
    fn expanded_signal_transitions_once_per_collapsed_to_expanded_transition() {
        on_main(|| {
            // Owner ruling #1: expansion is STATE on `expanded_signal()`. A
            // lazy-load consumer observes the collapsed→expanded transition of
            // a node as the Signal's set gaining its id — count exactly those
            // transitions with an effect (registration run skipped).
            let log: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&log);
            let t = Tree::from_root(spec_forest());
            let expanded = t.expanded_signal().clone();
            let was_in = Cell::new(expanded.peek().contains(&nid("root")));
            let _watch = openapp_signals::guarded_effect(move || {
                let now_in = expanded.get().contains(&nid("root"));
                if now_in && !was_in.get() {
                    sink.borrow_mut().push("root".to_string());
                }
                was_in.set(now_in);
            });
            let flush = openapp_signals::SignalRuntime::flush;
            t.expand(nid("root"));
            flush();
            assert_eq!(*log.borrow(), vec!["root".to_string()]);
            // Re-expanding an already-expanded node does NOT write / transition.
            t.expand(nid("root"));
            flush();
            assert_eq!(log.borrow().len(), 1);
            // Collapse is not an expansion transition...
            t.toggle(nid("root"));
            flush();
            assert_eq!(log.borrow().len(), 1);
            // ...but the toggle back to expanded is.
            t.toggle(nid("root"));
            flush();
            assert_eq!(*log.borrow(), vec!["root".to_string(), "root".to_string()]);
        });
    }

    #[test]
    fn selection_signal_records_the_selected_node_and_the_clear() {
        on_main(|| {
            // Owner ruling #1: selection is STATE on `selection_signal()` — an
            // effect observes every write, the row selection AND the clear
            // (the state a consumer resolves through its model).
            let log: Rc<RefCell<Vec<Option<TreeNodeId>>>> = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&log);
            let t = Tree::from_root(spec_forest());
            let selected = t.selection_signal().clone();
            let first = Cell::new(true);
            let _watch = openapp_signals::guarded_effect(move || {
                let v = selected.get().first().copied();
                if first.replace(false) {
                    return;
                }
                sink.borrow_mut().push(v);
            });
            t.expand(nid("root"));
            t.select(Some(nid("b")));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec![Some(nid("b"))]);
            // Clearing selection is a state change too.
            t.select(None);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec![Some(nid("b")), None]);
        });
    }

    #[test]
    fn expanded_signal_observer_may_reenter_the_tree() {
        on_main(|| {
            // The §43 lazy-load pattern chains expands from inside the
            // observer; owner ruling #1 makes the observer an effect on
            // `expanded_signal()` (it runs at the flush, never inside the
            // tree's own write), which re-enters the tree freely.
            let chained: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let tree: Rc<RefCell<Option<Tree<TreeNodeModel<SpecNode>>>>> =
                Rc::new(RefCell::new(None));
            let tree_handle = Rc::clone(&tree);
            let chained_flag = Rc::clone(&chained);
            let t = Tree::from_root(spec_forest());
            let expanded = t.expanded_signal().clone();
            let _watch = openapp_signals::guarded_effect(move || {
                if expanded.get().contains(&nid("root")) {
                    if let Some(t) = tree_handle.borrow().as_ref() {
                        t.expand(nid("a")); // re-enter: expand a child
                        chained_flag.set(true);
                    }
                }
            });
            *tree.borrow_mut() = Some(t);
            tree.borrow().as_ref().unwrap().expand(nid("root"));
            openapp_signals::SignalRuntime::flush();
            assert!(chained.get());
            let mut rows = Vec::new();
            tree.borrow()
                .as_ref()
                .unwrap()
                .walk_visible(|_d, id| rows.push(id));
            assert_eq!(rows, vec![nid("root"), nid("a"), nid("a1"), nid("b")]);
            // Drop the Tree before the harness tears down.
            tree.borrow_mut().take();
        });
    }

    #[test]
    fn expansion_and_selection_survive_forest_rebuild_with_stable_ids() {
        on_main(|| {
            // The §43 lazy-load promise (WIDGETS.md §43 State Model): the
            // app rebuilds the tree with a GROWN forest from inside
            // on_expand, and expansion/selection state survives because
            // the signals are keyed on the stable TreeNodeIds — not on
            // the rebuilt model instance.
            let expanded: Signal<HashSet<TreeNodeId>> = Signal::new(HashSet::new());
            let selected: Signal<openapp_model::Selection<TreeNodeId>> =
                Signal::new(openapp_model::Selection::default());

            // Generation 1: a1 is a LEAF (children not yet loaded).
            let t1 = Tree::from_root(spec_forest())
                .expanded(expanded.clone())
                .selection(selected.clone());
            t1.expand(nid("root"));
            t1.expand(nid("a"));
            // The app "pre-expands" a1 (the on_expand arm of the pattern);
            // expand() is signal-level, so a leaf can be marked expanded.
            t1.expand(nid("a1"));
            t1.select(Some(nid("b")));
            drop(t1);

            // Generation 2: the same forest, but a1's children have now
            // "loaded" (a1 gains child a1x). Same signals, new model.
            let grown = SpecNode::new(
                "root",
                vec![
                    SpecNode::new(
                        "a",
                        vec![SpecNode::new("a1", vec![SpecNode::new("a1x", vec![])])],
                    ),
                    SpecNode::new("b", vec![]),
                ],
            );
            let t2 = Tree::from_root(grown)
                .expanded(expanded.clone())
                .selection(selected.clone());
            // No re-expansion needed: the walk shows the freshly-loaded
            // a1x immediately, because root/a/a1 are still in the
            // TreeNodeId-keyed expanded set.
            let mut rows = Vec::new();
            t2.walk_visible(|d, id| rows.push((d, id)));
            assert_eq!(
                rows,
                vec![
                    (0, nid("root")),
                    (1, nid("a")),
                    (2, nid("a1")),
                    (3, nid("a1x")),
                    (1, nid("b")),
                ]
            );
            // Selection survived the rebuild too.
            assert_eq!(t2.selection_signal().get().first().copied(), Some(nid("b")));
        });
    }

    #[test]
    #[should_panic(expected = "duplicate TreeNodeId")]
    fn duplicate_tree_node_ids_trip_the_debug_assert() {
        // §43 contract: TreeNode::id() must be unique per forest. Two
        // nodes hashing the same key (here: the same name) collide; the
        // construction walk debug_asserts (test profile has
        // debug_assertions on).
        let _ = TreeNodeModel::new(SpecNode::new("dup", vec![SpecNode::new("dup", vec![])]));
    }

    #[test]
    fn input_paths_write_the_s43_state_signals() {
        on_main(|| {
            // The production chokepoints: a disclosure-triangle
            // MouseDown routes through Widget::handle → toggle →
            // on_expand; ArrowDown routes through handle → select →
            // on_select. Established dispatch idiom
            // (behav_p63_time_picker_hour_increment.rs:107) — a real
            // EventCtx inside a live SignalScope; the Tree sits at
            // window origin so window-local == widget-local (no paint
            // warmup needed).
            let scope = openapp_signals::SignalScope::new();
            scope.run(|| {
                // Owner ruling #1: the chokepoints write the two STATE
                // Signals; observe them with effects (registration run
                // skipped) exactly where the old callbacks logged.
                let expand_log: Rc<RefCell<Vec<TreeNodeId>>> = Rc::new(RefCell::new(Vec::new()));
                let select_log: Rc<RefCell<Vec<Option<TreeNodeId>>>> =
                    Rc::new(RefCell::new(Vec::new()));
                // The mounted item-host fixture below owns its sole binding
                // and preparation before input.
                let t = Tree::from_root(spec_forest());
                let _watch_expand = {
                    let e = Rc::clone(&expand_log);
                    let expanded = t.expanded_signal().clone();
                    let seen: RefCell<HashSet<TreeNodeId>> = RefCell::new(expanded.peek());
                    openapp_signals::guarded_effect(move || {
                        let now = expanded.get();
                        for id in now.difference(&seen.borrow()) {
                            e.borrow_mut().push(*id);
                        }
                        *seen.borrow_mut() = now;
                    })
                };
                let _watch_select = {
                    let s = Rc::clone(&select_log);
                    let selected = t.selection_signal().clone();
                    let first = Cell::new(true);
                    openapp_signals::guarded_effect(move || {
                        let v = selected.get().first().copied();
                        if first.replace(false) {
                            return;
                        }
                        s.borrow_mut().push(v);
                    })
                };

                // Card `w6-05a` re-point (SUBJECT): the tree is the window's
                // root in the production runtime and the inputs are the
                // headless harness's; a press's row is the runtime's item
                // host's.
                let expanded = t.expanded_signal().clone();
                let selected = t.selection_signal().clone();
                let app =
                    openapp_widget::WidgetApp::new_once(move || openapp_widget::WidgetApp::root(t));
                let mut h = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = Size {
                        width: 240.0,
                        height: 200.0,
                    };
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };

                // MouseDown on row 0's disclosure triangle (depth 0 →
                // x ∈ [0, the disclosure cell), row 0 → y ∈ [0, row_height)).
                let r = h.mouse_down(openapp_geo::Point::new(5.0, 5.0));
                let _ = h.mouse_up(openapp_geo::Point::new(5.0, 5.0));
                assert_eq!(r, EventResult::Handled);
                openapp_signals::SignalRuntime::flush();
                assert_eq!(*expand_log.borrow(), vec![nid("root")]);
                assert!(expanded.get().contains(&nid("root")));

                // ArrowDown from no-selection selects the first visible
                // row (the root) and fires on_select through the same
                // chokepoint the imperative path uses (the press focused it).
                let r = h.press_key(Key::ArrowDown);
                assert_eq!(r, EventResult::Handled);
                openapp_signals::SignalRuntime::flush();
                assert_eq!(*select_log.borrow(), vec![Some(nid("root"))]);
                assert_eq!(selected.get().first().copied(), Some(nid("root")));
            });
        });
    }

    // ─────────────────────────────────────────────────────────────────
    // §43 on_drop — external DragPayload drops
    // ─────────────────────────────────────────────────────────────────

    fn paths_payload(name: &str) -> DragPayload {
        DragPayload::new(vec![std::path::PathBuf::from(name)])
    }

    #[test]
    fn dropped_dispatches_to_the_row_under_the_release_point() {
        on_main(|| {
            let log: Rc<RefCell<Vec<(TreeNodeId, Vec<std::path::PathBuf>)>>> =
                Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&log);
            let t = Tree::from_root(spec_forest());
            let _sub = t.dropped().subscribe(move |d: &TreeDrop<TreeNodeId>| {
                sink.borrow_mut().push((d.target, d.payload.paths.clone()));
            });
            t.expand(nid("root"));
            t.expand(nid("a"));
            // Visible rows: root(0), a(1), a1(2), b(3) at row_height 22.
            // Release at y inside row index 2 → a1.
            t.dispatch_payload_drop(
                SpacePoint::new(30.0, 2.0 * seed_row_pitch() + 5.0),
                &paths_payload("dragged.txt"),
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                *log.borrow(),
                vec![(nid("a1"), vec![std::path::PathBuf::from("dragged.txt")])]
            );
        });
    }

    #[test]
    fn dropped_background_release_resolves_to_the_root() {
        on_main(|| {
            let log: Rc<RefCell<Vec<TreeNodeId>>> = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&log);
            let t = Tree::from_root(spec_forest());
            let _sub = t
                .dropped()
                .subscribe(move |d: &TreeDrop<TreeNodeId>| sink.borrow_mut().push(d.target));
            t.expand(nid("root"));
            // Release far below the last visible row — the Finder/VS-Code
            // "drop into the open folder" semantics: target = root.
            t.dispatch_payload_drop(
                SpacePoint::new(10.0, 40.0 * seed_row_pitch()),
                &paths_payload("f.txt"),
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec![nid("root")]);
        });
    }

    #[test]
    fn dropped_unarmed_is_a_noop_and_refuses_drags() {
        on_main(|| {
            let t = Tree::from_root(spec_forest());
            // No handler installed: dispatch is a total no-op (no panic)...
            t.dispatch_payload_drop(SpacePoint::new(5.0, 5.0), &paths_payload("f.txt"));
            // Both declarations receive the same real mount and layout.
            let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
            let (id, _) = runtime.insert_dyn_scoped(Box::new(t));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            assert!(!runtime.arena().can_accept_drop_target(
                id,
                &paths_payload("f.txt"),
                SpacePoint::new(5.0, 5.0),
            ));
            let with_handler = runtime.scope_run(|| Tree::from_root(spec_forest()));
            // Minting the event (a listener exists) arms the accept verdict.
            let _ev = with_handler.dropped();
            let (id, _) = runtime.insert_dyn_scoped(Box::new(with_handler));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            assert!(runtime.arena().can_accept_drop_target(
                id,
                &paths_payload("f.txt"),
                SpacePoint::new(5.0, 5.0),
            ));
        });
    }

    #[test]
    fn drop_target_drag_payload_routes_through_the_runtime() {
        on_main(|| {
            let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
            let log: Rc<RefCell<Vec<TreeNodeId>>> = Rc::new(RefCell::new(Vec::new()));
            let sink = log.clone();
            let (tree, _sub) = runtime.scope_run(|| {
                let tree = Tree::from_root(spec_forest());
                let sub = tree
                    .dropped()
                    .subscribe(move |d: &TreeDrop<TreeNodeId>| sink.borrow_mut().push(d.target));
                tree.expand(nid("root"));
                (tree, sub)
            });
            let (id, _) = runtime.insert_dyn_scoped(Box::new(tree));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            let pos = openapp_geo::Point::new(12.0, seed_row_pitch() + 3.0);
            runtime.dispatch_drag_event(openapp_widget::DragEvent::Start {
                source_id: id,
                payload: paths_payload("x.txt"),
                cursor: pos,
            });
            runtime.dispatch_drag_event(openapp_widget::DragEvent::<DragPayload>::Drop {
                cursor: pos,
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec![nid("a")]);
        });
    }

    #[test]
    fn dropped_reaches_basic_tree_model_trees_through_the_generic_dispatch() {
        on_main(|| {
            // The builder + dispatch core are generic over N — a plain
            // TreeModel tree gets the same live surface through the
            // arena registration (the registry is the production channel;
            // only the trait impl is confined to the TreeNode
            // instantiation by coherence).
            let log: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&log);
            let t = Tree::new(MockModel::new(), crate::tree::TreeCell::display);
            let _sub = t
                .dropped()
                .subscribe(move |d: &TreeDrop<u32>| sink.borrow_mut().push(d.target as usize));
            t.expand(0);
            // Row index 1 = Child A.
            t.dispatch_payload_drop(
                SpacePoint::new(3.0, seed_row_pitch() + 1.0),
                &paths_payload("y.txt"),
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(*log.borrow(), vec![1usize]);
        });
    }

    #[test]
    fn selection_and_expanded_signals_work_on_basic_tree_model_trees_too() {
        on_main(|| {
            // The accessors are generic over N: TreeModel — the Signals
            // carry `N::NodeId` (here `usize`); the consumer resolves the
            // node's label through its own model.
            let t = Tree::new(MockModel::new(), crate::tree::TreeCell::display);
            t.expand(0);
            t.select(Some(2));
            openapp_signals::SignalRuntime::flush();
            assert!(t.expanded_signal().peek().contains(&0));
            assert_eq!(t.selection_signal().peek().first().copied(), Some(2));
            let model = MockModel::new();
            assert_eq!(model.item(0).map(|n| n.label), Some("Root".to_string()));
            assert_eq!(model.item(2).map(|n| n.label), Some("Child B".to_string()));
        });
    }
}
