//! [`DockArea`] — a pane manager whose panels dock, float and tabify.
//!
//! [`DockArea`] hosts [`DockPanel`] widgets in a recursive [`DockLayout`]
//! with split regions, tabbed slots, in-window floating, and persistence.
//! Panels remain chrome-free by default. [`DockPanel::title`] adds a dedicated
//! header drag handle without turning editable panel content into a drag source.
//!
//! # The mechanism (the `Splitter` self-managing precedent generalized to a TREE)
//!
//! `DockArea` holds its dock tree as ONE reactive `Signal<DockLayout>` (the
//! `Splitter` `Signal<Vec<f32>>` idiom, `splitter.rs:187`) and resolves N
//! per-panel region rects in [`Widget::structural_placement`] — NOT Taffy flex
//! (the post-solve structural-placement pass discards flex basis/grow;
//! `splitter.rs:12-30`). The placement hook READS the current layout source IN-PLACE
//! under the runtime's `push_widget_tracking(id, LayoutAffecting)` guard
//! (`shadow.rs:1892`), so an external `layout.set(new_tree)` re-solves the
//! regions. This is the SELF-MANAGING read (the RadioGroup / DisclosureGroup /
//! Splitter idiom) — **NOT** a `dynamic()`/`show` reactive subtree-swap node
//! (DEAD on the real prod mount path; MEMORY react-gap P0).
//!
//! # Children-storage (the `Splitter` `InlineChildBuf`/`child_ids` idiom)
//!
//! The `DockPanel` children are held inline ([`openapp_widget::ChildList`])
//! until the `DockArea` is inserted into a [`WidgetArena`]; `register_children`
//! drains them in declaration order, recording the arena [`WidgetId`]s into
//! `child_ids` and the parallel `panel_ids`. The `DockPanelId → WidgetId`
//! correspondence lets the recursive tree walk map a `Leaf(id)` to the arena
//! child whose region rect it stamps. Post-registration `children()` yields the
//! `child_ids`, and the runtime's `paint_subtree` walk paints each panel into the
//! region rect `structural_placement` committed for it (paint reaches the panels
//! for free — the same property `Splitter`/`Stack` rely on).

mod layout_tree;
mod persist;

pub use layout_tree::{DockAxis, DockLayout, DockNode, DockPanelId};

// p64-04 — the layout-persistence surface: the serializable `LayoutSnapshot` value
// + the `DockLayout::to_snapshot()` / `DockLayout::restore(&snapshot)` round-trip
// (`to_snapshot`/`restore` are `impl DockLayout` in `persist.rs`, re-exported with
// the rest of the dock surface). `WIDGETS.md:2425`: "layout persistence to a
// serializable `LayoutSnapshot` value ... the framework does not dictate where
// snapshots live".
pub use persist::{DockRepairReport, LayoutSnapshot, LayoutSnapshotError};

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};

use openapp_widget::{ChildList, ChildSlot};

/// **The default in-window float rect a tear-to-float drop re-homes a panel
/// to.**
///
/// Self-drops preserve the established deterministic float placement. Drop
/// handlers receive target-local coordinates, but this policy deliberately uses
/// a stable dock-local rectangle rather than relocating the float at the cursor.
/// The panel is rendered above the remaining docked regions by carve order.
const DEFAULT_FLOAT_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(220.0, 160.0),
        size: Size {
            width: 360.0,
            height: 240.0,
        },
    };

