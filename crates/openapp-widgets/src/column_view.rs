//! `ColumnView<M>` — a Miller-column (Finder-style) hierarchy navigator over a
//! shipped [`openapp_model::TreeModel`].
//!
//! It is the multi-column variant of the hierarchy view, the structural
//! mirror of
//! the shipped [`crate::tree::Tree`] widget's data cell vocabulary. Each
//! column is a keyed mounted viewport; its paint reads the shared selection
//! and model. The keyed ItemRows commit is the existing lifecycle door.
//!
//! # The miller-column invariant
//!
//! Selecting a node in column `i` populates column `i+1` with that node's
//! children. The whole arrangement follows from ONE selected node — the
//! collection family's `Signal<Selection<NodeId>>` — and
//! the PATH is derived from it through the model's parents:
//!
//! - Column 0 always shows `model.root()`'s children.
//! - `path[i]` is the node selected in column `i` (the selected node's
//!   ancestor at depth `i`); column `i+1` shows that node's children.
//! - The number of columns is `path.len() + 1`.
//! - Selecting a node in column `i` makes it THE selection, so the derived
//!   path truncates to length `i` and ends in it — descending into a
//!   shallower column resets the deeper ones.
//!
//! # Mounted columns
//!
//! Every column is one keyed child on the ScrollViewport / ItemHost
//! doors. Its TreeCell rows share one paint and AX path; the runtime owns
//! wheel, pointer state, leave and scroll-under-still-pointer. The parent
//! keeps one selection cursor and the horizontal viewport.
//!
//! # Driving the selection
//!
//! A witness or an app selects a node by writing the bound selection signal;
//! the columns open to it.
//!
//! # Input + a11y layer
//!
//! Column presses consume the runtime's keyed ItemPointer; selecting a row
//! repopulates deeper columns. Each column publishes a Tree item collection,
//! with stable keys and position/size within that column.

#![forbid(unsafe_code)]

use crate::row_cursor::RowSource;
use openapp_geo::space::{Committed, Content, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Alignment, Size, WidgetId};
use openapp_style::{AccessibilityPreferences, StyleProps, StyleSlots, StyleTarget, Styleable};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};
type Point = SpacePoint<Committed>;
type Rect = SpaceRect<Committed>;
use openapp_model::TreeModel;
use openapp_paint::{Paint, ParagraphPlacement as _, TextBox};
use openapp_platform::{EventResult, MouseButton, UiEvent};
use openapp_signals::ReadSignal;
use openapp_signals::Signal;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget};

/// Fixed per-column width in logical pixels. Columns tile left-to-right; column
/// `i` occupies the x-band `[i * COLUMN_WIDTH, (i + 1) * COLUMN_WIDTH)`. Matches
/// the macOS Finder column-view baseline; [`ColumnView::column_width`]
/// overrides it per instance.
pub const COLUMN_WIDTH: f32 = 200.0;

/// The pre-preparation row pitch: the stock Small row at the
/// regular density, until `prepare_geometry` resolves the cascade's.
fn seed_row_pitch() -> f32 {
    openapp_style::defaults::row_pitch(
        openapp_style::TypeScale::baseline().small,
        &openapp_style::Density::regular(),
    )
}

/// The trailing disclosure glyph drawn on every row (the one cell path of
/// [`column_view`]) whose node has children (`child_count > 0`) — the
/// Miller-column "this row descends" affordance (the Finder-column chevron) —
/// a template icon from the bundled set. The default
/// plain-label path draws no chevron.
pub const COLUMN_DISCLOSURE_GLYPH: openapp_icons::OpenIcon = openapp_icons::OpenIcon::ChevronRight;

/// Width reserved at the trailing edge of a column for the
/// [`COLUMN_DISCLOSURE_GLYPH`] on the template path. The chevron paints at
/// `column_x + COLUMN_WIDTH - COLUMN_DISCLOSURE_WIDTH`, right-aligned within the
/// column band (mirrors the `Tree` disclosure-width reservation).
pub const COLUMN_DISCLOSURE_WIDTH: f32 = 14.0;

use crate::tree::TreeCell;

/// A per-row cell renderer: `item → TreeCell` (icon + label).
type CellTemplate<T> = Rc<dyn Fn(&T) -> TreeCell>;

/// The per-row enabled predicate installed by [`ColumnView::row_enabled`],
/// over the row's item.
type RowEnabled<Item> = std::rc::Rc<dyn Fn(&Item) -> bool>;
/// A row reveal queued until its keyed column mounts.
type PendingColumnReveal<K> = Rc<Cell<Option<(K, usize)>>>;

/// Miller-column (Finder-style) hierarchy navigator over a shipped
/// [`openapp_model::TreeModel`].
///
/// Generic over `M: TreeModel`, monomorphized per concrete model. The view
/// owns the model and shares immutable navigation with its mounted columns
/// through `Rc<M>`; it never needs a mutable model borrow. `M::NodeId` is
/// `Copy + Eq + Hash + 'static`, so the selection path is cheap to clone.
pub struct ColumnView<M: TreeModel> {
    sizing: openapp_widget::LayoutStyle,
    row_enabled: Option<RowEnabled<M::Item>>,
    /// The hierarchy model, navigated `&self`-only.
    model: Rc<M>,
    /// The selected node: the collection family's one
    /// `Selection<K>`. The miller path is DERIVED from it ([`Self::path`]).
    selection: openapp_signals::SignalBinding<openapp_model::Selection<M::NodeId>>,
    /// The last LIVE path (remembered at each selection and preparation): a
    /// vanished node has no parents left to walk, so this is where its
    /// nearest live ancestor is found.
    last_path: Rc<RefCell<Vec<M::NodeId>>>,
    cursor: crate::row_cursor::RowCursor<'static, M::NodeId>,
    /// The view is a DECLARED horizontal scroll viewport: the
    /// runtime owns the wheel, the extents, the clamp and the bar along x, and
    scroll: crate::scroll::ScrollController,
    /// This view as mounted: the column reveal goes through the
    /// engine (`MountedNode::reveal_content`). `None` detached.
    mounted: std::cell::Cell<Option<openapp_widget::MountedNode>>,
    /// Keyed COLUMN children, each with its own runtime viewport.
    columns: openapp_widget::ItemRows<M::NodeId>,
    /// Weak observations only; ItemRows remains the one lifetime owner.
    viewports: Rc<RefCell<HashMap<M::NodeId, Weak<ColumnViewport>>>>,
    pending_reveal: PendingColumnReveal<M::NodeId>,
    states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    /// styleable-adoption family 4 — the view's ONE style storage, resolved
    /// over [`openapp_style::defaults::collection_slots`] (for the view's own
    /// focus bit) per surface through [`openapp_widget::ItemSurfaces`]: the
    /// view's box, the row under the pointer, each column's selected row. The
    /// `selected` slot is the one spelling of the selected-row look.
    slots: StyleSlots<StyleProps>,
    /// The storage `.disabled(..)` writes, handed to the
    /// runtime's DISABLED producer.
    is_disabled: openapp_widget::MaybeSignal<bool>,
    /// The per-row cell (the constructor's argument): each
    /// materialized row renders the returned [`TreeCell`] (leading icon +
    /// label) plus a model-driven disclosure chevron for expandable rows.
    cell_template: CellTemplate<M::Item>,
    /// The shared accessibility declaration (the `Accessible`
    /// builder writes it).
    ax: openapp_widget::AxDecl,
    /// Per-instance column-band width (overrides the [`COLUMN_WIDTH`]
    /// default). One width for EVERY column (the macOS Finder
    /// uniform-band baseline); paint, hit-test, and the selection band all read
    /// this ONE field, so the three stay in lockstep. Set via
    /// [`ColumnView::column_width`]; defaults to [`COLUMN_WIDTH`].
    column_width: f32,
    prepared_row_height: std::cell::Cell<f32>,
    /// Read-only framework layout bounds shared by interaction and rendering.
    layout_bounds: openapp_widget::GeometryBounds,
}

