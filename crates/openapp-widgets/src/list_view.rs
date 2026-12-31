//! [`ListView<M, W>`] — a virtualized, selectable list that scrolls the
//! selected row into view.
//!
//! ## Built on `VirtualList`
//!
//! `ListView` holds a [`VirtualList`] and delegates the virtualization to it:
//! the [`openapp_model::ListModel`] binding, tracked model reads, the
//! visible-window math and the per-row `item_template` build. On top it adds
//! the two view-side concerns `VirtualList` leaves out:
//!
//! - **selection** — an [`openapp_model::Selection`] in a
//!   [`openapp_signals::Signal`], keyed by each row's item through
//!   [`ListView::selection`], so it follows its item through sorts, filters
//!   and moves, and sibling views (master / detail) can share it. A click
//!   routes the row through the selection's click / modifier-click /
//!   shift-click rules; the selected rows paint the selected-row look (the
//!   `selection` pair while the list has focus, the quiet inactive selection
//!   otherwise; the `selected` style slot overrides either).
//! - **scroll-into-view** — [`ListView::scroll_to_index`] reveals a row in
//!   the list's viewport and every enclosing one; Arrow-Up / Arrow-Down move
//!   the selection and scroll the newly selected row on screen.
//!
//! ## Only the visible rows are mounted
//!
//! The list mounts a row widget for each row in the visible band and reports
//! those as its [`Widget::children`]; rows that scroll out are torn down. A
//! 1,000,000-row model therefore builds, lays out and paints only about a
//! viewport's worth of rows.
//!
//! Model data, selection and scrolling all participate in normal signal read
//! tracking. `VirtualList` keeps the bounded prepared-row cache.

// The `item_template` boxed trait-object type lives on `inner`
// (`VirtualList`); `ListView` itself stores no `Box<dyn Fn(...)>`. The
// `M: ListModel` / `M::Item: Clone` bounds repeat at every impl block, matching
// the `VirtualList` / `Tree<N>` shape — allow the pre-existing complexity.
#![allow(clippy::type_complexity)]

use openapp_geo::{Size, WidgetId};
use std::hash::Hash;
use std::rc::Rc;

use openapp_model::{ListModel, Selection};
use openapp_platform::{CursorIcon, EventResult, MouseButton, UiEvent};
use openapp_signals::ReadSignal;
use openapp_signals::Signal;
use openapp_style::{AccessibilityPreferences, StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget};

use crate::row_keys::{KeySource, PositionKeys, RowKeys};
use crate::scroll::ScrollController;
use crate::virtual_list::VirtualList;

/// A virtualized, selectable, scroll-into-view list over a
/// [`ListModel`]-backed flat sequence.
///
/// Built ON [`VirtualList`] by composition: inherits the visible-
/// window paint + model read tracking + the `item_template`; ADDS
/// view-side selection ([`openapp_model::Selection`], signal-wrapped) +
/// scroll-into-view ([`ScrollController::ensure_visible`]).
///
/// ONE widget / ONE Taffy node ([`Widget::children`] empty — mirrors
/// `Tree<N>`); the per-row widgets are pure paint output (the virtualization
/// guarantee). Model data is observed through tracked getters.
///
/// Generic over the model `M: ListModel` and the per-row widget `W: Widget`.
/// `M::Item: Clone + 'static` is the **view-side** consumer bound the
/// `ListModel` trait deliberately omits (`list.rs:108-111`), shared with
/// `VirtualList`.
///
/// # Keyboard
///
/// With the list itself focused: Up/Down, Page Up/Down and Home/End move the
/// current row and select it alone, Shift with Up/Down or Page Up/Down extends
/// the selection from the anchor, Space toggles the current row, Select All
/// (Cmd+A on macOS, Ctrl+A elsewhere) selects every enabled row of a
/// multiple-selection list and leaves a single selection as it is, and Enter
/// fires [`ListView::activated`] for the current row.
///
/// A focused control inside a row (a text field, a button) keeps its own keys:
/// arrows, Enter, Space and Select All pressed there act on that control and
/// do not move or activate the row. Escape pressed there returns focus to the
/// list, where the row keys apply again.
///
/// # Builder methods
///
/// - [`list_view`] / [`ListView::new`] — construct from a model value.
/// - the per-row composition (`Fn(&Item, ReadSignal<ItemState>) -> W`) is the
///   constructor's second argument.
/// - [`ListView::row_height`] — fix the per-row height (default: the Body row
///   type × the density).
/// - [`ListView::selection`] — bind a `Signal<Selection<K>>` keyed by the
///   items, shareable with a sibling view (master/detail).
/// - [`ListView::scroll`] — inject a shared [`ScrollController`].
/// - [`ListView::scroll_to_index`] — programmatic scroll-into-view.
pub struct ListView<M, W, K = usize>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
    K: Clone + Eq + Hash + Send + Sync + 'static,
{
    sizing: openapp_widget::LayoutStyle,
    row_enabled: Option<std::rc::Rc<dyn Fn(&M::Item) -> bool>>,
    /// The visible-window renderer + tracked model publication + the
    /// `item_template`. `ListView` delegates the whole virtualized
    /// paint to it.
    inner: VirtualList<M, W>,
    /// The selection, keyed by the model: the app's key over
    /// each row's item once bound through [`ListView::selection`], so it
    /// follows its item through every reorder; until then the view's own
    /// selection, keyed by row position (readable through
    /// [`ListView::selection_signal`]). A plain `Clone` value type
    /// (NOT a model channel), signal-wrapped so a sibling view can share it.
    selection: openapp_signals::SignalBinding<Selection<K>>,
    /// The live rows as keys — the one position ↔ key translation.
    keys: KeySource<K>,
    /// Retain surviving keyed rows. Only [`ListView::selection_retaining_rows`]
    /// turns it on, and every builder that carries it supplies stable keys.
    retain_rows: bool,
    cursor: crate::row_cursor::RowCursor<'static, K>,
    /// Scroll-into-view controller. A CLONE of the controller `inner`
    /// (`VirtualList`) uses for its visible-window offset, so
    /// [`ListView::scroll_to_index`]'s `ensure_visible` clamp moves the SAME
    /// offset signal the inner reads each paint. Owned by default; inject a
    /// shared one via [`ListView::scroll`].
    controller: ScrollController,
    /// This list as mounted: [`ListView::scroll_to_index`] reveals
    /// through the engine (`MountedNode::reveal_content`). `None` detached.
    mounted: std::cell::Cell<Option<openapp_widget::MountedNode>>,
    /// Read-only framework layout bounds shared by interaction and rendering.
    layout_bounds: openapp_widget::GeometryBounds,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    /// The list's ONE style storage, resolved
    /// over [`openapp_style::defaults::collection_slots`] (for the list's own
    /// focus bit) per surface through [`openapp_widget::ItemSurfaces`]: the
    /// list's box, the row under the pointer, the selected rows. The `selected`
    /// slot is the one spelling of the selected-row look.
    slots: StyleSlots<StyleProps>,
    /// The storage `.disabled(..)` writes, handed to the
    /// runtime's DISABLED producer.
    is_disabled: openapp_widget::MaybeSignal<bool>,
    /// The ENABLED row under the live pointer, written by the `MouseMove` arm —
    /// which ONE row a pointer rung paints.
    /// The rows' pointer state, written by the runtime (this
    /// list is their item host; its inner `VirtualList` is not a node).
    items: openapp_widget::ItemPointerState<K>,
    /// The rows of this list's band, MOUNTED under this node
    /// (its inner `VirtualList` is no node), keyed by the row keys.
    rows: openapp_widget::ItemRows<K>,
    activated: Rc<crate::lazy_event::LazyEvent<K>>,
    heights: Option<Rc<crate::collection_heights::MeasuredRows<K>>>,
    anchor_axis:
        std::cell::RefCell<Option<(usize, std::sync::Arc<openapp_grid::engine::AxisMetrics>)>>,
    anchor_order: std::cell::RefCell<Option<Rc<dyn RowKeys<K>>>>,
    pending_anchor: std::cell::Cell<Option<openapp_geo::space::Point<openapp_geo::space::Content>>>,
}