/// The dockable/floatable/tabify pane-manager host. Holds its dock tree as
/// ONE reactive [`DockLayout`] binding and
/// resolves N per-panel region rects via [`Widget::structural_placement`].
///
/// # Surface
///
/// ```ignore
/// pub struct DockArea { /* private */ }
/// impl DockArea {
///     pub fn new(layout: DockLayout) -> Self;             // seed a dock-owned signal
///     // bind the app's own tree: a `Signal<DockLayout>`, a projection or an owner binding
///     pub fn layout(self, layout: impl Into<SignalBinding<DockLayout>>) -> Self;
///     // bind a persisted snapshot the app owns
///     pub fn layout_snapshot(self, snapshot: impl Into<SignalBinding<LayoutSnapshot>>) -> Self;
///     pub fn panel(self, panel: DockPanel) -> Self;      // add one panel
/// }
/// // Accessibility comes from the `Accessible` trait (a role, a label).
/// pub fn dock_area(layout: DockLayout) -> DockArea;       // free-fn builder
/// ```
pub struct DockArea {
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// **The dock tree as ONE reactive `SignalBinding<DockLayout>`** (the
    /// `Splitter` sizes binding generalized to a TREE). An external
    /// `layout.set(new_tree)` re-solves through
    /// the connected solve because [`Self::structural_placement`] reads
    /// the current layout source under the per-widget `LayoutAffecting` tracking guard.
    // One re-pointable binding shared by every already-created panel/handler.
    layout: openapp_widget::Attached<openapp_signals::SignalBinding<DockLayout>>,
    /// Child ownership and mounted references in declaration order.
    children: ChildList,
    /// POST-arena: the real arena `WidgetId`s, in `children()` (declaration)
    /// order. Empty until `register_children` runs.
    /// The `DockPanelId` of each panel, recorded at BUILD time in [`Self::panel`]
    /// (declaration order), PARALLEL to `children` (pre-arena) and to `child_ids`
    /// (post-arena). The tree walk maps a `Leaf(id)` to its arena `WidgetId` by
    /// `panel_ids` position → `child_ids` (no Widget-trait introspection: the
    /// builder is the single source of the id↔panel correspondence).
    panel_ids: Vec<DockPanelId>,
}