/// Free-fn constructor (mirrors `pub fn tree(model, cell)`).
///
/// Builds a `ColumnView` over `model` with an empty selection path (column 0
/// only, showing the root's children). The cells are its argument;
/// [`TreeCell::display`] is the stock cell for `Display` items:
/// `column_view(model, TreeCell::display)`.
pub fn column_view<M: TreeModel>(
    model: M,
    cell: impl Fn(&M::Item) -> TreeCell + 'static,
) -> ColumnView<M>
where
    M::NodeId: Send,
{
    let selection = Signal::new(openapp_model::Selection::default());
    let cursor = crate::row_keys::selection_cursor(&selection);
    ColumnView {
        sizing: openapp_widget::LayoutStyle::default(),
        row_enabled: None,
        model: Rc::new(model),
        selection: selection.into(),
        last_path: Rc::new(RefCell::new(Vec::new())),
        cursor,
        scroll: crate::scroll::ScrollController::new(),
        mounted: std::cell::Cell::new(None),
        columns: openapp_widget::ItemRows::new(),
        viewports: Rc::new(RefCell::new(HashMap::new())),
        pending_reveal: Rc::new(Cell::new(None)),
        states: openapp_widget::MountBound::new(),
        slots: StyleSlots::default(),
        is_disabled: openapp_widget::MaybeSignal::value(false),
        cell_template: Rc::new(cell),
        ax: openapp_widget::AxDecl::default(),
        column_width: COLUMN_WIDTH,
        prepared_row_height: std::cell::Cell::new(seed_row_pitch()),
        layout_bounds: openapp_widget::GeometryBounds::default(),
    }
}

impl<M: TreeModel> ColumnView<M> {
    /// Set a live row eligibility predicate over the row's ITEM (the one row
    /// argument of the four row collections). Navigation
    /// and activation consult current row data, never a child's paint state.
    /// With a predicate set, a row whose item is not loaded is not enabled.
    pub fn row_enabled(mut self, predicate: impl Fn(&M::Item) -> bool + 'static) -> Self {
        self.row_enabled = Some(std::rc::Rc::new(predicate));
        self
    }

    /// The horizontal viewport's [`crate::scroll::ScrollController`]: the
    /// columns' offset, which the runtime owns — read it, or
    /// scroll it (`scroll_to`, `ensure_visible`).
    pub fn controller(&self) -> &crate::scroll::ScrollController {
        &self.scroll
    }

    fn row_metrics(&self, theme: &openapp_style::ComputedStyle) -> (f32, f32) {
        // Card `w3-24` — the row's type (the Small step, or the declared size
        // through the runtime's door onto the declared properties — the Badge
        // precedent, never a slot field) and its pitch under the density.
        let row = crate::typography::row(
            theme,
            theme.type_scale.small,
            crate::typography::RowType::Declared(
                self.style_properties()
                    .and_then(|declared| declared.font_size.as_ref())
                    .map(|value| value.get()),
            ),
        );
        (row.font, row.pitch)
    }

    fn content_size(&self, pitch: f32) -> Size {
        let path = self.path(true);
        let mut tallest = self.model.child_count(self.model.root());
        for &parent in path.iter() {
            tallest = tallest.max(self.model.child_count(parent));
        }
        Size {
            width: (path.len() + 1) as f32 * self.column_width,
            height: openapp_layout::rows::FixedRows::new(pitch).extent(tallest),
        }
    }

    /// Select the `row`-th child shown in `column` (the root's children for
    /// column 0, else the children of the path's node `column - 1`): the node
    /// becomes THE selection and the derived path grows or truncates to it.
    /// Select the `row`-th child shown in `column` and reveal it (the
    /// keyboard, the AX action and the programmatic paths).
    fn select_row(&self, column: usize, row: usize, modifiers: openapp_platform::Modifiers) {
        if self.pick_row(column, row, modifiers) {
            self.reveal_row(column, row);
        }
    }

    /// The selection edit of [`Self::select_row`] without the reveal — a press
    /// takes it (the row under the pointer is visible, and scrolling
    /// it moves it from under the pointer). Returns whether a row was picked.
    fn pick_row(&self, column: usize, row: usize, modifiers: openapp_platform::Modifiers) -> bool {
        // Resolve the parent whose children column `column` is showing.
        let parent = if column == 0 {
            self.model.root()
        } else {
            let path = self.path(false);
            match path.get(column - 1) {
                Some(p) => *p,
                None => return false, // no node terminates that column → nothing to select
            }
        };
        if let Some(child) = self.model.child(parent, row) {
            if !self.row_is_enabled(child) {
                return false;
            }
            select_column_key(
                &*self.model,
                &self.selection,
                &self.last_path,
                parent,
                child,
                modifiers,
                self.row_enabled.as_ref(),
            );
            return true;
        }
        false
    }

