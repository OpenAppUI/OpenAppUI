//! The `DockLayout` split-tree value + the recursive N-region carve.
//!
//! `DockLayout` is the serializable dock-tree value carried in ONE
//! `Signal<DockLayout>` on the host [`crate::DockArea`]. It is the `Splitter`
//! `Signal<Vec<f32>>` weight model (`splitter.rs:187`) generalized from a flat
//! N-weight vector to a recursive TREE of regions: a `Leaf(id)` references one
//! [`crate::DockPanel`] by its [`DockPanelId`], and a `Split { axis, children }`
//! carves a region along an axis by per-child weights.
//!
//! # Why a tree (not flat weights)
//!
//! A pure-flex `Row`/`Column` of panels (or a flat `Splitter`) cannot express a
//! recursive `LEFT | (TOP / BOTTOM)` arrangement with per-node weights, and the
//! post-window-solve structural-placement pass discards flex basis/grow anyway
//! (`splitter.rs:12-30`). So `DockArea` carries its own geometry as a tree and
//! EXPRESSES the carved per-panel rects via
//! [`openapp_widget::StructuralChildPlacement`] — the precedented, correct path
//! (it IS what `Splitter`/`Sidebar` do, one axis at a time).
//!
//! # Four arrangements, exhaustive
//!
//! `DockLayout` has four variants: `Leaf`, `Split`, `Tabbed { panels, active }`
//! and `Float`. The enum is exhaustive: it round-trips through the app's signal,
//! so a new arrangement is a compile error in the app's match. `DockLayout`
//! derives `Clone` (and implements `Debug` + `PartialEq`) so the persist module can `to_snapshot`/`restore` it.

type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_geo::finitize_length;

/// A stable per-panel identity (the leaf key of the [`DockLayout`] tree). Used by
/// drag-rearrange and the layout snapshot to address a specific
/// [`crate::DockPanel`].
///
/// A saved [`LayoutSnapshot`](crate::LayoutSnapshot) is keyed by these ids, so an
/// id is made from a stable NAME, never a number: [`DockPanelId::named`] hashes
/// the name with FNV-1a 64, a fixed function that does not change between
/// builds or Rust releases. The same name gives the same id in every run, so a
/// layout saved by one version of an app restores in the next. Two names that
/// hash alike would share a slot; with a 64-bit hash that is not a practical
/// concern for a dock's handful of panels.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct DockPanelId(u64);

impl DockPanelId {
    /// The id of the panel named `name`, for example `DockPanelId::named("inspector")`.
    /// Usable in a `const`.
    pub const fn named(name: &str) -> Self {
        // FNV-1a 64: offset basis 0xcbf29ce484222325, prime 0x100000001b3.
        let bytes = name.as_bytes();
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut i = 0;
        while i < bytes.len() {
            hash ^= bytes[i] as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            i += 1;
        }
        Self(hash)
    }

    /// The id a snapshot blob stored (the decoder's constructor).
    pub(crate) const fn from_encoded(encoded: u64) -> Self {
        Self(encoded)
    }

    /// The value a snapshot blob stores for this id (the encoder's accessor).
    pub(crate) const fn encoded(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for DockPanelId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "dock-panel:{:016x}", self.0)
    }
}

/// The axis a [`DockLayout::Split`] carves along.
///
/// `Horizontal` splits on x (regions side-by-side: LEFT | RIGHT); `Vertical`
/// splits on y (regions stacked: TOP / BOTTOM).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockAxis {
    /// Side-by-side regions, carved along x.
    Horizontal,
    /// Stacked regions, carved along y.
    Vertical,
}

/// One child slot in a [`DockLayout::Split`]: a child layout + its weight.
///
/// Only the ratios of the weights within a single `Split` matter — the carve
/// normalizes them (the `Splitter` `compute_split_rects` weight model). A
/// non-positive total falls back to an even split so the regions still lay out.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DockNode {
    /// The child layout occupying this slot.
    pub layout: DockLayout,
    /// This slot's share of the parent `Split`'s region extent along its axis.
    pub weight: f32,
}

impl DockNode {
    /// Construct a `DockNode` from a child layout + its weight.
    pub fn new(layout: DockLayout, weight: f32) -> Self {
        Self { layout, weight }
    }
}

