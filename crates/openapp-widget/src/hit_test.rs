//! Hit-test traversal — depth-first AABB hit-test.
//!
//! Returns the **root-first** hit-test path from the root widget down to
//! the innermost widget whose AABB contains the test point. Index 0 is the
//! root; the last index is the innermost target; the slice `[1..]` is the
//! capture-phase ancestor chain; the reverse-walk is the bubble chain.
//! Consumed by the three-phase event dispatcher.
//!
//! # Simplifications
//!
//! - **Own-rect AABB.** A widget's OWN hittable region is its stored
//!   axis-aligned bounds. Children whose (transform-mapped, see below) point
//!   falls outside their stored bounds short-circuit; we never recurse into a
//!   parent whose bounds don't contain the point.
//! - **Half-open boundary** (per [`openapp_geo::Rect::contains`] and Q1).
//!   Adjacent rects share no pixels — the right/bottom edges are
//!   exclusive — so non-overlapping tile layouts can't double-claim.
//!
//! # Transform-aware descent
//!
//! [`crate::Widget::mapping`] returns an affine `T` applied to a node's
//! CHILDREN for painting (not to the node's own ink or bounds), anchored at
//! the node's own committed identity-frame origin `o`, so the effective
//! per-node child transform is `E = translate(o)·T·translate(−o)`
//! ([`effective_transform`]). Because paint brackets the child recursion in
//! `concat(E)` (transform-OUTER) then any scroll `translate(−off)`
//! (scroll-INNER), the hit-test descent inverts in mirror order: a node's OWN
//! rect is tested at the UNMAPPED point, and the point handed to the children
//! is `p_child = (E⁻¹·p) + off` — the inverse transform FIRST, then the scroll
//! offset. Nested transformed ancestors compose their `E⁻¹` down the descent
//! (rotations do not collapse to a single translation). An identity `T` takes
//! a byte-identical fast path — no matrix work, the unmapped point descends.
//!
//! A SINGULAR `E` (`E.invert() == None`, e.g. `scale(0, k)` collapses an axis)
//! makes the whole child subtree UNHITTABLE while the node itself stays
//! hittable — matching paint, which draws no children under a singular `E`
//! (paint and hit-test visit the same node set).
//!
//! Detached overlay roots (the [`WidgetBounds::overlay_z`] channel) start the
//! descent from identity — transforms never accumulate across detachment.
//!
//! # v1 limitations
//!
//! a11y bounds, IME caret-rect and cursor-rect consumers stay axis-aligned
//! (AABB) under a rotated / scaled subtree, and sticky-inside-a-rotated-subtree
//! is unsupported (the sticky pin math applies to the already-inverse-mapped
//! point but is itself untransformed).
//!
//! # Prepared bounds ownership
//!
//! The runtime owns one persistent [`WidgetBounds`] store. Layout publishes
//! authoritative bounds into it; opt-in widgets borrow read-only reactive handles
//! to those same entries. Overlay preparation commits placement and stacking
//! before painting or interaction. Prior-layout snapshots contain plain values
//! for comparisons and never replace the live sources.
//!
//! # Out of scope
//!
//! - Event dispatch — the dispatcher.
//! - Cursor-icon resolution — the runtime.
//! - `SceneNode` hit-test — `openapp-scene`.

use crate::widget_id_map::{WidgetIdMap, WidgetIdSet};
use openapp_signals::{ReadSignal, Signal};
use std::collections::HashSet;

use openapp_geo::{Affine, Point, Rect, Size, WidgetId};
type CommittedRect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
type CommittedPoint = openapp_geo::space::Point<openapp_geo::space::Committed>;

use crate::arena::WidgetArena;

/// A bounds entry has one authoritative value. Promotion replaces the plain
/// value with a signal rather than maintaining a separately writable mirror.
#[derive(Clone)]
enum BoundsEntry {
    Plain(CommittedRect),
    Reactive(Signal<Option<CommittedRect>>),
}

impl BoundsEntry {
    fn peek(&self) -> Option<CommittedRect> {
        match self {
            Self::Plain(rect) => Some(*rect),
            Self::Reactive(signal) => signal.peek(),
        }
    }
}

impl std::fmt::Debug for BoundsEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.peek().fmt(f)
    }
}

/// A read-only view of the same committed entries owned by WidgetBounds.
/// It retains no rectangles and cannot prolong their receiving window's life.
#[derive(Debug)]
pub(crate) struct BoundsRead(std::rc::Weak<std::cell::RefCell<WidgetIdMap<BoundsEntry>>>);
impl BoundsRead {
    pub(crate) fn get(&self, id: WidgetId) -> Option<CommittedRect> {
        self.0
            .upgrade()?
            .borrow()
            .get(&id)
            .and_then(BoundsEntry::peek)
    }
}

/// Authoritative committed bounds in window-local logical pixels.
///
/// Plain entries allocate no signals. Opt-in geometry consumers promote an entry
/// to a reactive source without creating a second writable rectangle. Layout
/// publication preserves that source, and teardown publishes absence before
/// retiring it. Generation changes cover bounds, eligibility and stacking; the
/// runtime also commits revisions for non-rect mapping inputs.
#[derive(Debug, Default)]
pub struct WidgetBounds {
    pub(crate) identity: std::rc::Rc<()>,
    map: std::rc::Rc<std::cell::RefCell<WidgetIdMap<BoundsEntry>>>,
    generation: std::cell::Cell<u64>,
    layout_seen: Option<WidgetIdSet>,
    /// The arena drop epoch last folded into `generation` (its change signal
    /// for drop membership; membership is read from
    /// `WidgetArena::in_dropping_subtree`).
    drop_epoch_seen: std::cell::Cell<u64>,
    /// Detached overlay roots in prepared bottom-to-top stacking order.
    /// Their rectangles live in the same authoritative map; this stores ids
    /// only. Preparation reconciles the live popup/modal/editor stacks, so
    /// dismissal and placement changes take effect without a paint pass.
    overlay_z: Vec<WidgetId>,
}

impl WidgetBounds {
    pub(crate) fn read(&self) -> BoundsRead {
        BoundsRead(std::rc::Rc::downgrade(&self.map))
    }

    /// Construct an empty bounds map.
    pub fn new() -> Self {
        Self {
            identity: std::rc::Rc::new(()),
            map: std::rc::Rc::default(),
            generation: std::cell::Cell::new(0),
            layout_seen: None,
            drop_epoch_seen: std::cell::Cell::new(0),
            overlay_z: Vec::new(),
        }
    }

    /// Insert / overwrite the bounds for a widget. Returns the previous
    /// value if any.
    pub fn insert(&mut self, id: WidgetId, bounds: CommittedRect) -> Option<CommittedRect> {
        if let Some(seen) = &mut self.layout_seen {
            seen.insert(id);
        }
        let previous = self.get(id);
        if previous == Some(bounds) {
            return previous;
        }
        let mut entries = self.map.borrow_mut();
        match entries.get_mut(&id) {
            Some(BoundsEntry::Reactive(signal)) => signal.set(Some(bounds)),
            _ => {
                entries.insert(id, BoundsEntry::Plain(bounds));
            }
        }
        drop(entries);
        self.invalidate_geometry();
        previous
    }

    /// Look up the stored bounds for a widget.
    ///
    /// Returns `None` when the widget has no bounds entry — hit-test treats
    /// this as "no bounds known, no hit." That keeps a partially-populated
    /// bounds map safe (e.g., during layout, before every widget has been
    /// sized).
    pub fn get(&self, id: WidgetId) -> Option<CommittedRect> {
        self.map.borrow().get(&id).and_then(BoundsEntry::peek)
    }

    pub(crate) fn get_observed(&self, id: WidgetId) -> Option<CommittedRect> {
        match self.map.borrow().get(&id) {
            Some(BoundsEntry::Reactive(signal)) => signal.get(),
            Some(BoundsEntry::Plain(_)) => panic!("child geometry requires a reactive canonical entry; declare GeometryMount::observe_child"),
            None => None,
        }
    }

    /// A value-only prior-generation snapshot for layout comparisons. This
    /// never aliases live signal cells and cannot mutate their authoritative value.
    pub(crate) fn snapshot(&self) -> Self {
        Self {
            identity: std::rc::Rc::new(()),
            map: std::rc::Rc::new(std::cell::RefCell::new(
                self.map
                    .borrow()
                    .iter()
                    .filter_map(|(id, entry)| {
                        entry.peek().map(|rect| (*id, BoundsEntry::Plain(rect)))
                    })
                    .collect(),
            )),
            generation: self.generation.clone(),
            layout_seen: None,
            drop_epoch_seen: self.drop_epoch_seen.clone(),
            overlay_z: self.overlay_z.clone(),
        }
    }

    /// Whether a layout publication is currently accumulating committed entries.
    pub(crate) fn layout_in_progress(&self) -> bool {
        self.layout_seen.is_some()
    }

    /// Fold a change of the arena's pending-drop set into the geometry
    /// generation. Readers ask `WidgetArena::in_dropping_subtree` whether a
    /// node is dropping.
    pub(crate) fn observe_drop_epoch(&self, epoch: u64) {
        if self.drop_epoch_seen.replace(epoch) != epoch {
            self.invalidate_geometry();
        }
    }

    /// Publish absence before window scope disposal, including handles retained
    /// outside the arena. Sources are retired rather than rebound on reuse.
    pub(crate) fn retire_all(&mut self) {
        let entries = std::mem::take(&mut *self.map.borrow_mut());
        let changed = !entries.is_empty() || !self.overlay_z.is_empty();
        for (_, entry) in entries {
            if let BoundsEntry::Reactive(signal) = entry {
                if signal.peek().is_some() {
                    signal.set(None);
                }
            }
        }
        self.overlay_z.clear();
        self.layout_seen = None;
        if changed {
            self.invalidate_geometry();
        }
    }

    /// Begin a layout publication without replacing existing reactive sources.
    /// The runtime must not flush subscribers until finish_layout completes.
    pub(crate) fn begin_layout(&mut self) {
        assert!(self.layout_seen.is_none(), "nested geometry publication");
        self.layout_seen = Some(WidgetIdSet::default());
    }

    /// Finish a layout publication. Live-but-unlaid-out reactive entries keep
    /// their source and publish None; explicit teardown uses remove instead.
    pub(crate) fn finish_layout(&mut self) {
        let Some(seen) = self.layout_seen.take() else {
            return;
        };
        let absent: Vec<_> = self
            .map
            .borrow()
            .keys()
            .filter(|id| !seen.contains(id))
            .copied()
            .collect();
        for id in absent {
            let entry = self.map.borrow().get(&id).cloned();
            match entry {
                Some(BoundsEntry::Reactive(signal)) => {
                    if signal.peek().is_some() {
                        signal.set(None);
                        self.invalidate_geometry();
                    }
                }
                Some(BoundsEntry::Plain(_)) => {
                    self.map.borrow_mut().remove(&id);
                    self.invalidate_geometry();
                }
                None => {}
            }
        }
    }

    /// The layout fast path republishes no entries and preserves current bounds.
    pub(crate) fn cancel_layout(&mut self) {
        self.layout_seen = None;
    }

    /// Temporarily withdraw geometry while retaining a mounted reader's source.
    /// Actual teardown uses `remove`, which retires that source permanently.
    pub(crate) fn unpublish(&mut self, id: WidgetId) {
        let present = self.get(id).is_some();
        let entry = self.map.borrow().get(&id).cloned();
        match entry {
            Some(BoundsEntry::Reactive(signal)) => {
                if present {
                    signal.set(None);
                }
            }
            Some(BoundsEntry::Plain(_)) => {
                self.map.borrow_mut().remove(&id);
            }
            None => {}
        }
        if present {
            self.invalidate_geometry();
        }
    }

    /// Bind an opt-in geometry consumer, including before its first layout.
    /// The returned handle cannot write framework-owned bounds.
    pub(crate) fn observe(&mut self, id: WidgetId) -> ReadSignal<Option<CommittedRect>> {
        let mut entries = self.map.borrow_mut();
        let entry = entries
            .entry(id)
            .or_insert_with(|| BoundsEntry::Reactive(Signal::new(None)));
        if let BoundsEntry::Plain(rect) = entry {
            *entry = BoundsEntry::Reactive(Signal::new(Some(*rect)));
        }
        match entry {
            BoundsEntry::Reactive(signal) => signal.read_only(),
            BoundsEntry::Plain(_) => unreachable!(),
        }
    }

    /// Retire bounds before disposing the widget's reactive scope. Existing
    /// readers observe None; a later binding gets a fresh source.
    pub(crate) fn remove(&mut self, id: WidgetId) -> Option<CommittedRect> {
        let entry = self.map.borrow_mut().remove(&id)?;
        let old = entry.peek();
        if let BoundsEntry::Reactive(signal) = entry {
            signal.set(None);
        }
        self.overlay_z.retain(|candidate| *candidate != id);
        self.invalidate_geometry();
        old
    }

    /// Revision of committed geometry, including non-rect input changes.
    pub(crate) fn generation(&self) -> u64 {
        self.generation.get()
    }

    pub(crate) fn invalidate_geometry(&self) {
        self.generation.set(
            self.generation
                .get()
                .checked_add(1)
                .expect("geometry generation exhausted"),
        );
    }

    /// Number of widgets with stored bounds.
    pub fn len(&self) -> usize {
        self.map
            .borrow()
            .values()
            .filter(|entry| entry.peek().is_some())
            .count()
    }

    /// Whether the bounds map is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Iterate the `(WidgetId, CommittedRect)` pairs in the bounds map.
    ///
    /// Test-support only (gated `#[cfg(any(test, feature =
    /// "__test-support"))]`) so the production surface of [`WidgetBounds`]
    /// stays read-only-by-id. Used by
    /// [`crate::Runtime::bounds_snapshot_for_test`] to snapshot the bounds
    /// keyed by the REAL arena ids the layout walk records (Defect E fix:
    /// the snapshot must enumerate this map directly rather than the
    /// synthetic-keyed `widget_to_node` sidecar). Iteration order follows
    /// the underlying `HashMap` and is therefore non-deterministic;
    /// consumers that need a stable order sort by `WidgetId`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn iter(&self) -> impl Iterator<Item = (WidgetId, CommittedRect)> + '_ {
        self.map
            .borrow()
            .iter()
            .filter_map(|(id, entry)| entry.peek().map(|rect| (*id, rect)))
            .collect::<Vec<_>>()
            .into_iter()
    }

    /// Iterate the `(WidgetId, CommittedRect)` pairs — ungated, crate-internal.
    ///
    /// Unlike the __test-support [`Self::iter`], this is available in production
    /// builds so [`crate::PaintCtx::iter_widget_bounds`] can expose the full
    /// bounds map to the Cmd+Shift+B layout-bounds debug overlay (the
    /// `debug-bounds-overlay` feature). Kept `pub(crate)` so the PUBLIC
    /// surface of [`WidgetBounds`] stays read-only-by-id (the `iter` above
    /// remains test-gated); only `PaintCtx` re-exposes it. Iteration order
    /// follows the underlying `HashMap` (non-deterministic); the overlay
    /// sorts by `WidgetId` for a stable per-box color/label.
    pub(crate) fn iter_pairs(&self) -> impl Iterator<Item = (WidgetId, CommittedRect)> + '_ {
        self.map
            .borrow()
            .iter()
            .filter_map(|(id, entry)| entry.peek().map(|rect| (*id, rect)))
            .collect::<Vec<_>>()
            .into_iter()
    }

    /// Clear the z-ordered detached-overlay channel.
    ///
    /// Used when overlay preparation changes the ordered live stack, so
    /// a popup removed from the popup stack since the last frame is dropped
    /// from the channel. See [`Self::overlay_z`] for the lifecycle contract.
    ///
    /// Production code (NOT test-gated): the overlay-wins behavior must apply
    /// to the production spatial hit-test, so the channel's mutation API
    /// ships in the production surface.
    pub fn clear_overlay_z(&mut self) {
        if !self.overlay_z.is_empty() {
            self.overlay_z.clear();
            self.invalidate_geometry();
        }
    }

    /// Record a detached-overlay id at the TOP of the z-order (appended last
    /// = topmost). Overlay preparation pushes popup ids in stack order so
    /// the top-of-stack popup ends up last. See [`Self::overlay_z`].
    pub fn push_overlay_z(&mut self, id: WidgetId) {
        if self.overlay_z.last() != Some(&id) {
            self.overlay_z.retain(|existing| *existing != id);
            self.overlay_z.push(id);
            self.invalidate_geometry();
        }
    }

    /// Iterate the detached-overlay ids from TOP-of-stack first
    /// (reverse z-order: last-pushed / topmost yielded first).
    ///
    /// [`hit_test`] walks this to give the topmost overlay first chance to
    /// claim a point before recursing into `root`.
    pub fn overlay_z_topmost_first(&self) -> impl Iterator<Item = WidgetId> + '_ {
        self.overlay_z.iter().rev().copied()
    }

    // `overlay_z` keeps stacking order only; root ownership lives in the arena.
}

/// Pointer coordinates retained in the recipient's committed-bounds space.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HitEntry {
    pub(crate) id: WidgetId,
    pub(crate) position: CommittedPoint,
}

#[derive(Debug)]
pub(crate) struct HitTestResult {
    pub(crate) generation: u64,
    pub(crate) entries: Vec<HitEntry>,
}

pub(crate) fn hit_test(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    root: WidgetId,
    point: Point,
) -> Vec<WidgetId> {
    hit_test_mapped(arena, bounds, root, point)
        .entries
        .into_iter()
        .map(|entry| entry.id)
        .collect()
}

#[cfg(any(test, feature = "__test-support"))]
thread_local! {
    /// `(hit tests, node visits)` since the last take: every
    /// [`hit_test_mapped`] call and every [`visit`] it makes (a node whose
    /// bounds are examined). The dispatch witnesses pin per-event work with it
    /// instead of wall-clock milliseconds.
    static HIT_TEST_COUNTS: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0)) };
}