    /// Share the selection with a caller-owned `Signal`:
    /// the collection family's one `Selection<NodeId>` — the selected NODE.
    /// The miller columns are DERIVED from it through the model's parents
    /// (column `i` shows the children of the path's node `i - 1`), so it can be
    /// **observed** (a sibling detail pane subscribes), **driven** (set a node
    /// from outside and the columns open to it on the next paint), AND
    /// **seeded** (set before build; the first frame paints its columns).
    ///
    /// SHARES the signal, like `ListView::selection`. By default the
    /// `ColumnView` owns a private, empty selection (column 0 only).
    ///
    /// The bound `Selection` carries its own [`openapp_model::SelectionMode`]
    /// (`Selection::new(mode)`); building the view never changes a bound
    /// selection or its mode. The columns follow the selection's ANCHOR (the
    /// last row pressed).
    pub fn selection(
        mut self,
        signal: impl Into<openapp_signals::SignalBinding<openapp_model::Selection<M::NodeId>>>,
    ) -> Self {
        let signal = signal.into();

        self.cursor = crate::row_keys::selection_cursor(&signal);
        self.selection = signal;
        self
    }

    /// Override the uniform column-band width (the [`COLUMN_WIDTH`] default). One
    /// width applies to EVERY column; paint, hit-test, and the selection band
    /// read the same field, so they cannot drift.
    ///
    /// # Hardening
    ///
    /// A non-finite or non-positive `width` is REJECTED (the builder keeps its
    /// current width) — a zero/negative/NaN band would break the hit-test's
    /// floor-division into a panic or a degenerate everything-is-column-0
    /// surface. Widths narrower than the disclosure affordance are clamped up
    /// to [`COLUMN_DISCLOSURE_WIDTH`] so the chevron never paints outside its
    /// own band.
    pub fn column_width(mut self, width: f32) -> Self {
        if width.is_finite() && width > 0.0 {
            self.column_width = width.max(COLUMN_DISCLOSURE_WIDTH);
        }
        self
    }

    /// Disable the view: it takes no pointer or keyboard input
    /// and the runtime dims it in one layer. A single ROW is disabled through
    /// [`Self::row_enabled`]. Accepts a static value or a signal.
    pub fn disabled(mut self, disabled: impl Into<openapp_widget::MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Read the selection signal (a sibling detail pane subscribes to it): the
    /// selected node. When a caller injected a shared signal through
    /// [`ColumnView::selection`], this is THAT signal.
    pub fn selection_signal(&self) -> ReadSignal<openapp_model::Selection<M::NodeId>> {
        self.selection.read_only()
    }

    /// Test support: select the `row`-th child shown in `column`, exactly as
    /// a click on that row does. Not app API — an app selects a NODE through
    /// its selection signal.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn select_row_for_test(&self, column: usize, row: usize) {
        self.select_row(column, row, openapp_platform::Modifiers::NONE);
    }