impl DockArea {
    /// Construct a `DockArea` from a starting dock tree (clone-seeded into a
    /// fresh `Signal<DockLayout>`). Add `DockPanel` leaves via [`Self::panel`]
    /// (or pass them to the [`dock_area`] free-fn builder chain).
    pub fn new(layout: DockLayout) -> Self {
        let binding = openapp_widget::Attached::new();
        binding.attach(Signal::new_shared_payload(layout).into());
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            // V2-AUDIT: DockLayout is a tree whose Split nodes carry
            // `Signal<f32>`/`Signal<usize>` divider handles (layout_tree.rs) —
            // Signal handles are main-thread-pinned and `!Send` by design, so
            // the payload cannot satisfy `Signal::new`'s `T: Send`. The layout
            // signal never crosses threads (dock is a main-thread widget).
            layout: binding,
            children: ChildList::new(),
            panel_ids: Vec::new(),
        }
    }

    /// Bind the application's own dock tree so it can drive and observe the
    /// arrangement: an external write of a new tree re-solves the regions, and
    /// the dock writes its own structural edits through the same binding.
    ///
    /// Takes anything that converts into a
    /// [`SignalBinding<DockLayout>`](openapp_signals::SignalBinding): a
    /// `Signal<DockLayout>`, a projection of a larger model, or a binding with
    /// its own writer. It replaces the tree given to [`dock_area`]. The same
    /// shape as [`Splitter::sizes`](crate::Splitter::sizes).
    pub fn layout(self, layout: impl Into<openapp_signals::SignalBinding<DockLayout>>) -> Self {
        let layout = layout.into();

        self.layout.attach(layout);
        self
    }

    /// Bind the dock to a persisted [`LayoutSnapshot`] the application owns,
    /// typically a field projected from its workspace state:
    /// `dock_area(DockLayout::restore(&snapshot.peek())).layout_snapshot(snapshot)`.
    ///
    /// The snapshot stays authoritative and replaces the tree given to
    /// [`dock_area`] (that tree is only the placeholder until this call). The
    /// dock reads its live tree from the snapshot and writes structural edits
    /// and active-tab changes back into it synchronously, preserving sibling
    /// fields of the application's model; there is no mirrored live-layout
    /// signal and no save effect. An application edit of the snapshot re-solves
    /// the dock. Retained tab bindings refuse writes once their path no longer
    /// identifies the same ordered panel group, and gesture ownership and write
    /// refusals are delegated to the snapshot binding. Nothing writable comes
    /// back out: the application keeps the binding it passed in.
    pub fn layout_snapshot(
        self,
        snapshot: impl Into<openapp_signals::SignalBinding<LayoutSnapshot>>,
    ) -> Self {
        self.layout(DockLayout::bind_snapshot(snapshot))
    }

    /// Add a [`DockPanel`] leaf (declaration order is preserved through
    /// registration; the `DockPanelId → WidgetId` map is built from it). The
    /// tree's `Leaf(id)` rects are stamped onto the panel whose `DockPanelId`
    /// matches. The panel's id is recorded HERE (at build time) into the parallel
    /// `panel_ids` so `register_children` needs no Widget-trait introspection.
    ///
    /// The panel and registered drop handlers share the host's re-pointable
    /// layout binding. Both builder orders edit the final caller-owned tree,
    /// including panels already adopted by the live construction arena.
    pub fn panel(mut self, mut panel: DockPanel) -> Self {
        panel.layout = Some(self.layout.clone());
        let dock_panel_id = panel.id;
        self.panel_ids.push(dock_panel_id);
        // phase7.3 `p7-3-23` — dual-mode adoption (coexistence, ADR §10, the
        // `Splitter` `from_inline_children` template). With a live ambient build
        // cx the panel self-inserts through the `insert_dyn` funnel AT
        // CONSTRUCTION and its arena id is appended to `child_ids`; otherwise it
        // is retained in the `children` inline buffer for the RETAINED
        // `register_children` compat drain (retires at `p7-3-06a`). Mode-stable
        // ordering (§10.3): a panel is adopted cx-live ONLY while no value box is
        // pending, so cx-adopted ids always PRECEDE the drained ids — preserving
        // the `panel_ids[i]` ↔ `child_ids[i]` parallel-map declaration order the
        // tree walk + `panel_node_id_for_test_support` depend on.
        // The panel receives the host binding before adoption; its own mount
        // installs drag/drop once.
        self.children.push(panel);
        self
    }

    /// Resolve the arena `WidgetId` for a `DockPanelId` via the parallel
    /// `panel_ids` ↔ `child_ids` map (declaration order). `None` if the id is
    /// not a registered panel.
    fn widget_id_for(&self, panel: DockPanelId) -> Option<WidgetId> {
        self.panel_ids
            .iter()
            .position(|&p| p == panel)
            .and_then(|i| self.children.ids().get(i).copied())
    }

    /// **Test-support: map a `DockPanelId` → the arena `WidgetId` whose resolved
    /// rect to read from [`openapp_widget::Runtime::bounds_for_test_support`].**
    ///
    /// Resolves the `DockArea` root by `dock_id` out of the runtime arena, then
    /// looks up `panel`'s placed `WidgetId` via the host's `panel_ids` ↔
    /// `child_ids` map. `None` if `dock_id` is not a `DockArea` or `panel` is
    /// not a registered panel. Apparatus the `dock_float_and_rearrange` witness
    /// drives — gated to test/`__test-support` builds, NOT a user API.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn panel_node_id_for_test_support(
        runtime: &openapp_widget::Runtime,
        dock_id: WidgetId,
        panel: DockPanelId,
    ) -> Option<WidgetId> {
        // p7-3-01b: `Runtime::arena()` returns a `Ref` guard — bind it so
        // `widget` (borrowed from the arena) outlives the statement.
        let arena = runtime.arena();
        let widget = arena.get(dock_id)?;
        // `&dyn Widget → &dyn Any` language upcast (the `Widget: Any`
        // supertrait, widget.rs:92) — the same idiom the wizard / form-dialog
        // behavioral witnesses use to recover a concrete widget from the arena.
        let dock = (widget as &dyn std::any::Any).downcast_ref::<DockArea>()?;
        dock.widget_id_for(panel)
    }
}