/// The serializable dock split-tree value carried in ONE `Signal<DockLayout>`.
///
/// Exhaustive (policy P1): it round-trips through the app's signal, so a new
/// arrangement is a compile error in the app's match. Its four variants are
/// `Leaf`, `Split`, the [`DockLayout::Tabbed`] active-slot variant and
/// `Float`.
///
/// # Why `Clone` is derived but `Debug`/`PartialEq` are hand-written
///
/// `Tabbed` carries a writable binding for its active index. Cloning shares that
/// endpoint. Debug and equality inspect its current value without tracking,
/// rather than comparing opaque handles.
///
/// # Why a `Signal<DockLayout>` needs [`openapp_signals::Signal::new_shared_payload`]
///
/// Because `Tabbed` embeds a handle, `DockLayout` is `!Send`, and the V2
/// `T: Send` bound on [`Signal::new`](openapp_signals::Signal::new) — the
/// compile-time no-payload-cycles rule — therefore rejects `Signal<DockLayout>`
/// through the ordinary constructor. The dock tree is a DELIBERATE
/// reactive-structure payload, so [`DockArea`](crate::DockArea) and every dock
/// witness mint it through
/// [`openapp_signals::Signal::new_shared_payload`](openapp_signals::Signal::new_shared_payload),
/// the sanctioned escape for exactly this case.
#[derive(Clone)]
pub enum DockLayout {
    /// A panel leaf — references a [`crate::DockPanel`] by its [`DockPanelId`].
    /// The leaf occupies the whole region the tree walk carves down to it.
    Leaf(DockPanelId),
    /// A split of child layouts along an axis, with per-child weights. The
    /// region is carved along `axis` by the children's normalized weights, then
    /// the walk recurses into each child with its sub-rect.
    Split {
        /// The axis the region is carved along.
        axis: DockAxis,
        /// The child slots, in head-to-tail region order along `axis`.
        children: Vec<DockNode>,
    },
    /// **A tabified slot of 2+ panels that shows exactly ONE — the panel at
    /// `active.get()`.** Drag-to-tabify groups panels into a `Tabbed`
    /// slot; only the active panel fills the slot region, every inactive panel
    /// gets a degenerate (zero-size) rect. The rect alone does NOT hide it —
    /// its content still lays itself out at its own size, painted over the
    /// active panel and stayed published and focusable — so
    /// the `DockArea` places every zero-extent panel HIDDEN
    /// (`StructuralChildPlacement::hidden`): no paint, hit, AX node or focus.
    ///
    /// The active index is a reactive active-index binding (NOT a plain
    /// `usize`) so an EXTERNAL `active.set(i)` marks the dock's layout dirty and
    /// the active slot re-solves on the real connected mount path (the
    /// `Splitter`/`RadioGroup`/`DisclosureGroup` self-managing idiom). A plain
    /// `usize` could not switch on a `set` (nothing would mark dirty). The
    /// read in [`DockLayout::carve_regions`] is `active.get()` — under the
    /// `LayoutAffecting` tracking guard the `structural_placement` pass wraps it
    /// in — NOT `active.peek()` (reverting to `peek()` re-REDs the switch:
    /// `architectural_debt.md:1919`).
    Tabbed {
        /// The panels grouped into this slot, in tab order. The panel at
        /// `active` fills the slot; the rest get zero-size rects.
        panels: Vec<DockPanelId>,
        /// The active-tab index as a writable binding (caller-owned so
        /// the app drives/observes tab switches). Read `active.get()` (clamped
        /// to `0..panels.len()`) in the carve; an out-of-range `set` picks the
        /// last panel rather than panicking.
        active: openapp_signals::SignalBinding<usize>,
    },
    /// **A floated (torn-off) panel laid over a docked base.** The
    /// `base` carves the WHOLE region the docked grid (the tree minus the
    /// floated panel); the floated `panel` is then emitted at `rect` in the
    /// in-window floating-overlay layer ON TOP of the docked grid (a float is
    /// an overlay inside the window, not a separate OS window; it reuses the
    /// overlay / popup mount substrate).
    ///
    /// Built by [`DockLayout::float_panel`]: the tear drop handler removes the
    /// dragged panel's `Leaf` from the docked tree and wraps the remaining tree
    /// in a `Float { panel, rect, base }`. [`DockLayout::carve_regions`] carves
    /// `base` over the full region first, then pushes `(panel, rect)` AFTER it
    /// (the overlay layer paints last). Stacking multiple floats nests `Float`
    /// nodes.
    Float {
        /// The panel id torn off into the floating-overlay layer.
        panel: DockPanelId,
        /// The float rect (in the DockArea-local frame) the floated panel
        /// resolves to — materially different from its prior docked region rect
        /// (the `dock_float_and_rearrange` tear witness reads this moved rect).
        rect: Rect,
        /// The docked grid underneath the float (the tree with the floated
        /// panel's `Leaf` removed). Carved over the full region before the
        /// floated panel is overlaid.
        base: Box<DockLayout>,
    },
}