    /// Test support: offsets read from the actual mounted column viewports.
    /// No private scroll state; an unmounted column has no offset.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn column_scroll_for_test(&self) -> Vec<f32> {
        let path = self.path(false);
        (0..=path.len())
            .map(|column| {
                self.parent_for_column(column, &path)
                    .and_then(|parent| self.viewports.borrow().get(&parent).and_then(Weak::upgrade))
                    .map_or(0.0, |viewport| viewport.scroll.offset_signal().peek().y)
            })
            .collect()
    }

    /// Test support: the row pitch the last paint laid rows out at — the row
    /// type × the density (`typography::row`), which holds the
    /// 1.2 em line box.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn row_pitch_for_test(&self) -> f32 {
        self.prepared_row_height.get()
    }

    /// Test support: the miller path the columns currently show (derived from
    /// the selection, never stored).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn path_for_test(&self) -> Vec<M::NodeId> {
        self.path(false)
    }

    /// The miller path DERIVED from the selection: the
    /// selected node's ancestors below the root, root-most first, then the
    /// node. Empty when nothing is selected — or when the node is no longer
    /// in the model (its parent chain does not reach the root). `tracked`
    /// subscribes the caller.
    fn path(&self, tracked: bool) -> Vec<M::NodeId> {
        let selection = if tracked {
            self.selection.get()
        } else {
            self.selection.peek()
        };
        // The columns follow the ANCHOR — the row last pressed (card w6-07b: a
        // multiple selection shows the columns of the row the user acted on).
        let Some(&node) = selection.anchor().or_else(|| selection.first()) else {
            return Vec::new();
        };
        self.path_to(node).unwrap_or_default()
    }

    /// `node`'s path below the root, or `None` when the node is not in the
    /// model: a parent chain that stops before the root, or a node its parent
    /// does not list among its children.
    fn path_to(&self, node: M::NodeId) -> Option<Vec<M::NodeId>> {
        column_path(&*self.model, node)
    }

    fn row_is_enabled(&self, id: M::NodeId) -> bool {
        match &self.row_enabled {
            None => true,
            Some(enabled) => self
                .model
                .item_untracked(id)
                .is_some_and(|item| enabled(&item)),
        }
    }

    fn parent_for_column(&self, column: usize, path: &[M::NodeId]) -> Option<M::NodeId> {
        if column == 0 {
            Some(self.model.root())
        } else {
            path.get(column - 1).copied()
        }
    }

    fn reconcile_path(&self) {
        // Card `w5-24`, R1 for a hierarchy: a selected node the model no
        // longer has is replaced by its nearest LIVE ANCESTOR — the column
        // view's browse state survives a delete (Finder's column view) — and
        // never by a sibling. With no live ancestor the selection empties.
        if let Some(&node) = self.selection.get().first() {
            if self.path_to(node).is_none() {
                let ancestor = self
                    .last_path
                    .borrow()
                    .iter()
                    .rev()
                    .copied()
                    .filter(|id| *id != node)
                    .find(|id| self.path_to(*id).is_some());
                self.selection.update_if_changed(|s| match ancestor {
                    Some(ancestor) => s.select_only(ancestor),
                    None => s.clear(),
                });
                if ancestor.is_none() {
                    self.last_path.borrow_mut().clear();
                    return;
                }
            }
        }
        let old = self.path(true);
        let mut next = Vec::new();
        let mut parent = self.model.root();
        for id in old.iter().copied() {
            let rows = ColumnRows {
                model: &*self.model,
                parent,
            };
            let count = rows.len();
            let current = rows.index_of(&id).or_else(|| count.checked_sub(1));
            let index = crate::row_cursor::clamp_position(current, count, |index| {
                rows.key_at(index)
                    .is_some_and(|key| self.row_is_enabled(key))
            });
            let Some(key) = index.and_then(|index| rows.key_at(index)) else {
                break;
            };
            next.push(key);
            if key != id {
                break;
            }
            parent = key;
        }
        // A disabled node reconciles to a live eligible row (the path's last).
        self.selection.update_if_changed(|s| match next.last() {
            Some(&last) if s.anchor() != Some(&last) => s.select_only(last),
            Some(_) => {}
            None => s.clear(),
        });
        *self.last_path.borrow_mut() = next;
    }

    fn reveal_row(&self, column: usize, row: usize) {
        let path = self.path(false);
        let Some(parent) = self.parent_for_column(column, &path) else {
            return;
        };
        let viewport = self.viewports.borrow().get(&parent).and_then(Weak::upgrade);
        if let Some(viewport) = viewport.filter(|view| view.mounted.get().is_some()) {
            if let Some(node) = viewport.mounted.get() {
                node.reveal_content(SpaceRect::<Content>::new(
                    0.0,
                    row as f32 * self.prepared_row_height.get(),
                    self.column_width,
                    self.prepared_row_height.get(),
                ));
            }
        } else {
            self.pending_reveal.set(Some((parent, row)));
            if let Some(node) = self.mounted.get() {
                node.reveal_content(SpaceRect::<Content>::new(
                    column as f32 * self.column_width,
                    0.0,
                    self.column_width,
                    self.layout_bounds.peek().unwrap_or_default().size.height,
                ));
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Renderable — the self-managing column paint (reads the derived path itself)
// ─────────────────────────────────────────────────────────────────────────

impl<M> Renderable for ColumnView<M>
where
    M: TreeModel,
{
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx).with_hover_within();
        let looks = column_looks(ctx, &self.slots, psr, false);
        openapp_widget::paint_resolved_surface(ctx, bounds, looks.box_radius, &looks.box_surface);
    }
}

/// styleable-adoption family 4 — a ColumnView's per-surface looks, resolved
/// once per paint and shared by every column.
struct ColumnLooks {
    box_surface: openapp_widget::ResolvedSurface,
    box_radius: f32,
    row_radius: f32,
    ring: openapp_style::ResolvedOutline,
    surfaces: openapp_widget::ItemSurfaces,
    inks: crate::pseudo_state_paint::RowInks,
    fg: openapp_paint::Color,
    dim: f32,
}

fn column_looks(
    ctx: &PaintCtx<'_>,
    slots: &StyleSlots<StyleProps>,
    psr: crate::pseudo_state_paint::PseudoStateRead,
    pointed_is_selected: bool,
) -> ColumnLooks {
    let app = ctx.app_theme();
    let resolve = |ground| {
        openapp_widget::ItemSurfaces::resolve(
            &ctx.theme,
            slots,
            &openapp_style::defaults::collection_slots(app, psr.focused(), ground),
            AccessibilityPreferences::default(),
            psr.states(),
        )
    };
    let mut surfaces = resolve(openapp_style::GroundRole::Background);
    if pointed_is_selected {
        surfaces.pointer =
            resolve(openapp_style::defaults::selection_ground(psr.focused())).pointer;
    }
    let pointer_inks = crate::pseudo_state_paint::pointer_rungs_ink(
        &ctx.theme,
        app,
        slots,
        &openapp_style::defaults::collection_slots(
            app,
            false,
            openapp_style::GroundRole::Background,
        ),
    );
    ColumnLooks {
        box_surface: openapp_widget::ResolvedSurface::of(&surfaces.base, app),
        box_radius: surfaces.base.corner_radius,
        row_radius: surfaces.selected.corner_radius,
        ring: surfaces.base.outline(app),
        inks: crate::pseudo_state_paint::RowInks::of(&surfaces, app, pointer_inks),
        fg: surfaces.base.ink(app),
        dim: openapp_style::defaults::disabled_opacity(app),
        surfaces,
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Widget — event handling; the MouseDown click-to-select hit-test arm (p64-06)
// ─────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────
// Widget — keyed columns on the shared item and viewport doors
// ─────────────────────────────────────────────────────────────────────────

/// styleable-adoption family 4 — the view's one style storage, per surface
/// (through [`openapp_widget::ItemSurfaces`]): the base slot is the view's
/// BOX (stock: no fill; as `color` the rows' ink), `hover` / `active` wash
/// the ONE row under the pointer, `selected` is each column's selected row
/// look (fill and ink), `focus` rings the view, `disabled` is the one dim (a
/// single row: [`ColumnView::row_enabled`], at the same token). Rejected:
/// `padding` (rows are full-bleed) and `shadow` (the view casts none).
impl<M> Styleable for ColumnView<M>
where
    M: TreeModel,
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

impl<M> openapp_widget::Sizable for ColumnView<M>
where
    M: TreeModel,
{
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<M> openapp_widget::Accessible for ColumnView<M>
where
    M: TreeModel,
{
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<M> Widget for ColumnView<M>
where
    M: TreeModel,
    M::NodeId: Send,
{
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// The view is a declared HORIZONTAL viewport: the runtime
    /// owns the wheel along x (mirrored in RTL), the gesture latch, the extent
    /// (the columns' width), the clamp and the bar; the columns paint from the
    /// controller's offset.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.columns.bind(mount);
        mount.bind(
            &self.states,
            mount
                .arena()
                .pseudo_state_source(mount.widget_id())
                .expect("mounted states"),
        );
        mount.scroll_viewport(
            openapp_widget::ScrollViewport::new(
                &self.scroll,
                openapp_widget::ScrollAxes::Horizontal,
                openapp_widget::EdgePolicy::Chain,
            )
            .children()
            .extent(|view: &Self, _ctx, bounds| Size {
                width: (view.path(false).len() + 1) as f32 * view.column_width,
                height: bounds.size.height,
            })
            // The INDICATOR kind: a ColumnView is exactly as tall as its
            // rows, so its bar lies over the last row; columns scroll by
            // selection, keyboard and wheel, and the thin bar takes no pointer
            // (the popup lists' rule), so a press there reaches the row.
            .scrollbar(
                openapp_widget::ScrollbarKind::Indicator,
                openapp_widget::ScrollbarMode::Auto,
            ),
        );
        self.mounted.set(Some(mount.mounted_node()));
    }

    /// The preferred width is the columns' (an unbounded
    /// width, `None`, gets exactly that); an available width narrower than
    /// the columns caps it, so the declared horizontal viewport overflows and
    /// scrolls instead of laying out wider than its parent.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let size = self.content_size(self.row_metrics(theme).1);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: width.map_or(size.width, |available| available.max(0.0).min(size.width)),
                    height: size.height,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.prepared_row_height.set(self.row_metrics(ctx.theme).1);
        self.reconcile_path();
        let _ = bounds;
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.layout_bounds))
    }

    fn is_focusable(&self) -> bool {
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
    // states the view paints with, for the runtime's layer. A pointer rung's
    // BACKGROUND is the hovered row's; its OPACITY is the node's.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        let psr = state.with_hover_within().with_active_within();
        let states = crate::pseudo_state_paint::selected_states(state, false)
            .with_hover(psr.hovered())
            .with_active(psr.active());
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
        // A disabled view takes no input (the Radio / Checkbox gate).
        if self.is_disabled.get() {
            return EventResult::Ignored;
        }
        match event {
            // U4-9: the runtime writes each column's item pointer state.
            UiEvent::KeyDown { key, modifiers, .. } => {
                let path = self.path(false);
                let column = path.len().saturating_sub(1);
                let parent = self
                    .parent_for_column(column, &path)
                    .expect("active column");
                let rows = ColumnRows {
                    model: &*self.model,
                    parent,
                };
                if let Some(navigation) = crate::row_cursor::RowNavigation::for_key(key, *modifiers)
                {
                    let viewport = self.layout_bounds.peek().unwrap_or_default().size.height;
                    navigation.advance(
                        &self.cursor,
                        &rows,
                        crate::row_cursor::RowPage {
                            viewport_height: viewport,
                            pitch: Some(self.prepared_row_height.get()),
                        },
                        |index| rows.key_at(index).is_some_and(|id| self.row_is_enabled(id)),
                        |index| self.reveal_row(column, index),
                    );
                    return EventResult::Handled;
                }
                if *modifiers != openapp_platform::Modifiers::NONE {
                    return EventResult::Ignored;
                }
                match ctx.direction().horizontal_key(key) {
                    openapp_platform::Key::ArrowRight => {
                        if let Some(&parent) = path.last() {
                            let children = ColumnRows {
                                model: &*self.model,
                                parent,
                            };
                            if let Some(index) = crate::row_cursor::clamp_position(
                                Some(0),
                                children.len(),
                                |index| {
                                    children
                                        .key_at(index)
                                        .is_some_and(|id| self.row_is_enabled(id))
                                },
                            ) {
                                self.select_row(
                                    column + 1,
                                    index,
                                    openapp_platform::Modifiers::NONE,
                                );
                                return EventResult::Handled;
                            }
                        }
                    }
                    openapp_platform::Key::ArrowLeft if path.len() > 1 => {
                        let mut path = path;
                        path.pop();
                        let parent_node = *path.last().expect("a path of two or more");
                        self.selection
                            .update_if_changed(|s| s.select_only(parent_node));
                        let column = path.len() - 1;
                        let parent = self
                            .parent_for_column(column, &path)
                            .expect("parent column");
                        let rows = ColumnRows {
                            model: &*self.model,
                            parent,
                        };
                        if let Some(index) = rows.index_of(&path[column]) {
                            self.reveal_row(column, index);
                        }
                        return EventResult::Handled;
                    }
                    _ => {}
                }
                EventResult::Ignored
            }

            _ => EventResult::Ignored,
        }
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        let mut style = openapp_widget::Sizable::into_layout_style(self);
        // The child viewports own vertical overflow: an auto minimum must
        // not force their parent's flex box to the tallest column's extent.
        if style.min_height.is_none() {
            style.min_height = Some(openapp_style::Dimension::Px(0.0));
        }
        style
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        self.columns.children(out);
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.columns.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Measured,
            Vec::new(),
        ))
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        size: Size,
        _children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.prepared_row_height.set(self.row_metrics(cascade).1);
        self.reconcile_path();
        self.viewports
            .borrow_mut()
            .retain(|_, viewport| viewport.strong_count() > 0);
        let path = self.path(true);
        let mut parents = vec![self.model.root()];
        parents.extend(path);
        let (model, selection, last_path, template, enabled, slots, states, viewports, pending) = (
            Rc::clone(&self.model),
            self.selection.clone(),
            Rc::clone(&self.last_path),
            Rc::clone(&self.cell_template),
            self.row_enabled.clone(),
            self.slots.clone(),
            self.states.clone(),
            Rc::clone(&self.viewports),
            Rc::clone(&self.pending_reveal),
        );
        let width = self.column_width;
        let state: openapp_widget::RowState<M::NodeId> =
            Rc::new(|_| openapp_widget::ItemState::default());
        let build: openapp_widget::RowTemplate<M::NodeId> = Rc::new(move |parent, _| {
            let viewport = Rc::new(ColumnViewport {
                scroll: crate::scroll::ScrollController::new(),
                mounted: Cell::new(None),
            });
            viewports
                .borrow_mut()
                .insert(*parent, Rc::downgrade(&viewport));
            Box::new(ColumnBody {
                model: Rc::clone(&model),
                selection: selection.clone(),
                last_path: Rc::clone(&last_path),
                parent: *parent,
                cell_template: Rc::clone(&template),
                row_enabled: enabled.clone(),
                slots: slots.clone(),
                owner_states: states.clone(),
                column_width: width,
                items: openapp_widget::ItemPointerState::new(),
                viewport,
                pending_reveal: Rc::clone(&pending),
                sizing: openapp_widget::LayoutStyle::default(),
                prepared_row_height: Cell::new(seed_row_pitch()),
                layout_bounds: openapp_widget::GeometryBounds::default(),
            })
        });
        self.columns.want(parents.clone(), Some(0), &state, &build);
        Some(openapp_widget::StructuralPlacement::new(
            self.columns.placements(|key| {
                let index = parents.iter().position(|parent| parent == key)?;
                // A children viewport translates the full content frame. Mirror
                // its columns within that frame before the shared scroll mapping.
                let content_width = size.width.max(parents.len() as f32 * width);
                let x = direction.leading_offset(content_width - width, index as f32 * width);
                Some(SpaceRect::new(x, 0.0, width, size.height))
            }),
        ))
    }
    fn paint_over_children(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let looks = column_looks(ctx, &self.slots, psr, false);
        let (ring, _) = crate::pseudo_state_paint::default_focus_ring(psr, ctx.app_theme());
        openapp_widget::paint_outline_ring(ctx, bounds, 0.0, ring.inside());
        openapp_widget::paint_outline_ring(ctx, bounds, looks.box_radius, looks.ring.inside());
    }

    fn type_name(&self) -> &'static str {
        "ColumnView"
    }

    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // ColumnView is a hierarchical navigator → DEFAULT `AxRole::Tree`
        // (the `Tree::accessibility` choice, `tree/widget.rs:1085`), overridable
        // via the a declared role / name (`Accessible`) builder. No `accesskit`
        // Browser/MillerColumn role exists. The rows publish as `TreeItem`
        // items ([`Self::accessibility_items`]).
        let role = openapp_a11y::AxRole::Tree;
        Some(openapp_widget::AccessibilityNode::new(role))
    }

    // U4-9: ItemRows' keyed column wrappers must be published by their
    // owner; otherwise the runtime correctly suppresses their AX subtrees.
    // These structural groups contain the real column's local row set.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        use openapp_widget::RowKeys as _;
        let mut parents = vec![self.model.root()];
        parents.extend(self.path(false));
        let keys = crate::row_keys::ItemKeys::new(parents.into_iter().map(Some).collect());
        let bounds = self.layout_bounds.peek().unwrap_or_default();
        let offset = self.scroll.offset_signal().peek().x;
        let items = (0..keys.len())
            .filter_map(|index| {
                let key = keys.key_at(index)?;
                let node = crate::collection_a11y::item_node_full(
                    openapp_a11y::AxRole::Generic,
                    None,
                    false,
                    None,
                    None,
                );
                let logical_x = index as f32 * self.column_width - offset;
                let x = self
                    .layout_bounds
                    .visual(
                        SpaceRect::<openapp_geo::space::Local>::new(
                            0.0,
                            0.0,
                            bounds.size.width,
                            bounds.size.height,
                        ),
                        SpaceRect::new(logical_x, 0.0, self.column_width, bounds.size.height),
                    )
                    .origin
                    .x;
                openapp_widget::ax_item(
                    &keys,
                    &key,
                    node,
                    Some([x, 0.0, self.column_width, bounds.size.height]),
                )
            })
            .collect::<Vec<_>>();
        Some(openapp_widget::ax_items(&keys, items))
    }
}