impl Renderable for DockArea {
    /// The host draws no chrome; panel content and optional title headers
    /// paint through the runtime's ordinary child walk.
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Sizable for DockArea {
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
impl openapp_widget::Accessible for DockArea {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for DockArea {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "DockArea"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // CARVE/FLOAT ORDER — emit the panels in the order `carve_regions`
        // produces them, NOT raw registration order (DOCK-CORE #12). A
        // `DockLayout::Float` carves its docked `base` FIRST then pushes the
        // floated panel LAST, so carve order places every float AFTER the docked
        // panels it overlays. The runtime paints `children()` in FORWARD order
        // (later painted on top) AND hit-tests them in REVERSE order (later wins
        // on overlap), so emitting floats last makes a float win occlusion on
        // BOTH the paint and the hit-test path — even when the float was
        // REGISTERED before a surviving docked panel (registration order would
        // otherwise let the later-registered docked sibling occlude the float).
        //
        // `peek()` (read-WITHOUT-subscribe) is correct here: `children()` is the
        // topology accessor, not a layout pass, and must not register a tracking
        // edge (mirrors the hand-written `Debug`/`PartialEq` `active.peek()`).
        let tree = self
            .layout
            .peek()
            .expect("dock layout is attached at construction")
            .peek();
        let mut carved: Vec<(DockPanelId, Rect)> = Vec::new();
        // The region is irrelevant to ORDER (carve order is structural, not
        // geometric); a unit region keeps it cheap.
        tree.carve_regions(
            openapp_geo::space::Rect::<openapp_geo::space::Local>::new(0.0, 0.0, 1.0, 1.0),
            &mut carved,
        );

        // Map each carved panel id to its registered arena `WidgetId`, in carve
        // order, de-duplicating (a `Tabbed` slot emits every tab — incl. the
        // collapsed inactive ones — so each id appears once; a panel can not
        // appear in two leaves of a well-formed tree, but guard anyway).
        let mut emitted: Vec<WidgetId> = Vec::with_capacity(self.children.ids().len());
        for (panel, _rect) in &carved {
            if let Some(id) = self.widget_id_for(*panel) {
                if !emitted.contains(&id) {
                    emitted.push(id);
                }
            }
        }
        // Append any REGISTERED panel the tree does not reference (defensive: a
        // panel the app added but whose `Leaf` is absent from the current tree),
        // preserving registration order so no child is dropped from the walk.
        for &id in self.children.ids() {
            if !emitted.contains(&id) {
                emitted.push(id);
            }
        }
        out.extend(emitted);
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.children.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        // Order-preserving prune, keeping `panel_ids` in lockstep with
        // `child_ids` (mirrors `Splitter::forget_child`).
        if let Some(pos) = self.children.forget(id) {
            if pos < self.panel_ids.len() {
                self.panel_ids.remove(pos);
            }
        }
    }

    /// Returns an own-size-only `StructuralContainer` (children EMPTY): the
    /// post-solve structural-placement pass re-stamps the `DockPanel` children
    /// `Absolute` at the region rects [`Self::structural_placement`] returns.
    /// The children solve in flow on the FIRST solve of fresh topology ONLY —
    /// that `Absolute` stamp on the shadow node PERSISTS, so from the
    /// second solve on this container has no in-flow content and its `Auto`
    /// size is content-ZERO (the runtime relies on it — a `.fill()`
    /// container has to compress to its flex share, not to its content). A
    /// container that must not collapse in a HUGGING parent therefore needs a
    /// `min_size` FLOOR, which is the only declaration that survives the
    /// freeing of `own_size`. With panels its own size is `Auto`; with none
    /// it fills the box its parent gives it.
    /// Verbatim `Splitter`/`Sidebar` shape (`splitter.rs:1097`).
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        if self.children.ids().is_empty() {
            // Heat 3 / U5-1 c — empty, it fills the box its parent gives it.
            return Some(openapp_widget::TaffyStyleContribution::IntrinsicFill);
        }
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// The floor is the layout tree itself
    /// (`DockLayout::floor_node`): splits by weight, a tabbed slot by its
    /// largest tab, floating panels excluded.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        let tree = self
            .layout
            .peek()
            .expect("dock layout is attached at construction")
            .peek();
        Some(openapp_widget::ContentFloor::Tree(
            tree.floor_node(&|panel| self.widget_id_for(panel)),
            openapp_widget::FloorAxes::Both,
        ))
    }

    /// **The recursive N-region dock solve (the `Splitter` precedent generalized
    /// to a TREE).** READS the current layout source IN-PLACE — the self-managing read
    /// under the runtime's `push_widget_tracking(id, LayoutAffecting)` guard
    /// (`shadow.rs:1892`), so an external `layout.set(new_tree)` registers a
    /// layout-dirty edge and re-solves the regions (NOT a dead `dynamic()`/`show`
    /// node). Carves the SOLVED box into per-`Leaf` region rects via
    /// [`DockLayout::carve_regions`], maps each `(DockPanelId, Rect)` to its
    /// arena `WidgetId`, and returns `StructuralPlacement { own_size: None,
    /// children }` (or `None` when the tree has no placeable leaves).
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        // SELF-MANAGING READ — the current layout source IN-PLACE (the reactive
        // `Signal<DockLayout>` read the witness's mechanism pin tracks). The
        // reconcile loop wraps this hook in the per-widget
        // `push_widget_tracking(id, LayoutAffecting)` guard, so this `.get()`
        // registers the `(DockArea, layout-signal, LayoutAffecting)` edge every
        // pass and a `layout.set` re-solves.
        let tree = self
            .layout
            .get()
            .expect("dock layout is attached at construction")
            .get();

        if self.children.ids().is_empty() {
            return None;
        }

        // Carve the solved box (DockArea-local frame, origin 0,0) into one rect
        // per leaf.
        let region = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            0.0,
            0.0,
            own_solved_size.width,
            own_solved_size.height,
        );
        let mut regions: Vec<(
            DockPanelId,
            openapp_geo::space::Rect<openapp_geo::space::Local>,
        )> = Vec::new();
        tree.carve_regions(region, &mut regions);