// Hand-written `Debug` — `Signal<usize>` has no `Debug` impl, so the derived
// form can't be used once `Tabbed { active: openapp_signals::SignalBinding<usize> }` exists. The
// `Tabbed` arm prints its `panels` + the active index VALUE (`active.peek()`,
// the read-without-subscribe path — a `Debug` impl must not register a tracking
// edge) instead of the opaque signal handle.
impl ::core::fmt::Debug for DockLayout {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        match self {
            DockLayout::Leaf(id) => f.debug_tuple("Leaf").field(id).finish(),
            DockLayout::Split { axis, children } => f
                .debug_struct("Split")
                .field("axis", axis)
                .field("children", children)
                .finish(),
            DockLayout::Tabbed { panels, active } => f
                .debug_struct("Tabbed")
                .field("panels", panels)
                .field("active", &active.peek())
                .finish(),
            DockLayout::Float { panel, rect, base } => f
                .debug_struct("Float")
                .field("panel", panel)
                .field("rect", rect)
                .field("base", base)
                .finish(),
        }
    }
}

// Hand-written `PartialEq` — `Signal<usize>` has no `PartialEq`. Two `Tabbed`
// slots are equal when their `panels` AND their active index VALUE
// (`active.peek()`) match — the STRUCTURAL identity of the tab group, not the
// signal handle (two distinct `Signal`s holding the same value compare equal).
// `peek()` is the read-without-subscribe path (an equality check must not
// register a tracking edge).
impl PartialEq for DockLayout {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (DockLayout::Leaf(a), DockLayout::Leaf(b)) => a == b,
            (
                DockLayout::Split {
                    axis: ax_a,
                    children: ch_a,
                },
                DockLayout::Split {
                    axis: ax_b,
                    children: ch_b,
                },
            ) => ax_a == ax_b && ch_a == ch_b,
            (
                DockLayout::Tabbed {
                    panels: p_a,
                    active: act_a,
                },
                DockLayout::Tabbed {
                    panels: p_b,
                    active: act_b,
                },
            ) => p_a == p_b && act_a.peek() == act_b.peek(),
            (
                DockLayout::Float {
                    panel: pan_a,
                    rect: r_a,
                    base: b_a,
                },
                DockLayout::Float {
                    panel: pan_b,
                    rect: r_b,
                    base: b_b,
                },
            ) => pan_a == pan_b && r_a == r_b && b_a == b_b,
            _ => false,
        }
    }
}

impl DockLayout {
    /// Construct a leaf referencing `id`.
    pub fn leaf(id: DockPanelId) -> Self {
        DockLayout::Leaf(id)
    }

    /// Construct a [`DockLayout::Tabbed`] slot grouping `panels` (2+ panel ids in
    /// tab order), with `active` the caller-owned binding selecting the
    /// visible panel. An external `active.set(i)` re-layout SWITCHES the visible
    /// panel (the self-managing active-slot contract).
    pub fn tabbed(
        panels: Vec<DockPanelId>,
        active: impl Into<openapp_signals::SignalBinding<usize>>,
    ) -> Self {
        let active = active.into();
        DockLayout::Tabbed { panels, active }
    }

    /// Construct a horizontal (LEFT | RIGHT) split over the given child nodes.
    pub fn horizontal(children: Vec<DockNode>) -> Self {
        DockLayout::Split {
            axis: DockAxis::Horizontal,
            children,
        }
    }

    /// Construct a vertical (TOP / BOTTOM) split over the given child nodes.
    pub fn vertical(children: Vec<DockNode>) -> Self {
        DockLayout::Split {
            axis: DockAxis::Vertical,
            children,
        }
    }