struct ColumnRows<'a, M: TreeModel> {
    model: &'a M,
    parent: M::NodeId,
}
impl<M: TreeModel> RowSource<M::NodeId> for ColumnRows<'_, M> {
    fn len(&self) -> usize {
        self.model.child_count(self.parent)
    }
    fn key_at(&self, index: usize) -> Option<M::NodeId> {
        self.model.child(self.parent, index)
    }
}

fn column_path<M: TreeModel>(model: &M, node: M::NodeId) -> Option<Vec<M::NodeId>> {
    let root = model.root();
    let mut path = vec![node];
    let mut current = node;
    loop {
        let parent = model.parent(current)?;
        let listed =
            (0..model.child_count(parent)).any(|i| model.child(parent, i) == Some(current));
        if !listed {
            return None;
        }
        if parent == root {
            break;
        }
        // A cycle-safe walk: a well-formed tree never revisits a node.
        if path.contains(&parent) {
            return None;
        }
        path.push(parent);
        current = parent;
    }
    path.reverse();
    Some(path)
}

fn select_column_key<M: TreeModel>(
    model: &M,
    selection: impl Into<openapp_signals::SignalBinding<openapp_model::Selection<M::NodeId>>>,
    last_path: &RefCell<Vec<M::NodeId>>,
    parent: M::NodeId,
    key: M::NodeId,
    modifiers: openapp_platform::Modifiers,
    enabled: Option<&RowEnabled<M::Item>>,
) {
    let selection = selection.into();

    let mut order: Vec<_> = (0..model.child_count(parent))
        .filter_map(|i| model.child(parent, i))
        .collect();
    if let Some(enabled) = enabled.filter(|_| modifiers.shift) {
        // The range leaves out the disabled rows.
        let anchor = selection.peek().anchor().copied();
        order.retain(|row| {
            *row == key
                || Some(*row) == anchor
                || model
                    .item_untracked(*row)
                    .is_some_and(|item| enabled(&item))
        });
    }
    crate::row_keys::click_row(selection, key, modifiers, order.as_slice());
    *last_path.borrow_mut() = column_path(model, key).unwrap_or_default();
}