impl<M, W, K> ListView<M, W, K>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
    K: Clone + Eq + Hash + Send + Sync + 'static,
{
    /// Measure native row or tile content with an estimated height for unseen
    /// records. Grids align cells in rows using each row's tallest tile.
    /// Uses a bounded 2048-key measurement cache and the existing axis/viewport.
    pub fn variable_height(self, estimate: f32) -> Self {
        self.variable_height_with_cache(estimate, 2048)
    }
    /// Variable native heights with an explicit cache budget. Mounted rows can
    /// temporarily exceed this budget so visible measurements never thrash.
    pub fn variable_height_with_cache(mut self, estimate: f32, entries: usize) -> Self {
        let core = Rc::new(crate::collection_heights::MeasuredRows::new(
            estimate, entries,
        ));
        self.inner
            .variable_rows(core.estimate, core.axis.read_only());
        self.rows = self.rows.with_natural_heights();
        self.heights = Some(core);
        self
    }

    /// Set a live row eligibility predicate. Navigation and activation consult
    /// current row data (or stable node identity), never a child's paint state.
    pub fn row_enabled(mut self, predicate: impl Fn(&M::Item) -> bool + 'static) -> Self {
        self.row_enabled = Some(std::rc::Rc::new(predicate));
        self
    }
    /// Item activation is distinct from selection: Enter on the current row and
    /// a double click on a row publish that row's key. A disabled row does not
    /// activate.
    pub fn activated(&self) -> openapp_signals::Event<K> {
        self.activated.get()
    }
    /// Present the shared collection engine as responsive uniform tiles.
    /// Prefer `collection_view` for a keyed, live-template gallery constructor.
    pub fn tile_size(mut self, minimum_width: f32, height: f32, gap: f32) -> Self {
        self.inner = self.inner.tiled(crate::collection_layout::Tiles {
            width: openapp_geo::finite_or(minimum_width, 160.0).max(1.0),
            height: openapp_geo::finite_or(height, 160.0).max(1.0),
            gap: openapp_geo::finite_or(gap, 0.0).max(0.0),
        });
        self
    }

    fn select_pressed_row(&self, modifiers: openapp_platform::Modifiers) -> bool {
        if self.is_disabled.get() {
            return false;
        }
        let Some(key) = self.items.peek().hovered else {
            return false;
        };
        let rows = crate::row_keys::ClickOrder::new(
            &self.selection,
            &key,
            modifiers,
            (self.keys)(),
            self.enabled_rows().as_deref(),
        );
        crate::row_keys::click_row(&self.selection, key, modifiers, rows);
        true
    }

    /// Disable the list: it takes no pointer or keyboard input
    /// and the runtime dims it in one layer. A single ROW is disabled through
    /// [`Self::row_enabled`]. Accepts a static value or a signal.
    pub fn disabled(mut self, disabled: impl Into<openapp_widget::MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// The selection and the list's per-surface looks — the ONE decision
    /// the paint (box, row washes, selected bands,
    /// row ink) and the row preparation (the ink a row's content shapes in)
    /// both read: a subscribing selection read, so a selection write repaints
    /// AND re-prepares, and the one item resolver over the stock pack for the
    /// list's own focus bit (`psr`), with the pointer rungs washing `ground`.
    fn row_looks(
        &self,
        parent: &openapp_style::ComputedStyle,
        theme: &openapp_style::Theme,
        psr: crate::pseudo_state_paint::PseudoStateRead,
        ground: openapp_style::GroundRole,
    ) -> (Selection<K>, openapp_widget::ItemSurfaces) {
        let looks = openapp_widget::ItemSurfaces::resolve(
            parent,
            &self.slots,
            &openapp_style::defaults::collection_slots(theme, psr.focused(), ground),
            AccessibilityPreferences::default(),
            psr.states(),
        );
        (self.selection.get(), looks)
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

    /// Fix the per-row height in logical pixels. The explicit height wins; the
    /// density sets the default (the Body row type × the theme's
    /// [`openapp_style::Density`]). Clamped to a minimum of `1.0`
    /// so the window math never divides by zero. Threads the same height into the
    /// composed `VirtualList` so the delegated visible-window math and the
    /// selection-overlay rects agree.
    pub fn row_height(mut self, h: f32) -> Self {
        let h = h.max(1.0);
        self.inner = self.inner.row_height(h);
        self
    }

    /// Declare the width of an item: the list's max-content
    /// width when its parent hugs it. Forwards to the composed
    /// [`VirtualList::item_width`] (without it the list is a FILL).
    pub fn item_width(mut self, width: f32) -> Self {
        self.inner = self.inner.item_width(width);
        self
    }

    /// Bind the selection to `signal`, KEYED by `key` over each row's item:
    /// the selection holds the items' keys, so it follows its item through a
    /// sort, a filter, a move or an insert, and a key the model no longer has
    /// drops out of it (no other row takes its place). Share the same signal
    /// with a sibling view (master / detail). The key is required with the
    /// binding: an unbound `ListView` keeps its own selection keyed by row
    /// position, readable through [`Self::selection_signal`].
    ///
    /// The bound signal carries its own [`openapp_model::SelectionMode`] — seed it with
    /// `Selection::new(mode)`. View construction never changes a bound selection
    /// or its mode; change the application signal explicitly to reconfigure it.
    pub fn selection<K2>(
        self,
        signal: impl Into<openapp_signals::SignalBinding<Selection<K2>>>,
        key: impl Fn(&M::Item) -> K2 + 'static,
    ) -> ListView<M, W, K2>
    where
        K2: Clone + Eq + Hash + Send + Sync + 'static,
    {
        let signal = signal.into();

        let model = self.inner.model_handle();
        let length = model.clone();
        let keys: KeySource<K2> = crate::row_keys::cached_keys(
            model.reactivity(),
            move || length.len_untracked(),
            move |row| model.item_untracked(row).map(|item| key(&item)),
        );
        let cursor = crate::row_keys::selection_cursor(&signal);
        let heights = self.heights.as_ref().map(|old| {
            Rc::new(crate::collection_heights::MeasuredRows::<K2>::new(
                old.estimate,
                old.limit,
            ))
        });
        let mut inner = self.inner;
        if let Some(core) = &heights {
            inner.variable_rows(core.estimate, core.axis.read_only());
        }
        let mut rows = openapp_widget::ItemRows::with_focus_tracking(None);
        if heights.is_some() {
            rows = rows.with_natural_heights();
        }
        ListView {
            sizing: self.sizing,
            row_enabled: self.row_enabled,
            inner,
            selection: signal,
            keys,
            retain_rows: self.retain_rows,
            cursor,
            controller: self.controller,
            mounted: self.mounted,
            layout_bounds: self.layout_bounds,
            ax: self.ax,
            slots: self.slots,
            is_disabled: self.is_disabled,
            items: openapp_widget::ItemPointerState::new(),
            rows,
            activated: Rc::new(crate::lazy_event::LazyEvent::default()),
            heights,
            anchor_axis: std::cell::RefCell::new(None),
            anchor_order: std::cell::RefCell::new(None),
            pending_anchor: std::cell::Cell::new(None),
        }
    }

    /// [`Self::selection`] that also retains surviving keyed rows across model
    /// content updates and reorders. The key that binds the selection is the
    /// row identity, so retention cannot be requested without stable keys.
    /// Every changing field in the template must use a live binding or reactive
    /// read of the source; the supplied item is the INITIAL snapshot, not a
    /// value that will cause this builder to rerun. Static snapshot templates
    /// should keep the default rebuild policy ([`Self::selection`]).
    ///
    /// This reuses the existing bounded row cache. Filtered/out-of-band rows
    /// still retire, canceling their widget-owned gestures and subscriptions.
    /// External drafts and editor models need explicit retention if desired.
    pub fn selection_retaining_rows<K2>(
        self,
        signal: impl Into<openapp_signals::SignalBinding<Selection<K2>>>,
        key: impl Fn(&M::Item) -> K2 + 'static,
    ) -> ListView<M, W, K2>
    where
        K2: Clone + Eq + Hash + Send + Sync + 'static,
    {
        let mut view = self.selection(signal, key);
        view.retain_rows = true;
        view
    }

    /// Inject / share the [`ScrollController`] — e.g. when a wrapping
    /// `ScrollArea` drives the same viewport offset. The controller is threaded
    /// into the composed `VirtualList` too, so the visible-window math and
    /// `scroll_to_index`'s `ensure_visible` clamp move the SAME offset. By
    /// default the `ListView` owns a fresh controller (already shared with
    /// `inner`).
    ///
    /// Named `scroll` for parity with the sibling collection widgets
    /// ([`crate::TableView::scroll`], [`crate::VirtualList::scroll`]). The non-collection [`crate::ScrollArea`] keeps
    /// its own `with_controller` injector.
    pub fn scroll(mut self, controller: ScrollController) -> Self {
        self.controller = controller.clone();
        self.inner = self.inner.scroll(controller);
        self
    }

    // ── read accessors (__test-support + master/detail wiring) ──────────────

    /// Read the view's selection signal (a master/detail detail pane subscribes
    /// to it). Once bound through [`Self::selection`] it is the app's own
    /// signal, keyed by the items. An unbound view's selection is keyed by row
    /// POSITION (`K = usize`): no identity was given, so it names rows, not
    /// items — and it can never be bound without a key function.
    pub fn selection_signal(&self) -> ReadSignal<Selection<K>> {
        self.selection.read_only()
    }

    /// Read the [`ScrollController`] handle (e.g. a test reads the clamped
    /// offset after a `scroll_to_index`, or a wrapping `ScrollArea` shares it).
    pub fn controller(&self) -> &ScrollController {
        &self.controller
    }

    /// Programmatic scroll-into-view for `index`: compute the row's content
    /// rect (`origin.y = index * row_height`, `height = row_height`) and call
    /// [`ScrollController::ensure_visible`], which clamps the
    /// offset so the row is fully inside the viewport.
    ///
    /// The content-width of the rect is the full viewport width (read from the
    /// controller's `viewport_size`) so the X-axis clamp is a no-op for a
    /// vertically-scrolling list; only the Y clamp moves.
    ///
    /// The row is revealed in this list's
    /// viewport by `MountedNode::reveal_content` (the one clamped
    /// own-viewport reveal) and every enclosing viewport follows (the chained
    /// walk); applied at the window's next frame. A detached list reveals
    /// nothing.
    pub fn scroll_to_index(&self, index: usize) {
        let viewport = self.controller.viewport_size_signal().peek();
        let row = self.inner.row_content_rect(index, viewport.width);
        if let Some(node) = self.mounted.get() {
            node.reveal_content(row);
        }
    }

    /// [`Self::row_is_enabled`] to keep, or `None` where every row is enabled.
    fn enabled_rows(&self) -> Option<Rc<dyn Fn(usize) -> bool>> {
        let (model, enabled) = (self.inner.model_handle(), self.row_enabled.clone()?);
        Some(Rc::new(move |row| {
            model.item_untracked(row).is_some_and(|item| enabled(&item))
        }))
    }

    fn row_is_enabled(&self, index: usize) -> bool {
        self.row_enabled.as_ref().is_none_or(|enabled| {
            self.inner
                .model_item(index)
                .is_some_and(|item| enabled(&item))
        })
    }

    /// Test-support: the rows' pointer state — a shared handle,
    /// readable after the list is mounted.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn item_pointer_for_test(&self) -> openapp_widget::ItemPointerState<K> {
        self.items.clone()
    }
    /// Native row owner for lifetime and bounded-mount qualification.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn item_rows_for_test(&self) -> openapp_widget::ItemRows<K> {
        self.rows.clone()
    }

    /// The number of rows in the model — read through the composed
    /// `VirtualList` (whose model is the authoritative source). Used by the
    /// keyboard-nav arm to clamp the selection cursor.
    fn row_count(&self) -> usize {
        self.inner.model_len()
    }
}

