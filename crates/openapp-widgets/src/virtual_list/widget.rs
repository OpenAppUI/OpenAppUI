//! A bounded virtual list whose model reads participate in the signal graph.
//! Prepared rows, content extent and accessibility use the model's tracked
//! getters. Model publication invalidates subscribed windows through the normal
//! runtime path; the widget owns no model listener or manual wake callback.

#![allow(clippy::type_complexity)]

use std::rc::Rc;

use openapp_geo::space::{Committed, Content, Local, Rect as SpaceRect};
use openapp_geo::{Size, WidgetId};
type Rect = SpaceRect<Committed>;
use openapp_model::ListModel;
use openapp_signals::ReadSignal;
use openapp_widget::{ItemRows, ItemState, PaintCtx, Renderable, RowState, RowTemplate, Widget};

use crate::scroll::ScrollController;

// The same scrollbar reservation feeds packing, banding and row placement.
fn tile_content_width(scroll: &ScrollController, width: f32) -> f32 {
    (width - scroll.vertical_bar_band()).max(1.0)
}

fn packing_of(
    tiles: Option<crate::collection_layout::Tiles>,
    variable: Option<&(
        f32,
        ReadSignal<std::sync::Arc<openapp_grid::engine::AxisMetrics>>,
    )>,
    width: f32,
    count: usize,
) -> Option<crate::collection_layout::Packing> {
    if tiles.is_none() && variable.is_none() {
        return None;
    }
    let mut tiles = tiles.unwrap_or(crate::collection_layout::Tiles {
        width: width.max(1.0),
        height: variable.map_or(32.0, |v| v.0),
        gap: 0.0,
    });
    if let Some((estimate, _)) = variable {
        tiles.height = *estimate;
    }
    let mut packing = tiles.packing(width, count);
    if let Some((_, axis)) = variable {
        let axis = axis.get();
        if axis.count() == packing.rows.count() {
            packing.rows = axis;
        }
    }
    Some(packing)
}

/// The pre-layout row pitch: the stock Body row at the regular
/// density, until layout resolves the cascade's.
fn seed_row_pitch() -> f32 {
    openapp_style::defaults::row_pitch(
        openapp_style::TypeScale::baseline().body,
        &openapp_style::Density::regular(),
    )
}

/// The band gate over `model` scrolled by `scroll` at the
/// row `pitch` (see [`VirtualList`]'s `band` field).
fn band_gate<M: ListModel + 'static>(
    model: &Rc<M>,
    scroll: &ScrollController,
    pitch: &Rc<std::cell::Cell<f32>>,
) -> ReadSignal<std::ops::Range<usize>> {
    let model = Rc::clone(model);
    crate::row_window::gate(move || model.len(), scroll, pitch)
}

/// A virtualized, paint-only list widget over a [`ListModel`]-backed flat
/// sequence.
///
/// ONE widget / ONE Taffy node (`children()` empty — mirrors `Tree<N>`).
/// Tracks model publication through its normal reads and prepares only the
/// visible row window via `item_template`.
///
/// Generic over the model `M: ListModel` and the per-row widget `W: Widget`.
/// `M::Item: Clone + 'static` is the **view-side** consumer bound the
/// `ListModel` trait deliberately omits (`list.rs:108-111`) — it lives here,
/// at the use site, so the trait stays usable by non-`Clone` backings.
///
/// # Builder methods
///
/// - [`virtual_list`] — construct from a model value + a per-row template.
/// - [`VirtualList::row_height`] — fix the per-row height (default: the Body
///   row type × the density).
/// - [`VirtualList::item_width`] — declare an item's width: the list's
///   preferred width when its parent hugs it (without it the
///   list is a FILL — its parent decides).
/// - [`VirtualList::scroll`] — inject a shared [`ScrollController`].
pub struct VirtualList<M, W>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    sizing: openapp_widget::LayoutStyle,
    /// Shared model handle used by prepared row and accessibility queries.
    model: Rc<M>,
    /// The user's per-row composition: `Fn(&M::Item, ReadSignal<ItemState>) ->
    /// W` — the ONE row-template contract: called ONCE per
    /// key while the key is in the band; the item's hover / press / selection
    /// reach the row through its state signal, never by a re-mint.
    template: Rc<dyn Fn(&M::Item, ReadSignal<ItemState>) -> W>,
    live_template: Option<Rc<dyn Fn(ReadSignal<Option<M::Item>>, ReadSignal<ItemState>) -> W>>,
    pub(crate) tiles: Option<crate::collection_layout::Tiles>,
    variable: Option<(
        f32,
        ReadSignal<std::sync::Arc<openapp_grid::engine::AxisMetrics>>,
    )>,
    rtl: std::cell::Cell<bool>,
    tile_width: std::cell::Cell<f32>,
    /// The explicit per-row height ([`VirtualList::row_height`]);
    /// `None`: the Body row type × the density.
    explicit_row_height: Option<f32>,
    /// The declared item width ([`VirtualList::item_width`]),
    /// the list's max-content width; `None`: a FILL list (max-content 0).
    item_width: Option<f32>,
    /// The once-per-state latch of the debug diagnostic a fill
    /// list left 0 wide raises.
    fill_latch: FillWidthLatch,
    /// The pitch the last layout / preparation resolved from the cascade (or
    /// the explicit height) — read by paint, hit and the key steps.
    prepared_row_height: Rc<std::cell::Cell<f32>>,
    /// Viewport scroll offset. `offset.get().y` picks the visible window
    /// (`scroll.rs:97`). Owned by default; inject a shared one via
    /// [`VirtualList::scroll`] (e.g. when a wrapping `ScrollArea` drives it).
    scroll: ScrollController,
    /// When `true`, the list WINDOWS from the shared offset but paints rows at
    /// content-absolute Y (drops the `- oy` self-translate at `paint`), so a
    /// wrapping `ScrollArea` owns the SINGLE runtime translate. Default `false`
    /// = today's self-translate composition (byte-identical). Set via
    /// [`VirtualList::parent_offset_windowing`].
    parent_offset_windowing: bool,
    /// Read-only framework layout bounds shared by interaction and rendering.
    layout_bounds: openapp_widget::GeometryBounds,
    /// The rows mounted for this list's band when the list
    /// is a node (a [`crate::ListView`]'s inner list is not one: the ListView
    /// mounts them).
    rows: ItemRows<usize>,
    /// The BAND GATE: the band of positions, a memo over the
    /// offset, the viewport, the row count and the pitch. It changes only when
    /// a key enters or leaves the band, so the host's layout (which reads it)
    /// re-runs only then: a scroll inside the band lays out nothing.
    band: ReadSignal<std::ops::Range<usize>>,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    /// The rows' pointer state (keyed by position), written by
    /// the runtime: a list that is a node is its rows' item host (a
    /// [`crate::ListView`]'s inner list is not a node and declares none).
    items: openapp_widget::ItemPointerState<usize>,
}