/// A weakly observed viewport; the keyed column child owns it.
struct ColumnViewport {
    scroll: crate::scroll::ScrollController,
    mounted: Cell<Option<openapp_widget::MountedNode>>,
}

/// One real column node; rows remain the existing TreeCell data descriptors.
struct ColumnBody<M: TreeModel> {
    sizing: openapp_widget::LayoutStyle,
    model: Rc<M>,
    selection: openapp_signals::SignalBinding<openapp_model::Selection<M::NodeId>>,
    last_path: Rc<RefCell<Vec<M::NodeId>>>,
    parent: M::NodeId,
    cell_template: CellTemplate<M::Item>,
    row_enabled: Option<RowEnabled<M::Item>>,
    slots: StyleSlots<StyleProps>,
    owner_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    column_width: f32,
    items: openapp_widget::ItemPointerState<M::NodeId>,
    viewport: Rc<ColumnViewport>,
    pending_reveal: PendingColumnReveal<M::NodeId>,
    prepared_row_height: Cell<f32>,
    layout_bounds: openapp_widget::GeometryBounds,
}

impl<M: TreeModel> ColumnBody<M> {
    fn rows(&self) -> ColumnKeys<M> {
        ColumnKeys {
            model: Rc::clone(&self.model),
            parent: self.parent,
        }
    }
    fn row_metrics(&self, theme: &openapp_style::ComputedStyle) -> (f32, f32) {
        let row = crate::typography::row(
            theme,
            theme.type_scale.small,
            crate::typography::RowType::Declared(
                self.style_properties()
                    .and_then(|declared| declared.font_size.as_ref())
                    .map(|value| value.get()),
            ),
        );
        (row.font, row.pitch)
    }
    fn row_is_enabled(&self, key: M::NodeId) -> bool {
        self.row_enabled.as_ref().is_none_or(|enabled| {
            self.model
                .item_untracked(key)
                .is_some_and(|item| enabled(&item))
        })
    }
    fn is_selected(&self, key: M::NodeId) -> bool {
        let selection = self.selection.get();
        selection.contains(&key)
            || selection
                .anchor()
                .or_else(|| selection.first())
                .and_then(|&node| column_path(&*self.model, node))
                .is_some_and(|path| path.contains(&key))
    }
    fn reveal_key(&self, key: &M::NodeId) {
        use openapp_widget::RowKeys as _;
        if let (Some(row), Some(node)) = (self.rows().position(key), self.viewport.mounted.get()) {
            node.reveal_content(SpaceRect::<Content>::new(
                0.0,
                row as f32 * self.prepared_row_height.get(),
                self.column_width,
                self.prepared_row_height.get(),
            ));
        }
    }
    fn paint_rows(&self, ctx: &mut PaintCtx<'_>, bounds: Rect, looks: &ColumnLooks) {
        let column_x = bounds.origin.x;
        let parent = self.parent;
        let column_band = Rect::new(
            column_x,
            bounds.origin.y,
            self.column_width,
            bounds.size.height,
        );
        let text_align = if ctx.direction.is_rtl() {
            Alignment::CenterRight
        } else {
            Alignment::CenterLeft
        };
        if column_x + self.column_width <= bounds.origin.x
            || column_x >= bounds.origin.x + bounds.size.width
        {
            return;
        }
        let offset = self.viewport.scroll.offset_signal().get().y;
        let count = self.model.child_count(parent);
        let (font_size, row_height) = self.row_metrics(&ctx.theme);
        let first = ((offset / row_height).floor() as usize).min(count);
        for row in first..count {
            let Some(child) = self.model.child(parent, row) else {
                // A legal early/interior sparse hole (the `TreeModel::child`
                // contract permits `None` for an unmaterialized index,
                // `tree.rs:193-195`) — SKIP this row, do NOT abandon the column.
                // Symmetric with the None-item / empty-label arms below, and with
                // the item host, which resolves every materialized row. (Bug #7 fix.)
                continue;
            };
            let row_top = bounds.origin.y - offset
                + openapp_layout::rows::FixedRows::new(row_height)
                    .rect(row, self.column_width)
                    .origin
                    .y;
            // Clip to the bottom of the view — rows only grow downward, so once a
            // row falls off the bottom every later row does too (stays `break`).
            if row_top >= bounds.origin.y + bounds.size.height {
                break;
            }
            // A selected / pointed row inks its label and glyphs with its look's
            // ink; a MODEL-disabled row paints at the one disabled token (a
            // host-painted row has no node for the runtime's layer).
            // The path's row, and in a multiple selection every selected row.
            let is_selected = self.is_selected(child);
            let pointer = self.items.peek();
            let (pointed, active) = pointer.of(&child);
            let is_pointed = pointed && looks.surfaces.pointer.is_some();
            let active = active && looks.surfaces.pointer.is_some();
            let fg = looks
                .inks
                .for_row(is_selected, is_pointed)
                .unwrap_or(looks.fg);
            let row_dimmed = !self.row_is_enabled(child);
            if row_dimmed {
                ctx.painter.push_layer(looks.dim);
            }
            // The selected band, then the pointer rung's wash over the row
            // under the pointer (a pointer state outranks `selected`) — BEFORE
            // the label so glyphs draw on top (the `Tree::paint` seam; Bug #27).
            openapp_widget::paint_item(
                ctx,
                Rect::new(column_x, row_top, self.column_width, row_height),
                looks.row_radius,
                openapp_widget::ItemState::default()
                    .with_hovered(is_pointed)
                    .with_active(active)
                    .with_selected(is_selected)
                    .with_disabled(row_dimmed),
                &looks.surfaces,
                |_| {},
            );
            // Card w6-07b — every row is a cell (the constructor's argument).
            {
                {
                    // Fetch the row's item; a `None` item is the same
                    // sparse/async hole the plain path skips.
                    let Some(item) = self.model.item(child) else {
                        if row_dimmed {
                            ctx.painter.pop_layer();
                        }
                        continue;
                    };
                    let cell = (self.cell_template)(&item);
                    ctx.painter.save();
                    ctx.painter.clip_rect(Rect::new(
                        column_x,
                        row_top,
                        self.column_width,
                        row_height,
                    ));
                    // Card glyph-icons: the disclosure chevron is a template
                    // icon; its band is the constant width (the chevron inks a
                    // third of its box, well inside it).
                    let has_disclosure = self.model.child_count(child) > 0;
                    let disclosure_side = crate::glyph_icon::glyph_side(font_size);
                    let disclosure_width = if has_disclosure {
                        COLUMN_DISCLOSURE_WIDTH.max(disclosure_side * 0.5)
                    } else {
                        0.0
                    };
                    let mut label_x = column_x;
                    // Leading icon — rasterize the borrowed `Icon` at the label
                    // metric and blit it LEADING of the label (the `Tree` per-row
                    // glyph / `Button::icon` Leading arm, `tree/widget.rs:1432`),
                    // then reserve its box so the label never overlaps it.
                    if let Some(icon) = &cell.icon {
                        let icon_box = crate::button::button_icon_box(font_size);
                        let icon_y = row_top + (row_height - icon_box) * 0.5;
                        let dest = Rect {
                            origin: Point::new(label_x, icon_y),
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
                                column_band,
                                dest,
                            );
                            ctx.painter.draw_image(&image, dest);
                        }
                        label_x += icon_box + crate::button::icon_label_gap(&ctx.theme);
                    }
                    // Label ink stays outside the trailing disclosure allocation.
                    ctx.painter.save();
                    let label_band = crate::prepared_paint::place_committed(
                        ctx,
                        &self.layout_bounds,
                        self.layout_bounds.is_bound(),
                        column_band,
                        Rect::new(
                            label_x,
                            row_top,
                            (column_x + self.column_width - disclosure_width - label_x).max(0.0),
                            row_height,
                        ),
                    );
                    ctx.painter.clip_rect(label_band);
                    // Label.
                    if !cell.label.is_empty() {
                        let paragraph =
                            /* Was: model labels inherited chrome text styling. */ crate::typography::declared_content_paragraph(ctx, &self.slots, &cell.label, font_size, fg);
                        let band = label_band;
                        ctx.painter.draw_paragraph(
                            &paragraph,
                            paragraph.origin_in(band, TextBox::CapBand, text_align),
                        );
                    }
                    ctx.painter.restore();
                    // Model-driven disclosure chevron for EXPANDABLE rows — the
                    // "this row descends" affordance.
                    // Right-aligned in the column band.
                    if has_disclosure {
                        let disclosure_x = crate::prepared_paint::place_committed(
                            ctx,
                            &self.layout_bounds,
                            self.layout_bounds.is_bound(),
                            column_band,
                            openapp_geo::space::Rect::<openapp_geo::space::Committed>::new(
                                column_x + self.column_width - disclosure_width * 0.5,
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
                            COLUMN_DISCLOSURE_GLYPH,
                            Point::new(disclosure_x, row_top + row_height * 0.5),
                            disclosure_side,
                            fg,
                            ctx.direction.is_rtl(),
                        );
                    }
                    ctx.painter.restore();
                }
            }
            if row_dimmed {
                ctx.painter.pop_layer();
            }
        }
    }
}