    /// **The recursive N-region carve (the `Splitter` `compute_split_rects`
    /// weight-normalization generalized to a TREE).**
    ///
    /// Walks the tree, carving `region` (in the DockArea-local frame) into one
    /// rect per [`DockLayout::Leaf`], accumulating `(DockPanelId, Rect)` pairs
    /// into `into` in left-to-right / top-to-bottom (declaration) order:
    ///
    /// - `Leaf(id)` → emit ONE `(id, region)` — the leaf fills the region the
    ///   walk carved down to it.
    /// - `Split { axis, children }` → split `region` along `axis` by the
    ///   children's normalized weights (a non-positive total → even split), then
    ///   recurse into each child with its sub-rect.
    ///
    /// The cross axis spans the full region extent for every sub-region (the
    /// `Splitter` cross-axis full-fill contract). This is the geometry source
    /// the production [`crate::DockArea::structural_placement`](openapp_widget::Widget::structural_placement) hook reads off
    /// `self.layout.get()`.
    pub fn carve_regions(&self, region: Rect, into: &mut Vec<(DockPanelId, Rect)>) {
        match self {
            DockLayout::Leaf(id) => {
                into.push((*id, region));
            }
            DockLayout::Tabbed { panels, active } => {
                if panels.is_empty() {
                    return;
                }
                // SELF-MANAGING READ — `active.get()` IN-PLACE. This carve runs
                // synchronously from the host `DockArea::structural_placement`
                // (mod.rs), so this `.get()` executes UNDER the reconcile loop's
                // per-widget `push_widget_tracking(id, LayoutAffecting)` guard
                // (`shadow.rs:1892`), registering the `(DockArea, active-signal,
                // LayoutAffecting)` edge. So an external `active.set(i)` re-flips a
                // `layout_dirty` bit and the active slot re-solves on the real
                // connected mount path (the `Splitter`/`DisclosureGroup` idiom;
                // NOT a dead `dynamic()`/`show` reactive node). Reverting this to
                // `active.peek()` removes the subscription → `active.set` marks
                // nothing dirty → the paint-armed nothing-dirty skip gate
                // re-publishes the stale rects → the "visible panel SWITCHED"
                // assertion re-REDs (`architectural_debt.md:1919`).
                //
                // The index is CLAMPED to the panel range at read, so an
                // out-of-range `set` picks the last panel rather than panicking
                // (bounded-input discipline; no OOB panic surface).
                let a = active.get().min(panels.len() - 1);

                // A degenerate (zero-size) rect at the slot origin. The rect
                // does not hide the panel (its content lays itself out at its
                // own size, w3-16): the `DockArea` places every zero-extent
                // panel HIDDEN (`StructuralChildPlacement::hidden`). The panel is STILL
                // emitted (it stays a registered child so the topology walk
                // re-places it when `active` flips), just with an empty rect.
                let zero = Rect::new(region.origin.x, region.origin.y, 0.0, 0.0);

                for (j, &panel) in panels.iter().enumerate() {
                    if j == a {
                        // The active panel fills the whole slot region
                        // (cross-axis full-fill, like every other dock region).
                        into.push((panel, region));
                    } else {
                        into.push((panel, zero));
                    }
                }
            }
            DockLayout::Float { panel, rect, base } => {
                // Carve the docked base over the WHOLE region first (the docked
                // grid underneath the float), then overlay the floated panel at
                // its recorded `rect` (the in-window floating-overlay layer,
                // pushed AFTER the base so it paints on top). A `Float` whose
                // base is empty (the only panel was torn off) emits just the
                // floated panel.
                //
                // FINITIZE the recorded rect before pushing it: a `Float` whose
                // rect was app-built (or reconstructed from a now-rejected blob)
                // with a non-finite origin / non-finite-or-negative size must NOT
                // commit a NaN/Inf/negative panel rect (it corrupts hit-test /
                // damage / paint — DOCK-CORE #10). Non-finite origin → 0, size →
                // finite non-negative.
                base.carve_regions(region, into);
                into.push((*panel, finitize_rect(*rect)));
            }
            DockLayout::Split { axis, children } => {
                if children.is_empty() {
                    return;
                }
                let n = children.len();
                let weights = split_weights(children);
                let total: f32 = weights.iter().sum();

                // The extent we carve along, and the cross-axis full span.
                let (extent, origin_axis, cross_origin, cross_extent) = match axis {
                    DockAxis::Horizontal => (
                        region.size.width,
                        region.origin.x,
                        region.origin.y,
                        region.size.height,
                    ),
                    DockAxis::Vertical => (
                        region.size.height,
                        region.origin.y,
                        region.origin.x,
                        region.size.width,
                    ),
                };
                // Clamp the carve extent + the cross extent to a FINITE
                // non-negative span (DOCK-CORE #10): a non-finite region (e.g. a
                // `Float` base carved over a non-finite parent slot, or a
                // pathological app-built tree) must not propagate `Inf`/`NaN`
                // into the committed sub-rects. `finitize_length` maps a non-finite
                // input to 0.
                let extent = finitize_length(extent);
                let cross_origin = if cross_origin.is_finite() {
                    cross_origin
                } else {
                    0.0
                };
                let cross_extent = finitize_length(cross_extent);
                let origin_axis = if origin_axis.is_finite() {
                    origin_axis
                } else {
                    0.0
                };

                // Lay the sub-regions head-to-tail along the split axis. The
                // final child takes the remainder so the regions tile the full
                // extent with no fp gap.
                let mut cursor = origin_axis;
                for (i, (child, &w)) in children.iter().zip(weights.iter()).enumerate() {
                    let raw_sub = if i + 1 == n {
                        // Final child absorbs the remainder (origin_axis + extent
                        // − cursor) so the tiling is gap-free.
                        (origin_axis + extent - cursor).max(0.0)
                    } else {
                        extent * (w / total)
                    };
                    // Clamp the sub-extent into [0, extent] (DOCK-CORE #10): with
                    // finite inputs this is a no-op, but it is the belt-and-braces
                    // SSOT guarantee that every committed sub-rect extent is
                    // finite, non-negative, and never exceeds the parent.
                    let sub_extent = finitize_length(raw_sub).min(extent);
                    let sub_rect = match axis {
                        DockAxis::Horizontal => {
                            Rect::new(cursor, cross_origin, sub_extent, cross_extent)
                        }
                        DockAxis::Vertical => {
                            Rect::new(cross_origin, cursor, cross_extent, sub_extent)
                        }
                    };
                    child.layout.carve_regions(sub_rect, into);
                    cursor += sub_extent;
                }
            }
        }
    }