impl<M, W> VirtualList<M, W>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    /// Construct a `VirtualList` over `model` with a per-row `item_template`.
    ///
    /// Defaults: `row_height` = the Body row type × the density, an owned
    /// (zeroed) [`ScrollController`], no subscription installed yet (it is
    /// installed at mount), and no accessibility role/name.
    pub fn new(
        model: M,
        template: impl Fn(&M::Item, ReadSignal<ItemState>) -> W + 'static,
    ) -> Self {
        let model = Rc::new(model);
        let scroll = ScrollController::new();
        let pitch = Rc::new(std::cell::Cell::new(seed_row_pitch()));
        let band = band_gate(&model, &scroll, &pitch);
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            model,
            template: Rc::new(template),
            live_template: None,
            tiles: None,
            variable: None,
            rtl: std::cell::Cell::new(false),
            tile_width: std::cell::Cell::new(0.0),
            explicit_row_height: None,
            item_width: None,
            fill_latch: FillWidthLatch::default(),
            prepared_row_height: pitch,
            scroll,
            parent_offset_windowing: false,
            layout_bounds: openapp_widget::GeometryBounds::default(),
            rows: ItemRows::new(),
            band,
            ax: openapp_widget::AxDecl::default(),
            items: openapp_widget::ItemPointerState::new(),
        }
    }

    pub(crate) fn live(
        mut self,
        template: impl Fn(ReadSignal<Option<M::Item>>, ReadSignal<ItemState>) -> W + 'static,
    ) -> Self {
        self.live_template = Some(Rc::new(template));
        self
    }
    pub(crate) fn is_live(&self) -> bool {
        self.live_template.is_some()
    }
    pub(crate) fn tiled(mut self, tiles: crate::collection_layout::Tiles) -> Self {
        self.tiles = Some(tiles);
        self.rebuild_band();
        self
    }
    pub(crate) fn variable_rows(
        &mut self,
        estimate: f32,
        axis: ReadSignal<std::sync::Arc<openapp_grid::engine::AxisMetrics>>,
    ) {
        self.variable = Some((estimate, axis));
        self.rebuild_band();
    }
    pub(crate) fn is_variable(&self) -> bool {
        self.variable.is_some()
    }
    fn rebuild_band(&mut self) {
        if self.tiles.is_some() || self.variable.is_some() {
            let (model, scroll, tiles, variable) = (
                self.model.clone(),
                self.scroll.clone(),
                self.tiles,
                self.variable.clone(),
            );
            self.band = openapp_signals::derived(move || {
                let size = scroll.viewport_size_signal().get();
                let packing = packing_of(
                    tiles,
                    variable.as_ref(),
                    tile_content_width(&scroll, size.width),
                    model.len(),
                )
                .unwrap();
                packing.band(scroll.offset_signal().get(), size)
            });
        } else {
            self.band = band_gate(&self.model, &self.scroll, &self.prepared_row_height);
        }
    }
    pub(crate) fn packing(&self, width: f32) -> Option<crate::collection_layout::Packing> {
        // A uniform list has no packing: answer before any tracked read, so
        // its walks subscribe to neither the viewport size nor the row count.
        if self.tiles.is_none() && self.variable.is_none() {
            return None;
        }
        let viewport = self.scroll.viewport_size_signal().get().width;
        let prepared = self.tile_width.get();
        let width = if self.variable.is_some() && viewport > 0.0 {
            tile_content_width(&self.scroll, viewport)
        } else if prepared > 0.0 {
            prepared
        } else if viewport > 0.0 {
            tile_content_width(&self.scroll, viewport)
        } else {
            width
        };
        packing_of(self.tiles, self.variable.as_ref(), width, self.model.len())
    }
    pub(crate) fn page_target(&self, key: &openapp_platform::Key, current: usize) -> Option<usize> {
        if !self.is_variable() {
            return None;
        }
        let packing = self.packing(0.0)?;
        let y = packing.rows.offset_of(current / packing.columns);
        let page = self.scroll.viewport_size_signal().peek().height.max(1.0);
        let y = match key {
            openapp_platform::Key::PageUp => (y - page).max(0.0),
            openapp_platform::Key::PageDown => y + page,
            _ => return None,
        };
        let row = packing
            .rows
            .index_at(y)
            .min(packing.rows.count().saturating_sub(1));
        Some(
            row.saturating_mul(packing.columns)
                .saturating_add(current % packing.columns)
                .min(self.model.len().saturating_sub(1)),
        )
    }
    pub(crate) fn prepare_width(&self, width: f32) {
        // Only a packed list reserves the bar's band; a uniform list's layout
        // does not read (or subscribe to) it.
        if self.tiles.is_none() && self.variable.is_none() {
            return;
        }
        self.tile_width.set(tile_content_width(&self.scroll, width));
    }
    pub(crate) fn direction(&self, direction: openapp_geo::LayoutDirection) {
        self.rtl.set(direction == openapp_geo::LayoutDirection::Rtl);
    }
    pub(crate) fn is_rtl(&self) -> bool {
        self.rtl.get()
    }

    /// Fix the per-row height in logical pixels. The explicit height wins; the
    /// density sets the default (the Body row type × the theme's
    /// [`openapp_style::Density`]). Clamped to a minimum of `1.0`
    /// so the window math never divides by zero (mirrors `Tree::row_height`'s
    /// floor).
    pub fn row_height(mut self, h: f32) -> Self {
        let h = openapp_geo::finite_or(h, 1.0).max(1.0);
        self.explicit_row_height = Some(h);
        self.prepared_row_height.set(h);
        self
    }

    /// Declare the width of an item in logical pixels: the
    /// list's max-content width, so a list alone in a HUGGING parent (one that
    /// sizes itself to its content) is this wide. Without it the list is a
    /// FILL: its parent decides its width, and its max-content width is 0 —
    /// a fill list a hugging parent leaves 0 wide is the app's layout error,
    /// reported once in debug as `layout::fill_list_without_width`. The width
    /// is declared, never derived from the mounted rows. Non-finite or negative
    /// → 0.
    pub fn item_width(mut self, width: f32) -> Self {
        self.item_width = Some(openapp_geo::finite_or(width, 0.0).max(0.0));
        self
    }

    /// The debug diagnostic of a FILL list (no
    /// [`Self::item_width`]) committed 0 wide with rows to show: raised once
    /// per such state, re-armed when the list gets a width.
    pub(crate) fn note_committed_width(&self, widget_type: &'static str, width: f32) {
        let no_width = self.item_width.is_none() && width <= 0.0 && self.model.len_untracked() > 0;
        self.fill_latch
            .note(widget_type, no_width, self.model.len_untracked());
    }

    /// Inject a shared [`ScrollController`] — e.g. when a wrapping
    /// `ScrollArea` (or a sibling `ListView`) drives the same viewport
    /// offset. By default the `VirtualList` owns a fresh zeroed controller.
    pub fn scroll(mut self, controller: ScrollController) -> Self {
        self.scroll = controller;
        self.rebuild_band();
        self
    }

    /// Window from the parent `ScrollArea`'s offset WITHOUT self-translating.
    ///
    /// `false` (default) = today's self-translate composition (byte-identical):
    /// the list windows from its (shared) controller offset AND bakes `- oy`
    /// into each row origin.
    ///
    /// `true` = the parent `ScrollArea` owns the SINGLE runtime translate; this
    /// list still selects its visible window from the shared offset
    /// (`first_visible`/`last_visible`) but paints rows at content-absolute Y
    /// (no `- oy`), so a wrapping `ScrollArea` (sharing the same
    /// [`ScrollController`] via [`crate::scroll::ScrollArea`]'s
    /// `with_controller`) applies the one translate. Compose as
    /// `scroll_area(virtual_list(..).scroll(c).parent_offset_windowing(true)).with_controller(c)`
    /// with ONE shared controller `c`. ONE offset, ONE translate.
    pub fn parent_offset_windowing(mut self, enabled: bool) -> Self {
        self.parent_offset_windowing = enabled;
        self
    }

    /// Read the current [`ScrollController`] handle (e.g. a `ListView`
    /// delegate reads it to drive scroll-into-view).
    ///
    /// Named `controller` for parity with the sibling collection widgets
    /// ([`crate::ListView::controller`], [`crate::TableView::controller`]).
    pub fn controller(&self) -> &ScrollController {
        &self.scroll
    }

    /// The number of rows in the backing model. The minimal same-crate
    /// accessor the `ListView` delegate consumes for its keyboard-nav
    /// selection-cursor clamp (a `pub(crate)` seam — the
    /// model is the inner's concern, so `ListView` reads the count through this
    /// rather than re-binding `M: ListModel` machinery).
    pub(crate) fn model_len(&self) -> usize {
        self.model.len()
    }

    /// The shared model handle — what a keyed ListView snapshots its row
    /// keys from.
    pub(crate) fn model_handle(&self) -> Rc<M> {
        Rc::clone(&self.model)
    }

    /// Live row data for the composed ListView's eligibility policy.
    pub(crate) fn model_item(&self, index: usize) -> Option<M::Item> {
        self.model.item(index)
    }

    /// The total content height = `model.len() * row_height` — the full
    /// content extent, so a wrapping `ScrollArea` can size its scrollbar.
    /// This is `Tree`'s `tree_content_height` analogue with `model.len()` in
    /// place of the visible-row count (Tree has no separate viewport;
    /// `VirtualList`'s content can exceed the viewport, which is the point).
    fn content_height(&self) -> f32 {
        if let Some(packing) = self.packing(0.0) {
            return packing.extent().height;
        }
        openapp_layout::rows::FixedRows::new(self.row_pitch()).extent(self.model.len())
    }

    /// The row pitch under `theme`: the explicit height, else
    /// the Body row type × the density (a list's rows are user templates, so
    /// the list declares no row type of its own).
    fn resolve_row_pitch(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        self.explicit_row_height.unwrap_or_else(|| {
            crate::typography::row(
                theme,
                theme.type_scale.body,
                crate::typography::RowType::Declared(None),
            )
            .pitch
        })
    }

    /// Resolve the pitch under `theme` and keep it for paint, hit and keys.
    pub(crate) fn prepare_row_pitch(&self, theme: &openapp_style::ComputedStyle) -> f32 {
        let pitch = self.resolve_row_pitch(theme);
        self.prepared_row_height.set(pitch);
        pitch
    }

    /// **THE row-geometry SSOT** — the WIDGET-LOCAL logical rect of row
    /// `index`, spanning the full `width` of the list box.
    ///
    /// One source, three consumers: [`VirtualList::paint`] (which translates it
    /// by the widget origin to place the transient row widget),
    /// [`crate::ListView`]'s selection wash, and
    /// [`VirtualList::accessibility_item_collection`] (which publishes it as
    /// [`openapp_a11y::AxItem::rect`], the widget-local convention the publish
    /// engine composes with the container's window box). Because the AX rect
    /// and the painted band come out of the SAME expression, an item node can
    /// never claim a frame the row does not occupy.
    ///
    /// Content-space row top is `index * row_height`; the default path
    /// self-translates by `−scroll.y` (the list owns the offset), while
    /// [`VirtualList::parent_offset_windowing`] hands that translate to the
    /// wrapping `ScrollArea` and so paints at content-absolute `y`. The scroll
    /// offset is floored at `0.0` (an over-scroll bounce must not lift row 0
    /// above the box).
    pub(crate) fn row_widget_rect(&self, index: usize, width: f32) -> SpaceRect<Local> {
        let content = self.row_content_rect(index, width);
        // The parent-owned mode leaves scroll in the ancestor CTM. Standalone
        // mode performs its real content -> local translation here, once.
        if self.parent_offset_windowing {
            SpaceRect::new(
                content.origin.x,
                content.origin.y,
                content.size.width,
                content.size.height,
            )
        } else {
            SpaceRect::new(
                content.origin.x + 0.0,
                content.origin.y
                    + -openapp_geo::finitize_length(self.scroll.offset_signal().get().y),
                content.size.width,
                content.size.height,
            )
        }
    }

    pub(crate) fn row_content_rect(&self, index: usize, width: f32) -> SpaceRect<Content> {
        if let Some(packing) = self.packing(width) {
            let g = packing.geometry(
                Rect::new(0.0, 0.0, packing.extent().width, packing.extent().height),
                openapp_geo::space::Point::ZERO,
                self.rtl.get(),
            );
            let r = g.cell_rect(index / packing.columns, index % packing.columns);
            // The packing leaves the bar's band free at the END of the row
            // axis. Under RTL the bar runs along the left edge, so the tiles
            // stand clear of it there: the mirror of the LTR arrangement.
            let band = if self.rtl.get() {
                self.scroll.vertical_bar_band()
            } else {
                0.0
            };
            return SpaceRect::new(r.origin.x + band, r.origin.y, r.size.width, r.size.height);
        }
        openapp_layout::rows::FixedRows::new(self.row_pitch()).rect(index, width)
    }

    pub(crate) fn visible_row_range(&self, bounds_height: f32) -> std::ops::Range<usize> {
        if let Some(packing) = self.packing(0.0) {
            let mut size = self.scroll.viewport_size_signal().get();
            size.height = bounds_height;
            return packing.visible(self.scroll.offset_signal().get(), size);
        }
        let viewport = if self.parent_offset_windowing {
            self.scroll.viewport_size_signal().get().height
        } else {
            bounds_height
        };
        openapp_layout::rows::FixedRows::new(self.row_pitch()).visible(
            self.model.len(),
            self.scroll.offset_signal().get().y,
            viewport,
        )
    }

    pub(crate) fn row_pitch(&self) -> f32 {
        self.prepared_row_height.get()
    }

    /// The host's subscription to the band: a layout that
    /// reads it re-runs exactly when a key enters or leaves the band.
    pub(crate) fn band_gate(&self) -> std::ops::Range<usize> {
        self.band.get()
    }

    /// The host's subscription to its items' content: a
    /// TRACKED read of the model's content channel (the host re-lays out when
    /// an item may have changed under its key), answering the model's
    /// revision — what the rows must have been built from (`ItemRows::want`).
    pub(crate) fn content_gate(&self) -> u64 {
        let revision = crate::row_window::content_revision(self.model.as_ref());
        if self.is_live() {
            0
        } else {
            revision
        }
    }

    /// The positions to mount for a list `own_height` tall:
    /// the visible window widened by the one overscan default, the rows
    /// whose items exist. Untracked offset, viewport and model reads (the host
    /// is subscribed through [`Self::band_gate`], which reads the length).
    pub(crate) fn band_positions(&self, own_height: f32) -> Vec<usize> {
        self.band_positions_at(own_height, None)
    }
    pub(crate) fn band_positions_at(
        &self,
        own_height: f32,
        anchor: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
    ) -> Vec<usize> {
        if self.tiles.is_some() || self.variable.is_some() {
            if let Some(offset) = anchor {
                let viewport = self.scroll.viewport_size_signal().peek();
                let packing = packing_of(
                    self.tiles,
                    self.variable.as_ref(),
                    tile_content_width(&self.scroll, viewport.width),
                    self.model.len_untracked(),
                )
                .unwrap();
                return packing
                    .band(offset, viewport)
                    .filter(|p| self.model.item_untracked(*p).is_some())
                    .collect();
            }
            return self
                .band_gate()
                .filter(|p| self.model.item_untracked(*p).is_some())
                .collect();
        }
        let viewport = if self.parent_offset_windowing {
            self.scroll.viewport_size_signal().peek().height
        } else {
            own_height
        };
        let len = self.model.len_untracked();
        let visible = openapp_layout::rows::FixedRows::new(self.row_pitch()).visible(
            len,
            anchor
                .unwrap_or_else(|| self.scroll.offset_signal().peek())
                .y,
            viewport,
        );
        ItemRows::<usize>::band(visible, len)
            .filter(|p| self.model.item_untracked(*p).is_some())
            .collect()
    }

    /// The row template over this list's model for a host
    /// keyed by `K`: the row of `key` at the position `position` gives it.
    pub(crate) fn row_template<K: Clone + 'static>(
        &self,
        position: impl Fn(&K) -> Option<usize> + 'static,
    ) -> RowTemplate<K> {
        let (model, template) = (Rc::clone(&self.model), Rc::clone(&self.template));
        let live = self.live_template.clone();
        let position = Rc::new(position);
        Rc::new(move |key: &K, state: ReadSignal<ItemState>| {
            if let Some(guard) = position(key).and_then(|i| model.retain_item(i)) {
                openapp_widget::__private::scope_owned_guard(guard);
            }
            if let Some(template) = &live {
                let (model, position) = (model.clone(), position.clone());
                // Read the position once to recover the key's stable projection.
                // The host lookup is live, so moves and refreshes update this
                // read-only per-mounted-item derived without reminting its editor.
                let key = key.clone();
                let value = openapp_signals::derived_with_eq(
                    |_, _| false,
                    move || position(&key).and_then(|p| model.item(p)),
                );
                return template(value, state).into_boxed_widget();
            }
            match position(key).and_then(|p| model.item(p)) {
                Some(item) => template(&item, state).into_boxed_widget(),
                // The item left between the band and the mint: an empty row.
                None => Box::new(crate::spacer::spacer()) as Box<dyn Widget>,
            }
        })
    }

    /// Row `position`'s placement in the host's unscrolled
    /// (content) frame: the content-space row band, the full `width`.
    pub(crate) fn row_placement(
        &self,
        position: usize,
        width: f32,
    ) -> SpaceRect<openapp_geo::space::Visual> {
        let r = self.row_content_rect(position, width);
        SpaceRect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
    }

    /// **container-item-nodes (a11y-airtight)** — the MATERIALIZED-window
    /// [`openapp_a11y::AxItemCollection`] a collection widget publishes via
    /// `Widget::accessibility_items`, shared by both [`VirtualList`] (no
    /// selection) and the [`crate::ListView`] delegate (which injects its
    /// selection verdict through `is_selected`).
    ///
    /// - `total = model.len()` — the honest full size (stamped `size_of_set`).
    /// - The items are EXACTLY the visible window paint materializes
    ///   (`first_visible..last_visible`, from the SAME committed layout bounds +
    ///   scroll offset), so the AX nodes and the painted rows track identically
    ///   and the build is O(window), NOT O(model.len()) — the a11y perf fence
    ///   (a 1,000,000-row list builds ~30 transient rows, only when AX-dirty).
    /// - Each item's `key` AND `position` is its ABSOLUTE model index: the
    ///   [`openapp_model::ListModel`] trait exposes no per-row identity (only
    ///   `len` + `item(index)`), so the absolute index IS the stable key — and
    ///   because these lists are POSITION-keyed (`Selection<usize>` /
    ///   `Option<usize>`), the index is exactly the identity a survivor keeps
    ///   across a scroll (the window shifts, but row 200 stays key 200 — the
    ///   toast lesson: key on identity, never the window SLOT). A model reorder
    ///   (`VecModel::move_item`) re-keys by position, which is consistent with
    ///   the position-keyed selection it also shifts.
    /// - The item carries NO name of its own: the row's MOUNTED content is
    ///   its AX descendants and names it, as a table row's cells do.
    /// - The item RECT is [`VirtualList::row_widget_rect`] — the SAME row
    ///   geometry `paint` places the row widget with — so the published item
    ///   bounds land on the painted band (a frameless item node is skipped by
    ///   the macOS accessibility cursor / Voice Control / the magnifier).
    /// `keys` name each row's AX item through the one door
    /// (`openapp_widget::ax_item`): a keyed host passes its row
    /// keys, so an item keeps its node through a reorder; a host
    /// with no identity passes position keys. A row with no key (not
    /// materialised) has no item.
    pub(crate) fn accessibility_item_collection<K: std::hash::Hash>(
        &self,
        keys: &dyn openapp_widget::RowKeys<K>,
        is_selected: impl Fn(usize) -> bool,
    ) -> openapp_a11y::AxItemCollection {
        let total = self.model.len();

        let bounds = self.layout_bounds.get().unwrap_or_default();
        // The SAME window math as `paint`: floor(oy/h) .. ceil((oy+vh)/h),
        // clamped to `total`. `oy` floored at 0 (mirrors paint + the item geometry).
        let range = self.visible_row_range(bounds.size.height);
        let first_visible = range.start;
        let last_visible = range.end;
        // Has this list actually been painted into a non-empty box? Only then
        // do its rows have on-screen geometry to publish.
        let framed = bounds.size.width > 0.0 && bounds.size.height > 0.0;
        let mut items = Vec::new();
        if first_visible < total {
            for i in first_visible..last_visible {
                // A not-yet-materialized async row (`item` = `None`) is skipped
                // — no node until its data exists (the same guard paint uses).
                if let (Some(_), Some(key)) = (self.model.item(i), keys.key_at(i)) {
                    // w6-05b2-ii — no detached template build for a name: the
                    // mounted row's content names the item.
                    let name: Option<String> = None;
                    items.extend(openapp_widget::ax_item(
                        keys,
                        &key,
                        crate::collection_a11y::item_node(name, is_selected(i)),
                        // The row's own frame, from the SAME `row_widget_rect`
                        // SSOT paint places the row widget with — so the item
                        // node's published bounds land exactly on the painted
                        // band (a frameless item is skipped by the macOS
                        // accessibility cursor). A DEGENERATE cached box (no
                        // paint yet) publishes honestly frameless rather than
                        // claiming a zero-width frame.
                        framed.then(|| {
                            let r = self.row_widget_rect(i, bounds.size.width);
                            [r.origin.x, r.origin.y, r.size.width, r.size.height]
                        }),
                    ));
                }
            }
        }
        openapp_widget::ax_items(keys, items)
    }

    /// The rows' item geometry at the committed `bounds`: row
    /// 0's top out of the row-geometry SSOT ([`Self::row_widget_rect`], so the
    /// hit and the painted band are one expression) and the row pitch.
    pub(crate) fn item_geometry(&self, bounds: Rect) -> openapp_widget::ItemGeometry {
        if let Some(packing) = self.packing(bounds.size.width) {
            return openapp_widget::ItemGeometry::Grid(packing.geometry(
                bounds,
                if self.parent_offset_windowing {
                    openapp_geo::space::Point::ZERO
                } else {
                    self.scroll.offset_signal().get()
                },
                self.rtl.get(),
            ));
        }
        let row0 = self.row_widget_rect(0, bounds.size.width);
        openapp_widget::ItemGeometry::uniform(bounds.origin.y + row0.origin.y, row0.size.height)
    }

    /// The rows' keys: their positions over the LIVE model
    /// length (a row past a shrunken tail is no key).
    fn item_keys(&self) -> Rc<dyn openapp_widget::RowKeys<usize>> {
        Rc::new(crate::row_keys::PositionKeys(self.model.len()))
    }

    /// Test-support: the row the item host's keys and geometry (what the
    /// runtime resolves the pointer through) put under the window-local `y`
    /// at the committed bounds — the direct-drive reach of the witnesses the
    /// retired `row_at` helper served. Loud when the list was never prepared.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn item_at_for_test(&self, y: f32) -> Option<usize> {
        let bounds = self.layout_bounds.require_prepared();
        if y < bounds.origin.y {
            return None;
        }
        let position = self
            .item_geometry(bounds)
            .position_at(openapp_geo::space::Point::new(bounds.origin.x, y))?;
        self.item_keys().key_at(position)
    }
}