impl<M, W> ListView<M, W>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    /// Construct a `ListView` over `model` with a per-row `item_template`.
    ///
    /// Defaults: [`openapp_model::SelectionMode::Single`] (`Selection::default()`,
    /// `selection.rs:236`), `row_height` = the Body row type × the
    /// density, an owned [`ScrollController`] shared with the composed
    /// `VirtualList`, no accessibility role/name.
    ///
    /// The template is a constructor argument (there is no separate template
    /// builder), so the row widget type `W` is inferred here. [`list_view`] is
    /// the same constructor as a free function.
    pub fn new(
        model: M,
        item_template: impl Fn(&M::Item, ReadSignal<openapp_widget::ItemState>) -> W + 'static,
    ) -> Self {
        let selection = Signal::new(Selection::default());
        let cursor = crate::row_keys::selection_cursor(&selection);
        let controller = ScrollController::new();
        let inner = VirtualList::new(model, item_template).scroll(controller.clone());
        let model = inner.model_handle();
        let keys: KeySource<usize> =
            Rc::new(move || Rc::new(PositionKeys(model.len())) as Rc<dyn RowKeys<usize>>);
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            row_enabled: None,
            inner,
            selection: selection.into(),
            keys,
            retain_rows: false,
            cursor,
            controller,
            mounted: std::cell::Cell::new(None),
            layout_bounds: openapp_widget::GeometryBounds::default(),
            ax: openapp_widget::AxDecl::default(),
            slots: StyleSlots::default(),
            is_disabled: openapp_widget::MaybeSignal::value(false),
            items: openapp_widget::ItemPointerState::new(),
            rows: openapp_widget::ItemRows::with_focus_tracking(None),
            activated: Rc::new(crate::lazy_event::LazyEvent::default()),
            heights: None,
            anchor_axis: std::cell::RefCell::new(None),
            anchor_order: std::cell::RefCell::new(None),
            pending_anchor: std::cell::Cell::new(None),
        }
    }
    /// Live per-key templates retain native children across content revisions.
    /// Bind a stable selection/key before mounting if records may move.
    pub fn new_live(
        model: M,
        template: impl Fn(ReadSignal<Option<M::Item>>, ReadSignal<openapp_widget::ItemState>) -> W
            + 'static,
    ) -> Self {
        let mut view = Self::new(model, |_, _| {
            unreachable!("live template owns row construction")
        });
        view.inner = view.inner.live(template);
        view
    }
}