        // Map each carved leaf to its arena `WidgetId`. A leaf referencing an
        // unregistered panel id is skipped (defensive — the tree may reference a
        // panel the caller did not add).
        let children: Vec<openapp_widget::StructuralChildPlacement> = regions
            .into_iter()
            .filter_map(|(panel, rect)| {
                // w3-16 — a panel carved to a zero-extent rect (a tabbed
                // slot's inactive tab, a zero-weight split) is mounted but out
                // of sight: HIDDEN, so no paint, hit, AX node or focus.
                let hidden = !(rect.size.width > 0.0 && rect.size.height > 0.0);
                self.widget_id_for(panel).map(|id| {
                    openapp_widget::StructuralChildPlacement::new(id, rect).with_hidden(hidden)
                })
            })
            .collect();

        if children.is_empty() {
            return None;
        }
        Some(openapp_widget::StructuralPlacement::new(children))
    }

    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // GAPS G14h — opt-in via EITHER `.accessibility_role(role).accessibility_label(..)` OR the
        // `.accessibility_label(name)` shorthand: publish when a role OR a name
        // was set, defaulting the role to the natural `AxRole::Generic` when
        // only a name was supplied. A plain dock widget with no a11y builder
        // still returns `None` (the v0.1 opt-in contract holds).
        if !self.ax.opted_in() {
            return None;
        }
        let role = openapp_a11y::AxRole::Generic;
        Some(openapp_widget::AccessibilityNode::new(role))
    }
}

/// A single dockable panel — the LEAF of the [`DockLayout`] tree. A thin
/// content container that fills the region rect [`DockArea`] stamps for its
/// `DockPanelId`. Opt into a dedicated title drag handle with [`Self::title`].
///
/// ```ignore
/// pub struct DockPanel { /* private */ }
/// impl DockPanel {
///     pub fn new(id: DockPanelId, content: impl Widget + 'static) -> Self;
///     pub fn title(self, title: impl Into<MaybeSignal<String>>) -> Self;
///     pub fn header_style(self, style: SurfaceStyle) -> Self;
/// }
/// // Accessibility comes from the `Accessible` trait (a role, a label).
/// pub fn dock_panel(id: DockPanelId, content: impl Widget + 'static) -> DockPanel;
/// ```
pub struct DockPanel {
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// The stable per-panel identity (the `DockLayout::Leaf` key). The host
    /// `DockArea` reads it during registration (via the `dock_panel_id` widget
    /// hook) to build the `DockPanelId → WidgetId` map.
    id: DockPanelId,
    /// Child ownership and mounted references in declaration order.
    content: ChildSlot,
    /// POST-arena: the content child's arena `WidgetId`, if registered.
    /// Opt-in title chrome. Its separate subtree is the pointer drag handle;
    /// content never becomes a composed drag source.
    title: Option<openapp_widget::MaybeSignal<String>>,
    header_id: Option<WidgetId>,
    /// The title header's part ([`Self::header_style`]), handed to the
    /// header subtree when it is built.
    header_part: openapp_widget::SurfaceStyle,
    /// The host's `Signal<DockLayout>`, INJECTED by [`DockArea::panel`]
    /// so the panel's drop handler (a `&self` body) edits
    /// the SAME tree the `DockArea` re-reads on re-solve. `None` for a panel
    /// constructed standalone (not yet added to a `DockArea`).
    layout: Option<openapp_widget::Attached<openapp_signals::SignalBinding<DockLayout>>>,
}