/// Free constructor for [`VirtualList`]. Mirrors the workspace
/// `fn tree(model) -> Tree<N>` / `fn checkbox(...) -> Checkbox` convention.
///
/// `virtual_list(model, item_template)` builds a paint-only virtualized list
/// over any [`ListModel`] with a per-row template — the documented
/// `virtual_list(model, item_template)` surface.
pub fn virtual_list<M, W>(
    model: M,
    item_template: impl Fn(&M::Item, ReadSignal<ItemState>) -> W + 'static,
) -> VirtualList<M, W>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    VirtualList::new(model, item_template)
}

// ─────────────────────────────────────────────────────────────────────────
// Renderable
// ─────────────────────────────────────────────────────────────────────────

impl<M, W> VirtualList<M, W>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    /// The stock pointer surface under the row the pointer is
    /// over (or holds a press on), through the one item door, cut like the
    /// rows (`scroll`: see [`Self::paint_rows`]). A list hosted by a
    /// [`crate::ListView`] never paints this: the host paints its items.
    fn paint_pointer_item(
        &self,
        ctx: &mut PaintCtx<'_>,
        scroll: Option<&ScrollController>,
        bounds: Rect,
    ) {
        let pointer = self.items.peek();
        let Some(row) = pointer.hovered.or(pointer.active) else {
            return;
        };
        let psr = crate::pseudo_state_paint::over_items(
            crate::pseudo_state_paint::read_pseudo_state(ctx),
            &pointer,
        );
        let looks = openapp_widget::ItemSurfaces::resolve(
            &ctx.theme,
            &openapp_style::StyleSlots::default(),
            &openapp_style::defaults::collection_slots(
                ctx.app_theme(),
                psr.focused(),
                openapp_style::GroundRole::Background,
            ),
            openapp_style::AccessibilityPreferences::default(),
            openapp_style::PseudoStates::new()
                .with_hover(psr.hovered())
                .with_focus(psr.focused())
                .with_focus_visible(psr.focus_ring())
                .with_active(psr.active())
                .with_disabled(psr.disabled()),
        );
        let local = self.row_widget_rect(row, bounds.size.width);
        let band = crate::prepared_paint::rect(
            ctx,
            &self.layout_bounds,
            self.layout_bounds.is_bound(),
            local,
        );
        let (hovered, active) = pointer.of(&row);
        let state = openapp_widget::ItemState::default()
            .with_hovered(hovered)
            .with_active(active);
        let radius = looks.selected.corner_radius;
        let item = |ctx: &mut PaintCtx<'_>| {
            openapp_widget::paint_item(ctx, band, radius, state, &looks, |_| {})
        };
        match scroll {
            Some(scroll) => ctx.scrolled(scroll, bounds, item),
            None => {
                ctx.painter.save();
                ctx.painter.clip_rect(bounds);
                item(ctx);
                ctx.painter.restore();
            }
        }
    }

    /// The rows' extent for `bounds` — a standalone list's declared content
    /// extent; zero rows for a non-positive row height.
    pub(crate) fn scroll_extent(&self, theme: &openapp_style::ComputedStyle, bounds: Rect) -> Size {
        if self.variable.is_some() {
            return self.packing(bounds.size.width).unwrap().extent();
        }
        if let Some(tiles) = self.tiles {
            return tiles.packing(bounds.size.width, self.model.len()).extent();
        }
        let pitch = self.prepare_row_pitch(theme);
        let rows = if pitch > 0.0 { self.model.len() } else { 0 };
        Size {
            width: bounds.size.width,
            height: openapp_layout::rows::FixedRows::new(pitch.max(0.0)).extent(rows),
        }
    }
}