/// **__test-support** — read AND reset `(hit tests, node visits)`. See
/// [`HIT_TEST_COUNTS`].
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn take_hit_test_counts() -> (u64, u64) {
    HIT_TEST_COUNTS.with(|c| c.replace((0, 0)))
}

/// Walk the widget tree depth-first from `root` and return the hit-test
/// path from `root` to the innermost widget whose AABB contains `point`.
///
/// **Returned vec ordering:** root-first. Index 0 is `root`; the last
/// index is the innermost target; the slice `[1..]` is the ancestor chain
/// (capture order); the reversed slice walked in reverse is the bubble
/// chain.
///
/// **Empty result:** an empty `Vec` means `point` is not even inside
/// `root`'s bounds — or `root` has no bounds entry in `bounds`. Callers
/// (the dispatcher) treat this as "the event hits nothing" and drop
/// the spatial event.
///
/// **Single-element result:** `point` is inside `root` but no child claims
/// it; root is both the only ancestor AND the target.
///
/// **Own-rect AABB + transform-aware descent.** Bounds come from the sidecar
/// [`WidgetBounds`] map (the layout pass populates it). A widget's OWN rect is
/// tested at the UNMAPPED `point`; a widget whose stored bounds don't contain
/// `point` is not visited and neither are its descendants. When a node carries
/// a non-identity [`crate::Widget::mapping`] the child descent maps the point
/// by the inverse effective transform (`p_child = (E⁻¹·p) + off`, see the
/// module header); a singular `E` makes its children unhittable while the node
/// stays hit.
///
/// **Half-open boundary** per [`openapp_geo::Rect::contains`]
/// (questions.md Q1, APPROVED). A point on the right or bottom edge of a
/// rect is NOT inside it. This is load-bearing for non-overlap proptests:
/// adjacent rects don't double-claim the shared edge.
///
/// **Reverse iteration over children.** Later-declared siblings are
/// painted on top per the renderer's stable-order pass; hit-test inspects
/// them first so the topmost paints take precedence on overlap. Hit-testing
/// is AABB-strict and the proptest uses non-overlapping rects, so the
/// proptest does not exercise the reversal.
pub(crate) fn hit_test_mapped(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    root: WidgetId,
    point: Point,
) -> HitTestResult {
    #[cfg(any(test, feature = "__test-support"))]
    HIT_TEST_COUNTS.with(|c| {
        let (tests, visits) = c.get();
        c.set((tests + 1, visits));
    });
    arena.mappings.publish(arena, bounds);
    // P4.13 popup-overlay-z — detached-overlay z-order consult.
    //
    // A runtime-mounted popup is a DETACHED overlay: a standalone arena
    // widget, NOT a `Widget::children` descendant of `root`. The `visit`
    // recursion below can never *reach* it (it only walks ids reachable from
    // `root` through `children()`), even though its resolved rect IS present
    // in `bounds` (overlay preparation commits it). So BEFORE recursing
    // into `root`, walk the z-ordered overlay channel topmost-first: the
    // first overlay whose stored rect contains `point` claims the hit, and
    // we `visit` from that overlay's own id so the returned path tail is the
    // innermost hit INSIDE the overlay (the popup id for a leaf-content
    // popup, or a deeper content widget if the popup body has children).
    //
    // This is genuine occlusion, not a fallback: the overlay is consulted
    // FIRST, so a point inside both an overlay and the underlying content
    // resolves to the overlay (topmost-overlay-wins z-order parity with the
    // production popup-stack dispatch intercept). If no overlay claims the
    // point, we fall through to the byte-identical root recursion — so the
    // no-popup case (empty channel) is unaffected.
    for overlay_id in bounds.overlay_z_topmost_first() {
        let Some(rect) = bounds.get(overlay_id) else {
            // Stale channel entry with no rect yet — skip; the next preparation
            // reconciles the live stack.
            continue;
        };
        let Some(mapping) = recipient_mapping_from_published(arena, bounds, overlay_id) else {
            continue;
        };
        let Some(overlay_point) = mapping.try_map_position(point) else {
            continue;
        };
        if rect.contains(overlay_point) {
            let mut path = Vec::new();
            // Reuse the SAME recursion rooted at the overlay id. A leaf
            // overlay (e.g. a `FixedLeaf` popup body) yields `[overlay_id]`;
            // a container overlay yields the deeper hit tail.
            if visit(arena, bounds, overlay_id, overlay_point, &mut path, None) {
                return HitTestResult {
                    generation: bounds.generation(),
                    entries: path,
                };
            }
        }
    }

    let mut entries = Vec::new();
    if let Some(point) = recipient_mapping_from_published(arena, bounds, root)
        .and_then(|m| m.try_map_position(point))
    {
        visit(arena, bounds, root, point, &mut entries, None);
    }
    HitTestResult {
        generation: bounds.generation(),
        entries,
    }
}

/// The root-recursion half of [`hit_test`] — walk ONLY `root`'s subtree
/// (`Widget::children`), WITHOUT consulting the detached-overlay z-channel.
///
/// [`hit_test`] consults the overlay channel first (so a point under an open
/// popup resolves to the popup and never reaches the underlying root walk).
/// The `hit_chain` explainer wants BOTH tiers as separate candidate
/// lists — the popup subtree(s) AND the occluded root candidate underneath —
/// so it drives each subtree through this overlay-free walk itself and tags
/// the tiers. Returns the root→leaf path (index `0` is `root`, last is the
/// innermost hit); empty when `point` is outside `root`.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn hit_test_subtree(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    root: WidgetId,
    point: Point,
) -> Vec<WidgetId> {
    arena.mappings.publish(arena, bounds);
    let mut path = Vec::new();
    if let Some(point) = recipient_mapping_from_published(arena, bounds, root)
        .and_then(|m| m.try_map_position(point))
    {
        visit(arena, bounds, root, point, &mut path, None);
    }
    path.into_iter().map(|entry| entry.id).collect()
}

/// STICKY-ON-SCROLL (v1) — the nearest enclosing scroll viewport's context,
/// threaded down the [`visit`] recursion so a sticky child
/// ([`Widget::mapping`]) can be tested at its PINNED position.
///
/// Set (replacing any outer value — nearest-viewport binding) when the
/// descent crosses a viewport ([`Widget::mapping`] `Some`); carries
/// that viewport's committed bounds + its OWN offset, the two inputs (with
/// the sticky node's own and its parent's committed rects, both available
/// at the parent's recursion frame) of the shared
/// [`crate::widget::sticky_pin_y`] helper — the SAME pin the deferred paint
/// applies, so paint and hit-test stay in lockstep by construction.
#[derive(Clone, Copy)]
struct StickyHitCtx {
    /// The viewport's committed bounds (window-absolute — a viewport's own
    /// bounds carry no scroll shift).
    viewport_rect: CommittedRect,
    /// The viewport's own scroll offset (NOT accumulated across nesting —
    /// committed bounds are anchored per-viewport).
    off: openapp_geo::space::Point<openapp_geo::space::Content>,
}

/// Geometric interior of the square or uniform-rounded child clip. Outer
/// rectangle edges retain Rect's half-open convention.
pub(crate) fn child_clip_contains(clip: crate::widget::ChildClip, point: CommittedPoint) -> bool {
    let rect = clip.band;
    if !rect.contains(point) {
        return false;
    }
    let radius = rect.normalized_corner_radius(clip.corner_radius);
    if radius <= 0.0 {
        return true;
    }
    let x = point.x - rect.origin.x;
    let y = point.y - rect.origin.y;
    let dx = x - x.clamp(radius, rect.size.width - radius);
    let dy = y - y.clamp(radius, rect.size.height - radius);
    dx * dx + dy * dy <= radius * radius
}

/// Recursive visitor returning `true` if `id` was added to `path`.
///
/// On a hit, pushes `id` onto `path` and recurses into children
/// (reverse-iterated so the topmost-painted sibling wins on overlap). The
/// first child that claims the point short-circuits further sibling
/// inspection; the path's last element is always the innermost hit.
///
/// Returns `false` (no hit, no push) when `id` has no bounds, its bounds do
/// not contain `point`, it is stale, OR it declares itself pointer-transparent
/// via [`crate::Widget::mapping`] (a closed modal dialog) — in the last
/// case the widget is present + bounded + covers the point but is skipped so
/// the caller's sibling loop falls through to the sibling underneath.
fn visit(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    id: WidgetId,
    point: CommittedPoint,
    path: &mut Vec<HitEntry>,
    sticky_ctx: Option<StickyHitCtx>,
) -> bool {
    #[cfg(any(test, feature = "__test-support"))]
    HIT_TEST_COUNTS.with(|c| {
        let (tests, visits) = c.get();
        c.set((tests, visits + 1));
    });
    if arena.in_dropping_subtree(id) {
        return false;
    }
    let Some(rect) = bounds.get(id) else {
        // No bounds entry — treat as "no hit." Keeps a partially-populated
        // bounds map safe during layout.
        return false;
    };
    if !rect.contains(point) {
        return false;
    }

    let Some(_) = arena.get(id) else {
        // Stale id in `bounds` (widget removed from arena since the last
        // layout pass). Treat as "no hit"; the next layout pass will
        // reconcile.
        return false;
    };

    // Pointer-transparency opt-out (`Widget::mapping`). A widget that
    // is present + bounded + covers the point but declares itself
    // hit-transparent (a CLOSED modal dialog left mounted in the tree)
    // contributes NO hit region: it is not pushed onto `path` and its subtree
    // is not descended, so the caller's sibling loop continues to the
    // earlier-declared sibling underneath it. This is the hit-test sibling of
    // the paint-side `clip_children` suppression — a closed dialog is
    // paint-transparent AND pointer-transparent, so an app can leave it
    // mounted and just toggle `visible`. Default `false` ⇒ ordinary widgets
    // are byte-identical to pre-hook behavior.
    if arena.mapping_for(id, rect).skip {
        return false;
    }

    // Enumerate the HIT-TEST children once. `hit_test_children()` defaults to
    // `children()`, so leaf widgets push nothing and ordinary container
    // widgets behave byte-identically. A widget that keeps a child alive in
    // `children()` for deferred teardown (CrossFade's fading-OUT subtree) can
    // EXCLUDE it from the hit-test path here without leaking its slots. p58-11.
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(selected) = arena.mapping_for(id, rect).hit_children {
        child_ids = selected;
    } else {
        arena.structural_children(id, &mut child_ids);
    }

    let path_start = path.len();
    let hit_self = arena.mapping_for(id, rect).hit_self;
    path.push(HitEntry {
        id,
        position: point,
    });
    // Keep ancestors for a real child hit, but roll this whole branch back
    // when only a children-only container's own rectangle would claim it.
    let finish_self = |path: &mut Vec<HitEntry>| {
        if !hit_self {
            path.truncate(path_start);
        }
        hit_self
    };

    // Paint clips children in this node's frame before its transform/scroll.
    // The node's own hit remains valid outside its child clip.
    if arena
        .mapping_for(id, rect)
        .clip
        .is_some_and(|clip| !child_clip_contains(clip, point))
    {
        return finish_self(path);
    }

    // ── Transform-aware child descent (mirror of the paint `concat(E)`). ──
    //
    // `Widget::mapping()` (widget.rs:396) is an affine `T` applied to a
    // node's CHILDREN for painting — NOT to the node's own ink or bounds —
    // anchored at the node's own committed identity-frame origin `o`, so the
    // effective per-node child transform is `E = translate(o)·T·translate(−o)`
    // ([`effective_transform`]). The node's OWN rect was already tested above
    // at the UNMAPPED `point` (the transform touches children only, so the
    // node's own hittable region is its stored AABB). To descend into the
    // children we map the point INTO child space by `E⁻¹` — the inverse of the
    // paint `concat(E)`, exactly as the scroll offset below inverts the paint
    // `translate(−off)`. Identity `T` ⇒ the unmapped point, a byte-identical
    // fast path for every shipped widget (`is_identity()` short-circuits before
    // any matrix work).
    //
    // SINGULAR `E` (`invert() == None`, e.g. `scale(0, k)` collapses an axis):
    // paint draws NO children (they map to a degenerate line/point), so
    // hit-test agrees and makes the WHOLE child subtree unhittable — the node
    // itself was already pushed and stays hit. Paint and hit-test must agree on
    // the node set (the ship-gate, ARCH §5.2:676), and returning here with only
    // `id` on the path is exactly that agreement.
    let t = arena.mapping_for(id, rect).transform;
    let inv_mapped = if t.is_identity() {
        point
    } else {
        match effective_transform(rect.origin, t).invert() {
            Some(inv) => inv.transform_point(point),
            None => return finish_self(path),
        }
    };

    // ── Scroll-offset-aware descent (mirror of the paint translate). ──
    //
    // A SCROLL VIEWPORT returns `Some(off)` from `Widget::mapping()`
    // (the GENERIC `ScrollArea` content path — the virtualized
    // `ListView`/`Tree`/`VirtualList` return the trait `None` and do their
    // own offset accounting inside `handle`, so they are NEVER reached here
    // and CANNOT be double-compensated). The arena `paint_subtree` recursion
    // (`runtime.rs:9583-9604`) paints that viewport's content children under
    // `translate(−off.x, −off.y)` while their committed bounds are anchored
    // OFFSET-FREE at the viewport origin (`shadow.rs::absolute_rects`). The
    // sidecar `WidgetBounds` therefore never see the `(−offset)` shift.
    //
    // To resolve a click against those offset-free bounds we must map the
    // pointer INTO content space — the inverse of the paint translate: add
    // `off` to the point before testing/recursing into the children. We read
    // `scroll_offset()` with the EXACT same guard the paint translate uses
    // (`if let Some(off) = widget.mapping().resolve(openapp_geo::LayoutDirection::Ltr, openapp_geo::Rect::default()).scroll`), so paint and hit-test
    // stay in lockstep — a child painted at `bounds.y + i − off.y` is hit by
    // the screen point `p` exactly when `p + off` falls inside its
    // offset-free committed band.
    //
    // TRANSFORM + SCROLL compose in mirror order. Paint brackets the child
    // recursion transform-OUTER / scroll-INNER (`p_screen = E·Tr(−off)·
    // p_content`), so the descent inverts as `p_content = Tr(off)·E⁻¹·
    // p_screen` — i.e. `E⁻¹` FIRST (already applied above, giving
    // `inv_mapped`), THEN `+ off`. So we add the scroll offset to `inv_mapped`,
    // NOT to the raw `point`; on a transform-free viewport `inv_mapped ==
    // point` and this is byte-identical to the pre-transform `point + off`.
    //
    // The viewport's OWN bounds (tested at the un-shifted `point` above) are
    // committed at absolute window coords, so they are NOT shifted — only the
    // CHILD recursion shifts. The offset is added ONLY along this scroll
    // viewport's children descent, so sibling/overlay subtrees (consulted via
    // the separate `overlay_z` channel / other branches of the recursion)
    // are never perturbed. NESTED scroll viewports compose: each viewport
    // adds its own `off` as the descent passes through it, so the shift
    // ACCUMULATES down the chain exactly as the paint translates accumulate.
    // w5-104 — paint cuts a scroll viewport's children to its DECLARED clip
    // (in the node's frame, inside the transform, before the scroll
    // translate), so a point outside that clip reaches no child: what is not
    // painted is not hit. The node's own hit stands.
    if arena.mapping_for(id, rect).scroll.is_some()
        && !crate::paint::scroll_clip(arena, id, rect)
            .unwrap_or_else(|bounds| bounds)
            .contains(inv_mapped)
    {
        return true;
    }
    let (child_point, child_sticky_ctx) = match arena.mapping_for(id, rect).scroll {
        Some(off) => (
            CommittedPoint::new(inv_mapped.x + off.x, inv_mapped.y + off.y),
            // STICKY-ON-SCROLL (v1): entering a viewport's child descent
            // (re)binds the sticky context — nearest (innermost) viewport
            // wins, exactly as the paint deferral's frame STACK binds a
            // sticky node to its top-of-stack frame.
            Some(StickyHitCtx {
                viewport_rect: rect,
                off,
            }),
        ),
        None => (inv_mapped, sticky_ctx),
    };

    // ── STICKY-ON-SCROLL (v1) — sticky children tested FIRST, at their
    // PINNED position (mirror of painted-last). ──
    //
    // Inside a viewport descent, a child subtree whose root is sticky is
    // painted DEFERRED by `paint_subtree` — after the viewport's in-flow
    // content, under an extra `translate(0, pin_y)`. The hit-test mirror is
    // exact and double-sided:
    //   1. ORDER — painted last ⇒ tested first (before every in-flow
    //      sibling), reverse-iterated among the sticky children themselves
    //      (a later-recorded sticky paints later ⇒ wins on overlap);
    //   2. GEOMETRY — the point maps by `−pin_y` (inverse of paint's
    //      `+pin_y`), computed by the SAME shared `sticky_pin_y` helper
    //      with the SAME inputs (child rect, this node's rect — the sticky
    //      node's parent — and the nearest viewport's rect + own offset),
    //      so a pixel painted pinned is hit exactly there. `pin_y == 0`
    //      (not yet pinned) degenerates to the unmapped point — only the
    //      test ORDER differs, mirroring the unconditional paint deferral.
    // The recursion into a sticky subtree passes `None` for the context:
    // a sticky node nested INSIDE a deferred sticky subtree gets no pin of
    // its own (it painted inline there, riding the outer pin — the
    // documented v1 restriction), while a nested VIEWPORT inside the
    // subtree re-binds a fresh context for its own descendants, exactly as
    // its fresh paint frame does.
    //
    // With NO viewport ancestor (`child_sticky_ctx == None`) sticky
    // children take the ordinary loop below — byte-identical resolution to
    // a plain widget (the no-op degradation).
    if let Some(sctx) = child_sticky_ctx {
        for &child in child_ids.iter().rev() {
            // Fix #2 (C) — an overlay root (a modal, popup, grid editor or
            // presenter) is owned by the runtime's overlay pass (consulted
            // window-wide via `overlay_z` above), so the normal child recursion
            // must skip it AND its subtree. This is airtight belt-and-suspenders:
            // `overlay_z` already claims every window point for a mounted
            // overlay, but skipping here kills the double-hit edge where a
            // nested container overlaps the centered card. w6-03a — read from
            // the node's lifecycle state, with a hidden placement and a
            // pending drop (`WidgetArena::skipped_by_child_walk`).
            if arena.skipped_by_child_walk(child) {
                continue;
            }
            if arena
                .mapping_for(child, CommittedRect::default())
                .sticky
                .is_none()
            {
                continue;
            }
            let Some(child_rect) = bounds.get(child) else {
                continue;
            };
            let pin_y = crate::widget::sticky_pin_y(child_rect, rect, sctx.viewport_rect, sctx.off);
            let pinned_point = CommittedPoint::new(child_point.x, child_point.y - pin_y);
            if visit(arena, bounds, child, pinned_point, path, None) {
                return true;
            }
        }
    }

    // Reverse iteration: later-declared children paint on top, so they get
    // first hit-test chance on overlap. Sticky children were consumed by
    // the pinned pass above (they paint ONLY at the pinned position, so
    // they must not also claim their unpinned committed band here).
    for &child in child_ids.iter().rev() {
        // Fix #2 (C) — skip an overlay root in the normal recursion (see the
        // sticky arm above). w3-16 — and a child its container placed HIDDEN,
        // subtree included (w6-03a: one lifecycle read).
        if arena.skipped_by_child_walk(child) {
            continue;
        }
        if child_sticky_ctx.is_some()
            && arena
                .mapping_for(child, CommittedRect::default())
                .sticky
                .is_some()
        {
            continue;
        }
        if visit(arena, bounds, child, child_point, path, child_sticky_ctx) {
            return true;
        }
    }
    finish_self(path)
}