impl DockPanel {
    /// Construct a `DockPanel` with the given stable `id` + its content widget.
    pub fn new(id: DockPanelId, content: impl Widget + 'static) -> Self {
        let content = ChildSlot::new(content);
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            id,
            content,
            title: None,
            header_id: None,
            header_part: openapp_widget::SurfaceStyle::default(),
            layout: None,
        }
    }

    /// Add a visible title and dedicated pointer drag handle above the content.
    ///
    /// Drag the title onto another panel to dock there, or onto this panel's
    /// own content to float it at the dock's default in-window float position.
    /// A release outside all panel targets does nothing; Escape cancels the drag.
    /// Content retains its own pointer/text-selection behavior. Without a title,
    /// the panel remains chrome-free and its content fills the entire region.
    pub fn title(mut self, title: impl Into<openapp_widget::MaybeSignal<String>>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// **Style the title HEADER** (the drag-handle strip [`Self::title`]
    /// adds). A [`openapp_widget::SurfaceStyle`] part: `background` recolors
    /// the strip, `corner_radius` / `border` / `shadow` add chrome. Stock
    /// look: the `surface` role, square. Every field is reactive (a `Signal`
    /// repaints). Without a title there is no header to style.
    pub fn header_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.header_part = style;
        self
    }
}

impl Renderable for DockPanel {
    /// Content and optional title chrome paint through the runtime's child walk.
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Sizable for DockPanel {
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
impl openapp_widget::Accessible for DockPanel {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for DockPanel {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "DockPanel"
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let id = self.id;
        let untitled = self.title.is_none();
        mount.drag_source(
            openapp_widget::DragSourceDecl::new(move |_| id).allowed(move || untitled),
        );
        if let Some(layout) = &self.layout {
            mount.drop_target(panel_drop_declaration(id, layout.clone()));
        }
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.header_id {
            out.push(id);
        }
        if let Some(id) = self.content.id() {
            out.push(id);
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if self.header_id.is_none() {
            if let Some(title) = &self.title {
                let (id, _) = arena.insert(Box::new(DockPanelHeader::new(
                    self.id,
                    title.clone(),
                    std::mem::take(&mut self.header_part),
                )));
                self.header_id = Some(id);
            }
        }
        self.content.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        if self.header_id == Some(id) {
            self.header_id = None;
        }
        self.content.forget(id);
    }

    /// A panel stacks its optional header band over its content,
    /// flush (`gap: 0.0` — the content begins where the header ends, the seam
    /// [`Self::structural_placement`] places at).
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::sequence(
            openapp_widget::FlexDirection::Column,
            0.0,
            openapp_widget::FloorAxes::Both,
            self.header_id.into_iter().chain(self.content.id()),
        ))
    }
    /// The structural pass places content and header within the region
    /// assigned by DockArea. They solve in flow on the
    /// FIRST solve of fresh topology ONLY; the re-stamp to `Absolute` persists
    /// on the shadow node, so from the second solve this panel has no in-flow
    /// content and its `Auto` size is content-ZERO.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        // With neither content nor a header there is no child to place.
        // Heat 3 / U5-1 c — empty, it fills the box its parent gives it.
        if self.content.id().or(self.header_id).is_none() {
            return Some(openapp_widget::TaffyStyleContribution::IntrinsicFill);
        }
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// Place optional title chrome above the content; a chrome-free panel's
    /// content still occupies the full assigned region.
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let mut children = Vec::with_capacity(2);
        let header_height = self.header_id.map_or(0.0, |header| {
            solved_children
                .iter()
                .find(|child| child.id == header)
                .map_or(DOCK_HEADER_MIN_HEIGHT, |child| {
                    child.size.height.max(DOCK_HEADER_MIN_HEIGHT)
                })
                .min(own_solved_size.height.max(0.0))
        });
        if let Some(id) = self.header_id {
            children.push(openapp_widget::StructuralChildPlacement::new(
                id,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    0.0,
                    0.0,
                    own_solved_size.width,
                    header_height,
                ),
            ));
        }
        if let Some(id) = self.content.id() {
            children.push(openapp_widget::StructuralChildPlacement::new(
                id,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    0.0,
                    header_height,
                    own_solved_size.width,
                    (own_solved_size.height - header_height).max(0.0),
                ),
            ));
        }
        if children.is_empty() {
            return None;
        }
        Some(openapp_widget::StructuralPlacement::new(children))
    }

    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // GAPS G14h — opt-in via EITHER `.accessibility_role(role).accessibility_label(..)` OR the
        // `.accessibility_label(name)` shorthand: publish when a role OR a name
        // was set, defaulting the role to the natural `AxRole::Generic` when
        // only a name was supplied. A plain dock widget with no a11y builder
        // still returns `None` (the v0.1 opt-in contract holds).
        if !self.ax.opted_in() {
            return None;
        }
        let role = openapp_a11y::AxRole::Generic;
        Some(openapp_widget::AccessibilityNode::new(role))
    }
}