    /// **The content floor this tree carves**, 1:1 with
    /// [`Self::carve_regions`]: a `Leaf` is its panel (`id_of` maps it to the
    /// panel's arena id; an unregistered panel contributes nothing), a
    /// `Split` shares its axis by the SAME [`split_weights`] the carve uses
    /// (flush — the carve tiles gap-free), a `Tabbed` slot is as large as its
    /// LARGEST tab (so switching tabs never resizes the dock), and a `Float`
    /// is its docked `base` alone: the floated panel sits where the user put
    /// it and floors nothing.
    pub(crate) fn floor_node(
        &self,
        id_of: &dyn Fn(DockPanelId) -> Option<openapp_geo::WidgetId>,
    ) -> openapp_widget::FloorNode {
        use openapp_widget::{FlexDirection, FloorNode};
        match self {
            DockLayout::Leaf(id) => match id_of(*id) {
                Some(widget) => FloorNode::Child(widget),
                None => FloorNode::Overlay(Vec::new()),
            },
            DockLayout::Tabbed { panels, .. } => {
                FloorNode::overlay(panels.iter().filter_map(|p| id_of(*p)))
            }
            DockLayout::Float { base, .. } => base.floor_node(id_of),
            DockLayout::Split { axis, children } => FloorNode::weighted(
                match axis {
                    DockAxis::Horizontal => FlexDirection::Row,
                    DockAxis::Vertical => FlexDirection::Column,
                },
                0.0,
                split_weights(children)
                    .into_iter()
                    .zip(children)
                    .map(|(weight, child)| (weight, child.layout.floor_node(id_of))),
            ),
        }
    }