impl<M: TreeModel> Renderable for ColumnBody<M> {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        let pointer = self.items.peek();
        let owner = crate::pseudo_state_paint::read_pseudo_state_source(ctx, &self.owner_states);
        // The owning view's focus and the items' pointer (api-leftovers-5:
        // through the read's doors; was four field writes).
        let host = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let psr = host.with_focus_from(owner).with_pointer(
            pointer.hovered.is_some(),
            pointer.active.is_some(),
            host.pressed(),
        );
        let looks = column_looks(
            ctx,
            &self.slots,
            psr,
            pointer.hovered.is_some_and(|key| self.is_selected(key)),
        );
        ctx.scrolled(&self.viewport.scroll, bounds, |ctx| {
            self.paint_rows(ctx, bounds, &looks)
        });
        if self.model.child_count(self.parent) > 0 {
            let x = bounds.origin.x
                + ctx
                    .direction
                    .leading_offset(bounds.size.width - 1.0, bounds.size.width - 1.0);
            ctx.painter.fill_rect(
                Rect::new(x, bounds.origin.y, 1.0, bounds.size.height),
                &Paint::Solid(openapp_style::defaults::rule(ctx.app_theme())),
            );
        }
    }
}

impl<M: TreeModel> openapp_widget::Sizable for ColumnBody<M> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<M: TreeModel> Widget for ColumnBody<M> {
    // Heat 3 / U5-1 c — fills the box its column assigns.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }
    fn type_name(&self) -> &'static str {
        "ColumnViewColumn"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.viewport.mounted.set(Some(mount.mounted_node()));
        mount.scroll_viewport(
            openapp_widget::ScrollViewport::new(
                &self.viewport.scroll,
                openapp_widget::ScrollAxes::Vertical,
                openapp_widget::EdgePolicy::Chain,
            )
            .extent(|column: &Self, _ctx, bounds| Size {
                width: bounds.size.width,
                height: column.model.child_count(column.parent) as f32
                    * column.prepared_row_height.get(),
            })
            .scrollbar(
                openapp_widget::ScrollbarKind::Interactive,
                openapp_widget::ScrollbarMode::Auto,
            ),
        );
        mount.item_host(
            openapp_widget::ItemHost::new(
                &self.items,
                |column: &Self| {
                    Rc::new(ColumnKeys {
                        model: Rc::clone(&column.model),
                        parent: column.parent,
                    }) as Rc<dyn openapp_widget::RowKeys<M::NodeId>>
                },
                |column: &Self, bounds| {
                    openapp_widget::ItemGeometry::uniform(
                        bounds.origin.y - column.viewport.scroll.offset_signal().peek().y,
                        column.prepared_row_height.get(),
                    )
                },
            )
            .enabled(|column: &Self, key: &M::NodeId| column.row_is_enabled(*key)),
        );
    }
    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, _bounds: Rect) {
        self.prepared_row_height.set(self.row_metrics(ctx.theme).1);
        if let Some((parent, row)) = self
            .pending_reveal
            .get()
            .filter(|(parent, _)| *parent == self.parent)
        {
            let _ = parent;
            if let Some(key) = self.model.child(self.parent, row) {
                self.reveal_key(&key);
            }
            self.pending_reveal.set(None);
        }
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.layout_bounds))
    }
    fn handle(&self, _ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        if let UiEvent::MouseDown {
            button: MouseButton::Left,
            modifiers,
            ..
        } = event
        {
            if let Some(key) = self
                .items
                .peek()
                .active
                .filter(|key| self.row_is_enabled(*key))
            {
                select_column_key(
                    &*self.model,
                    &self.selection,
                    &self.last_path,
                    self.parent,
                    key,
                    *modifiers,
                    self.row_enabled.as_ref(),
                );
                return EventResult::Handled;
            }
        }
        EventResult::Ignored
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(crate::collection_a11y::item_node_full(
            openapp_a11y::AxRole::Tree,
            None,
            false,
            None,
            None,
        ))
    }
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        use openapp_widget::RowKeys as _;
        let keys = self.rows();
        let pitch = self.prepared_row_height.get();
        let offset = self.viewport.scroll.offset_signal().peek().y;
        let mut items = Vec::new();
        for row in 0..keys.len() {
            let Some(key) = openapp_widget::RowKeys::key_at(&keys, row) else {
                continue;
            };
            let name = self
                .model
                .item_untracked(key)
                .map(|item| (self.cell_template)(&item).label)
                .filter(|label| !label.is_empty());
            let selected = self.is_selected(key);
            let depth = column_path(&*self.model, key).map_or(1, |path| path.len());
            let mut node = crate::collection_a11y::item_node_full(
                openapp_a11y::AxRole::TreeItem,
                name,
                selected,
                self.model.is_expandable_untracked(key).then_some(selected),
                Some(depth),
            );
            node.state.disabled = !self.row_is_enabled(key);
            if let Some(item) = openapp_widget::ax_item(
                &keys,
                &key,
                node,
                Some([0.0, row as f32 * pitch - offset, self.column_width, pitch]),
            ) {
                items.push(item);
            }
        }
        Some(openapp_widget::ax_items(&keys, items))
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(ax) = target else {
            return openapp_widget::AxActionTable::default();
        };
        openapp_widget::AxActionTable::default()
            .click(move |_| {
                if let Some((_, key)) = openapp_widget::row_of_ax_key(&self.rows(), ax)
                    .filter(|(_, key)| self.row_is_enabled(*key))
                {
                    select_column_key(
                        &*self.model,
                        &self.selection,
                        &self.last_path,
                        self.parent,
                        key,
                        openapp_platform::Modifiers::NONE,
                        None,
                    );
                    self.reveal_key(&key);
                }
            })
            .reveal(move |_| {
                if let Some((_, key)) = openapp_widget::row_of_ax_key(&self.rows(), ax) {
                    self.reveal_key(&key);
                }
            })
    }
}

struct ColumnKeys<M: TreeModel> {
    model: Rc<M>,
    parent: M::NodeId,
}
impl<M: TreeModel> openapp_widget::RowKeys<M::NodeId> for ColumnKeys<M> {
    fn len(&self) -> usize {
        self.model.child_count(self.parent)
    }
    fn key_at(&self, position: usize) -> Option<M::NodeId> {
        self.model.child(self.parent, position)
    }
    fn position(&self, key: &M::NodeId) -> Option<usize> {
        (0..self.model.child_count(self.parent))
            .find(|&row| self.model.child(self.parent, row) == Some(*key))
    }
}