const DOCK_HEADER_MIN_HEIGHT: f32 = 28.0;

/// Dedicated title subtree. The arena owns and paints the Text child; only
/// this small subtree opts into composed drag-source resolution.
struct DockPanelHeader {
    sizing: openapp_widget::LayoutStyle,
    panel: DockPanelId,
    /// The panel's title — reactive: the header's Text reads it.
    name: openapp_widget::MaybeSignal<String>,
    text_id: Option<WidgetId>,
    /// The panel's `header_style` part over the stock box.
    part: openapp_widget::SurfaceChrome,
}

impl DockPanelHeader {
    fn new(
        panel: DockPanelId,
        name: openapp_widget::MaybeSignal<String>,
        part: openapp_widget::SurfaceStyle,
    ) -> Self {
        Self {
            sizing: openapp_widget::LayoutStyle::default()
                .with_min_height(openapp_style::Dimension::Px(DOCK_HEADER_MIN_HEIGHT))
                // DockPanel's provisional flex solve otherwise cross-stretches
                // this row to the whole panel height before structural placement.
                // Hug the title's natural height, then let the panel place its width.
                .with_align_self(openapp_widget::SelfAlign::Start)
                .with_flex_grow(0.0)
                .with_flex_shrink(0.0),
            panel,
            name,
            text_id: None,
            part: openapp_widget::SurfaceChrome::new(part),
        }
    }
}

impl Renderable for DockPanelHeader {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
            return;
        }
        self.part
            .paint(ctx, bounds, crate::surface_fallback::dock_header_default());
    }
}

impl openapp_widget::Sizable for DockPanelHeader {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for DockPanelHeader {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    /// The header part's declared shadow / border reach (no stock
    /// shadow: an unstyled header reaches nothing).
    fn paint_overflow(&self) -> openapp_geo::Insets {
        crate::surface_fallback::declared_part_reach(&self.part)
    }

    fn ink_overflow(&self) -> openapp_geo::Insets {
        crate::surface_fallback::declared_part_ink(&self.part)
    }
    fn type_name(&self) -> &'static str {
        "DockPanelHeader"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.text_id);
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if self.text_id.is_none() {
            let mut text = crate::text(self.name.clone()).max_lines(1);
            // Insets belong to the child margin rather than parent padding:
            // padding imposes a nonzero border-box floor even when a tab's
            // structural placement explicitly collapses the header to zero.
            openapp_widget::Sizable::sizing_mut(&mut text).margin =
                Some(openapp_style::SpacingInsets::symmetric(
                    openapp_style::SpacingStep::Sm,
                    openapp_style::SpacingStep::Md,
                ));
            let (id, _) = arena.insert(Box::new(text));
            self.text_id = Some(id);
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        if self.text_id == Some(id) {
            self.text_id = None;
        }
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(
            openapp_widget::TaffyStyleContribution::flex(openapp_widget::FlexDirection::Row)
                .with_align(openapp_widget::AlignItems::Center),
        )
    }

    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().clip(
            openapp_widget::MappingValue::from(())
                .with_bounds(|(), b| Some(openapp_widget::ChildClip::square(b))),
        )
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let panel = self.panel;
        mount.drag_source(openapp_widget::DragSourceDecl::new(move |_| panel).composed(true));
    }

    fn cursor_icon(
        &self,
        _local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<openapp_geo::CursorIcon> {
        Some(openapp_geo::CursorIcon::Move)
    }
}