    /// **Remove the `Leaf(id)` for `panel` from the docked tree.**
    ///
    /// Recursively prunes the leaf referencing `panel`, then collapses the
    /// structure so no degenerate node is left behind:
    ///
    /// - a `Split` whose child list drops to ONE child is unwrapped to that
    ///   surviving child (a single-child split has no geometric meaning — its
    ///   one child fills the whole region);
    /// - a `Split` whose child list drops to ZERO becomes an empty `Split`
    ///   (carves nothing — the caller's float wrapper handles the empty-base
    ///   case), and so does a bare `Leaf(panel)`: a dock's only panel, or the
    ///   last docked panel under a float;
    /// - a `Tabbed` slot drops `panel` from its `panels` list;
    /// - a child of a `Split` that the removal emptied (the slot of its last
    ///   tab, a nested split of its last panel) goes with it, so its region
    ///   returns to the siblings;
    /// - a `Float` whose floated panel IS `panel` is replaced by its `base`
    ///   (the panel is being re-homed elsewhere, so the old float entry is
    ///   discarded), otherwise the removal recurses into the base.
    ///
    /// Returns `true` if a leaf/panel reference was found and removed. This is
    /// the sole structural mutator the drag/drop handlers call (the drop is the
    /// only mutator of the dock tree).
    pub fn remove_panel(&mut self, panel: DockPanelId) -> bool {
        match self {
            DockLayout::Leaf(id) => {
                let removed = *id == panel;
                if removed {
                    *self = DockLayout::empty();
                }
                removed
            }
            DockLayout::Tabbed { panels, active } => {
                // Capture the removed tab's position BEFORE the retain so we can
                // tell whether a tab strictly BEFORE the active one was dropped
                // (DOCK-CORE #29). `retain` only ever removes the single matching
                // id (panel ids are unique within a slot), so the first match is
                // the removed position.
                let removed_pos = panels.iter().position(|&p| p == panel);
                let before = panels.len();
                panels.retain(|&p| p != panel);
                let removed = panels.len() != before;
                if removed && !panels.is_empty() {
                    let a = active.peek();
                    // (#29) A tab BEFORE the active index was removed → the
                    // surviving tabs shift down by one, so DECREMENT active to
                    // keep the SAME panel visible (without this the visible tab
                    // silently switches to its neighbor).
                    if let Some(pos) = removed_pos {
                        if pos < a && a > 0 {
                            active.set(a - 1);
                        }
                    }
                    // Keep the active index in range after a removal so a later
                    // carve does not clamp to a stale slot (the pre-existing
                    // re-clamp; re-read `active` since the decrement above may
                    // have moved it).
                    let a = active.peek();
                    if a >= panels.len() {
                        active.set(panels.len() - 1);
                    }
                }
                removed
            }
            DockLayout::Split { children, .. } => {
                let mut removed = false;
                // Recurse into each child; one that the removal left without a
                // panel is dropped from the list. A slot the app declared empty
                // lost nothing here, so it stays.
                children.retain_mut(|child| {
                    let hit = child.layout.remove_panel(panel);
                    removed |= hit;
                    !(hit && child.layout.is_vacant())
                });
                // Collapse a now single-child split to its surviving child (a
                // single-child split fills the whole region; keeping it would
                // add a meaningless tree level).
                if children.len() == 1 {
                    let only = children.remove(0);
                    *self = only.layout;
                }
                removed
            }
            DockLayout::Float {
                panel: fp, base, ..
            } => {
                if *fp == panel {
                    // The floated panel itself is being re-homed — discard the
                    // float entry and replace with its base.
                    let base = std::mem::replace(base.as_mut(), DockLayout::empty());
                    *self = base;
                    true
                } else {
                    base.remove_panel(panel)
                }
            }
        }
    }

    /// **Dock `payload` INTO `target`'s region (the drag-rearrange drop).**
    ///
    /// Removes `payload`'s leaf from wherever it currently sits, then replaces
    /// `target`'s `Leaf` with a horizontal `Split [Leaf(target), Leaf(payload)]`
    /// so `payload` lands as a NEW region beside `target` (occupying the second
    /// half of `target`'s old region). This MOVES `payload`'s resolved arena
    /// rect into `target`'s region — the band-aid-immune
    /// `p64_dock_drag_into_region_moves_resolved_rect` observable.
    ///
    /// A no-op (returns without mutating) when `payload == target` (a panel
    /// can not be docked into itself — that gesture is the tear-to-float, routed
    /// to [`Self::float_panel`]) or when either id is absent.
    pub fn move_panel(&mut self, payload: DockPanelId, target: DockPanelId) {
        if payload == target {
            return;
        }
        // Pull `payload` out of its current placement first (so re-inserting it
        // beside `target` does not duplicate the leaf).
        if !self.remove_panel(payload) {
            return;
        }
        // Splice `payload` in beside `target`: turn `target`'s leaf into a
        // horizontal split of [target, payload].
        self.split_target_with(target, payload);
    }