#[cfg(test)]
thread_local! {
    pub(crate) static VIEWPORT_FOLD_EDGES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static VIEWPORT_CLIP_STORAGE_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Shared window/recipient conversion. The translation branch preserves the
/// existing byte-exact additive path; affine recipients share the full inverse.
#[derive(Clone, Debug)]
pub(crate) struct RecipientMapping {
    pub(crate) window_map: Option<Affine>,
    pub(crate) delta: Point,
    inverse: Option<Affine>,
    singular_map: Option<Affine>,
    // Captured at each ancestor's prefix during the SAME recipient descent.
    // Reverse iteration preserves the historical nearest-ancestor clip order.
    ancestor_clips: Option<std::rc::Rc<[Rect]>>,
    viewport_ancestors_visible: bool,
}

impl RecipientMapping {
    pub(crate) fn is_invertible(&self) -> bool {
        self.singular_map.is_none()
    }
    pub(crate) fn map_position(&self, window: Point) -> CommittedPoint {
        match self.inverse {
            Some(inverse) => {
                let [a, b, c, d, e, f] = inverse.as_array();
                CommittedPoint::new(
                    a * window.x + c * window.y + e,
                    b * window.x + d * window.y + f,
                )
            }
            None => CommittedPoint::new(window.x + self.delta.x, window.y + self.delta.y),
        }
    }
    /// Fallible conversion for declarative geometry. Dispatch's existing
    /// singular additive fallback remains confined to `map_position`.
    pub(crate) fn try_map_position(&self, window: Point) -> Option<CommittedPoint> {
        if self.singular_map.is_some() || !window.x.is_finite() || !window.y.is_finite() {
            return None;
        }
        let point = self.map_position(window);
        (point.x.is_finite() && point.y.is_finite()).then_some(point)
    }
    /// Map committed-space ink or accessibility bounds back to window space.
    pub(crate) fn map_rect_to_window(&self, rect: CommittedRect) -> Rect {
        map_recipient_rect_to_window(self.window_map.or(self.singular_map), self.delta, rect)
    }
}

impl RecipientMapping {
    /// Project the native Window viewport into this recipient's committed
    /// content using the clips captured by the same mapping descent.
    pub(crate) fn content_of(&self, viewport: Rect, rect: CommittedRect) -> Option<CommittedRect> {
        let visible = self.visible_window_rect(viewport, rect)?;
        rect.intersection(self.window_rect_to_committed(visible))
    }

    /// Visible native AABB from this same recipient descent. Keep ancestor
    /// clipping in its actual Window frame; inverse/forward AABB round trips
    /// can regrow clipped ink under a rotation or shear.
    pub(crate) fn visible_window_rect(&self, viewport: Rect, rect: CommittedRect) -> Option<Rect> {
        if !self.viewport_ancestors_visible {
            return None;
        }
        let mut visible = self.map_rect_to_window(rect).intersection(viewport)?;
        if let Some(clips) = &self.ancestor_clips {
            for clip in clips.iter().rev() {
                visible = visible.intersection(*clip)?;
            }
        }
        Some(visible)
    }

    /// The shared inverse rectangle projection; viewport clipping and Frame
    /// conversion both consume this same four-corner arithmetic.
    pub(crate) fn window_rect_to_committed(&self, window: Rect) -> CommittedRect {
        // Keep all four corners and the existing singular additive fallback.
        let x = window.origin.x;
        let y = window.origin.y;
        let r = x + window.size.width;
        let b = y + window.size.height;
        let points =
            [(x, y), (r, y), (x, b), (r, b)].map(|(x, y)| self.map_position(Point::new(x, y)));
        let left = points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
        let top = points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let right = points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
        let bottom = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
        CommittedRect::new(left, top, right - left, bottom - top)
    }
}
fn map_recipient_rect_to_window(map: Option<Affine>, delta: Point, rect: CommittedRect) -> Rect {
    match map {
        Some(map) => committed_rect_to_window(map, rect),
        None => Rect {
            origin: Point::new(rect.origin.x - delta.x, rect.origin.y - delta.y),
            size: rect.size,
        },
    }
}

/// Map any recipient, including a captured widget outside its own hit region.
/// Singular captured targets preserve the dispatcher's finite additive fallback.
pub(crate) fn recipient_mapping(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    id: WidgetId,
) -> Option<RecipientMapping> {
    arena.mappings.publish(arena, bounds);
    recipient_mapping_from_published(arena, bounds, id)
}

/// Reuse committed mappings at publication completion, without running sources.
pub(crate) fn recipient_mapping_from_published(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    id: WidgetId,
) -> Option<RecipientMapping> {
    if arena.in_dropping_subtree(id) {
        return None;
    }
    let chain = recipient_ancestry(arena, bounds, id);
    recipient_mapping_for_chain(arena, bounds, &chain, None)
}

/// One shared ancestry definition for publication and recipient conversion.
pub(crate) fn recipient_ancestry(
    arena: &WidgetArena,
    _bounds: &WidgetBounds,
    id: WidgetId,
) -> Vec<WidgetId> {
    // Reconstruct the same root-to-recipient descent as hit testing. Detached
    // overlays are identity roots even when their mounted node has an arena parent.
    let mut chain = vec![id];
    let mut current = id;
    let mut visited = HashSet::from([id]);
    while !matches!(arena.state(current), crate::NodeState::Overlay { .. }) {
        let Some(parent) = arena.parent_of(current) else {
            break;
        };
        assert!(
            visited.insert(parent),
            "cycle in geometry recipient ancestry"
        );
        chain.push(parent);
        current = parent;
    }
    chain.reverse();
    chain
}

/// AX visibility follows the same recipient ancestry/overlay boundaries as
/// geometry. Pointer transparency and clips are intentionally not AX opt-outs.
/// This reader never evaluates widget-authored Mapping sources.
pub(crate) fn mapping_visible_from_published(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    id: WidgetId,
) -> bool {
    let _ = bounds; // the canonical Mapping publication is arena-owned
    arena.subtree_visible(id)
}

/// Consume a previously collected chain. `own_sticky` supplies the current
/// recipient declaration while it is being resolved; other callers consume
/// the already-published sticky value exactly as before.
pub(crate) fn recipient_mapping_for_chain(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    chain: &[WidgetId],
    own_sticky: Option<Option<crate::StickyEdge>>,
) -> Option<RecipientMapping> {
    let mut window_map = Affine::IDENTITY;
    let mut delta = Point::new(0.0, 0.0);
    let mut transformed = false;
    let mut sticky_ctx = None;
    let mut ancestor_clips = Vec::new();
    let mut viewport_ancestors_visible = true;
    for pair in chain.windows(2) {
        #[cfg(test)]
        VIEWPORT_FOLD_EDGES.with(|n| n.set(n.get() + 1));
        let parent = pair[0];
        let child = pair[1];
        let published = arena.mappings.published(parent);
        viewport_ancestors_visible &= published.as_ref().is_some_and(|m| m.visible);
        if let Some(clip) = published.as_ref().and_then(|m| m.clip) {
            // The old viewport walk requested this ancestor's mapping only
            // for a clip, and an excluded clip owner made that request fail.
            viewport_ancestors_visible &= !arena.in_dropping_subtree(parent);
            ancestor_clips.push(map_recipient_rect_to_window(
                transformed.then_some(window_map),
                delta,
                clip.band,
            ));
        }
        let parent_mapping = published.unwrap_or_default();
        let Some(_widget) = arena.get(parent) else {
            continue;
        };
        let rect = bounds.get(parent).unwrap_or_default();
        let transform = parent_mapping.transform;
        if !transform.is_identity() {
            transformed = true;
            window_map = window_map.compose(effective_transform(rect.origin, transform));
        }
        // Declared child viewports paint their clip inside the parent's
        // transform, before applying its scroll translation. Keep that exact
        // boundary in this same recipient fold; Mapping.clip above is a
        // separate, earlier clip and must remain independent.
        if let Some(viewport) = arena
            .scroll_viewport_for(parent)
            .filter(|v| v.has_children())
        {
            viewport_ancestors_visible &= !arena.in_dropping_subtree(parent);
            ancestor_clips.push(map_recipient_rect_to_window(
                transformed.then_some(window_map),
                delta,
                viewport.committed_clip(rect),
            ));
        }
        if let Some(off) = parent_mapping.scroll {
            window_map = window_map.compose(Affine::translate(-off.x, -off.y));
            delta.x += off.x;
            delta.y += off.y;
            sticky_ctx = Some(StickyHitCtx {
                viewport_rect: rect,
                off,
            });
        }
        let sticky = if Some(&child) == chain.last() {
            own_sticky.unwrap_or_else(|| arena.mappings.published(child).unwrap_or_default().sticky)
        } else {
            arena.mappings.published(child).unwrap_or_default().sticky
        };
        if sticky.is_some() {
            if let Some(context) = sticky_ctx.take() {
                if let Some(child_rect) = bounds.get(child) {
                    let pin_y = crate::widget::sticky_pin_y(
                        child_rect,
                        rect,
                        context.viewport_rect,
                        context.off,
                    );
                    window_map = window_map.compose(Affine::translate(0.0, pin_y));
                    delta.y -= pin_y;
                }
            }
        }
    }
    let ancestor_clips = if ancestor_clips.is_empty() {
        None
    } else {
        #[cfg(test)]
        VIEWPORT_CLIP_STORAGE_BUILDS.with(|n| n.set(n.get() + 1));
        Some(std::rc::Rc::<[Rect]>::from(ancestor_clips))
    };
    if transformed {
        if let Some(inverse) = window_map.invert() {
            return Some(RecipientMapping {
                window_map: Some(window_map),
                inverse: Some(inverse),
                singular_map: None,
                ancestor_clips,
                viewport_ancestors_visible,
                delta: Point::new(0.0, 0.0),
            });
        }
    }
    Some(RecipientMapping {
        window_map: None,
        inverse: None,
        singular_map: transformed.then_some(window_map),
        ancestor_clips,
        viewport_ancestors_visible,
        delta,
    })
}

// ─── Transform-tree composition helpers (transform-aware paint/hit/damage) ──
//
// These are the shared geometry primitives the paint, hit-test and damage
// passes all consume now that the non-identity-transform forbid is lifted.
// They live here (next to `visit`) but are `pub(crate)` so `runtime.rs`
// (paint_subtree / compute_damage_set / the skip_self filter) reaches the
// SAME math — one source of truth keeps paint and hit-test agreeing on the
// mapped node geometry (the ship-gate, ARCH §5.2:879 / :676).
//
// `effective_transform` is consumed by the paint walk, the `visit` hit-test
// descent above and `compute_damage_set`'s per-hop up-walk (which interleaves
// each ancestor's `E` with its scroll/clip fold); `accumulated_paint_transform_for`
// is consumed by the `paint_subtree` `skip_self` filter (which needs the whole
// ROOT→NODE product at once).

/// The effective per-node CHILD transform `E = translate(o) · T · translate(−o)`.
///
/// `T = widget.mapping().resolve(openapp_geo::LayoutDirection::Ltr, openapp_geo::Rect::default()).transform` is, by contract (widget.rs:396), an affine applied
/// to the widget's CHILDREN for painting — not to the widget's own ink or
/// bounds. Anchoring `T` at the widget's own committed identity-frame origin
/// `o` (`bounds.get(id).origin`) cancels the ancestor translations already
/// folded into `o`, so `T` rotates/scales/shears the children ABOUT the
/// widget's own frame origin rather than about the window origin. That
/// anchoring is exactly what keeps layout untouched: the identity-frame
/// absolute bounds `shadow.rs::absolute_rects` already stores (a
/// translation-only walk) stay valid, because `E` reduces to a pure re-basis
/// around `o`.
///
/// For an identity `T` this collapses to EXACTLY the identity:
/// `translate(o) · translate(−o)` sums each component `o + (−o) = 0` with no
/// float drift (same magnitude, opposite sign), so the transform-free paint /
/// hit / damage fast paths stay byte-identical. A singular `T` (e.g.
/// `scale(0, k)`) yields a singular `E` whose [`Affine::invert`] returns
/// `None` — the caller uses that to make the children un-paintable AND
/// un-hittable in lockstep.
// Consumed by the paint walk + damage mapping in `runtime.rs` and the `visit`
// hit-test descent above.
pub(crate) fn effective_transform<S>(origin: openapp_geo::space::Point<S>, t: Affine) -> Affine {
    Affine::translate(origin.x, origin.y)
        .compose(t)
        .compose(Affine::translate(-origin.x, -origin.y))
}

/// The accumulated ROOT→NODE paint transform `M` mapping a point in `id`'s own
/// content frame to window/screen space — the transform-aware generalization
/// of [`crate::runtime::accumulated_scroll_offset_for`].
///
/// Paint composes each ancestor's contribution transform-OUTER / scroll-INNER
/// (`paint_subtree` does `concat(E)` then the scroll bracket `translate(−off)`
/// before recursing into children), so a node's content→window map is the
/// ordered product over ancestors from the ROOT down to `id`'s PARENT:
///
/// ```text
/// M = E_root · Tr(−off_root) · … · E_parent · Tr(−off_parent)
/// ```
///
/// The walk starts at `id`'s PARENT — a node's OWN `E`/`off` transform its
/// CHILDREN, not itself (identical rule to the scroll walk) — and ascends to
/// the root, exactly mirroring [`crate::runtime::accumulated_scroll_offset_for`]
/// including the cycle-detecting `visited` set (the widget tree is acyclic; the
/// assert is belt-and-braces against a future mis-recorded back-edge).
///
/// Because rotations do NOT commute with the interleaved scroll translates, the
/// factors must be composed in true tree order — the additive
/// `accumulated_scroll_offset_for` sum is only valid on a transform-free chain.
///
/// # Fast path
///
/// When NO ancestor carries a non-identity transform, the whole chain is pure
/// translation and `M` collapses to a single `translate(−Σ off)` — EXACTLY the
/// negated accumulated scroll offset the transform-free paint/damage path
/// already uses. This branch returns that directly so a transform-free tree is
/// byte-identical to the transform-free additive behavior.
// Consumed by the `paint_subtree` `skip_self` filter in `runtime.rs`
// (`compute_damage_set` builds the same map per-hop via `effective_transform`).
pub(crate) fn accumulated_paint_transform_for(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    id: WidgetId,
) -> Affine {
    arena.mappings.publish(arena, bounds);
    // Ascend parent→root, collecting the chain and, in the same pass, both the
    // additive scroll offset (for the fast path) and whether ANY ancestor
    // rotates/scales (which forces the ordered general path). Cycle-safe walk,
    // shape-identical to `accumulated_scroll_offset_for`.
    #[cfg(debug_assertions)]
    let mut visited: HashSet<WidgetId> = HashSet::new();
    #[cfg(debug_assertions)]
    visited.insert(id);
    let mut chain: Vec<WidgetId> = Vec::new();
    let mut acc_off = Point::new(0.0, 0.0);
    let mut any_transform = false;
    let mut current = id;
    while let Some(ancestor) = arena.parent_of(current) {
        #[cfg(debug_assertions)]
        {
            let inserted = visited.insert(ancestor);
            debug_assert!(
                inserted,
                "openapp-widget: accumulated_paint_transform_for ancestor walk cycle detected at \
                 widget {ancestor:?} starting from {id:?} (the widget-tree should be acyclic — \
                 see accumulated_scroll_offset_for).",
            );
        }
        if let Some(_w) = arena.get(ancestor) {
            if !arena
                .mapping_for(ancestor, CommittedRect::default())
                .transform
                .is_identity()
            {
                any_transform = true;
            }
            if let Some(off) = arena.mapping_for(ancestor, CommittedRect::default()).scroll {
                acc_off.x += off.x;
                acc_off.y += off.y;
            }
        }
        chain.push(ancestor);
        current = ancestor;
    }

    // FAST PATH — a transform-free chain is pure translation, so `M` is the
    // single negated accumulated offset (translations commute; the ordered
    // product below would arrive at the identical matrix, this just skips the
    // per-hop `compose` and pins the byte-identical result).
    if !any_transform {
        return Affine::translate(-acc_off.x, -acc_off.y);
    }

    // GENERAL PATH — compose ROOT→NODE. `chain` is parent→root, so iterate it
    // reversed to visit the root first, folding each ancestor's `E` then its
    // `Tr(−off)` onto the right. `compose` is matrix mult `self · other`, so
    // `m.compose(F)` appends `F` as the next-more-inner factor, building the
    // left-to-right product `E_root · Tr_root · … · E_parent · Tr_parent`. A
    // hop whose transform is identity contributes `E = identity`, so we skip
    // that `compose` (identity-mult is exact but the skip keeps a mixed chain's
    // translation-only segments byte-exact).
    let mut m = Affine::IDENTITY;
    for &ancestor in chain.iter().rev() {
        let Some(_w) = arena.get(ancestor) else {
            continue;
        };
        let t = arena
            .mapping_for(ancestor, CommittedRect::default())
            .transform;
        if !t.is_identity() {
            let origin = bounds
                .get(ancestor)
                .map_or(CommittedPoint::new(0.0, 0.0), |r| r.origin);
            m = m.compose(effective_transform(origin, t));
        }
        if let Some(off) = arena.mapping_for(ancestor, CommittedRect::default()).scroll {
            m = m.compose(Affine::translate(-off.x, -off.y));
        }
    }
    m
}

/// FOUR-corner AABB of `m · r` in the rectangle's declared coordinate space.
/// Frame crossings remain the responsibility of the receiving owner.
///
/// A rotation (or shear) moves ALL FOUR corners off the axis-aligned frame, so
/// mapping only the min/max corner pair under-spans the true extent (the
/// SceneView cull lesson, ARCH:673 — two corners collapse under rotation).
/// Map all four and take the component-wise min/max.
///
/// For a PURE-TRANSLATION `m` the fold is float-exact: every corner shifts by
/// the same `(tx, ty)`. Its exact branch translates only the origin, avoiding
/// cancellation in `max - min` and preserving the additive mapping bit-for-bit (the
/// `transform-free ⇒ byte-identical` fast-path fence for the damage callers).
/// A SINGULAR `m` collapses the corners onto a line/point — the AABB has zero
/// width and/or height, contributing no damage area, which matches paint: a
/// singular `E` paints no children at all.
#[doc(hidden)]
pub fn map_rect_aabb<S>(m: Affine, r: openapp_geo::space::Rect<S>) -> openapp_geo::space::Rect<S> {
    let [a, b, c, d, tx, ty] = m.as_array();
    if [a, b, c, d] == [1.0, 0.0, 0.0, 1.0]
        && [r.origin.x, r.origin.y, r.size.width, r.size.height, tx, ty]
            .into_iter()
            .all(f32::is_finite)
        && r.size.width >= 0.0
        && r.size.height >= 0.0
    {
        // Subtracting two translated corners can change a fractional extent.
        // A pure translation changes only the origin, preserving the ink box.
        return openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(r.origin.x + tx, r.origin.y + ty),
            size: r.size,
        };
    }
    let corners = [
        m.transform_point(r.origin),
        m.transform_point(openapp_geo::space::Point::new(
            r.origin.x + r.size.width,
            r.origin.y,
        )),
        m.transform_point(openapp_geo::space::Point::new(
            r.origin.x,
            r.origin.y + r.size.height,
        )),
        m.transform_point(openapp_geo::space::Point::new(
            r.origin.x + r.size.width,
            r.origin.y + r.size.height,
        )),
    ];
    let mut min = corners[0];
    let mut max = corners[0];
    for p in &corners[1..] {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    openapp_geo::space::Rect {
        origin: min,
        size: Size {
            width: max.x - min.x,
            height: max.y - min.y,
        },
    }
}

fn committed_rect_to_window(m: Affine, r: CommittedRect) -> Rect {
    let map_point = |p: CommittedPoint| {
        let [a, b, c, d, e, f] = m.as_array();
        Point::new(a * p.x + c * p.y + e, b * p.x + d * p.y + f)
    };
    let [a, b, c, d, tx, ty] = m.as_array();
    if [a, b, c, d] == [1.0, 0.0, 0.0, 1.0]
        && [r.origin.x, r.origin.y, r.size.width, r.size.height, tx, ty]
            .into_iter()
            .all(f32::is_finite)
        && r.size.width >= 0.0
        && r.size.height >= 0.0
    {
        // Subtracting two translated corners can change a fractional extent.
        // A pure translation changes only the origin, preserving the ink box.
        return Rect {
            origin: Point::new(r.origin.x + tx, r.origin.y + ty),
            size: r.size,
        };
    }
    let corners = [
        map_point(r.origin),
        map_point(CommittedPoint::new(r.origin.x + r.size.width, r.origin.y)),
        map_point(CommittedPoint::new(r.origin.x, r.origin.y + r.size.height)),
        map_point(CommittedPoint::new(
            r.origin.x + r.size.width,
            r.origin.y + r.size.height,
        )),
    ];
    let mut min = corners[0];
    let mut max = corners[0];
    for p in &corners[1..] {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    Rect {
        origin: min,
        size: Size {
            width: max.x - min.x,
            height: max.y - min.y,
        },
    }
}

/// `true` iff ANY ancestor of `id` declares a non-identity
/// [`Widget::mapping`] — the cheap gate the T-4 damage/`skip_self` callers
/// use to keep the transform-free hot path free of matrix work (and byte-
/// identical to the additive `off`/`pin` behavior).
///
/// Walks `id`'s PARENT chain to the root (a node's own transform applies to
/// its CHILDREN, not itself — the same rule as the scroll/pin walks): one
/// `transform()` virtual call per hop, NO allocation (unlike
/// [`accumulated_paint_transform_for`], which collects the chain), so the
/// per-widget per-frame cost on a transform-free tree is the walk alone.
/// Cycle-safe upward walk mirroring
/// [`crate::runtime::accumulated_scroll_offset_for`].
pub(crate) fn has_transformed_ancestor(arena: &WidgetArena, id: WidgetId) -> bool {
    #[cfg(debug_assertions)]
    let mut visited: HashSet<WidgetId> = HashSet::new();
    #[cfg(debug_assertions)]
    visited.insert(id);
    let mut current = id;
    while let Some(ancestor) = arena.parent_of(current) {
        #[cfg(debug_assertions)]
        {
            let inserted = visited.insert(ancestor);
            debug_assert!(
                inserted,
                "openapp-widget: has_transformed_ancestor walk cycle detected at widget \
                 {ancestor:?} starting from {id:?} (the widget-tree should be acyclic — see \
                 accumulated_scroll_offset_for).",
            );
        }
        if !arena
            .mapping_for(ancestor, CommittedRect::default())
            .transform
            .is_identity()
        {
            return true;
        }
        current = ancestor;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::cell::RefCell;
    use std::num::NonZeroU64;

    use openapp_geo::{Affine, Point, Rect};

    use crate::paint::PaintCtx;
    use crate::widget::{Renderable, Widget};

    // Test fixture widget — a leaf or container with optional non-identity
    // transform. Children are referenced by id (the test sets up an arena
    // that already contains the children before the parent is inserted, so
    // the parent can capture child ids in its construction).

    struct TestWidget {
        children: RefCell<Vec<WidgetId>>,
        transform: Affine,
        hit_test_skip: bool,
        /// `Some(off)` makes this widget a SCROLL VIEWPORT — its children are
        /// painted under `translate(−off)` and hit-tested at `point + off`
        /// (T-3 transform+scroll compose witness). Default `None`.
        scroll_offset: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
    }

    impl TestWidget {
        fn leaf() -> Self {
            Self {
                children: RefCell::new(Vec::new()),
                transform: Affine::IDENTITY,
                hit_test_skip: false,
                scroll_offset: None,
            }
        }

        /// A pointer-transparent leaf: bounded + covers the point, but
        /// `hit_test_skip()` returns `true` (the closed-modal shape).
        fn skip_leaf() -> Self {
            Self {
                children: RefCell::new(Vec::new()),
                transform: Affine::IDENTITY,
                hit_test_skip: true,
                scroll_offset: None,
            }
        }

        fn with_children(children: Vec<WidgetId>) -> Self {
            Self {
                children: RefCell::new(children),
                transform: Affine::IDENTITY,
                hit_test_skip: false,
                scroll_offset: None,
            }
        }

        /// A pointer-transparent container: covers the point AND has children,
        /// but is skipped — so neither it nor its subtree is hit-tested.
        fn skip_with_children(children: Vec<WidgetId>) -> Self {
            Self {
                children: RefCell::new(children),
                transform: Affine::IDENTITY,
                hit_test_skip: true,
                scroll_offset: None,
            }
        }

        fn with_transform_and_children(transform: Affine, children: Vec<WidgetId>) -> Self {
            Self {
                children: RefCell::new(children),
                transform,
                hit_test_skip: false,
                scroll_offset: None,
            }
        }

        /// A widget that is BOTH transformed AND a scroll viewport — the sharp
        /// order witness for the T-3 descent formula `p_child = (E⁻¹·p) + off`.
        /// Combining the transform and the offset on ONE node is what makes the
        /// composition ORDER observable: `(E⁻¹·p) + off` (correct) diverges from
        /// `E⁻¹·(p + off)` (the wrong order) exactly when `E`'s linear part is
        /// not identity (here a scale).
        fn with_transform_scroll_and_children(
            transform: Affine,
            scroll_offset: openapp_geo::space::Point<openapp_geo::space::Content>,
            children: Vec<WidgetId>,
        ) -> Self {
            Self {
                children: RefCell::new(children),
                transform,
                hit_test_skip: false,
                scroll_offset: Some(scroll_offset),
            }
        }
    }

    impl Renderable for TestWidget {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }

    impl Widget for TestWidget {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }

        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend(self.children.borrow().iter().copied());
        }

        fn mapping(&self) -> crate::Mapping {
            crate::Mapping::new()
                .transform({
                    let input_transform = self.transform;
                    crate::MappingValue::computed(move |_bounds| input_transform)
                })
                .skip_hits({
                    let input_hit_test_skip = self.hit_test_skip;
                    crate::MappingValue::computed(move |_bounds| input_hit_test_skip)
                })
                .child_scroll({
                    let input_scroll_offset = self.scroll_offset;
                    crate::MappingValue::computed(move |_bounds| input_scroll_offset)
                })
        }
    }

    // Convenience constructors used in the assertion bodies below.
    fn rect(x: f32, y: f32, w: f32, h: f32) -> CommittedRect {
        CommittedRect::new(x, y, w, h)
    }

    fn point(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    fn committed_point(x: f32, y: f32) -> CommittedPoint {
        CommittedPoint::new(x, y)
    }

    // Independent inverse oracle: explicitly execute the actual Window ->
    // Committed affine, preserving Affine::transform_point's operation order.
    fn inverse_to_committed(inverse: Affine, p: Point) -> CommittedPoint {
        let [a, b, c, d, tx, ty] = inverse.as_array();
        CommittedPoint::new(a * p.x + c * p.y + tx, b * p.x + d * p.y + ty)
    }

    /// Insert a leaf widget with the given bounds; return its id.
    fn spawn_leaf(
        arena: &mut WidgetArena,
        bounds_map: &mut WidgetBounds,
        b: CommittedRect,
    ) -> WidgetId {
        let (id, _h) = arena.insert(Box::new(TestWidget::leaf()));
        bounds_map.insert(id, b);
        id
    }

    /// Insert a container with given children + bounds; return its id.
    fn spawn_with_children(
        arena: &mut WidgetArena,
        bounds_map: &mut WidgetBounds,
        b: CommittedRect,
        children: Vec<WidgetId>,
    ) -> WidgetId {
        let (id, _h) = arena.insert(Box::new(TestWidget::with_children(children)));
        bounds_map.insert(id, b);
        id
    }

    /// Insert a pointer-transparent leaf (`hit_test_skip() == true`).
    fn spawn_skip_leaf(
        arena: &mut WidgetArena,
        bounds_map: &mut WidgetBounds,
        b: CommittedRect,
    ) -> WidgetId {
        let (id, _h) = arena.insert(Box::new(TestWidget::skip_leaf()));
        bounds_map.insert(id, b);
        id
    }

    /// Insert a pointer-transparent container (`hit_test_skip() == true`) with
    /// children + bounds; return its id.
    fn spawn_skip_with_children(
        arena: &mut WidgetArena,
        bounds_map: &mut WidgetBounds,
        b: CommittedRect,
        children: Vec<WidgetId>,
    ) -> WidgetId {
        let (id, _h) = arena.insert(Box::new(TestWidget::skip_with_children(children)));
        bounds_map.insert(id, b);
        id
    }

    /// Insert a transformed widget with the given children. Used to trip
    /// the debug-assert.
    fn spawn_transformed_with_children(
        arena: &mut WidgetArena,
        bounds_map: &mut WidgetBounds,
        b: CommittedRect,
        transform: Affine,
        children: Vec<WidgetId>,
    ) -> WidgetId {
        let (id, _h) = arena.insert(Box::new(TestWidget::with_transform_and_children(
            transform, children,
        )));
        bounds_map.insert(id, b);
        id
    }

    /// Insert a widget that is BOTH transformed AND a scroll viewport; return
    /// its id. Used by the T-3 transform+scroll compose witness.
    fn spawn_transformed_scroll_with_children(
        arena: &mut WidgetArena,
        bounds_map: &mut WidgetBounds,
        b: CommittedRect,
        transform: Affine,
        scroll_offset: openapp_geo::space::Point<openapp_geo::space::Content>,
        children: Vec<WidgetId>,
    ) -> WidgetId {
        let (id, _h) = arena.insert(Box::new(TestWidget::with_transform_scroll_and_children(
            transform,
            scroll_offset,
            children,
        )));
        bounds_map.insert(id, b);
        id
    }

    /// The EFFECTIVE per-node child transform `E`, computed from the design
    /// contract `E = translate(o) · T · translate(−o)` — the transform anchored
    /// at the widget's own committed origin `o` so ancestor translations cancel
    /// (the identity-frame absolute bounds layout already stores stay valid).
    ///
    /// `compose` is post-multiplication ("A after B"), so
    /// `translate(o).compose(T).compose(translate(−o))` applied to `p` is
    /// `translate(o)( T( translate(−o)(p) ) )` — exactly `E`. Tests use this to
    /// map an in-child point to the screen point that must HIT it under the
    /// post-fix transform tree, mirroring what paint does with `concat(E)`.
    fn effective<S>(o: openapp_geo::space::Point<S>, t: Affine) -> Affine {
        Affine::translate(o.x, o.y)
            .compose(t)
            .compose(Affine::translate(-o.x, -o.y))
    }

    /// Empty / zero-area root: per `openapp-geo`'s half-open contains, the
    /// origin pixel is NOT inside a zero-size rect, so hit-test returns
    /// the empty path.
    #[test]
    fn empty_tree_returns_empty_path() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let root = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 0.0, 0.0));
        let path = hit_test(&arena, &bounds, root, point(0.0, 0.0));
        assert!(
            path.is_empty(),
            "zero-area root must not be hit (half-open Rect::contains)"
        );
    }

    /// Single leaf root with the point inside: path is exactly `[root]`.
    #[test]
    fn single_leaf_inside_returns_root_only() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let root = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 100.0, 100.0));
        let path = hit_test(&arena, &bounds, root, point(50.0, 50.0));
        assert_eq!(path, vec![root]);
    }

    /// Single leaf root with the point outside: empty path.
    #[test]
    fn single_leaf_outside_returns_empty() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let root = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 100.0, 100.0));
        let path = hit_test(&arena, &bounds, root, point(150.0, 150.0));
        assert!(path.is_empty());
    }

    /// Half-open boundary: a point on the right/bottom edge is NOT inside.
    #[test]
    fn boundary_point_is_excluded() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let root = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 100.0, 100.0));
        // Right edge:
        assert!(hit_test(&arena, &bounds, root, point(100.0, 50.0)).is_empty());
        // Bottom edge:
        assert!(hit_test(&arena, &bounds, root, point(50.0, 100.0)).is_empty());
        // Top-left corner — inclusive:
        assert_eq!(hit_test(&arena, &bounds, root, point(0.0, 0.0)), vec![root]);
    }

    /// Two-level tree: root contains child; point in child returns
    /// `[root, child]`.
    #[test]
    fn two_level_tree_returns_root_then_target() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let child = spawn_leaf(&mut arena, &mut bounds, rect(20.0, 20.0, 40.0, 40.0));
        let root = spawn_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 100.0, 100.0),
            vec![child],
        );
        let path = hit_test(&arena, &bounds, root, point(30.0, 30.0));
        assert_eq!(path, vec![root, child]);
    }

    /// Reverse-iteration: when two siblings overlap, the *later-declared*
    /// child wins. This is the "topmost paint wins" forward-compat hook.
    #[test]
    fn later_declared_sibling_wins_on_overlap() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let early = spawn_leaf(&mut arena, &mut bounds, rect(10.0, 10.0, 50.0, 50.0));
        let late = spawn_leaf(&mut arena, &mut bounds, rect(10.0, 10.0, 50.0, 50.0));
        let root = spawn_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 100.0, 100.0),
            vec![early, late],
        );
        let path = hit_test(&arena, &bounds, root, point(20.0, 20.0));
        assert_eq!(path, vec![root, late]);
    }

    /// **`Widget::mapping` — a pointer-transparent sibling falls
    /// through to the sibling underneath.**
    ///
    /// This is the closed-modal shape: `skip` covers the full root area and is
    /// declared LAST (topmost, so reverse-iteration inspects it first), exactly
    /// as a modal dialog left mounted over the content. Because it returns
    /// `hit_test_skip() == true`, `visit` skips it entirely and the sibling
    /// loop continues to the earlier-declared `button`, which claims the point.
    /// Without the skip hook, `skip` (topmost, covering the point) would win
    /// and the button would be unclickable — the exact "closed dialog swallows
    /// clicks" bug.
    #[test]
    fn hit_test_skip_widget_falls_through_to_sibling_underneath() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        // Underneath: a small "button" at (10,10)-(40,40).
        let button = spawn_leaf(&mut arena, &mut bounds, rect(10.0, 10.0, 30.0, 30.0));
        // On top, declared LAST: a full-area pointer-transparent overlay (a
        // closed modal). It covers the button's area but must not claim it.
        let overlay = spawn_skip_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 100.0, 100.0));
        let root = spawn_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 100.0, 100.0),
            vec![button, overlay],
        );
        // A point inside BOTH the overlay and the button.
        let path = hit_test(&arena, &bounds, root, point(20.0, 20.0));
        assert_eq!(
            path,
            vec![root, button],
            "a hit_test_skip overlay (topmost, covering the point) must be \
             skipped so the sibling underneath (the button) claims the hit; the \
             overlay id must NOT appear in the path"
        );
        assert!(
            !path.contains(&overlay),
            "the pointer-transparent overlay must never be added to the hit path"
        );
    }

    /// **`Widget::mapping` — a skipped container's subtree is NOT
    /// descended.** A skipped container that owns a focusable child (the
    /// closed FormDialog owning its TextField/Button fields) must hide that
    /// child from hit-testing too, so a click never focuses a hidden field.
    #[test]
    fn hit_test_skip_container_hides_its_subtree() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        // A field inside the skipped overlay, covering the point.
        let field = spawn_leaf(&mut arena, &mut bounds, rect(20.0, 20.0, 40.0, 40.0));
        // The skipped container (a closed dialog) owning the field.
        let overlay = spawn_skip_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 100.0, 100.0),
            vec![field],
        );
        let root = spawn_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 100.0, 100.0),
            vec![overlay],
        );
        // The point is inside root, overlay, AND field — but the whole overlay
        // subtree is skipped, so only root is hit.
        let path = hit_test(&arena, &bounds, root, point(30.0, 30.0));
        assert_eq!(
            path,
            vec![root],
            "a skipped container must hide its entire subtree from hit-testing; \
             neither the overlay nor its child field may appear in the path"
        );
    }

    /// A child outside the parent's bounds is not hit-tested even if the
    /// child's own bounds contain the point (AABB-strict semantics).
    #[test]
    fn child_outside_parent_is_not_hit_tested() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        // Child paints itself outside parent's bounds (e.g., overflow).
        let child = spawn_leaf(&mut arena, &mut bounds, rect(200.0, 200.0, 50.0, 50.0));
        let root = spawn_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 100.0, 100.0),
            vec![child],
        );
        // Point inside child's bounds but outside parent's bounds.
        let path = hit_test(&arena, &bounds, root, point(220.0, 220.0));
        assert!(
            path.is_empty(),
            "child outside parent's AABB is not hit-testable in v0.1"
        );
    }

    /// Stale id in `bounds` (widget removed from arena) is treated as
    /// "no hit" — keeps a desynchronized bounds map safe.
    #[test]
    fn stale_bounds_entry_is_safe() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let root = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 100.0, 100.0));
        // Remove the widget from the arena but leave its bounds entry.
        let _ = arena.remove(root);
        let path = hit_test(&arena, &bounds, root, point(50.0, 50.0));
        assert!(path.is_empty());
    }

    /// Popup overlay z-order — a detached overlay recorded in the z-order
    /// channel WINS an overlap point over the underlying content, and after
    /// the channel is cleared (popup dismissed → next preparation omits
    /// it) the SAME point falls through to the content again.
    ///
    /// It proves both
    /// genuine occlusion (overlay wins while the point is also inside the
    /// content) AND dismissal fall-through (clear → content wins). The
    /// overlay leaf is NOT a `Widget::children` descendant of `root` here —
    /// it is reachable ONLY through the overlay channel — so it exercises
    /// the exact detached-overlay shape a runtime-mounted popup has.
    #[test]
    fn overlay_channel_wins_overlap_then_falls_through_after_clear() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        // Underlying content: a full-area leaf that owns the overlap region.
        let content = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 100.0, 100.0));
        // Detached overlay leaf: a smaller rect strictly inside the content,
        // inserted as a STANDALONE arena widget (NOT a child of content).
        let overlay = spawn_leaf(&mut arena, &mut bounds, rect(20.0, 20.0, 40.0, 40.0));
        let p = point(30.0, 30.0); // inside BOTH rects (genuine overlap).

        // Sanity: before the overlay is recorded, the point resolves to the
        // content (the overlay is unreachable from `content`'s children).
        assert_eq!(
            hit_test(&arena, &bounds, content, p),
            vec![content],
            "precondition: with an EMPTY overlay channel the overlap point \
             resolves to the underlying content (overlay is detached)"
        );

        // Record the overlay in the z-order channel (clear-then-rebuild, as
        // production overlay preparation does on a changed stack).
        bounds.clear_overlay_z();
        bounds.push_overlay_z(overlay);

        // Now the overlay WINS the overlap point — genuine occlusion, not a
        // fallback (the content recursion is non-empty here).
        assert_eq!(
            hit_test(&arena, &bounds, content, p),
            vec![overlay],
            "overlay recorded in the z-order channel must WIN the overlap \
             point over the underlying content (topmost-overlay-wins)"
        );

        // Dismissal: the next preparation omits the popup → clear the
        // channel. The SAME point falls through to the content again.
        bounds.clear_overlay_z();
        assert_eq!(
            hit_test(&arena, &bounds, content, p),
            vec![content],
            "after the overlay leaves the channel (dismissal → rebuild \
             omits it) the overlap point resolves to the content again"
        );
    }

    /// Popup overlay z-order — when MULTIPLE overlays overlap a point, the
    /// TOPMOST (last-pushed) wins, mirroring the popup-stack z-order.
    #[test]
    fn overlay_channel_topmost_wins_over_lower_overlay() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let content = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 100.0, 100.0));
        let lower = spawn_leaf(&mut arena, &mut bounds, rect(10.0, 10.0, 60.0, 60.0));
        let upper = spawn_leaf(&mut arena, &mut bounds, rect(10.0, 10.0, 60.0, 60.0));
        let p = point(30.0, 30.0);

        bounds.clear_overlay_z();
        bounds.push_overlay_z(lower); // pushed first → bottom of z-order
        bounds.push_overlay_z(upper); // pushed last  → topmost

        assert_eq!(
            hit_test(&arena, &bounds, content, p),
            vec![upper],
            "the last-pushed (topmost) overlay must win over a lower overlay \
             at an overlap point"
        );
    }

    /// Missing bounds entry returns empty path (partially-populated map
    /// during layout is safe).
    #[test]
    fn missing_bounds_entry_returns_empty() {
        let arena = WidgetArena::new();
        let bounds = WidgetBounds::new();
        // Synthesize an id that the arena and bounds map both lack.
        let stranger = WidgetId::from_raw(NonZeroU64::new(99_999).expect("99999 is non-zero"));
        let path = hit_test(&arena, &bounds, stranger, point(0.0, 0.0));
        assert!(path.is_empty());
    }

    // ─────────────────────────────────────────────────────────────────────
    // T-3 — transform-aware hit-test behavioral witnesses.
    //
    // These assert the CORRECT post-fix contract of the blessed transform-tree
    // design: `Widget::mapping()` is an affine applied to a widget's CHILDREN,
    // anchored at the widget's own committed origin `o`, so the effective child
    // transform is `E = translate(o) · T · translate(−o)`. The widget's OWN rect
    // is tested at the UNMAPPED point (transform applies to children only);
    // descent maps the point by `E⁻¹` (then adds any scroll offset). A SINGULAR
    // `E` makes children unhittable while the node itself stays hittable.
    //
    // At 201d17aa3 every one of these debug-panics on the v0.1 assert
    // (`hit_test.rs`: "non-identity transform AND has children") — a transformed
    // parent here always has hit-testable children — so the panic IS the RED.
    // The T-3 maker deletes that assert + the `nonidentity_..._debug_panics`
    // should_panic test and implements the inverse-transform descent, at which
    // point these turn GREEN.
    // ─────────────────────────────────────────────────────────────────────

    /// **(1) ROTATED parent — a screen point whose `E⁻¹` image lands inside the
    /// child's stored rect HITS the child.**
    ///
    /// The parent rotates its children 45° about its own origin `o = (100,100)`.
    /// The child's STORED rect is the identity-frame band (rotation is a paint
    /// concern, not a bounds concern — layout is untouched). We pick a point
    /// INSIDE the stored child rect, map it forward through `E` to the screen
    /// point paint would place it at, and assert that hitting that screen point
    /// resolves back down to the child.
    #[test]
    fn transform_rotated_parent_maps_hit_into_child() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let child_rect = rect(100.0, 100.0, 40.0, 40.0);
        let child = spawn_leaf(&mut arena, &mut bounds, child_rect);
        let parent_rect = rect(100.0, 100.0, 200.0, 200.0);
        let t = Affine::rotate(std::f32::consts::FRAC_PI_4); // 45°
        let parent =
            spawn_transformed_with_children(&mut arena, &mut bounds, parent_rect, t, vec![child]);

        // A point strictly inside the child's stored rect, mapped forward
        // through E to the screen point paint would draw it at.
        let e = effective(parent_rect.origin, t);
        let p_screen = e.transform_point(point(110.0, 105.0));

        let path = hit_test(&arena, &bounds, parent, p_screen);
        assert_eq!(
            path,
            vec![parent, child],
            "a screen point that is the forward-E image of an in-child point \
             must resolve (via E⁻¹ descent) to the child; got {path:?}"
        );
    }

    /// **(2) ROTATED parent — a point inside the child's stored AABB whose `E⁻¹`
    /// image is OUTSIDE the child rect MISSES the child.**
    ///
    /// This is the exact case a raw AABB path gets WRONG: `(135,135)` is
    /// inside the child's stored rect `(100,100,40,40)`, so a raw-AABB descent
    /// would claim the child. But under the 45° rotation its `E⁻¹` image is
    /// `(≈149.5, 100)` — outside the child rect — so the transform-correct
    /// descent must NOT hit the child. The parent itself is still hit (the
    /// transform applies to children only, and the parent covers the point).
    #[test]
    fn transform_rotated_parent_aabb_inside_but_inverse_outside_misses_child() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let child_rect = rect(100.0, 100.0, 40.0, 40.0);
        let child = spawn_leaf(&mut arena, &mut bounds, child_rect);
        let parent_rect = rect(100.0, 100.0, 200.0, 200.0);
        let t = Affine::rotate(std::f32::consts::FRAC_PI_4);
        let parent =
            spawn_transformed_with_children(&mut arena, &mut bounds, parent_rect, t, vec![child]);

        // Inside the child's STORED AABB, but its E⁻¹ image escapes the rect.
        let p_screen = point(135.0, 135.0);
        assert!(
            Rect::new(100.0, 100.0, 40.0, 40.0).contains(p_screen),
            "precondition: the probe point is inside the child's stored AABB \
             (so a raw-AABB descent WOULD wrongly claim it)"
        );
        let e = effective(parent_rect.origin, t);
        let inv_image = inverse_to_committed(e.invert().expect("rotation is invertible"), p_screen);
        assert!(
            !child_rect.contains(inv_image),
            "precondition: the E⁻¹ image {inv_image:?} is OUTSIDE the child rect"
        );

        let path = hit_test(&arena, &bounds, parent, p_screen);
        assert!(
            !path.contains(&child),
            "a point whose E⁻¹ image leaves the child rect must NOT hit the \
             child even though it is inside the child's stored AABB; got {path:?}"
        );
        assert_eq!(
            path,
            vec![parent],
            "the parent itself is still hit (transform applies to children only)"
        );
    }

    /// **(3) SCALED parent — the 2× image of the child's local point hits; the
    /// child's untransformed stored position misses.**
    ///
    /// Parent scales its children 2× about its origin `o = (50,50)`. A point
    /// inside the child maps forward through `E` to `(80,80)` — which is OUTSIDE
    /// the child's stored AABB (so a raw AABB path would MISS it) yet must
    /// HIT under the transform tree. Conversely a point AT the child's
    /// untransformed stored position `(65,65)` is inside the stored AABB but its
    /// `E⁻¹` image `(57.5,57.5)` leaves the rect — so it must MISS. Both arms
    /// prove the inverse-scale is load-bearing in each direction.
    #[test]
    fn transform_scaled_parent_hits_scaled_point_misses_stored_point() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let child_rect = rect(60.0, 60.0, 20.0, 20.0);
        let child = spawn_leaf(&mut arena, &mut bounds, child_rect);
        let parent_rect = rect(50.0, 50.0, 400.0, 400.0);
        let t = Affine::scale(2.0, 2.0);
        let parent =
            spawn_transformed_with_children(&mut arena, &mut bounds, parent_rect, t, vec![child]);
        let e = effective(parent_rect.origin, t);

        // HIT: forward-E image of an in-child point.
        let p_hit = e.transform_point(point(65.0, 65.0)); // → (80,80)
        assert!(
            !Rect::new(60.0, 60.0, 20.0, 20.0).contains(p_hit),
            "precondition: the scaled hit point is OUTSIDE the stored AABB (the \
             v0.1 AABB path would wrongly MISS it)"
        );
        assert_eq!(
            hit_test(&arena, &bounds, parent, p_hit),
            vec![parent, child],
            "the 2× image of an in-child point must hit the child under scaling"
        );

        // MISS: a point at the child's untransformed stored position.
        let p_miss = point(65.0, 65.0);
        assert!(
            Rect::new(60.0, 60.0, 20.0, 20.0).contains(p_miss),
            "precondition: the stored-position point IS inside the child AABB"
        );
        let path_miss = hit_test(&arena, &bounds, parent, p_miss);
        assert!(
            !path_miss.contains(&child),
            "the child's untransformed stored position (whose E⁻¹ image leaves \
             the child rect) must MISS the child; got {path_miss:?}"
        );
    }

    /// **(4) SINGULAR transform — children are unhittable, the node itself is
    /// still hittable.**
    ///
    /// `scale(0,4)` collapses the x-axis, so `E` has determinant zero and
    /// `E.invert() == None`. Per the design the child recursion is skipped
    /// entirely (paint/hit-test agree on the empty child set), but the parent's
    /// OWN rect still claims the point — `hit_test` returns exactly `[parent]`.
    #[test]
    fn transform_singular_children_unhittable_node_still_hittable() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let child = spawn_leaf(&mut arena, &mut bounds, rect(10.0, 10.0, 40.0, 40.0));
        let parent_rect = rect(0.0, 0.0, 100.0, 100.0);
        let t = Affine::scale(0.0, 4.0);
        assert!(
            effective(parent_rect.origin, t).invert().is_none(),
            "precondition: scale(0,4) yields a singular E (no inverse)"
        );
        let parent =
            spawn_transformed_with_children(&mut arena, &mut bounds, parent_rect, t, vec![child]);

        let path = hit_test(&arena, &bounds, parent, point(20.0, 20.0));
        assert_eq!(
            path,
            vec![parent],
            "under a singular transform the children are unhittable but the node \
             itself is still hit; got {path:?}"
        );
        assert!(!path.contains(&child), "the child must be unhittable");
        assert_eq!(
            crate::runtime::ax_window_rect(&arena, &bounds, child)
                .unwrap()
                .size
                .width,
            0.0,
            "singular transforms collapse AX bounds too"
        );
    }

    /// **(5) TRANSFORM + SCROLL compose — the descent applies `E⁻¹` FIRST, then
    /// adds the scroll offset: `p_child = (E⁻¹·p) + off`.**
    ///
    /// The viewport is BOTH scaled 2× AND scroll-offset by `(100,0)`. Paint
    /// composes transform-OUTER / scroll-INNER (`p_screen = E · Tr(−off) ·
    /// p_content`), so the hit descent must invert in the mirror order —
    /// `E⁻¹` then `+off`. Geometry is chosen so the two orders diverge:
    ///   correct: `E⁻¹·(40,40) + (100,0) = (20,20)+(100,0) = (120,20)` → in child
    ///   wrong  : `E⁻¹·((40,40)+(100,0)) = E⁻¹·(140,40) = (70,20)`     → misses.
    /// Only the correct order lands inside the child rect `(110,10,40,40)`.
    #[test]
    fn transform_and_scroll_compose_inverse_before_offset() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let child_rect = rect(110.0, 10.0, 40.0, 40.0);
        let child = spawn_leaf(&mut arena, &mut bounds, child_rect);
        let viewport_rect = rect(0.0, 0.0, 200.0, 200.0);
        let t = Affine::scale(2.0, 2.0);
        let off = openapp_geo::space::Point::<openapp_geo::space::Content>::new(100.0, 0.0);
        let viewport = spawn_transformed_scroll_with_children(
            &mut arena,
            &mut bounds,
            viewport_rect,
            t,
            off,
            vec![child],
        );

        let p_screen = point(40.0, 40.0);
        let e = effective(viewport_rect.origin, t);
        // Cross-check the two orders in the test so the divergence is explicit.
        let inv = e.invert().expect("scale(2,2) is invertible");
        let correct = {
            let q = inverse_to_committed(inv, p_screen);
            committed_point(q.x + off.x, q.y + off.y)
        };
        let wrong = inverse_to_committed(inv, point(p_screen.x + off.x, p_screen.y + off.y));
        assert!(
            child_rect.contains(correct) && !child_rect.contains(wrong),
            "precondition: only (E⁻¹·p)+off = {correct:?} lands in the child; \
             the wrong order E⁻¹·(p+off) = {wrong:?} does not"
        );

        let path = hit_test(&arena, &bounds, viewport, p_screen);
        assert_eq!(
            path,
            vec![viewport, child],
            "the transform+scroll descent must apply E⁻¹ before adding the \
             scroll offset; got {path:?}"
        );
    }

    /// **(6) NESTED transforms compose — two transformed ancestors chain their
    /// effective transforms down to the leaf.**
    ///
    /// Grandparent `A` scales 2× about `(0,0)`; parent `B` scales 2× about its
    /// own origin `(20,20)`. A point inside the leaf `C` is mapped forward
    /// through `E_A · E_B` to the screen point paint would place it at, and
    /// hitting that point must walk `[A, B, C]` — each level inverting its own
    /// `E` as the descent passes through it (transforms compose, they do not
    /// collapse to a single translation).
    #[test]
    fn transform_nested_ancestors_compose() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();

        let c_rect = rect(30.0, 30.0, 10.0, 10.0);
        let c = spawn_leaf(&mut arena, &mut bounds, c_rect);

        let b_rect = rect(20.0, 20.0, 100.0, 100.0);
        let t_b = Affine::scale(2.0, 2.0);
        let b = spawn_transformed_with_children(&mut arena, &mut bounds, b_rect, t_b, vec![c]);

        let a_rect = rect(0.0, 0.0, 400.0, 400.0);
        let t_a = Affine::scale(2.0, 2.0);
        let a = spawn_transformed_with_children(&mut arena, &mut bounds, a_rect, t_a, vec![b]);

        // Map an in-leaf point forward through E_A ∘ E_B (A's transform is
        // OUTER, B's is INNER — "A after B" is the paint concat order).
        let e_a = effective(a_rect.origin, t_a);
        let e_b = effective(b_rect.origin, t_b);
        let p_screen = e_a.compose(e_b).transform_point(point(32.0, 32.0));

        let path = hit_test(&arena, &bounds, a, p_screen);
        assert_eq!(
            path,
            vec![a, b, c],
            "nested transformed ancestors must compose E⁻¹ down the descent so \
             the forward-E-chain image of an in-leaf point hits the leaf; got {path:?}"
        );
    }

    // ─── T-1 unit tests for the transform-composition helpers ───
    //
    // These pin `effective_transform` and `accumulated_paint_transform_for`
    // DIRECTLY (not through paint/hit-test — that wiring is T-2/T-3/T-4). Their
    // pre-implementation RED is the compile gap: the two `pub(crate)` fns did
    // not exist before this card.

    #[test]
    fn geometry_bounds_source_survives_relayout_and_retires_on_removal() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let id = spawn_leaf(&mut arena, &mut bounds, rect(1.0, 2.0, 30.0, 40.0));
        let handle = bounds.observe(id);
        let old = bounds.snapshot();
        let revision = bounds.generation();
        bounds.begin_layout();
        bounds.insert(id, rect(1.0, 2.0, 30.0, 40.0));
        bounds.finish_layout();
        assert_eq!(
            bounds.generation(),
            revision,
            "equal publication must be inert"
        );
        bounds.begin_layout();
        bounds.insert(id, rect(5.0, 6.0, 70.0, 80.0));
        bounds.finish_layout();
        assert_eq!(handle.get(), bounds.get(id));
        assert_eq!(old.get(id), Some(rect(1.0, 2.0, 30.0, 40.0)));
        bounds.begin_layout();
        bounds.finish_layout();
        assert_eq!(handle.get(), None, "unlaid-out node publishes absence");
        bounds.insert(id, rect(9.0, 10.0, 20.0, 20.0));
        assert_eq!(
            handle.get(),
            bounds.get(id),
            "absence must not replace live binding"
        );
        bounds.remove(id);
        assert_eq!(handle.get(), None);
        bounds.insert(id, rect(0.0, 0.0, 1.0, 1.0));
        assert_eq!(handle.get(), None, "retired handles must not revive");
        assert_eq!(bounds.observe(id).get(), bounds.get(id));
    }

    #[test]
    fn translated_recipient_rect_preserves_its_fractional_extent() {
        let original = rect(0.0, 0.0, 152.59, 21.0);
        let offset = point(800.0 - original.size.width, 600.0 - original.size.height);
        let translation = Affine::translate(offset.x, offset.y);
        let mapping = RecipientMapping {
            window_map: Some(translation),
            delta: Point::ZERO,
            inverse: translation.invert(),
            singular_map: None,
            ancestor_clips: None,
            viewport_ancestors_visible: true,
        };
        let mapped = mapping.map_rect_to_window(original);
        assert_eq!(mapped.origin, offset);
        assert_eq!(
            mapped.size, original.size,
            "translation must not resize the actual ink box"
        );
    }

    #[test]
    fn temporary_geometry_absence_preserves_binding_but_removal_retires_it() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let id = spawn_leaf(&mut arena, &mut bounds, rect(1.0, 2.0, 30.0, 40.0));
        let source = bounds.observe(id);
        for next in [rect(9.0, 10.0, 20.0, 20.0), rect(3.0, 4.0, 50.0, 60.0)] {
            bounds.unpublish(id);
            assert_eq!(source.get(), None);
            assert_eq!(bounds.get(id), None);
            let revision = bounds.generation();
            bounds.unpublish(id);
            assert_eq!(bounds.generation(), revision, "equal absence is inert");
            bounds.insert(id, next);
            assert_eq!(
                source.get(),
                Some(next),
                "the mounted reader follows reactivation"
            );
        }
        bounds.remove(id);
        bounds.insert(id, rect(0.0, 0.0, 1.0, 1.0));
        assert_eq!(
            source.get(),
            None,
            "actual retirement does not revive old readers"
        );
    }

    #[test]
    fn geometry_bounds_are_window_owned_and_unlaid_out_binding_is_stable() {
        let mut arena = WidgetArena::new();
        let mut first = WidgetBounds::new();
        let id = spawn_leaf(&mut arena, &mut first, rect(0.0, 0.0, 10.0, 20.0));
        let mut second = WidgetBounds::new();
        let a = first.observe(id);
        let b = second.observe(id);
        assert_eq!(b.get(), None);
        second.insert(id, rect(5.0, 6.0, 7.0, 8.0));
        assert_eq!(a.get(), Some(rect(0.0, 0.0, 10.0, 20.0)));
        assert_eq!(b.get(), Some(rect(5.0, 6.0, 7.0, 8.0)));
    }

    #[test]
    fn geometry_publication_notifies_after_complete_multi_node_update() {
        use std::{cell::RefCell, rc::Rc};
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let a = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 10.0, 10.0));
        let b = spawn_leaf(&mut arena, &mut bounds, rect(10.0, 0.0, 10.0, 10.0));
        let ra = bounds.observe(a);
        let rb = bounds.observe(b);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let output = seen.clone();
        let _effect =
            openapp_signals::guarded_effect(move || output.borrow_mut().push((ra.get(), rb.get())));
        let before = seen.borrow().len();
        bounds.begin_layout();
        bounds.insert(a, rect(0.0, 0.0, 20.0, 10.0));
        bounds.insert(b, rect(20.0, 0.0, 20.0, 10.0));
        bounds.finish_layout();
        assert_eq!(
            seen.borrow().len(),
            before,
            "publication must not call observers inline"
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            seen.borrow().last().copied(),
            Some((bounds.get(a), bounds.get(b)))
        );
    }

    #[test]
    fn mapped_hit_retains_transformed_coordinates_and_matches_recipient_mapping() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let child = spawn_leaf(&mut arena, &mut bounds, rect(30.0, 20.0, 20.0, 20.0));
        let root = spawn_transformed_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 200.0, 200.0),
            Affine::scale(2.0, 3.0),
            vec![child],
        );
        let screen = point(70.0, 75.0);
        let hit = hit_test_mapped(&arena, &bounds, root, screen);
        assert_eq!(hit.generation, bounds.generation());
        assert_eq!(hit.entries.last().unwrap().id, child);
        assert_eq!(
            hit.entries.last().unwrap().position,
            committed_point(35.0, 25.0)
        );
        assert_eq!(
            recipient_mapping(&arena, &bounds, child)
                .unwrap()
                .map_position(screen),
            committed_point(35.0, 25.0)
        );
        assert_eq!(
            recipient_mapping(&arena, &bounds, child)
                .unwrap()
                .map_position(point(400.0, 600.0)),
            committed_point(200.0, 200.0),
            "capture maps outside hit bounds"
        );
    }

    #[test]
    fn mapped_overlay_ignores_transformed_scrolled_arena_parent() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let child = spawn_leaf(&mut arena, &mut bounds, rect(35.0, 25.0, 10.0, 10.0));
        let overlay = spawn_with_children(
            &mut arena,
            &mut bounds,
            rect(30.0, 20.0, 50.0, 50.0),
            vec![child],
        );
        let root = spawn_transformed_scroll_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 500.0, 500.0),
            Affine::scale(2.0, 3.0),
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(100.0, 200.0),
            vec![overlay],
        );
        arena.transition(
            overlay,
            crate::lifecycle::Transition::Root {
                kind: crate::OverlayKind::Modal,
                active: true,
            },
        );
        bounds.push_overlay_z(overlay);
        let screen = point(40.0, 30.0);
        let hit = hit_test_mapped(&arena, &bounds, root, screen);
        assert_eq!(hit.entries.last().unwrap().id, child);
        assert_eq!(
            hit.entries.last().unwrap().position,
            committed_point(40.0, 30.0)
        );
        assert_eq!(
            crate::runtime::ax_window_rect(&arena, &bounds, child),
            Some(Rect::new(35.0, 25.0, 10.0, 10.0)),
            "AX overlay mapping also stops at the identity root"
        );
        assert_eq!(
            recipient_mapping(&arena, &bounds, overlay)
                .unwrap()
                .map_position(screen),
            committed_point(40.0, 30.0)
        );
        assert_eq!(
            recipient_mapping(&arena, &bounds, child)
                .unwrap()
                .map_position(screen),
            committed_point(40.0, 30.0)
        );
    }

    #[test]
    fn excluded_topmost_node_falls_through_and_window_retirement_clears_handles() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let underneath = spawn_leaf(&mut arena, &mut bounds, rect(10.0, 10.0, 40.0, 40.0));
        let topmost = spawn_leaf(&mut arena, &mut bounds, rect(10.0, 10.0, 40.0, 40.0));
        let root = spawn_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 100.0, 100.0),
            vec![underneath, topmost],
        );
        let handle = bounds.observe(underneath);
        let before = bounds.generation();
        arena.enqueue_drop(topmost);
        bounds.observe_drop_epoch(arena.drop_epoch());
        let generation = bounds.generation();
        assert!(
            generation > before,
            "a new pending drop moves the geometry generation"
        );
        bounds.observe_drop_epoch(arena.drop_epoch());
        assert_eq!(bounds.generation(), generation);
        assert_eq!(
            hit_test(&arena, &bounds, root, point(20.0, 20.0)),
            vec![root, underneath]
        );
        assert!(recipient_mapping(&arena, &bounds, topmost).is_none());
        bounds.finish_layout(); // An ordinary query/paint has no layout publication.
        assert!(!bounds.layout_in_progress());
        bounds.retire_all();
        assert_eq!(handle.get(), None);
        assert!(bounds.is_empty());
    }

    struct ClippedNode {
        child: WidgetId,
        clip: crate::widget::ChildClip,
    }
    impl crate::Renderable for ClippedNode {
        fn paint(
            &self,
            _ctx: &mut crate::PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl crate::Widget for ClippedNode {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            out.push(self.child);
        }
        fn mapping(&self) -> crate::Mapping {
            crate::Mapping::new().clip({
                let input_clip = self.clip;
                crate::MappingValue::computed(move |_bounds| Some(input_clip))
            })
        }
    }

    #[test]
    fn child_clip_rejects_hidden_band_and_rounded_corners_but_preserves_parent_hit() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let child = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 100.0, 100.0));
        let (root, _) = arena.insert(Box::new(ClippedNode {
            child,
            clip: crate::widget::ChildClip {
                band: rect(0.0, 0.0, 50.0, 50.0),
                corner_radius: 20.0,
            },
        }));
        bounds.insert(root, rect(0.0, 0.0, 100.0, 100.0));
        assert_eq!(
            hit_test(&arena, &bounds, root, point(80.0, 20.0)),
            vec![root]
        );
        assert_eq!(
            hit_test(&arena, &bounds, root, point(1.0, 1.0)),
            vec![root],
            "rounded corner is clipped"
        );
        assert_eq!(
            hit_test(&arena, &bounds, root, point(20.0, 20.0)),
            vec![root, child]
        );
        assert_eq!(
            hit_test(&arena, &bounds, root, point(50.0, 25.0)),
            vec![root],
            "right boundary is half-open"
        );
        assert!(
            child_clip_contains(
                crate::widget::ChildClip::square(rect(0.0, 0.0, 50.0, 50.0)),
                committed_point(1.0, 1.0)
            ),
            "square clip retains corner"
        );
    }

    #[test]
    fn invalid_and_oversized_child_clip_radius_preserves_parent_target() {
        for (radius, corner_visible) in [
            (f32::INFINITY, true),
            (f32::NEG_INFINITY, true),
            (f32::NAN, true),
            (-1.0, true),
            (100.0, false),
            (5.0, false),
        ] {
            let mut arena = WidgetArena::new();
            let mut bounds = WidgetBounds::new();
            let band = rect(0.0, 0.0, 20.0, 10.0);
            let child = spawn_leaf(&mut arena, &mut bounds, band);
            let (root, _) = arena.insert(Box::new(ClippedNode {
                child,
                clip: crate::widget::ChildClip::rounded(band, radius),
            }));
            bounds.insert(root, band);
            let expected = if corner_visible {
                vec![root, child]
            } else {
                vec![root]
            };
            assert_eq!(
                hit_test(&arena, &bounds, root, point(0.25, 0.25)),
                expected,
                "radius {radius}"
            );
            assert_eq!(
                hit_test(&arena, &bounds, root, point(10.0, 5.0)),
                vec![root, child]
            );
            assert!(hit_test(&arena, &bounds, root, point(20.0, 5.0)).is_empty());
        }
    }

    /// Approximate Affine equality — component-wise `as_array` with a tolerance
    /// that survives one round of `compose` float drift.
    fn affine_approx_eq(a: Affine, b: Affine) -> bool {
        a.as_array()
            .iter()
            .zip(b.as_array().iter())
            .all(|(x, y)| (x - y).abs() < 1e-4)
    }

    /// `E = translate(o) · T · translate(−o)` — the helper must equal the
    /// hand-built anchored product, and (the load-bearing property) it must
    /// map an in-child point to the SAME screen point the paint concat would.
    #[test]
    fn effective_transform_matches_anchored_formula() {
        let o = point(40.0, 40.0);
        let t = Affine::rotate(0.5).compose(Affine::scale(2.0, 3.0));

        let e = effective_transform(o, t);
        let hand = Affine::translate(o.x, o.y)
            .compose(t)
            .compose(Affine::translate(-o.x, -o.y));
        assert!(
            affine_approx_eq(e, hand),
            "effective_transform must equal translate(o)·T·translate(−o); got {:?} vs {:?}",
            e.as_array(),
            hand.as_array()
        );

        // Anchoring cancels at the origin itself: E fixes `o` (a point at the
        // anchor is untouched by the child transform — only its neighborhood
        // rotates/scales about it).
        let fixed = e.transform_point(o);
        assert!(
            (fixed.x - o.x).abs() < 1e-4 && (fixed.y - o.y).abs() < 1e-4,
            "E must fix the anchor origin o; got {fixed:?}"
        );
    }

    /// Identity `T` ⇒ `E` collapses to EXACTLY the identity (byte-exact, no
    /// float drift): `o + (−o) = 0` per component. This is what keeps the
    /// transform-free paint/hit fast path byte-identical.
    #[test]
    fn effective_transform_identity_collapses_exactly() {
        for o in [point(0.0, 0.0), point(40.0, 40.0), point(-13.5, 7.25)] {
            let e = effective_transform(o, Affine::IDENTITY);
            assert_eq!(
                e.as_array(),
                Affine::IDENTITY.as_array(),
                "identity T must give byte-exact identity E at origin {o:?}; got {:?}",
                e.as_array()
            );
        }
    }

    /// Two-sided invert round-trip on an invertible `E`, and the inverse maps a
    /// forward-transformed point back (the exact property the hit-test descent
    /// `p_child = E⁻¹·p` relies on).
    #[test]
    fn effective_transform_invert_round_trips() {
        let o = point(40.0, 40.0);
        let t = Affine::rotate(0.7).compose(Affine::scale(2.0, 4.0));
        let e = effective_transform(o, t);

        let inv = e.invert().expect("non-singular E must invert");
        assert!(
            e.compose(inv).is_identity() && inv.compose(e).is_identity(),
            "E·E⁻¹ and E⁻¹·E must both be identity"
        );

        let p = point(63.0, 51.0);
        let round = inv.transform_point(e.transform_point(p));
        assert!(
            (round.x - p.x).abs() < 1e-3 && (round.y - p.y).abs() < 1e-3,
            "E⁻¹(E(p)) must round-trip to p; got {round:?} vs {p:?}"
        );
    }

    /// A singular `T` (e.g. `scale(0, 4)` — collapses x) yields a singular `E`
    /// with `invert() == None`. Callers use this to make the children BOTH
    /// un-paintable and un-hittable in lockstep.
    #[test]
    fn effective_transform_singular_scale_has_no_inverse() {
        let o = point(40.0, 40.0);
        let e = effective_transform(o, Affine::scale(0.0, 4.0));
        assert!(
            e.invert().is_none(),
            "a scale-collapsed E must be singular (invert() == None); got {:?}",
            e.invert().map(|m| m.as_array())
        );
    }

    /// A single transformed (no-scroll) ancestor ⇒ `M` is exactly that
    /// ancestor's `E` (the leaf's own transform never applies to itself).
    #[test]
    fn accumulated_paint_transform_single_ancestor_equals_effective() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::default();

        let leaf = spawn_leaf(&mut arena, &mut bounds, rect(50.0, 50.0, 20.0, 20.0));
        let p_rect = rect(40.0, 40.0, 100.0, 100.0);
        let t = Affine::scale(2.0, 2.0);
        let parent =
            spawn_transformed_with_children(&mut arena, &mut bounds, p_rect, t, vec![leaf]);

        // The leaf's own transform is identity anyway, but the contract is that
        // ONLY ancestors contribute — M(leaf) == E(parent).
        let m = accumulated_paint_transform_for(&arena, &bounds, leaf);
        let expected = effective_transform(p_rect.origin, t);
        assert!(
            affine_approx_eq(m, expected),
            "single-ancestor M must equal the parent's E; got {:?} vs {:?}",
            m.as_array(),
            expected.as_array()
        );

        // The transformed PARENT's own M excludes its own E (walk starts at its
        // parent — it has none) ⇒ identity.
        let m_parent = accumulated_paint_transform_for(&arena, &bounds, parent);
        assert_eq!(
            m_parent.as_array(),
            Affine::IDENTITY.as_array(),
            "a root node's M excludes its own transform ⇒ identity"
        );
    }

    /// Transform-free chain (nested scroll viewports, all identity transform) ⇒
    /// the fast path returns EXACTLY `translate(−Σoff)` — byte-identical to the
    /// additive `accumulated_scroll_offset_for` behavior.
    #[test]
    fn accumulated_paint_transform_identity_chain_is_negated_offset_fast_path() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::default();

        let leaf = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 10.0, 10.0));
        let inner = spawn_transformed_scroll_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 100.0, 100.0),
            Affine::IDENTITY,
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(5.0, 7.0),
            vec![leaf],
        );
        spawn_transformed_scroll_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 200.0, 200.0),
            Affine::IDENTITY,
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(11.0, 13.0),
            vec![inner],
        );

        let m = accumulated_paint_transform_for(&arena, &bounds, leaf);
        // Σoff = (5+11, 7+13) = (16, 20); M = translate(−16, −20), byte-exact.
        assert_eq!(
            m.as_array(),
            Affine::translate(-16.0, -20.0).as_array(),
            "transform-free chain must fast-path to translate(−Σoff), byte-exact"
        );
    }

    /// A rotate ancestor sitting BETWEEN two scroll offsets: the ordered product
    /// `Tr(−off_outer)·E_rot·Tr(−off_inner)` must NOT equal the additive
    /// shortcut `E_rot·Tr(−(off_outer+off_inner))` — rotations don't commute
    /// with the interleaved scroll translates, so the helper must compose in
    /// true tree order.
    #[test]
    fn accumulated_paint_transform_rotate_between_scrolls_is_ordered_not_additive() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::default();

        let leaf = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 10.0, 10.0));
        // MID: a rotate viewport with its OWN scroll offset off_inner.
        let mid_rect = rect(30.0, 30.0, 100.0, 100.0);
        let t_rot = Affine::rotate(0.6);
        let off_inner = openapp_geo::space::Point::<openapp_geo::space::Content>::new(5.0, 9.0);
        let mid = spawn_transformed_scroll_with_children(
            &mut arena,
            &mut bounds,
            mid_rect,
            t_rot,
            off_inner,
            vec![leaf],
        );
        // OUTER: identity transform, scroll offset off_outer.
        let off_outer = openapp_geo::space::Point::<openapp_geo::space::Content>::new(11.0, 3.0);
        spawn_transformed_scroll_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 300.0, 300.0),
            Affine::IDENTITY,
            off_outer,
            vec![mid],
        );

        let m = accumulated_paint_transform_for(&arena, &bounds, leaf);

        // Ordered (correct): Tr(−off_outer) · E_rot · Tr(−off_inner).
        let e_rot = effective_transform(mid_rect.origin, t_rot);
        let ordered = Affine::translate(-off_outer.x, -off_outer.y)
            .compose(e_rot)
            .compose(Affine::translate(-off_inner.x, -off_inner.y));
        assert!(
            affine_approx_eq(m, ordered),
            "M must be the ordered interleaved product; got {:?} vs {:?}",
            m.as_array(),
            ordered.as_array()
        );

        // Additive shortcut (WRONG under rotation): E_rot · Tr(−Σoff). It must
        // DIFFER from the ordered product — proving the helper did not naively
        // sum the offsets.
        let additive = e_rot.compose(Affine::translate(
            -(off_outer.x + off_inner.x),
            -(off_outer.y + off_inner.y),
        ));
        assert!(
            !affine_approx_eq(m, additive),
            "a rotate-between-scrolls chain must NOT collapse to the additive \
             shortcut E·Tr(−Σoff); the two diverge — got M {:?}, additive {:?}",
            m.as_array(),
            additive.as_array()
        );
    }

    /// A singular ancestor transform (`scale(0, 1)`) ⇒ `M` is singular
    /// (`invert() == None`), so the descent that inverts `M`/`E` makes the
    /// subtree unhittable — matching the paint-side singular skip.
    #[test]
    fn accumulated_paint_transform_singular_ancestor_is_noninvertible() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::default();

        let leaf = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 10.0, 10.0));
        let p_rect = rect(20.0, 20.0, 100.0, 100.0);
        spawn_transformed_with_children(
            &mut arena,
            &mut bounds,
            p_rect,
            Affine::scale(0.0, 1.0),
            vec![leaf],
        );

        let m = accumulated_paint_transform_for(&arena, &bounds, leaf);
        assert!(
            m.invert().is_none(),
            "a singular ancestor transform must make M non-invertible; got {:?}",
            m.invert().map(|x| x.as_array())
        );
    }

    /// `map_rect_aabb` under a 90° rotation must span ALL FOUR mapped corners
    /// — a min/max-corner pair (two corners) under-spans (the SceneView cull
    /// lesson). `rotate(π/2)` maps `(x, y) → (−y, x)`, so
    /// `(2,0)…(6,2) → AABB (−2,2)…(0,6)`.
    #[test]
    fn map_rect_aabb_rotation_spans_all_four_corners() {
        let m = Affine::rotate(std::f32::consts::FRAC_PI_2);
        let mapped = map_rect_aabb(m, rect(2.0, 0.0, 4.0, 2.0));
        let tol = 1e-4;
        assert!(
            (mapped.origin.x - (-2.0)).abs() < tol
                && (mapped.origin.y - 2.0).abs() < tol
                && (mapped.size.width - 2.0).abs() < tol
                && (mapped.size.height - 4.0).abs() < tol,
            "rotated AABB must be (−2,2) 2×4; got {mapped:?}"
        );
    }

    /// A PURE-TRANSLATION map is float-exact — bit-for-bit the additive
    /// `rect − off` mapping (the transform-free damage fast-path fence).
    #[test]
    fn map_rect_aabb_pure_translation_is_exact() {
        let r = rect(60.25, 40.5, 33.75, 21.125);
        let mapped = map_rect_aabb(Affine::translate(-7.5, -3.25), r);
        assert_eq!(mapped.origin.x, r.origin.x - 7.5);
        assert_eq!(mapped.origin.y, r.origin.y - 3.25);
        assert_eq!(mapped.size.width, r.size.width);
        assert_eq!(mapped.size.height, r.size.height);
    }

    /// A SINGULAR map collapses the AABB to zero extent on the dead axis —
    /// no damage area, matching paint's empty child set under a singular `E`.
    #[test]
    fn map_rect_aabb_singular_collapses_dead_axis() {
        let mapped = map_rect_aabb(Affine::scale(0.0, 2.0), rect(10.0, 10.0, 40.0, 40.0));
        assert_eq!(mapped.size.width, 0.0, "x axis collapsed by scale(0, 2)");
        assert_eq!(mapped.size.height, 80.0);
    }

    /// The `has_transformed_ancestor` gate: `false` on a transform-free chain
    /// (the hot path), `true` under ANY transformed ancestor at any depth, and
    /// a node's OWN transform does NOT count (it applies to its children).
    #[test]
    fn has_transformed_ancestor_gates_on_ancestors_only() {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::default();

        // Transform-free chain: root → mid → leaf.
        let leaf = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 10.0, 10.0));
        let mid = spawn_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 50.0, 50.0),
            vec![leaf],
        );
        spawn_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 100.0, 100.0),
            vec![mid],
        );
        assert!(
            !has_transformed_ancestor(&arena, leaf),
            "transform-free chain must gate FALSE (the byte-identical hot path)"
        );

        // Transformed GRANDPARENT: root(rotate) → mid → leaf2.
        let leaf2 = spawn_leaf(&mut arena, &mut bounds, rect(0.0, 0.0, 10.0, 10.0));
        let mid2 = spawn_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 50.0, 50.0),
            vec![leaf2],
        );
        let root2 = spawn_transformed_with_children(
            &mut arena,
            &mut bounds,
            rect(0.0, 0.0, 100.0, 100.0),
            Affine::rotate(0.3),
            vec![mid2],
        );
        assert!(
            has_transformed_ancestor(&arena, leaf2),
            "a transformed ancestor at ANY depth must gate TRUE"
        );

        // A node's OWN transform applies to its CHILDREN, not itself.
        assert!(
            !has_transformed_ancestor(&arena, root2),
            "the node's OWN transform must NOT count as a transformed ancestor"
        );
    }

    // w4-07: use the existing arena nodes and mount-owned mapping registry.
    // These tests add policy data only; their expected paths are literal.
    #[test]
    fn children_only_parents_keep_nested_paths_and_release_gaps() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            let mut bounds = WidgetBounds::new();
            let whole = rect(0.0, 0.0, 100.0, 100.0);
            let lower = spawn_leaf(&mut arena, &mut bounds, whole);
            let leaf = spawn_leaf(&mut arena, &mut bounds, rect(10.0, 10.0, 20.0, 20.0));
            let inner = spawn_with_children(&mut arena, &mut bounds, whole, vec![leaf]);
            let outer = spawn_with_children(&mut arena, &mut bounds, whole, vec![inner]);
            let root = spawn_with_children(&mut arena, &mut bounds, whole, vec![lower, outer]);
            for id in [inner, outer] {
                arena
                    .mappings
                    .insert(id, crate::Mapping::new().hit_self(false));
            }
            let p = point(15.0, 15.0);
            let hit = hit_test_mapped(&arena, &bounds, root, p);
            assert_eq!(
                hit.entries
                    .iter()
                    .map(|e| (e.id, e.position))
                    .collect::<Vec<_>>(),
                vec![
                    (root, committed_point(15.0, 15.0)),
                    (outer, committed_point(15.0, 15.0)),
                    (inner, committed_point(15.0, 15.0)),
                    (leaf, committed_point(15.0, 15.0))
                ],
                "children-only ancestors remain in the real child's path with their coordinates"
            );
            assert_eq!(hit_test(&arena, &bounds, root, point(70.0, 70.0)), vec![root, lower],
                "failed nested branches must not leave ancestor entries in the lower sibling's path");
        });
    }

    #[test]
    fn children_only_detached_overlay_gaps_try_lower_layers() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            let mut bounds = WidgetBounds::new();
            let whole = rect(0.0, 0.0, 100.0, 100.0);
            let content = spawn_leaf(&mut arena, &mut bounds, whole);
            let lower = spawn_leaf(&mut arena, &mut bounds, whole);
            let leaf = spawn_leaf(&mut arena, &mut bounds, rect(10.0, 10.0, 20.0, 20.0));
            let upper = spawn_with_children(&mut arena, &mut bounds, whole, vec![leaf]);
            arena
                .mappings
                .insert(upper, crate::Mapping::new().hit_self(false));
            bounds.push_overlay_z(lower);
            bounds.push_overlay_z(upper);
            assert_eq!(
                hit_test(&arena, &bounds, content, point(15.0, 15.0)),
                vec![upper, leaf]
            );
            assert_eq!(
                hit_test(&arena, &bounds, content, point(70.0, 70.0)),
                vec![lower]
            );
            bounds.clear_overlay_z();
            bounds.push_overlay_z(upper);
            assert_eq!(
                hit_test(&arena, &bounds, content, point(70.0, 70.0)),
                vec![content]
            );
            assert_eq!(
                hit_test(&arena, &bounds, content, point(15.0, 15.0)),
                vec![upper, leaf]
            );
        });
    }

    #[test]
    fn children_only_preserves_default_and_subtree_skip_policies() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            let mut bounds = WidgetBounds::new();
            let whole = rect(0.0, 0.0, 100.0, 100.0);
            let lower = spawn_leaf(&mut arena, &mut bounds, whole);
            let leaf = spawn_leaf(&mut arena, &mut bounds, rect(10.0, 10.0, 20.0, 20.0));
            let parent = spawn_with_children(&mut arena, &mut bounds, whole, vec![leaf]);
            let root = spawn_with_children(&mut arena, &mut bounds, whole, vec![lower, parent]);
            assert_eq!(
                hit_test(&arena, &bounds, root, point(70.0, 70.0)),
                vec![root, parent],
                "an unchanged mapping still claims its own rectangle"
            );
            for declaration in [
                crate::Mapping::new().hit_self(false).skip_hits(true),
                crate::Mapping::new().hit_self(false).visible(false),
                crate::Mapping::new()
                    .hit_self(false)
                    .hit_children(Vec::<WidgetId>::new()),
            ] {
                arena.mappings.insert(parent, declaration);
                assert_eq!(
                    hit_test(&arena, &bounds, root, point(15.0, 15.0)),
                    vec![root, lower],
                    "subtree suppression and explicit child selection keep their existing meaning"
                );
            }
            arena
                .mappings
                .insert(parent, crate::Mapping::new().hit_self(true));
            assert_eq!(
                hit_test(&arena, &bounds, root, point(70.0, 70.0)),
                vec![root, parent]
            );
            assert_eq!(
                hit_test(&arena, &bounds, root, point(15.0, 15.0)),
                vec![root, parent, leaf]
            );
        });
    }

    #[test]
    fn children_only_rolls_back_clip_and_singular_child_rejections() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            let mut bounds = WidgetBounds::new();
            let whole = rect(0.0, 0.0, 100.0, 100.0);
            let lower = spawn_leaf(&mut arena, &mut bounds, whole);
            let leaf = spawn_leaf(&mut arena, &mut bounds, whole);
            let parent = spawn_with_children(&mut arena, &mut bounds, whole, vec![leaf]);
            let root = spawn_with_children(&mut arena, &mut bounds, whole, vec![lower, parent]);
            let p = point(70.0, 70.0);
            for declaration in [
                crate::Mapping::new()
                    .clip(Some(crate::ChildClip::square(rect(0.0, 0.0, 20.0, 20.0)))),
                crate::Mapping::new().transform(Affine::scale(0.0, 4.0)),
            ] {
                arena.mappings.insert(parent, declaration.clone());
                assert_eq!(
                    hit_test(&arena, &bounds, root, p),
                    vec![root, parent],
                    "the default parent still targets itself when children cannot receive a hit"
                );
                arena.mappings.insert(parent, declaration.hit_self(false));
                assert_eq!(hit_test(&arena, &bounds, root, p), vec![root, lower]);
                let prefix = HitEntry {
                    id: root,
                    position: committed_point(-3.0, 4.0),
                };
                let mut path = vec![prefix];
                assert!(!visit(
                    &arena,
                    &bounds,
                    parent,
                    committed_point(70.0, 70.0),
                    &mut path,
                    None
                ));
                assert_eq!(
                    path.iter().map(|e| (e.id, e.position)).collect::<Vec<_>>(),
                    vec![(prefix.id, prefix.position)],
                    "a rejected branch must preserve the exact caller prefix"
                );
            }
        });
    }
}