/// Free constructor for [`ListView`], the same as [`ListView::new`]: the
/// model and the per-row template, passed together so the row widget type
/// infers.
///
/// `list_view(model, item_template)` builds a virtualized, selectable,
/// scroll-into-view list over any [`ListModel`] with a per-row template.
pub fn list_view<M, W>(
    model: M,
    item_template: impl Fn(&M::Item, ReadSignal<openapp_widget::ItemState>) -> W + 'static,
) -> ListView<M, W>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    ListView::new(model, item_template)
}

// ─────────────────────────────────────────────────────────────────────────
// Renderable
// ─────────────────────────────────────────────────────────────────────────

impl<M, W, K> Renderable for ListView<M, W, K>
where
    K: Clone + Eq + Hash + Send + Sync + 'static,
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let row_h = self.inner.row_pitch();
        if row_h <= 0.0 {
            return;
        }

        // ── The list's surfaces (styleable-adoption family 4) ──────────────
        // ONE slot stack resolved per surface through the shared item
        // resolver: the list's BOX (stock: no fill — the host's ground shows
        // through), the row under the pointer (a wash, R1), the selected rows
        // (card `w3-03`: the accent pair while the list holds focus, the quiet
        // pair otherwise). The same decision shapes each row's content ink.
        let pointer = self.items.peek();
        let psr = crate::pseudo_state_paint::over_items(
            crate::pseudo_state_paint::read_pseudo_state(ctx),
            &pointer,
        );
        let (sel, looks) = self.row_looks(
            &ctx.theme,
            ctx.app_theme(),
            psr,
            openapp_style::GroundRole::Background,
        );
        let keys = (self.keys)();
        let hovered = pointer.hovered.as_ref().and_then(|key| keys.position(key));
        let selected = |i: usize| crate::row_keys::row_selected(&*keys, &sel, i);
        // A hovered row that is SELECTED is washed on its selection ground
        // (the layer takes its ground's ink).
        let over_selection = hovered.filter(|i| selected(*i)).and_then(|_| {
            let ground = openapp_style::defaults::selection_ground(psr.focused());
            self.row_looks(&ctx.theme, ctx.app_theme(), psr, ground)
                .1
                .pointer
        });
        let app = ctx.app_theme();
        let box_surface = openapp_widget::ResolvedSurface::of(&looks.base, app);
        let box_radius = looks.base.corner_radius;
        let row_radius = looks.selected.corner_radius;
        openapp_widget::paint_resolved_surface(ctx, bounds, box_radius, &box_surface);

        // Clamp the visible window to the LIVE model length so a STALE index
        // that outlives a shrunken model does not paint a floating band past
        // the model's end (the same clamp the sibling virtualizers apply —
        // `virtual_list/widget.rs` + `table_view.rs`): `last_visible.min(len)`
        // makes `i < len` hold for every loop index; a `first_visible >= len`
        // window collapses the range to empty.
        let range = self.inner.visible_row_range(bounds.size.height);
        // The row band comes from the inner virtualizer's row-geometry SSOT
        // (`VirtualList::row_widget_rect`) — the SAME expression that places
        // the row content AND that the AX item nodes publish as their rect —
        // so the band, the row and the a11y frame are one geometry.
        let band = |i: usize| {
            let local = self.inner.row_widget_rect(i, bounds.size.width);
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(
                    bounds.origin.x + local.origin.x,
                    bounds.origin.y + local.origin.y,
                ),
                size: local.size,
            }
        };
        // w5-104 — the row bands are scrolled content: cut to the declared
        // body through the one door.
        let active = pointer.active.as_ref().and_then(|key| keys.position(key));
        // A hovered row that is selected takes the over-selection pointer look
        // (`over_selection` is only resolved when the hovered row is selected).
        let over_selected = over_selection.map(|look| {
            let mut surfaces = looks.clone();
            surfaces.pointer = Some(look);
            surfaces
        });
        ctx.scrolled(&self.controller, bounds, |ctx| {
            // Reverting the selected bands is the AP#18 arm that re-REDs the
            // B-LV-1 pixel backstop (the selection no longer reaches PAINT).
            // The item door paints each row's surface (card `w6-05a`): the
            // selected band, then the pointer wash OVER it (a pointer state
            // outranks `selected`); the row content is the inner list's pass.
            for i in range.clone() {
                let state = openapp_widget::ItemState::default()
                    .with_hovered(hovered == Some(i))
                    .with_active(active == Some(i))
                    .with_selected(!sel.is_empty() && selected(i));
                if state == openapp_widget::ItemState::default() {
                    continue;
                }
                openapp_widget::paint_item(
                    ctx,
                    band(i),
                    row_radius,
                    state,
                    over_selected
                        .as_ref()
                        .filter(|_| state.selected)
                        .unwrap_or(&looks),
                    |_| {},
                );
            }
        });

        // w6-05b2-i — the row content is this node's MOUNTED rows, painted
        // by the runtime over these bands (each inks itself from the inks
        // `prepare_geometry` publishes); the focus ring goes over them
        // (`paint_over_children`).
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Widget — event handling
// ─────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────
// Widget
// ─────────────────────────────────────────────────────────────────────────