/// Free-function shorthand for [`DockArea::new`] (house convention — mirrors
/// `splitter(...)` / `tree(...)` / `container()`). Seed the dock tree, then chain
/// [`DockArea::panel`] / [`DockArea::layout`] / [`DockArea::accessibility`].
pub fn dock_area(layout: DockLayout) -> DockArea {
    DockArea::new(layout)
}

/// Free-function shorthand for [`DockPanel::new`].
pub fn dock_panel(id: DockPanelId, content: impl Widget + 'static) -> DockPanel {
    DockPanel::new(id, content)
}

// ─────────────────────────────────────────────────────────────────────────
// p64-03 — drag/float wiring (the in-window tear-off + drag-rearrange).
//
// Each `DockPanel` is registered into the arena's drag-source + drop-target
// registries (the `Tree<N>` `mount`/`mount`
// two-registrar precedent, `tree/widget.rs:1103/1140`). The host `DockArea`
// owns the `DockPanelId → WidgetId` map (`panel_ids` ↔ `child_ids`), so it
// performs the registration from `register_children` with the shared
// `Signal<DockLayout>` and each panel's dock id in hand.
// ─────────────────────────────────────────────────────────────────────────

/// Build + register the drop handler that edits the shared
/// `Signal<DockLayout>` for the panel at arena `node` with dock id `dock_panel`.
///
/// **The drop body (the band-aid-immune mutation):**
/// - drop a DIFFERENT panel (`payload != dock_panel`) onto this region →
///   [`DockLayout::move_panel`] re-homes `payload` INTO this panel's region
///   (the drag-rearrange — `p64_dock_drag_into_region_moves_resolved_rect`);
/// - drop the panel ONTO ITSELF (`payload == dock_panel`, i.e. the tear gesture
///   from its title into its own region) → [`DockLayout::float_panel`] tears `payload` out
///   into the floating-overlay layer at [`DEFAULT_FLOAT_RECT`]
///   (`p64_dock_tear_to_float_moves_panel_into_overlay`).
///
/// `can_accept` is `true` for every `DockPanelId` (any region accepts any
/// panel). The handler is registered BOTH typed and erased (the `Tree`
/// two-registrar idiom) so both the orchestrator-seam typed `dispatch_drag_event`
/// Drop arm and the runtime mouse-arm erased Drop translation reach it.
// The erased `can_accept` is the framework's mandated arena-registry shape
// (`Rc<dyn Fn(&dyn Any) -> bool>`, arena.rs:548) — the SAME type the `Tree`
// precedent allows file-wide (`tree/widget.rs:49`); factoring it into a `type`
// alias would only obscure the registry contract.
#[allow(clippy::type_complexity)]
fn panel_drop_declaration(
    dock_panel: DockPanelId,
    binding: openapp_widget::Attached<openapp_signals::SignalBinding<DockLayout>>,
) -> openapp_widget::DropDecl<DockPanelId> {
    openapp_widget::DropDecl::new(move |payload: DockPanelId, _pos| {
        let layout = binding
            .peek()
            .expect("host binds its layout before adding a panel");
        if payload == dock_panel {
            layout.update_if_changed(|l| l.float_panel(payload, DEFAULT_FLOAT_RECT));
        } else {
            layout.update_if_changed(|l| l.move_panel(payload, dock_panel));
        }
    })
}

// ── Trait conformance: the panel IS the drag source + region drop target ────
//
// The arena registration above is the MECHANISM the production drag dispatch
// drives; these trait impls declare the typed `DragSource` (associated
// `type Payload = DockPanelId`) / `DropTarget<DockPanelId>` contract on
// `DockPanel` (the card's named public surface). They share the exact mutation
// the registered closures perform.