    /// Replace the `Leaf(target)` anywhere in the tree with a horizontal
    /// `Split [Leaf(target), Leaf(addend)]`. Recurses through `Split` /
    /// `Tabbed` / `Float`. If `target` is not present (e.g. the tree is now a
    /// bare other leaf), the `addend` is grafted beside the whole tree so the
    /// move still lands `addend` in a real region rather than vanishing.
    fn split_target_with(&mut self, target: DockPanelId, addend: DockPanelId) {
        if self.try_split_target_with(target, addend) {
            return;
        }
        // `target` not found — graft `addend` beside the whole current tree so
        // it still resolves to a real (right-half) region; a tree with no panel
        // left has nothing to share the area with.
        if self.is_vacant() {
            *self = DockLayout::Leaf(addend);
            return;
        }
        let current = std::mem::replace(self, DockLayout::empty());
        *self = DockLayout::Split {
            axis: DockAxis::Horizontal,
            children: vec![
                DockNode::new(current, 1.0),
                DockNode::new(DockLayout::Leaf(addend), 1.0),
            ],
        };
    }

    /// The recursive worker for [`Self::split_target_with`]; returns `true` once
    /// the target was found and the `addend` was grafted beside the target's
    /// OWNING region.
    fn try_split_target_with(&mut self, target: DockPanelId, addend: DockPanelId) -> bool {
        match self {
            DockLayout::Leaf(id) => {
                if *id == target {
                    *self = DockLayout::Split {
                        axis: DockAxis::Horizontal,
                        children: vec![
                            DockNode::new(DockLayout::Leaf(target), 1.0),
                            DockNode::new(DockLayout::Leaf(addend), 1.0),
                        ],
                    };
                    true
                } else {
                    false
                }
            }
            DockLayout::Split { children, .. } => {
                for child in children.iter_mut() {
                    if child.layout.try_split_target_with(target, addend) {
                        return true;
                    }
                }
                false
            }
            // (#13) A drop onto a FLOATED panel grafts the addend beside the
            // float's OWNING region: wrap this `Float` node in a horizontal
            // `Split [Float, Leaf(addend)]` so the addend lands in this float's
            // slot (the second half), not beside the whole tree. If the target
            // is NOT the floated panel, recurse into the docked base as before.
            DockLayout::Float { panel, base, .. } => {
                if *panel == target && base.is_vacant() {
                    // Nothing is docked under the float: the addend takes the
                    // whole slot.
                    **base = DockLayout::Leaf(addend);
                    true
                } else if *panel == target {
                    let current = std::mem::replace(self, DockLayout::empty());
                    *self = DockLayout::Split {
                        axis: DockAxis::Horizontal,
                        children: vec![
                            DockNode::new(current, 1.0),
                            DockNode::new(DockLayout::Leaf(addend), 1.0),
                        ],
                    };
                    true
                } else if let DockLayout::Float { base, .. } = self {
                    base.try_split_target_with(target, addend)
                } else {
                    // Unreachable: `self` was a `Float` at the match head and the
                    // `if` branch did not replace it.
                    false
                }
            }
            // (#13) A drop onto a TAB-GROUPED target grafts the addend beside the
            // tab group's OWNING slot region: when `target` is one of this
            // `Tabbed` slot's panels, wrap the WHOLE `Tabbed` node in a
            // horizontal `Split [Tabbed, Leaf(addend)]`. The new `Split` occupies
            // the slot the `Tabbed` held (within the parent `Split`'s child
            // weight), so the addend lands ADJACENT to the tab group — NOT beside
            // the whole tree (the old whole-tree right-half graft). If `target`
            // is not in this group, report not-found so the recursion / the
            // caller's fallback continues.
            DockLayout::Tabbed { panels, .. } => {
                if panels.contains(&target) {
                    let current = std::mem::replace(self, DockLayout::empty());
                    *self = DockLayout::Split {
                        axis: DockAxis::Horizontal,
                        children: vec![
                            DockNode::new(current, 1.0),
                            DockNode::new(DockLayout::Leaf(addend), 1.0),
                        ],
                    };
                    true
                } else {
                    false
                }
            }
        }
    }