/// styleable-adoption family 4 — the list's one style storage, per surface
/// (through [`openapp_widget::ItemSurfaces`]): the base slot is the list's BOX
/// (fill, border, radius; as `color` the rows' ink), `hover` / `active` wash
/// the ONE row under the pointer, `selected` is the selected rows' look (fill
/// and content ink, over the focused / quiet stock pair), `focus` rings the
/// box, `disabled` is the one dim (a single row: [`ListView::row_enabled`],
/// at the same token). Rejected: `padding` (rows are full-bleed; nothing
/// reads an inset) and `shadow` (the list casts none).
impl<M, W, K> Styleable for ListView<M, W, K>
where
    K: Clone + Eq + Hash + Send + Sync + 'static,
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        // Active is supported: the runtime's ACTIVE_WITHIN publication
        // reaches this host while mounted content holds the leaf bit.
        !matches!(target, StyleTarget::Padding | StyleTarget::Shadow)
    }
}

impl<M, W, K> openapp_widget::Sizable for ListView<M, W, K>
where
    K: Clone + Eq + Hash + Send + Sync + 'static,
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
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
impl<M, W, K> openapp_widget::Accessible for ListView<M, W, K>
where
    K: Clone + Eq + Hash + Send + Sync + 'static,
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<M, W, K> ListView<M, W, K>
where
    K: Clone + Eq + Hash + Send + Sync + 'static,
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    fn apply_ax_item(&self, key: u64, action: openapp_a11y::AxItemAction) {
        let keys = (self.keys)();
        crate::row_keys::dispatch_ax_row(
            &*keys,
            key,
            action,
            |row| self.row_is_enabled(row),
            |key| {
                crate::row_keys::click_row(
                    &self.selection,
                    key,
                    openapp_platform::Modifiers::NONE,
                    keys.clone(),
                )
            },
            |row| self.scroll_to_index(row),
        );
    }
}