impl<M, W> Renderable for VirtualList<M, W>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let declared = (!self.parent_offset_windowing).then_some(&self.scroll);
        self.paint_pointer_item(ctx, declared, bounds);
        // w6-05b2-i — the rows are this node's children, painted by the
        // runtime over this; the focus ring goes over them (`paint_over_children`).
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Widget — event handling
// ─────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────
// Widget
// ─────────────────────────────────────────────────────────────────────────

impl<M, W> openapp_widget::Sizable for VirtualList<M, W>
where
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
impl<M, W> openapp_widget::Accessible for VirtualList<M, W>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<M, W> Widget for VirtualList<M, W>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.layout_bounds))
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.prepare_row_pitch(ctx.theme);
    }

    /// The stock keyboard focus ring, mirrored INSIDE the self-bounded
    /// list (a scroll viewport would clip an outside ring), over the rows (the
    /// node's children), through the one painter.
    fn paint_over_children(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let (ring, _) = crate::pseudo_state_paint::default_focus_ring(psr, ctx.app_theme());
        openapp_widget::paint_outline_ring(ctx, bounds, 0.0, ring.inside());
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

    /// The list's layout asks for its band (through the
    /// band gate it re-runs only when the band changes) and places each
    /// mounted row on its content-space row band.
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.direction(direction);
        let _ = self.band_gate();
        self.prepare_row_pitch(cascade);
        let band = self.band_positions(own_solved_size.height);
        let pointer = self.items.clone();
        let state: RowState<usize> = Rc::new(move |position: &usize| {
            let (hovered, active) = pointer.pointer_signal().get().of(position);
            ItemState::default()
                .with_hovered(hovered)
                .with_active(active)
        });
        self.rows.want(
            band,
            Some(self.content_gate()),
            &state,
            &self.row_template(|position: &usize| Some(*position)),
        );
        let width = own_solved_size.width;
        Some(openapp_widget::StructuralPlacement::new(
            self.rows
                .placements(|position| Some(self.row_placement(*position, width))),
        ))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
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

    fn commit_layout_side_effect(
        &self,
        committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.note_committed_width("VirtualList", committed_rect.size.width);
    }

    fn type_name(&self) -> &'static str {
        "VirtualList"
    }

    /// A STANDALONE list's wheel and gesture latch are the runtime's
    /// (`EdgePolicy::Chain`), the SAME step [`crate::ListView`] and
    /// [`crate::TableView`] declare; the clamp window is the metrics
    /// preparation commits (see the paint body). A windowed list's offset and
    /// wheel belong to the wrapping [`crate::scroll::ScrollArea`], so it
    /// declares nothing and the wheel bubbles there.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // w6-05b2-i — the band's rows mount under this node.
        self.rows.bind(mount);
        if !self.parent_offset_windowing {
            mount.scroll_viewport(
                openapp_widget::ScrollViewport::new(
                    &self.scroll,
                    openapp_widget::ScrollAxes::Vertical,
                    openapp_widget::EdgePolicy::Chain,
                )
                // w6-05b2-i — the rows are this node's children, laid out
                // offset-free; the runtime translates and clips them.
                .children()
                .extent(|list: &Self, ctx, bounds| list.scroll_extent(ctx.theme, bounds))
                // w5-14c — the runtime paints this viewport's bar and owns
                // its drag.
                .scrollbar(
                    openapp_widget::ScrollbarKind::Interactive,
                    openapp_widget::ScrollbarMode::Auto,
                )
                // w7-15b — the engine's keys: PageUp / PageDown / Home /
                // End, and the arrows by one row (the list is a Tab stop).
                .arrow_step(|list: &Self| list.row_pitch()),
            );
        }
        // w6-05a — a list that is a node (standalone or windowed) is its rows'
        // item host; the runtime writes `items`.
        mount.item_host(openapp_widget::ItemHost::new(
            &self.items,
            |list: &Self| list.item_keys(),
            |list: &Self, bounds| list.item_geometry(bounds),
        ));
    }

    /// A self-bounded list is a Tab stop (its keys scroll it; see
    /// [`Widget::handle`]). A windowed one is scrolled by its viewport.
    fn is_focusable(&self) -> bool {
        !self.parent_offset_windowing
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// **The connected-tree content-height source (mirrors `Tree<N>`,
    /// `tree/widget.rs:901`).** `VirtualList::layout` returns a
    /// width-dependent, state-derived size (`Size { c.max.width,
    /// model.len() * row_height }`) — structurally identical to `Tree<N>`. The
    /// connected per-window `ShadowTree` built
    /// from `taffy_style_contribution` / `measure_context` is the SOLE authoritative
    /// layout source for connected widgets (`runtime.rs` — `Runtime::layout`
    /// no longer calls `Renderable::layout` for connected widgets). Without
    /// this override the widget falls to the leaf default `None` — a
    /// captured-`Length` leaf with no measure context — which collapses to
    /// `0×0` when placed by a fill / direct-rect container, silently zeroing
    /// the content extent a wrapping `ScrollArea` needs to size its scrollbar
    /// (and producing a `0`-height paint bounds → no rows painted).
    ///
    /// So this reproduces `Size { width.unwrap_or(0).max(0), content_height() }`
    /// — `content_height() = model.len() * row_height` (the FULL content
    /// extent; `measure_context` feeds the same height the
    /// shadow measure sources). `None` (max-content) reports width `0` (a fill
    /// list has no preferred max-content width). The height is computed eagerly
    /// (the closure captures the value, not `&self`) — the Tree idiom verbatim.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.prepare_row_pitch(theme);
        let height = self.content_height();
        let tiles = self.tiles.filter(|_| self.variable.is_none());
        // Only a tiled list's height is a function of the row count here; a
        // uniform list takes it from `content_height` and adds no edge.
        let count = if tiles.is_some() { self.model.len() } else { 0 };
        // Card `w5-206`: the max-content width is the DECLARED item width; a
        // fill list (none declared) honestly reports 0. Never the rows' width.
        let preferred = self
            .item_width
            .unwrap_or_else(|| tiles.map_or(0.0, |t| t.width));
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: width.unwrap_or(preferred).max(0.0),
                    height: tiles.map_or(height, |t| {
                        t.packing(width.unwrap_or(preferred), count).extent().height
                    }),
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    /// The list's structural `ListBox` node, published by default; the
    /// declared role / name (`Accessible`) override it. The rows publish as
    /// `ListBoxOption` child nodes through `accessibility_items`.
    ///
    /// **The size readout.** `VirtualList` is the paint substrate — it carries
    /// no selection model (that is [`crate::ListView`]'s concern), so its node
    /// speaks only the collection size (`"20 items"`) so an AT user perceives
    /// the list's extent even though the individual rows cannot be enumerated as
    /// AX nodes. The count re-reads `model.len()`; the signal-driven
    /// paint-dirty on a `ListChange` republishes it (the same channel that
    /// repaints the visible window). See `crate::collection_a11y`.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // COMPLIANCE-BY-DEFAULT (container-default flip) — a list is a
        // collection: it publishes its structural `AxRole::ListBox` node BY
        // DEFAULT so an UNNAMED list is still enumerable (its synthetic per-row
        // item nodes realize through this node). The `.accessibility` /
        // `.accessibility_label` builders are now PURE OVERRIDES; the opt-OUT
        // is `.accessibility_hidden()`. A structural role carries no name
        // requirement — the size readout below speaks the collection's extent.
        let role = openapp_a11y::AxRole::ListBox;
        let value = crate::collection_a11y::collection_value(0, None, self.model.len());
        // The NS-tier container door (heat 1 / U6-4): no name, never
        // selected (a per-row property), the readout in `value`.
        Some(crate::collection_a11y::container_node(role, Some(value)))
    }

    /// **container-item-nodes (a11y-airtight) — synthetic per-item children BY
    /// DEFAULT.** Every published `VirtualList` enumerates its MATERIALIZED
    /// rows as `ListBoxOption` nodes (name-from-content, `position_in_set` /
    /// `size_of_set` stamped by the engine), so a VoiceOver user can walk the
    /// rows and hear "row 4 of 20" — the developer writes ZERO a11y code for
    /// item enumeration (the opt-out doctrine). The nodes only reach the AT
    /// when this widget's container node publishes (i.e. it was named — the
    /// unchanged opt-in gate on [`Self::accessibility`]); the engine consults
    /// `accessibility_items` only for an emitted node, so an un-named list pays
    /// nothing (no transient row build).
    ///
    /// `VirtualList` is the paint-only substrate — it carries NO selection
    /// model (that is [`crate::ListView`]'s concern), so every item's
    /// `selected` is `false` and there is no inbound `accessibility_item_action`
    /// override (its items are ENUMERABLE — perceivable — but not operable;
    /// there is nothing to select, and a materialized row is already on-screen
    /// so `ScrollIntoView` is inherently satisfied).
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        // A bare VirtualList has no selection and no item identity: its
        // items are keyed by position.
        Some(self.accessibility_item_collection(&*self.item_keys(), |_| false))
    }
}

/// The once-per-state latch of the debug diagnostic an item
/// host raises when it is committed 0 wide with nothing declared to give it a
/// width (a fill list without [`VirtualList::item_width`], a table without
/// columns): the house shape of `layout::insufficient_box_space` — one warn
/// event per state, re-armed when the host gets a width.
#[derive(Default)]
pub(crate) struct FillWidthLatch {
    warned: std::cell::Cell<bool>,
}

impl FillWidthLatch {
    pub(crate) fn note(&self, widget_type: &'static str, no_width: bool, rows: usize) {
        if !no_width {
            self.warned.set(false);
            return;
        }
        if self.warned.replace(true) {
            return;
        }
        #[cfg(debug_assertions)]
        openapp_trace::event!("layout::fill_list_without_width",
            "level" => "warn", "widget_type" => widget_type, "rows" => rows as u64);
        #[cfg(not(debug_assertions))]
        let _ = (widget_type, rows);
    }
}