    /// **Tear `payload` OUT into the floating-overlay layer at `rect`
    /// (the tear-to-float drop).**
    ///
    /// Removes `payload`'s leaf from the docked tree, then wraps the remaining
    /// tree in a [`DockLayout::Float`] so the next carve places `payload` at
    /// `rect` in the in-window floating-overlay layer (over the docked grid)
    /// rather than its old docked region — the band-aid-immune
    /// `p64_dock_tear_to_float_moves_panel_into_overlay` observable. A no-op
    /// when `payload` is absent.
    pub fn float_panel(&mut self, payload: DockPanelId, rect: Rect) {
        if !self.remove_panel(payload) {
            return;
        }
        let base = std::mem::replace(self, DockLayout::empty());
        *self = DockLayout::Float {
            panel: payload,
            rect,
            base: Box::new(base),
        };
    }

    /// Whether this node holds no panel and no child: what a removal leaves of
    /// a slot whose last panel it took.
    fn is_vacant(&self) -> bool {
        match self {
            DockLayout::Tabbed { panels, .. } => panels.is_empty(),
            DockLayout::Split { children, .. } => children.is_empty(),
            DockLayout::Leaf(_) | DockLayout::Float { .. } => false,
        }
    }

    /// An empty docked tree (a zero-child `Split`) — used as the placeholder
    /// while a mutation swaps a node out, and as the base of a `Float` whose
    /// only panel was torn off. Carves nothing.
    fn empty() -> Self {
        DockLayout::Split {
            axis: DockAxis::Horizontal,
            children: Vec::new(),
        }
    }
}

/// Finitize a recorded rect before it is committed (DOCK-CORE #10). The origin
/// is replaced by `0` on any non-finite axis; the size is mapped through
/// [`finitize_length`] so it is finite and non-negative. A `Float`'s recorded
/// rect flows through here so a NaN/Inf/negative float rect can not commit a
/// corrupt panel placement.
fn finitize_rect(r: Rect) -> Rect {
    let x = if r.origin.x.is_finite() {
        r.origin.x
    } else {
        0.0
    };
    let y = if r.origin.y.is_finite() {
        r.origin.y
    } else {
        0.0
    };
    Rect::new(
        x,
        y,
        finitize_length(r.size.width),
        finitize_length(r.size.height),
    )
}

/// **The weights a `Split` carves its children by** — the ONE normalisation
/// both [`DockLayout::carve_regions`] and the dock's content floor
/// ([`DockLayout::floor_node`]) read, so the floor cannot drift from the
/// carve.
///
/// Each weight is clamped to a FINITE non-negative value (DOCK-CORE #10): a
/// `NaN` weight → 0, a `+Inf` (or `1e38` that overflows the sum to `+Inf`) → 0,
/// a negative → 0. Without this a `+Inf` weight survives `.max(0.0)`, drives
/// the total to `+Inf`, and every `extent * w / total` becomes `NaN`,
/// committing NaN-positioned panel rects that corrupt hit-test / damage /
/// paint. When the total is non-positive OR non-finite the split falls back
/// to EVEN weights. `total <= 0.0` catches zero/negative; the `!is_finite()`
/// arm catches a `NaN`/`Inf` total (which `<= 0.0` would silently pass —
/// `NaN <= 0.0` is false). The latter can only arise if a clamped sum still
/// overflows (defensive; the per-weight finitize already bounds each term) —
/// so the regions still lay out gap-free.
fn split_weights(children: &[DockNode]) -> Vec<f32> {
    let mut weights: Vec<f32> = children
        .iter()
        .map(|c| {
            if c.weight.is_finite() {
                c.weight.max(0.0)
            } else {
                0.0
            }
        })
        .collect();
    let total: f32 = weights.iter().sum();
    if total <= 0.0 || !total.is_finite() {
        weights = vec![1.0; children.len()];
    }
    weights
}