impl<M, W, K> Widget for ListView<M, W, K>
where
    K: Clone + Eq + Hash + Send + Sync + 'static,
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(key) = target else {
            return openapp_widget::AxActionTable::default();
        };
        let table = openapp_widget::AxActionTable::default()
            .click(move |_ctx| self.apply_ax_item(key, openapp_a11y::AxItemAction::Click));
        table
            .reveal(move |_ctx| self.apply_ax_item(key, openapp_a11y::AxItemAction::ScrollIntoView))
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(
            openapp_widget::GeometryMount::bounds(&self.layout_bounds).and(
                self.inner
                    .geometry()
                    .expect("ListView inner geometry declaration"),
            ),
        )
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Card `w5-24`: a key the model no longer has drops out of the
        // selection (no other row takes its place).
        let keys = (self.keys)();
        crate::row_keys::retain_live(&self.selection, &keys);
        let previous = self
            .selection
            .peek()
            .current()
            .and_then(|key| keys.position(key));
        self.inner.prepare_row_pitch(ctx.theme);
        // w6-05b2-i — the rows' inks: the SAME decision (card `w3-03`, family
        // 4) the bands paint from, published once for every mounted row.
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
        let next = self
            .cursor
            .reconcile(&*keys, false, |index| self.row_is_enabled(index));
        if next != previous {
            if let Some(index) = next {
                self.scroll_to_index(index);
            }
        }
        let _ = bounds;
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
    // states the list paints with, for the runtime's layer. A pointer rung's
    // BACKGROUND is the hovered row's; its OPACITY is the node's.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        // w6-05b2-i — the rows are children: the pointer over a row's content
        // is hover-WITHIN the list (the content owns the leaf `:hover` bit).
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

    /// This viewport's wheel and gesture latch are the
    /// runtime's (`EdgePolicy::Chain`: at an edge the wheel goes on to the
    /// enclosing viewport), and so are its extents: the bounds, the rows.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // w6-05b2-i — the band's rows mount under this node.
        self.rows.bind(mount);
        mount.scroll_viewport(
            openapp_widget::ScrollViewport::new(
                &self.controller,
                openapp_widget::ScrollAxes::Vertical,
                openapp_widget::EdgePolicy::Chain,
            )
            // w6-05b2-i — the rows are this node's children, laid out
            // offset-free; the runtime translates and clips them.
            .children()
            .extent(|list: &Self, ctx, bounds| list.inner.scroll_extent(ctx.theme, bounds))
            .anchor_to(|list: &Self| list.pending_anchor.take())
            // w5-14c — the runtime paints this viewport's bar and owns its drag.
            .scrollbar(
                openapp_widget::ScrollbarKind::Interactive,
                openapp_widget::ScrollbarMode::Auto,
            ),
        );
        self.mounted.set(Some(mount.mounted_node()));
        // w6-05a — this list is its rows' item host (its inner `VirtualList`
        // is no node and declares none): the runtime resolves the enabled row
        // under the pointer and writes `items`.
        mount.item_host(
            openapp_widget::ItemHost::new(
                &self.items,
                |list: &Self| (list.keys)(),
                |list: &Self, bounds| list.inner.item_geometry(bounds),
            )
            .enabled(|list: &Self, key: &K| {
                (list.keys)()
                    .position(key)
                    .is_some_and(|row| list.row_is_enabled(row))
            }),
        );
    }

    fn capture(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown {
            button: MouseButton::Left,
            modifiers,
            ..
        } = event
        {
            self.select_pressed_row(*modifiers);
        }
        EventResult::Ignored
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // A disabled list takes no input (the Radio / Checkbox gate).
        if self.is_disabled.get() {
            return EventResult::Ignored;
        }
        match event {
            UiEvent::MouseDown {
                button: MouseButton::Left,
                modifiers,
                click_count,
                ..
            } => {
                // Target-only fallback for the host's own row background.
                // A descendant's press was already selected during capture.
                let selected = ctx.bubbled_from().is_none() && self.select_pressed_row(*modifiers);
                if *click_count == 2 {
                    if let Some(key) = self.items.peek().hovered {
                        self.activated.fire(key);
                    }
                    return EventResult::Handled;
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
                // A real editor/control receives its own arrows and activation.
                if ctx.bubbled_from().is_some() {
                    if matches!(key, openapp_platform::Key::Escape) {
                        if let Some(id) = ctx.widget_id() {
                            ctx.apply_submit_focus(openapp_widget::SubmitFocus::To(id));
                        }
                        return EventResult::Handled;
                    }
                    return EventResult::Ignored;
                }
                let keys = (self.keys)();
                if matches!(key, openapp_platform::Key::Character(v) if v.eq_ignore_ascii_case("a"))
                    && modifiers.is_accelerator_chord(crate::editor::caret_edit::nav_platform())
                {
                    crate::row_keys::select_all_rows(&self.selection, keys, |i| {
                        self.row_is_enabled(i)
                    });
                    return EventResult::Handled;
                }
                if matches!(key, openapp_platform::Key::Enter) {
                    if let Some(key) = self.selection.peek().current().cloned() {
                        if !*repeat && keys.position(&key).is_some_and(|i| self.row_is_enabled(i)) {
                            self.activated.fire(key);
                        }
                    }
                    return EventResult::Handled;
                }
                if matches!(key, openapp_platform::Key::Space) {
                    if let Some(key) = self.selection.peek().current().cloned() {
                        if !*repeat && keys.position(&key).is_some_and(|i| self.row_is_enabled(i)) {
                            // Space toggles the current row: the accelerator
                            // click of the one row-click routine.
                            crate::row_keys::click_row(
                                self.selection.clone(),
                                key,
                                openapp_platform::Modifiers::ACCELERATOR,
                                keys.clone(),
                            );
                        }
                    }
                    return EventResult::Handled;
                }
                let (selection, order) = (self.selection.clone(), keys.clone());
                let enabled = self.enabled_rows();
                let modifiers = *modifiers;
                let focus_only = self.inner.tiles.is_some()
                    && modifiers.is_accelerator_chord(crate::editor::caret_edit::nav_platform())
                    && matches!(
                        key,
                        openapp_platform::Key::ArrowLeft
                            | openapp_platform::Key::ArrowRight
                            | openapp_platform::Key::ArrowUp
                            | openapp_platform::Key::ArrowDown
                    );
                let cursor = self.cursor.with_publish(move |next| {
                    if let Some(key) = next {
                        if modifiers.shift {
                            let rows = crate::row_keys::ClickOrder::new(
                                &selection,
                                &key,
                                modifiers,
                                order.clone(),
                                enabled.as_deref(),
                            );
                            crate::row_keys::click_row(&selection, key, modifiers, rows);
                        } else if focus_only {
                            selection.update_if_changed(|s| s.set_current(Some(key)));
                        } else {
                            selection.update_if_changed(|s| s.select_only(key));
                        }
                    }
                });
                let measured_page = self
                    .selection
                    .peek()
                    .current()
                    .and_then(|key| keys.position(key))
                    .and_then(|i| self.inner.page_target(key, i));
                if self.inner.tiles.is_some() || measured_page.is_some() {
                    let packing = self.inner.packing(0.0).unwrap();
                    if let Some(target) = measured_page.or_else(|| {
                        crate::collection_view::spatial_target(
                            key,
                            modifiers,
                            self.inner.is_rtl(),
                            self.selection
                                .peek()
                                .current()
                                .and_then(|k| keys.position(k)),
                            keys.len(),
                            packing.columns,
                            crate::row_cursor::page_size(
                                self.controller.viewport_size_signal().peek().height,
                                packing.rows.extent_of(0),
                            ),
                        )
                    }) {
                        if let Some(i) =
                            cursor.at_position(&*keys, target, |i| self.row_is_enabled(i))
                        {
                            self.scroll_to_index(i);
                        }
                        return EventResult::Handled;
                    }
                    return EventResult::Ignored;
                }
                let Some(navigation) = crate::row_cursor::RowNavigation::for_key(key, modifiers)
                else {
                    return EventResult::Ignored;
                };
                let keys = (self.keys)();
                let row_h = self.inner.row_content_rect(0, 0.0).size.height;
                navigation
                    .advance(
                        &cursor,
                        &*keys,
                        crate::row_cursor::RowPage {
                            viewport_height: self.controller.viewport_size_signal().peek().height,
                            pitch: Some(row_h),
                        },
                        |index| self.row_is_enabled(index),
                        |index| self.scroll_to_index(index),
                    )
                    .event_result()
            }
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

    /// The band's MOUNTED rows.
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.rows.children(out);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.rows.forget(id);
    }

    /// focus-outline — the resolved `focus` rung's ring, drawn just INSIDE the
    /// full-bleed list on top of its rows (a sidebar / scroll viewport would
    /// clip an outside ring), through the one painter, over the mounted rows.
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

    /// The band's mounted rows place out of flow; the list's
    /// own box is its measured content extent.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Measured,
            Vec::new(),
        ))
    }

    /// No child floor: the list's box is its own measured
    /// content extent ([`openapp_widget::OwnSize::Measured`]), which is its
    /// floor, and the rows it places never size it (the row-commit step pins
    /// the host's rect).
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }

    /// The list's layout asks for its band by row KEY
    /// (re-running only when the band changes, through the inner band gate)
    /// and places each mounted row on its content-space band.
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.inner.direction(direction);
        self.inner.prepare_width(own_solved_size.width);
        let _ = self.inner.band_gate();
        self.inner.prepare_row_pitch(cascade);
        let keys = (self.keys)();
        let revision = self.inner.model_handle().reactivity().revision();
        if let Some(core) = &self.heights {
            let packing = self.inner.packing(own_solved_size.width).unwrap();
            core.prepare(
                &*keys,
                self.rows.natural_heights(),
                packing.columns,
                packing.extent().width,
                self.inner.tiles.map_or(0.0, |t| t.gap),
                cascade,
                revision,
            );
        }
        let packing = self.inner.packing(own_solved_size.width);
        let (columns, axis) = packing.as_ref().map_or_else(
            || {
                (
                    1,
                    std::sync::Arc::new(openapp_grid::engine::AxisMetrics::new(
                        keys.len(),
                        self.inner.row_pitch(),
                    )),
                )
            },
            |p| (p.columns, p.rows.clone()),
        );
        let previous_order = self.anchor_order.replace(Some(keys.clone()));
        let previous_axis = self.anchor_axis.replace(Some((columns, axis.clone())));
        if let Some((old_columns, old_axis)) = previous_axis {
            let offset = self
                .pending_anchor
                .get()
                .unwrap_or_else(|| self.controller.offset_signal().peek());
            let row = old_axis
                .index_at(offset.y)
                .min(old_axis.count().saturating_sub(1));
            let first = row.saturating_mul(old_columns);
            let key = previous_order.as_ref().and_then(|old| old.key_at(first));
            let resolved = key.as_ref().and_then(|key| keys.position(key));
            let reflow = old_columns != columns;
            // A snapshot-template list resting at its top stays at its top:
            // rows inserted above the first one appear, and the rows under
            // the pointer move down with their keys. A scrolled list holds
            // its first visible row in place, and so does a live-template
            // list even at its top (a feed that loads earlier records keeps
            // the reading position).
            let at_top = offset.y <= 0.5 && !self.inner.is_live();
            if reflow || (resolved.is_some() && !at_top) {
                let index = resolved.unwrap_or_else(|| first.min(keys.len().saturating_sub(1)));
                let inset = (offset.y - old_axis.offset_of(row)).max(0.0);
                let y =
                    axis.offset_of(index / columns) + inset.min(axis.extent_of(index / columns));
                if (y - offset.y).abs() > 0.5 {
                    self.pending_anchor
                        .set(Some(openapp_geo::space::Point::new(offset.x, y)));
                }
            }
        }
        let mut band: Vec<K> = self
            .inner
            .band_positions_at(own_solved_size.height, self.pending_anchor.get())
            .into_iter()
            .filter_map(|position| keys.key_at(position))
            .collect();
        if self.inner.is_live() {
            for key in self.rows.focused_keys() {
                if keys.position(&key).is_some() && !band.contains(&key) {
                    band.push(key);
                }
            }
        }
        let (pointer, selection, source) = (
            self.items.clone(),
            self.selection.clone(),
            Rc::clone(&self.keys),
        );
        let (model, enabled) = (self.inner.model_handle(), self.row_enabled.clone());
        let state: openapp_widget::RowState<K> = Rc::new(move |key: &K| {
            let (hovered, active) = pointer.pointer_signal().get().of(key);
            let keys = source();
            let position = keys.position(key);
            let selection = selection.get();
            openapp_widget::ItemState::default()
                .with_hovered(hovered)
                .with_active(active)
                .with_selected(
                    position.is_some_and(|p| crate::row_keys::row_selected(&*keys, &selection, p)),
                )
                .with_disabled(position.is_some_and(|p| {
                    enabled
                        .as_ref()
                        .is_some_and(|enabled| !model.item(p).is_some_and(|item| enabled(&item)))
                }))
        });
        let source = Rc::clone(&self.keys);
        self.rows.want(
            band,
            {
                let revision = self.inner.content_gate();
                (!self.retain_rows).then_some(revision)
            },
            &state,
            &self
                .inner
                .row_template(move |key: &K| source().position(key)),
        );
        let width = own_solved_size.width;
        Some(openapp_widget::StructuralPlacement::new(
            self.rows.placements(|key| {
                keys.position(key)
                    .map(|p| self.inner.row_placement(p, width))
            }),
        ))
    }

    fn type_name(&self) -> &'static str {
        if self.inner.tiles.is_some() {
            "CollectionView"
        } else {
            "ListView"
        }
    }

    /// The fill-width diagnostic of the composed list (the
    /// ListView is the node; its inner list is not).
    fn commit_layout_side_effect(
        &self,
        committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.inner
            .note_committed_width("ListView", committed_rect.size.width);
    }

    /// The connected-tree content-height source — delegated to the composed
    /// `VirtualList`'s `measure_context` (the
    /// measure that feeds `model.len() * row_height`). Without this the leaf
    /// default collapses to `0×0` under a fill container; delegating reuses the
    /// inner's already-correct measure.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.inner.measure_context(ctx)
    }

    /// The list's structural `ListBox` node, published by default; the
    /// declared role / name (`Accessible`) override it. The rows publish as
    /// `ListBoxOption` child nodes through `accessibility_items`; the
    /// container node also carries the live selection audibly.
    ///
    /// **The selection readout (the P1 "selection is inaudible" fix).** The
    /// published node reflects the live [`Selection`] Signal through its `value`
    /// readout ONLY — the container carries no `state.selected` (a11y-airtight
    /// NS-tier: only a per-row item is selected, never the list container).
    /// `value` speaks the selection's
    /// position within the collection (`"Row 4 of 20"`) or, with nothing
    /// selected, the collection size (`"20 items"`) — the `CalendarView`
    /// `name = selected-day` precedent applied to a flat list
    /// (`crate::collection_a11y`). The republish rides the existing
    /// paint-dirty → `ax_dirty_set` chain: [`Renderable::paint`] reads
    /// `self.selection.get()`, so a selection flip repaints AND republishes this
    /// node with the fresh readout (the menu rows-as-arena-children republish
    /// idiom). This method peeks the selection (the paint-side read owns that
    /// edge; the publish walk is tracked, so a `get()`
    /// here would add a second one), mirroring `SelectableRow::accessibility`.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // COMPLIANCE-BY-DEFAULT (container-default flip) — a list is a
        // collection: it publishes its structural `AxRole::ListBox` node BY
        // DEFAULT so an UNNAMED list is still enumerable + operable (its
        // synthetic per-row item nodes realize through this node). The
        // declared role / name (`Accessible`, folded by the runtime)
        // are now PURE OVERRIDES (role/name customization); the opt-OUT is
        // `.accessibility_hidden()` (honored by `accessibility_suppressed`).
        // A structural role carries no name requirement — VoiceOver announces
        // the role + the live selection readout below.
        let role = if self.inner.tiles.is_some() {
            openapp_a11y::AxRole::Generic
        } else {
            openapp_a11y::AxRole::ListBox
        };
        let sel = self.selection.peek();
        let keys = (self.keys)();
        let value = crate::collection_a11y::collection_value(
            sel.len(),
            sel.first().and_then(|key| keys.position(key)),
            self.row_count(),
        );
        // The NS-tier container door: no name, never
        // selected (a per-row property), the readout in `value`.
        Some(crate::collection_a11y::container_node(role, Some(value)))
    }

    /// **container-item-nodes (a11y-airtight) — synthetic per-item children BY
    /// DEFAULT, carrying the live selection.** Delegates the window +
    /// name-from-content build to the composed [`VirtualList`]
    /// (`VirtualList::accessibility_item_collection`), injecting THIS view's
    /// selection verdict so each materialized row's node reflects whether it is
    /// selected — the SAME [`Selection`] `Signal` [`Renderable::paint`] reads
    /// for the overlay wash, so the AX `selected` bit and the painted highlight
    /// can never disagree. A selection flip repaints AND (via the paint-dirty →
    /// `ax_dirty_set` chain) republishes these item nodes with the swapped
    /// `selected` states. `peek` (the paint-side read owns the edge), mirroring
    /// [`Self::accessibility`].
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        if self.inner.tiles.is_some() {
            return None;
        }
        let sel = self.selection.peek();
        let keys = (self.keys)();
        // Card `w5-24`: an item's AX key is its row KEY hashed (the one door,
        // `openapp_widget::ax_item`), so it keeps its node through a reorder.
        Some(self.inner.accessibility_item_collection(&*keys, |i| {
            crate::row_keys::row_selected(&*keys, &sel, i)
        }))
    }
    fn accessibility_grids(&self) -> Vec<(u64, openapp_a11y::AxGrid)> {
        if self.inner.tiles.is_none() {
            return Vec::new();
        }
        let Some(packing) = self.inner.packing(0.0) else {
            return Vec::new();
        };
        let keys = (self.keys)();
        let selection = self.selection.peek();
        let mut items = self
            .inner
            .accessibility_item_collection(&*keys, |i| {
                crate::row_keys::row_selected(&*keys, &selection, i)
            })
            .items;
        for key in self.rows.focused_keys() {
            if let Some(i) = keys.position(&key) {
                let r = self.inner.row_widget_rect(i, packing.extent().width);
                if let Some(item) = openapp_widget::ax_item(
                    &*keys,
                    &key,
                    crate::collection_a11y::item_node(None, selection.contains(&key)),
                    Some([r.origin.x, r.origin.y, r.size.width, r.size.height]),
                ) {
                    if !items.iter().any(|v| v.key == item.key) {
                        items.push(item);
                    }
                }
            }
        }
        let focus = items
            .iter()
            .find(|item| keys.key_at(item.position).as_ref() == selection.current())
            .map(|item| item.key);
        let mut rows = std::collections::BTreeMap::<usize, Vec<openapp_a11y::AxItem>>::new();
        for mut item in items {
            let row = item.position / packing.columns;
            let col = item.position % packing.columns;
            item.node.role = openapp_a11y::AxRole::Cell;
            item.node.state.disabled |= !self.row_is_enabled(item.position);
            item.node.state = item
                .node
                .state
                .with_row_index(row)
                .with_col_index(col)
                .with_position_in_set(col)
                .with_size_of_set(
                    keys.len()
                        .saturating_sub(row.saturating_mul(packing.columns))
                        .min(packing.columns),
                );
            item.position = col;
            rows.entry(row).or_default().push(item);
        }
        let row_count = packing.rows.count();
        let rows = rows
            .into_iter()
            .map(|(index, mut cells)| {
                cells.sort_by_key(|c| c.position);
                let total = keys
                    .len()
                    .saturating_sub(index.saturating_mul(packing.columns))
                    .min(packing.columns);
                let row_focus = focus.filter(|key| cells.iter().any(|cell| cell.key == *key));
                crate::collection_a11y::grid_row_focused(
                    index as u64,
                    Some((index, row_count)),
                    total,
                    cells,
                    row_focus,
                )
            })
            .collect();
        vec![(0, crate::collection_a11y::grid(row_count, rows))]
    }
}