#[cfg(test)]
mod typed_mapping_controls {
    use super::*;
    #[test]
    fn committed_forward_translation_preserves_fractional_extent_bits() {
        let rect = CommittedRect::new(1.1, 2.3, 17.3, 8.7);
        let map = Affine::translate(19.7, -3.1);
        let window = committed_rect_to_window(map, rect);
        assert_eq!(window.origin.x.to_bits(), (rect.origin.x + 19.7).to_bits());
        assert_eq!(window.origin.y.to_bits(), (rect.origin.y - 3.1).to_bits());
        assert_eq!(window.size.width.to_bits(), rect.size.width.to_bits());
        assert_eq!(window.size.height.to_bits(), rect.size.height.to_bits());
    }
    #[test]
    fn committed_forward_affine_spans_the_same_four_corners() {
        let map = Affine::rotate(0.37).compose(Affine::scale(1.5, 0.7));
        let window = committed_rect_to_window(map, CommittedRect::new(3.0, 4.0, 17.0, 23.0));
        let expected = map_rect_aabb(map, Rect::new(3.0, 4.0, 17.0, 23.0));
        assert_eq!(window, expected);
    }
}

#[cfg(test)]
mod viewport_fold_controls {
    use super::*;
    use openapp_geo::space::{Committed, Rect as SpaceRect};
    struct Node {
        children: Vec<WidgetId>,
        transform: Affine,
        scroll: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
        clip: Option<crate::ChildClip>,
        visible: bool,
        sticky: Option<crate::StickyEdge>,
    }
    impl Node {
        fn plain(children: Vec<WidgetId>) -> Self {
            Self {
                children,
                transform: Affine::IDENTITY,
                scroll: None,
                clip: None,
                visible: true,
                sticky: None,
            }
        }
    }
    impl crate::Renderable for Node {
        fn paint(&self, _: &mut crate::PaintCtx<'_>, _: CommittedRect) {}
    }
    impl crate::Widget for Node {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend_from_slice(&self.children);
        }
        fn mapping(&self) -> crate::Mapping {
            crate::Mapping::new()
                .transform(self.transform)
                .child_scroll(crate::MappingValue::from(self.scroll))
                .clip(self.clip)
                .visible(self.visible)
                .sticky(self.sticky)
        }
    }
    fn insert(
        arena: &mut WidgetArena,
        bounds: &mut WidgetBounds,
        node: Node,
        rect: CommittedRect,
    ) -> WidgetId {
        let (id, _) = arena.insert(Box::new(node));
        bounds.insert(id, rect);
        id
    }
    fn visible(
        arena: &WidgetArena,
        bounds: Option<&WidgetBounds>,
        id: WidgetId,
        viewport: Rect,
        rect: CommittedRect,
    ) -> Option<CommittedRect> {
        let theme = openapp_style::Theme::light();
        let style = openapp_style::ComputedStyle::from_theme(&theme);
        crate::GeometryCtx {
            detached_allocation: None,
            inherited_frame: None,
            committed_bounds: bounds.map(|bounds| {
                crate::Frame::for_geometry(arena, bounds, id).expect("mounted viewport fixture")
            }),
            viewport,
            theme: &style,
            app_theme: &theme,
            arena,
            widget_id: id,
            scale_factor: 1.0,
            direction: openapp_geo::LayoutDirection::Ltr,
        }
        .visible_rect(rect)
    }
    // The frozen pre-fold viewport oracle lives only in a regression test.
    fn legacy_visible(
        arena: &WidgetArena,
        bounds: &WidgetBounds,
        id: WidgetId,
        viewport: Rect,
        rect: SpaceRect<Committed>,
    ) -> Option<SpaceRect<Committed>> {
        use crate::hit_test::{recipient_mapping, recipient_mapping_from_published};
        let recipient = recipient_mapping(arena, bounds, id)?;
        let mut visible = recipient.map_rect_to_window(rect).intersection(viewport)?;
        let mut current = id;
        while !matches!(arena.state(current), crate::NodeState::Overlay { .. }) {
            let Some(parent) = arena.parent_of(current) else {
                break;
            };
            let mapping = arena.mappings.published(parent)?;
            if !mapping.visible {
                return None;
            }
            if let Some(clip) = mapping.clip {
                let map = recipient_mapping_from_published(arena, bounds, parent)?;
                visible = visible.intersection(map.map_rect_to_window(clip.band))?;
            }
            current = parent;
        }
        // Map all four corners back: rotation/shear cannot be represented by
        // only two diagonal corners. The result deliberately overestimates ink.
        let x = visible.origin.x;
        let y = visible.origin.y;
        let r = x + visible.size.width;
        let b = y + visible.size.height;
        let points = [(x, y), (r, y), (x, b), (r, b)]
            .map(|(x, y)| recipient.map_position(openapp_geo::Point::new(x, y)));
        let left = points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
        let top = points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let right = points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
        let bottom = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
        rect.intersection(SpaceRect::new(left, top, right - left, bottom - top))
    }
    #[test]
    fn one_preparation_boundary_publishes_volatile_mapping_once_for_many_contexts() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            arena.set_owning_window_raw(75);
            let mut bounds = WidgetBounds::new();
            let rect = CommittedRect::new(0.0, 0.0, 100.0, 100.0);
            let leaves: Vec<_> = (0..64)
                .map(|_| insert(&mut arena, &mut bounds, Node::plain(vec![]), rect))
                .collect();
            let root = insert(&mut arena, &mut bounds, Node::plain(leaves.clone()), rect);
            let reads = std::rc::Rc::new(std::cell::Cell::new(0));
            let count = reads.clone();
            arena.mappings.insert(
                root,
                crate::Mapping::new().transform(crate::MappingValue::computed(move |_| {
                    count.set(count.get() + 1);
                    // Re-publication changes the actual projection, not just a diagnostic.
                    Affine::translate(count.get() as f32, 0.0)
                })),
            );
            let evaluations = arena.mappings.evaluations.get();
            arena.mappings.publish(&arena, &bounds); // the actual preparation boundary
            assert_eq!(reads.get(), 1);
            // Node::plain declares an explicit Mapping for every leaf too.
            // The first boundary resolves all 64 leaves and the volatile parent.
            let published_evaluations = arena.mappings.evaluations.get();
            assert_eq!(
                published_evaluations,
                evaluations + leaves.len() + 1,
                "one initial evaluation for each actual declaration"
            );
            let frames: Vec<_> = leaves
                .iter()
                .map(|id| crate::Frame::for_geometry(&arena, &bounds, *id).unwrap())
                .collect();
            for frame in &frames {
                assert_eq!(
                    frame.window_to_committed(Point::new(20.0, 30.0)),
                    Some(CommittedPoint::new(19.0, 30.0)),
                    "all recipient Frames must retain the same live boundary publication"
                );
            }
            assert_eq!(
                reads.get(),
                1,
                "64 contexts must not re-evaluate the volatile transform"
            );
            assert_eq!(
                arena.mappings.evaluations.get(),
                published_evaluations,
                "contexts must add zero Mapping production evaluations"
            );
            assert_eq!(
                frames[0].window_to_committed(Point::new(20.0, 30.0)),
                Some(CommittedPoint::new(19.0, 30.0)),
                "later contexts must not stale the first borrowed Frame"
            );
            // A new preparation boundary runs only the volatile parent again.
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(
                reads.get(),
                2,
                "warm boundary evaluates the volatile parent once"
            );
            assert_eq!(
                arena.mappings.evaluations.get(),
                published_evaluations + 1,
                "warm boundary adds exactly one production evaluation"
            );
            assert_eq!(
                frames[0].window_to_committed(Point::new(20.0, 30.0)),
                None,
                "the old publication Frame must reject reads after the next boundary"
            );
            let warm_frames: Vec<_> = leaves
                .iter()
                .map(|id| crate::Frame::for_geometry(&arena, &bounds, *id).unwrap())
                .collect();
            for frame in &warm_frames {
                assert_eq!(
                    frame.window_to_committed(Point::new(20.0, 30.0)),
                    Some(CommittedPoint::new(18.0, 30.0))
                );
            }
            assert_eq!(reads.get(), 2);
            assert_eq!(
                arena.mappings.evaluations.get(),
                published_evaluations + 1,
                "warm recipient contexts also add zero production evaluations"
            );
        });
    }

    #[test]
    fn declared_child_viewport_clip_uses_parent_transform_before_scroll_in_one_fold() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            arena.set_owning_window_raw(76);
            let mut bounds = WidgetBounds::new();
            let leaf_rect = CommittedRect::new(-100.0, -100.0, 500.0, 500.0);
            let leaf = insert(&mut arena, &mut bounds, Node::plain(vec![]), leaf_rect);
            let mut parent = Node::plain(vec![leaf]);
            parent.transform = Affine::scale(2.0, 2.0);
            parent.scroll = Some(openapp_geo::space::Point::new(3.0, 4.0));
            let root = insert(
                &mut arena,
                &mut bounds,
                parent,
                CommittedRect::new(10.0, 20.0, 100.0, 90.0),
            );
            let controller = crate::ScrollController::new();
            arena.register_scroll_viewport(
                root,
                crate::ScrollViewport::new(
                    &controller,
                    crate::ScrollAxes::Both,
                    crate::EdgePolicy::Chain,
                )
                .children(),
            );
            arena.mappings.publish(&arena, &bounds);
            VIEWPORT_FOLD_EDGES.with(|n| n.set(0));
            VIEWPORT_CLIP_STORAGE_BUILDS.with(|n| n.set(0));
            let frame = crate::Frame::for_geometry(&arena, &bounds, leaf).unwrap();
            for _ in 0..16 {
                assert_eq!(
                    frame.visible_window_rect(Rect::new(0.0, 0.0, 500.0, 500.0), leaf_rect),
                    Some(Rect::new(10.0, 20.0, 200.0, 180.0)),
                    "declared clip scales about parent origin and is not scrolled with content"
                );
            }
            assert_eq!(VIEWPORT_FOLD_EDGES.with(|n| n.get()), 1);
            assert_eq!(VIEWPORT_CLIP_STORAGE_BUILDS.with(|n| n.get()), 1);
        });
    }

    #[test]
    fn geometry_frame_reuses_one_recipient_mapping_for_all_viewport_readers() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            arena.set_owning_window_raw(74);
            let mut bounds = WidgetBounds::new();
            let rect = CommittedRect::new(10.0, 20.0, 100.0, 90.0);
            let leaf = insert(&mut arena, &mut bounds, Node::plain(vec![]), rect);
            let mut parent = Node::plain(vec![leaf]);
            parent.clip = Some(crate::ChildClip::square(rect));
            let root = insert(&mut arena, &mut bounds, parent, rect);
            arena.mappings.publish(&arena, &bounds);
            VIEWPORT_FOLD_EDGES.with(|n| n.set(0));
            VIEWPORT_CLIP_STORAGE_BUILDS.with(|n| n.set(0));
            let frame = crate::Frame::for_geometry(&arena, &bounds, leaf).unwrap();
            assert_eq!(
                VIEWPORT_FOLD_EDGES.with(|n| n.get()),
                0,
                "construction does not walk unused ancestry"
            );
            let viewport = Rect::new(0.0, 0.0, 300.0, 200.0);
            for _ in 0..64 {
                assert_eq!(frame.content_of(viewport, rect), Some(rect));
            }
            assert_eq!(
                frame.window_rect_to_committed(viewport),
                Some(CommittedRect::new(0.0, 0.0, 300.0, 200.0))
            );
            assert_eq!(
                VIEWPORT_FOLD_EDGES.with(|n| n.get()),
                1,
                "both real readers share one descent"
            );
            assert_eq!(VIEWPORT_CLIP_STORAGE_BUILDS.with(|n| n.get()), 1);
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || frame.assert_recipient(&arena, root)
                ))
                .is_err(),
                "another node cannot borrow the preparation frame"
            );
        });
    }

    #[test]
    fn viewport_fold_visits_each_recipient_edge_once_and_allocates_one_clip_collection() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            arena.set_owning_window_raw(71);
            let mut bounds = WidgetBounds::new();
            let rect = CommittedRect::new(10.25, 12.5, 100.0, 90.0);
            let leaf = insert(&mut arena, &mut bounds, Node::plain(vec![]), rect);
            let mut child = leaf;
            const DEPTH: usize = 32;
            for _ in 0..DEPTH {
                let mut parent = Node::plain(vec![child]);
                parent.clip = Some(crate::ChildClip::rounded(rect, 4.0));
                child = insert(&mut arena, &mut bounds, parent, rect);
            }
            arena.mappings.publish(&arena, &bounds);
            VIEWPORT_FOLD_EDGES.with(|n| n.set(0));
            VIEWPORT_CLIP_STORAGE_BUILDS.with(|n| n.set(0));
            assert_eq!(
                visible(
                    &arena,
                    Some(&bounds),
                    leaf,
                    Rect::new(0.0, 0.0, 200.0, 200.0),
                    rect
                ),
                Some(rect)
            );
            assert_eq!(
                VIEWPORT_FOLD_EDGES.with(|n| n.get()),
                DEPTH,
                "real parent edges, not elapsed time: no clip may recompute its recipient chain"
            );
            assert_eq!(
                VIEWPORT_CLIP_STORAGE_BUILDS.with(|n| n.get()),
                1,
                "one immutable clip collection for this recipient"
            );
            let root = child;
            VIEWPORT_FOLD_EDGES.with(|n| n.set(0));
            VIEWPORT_CLIP_STORAGE_BUILDS.with(|n| n.set(0));
            let _ = visible(
                &arena,
                Some(&bounds),
                root,
                Rect::new(0.0, 0.0, 200.0, 200.0),
                rect,
            );
            assert_eq!(VIEWPORT_FOLD_EDGES.with(|n| n.get()), 0);
            assert_eq!(
                VIEWPORT_CLIP_STORAGE_BUILDS.with(|n| n.get()),
                0,
                "an unclipped recipient allocates no clip storage"
            );
        });
    }
    #[test]
    fn shared_viewport_fold_preserves_clip_order_affine_scroll_sticky_overlay_and_singular_cases() {
        crate::runtime::tests_support::on_main(|| {
            for transform in [
                Affine::IDENTITY,
                Affine::scale(1.5, 0.75),
                Affine::rotate(0.23),
                Affine::from_array([1.0, 0.3, 0.4, 1.0, 2.0, 3.0]),
                Affine::scale(0.0, 2.0),
                Affine::from_array([1.0, 1.0, 1.0, 1.0, 0.0, 0.0]),
            ] {
                for overlay in [false, true] {
                    for sticky in [false, true] {
                        for shown in [false, true] {
                            let mut arena = WidgetArena::new();
                            arena.set_owning_window_raw(71);
                            let mut bounds = WidgetBounds::new();
                            let rect = CommittedRect::new(7.25, 8.5, 83.59, 70.25);
                            let mut leaf_node = Node::plain(vec![]);
                            if sticky {
                                leaf_node.sticky = Some(crate::StickyEdge::Top);
                            }
                            let leaf = insert(&mut arena, &mut bounds, leaf_node, rect);
                            let mut middle = Node::plain(vec![leaf]);
                            middle.clip = Some(crate::ChildClip::rounded(
                                CommittedRect::new(9.3, 10.2, 71.39, 59.27),
                                7.0,
                            ));
                            let mid = insert(
                                &mut arena,
                                &mut bounds,
                                middle,
                                CommittedRect::new(5.0, 6.0, 95.0, 85.0),
                            );
                            let mut root = Node::plain(vec![mid]);
                            root.transform = transform;
                            root.scroll = Some(openapp_geo::space::Point::<
                                openapp_geo::space::Content,
                            >::new(3.25, 11.5));
                            root.visible = shown;
                            root.clip = Some(crate::ChildClip::square(CommittedRect::new(
                                8.7, 4.4, 74.67, 72.81,
                            )));
                            let _root = insert(
                                &mut arena,
                                &mut bounds,
                                root,
                                CommittedRect::new(2.0, 3.0, 140.0, 120.0),
                            );
                            if overlay {
                                arena.transition(
                                    mid,
                                    crate::lifecycle::Transition::Root {
                                        kind: crate::OverlayKind::Modal,
                                        active: true,
                                    },
                                );
                            }
                            let viewport = Rect::new(6.1, 7.2, 100.7, 100.9);
                            let expected = legacy_visible(&arena, &bounds, leaf, viewport, rect);
                            assert_eq!(visible(&arena,Some(&bounds),leaf,viewport,rect),expected,
                        "prefix clip order/mapping changed: transform={transform:?} overlay={overlay} sticky={sticky} visible={shown}");
                            arena.enqueue_drop(mid);
                            assert!(
                                crate::Frame::for_geometry(&arena, &bounds, leaf).is_none(),
                                "a pending-drop ancestor takes its whole subtree out of geometry"
                            );
                            assert!(
                                recipient_mapping_from_published(&arena, &bounds, leaf).is_none()
                            );
                        }
                    }
                }
            }
        });
    }
    #[test]
    fn detached_viewport_keeps_its_explicit_identity_canvas() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            arena.set_owning_window_raw(71);
            let mut bounds = WidgetBounds::new();
            let rect = CommittedRect::new(10.0, 20.0, 80.0, 60.0);
            let id = insert(&mut arena, &mut bounds, Node::plain(vec![]), rect);
            assert_eq!(
                visible(&arena, None, id, Rect::new(15.0, 25.0, 20.0, 10.0), rect),
                Some(CommittedRect::new(15.0, 25.0, 20.0, 10.0))
            );
            assert_eq!(
                visible(&arena, None, id, Rect::new(200.0, 250.0, 20.0, 10.0), rect),
                None
            );
        });
    }
    fn mounted_viewport_has_one_fold(source: &str) -> bool {
        let start = source.find("pub fn visible_rect(").expect("actual API");
        let body = &source[start
            ..source[start..]
                .find("// Map all four corners back")
                .map_or(source.len() - start, |n| n)
                + start];
        body.contains(".content_of(")
            && !body.contains("recipient_mapping_from_published")
            && !body.contains("parent_of(")
    }
    #[test]
    fn visible_rect_source_uses_shared_content_fold_not_an_ancestor_rewalk() {
        assert!(
            mounted_viewport_has_one_fold(include_str!("geometry.rs")),
            "GeometryCtx::visible_rect still independently folds ancestor clips"
        );
        assert!(!mounted_viewport_has_one_fold(
            "pub fn visible_rect() { recipient_mapping_from_published(); parent_of(); }"
        ));
    }
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_hit_observations_for_test() {
    HIT_TEST_COUNTS.with(|c| c.set((0, 0)));
    #[cfg(test)]
    {
        VIEWPORT_FOLD_EDGES.with(|c| c.set(0));
        VIEWPORT_CLIP_STORAGE_BUILDS.with(|c| c.set(0));
    }
}
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    #[cfg(test)]
    let slots = &[
        "openapp_widget::hit_test::HIT_TEST_COUNTS",
        "openapp_widget::hit_test::VIEWPORT_FOLD_EDGES",
        "openapp_widget::hit_test::VIEWPORT_CLIP_STORAGE_BUILDS",
    ][..];
    #[cfg(not(test))]
    let slots = &["openapp_widget::hit_test::HIT_TEST_COUNTS"][..];
    registry.register(Reset::new(
        "openapp_widget::hit_test::observations",
        Affinity::OwnerThread,
        slots,
        reset_hit_observations_for_test,
    ))
}
#[test]
#[cfg(test)]
fn w606_registered_hit_slots_restore_actual_values() {
    HIT_TEST_COUNTS.with(|c| c.set((17, 19)));
    VIEWPORT_FOLD_EDGES.with(|c| c.set(23));
    VIEWPORT_CLIP_STORAGE_BUILDS.with(|c| c.set(29));
    let mut r = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(&mut r, crate::__test_resets()).unwrap();
    r.reset_selected(&["openapp_widget::hit_test::observations"])
        .unwrap();
    assert_eq!(take_hit_test_counts(), (0, 0));
    assert_eq!(VIEWPORT_FOLD_EDGES.with(|c| c.get()), 0);
    assert_eq!(VIEWPORT_CLIP_STORAGE_BUILDS.with(|c| c.get()), 0);
}
